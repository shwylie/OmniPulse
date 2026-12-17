// Lyrics, from several places, each asked in the order you choose (Settings > Lyrics):
//   - LRCLIB (lrclib.net): a free, open database of synced lyrics
//   - NetEase Cloud Music and KuGou: big public catalogues of synced lyrics (strong on music from
//     Asia, and on electronic music), searched by artist and title, and only taken when the title,
//     the artist and the length match
//   - YouTube Music: the plain lyrics it shows for a song (from its own licensed sources)
//   - Unison (unison.betterlyrics.org): Better Lyrics' community database, every lyric synced by a person and
//     voted on, often word by word. Free for people and open-source apps (OmniPulse is GPLv3) on two
//     conditions: "Lyrics from Unison" and the person who synced them are credited, both linked, wherever
//     the lyrics show; and each lyric is kept with its ETag and checked before it's fetched again
// Each answer: { synced, plain, source, note } (synced is LRC text), or null when there's none. Unison's
// also carry `lines` (each line's words, timed: [{ ms, text, words: [{ ms, end, text }] }]) and `credit`
// ({ name, song_url, curator_url }).

use crate::ranking::words;
use serde_json::{json, Value};
use std::time::Duration;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Safari/537.36";

fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent(UA).timeout(Duration::from_secs(10)).build().unwrap_or_default()
}

