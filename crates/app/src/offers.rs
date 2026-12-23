// Plugins the update list offers (the stable latest.json's "plugins": { id, url, sha256, need }): installed by
// themselves, once, for those who already use what they give, so an update leaves nothing you
// used behind. Each one's file is checked against its SHA-256 and comes only from OmniPulse's relay. One you
// remove isn't installed again; one installed this way gets its newer versions the same way.

use omnipulse_core as core;
use serde_json::{json, Value};

/// Who gets an offer: what's in use already (by the data folder's own files)
fn needed(need: &str) -> bool {
    let Ok(d) = core::data_dir() else { return false };
    match need {
        // (signed in to Spotify playback)
        "spotify" => d.join("librespot").join("credentials.json").is_file(),
        // (YouTube Music's tools were set up)
        "youtube" => d.join("bin").join("yt-dlp.exe").is_file(),
        _ => false,
    }
}

fn done_file() -> Option<std::path::PathBuf> {
    core::data_dir().ok().map(|d| d.join("plugins-offered.json"))
}

/// The offers already acted on: id -> the version installed
fn done() -> serde_json::Map<String, Value> {
    done_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn mark(id: &str, version: &str) {
    let mut d = done();
    d.insert(id.to_string(), json!(version));
    if let Some(f) = done_file() { let _ = std::fs::write(f, Value::Object(d).to_string()); }
}

/// What to do with an offer: install it (first time), update it (one installed this way, older), or nothing
#[derive(Debug, PartialEq)]
pub enum Act { Install, Update, Nothing }

pub fn act(offer: &Value, installed: Option<&str>, done: &serde_json::Map<String, Value>, need_met: bool) -> Act {
    let id = offer["id"].as_str().unwrap_or("");
    let version = offer["version"].as_str().unwrap_or("");
    match (done.get(id).and_then(|v| v.as_str()), installed) {
        // (installed this way, and still there: kept up to date)
        (Some(was), Some(now)) => if !version.is_empty() && version != was && version != now { Act::Update } else { Act::Nothing },
        // (installed this way, then removed: left alone)
        (Some(_), None) => Act::Nothing,
        // (added by hand: yours to update)
        (None, Some(_)) => Act::Nothing,
        (None, None) => if need_met { Act::Install } else { Act::Nothing },
    }
}

/// Checks the list's offers and installs what applies (at start, in the background). Returns the ids installed.
pub async fn check(list: Value) -> Vec<String> {
    let mut out = Vec::new();
    let installed: Vec<(String, String)> = core::plugins::list().into_iter().map(|p| (p.manifest.id, p.manifest.version)).collect();
    let was = done();
    for offer in list["plugins"].as_array().cloned().unwrap_or_default() {
        let id = offer["id"].as_str().unwrap_or("").to_string();
        if id.is_empty() { continue; }
        let now = installed.iter().find(|(i, _)| *i == id).map(|(_, v)| v.as_str());
        let a = act(&offer, now, &was, needed(offer["need"].as_str().unwrap_or("")));
        if a == Act::Nothing { continue; }
        if a == Act::Update { crate::plugrun::stop(&id); }
        match core::plugins::install_offered(offer["url"].as_str().unwrap_or(""), offer["sha256"].as_str().unwrap_or("")).await {
            Ok(m) => {
                core::diag::note(&format!("plugin {}: {} {}", if a == Act::Install { "added for you" } else { "updated" }, m.id, m.version));
                mark(&m.id, &m.version);
                out.push(m.id);
            }
            Err(e) => core::diag::note(&format!("plugin {id} not added: {e}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offers_are_installed_once_and_kept_up_to_date() {
        let offer = json!({ "id": "p", "version": "1.1.0" });
        let none = serde_json::Map::new();
        let mut was = serde_json::Map::new();
        was.insert("p".into(), json!("1.0.0"));
        // (first time: only for those who used it)
        assert_eq!(act(&offer, None, &none, true), Act::Install);
        assert_eq!(act(&offer, None, &none, false), Act::Nothing);
        // (installed this way: updated; removed after: never again)
        assert_eq!(act(&offer, Some("1.0.0"), &was, true), Act::Update);
        assert_eq!(act(&offer, Some("1.1.0"), &was, true), Act::Nothing);
        assert_eq!(act(&offer, None, &was, true), Act::Nothing);
        // (added by hand: left to you)
        assert_eq!(act(&offer, Some("0.9.0"), &none, true), Act::Nothing);
    }
}
