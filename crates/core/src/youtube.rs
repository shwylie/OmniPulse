// YouTube Music, as a plugin gives it: what its songs, playlists, artists and albums are (the shapes the app
// works with), and the calls for them, each answered by the YouTube Music plugin while it's running
// (set_backend, from the app's plugins). Without it, each says YouTube Music isn't added.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct YtTrack {
    pub id: String,
    pub title: String,
    pub artists: String,
    /// the first artist's channel ("UC..."), when YouTube Music links it
    pub artist_id: String,
    pub album: String,
    pub album_id: String,
    pub duration_ms: u64,
    pub thumb: String,
    /// how many times it's been played ("2.4B plays" in search results), 0 when not shown
    pub plays: u64,
    /// marked explicit (YouTube Music's "E" badge): the uncensored version
    pub explicit: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct YtPlaylist {
    /// "VL..."
    pub id: String,
    pub title: String,
    pub author: String,
    pub thumb: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct YtArtist {
    pub id: String,
    pub name: String,
    pub thumb: String,
    pub subscribers: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct YtAlbum {
    pub id: String,
    pub title: String,
    pub artists: String,
    /// "Album", "Single", "EP"...
    pub kind: String,
    pub year: String,
    pub thumb: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct YtArtistPage {
    pub id: String,
    pub name: String,
    pub thumb: String,
    pub subscribers: String,
    pub songs: Vec<YtTrack>,
    /// the playlist of all their songs ("VL..."), when YouTube Music offers one
    pub all_songs: String,
    pub albums: Vec<YtAlbum>,
}

// ---------- the plugin that answers ----------

/// How a call reaches the plugin: (its method, its arguments as a JSON array) -> its answer
pub type Backend = Arc<dyn Fn(String, Value) -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send>> + Send + Sync>;

static BACKEND: Mutex<Option<Backend>> = Mutex::new(None);

/// The plugin started (Some) or stopped (None)
pub fn set_backend(b: Option<Backend>) {
    let on = b.is_some();
    *BACKEND.lock().unwrap_or_else(|e| e.into_inner()) = b;
    if !on {
        *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = Value::Null;
    }
}

/// Whether YouTube Music's plugin is running (it plays YouTube Music's songs, and the catalogues' through them)
pub fn available() -> bool {
    BACKEND.lock().map(|b| b.is_some()).unwrap_or(false)
}

/// What to say when it isn't
pub const MISSING: &str = "YouTube Music isn't set up in OmniPulse.";

pub(crate) async fn ask(method: &str, args: Value) -> Result<Value, String> {
    let b = BACKEND.lock().map_err(|e| e.to_string())?.clone().ok_or(MISSING)?;
    match b(method.to_string(), args).await {
        Ok(v) => Ok(v),
        // (YouTube asked for its bot check: "bot:<secs>:<why>", kept for bot_wait)
        Err(e) => Err(match e.strip_prefix("bot:").and_then(|r| r.split_once(':')) {
            Some((secs, why)) => {
                #[cfg(feature = "desktop")]
                if let Ok(s) = secs.parse::<u64>() { crate::yt_stream::left_alone_for(s); }
                #[cfg(not(feature = "desktop"))]
                let _ = secs;
                why.to_string()
            }
            None => e,
        }),
    }
}

async fn ask_as<T: serde::de::DeserializeOwned>(method: &str, args: Value) -> Result<T, String> {
    serde_json::from_value(ask(method, args).await?).map_err(|e| format!("YouTube Music's plugin answered oddly: {e}"))
}

pub async fn search(query: &str) -> Result<Vec<YtTrack>, String> {
    ask_as("yt_search", json!([query])).await
}

/// Its videos, not only songs (live sets, covers, uploads)
pub async fn search_videos(query: &str) -> Result<Vec<YtTrack>, String> {
    ask_as("yt_search_videos", json!([query])).await
}

/// YouTube Music's radio for a song: songs like it
pub async fn radio(video_id: &str) -> Result<Vec<YtTrack>, String> {
    ask_as("yt_radio", json!([video_id])).await
}

pub async fn search_playlists(query: &str) -> Result<Vec<YtPlaylist>, String> {
    ask_as("yt_search_playlists", json!([query])).await
}

pub async fn search_artists(query: &str) -> Result<Vec<YtArtist>, String> {
    ask_as("yt_search_artists", json!([query])).await
}

pub async fn artist(id: &str) -> Result<YtArtistPage, String> {
    ask_as("yt_artist", json!([id])).await
}

pub async fn album(id: &str) -> Result<(YtAlbum, Vec<YtTrack>), String> {
    ask_as("yt_album", json!([id])).await
}

pub async fn playlist(id: &str) -> Result<Vec<YtTrack>, String> {
    ask_as("yt_playlist", json!([id])).await
}

/// A song's synced or plain lyrics, from YouTube Music: (the lyrics, where they're from)
pub async fn lyrics(video_id: &str) -> Result<Option<(String, String)>, String> {
    ask_as("yt_lyrics", json!([video_id])).await
}

// ---------- its audio ----------

/// Addresses found lately: (video, address, good until)
static STREAMS: Mutex<Vec<(String, String, u64)>> = Mutex::new(Vec::new());

fn expiry(url: &str) -> u64 {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.query_pairs().find(|(k, _)| k == "expire").and_then(|(_, v)| v.parse().ok()))
        .unwrap_or_else(|| crate::now_secs() + 3600)
}

/// A video's audio address (kept until shortly before it expires; fresh: asked again)
pub async fn stream_url(video_id: &str, fresh: bool) -> Result<String, String> {
    let now = crate::now_secs();
    if !fresh {
        if let Some(u) = STREAMS.lock().ok().and_then(|g| g.iter().find(|(id, _, exp)| id == video_id && *exp > now + 120).map(|x| x.1.clone())) {
            return Ok(u);
        }
    }
    let url: String = ask_as("yt_stream_url", json!([video_id, fresh])).await?;
    if let Ok(mut g) = STREAMS.lock() {
        g.retain(|(id, _, exp)| id != video_id && *exp > now);
        g.push((video_id.to_string(), url.clone(), expiry(&url)));
    }
    Ok(url)
}

/// Whether a video's address is in hand already, good for a while yet (it would start without asking YouTube)
pub fn stream_known(video_id: &str) -> bool {
    let now = crate::now_secs();
    STREAMS.lock().map(|g| g.iter().any(|(id, _, exp)| id == video_id && *exp > now + 600)).unwrap_or(false)
}

/// Every address found is forgotten (YouTube stopped taking them)
pub fn forget_streams() {
    if let Ok(mut g) = STREAMS.lock() { g.clear(); }
    let b = BACKEND.lock().ok().and_then(|b| b.clone());
    if let Some(b) = b { drop(b("yt_forget_streams".into(), json!([]))); }
}

// ---------- the plugin's own setup (the tools it plays with) ----------

static STATUS: Mutex<Value> = Mutex::new(Value::Null);

/// How its setup is, as last asked: { ready, progress: { busy, done, total, error }, disk }
pub fn status() -> Value {
    STATUS.lock().map(|s| s.clone()).unwrap_or(Value::Null)
}

/// Asks again (the settings page, while it's open)
pub async fn refresh_status() {
    let Ok(mut s) = ask("yt_status", json!([])).await else { return };
    if let Ok(d) = ask("yt_disk_use", json!([])).await { s["disk"] = d; }
    *STATUS.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

/// Sets its tools up again (they set themselves up the first time)
pub async fn setup() -> Result<(), String> {
    ask("yt_setup", json!([])).await.map(|_| ())
}

/// Removes its tools: the bytes freed
pub async fn remove_tools() -> Result<u64, String> {
    ask_as("yt_remove", json!([])).await
}

/// YouTube Music's tools that are here already (the data folder's bin\: yt-dlp, Deno), moved into the
/// plugin's own folder, once, so they aren't downloaded again
pub fn adopt_tools(plugin_data: &std::path::Path) {
    let to = plugin_data.join("bin");
    if to.exists() { return; }
    let Ok(d) = crate::data_dir() else { return };
    let from = d.join("bin");
    if !from.join("yt-dlp.exe").is_file() { return; }
    if std::fs::rename(&from, &to).is_ok() { crate::diag::note("youtube: its tools moved to its plugin"); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_plugins_answers() {
        let t: Vec<YtTrack> = serde_json::from_value(json!([{ "id": "abc", "title": "Song", "artists": "Someone", "duration_ms": 1000 }])).unwrap();
        assert_eq!(t[0].title, "Song");
        assert_eq!(t[0].plays, 0);
        let (a, songs): (YtAlbum, Vec<YtTrack>) = serde_json::from_value(json!([{ "id": "MPRE", "title": "Album" }, []])).unwrap();
        assert_eq!(a.title, "Album");
        assert!(songs.is_empty());
    }

    #[tokio::test]
    async fn says_its_missing_without_its_plugin() {
        set_backend(None);
        assert_eq!(search("x").await.unwrap_err(), MISSING);
        assert!(!available());
    }
}