async fn get_json(req: reqwest::RequestBuilder) -> Result<Value, String> {
    let res = req.send().await.map_err(|e| e.to_string())?;
    let status = res.status();
    let text = res.text().await.map_err(|e| e.to_string())?;
    if status.as_u16() == 404 {
        return Ok(Value::Null);
    }
    if !status.is_success() {
        return Err(format!("Lyrics lookup failed ({status})"));
    }
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

// Lets the page look up lyrics without running into cross-site rules (LRCLIB only)
pub async fn lyrics_get(url: String) -> Result<Value, String> {
    if !url.starts_with("https://lrclib.net/api/") {
        return Err("That address is not allowed".to_string());
    }
    get_json(client().get(&url).header("User-Agent", "OmniPulse (personal music player)")).await
}

/// Is this search result the song asked for: every word of the title, an artist word, and the
/// length within 4 seconds (when both are known)?
fn same_song(title: &str, artist: &str, secs: u64, c_title: &str, c_artist: &str, c_secs: u64) -> bool {
    let want = words(title);
    let have: std::collections::HashSet<String> = words(c_title).into_iter().collect();
    let artist_words = words(artist);
    let c_artist: std::collections::HashSet<String> = words(c_artist).into_iter().collect();
    !want.is_empty()
        && want.iter().all(|w| have.contains(w))
        && (artist_words.is_empty() || artist_words.iter().any(|w| c_artist.contains(w)))
        && (secs == 0 || c_secs == 0 || secs.abs_diff(c_secs) <= 4)
}

/// LRC without its tags and the credits some catalogues put in the first lines ("作词 : ...")
fn tidy_lrc(lrc: &str) -> String {
    let credit = regex::Regex::new(r"^\[[\d:.]+\]\s*(作词|作曲|编曲|制作人|词|曲|Lyricist|Composer|Arranger|Producer)\s*[:：]").unwrap();
    let tag = regex::Regex::new(r"^\[(id|ti|ar|al|by|offset|length|re|ve|hash|sign|qq|total):").unwrap();
    // "Lyrics by：...", "Composed by: ...", and a "Song - Artist" heading in the first seconds
    let by = regex::Regex::new(r"(?i)^\[[\d:.]+\]\s*(lyrics|composed|produced|written|arranged|music|words)\s+by\s*[:：]").unwrap();
    let heading = regex::Regex::new(r"^\[00:0\d(\.\d+)?\]\s*\S.*\s-\s.*\S").unwrap();
    lrc.lines()
        .map(str::trim)
        .filter(|l| !credit.is_match(l) && !tag.is_match(l) && !by.is_match(l) && !heading.is_match(l))
        .collect::<Vec<_>>()
        .join("\n")
}

fn has_timing(lrc: &str) -> bool {
    regex::Regex::new(r"(?m)^\[\d+:\d+(\.\d+)?\]\s*\S").unwrap().is_match(lrc)
}

fn answer(synced: Option<String>, plain: Option<String>, source: &str, note: &str) -> Value {
    let synced = synced.filter(|s| has_timing(s));
    let plain = plain.filter(|s| !s.trim().is_empty());
    if synced.is_none() && plain.is_none() {
        return Value::Null;
    }
    json!({ "synced": synced, "plain": plain, "source": source, "note": note })
}

async fn lrclib(artist: &str, title: &str, secs: u64) -> Result<Value, String> {
    let c = client();
    let mut q = vec![("artist_name", artist.to_string()), ("track_name", title.to_string())];
    if secs > 0 {
        q.push(("duration", secs.to_string()));
    }
    let mut v = get_json(c.get("https://lrclib.net/api/get").query(&q)).await.unwrap_or(Value::Null);
    if v.is_null() || v.get("statusCode").is_some() {
        let list = get_json(c.get("https://lrclib.net/api/search").query(&[("q", format!("{artist} {title}"))])).await?;
        v = list
            .as_array()
            .and_then(|a| {
                a.iter()
                    .find(|x| same_song(title, artist, secs, x["trackName"].as_str().unwrap_or(""), x["artistName"].as_str().unwrap_or(""), x["duration"].as_f64().unwrap_or(0.0) as u64))
                    .cloned()
            })
            .unwrap_or(Value::Null);
    }
    Ok(answer(v["syncedLyrics"].as_str().map(String::from), v["plainLyrics"].as_str().map(String::from), "LRCLIB", ""))
}

async fn netease(artist: &str, title: &str, secs: u64) -> Result<Value, String> {
    let c = client();
    let found = get_json(
        c.get("https://music.163.com/api/search/get")
            .header("Referer", "https://music.163.com")
            .query(&[("s", format!("{artist} {title}")), ("type", "1".into()), ("limit", "10".into())]),
    )
    .await?;
    let pick = found["result"]["songs"].as_array().and_then(|a| {
        a.iter().find(|s| {
            let who: Vec<&str> = s["artists"].as_array().into_iter().flatten().filter_map(|x| x["name"].as_str()).collect();
            same_song(title, artist, secs, s["name"].as_str().unwrap_or(""), &who.join(" "), s["duration"].as_u64().unwrap_or(0) / 1000)
        })
    });
    let Some(id) = pick.and_then(|s| s["id"].as_u64()) else { return Ok(Value::Null) };
    let l = get_json(c.get("https://music.163.com/api/song/lyric").header("Referer", "https://music.163.com").query(&[("id", id.to_string()), ("lv", "1".into())])).await?;
    let lrc = l["lrc"]["lyric"].as_str().map(tidy_lrc);
    // (an instrumental's "no lyrics" is a line saying so)
    if lrc.as_deref().is_some_and(|s| s.contains("纯音乐") || s.trim().is_empty()) {
        return Ok(Value::Null);
    }
    Ok(answer(lrc, None, "NetEase Cloud Music", ""))
}

async fn kugou(artist: &str, title: &str, secs: u64) -> Result<Value, String> {
    use base64::Engine;
    let c = client();
    let mut q = vec![("ver", "1".to_string()), ("man", "yes".into()), ("client", "pc".into()), ("keyword", format!("{artist} - {title}")), ("hash", String::new())];
    if secs > 0 {
        q.push(("duration", (secs * 1000).to_string()));
    }
    let found = get_json(c.get("https://lyrics.kugou.com/search").query(&q)).await?;
    let pick = found["candidates"].as_array().and_then(|a| {
        a.iter().find(|x| same_song(title, artist, secs, x["song"].as_str().unwrap_or(""), x["singer"].as_str().unwrap_or(""), x["duration"].as_u64().unwrap_or(0) / 1000))
    });
    let Some(x) = pick else { return Ok(Value::Null) };
    let d = get_json(c.get("https://lyrics.kugou.com/download").query(&[
        ("ver", "1"),
        ("client", "pc"),
        ("fmt", "lrc"),
        ("charset", "utf8"),
        ("id", x["id"].as_str().unwrap_or("")),
        ("accesskey", x["accesskey"].as_str().unwrap_or("")),
    ]))
    .await?;
    let lrc = d["content"]
        .as_str()
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .and_then(|b| String::from_utf8(b).ok())
        .map(|s| tidy_lrc(&s));
    Ok(answer(lrc, None, "KuGou", ""))
}

async fn youtube(video_id: &str) -> Result<Value, String> {
    if video_id.is_empty() {
        return Ok(Value::Null);
    }
    Ok(match crate::youtube::lyrics(video_id).await? {
        Some((words, from)) => answer(None, Some(words), "YouTube Music", &from),
        None => Value::Null,
    })
}

// ---------- Unison ----------

const UNISON: &str = "https://unison.betterlyrics.org";
/// (what Unison asks apps to send: the app's name and a link to it, so they can get in touch)
const UNISON_UA: &str = concat!("OmniPulse/", env!("CARGO_PKG_VERSION"), " (https://github.com/shwylie/OmniPulse)");

/// A TTML time ("0:27.440", "1:02:03.5", "27.44s", "27.44") in milliseconds
fn ttml_ms(t: &str) -> Option<u64> {
    let t = t.trim().trim_end_matches('s');
    let mut secs = 0.0f64;
    for part in t.split(':') { secs = secs * 60.0 + part.parse::<f64>().ok()?; }
    Some((secs * 1000.0).round() as u64)
}

fn unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#39;", "'").replace("&amp;", "&")
}

