// Audio found by YouTube Music's plugin: a video's (as the loudness and beat measuring ask for it) and a
// public SoundCloud track's without signing in to SoundCloud. When YouTube asks for its bot check, the
// plugin leaves it alone for a while: how long is kept here, for the app to say so.

use serde_json::json;
use std::sync::atomic::{AtomicU64, Ordering};

static LEFT_ALONE_UNTIL: AtomicU64 = AtomicU64::new(0);

/// YouTube is being left alone for this long (the plugin says so with an error)
pub fn left_alone_for(secs: u64) {
    LEFT_ALONE_UNTIL.store(crate::now_secs() + secs, Ordering::Relaxed);
}

/// How long YouTube is still being left alone (seconds), after it asked for its bot check
pub fn bot_wait() -> Option<u64> {
    let until = LEFT_ALONE_UNTIL.load(Ordering::Relaxed);
    let now = crate::now_secs();
    (until > now).then(|| until - now)
}

/// A video's audio address
pub async fn resolve_video(video_id: &str) -> Result<String, String> {
    let v = crate::youtube::ask("yt_resolve_video", json!([video_id])).await?;
    v.as_str().map(String::from).ok_or_else(|| "YouTube Music's plugin gave no address".into())
}

/// A SoundCloud track's own audio without signing in to SoundCloud (soundcloud.com track links only)
pub async fn resolve_soundcloud(url: &str) -> Result<String, String> {
    if !url.starts_with("https://soundcloud.com/") {
        return Err("Not a SoundCloud track link".into());
    }
    let v = crate::youtube::ask("yt_resolve_soundcloud", json!([url])).await?;
    v.as_str().map(String::from).ok_or_else(|| "YouTube Music's plugin gave no address".into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_how_long_youtube_is_left_alone() {
        assert!(super::bot_wait().is_none());
        super::left_alone_for(300);
        assert!(super::bot_wait().is_some_and(|w| w > 250));
        super::left_alone_for(0);
    }
}
