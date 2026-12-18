// MyInstants (myinstants.com): short sound buttons anyone can play, found by name from its own search page (no
// account, no key), for alert sounds. What's found is its name and its MP3; the MP3's fetched only when you
// listen to it or pick it.

use serde_json::{json, Value};

const SITE: &str = "https://www.myinstants.com";

/// What its search page shows for these words: up to `most` of { name, url }
pub async fn search(words: &str, most: usize) -> Result<Vec<Value>, String> {
    let q = words.trim();
    if q.is_empty() { return Ok(Vec::new()); }
    let client = reqwest::Client::builder().user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)").timeout(std::time::Duration::from_secs(15)).build().map_err(|e| e.to_string())?;
    let page = client.get(format!("{SITE}/en/search/")).query(&[("name", q)]).send().await.map_err(|_| "couldn't reach MyInstants".to_string())?;
    if !page.status().is_success() { return Err(format!("MyInstants answered {}", page.status().as_u16())); }
    Ok(read(&page.text().await.map_err(|e| e.to_string())?, most))
}

/// The search page's sounds, in order: each button's play('/media/sounds/....mp3') and the name after it
pub fn read(html: &str, most: usize) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find("onclick=\"play('") {
        rest = &rest[at + "onclick=\"play('".len()..];
        let Some(end) = rest.find('\'') else { break };
        let path = &rest[..end];
        // (its name: the link to its own page, just after its button)
        let name = rest.find("class=\"instant-link").and_then(|i| { let r = &rest[i..]; let s = r.find('>')? + 1; let e = r[s..].find('<')?; Some(unescape(r[s..s + e].trim())) }).unwrap_or_default();
        if path.starts_with("/media/sounds/") && path.ends_with(".mp3") && !name.is_empty() && !out.iter().any(|x: &Value| x["url"] == json!(format!("{SITE}{path}"))) {
            out.push(json!({ "name": name, "url": format!("{SITE}{path}") }));
            if out.len() >= most { break; }
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&amp;", "&").replace("&#39;", "'").replace("&#x27;", "'").replace("&quot;", "\"").replace("&lt;", "<").replace("&gt;", ">")
}

/// One of its sounds, fetched into a file of its own (in the data folder's cache), for the alert to take a copy of
/// or to be listened to; only MyInstants' own sound addresses, at most 5 MB
pub async fn fetch(url: &str) -> Result<std::path::PathBuf, String> {
    if !url.starts_with(&format!("{SITE}/media/sounds/")) || !url.ends_with(".mp3") { return Err("that isn't a MyInstants sound".into()); }
    let client = reqwest::Client::builder().user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64)").timeout(std::time::Duration::from_secs(30)).build().map_err(|e| e.to_string())?;
    let r = client.get(url).send().await.map_err(|_| "couldn't reach MyInstants".to_string())?;
    if !r.status().is_success() { return Err(format!("MyInstants answered {}", r.status().as_u16())); }
    let b = r.bytes().await.map_err(|e| e.to_string())?;
    if b.len() > 5_000_000 { return Err("that sound is too big for an alert".into()); }
    let name = url.rsplit('/').next().unwrap_or("sound.mp3").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect::<String>();
    let dir = crate::data_dir().map_err(|e| e.to_string())?.join("cache").join("myinstants");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(if name.is_empty() { "sound.mp3".to_string() } else { name });
    std::fs::write(&path, &b).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_search_page_is_read() {
        let html = r#"<div class="instant"><button class="small-button" onclick="play('/media/sounds/airhorn_1.mp3', 'loader-1', 'airhorn')"></button><a href="/en/instant/airhorn/" class="instant-link link-secondary">Air &amp; Horn</a></div>
            <div class="instant"><button onclick="play('/media/sounds/bruh.mp3', 'loader-2', 'bruh')"></button><a class="instant-link link-secondary">Bruh</a></div>"#;
        let got = read(html, 10);
        assert_eq!(got.len(), 2);
        assert_eq!(got[0]["name"], "Air & Horn");
        assert_eq!(got[0]["url"], "https://www.myinstants.com/media/sounds/airhorn_1.mp3");
        assert_eq!(read(html, 1).len(), 1);
    }
}