/// Unison's TTML read as lines, each with its words timed: [{ ms, text, words: [{ ms, end, text }] }]. A word's
/// text keeps the space after it, where there is one (syllables of one word have none between them). A
/// line with no timed words (a line-synced lyric) has an empty `words`
fn ttml_lines(ttml: &str) -> Vec<Value> {
    static P: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static SPAN: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static TAGS: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let p = P.get_or_init(|| regex::Regex::new(r#"(?s)<p\b([^>]*)>(.*?)</p>"#).unwrap());
    // (the innermost spans, the timed ones: a background vocal's are inside another span)
    let span = SPAN.get_or_init(|| regex::Regex::new(r#"(?s)<span\b([^>]*\bbegin="[^"]+"[^>]*)>([^<]*)</span>(\s?)"#).unwrap());
    let tags = TAGS.get_or_init(|| regex::Regex::new(r"(?s)<[^>]+>").unwrap());
    let attr = |a: &str, name: &str| -> Option<String> {
        let k = format!("{name}=\"");
        let i = a.find(&k)? + k.len();
        Some(a[i..].split('"').next()?.to_string())
    };
    let mut out = Vec::new();
    for c in p.captures_iter(ttml) {
        let (pa, body) = (&c[1], &c[2]);
        let Some(ms) = attr(pa, "begin").and_then(|b| ttml_ms(&b)) else { continue };
        let mut words = Vec::new();
        for w in span.captures_iter(body) {
            let (Some(b), Some(e)) = (attr(&w[1], "begin").and_then(|x| ttml_ms(&x)), attr(&w[1], "end").and_then(|x| ttml_ms(&x))) else { continue };
            let text = unescape(&w[2]);
            if text.is_empty() { continue; }
            words.push(json!({ "ms": b, "end": e, "text": format!("{text}{}", if w[3].is_empty() { "" } else { " " }) }));
        }
        let text = if words.is_empty() { unescape(&tags.replace_all(body, "")) } else { words.iter().filter_map(|w| w["text"].as_str()).collect::<String>() };
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if text.is_empty() { continue; }
        out.push(json!({ "ms": ms, "text": text, "words": words }));
    }
    out.sort_by_key(|l| l["ms"].as_u64().unwrap_or(0));
    out
}

/// Lines as LRC ("[mm:ss.xx]text"), for everything that reads lyrics line by line
fn lines_lrc(lines: &[Value]) -> String {
    lines.iter().map(|l| {
        let ms = l["ms"].as_u64().unwrap_or(0);
        format!("[{:02}:{:02}.{:02}]{}", ms / 60_000, (ms / 1000) % 60, (ms % 1000) / 10, l["text"].as_str().unwrap_or(""))
    }).collect::<Vec<_>>().join("\n")
}

/// Unison's answer read: the lyric (TTML or LRC) as an answer, with its lines' words and the credit to show
fn unison_answer(d: &Value) -> Value {
    let lyric = d["lyrics"].as_str().unwrap_or("");
    let (synced, lines) = if d["format"].as_str() == Some("ttml") || lyric.trim_start().starts_with("<tt") {
        let lines = ttml_lines(lyric);
        (Some(lines_lrc(&lines)), lines)
    } else if d["format"].as_str() == Some("plain") {
        return answer(None, Some(lyric.to_string()), "Unison", "");
    } else {
        (Some(tidy_lrc(lyric)), Vec::new())
    };
    let mut a = answer(synced, None, "Unison", "");
    if a.is_null() { return a; }
    let vid = d["videoId"].as_str().unwrap_or("");
    let key = d["submitter"]["keyId"].as_str().unwrap_or("");
    a["credit"] = json!({
        "name": d["submitter"]["displayName"].as_str().unwrap_or(""),
        "song_url": if vid.is_empty() { UNISON.to_string() } else { format!("{UNISON}/song/{vid}") },
        "curator_url": if key.is_empty() { String::new() } else { format!("{UNISON}/curator/{key}") },
    });
    if lines.iter().any(|l| l["words"].as_array().is_some_and(|w| !w.is_empty())) { a["lines"] = json!(lines); }
    a
}

/// Unison's saved answers (state/unison-lyrics.json), by what was asked: { etag, data }, or { none: unix
/// secs } for a song it didn't have (asked again after a day)
fn unison_store() -> &'static std::sync::Mutex<Option<serde_json::Map<String, Value>>> {
    static S: std::sync::Mutex<Option<serde_json::Map<String, Value>>> = std::sync::Mutex::new(None);
    &S
}

fn unison_file() -> Option<std::path::PathBuf> {
    crate::data_dir().ok().map(|d| d.join("state").join("unison-lyrics.json"))
}

fn unison_saved(q: &str) -> Option<Value> {
    let mut g = unison_store().lock().ok()?;
    let m = g.get_or_insert_with(|| unison_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default());
    m.get(q).cloned()
}

fn unison_save(q: &str, v: Value) {
    let Ok(mut g) = unison_store().lock() else { return };
    let m = g.get_or_insert_with(Default::default);
    m.insert(q.to_string(), v);
    // (kept small: the newest 2,000)
    while m.len() > 2000 { let Some(k) = m.keys().next().cloned() else { break }; m.remove(&k); }
    if let Some(p) = unison_file() {
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let _ = std::fs::write(p, Value::Object(m.clone()).to_string());
    }
}

fn now_secs() -> u64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) }

async fn unison(artist: &str, title: &str, secs: u64, video_id: &str) -> Result<Value, String> {
    // (by the YouTube video it plays from, when there is one: Unison's fastest lookup; else by name and length)
    let q: Vec<(&str, String)> = if !video_id.is_empty() { vec![("v", video_id.to_string())] } else {
        let mut q = vec![("song", title.to_string()), ("artist", artist.to_string())];
        if secs > 0 { q.push(("duration", secs.to_string())); }
        q
    };
    let key = q.iter().map(|(k, v)| format!("{k}={}", v.to_lowercase())).collect::<Vec<_>>().join("&");
    let saved = unison_saved(&key);
    if saved.as_ref().and_then(|s| s["none"].as_u64()).is_some_and(|at| now_secs().saturating_sub(at) < 86_400) { return Ok(Value::Null); }
    let etag = saved.as_ref().and_then(|s| s["etag"].as_str()).map(String::from);
    let mut req = reqwest::Client::builder().user_agent(UNISON_UA).timeout(Duration::from_secs(10)).build().unwrap_or_default().get(format!("{UNISON}/lyrics")).query(&q);
    if let Some(e) = &etag { req = req.header("If-None-Match", e); }
    let res = req.send().await.map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    // (the same as the copy kept: that one)
    if status == 304 { if let Some(d) = saved.as_ref().map(|s| s["data"].clone()) { return Ok(unison_answer(&d)); } }
    if status == 404 { unison_save(&key, json!({ "none": now_secs() })); return Ok(Value::Null); }
    if status == 429 { return Err("Unison asked to slow down".into()); }
    if !res.status().is_success() { return Err(format!("Unison answered {status}")); }
    let tag = res.headers().get("etag").and_then(|v| v.to_str().ok()).map(String::from);
    let v: Value = res.json().await.map_err(|e| e.to_string())?;
    let d = v["data"].clone();
    if d.is_null() { return Ok(Value::Null); }
    // (only the answer every caller gets is kept: a lyric picked for us alone isn't)
    if d["variant"].as_str().is_none_or(|x| x == "primary") {
        if let Some(t) = tag { unison_save(&key, json!({ "etag": t, "data": d })); }
    }
    Ok(unison_answer(&d))
}

/// Lyrics from one place ("unison", "lrclib", "netease", "kugou", "youtube"): an answer, or null
pub async fn from(provider: &str, artist: &str, title: &str, secs: u64, video_id: &str) -> Result<Value, String> {
    match provider {
        "unison" => unison(artist, title, secs, video_id).await,
        "lrclib" => lrclib(artist, title, secs).await,
        "netease" => netease(artist, title, secs).await,
        "kugou" => kugou(artist, title, secs).await,
        "youtube" => youtube(video_id).await,
        _ => Err(format!("No lyrics provider called {provider}")),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_song() {
        assert!(super::same_song("Hello", "Adele", 295, "Hello", "Adele", 294));
        assert!(!super::same_song("Hello", "Adele", 295, "Hello", "Lionel Richie", 250));
        assert!(!super::same_song("Hello", "Adele", 295, "Hello", "Adele", 360));
        assert!(super::same_song("Strobe", "deadmau5", 0, "Strobe (Radio Edit)", "deadmau5", 200));
    }

    #[test]
    fn credits_go() {
        let lrc = "[ti:Hello]\n[00:00.000] 作词 : Adele\n[00:01.00] Composer: X\n[00:05.10]Hello, it's me";
        assert_eq!(super::tidy_lrc(lrc), "[00:05.10]Hello, it's me");
        assert!(super::has_timing("[00:05.10]Hello"));
    }

    /// Unison's TTML: lines, their words timed, syllables of one word joined, and the credit's links
    #[test]
    fn unison_ttml_is_read_word_by_word() {
        let ttml = r#"<tt><body><div><p begin="0:27.440" end="0:29.005"><span begin="0:27.440" end="0:27.594">I</span> <span begin="0:27.594" end="0:27.785">been</span> <span begin="0:31.884" end="0:32.041">e</span><span begin="0:32.041" end="0:32.574">nough</span></p>
<p begin="1:02.5" end="1:04"><span begin="1:02.5" end="1:03">Rock &amp; roll</span><span ttm:role="x-bg"><span begin="1:03" end="1:04">(oh)</span></span></p></div></body></tt>"#;
        let l = super::ttml_lines(ttml);
        assert_eq!(l.len(), 2);
        assert_eq!((l[0]["ms"].as_u64(), l[0]["text"].as_str()), (Some(27_440), Some("I been enough")));
        let w: Vec<&str> = l[0]["words"].as_array().unwrap().iter().map(|w| w["text"].as_str().unwrap()).collect();
        assert_eq!(w, vec!["I ", "been ", "e", "nough"]);
        assert_eq!(l[1]["text"].as_str(), Some("Rock & roll(oh)"));
        assert_eq!(super::ttml_ms("1:02:03.5"), Some(3_723_500));
        let a = super::unison_answer(&serde_json::json!({ "format": "ttml", "lyrics": ttml, "videoId": "abc", "submitter": { "displayName": "omnyx", "keyId": "k1" } }));
        assert!(a["synced"].as_str().unwrap().starts_with("[00:27.44]I been enough"));
        assert_eq!(a["credit"]["song_url"], "https://unison.betterlyrics.org/song/abc");
        assert_eq!(a["credit"]["curator_url"], "https://unison.betterlyrics.org/curator/k1");
        assert_eq!(a["lines"].as_array().map(|x| x.len()), Some(2));
    }

    /// cargo test -p omnipulse-core unison_live -- --ignored --nocapture (on the internet)
    #[test]
    #[ignore]
    fn unison_live() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        for _ in 0..2 {
            let v = rt.block_on(super::from("unison", "The Weeknd", "Blinding Lights", 200, "")).unwrap();
            let lines = v["lines"].as_array().map(|l| l.len()).unwrap_or(0);
            println!("lines {lines}, credit {}, first {}", v["credit"], v["lines"][0]);
            assert!(lines > 20);
        }
    }

    /// cargo test -p omnipulse-core lyrics -- --ignored --nocapture (on the internet)
    #[test]
    #[ignore]
    fn every_provider() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        for p in ["lrclib", "netease", "kugou"] {
            let v = rt.block_on(super::from(p, "Adele", "Hello", 295, "")).unwrap();
            println!("{p}: {}", v.to_string().chars().take(140).collect::<String>());
            assert!(v["synced"].is_string(), "{p}");
        }
        for q in ["adele hello", "daft punk get lucky", "billie eilish birds of a feather"] {
            let id = rt.block_on(crate::youtube::search(q)).unwrap()[0].id.clone();
            let y = rt.block_on(super::from("youtube", "", "", 0, &id)).unwrap();
            println!("youtube {q}: {}", y.to_string().chars().take(120).collect::<String>());
        }
    }
}
