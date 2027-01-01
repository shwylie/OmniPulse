//! BetterTTV, FrankerFaceZ and 7TV emotes, for the Chat Dock and the Multichat Overlay: their global ones and
//! your channel's (your Twitch account's, and your Kick account's on 7TV), from their public lists (no key, no
//! sign-in). Served at /dock/emotes.json as { n, list: [{ c: its code, u: its picture, f: bttv | ffz | 7tv }] };
//! n goes up each time they're fetched again, so a page knows to take them.

use serde_json::{json, Value};
use std::sync::Mutex;
use std::time::Duration;

static LIST: Mutex<Vec<(String, String, &'static str)>> = Mutex::new(Vec::new());
/// The platforms' own, as the chatbot reads them with its sign-ins (Twitch's you can use, Kick's global, emoji
/// and channel ones): [{ c, u, f: twitch | kick, g: its group's name }], for the Chat Dock's emote menu
static OWN: Mutex<Vec<Value>> = Mutex::new(Vec::new());

/// The platforms' own emotes, from the chatbot
pub fn own_set(list: Vec<Value>) {
    *OWN.lock().unwrap() = list;
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}
static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent("OmniPulse").timeout(Duration::from_secs(10)).build().unwrap_or_default()
}

async fn get(c: &reqwest::Client, url: &str) -> Value {
    match c.get(url).send().await {
        Ok(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
        _ => Value::Null,
    }
}

fn https(u: &str) -> String { if let Some(rest) = u.strip_prefix("//") { format!("https://{rest}") } else { u.to_string() } }

fn bttv(list: &Value, out: &mut Vec<(String, String, &'static str)>) {
    for e in list.as_array().into_iter().flatten() {
        let (Some(id), Some(code)) = (e["id"].as_str(), e["code"].as_str()) else { continue };
        out.push((code.to_string(), format!("https://cdn.betterttv.net/emote/{id}/2x"), "bttv"));
    }
}

/// FFZ's sets: { sets: { "3": { emoticons: [{ name, urls: { "1", "2", "4" }, animated }] } } }
fn ffz(v: &Value, out: &mut Vec<(String, String, &'static str)>) {
    for set in v["sets"].as_object().into_iter().flat_map(|m| m.values()) {
        for e in set["emoticons"].as_array().into_iter().flatten() {
            let Some(name) = e["name"].as_str() else { continue };
            let urls = if e["animated"].is_object() { &e["animated"] } else { &e["urls"] };
            let Some(u) = urls["2"].as_str().or_else(|| urls["1"].as_str()) else { continue };
            out.push((name.to_string(), https(u), "ffz"));
        }
    }
}

/// 7TV's set: { emotes: [{ name, data: { host: { url: "//cdn.7tv.app/emote/ID" } } }] }
fn seventv(set: &Value, out: &mut Vec<(String, String, &'static str)>) {
    for e in set["emotes"].as_array().into_iter().flatten() {
        let (Some(name), Some(host)) = (e["name"].as_str(), e["data"]["host"]["url"].as_str()) else { continue };
        out.push((name.to_string(), format!("{}/2x.webp", https(host)), "7tv"));
    }
}

/// Fetched again: the global ones, and your channel's (Twitch's user id, Kick's): a channel's wins over a
/// global one of the same name, 7TV's over BTTV's over FFZ's
pub async fn refresh(twitch_id: &str, kick_id: &str) {
    let c = client();
    let mut out = Vec::new();
    ffz(&get(&c, "https://api.frankerfacez.com/v1/set/global").await, &mut out);
    bttv(&get(&c, "https://api.betterttv.net/3/cached/emotes/global").await, &mut out);
    seventv(&get(&c, "https://7tv.io/v3/emote-sets/global").await, &mut out);
    if !twitch_id.trim().is_empty() {
        let id = twitch_id.trim();
        ffz(&get(&c, &format!("https://api.frankerfacez.com/v1/room/id/{id}")).await, &mut out);
        let b = get(&c, &format!("https://api.betterttv.net/3/cached/users/twitch/{id}")).await;
        bttv(&b["channelEmotes"], &mut out);
        bttv(&b["sharedEmotes"], &mut out);
        seventv(&get(&c, &format!("https://7tv.io/v3/users/twitch/{id}")).await["emote_set"], &mut out);
    }
    if !kick_id.trim().is_empty() {
        seventv(&get(&c, &format!("https://7tv.io/v3/users/kick/{}", kick_id.trim())).await["emote_set"], &mut out);
    }
    // (none at all: kept as they were, as the lists may only be unreachable for now)
    if out.is_empty() { return; }
    *LIST.lock().unwrap() = out;
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// What a page asks for: the later of two with the same code wins, as fetched in that order
pub fn json() -> Value {
    let list = LIST.lock().unwrap();
    json!({ "n": N.load(std::sync::atomic::Ordering::Relaxed), "list": list.iter().map(|(c, u, f)| json!({ "c": c, "u": u, "f": f })).collect::<Vec<_>>(), "own": *OWN.lock().unwrap() })
}

/// A piece of a chat message: words as they are, or a picture (its address, its name, and whether it's a GIF)
#[derive(Debug, Clone, PartialEq)]
pub enum Piece { Text(String), Pic { url: String, name: String, big: bool } }

/// A chat message (as docks::chat_push takes it) in pieces, as the pages draw it: the platform's own emotes where
/// it says they are, then BTTV's, FFZ's and 7TV's by their words
pub fn pieces(m: &Value) -> Vec<Piece> {
    let text = m["text"].as_str().unwrap_or("");
    let mut out = Vec::new();
    let mut words = |t: &str, out: &mut Vec<Piece>| {
        let list = LIST.lock().unwrap();
        let mut run = String::new();
        for w in t.split_inclusive(char::is_whitespace) {
            let word = w.trim_end();
            // (the later of two with the same name wins, as in json())
            match list.iter().rev().find(|e| !word.is_empty() && e.0 == word) {
                Some(e) => {
                    if !run.is_empty() { out.push(Piece::Text(std::mem::take(&mut run))); }
                    out.push(Piece::Pic { url: e.1.clone(), name: word.to_string(), big: false });
                    run.push_str(&w[word.len()..]);
                }
                None => run.push_str(w),
            }
        }
        if !run.is_empty() { out.push(Piece::Text(run)); }
    };
    if m["platform"] == "kick" {
        // ("[emote:123:NAME]" in the words themselves)
        let mut rest = text;
        while let Some(i) = rest.find("[emote:") {
            let after = &rest[i + 7..];
            let found = after.find(']').and_then(|e| after[..e].split_once(':').map(|(id, name)| (id, name, e))).filter(|(id, _, _)| !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()));
            let Some((id, name, e)) = found else { words(&rest[..i + 7], &mut out); rest = after; continue };
            words(&rest[..i], &mut out);
            out.push(Piece::Pic { url: format!("https://files.kick.com/emotes/{id}/fullsize"), name: name.to_string(), big: false });
            rest = &after[e + 1..];
        }
        words(rest, &mut out);
        return out;
    }
    // (Twitch: "id:start-end,start-end/id:..." and its GIFs "start-end|id|address,...", counted in characters)
    let chars: Vec<char> = text.chars().collect();
    let span = |p: &str| p.split_once('-').and_then(|(a, b)| Some((a.trim().parse::<usize>().ok()?, b.trim().parse::<usize>().ok()?))).filter(|(a, b)| b >= a && *b < chars.len());
    let mut spots: Vec<(usize, usize, String, bool)> = Vec::new();
    for part in m["emotes"].as_str().unwrap_or("").split('/') {
        let Some((id, places)) = part.split_once(':') else { continue };
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') { continue }
        spots.extend(places.split(',').filter_map(span).map(|(a, b)| (a, b, format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/2.0"), false)));
    }
    for g in m["gifs"].as_str().unwrap_or("").split(',') {
        let mut p = g.splitn(3, '|');
        if let (Some(at), Some(_), Some(url)) = (p.next().and_then(span), p.next(), p.next()) { if url.starts_with("https://") { spots.push((at.0, at.1, url.to_string(), true)); } }
    }
    spots.sort_by_key(|s| s.0);
    let of = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
    let mut at = 0;
    for (a, b, url, big) in spots {
        if a < at { continue }
        words(&of(at, a), &mut out);
        out.push(Piece::Pic { url, name: of(a, b + 1), big });
        at = b + 1;
    }
    words(&of(at, chars.len()), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_message_comes_apart_into_words_and_emotes() {
        let t = |s: &str| Piece::Text(s.into());
        let p = |u: &str, n: &str| Piece::Pic { url: u.into(), name: n.into(), big: false };
        let tw = |id: &str| format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/2.0");
        // (places are counted in characters, not bytes: the é and the snowman are one each)
        assert_eq!(pieces(&json!({ "platform": "twitch", "text": "é☃ Kappa hi Kappa", "emotes": "25:3-7,12-16" })), [t("é☃ "), p(&tw("25"), "Kappa"), t(" hi "), p(&tw("25"), "Kappa")]);
        // (places past the end, or no sense at all, are left alone)
        assert_eq!(pieces(&json!({ "platform": "twitch", "text": "hey", "emotes": "25:2-9/x:/:0-1/a b:0-1" })), [t("hey")]);
        assert_eq!(pieces(&json!({ "platform": "kick", "text": "[emote:37226:KEKW] no [emote:x:y] [emote:" })), [p("https://files.kick.com/emotes/37226/fullsize", "KEKW"), t(" no [emote:"), t("x:y] [emote:")]);
        assert_eq!(pieces(&json!({ "platform": "youtube", "text": "hello there" })), [t("hello there")]);
        assert!(matches!(&pieces(&json!({ "platform": "twitch", "text": "cat.gif", "gifs": "0-6|9|https://x.test/a.gif" }))[0], Piece::Pic { big: true, .. }));
        LIST.lock().unwrap().extend([("catTEST".to_string(), "u1".to_string(), "bttv"), ("catTEST".to_string(), "u2".to_string(), "7tv")]);
        assert_eq!(pieces(&json!({ "platform": "twitch", "text": "so catTEST yes catTESTs" })), [t("so "), p("u2", "catTEST"), t(" yes catTESTs")]);
    }

    #[test]
    fn each_services_list_reads() {
        let mut out = Vec::new();
        bttv(&json!([{ "id": "abc", "code": "monkaS" }]), &mut out);
        ffz(&json!({ "sets": { "3": { "emoticons": [{ "name": "LUL", "urls": { "1": "//cdn.frankerfacez.com/1", "2": "//cdn.frankerfacez.com/2" } }] } } }), &mut out);
        seventv(&json!({ "emotes": [{ "name": "catJAM", "data": { "host": { "url": "//cdn.7tv.app/emote/X" } } }] }), &mut out);
        assert_eq!(out[0], ("monkaS".to_string(), "https://cdn.betterttv.net/emote/abc/2x".to_string(), "bttv"));
        assert_eq!(out[1].1, "https://cdn.frankerfacez.com/2");
        assert_eq!(out[2].1, "https://cdn.7tv.app/emote/X/2x.webp");
    }

    #[test]
    #[ignore]
    fn the_lists_are_reachable() {
        tokio::runtime::Runtime::new().unwrap().block_on(refresh("", ""));
        let v = json();
        assert!(v["list"].as_array().unwrap().len() > 50, "{}", v.to_string().chars().take(300).collect::<String>());
        for f in ["bttv", "ffz", "7tv"] { assert!(v["list"].as_array().unwrap().iter().any(|x| x["f"] == f), "none from {f}"); }
    }
}
