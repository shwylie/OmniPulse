// Spotify playback and your Spotify library, as a plugin gives them: its sign-in, your account, likes and
// playlists, a token for the Web API, and each song's audio as an address on this PC (played as any other).
// Each call is answered by the Spotify plugin while it's running (set_backend, from the app's plugins).
// Without it, Spotify works through your own developer app (spotify.rs) and Spotify's own player.

use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

/// How a call reaches the plugin: (its method, its arguments as a JSON array) -> its answer
pub type Backend = Arc<dyn Fn(String, Value) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send>> + Send + Sync>;

static BACKEND: Mutex<Option<Backend>> = Mutex::new(None);
/// (signed in, Premium if known), as the plugin last said
static STATE: Mutex<(bool, Option<bool>)> = Mutex::new((false, None));

/// The plugin started (with what it said of its sign-in as it did: { signedIn, premium }) or stopped
pub fn set_backend(b: Option<Backend>, state: Value) {
    let on = b.is_some();
    *BACKEND.lock().unwrap_or_else(|e| e.into_inner()) = b;
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = if on { (state["signedIn"].as_bool() == Some(true), state["premium"].as_bool()) } else { (false, None) };
}

/// Whether Spotify's plugin is running
pub fn available() -> bool {
    BACKEND.lock().map(|b| b.is_some()).unwrap_or(false)
}

pub const MISSING: &str = "This Spotify song can't play in OmniPulse. Click Open in Spotify to hear it there.";

async fn ask(method: &str, args: Value) -> Result<Value, String> {
    let b = BACKEND.lock().map_err(|e| e.to_string())?.clone().ok_or(MISSING)?;
    b(method.to_string(), args).await
}

/// Its sign-in and account type asked again (after signing in or out)
async fn refresh() {
    let signed = ask("sp_signed_in", json!([])).await.ok().and_then(|v| v.as_bool()).unwrap_or(false);
    let premium = ask("sp_premium", json!([])).await.ok().and_then(|v| v.as_bool());
    *STATE.lock().unwrap_or_else(|e| e.into_inner()) = (signed, premium);
}

pub fn spe_signed_in() -> bool {
    available() && STATE.lock().map(|s| s.0).unwrap_or(false)
}

/// Whether the account signed in can play through Spotify here (Premium), if it's known yet
pub fn spe_premium() -> Option<bool> {
    if !available() { return None; }
    STATE.lock().ok().and_then(|s| s.1)
}

/// How many songs in a row Spotify wouldn't unlock for this account (it turns some Premium accounts down)
static REFUSED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Whether Spotify has turned this account's songs down (two in a row, and none since): they play from elsewhere
pub fn spe_refused() -> bool {
    REFUSED.load(std::sync::atomic::Ordering::Relaxed) >= 2
}

/// A song's address, or why there isn't one, in words (and whether Spotify turned it down, noted)
fn heard(r: Result<Value, String>) -> Result<Value, String> {
    use std::sync::atomic::Ordering::Relaxed;
    match r {
        Ok(v) => { REFUSED.store(0, Relaxed); Ok(v) }
        Err(e) => match e.strip_prefix("SPOTIFY_REFUSED: ") {
            Some(w) => { REFUSED.fetch_add(1, Relaxed); Err(w.to_string()) }
            None => Err(e),
        },
    }
}

pub async fn spe_login() -> Result<(), String> {
    REFUSED.store(0, std::sync::atomic::Ordering::Relaxed);
    let r = ask("sp_login", json!([])).await.map(|_| ());
    refresh().await;
    r
}

pub async fn spe_logout() -> Result<(), String> {
    let r = ask("sp_logout", json!([])).await.map(|_| ());
    refresh().await;
    r
}

/// The account: { id, product }
pub async fn spe_account() -> Result<Value, String> {
    let v = ask("sp_account", json!([])).await?;
    if let Some(p) = v["product"].as_str().filter(|p| !p.is_empty()) {
        if let Ok(mut s) = STATE.lock() { s.1 = Some(p == "premium"); }
    }
    Ok(v)
}

/// A song's audio, as an address on this PC (Premium only)
pub async fn spe_stream_url(uri: &str) -> Result<String, String> {
    let v = heard(ask("sp_stream", json!([uri])).await)?;
    v.as_str().map(String::from).ok_or_else(|| "Spotify's plugin gave no address".into())
}

/// A token for Spotify's Web API, from the plugin's sign-in
pub async fn spe_web_token() -> Result<String, String> {
    let v = ask("sp_web_token", json!([])).await?;
    v.as_str().map(String::from).ok_or_else(|| "Spotify's plugin gave no token".into())
}

/// A GET to the Web API through the plugin's sign-in (Made For You and other mixes your own app can't read)
pub async fn spe_web_get(path: String) -> Result<Value, String> {
    if !path.starts_with('/') || path.contains("://") { return Err("bad path".into()); }
    ask("sp_web_get", json!([path])).await
}

/// Any playlist's tracks (the Web API lists only your own), shaped as the Web API's track objects
pub async fn spe_playlist(uri: String) -> Result<Value, String> {
    ask("sp_playlist", json!([uri])).await
}

/// Your liked songs (those not in `known` read in full)
pub async fn spe_liked(known: Vec<String>) -> Result<Value, String> {
    ask("sp_liked", json!([known])).await
}

/// Your playlists
pub async fn spe_playlists() -> Result<Value, String> {
    ask("sp_playlists", json!([])).await
}

/// A song liked or unliked
pub async fn spe_set_liked(uri: String, on: bool) -> Result<(), String> {
    ask("sp_set_liked", json!([uri, on])).await.map(|_| ())
}

/// The sign-in there already is (the data folder's librespot\credentials.json), copied into the
/// plugin's own folder (its session\), once, so you're still signed in
pub fn adopt_sign_in(plugin_data: &std::path::Path) {
    let to = plugin_data.join("session").join("credentials.json");
    if to.exists() { return; }
    let Ok(d) = crate::data_dir() else { return };
    let from = d.join("librespot").join("credentials.json");
    if !from.exists() { return; }
    let _ = std::fs::create_dir_all(plugin_data.join("session"));
    if std::fs::copy(&from, &to).is_ok() {
        if let Ok(t) = std::fs::read_to_string(d.join("spotify_account.txt")) { let _ = std::fs::write(plugin_data.join("spotify_account.txt"), t); }
        crate::diag::note("spotify: your sign-in moved to its plugin");
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn two_songs_turned_down_in_a_row_and_it_plays_from_elsewhere() {
        let no = || Err("SPOTIFY_REFUSED: Spotify won't".to_string());
        assert_eq!(super::heard(no()).unwrap_err(), "Spotify won't");
        assert!(!super::spe_refused());
        let _ = super::heard(Err("no connection".into()));
        assert!(!super::spe_refused());
        let _ = super::heard(no());
        assert!(super::spe_refused());
        assert!(super::heard(Ok(serde_json::json!("http://x"))).is_ok());
        assert!(!super::spe_refused());
    }

    #[test]
    fn the_old_sign_in_moves_to_the_plugin_once() {
        let _turn = crate::TEST_ENV.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("omnipulse-spadopt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        crate::set_data_dir(dir.clone());
        std::fs::create_dir_all(dir.join("librespot")).unwrap();
        std::fs::write(dir.join("librespot").join("credentials.json"), "{\"username\":\"me\"}").unwrap();
        std::fs::write(dir.join("spotify_account.txt"), "premium").unwrap();
        let pd = dir.join("plugins").join("spotify").join("data");
        super::adopt_sign_in(&pd);
        assert!(pd.join("session").join("credentials.json").exists());
        assert_eq!(std::fs::read_to_string(pd.join("spotify_account.txt")).unwrap(), "premium");
        // (once: a sign-in it has already isn't replaced)
        std::fs::write(pd.join("session").join("credentials.json"), "new").unwrap();
        super::adopt_sign_in(&pd);
        assert_eq!(std::fs::read_to_string(pd.join("session").join("credentials.json")).unwrap(), "new");
        *crate::DATA_DIR.lock().unwrap() = None;
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn says_its_missing_without_its_plugin() {
        super::set_backend(None, serde_json::Value::Null);
        assert!(!super::spe_signed_in());
        assert_eq!(super::spe_premium(), None);
        assert_eq!(super::spe_login().await.unwrap_err(), super::MISSING);
    }
}
