// TikTok LIVE's chat, read by your name: no key, no sign-in, nothing of your account's. TikTok has no official
// way for an app to read a LIVE's chat, so this reads it as TikTok's own web page does: your LIVE's room is
// looked up by your name, an anonymous visitor's cookie is asked for, and the chat is listened to over TikTok's
// own socket (its messages in protobuf, read by hand here: the handful of fields that are used). Read only:
// nothing is ever sent to chat. What's heard is handed on as plain events:
//   { type: "state", up, note }            connected or not, and why not
//   { type: "chat", id, name, login, userId, text, badges }
//   { type: "gift", id, name, login, userId, gift, count, diamonds }   (a streak told once, when it ends)
//   { type: "follow", id, name, login, userId }
//   { type: "viewers", count }
// One LIVE at a time: starting another, or stopping, ends the one before.

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

pub type Handler = Arc<dyn Fn(Value) + Send + Sync>;

const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const APP_VERSION: &str = "5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
/// How often a LIVE is looked for while there's none, and after TikTok has refused (it's left alone a while)
const LOOK_EVERY: Duration = Duration::from_secs(60);
const AFTER_REFUSED: Duration = Duration::from_secs(300);
/// The most a message's unpacked bytes may come to (a guard: chat is a few thousand at most)
const MOST_UNPACKED: u64 = 8 * 1024 * 1024;

/// Which start is the one running: a task whose number isn't this any more stops by itself
static RUN: AtomicU64 = AtomicU64::new(0);

/// A name as it's typed: @name, a profile's link, or the name alone
pub fn handle(typed: &str) -> String {
    let t = typed.trim();
    let t = t.split_once("tiktok.com/").map(|x| x.1).unwrap_or(t);
    t.split(['/', '?', '#']).next().unwrap_or("").trim().trim_start_matches('@').to_string()
}

/// Listening to this name's LIVE from now on (looked for every minute until there is one); an empty name stops
pub fn start(rt: &tokio::runtime::Handle, user: &str, on: Handler) {
    let n = RUN.fetch_add(1, Ordering::SeqCst) + 1;
    let user = handle(user);
    if user.is_empty() { return; }
    rt.spawn(async move { run(n, user, on).await; });
}

fn stale(n: u64) -> bool { RUN.load(Ordering::SeqCst) != n }

/// (a wait that ends early when this start is no longer the one running)
async fn wait(n: u64, d: Duration) -> bool {
    let until = tokio::time::Instant::now() + d;
    while tokio::time::Instant::now() < until {
        if stale(n) { return false; }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    !stale(n)
}

async fn run(n: u64, user: String, on: Handler) {
    let mut said = String::new();
    // (said once each, not every minute)
    let mut note = |on: &Handler, t: String| { if t != said { on(json!({ "type": "state", "up": false, "note": t })); said = t; } };
    loop {
        if stale(n) { return; }
        let pause = match room(&user).await {
            Ok(Some(room_id)) => match listen(n, room_id, &on).await {
                Ok(why) => { on(json!({ "type": "state", "up": false, "note": why })); Duration::from_secs(10) }
                Err(Refused(e)) => { note(&on, format!("TikTok refused the connection ({e}). Trying again in a few minutes.")); AFTER_REFUSED }
                Err(Failed(e)) => { note(&on, format!("the connection failed: {e}")); Duration::from_secs(30) }
            },
            Ok(None) => { note(&on, format!("@{user} isn't live. Looking again every minute.")); LOOK_EVERY }
            Err(Refused(e)) => { note(&on, format!("TikTok refused to say whether @{user} is live ({e}). Trying again in a few minutes.")); AFTER_REFUSED }
            Err(Failed(e)) => { note(&on, e); LOOK_EVERY }
        };
        if !wait(n, pause).await { return; }
    }
}

/// Why something didn't work: TikTok said no (left alone a while), or it failed some other way
enum Trouble { Refused(String), Failed(String) }
use Trouble::{Failed, Refused};

fn http() -> Result<reqwest::Client, Trouble> {
    reqwest::Client::builder().user_agent(UA).redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(15)).build().map_err(|e| Failed(e.to_string()))
}

/// The name's LIVE, if it's on now: its room's number
async fn room(user: &str) -> Result<Option<u64>, Trouble> {
    let r = http()?.get("https://www.tiktok.com/api-live/user/room")
        .query(&[("aid", "1988"), ("app_name", "tiktok_web"), ("device_platform", "web_pc"), ("app_language", "en"), ("browser_language", "en-US"), ("region", "US"), ("user_is_login", "false"), ("uniqueId", user), ("sourceType", "54"), ("staleTime", "600000")])
        .header("Referer", "https://www.tiktok.com/")
        .send().await.map_err(|e| Failed(format!("TikTok couldn't be reached: {e}")))?;
    let status = r.status().as_u16();
    if status == 403 || status == 429 { return Err(Refused(format!("it answered {status}"))); }
    let text = r.text().await.map_err(|e| Failed(e.to_string()))?;
    let Ok(j) = serde_json::from_str::<Value>(&text) else { return Err(Refused("its answer wasn't the one expected".into())) };
    room_of(&j, user)
}

/// The room in TikTok's answer: none if the name isn't live; a name TikTok doesn't know said plainly
fn room_of(j: &Value, user: &str) -> Result<Option<u64>, Trouble> {
    let code = j["statusCode"].as_i64().or_else(|| j["status_code"].as_i64()).unwrap_or(0);
    if code == 19881007 { return Err(Failed(format!("TikTok has no one called @{user}. Check the name in the Suite's TikTok settings."))); }
    if code != 0 { return Err(Failed(format!("TikTok answered {code} when asked about @{user}"))); }
    let num = |v: &Value| v.as_u64().or_else(|| v.as_str().and_then(|s| s.parse().ok()));
    let live = num(&j["data"]["liveRoom"]["status"]).or_else(|| num(&j["data"]["user"]["status"])) == Some(2);
    Ok(num(&j["data"]["user"]["roomId"]).filter(|id| live && *id > 0))
}

/// An anonymous visitor's cookie, as TikTok's front page gives any browser (not always: asked a few times)
async fn visitor() -> Result<String, Trouble> {
    let c = http()?;
    for _ in 0..8 {
        if let Ok(r) = c.get("https://www.tiktok.com/").send().await {
            for v in r.headers().get_all("set-cookie") {
                if let Some(t) = v.to_str().ok().and_then(|s| s.split(';').next()).and_then(|kv| kv.strip_prefix("ttwid=")).filter(|t| !t.is_empty()) { return Ok(t.to_string()); }
            }
        }
        tokio::time::sleep(Duration::from_millis(750)).await;
    }
    Err(Failed("TikTok didn't give a visitor's cookie".into()))
}

fn socket_url(room_id: u64) -> String {
    let rtt = 100 + (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) % 100);
    let (room, rtt) = (room_id.to_string(), rtt.to_string());
    let q: [(&str, &str); 28] = [
        ("version_code", "180800"), ("device_platform", "web"), ("cookie_enabled", "true"), ("screen_width", "1920"), ("screen_height", "1080"),
        ("browser_language", "en-US"), ("browser_platform", "Win32"), ("browser_name", "Mozilla"), ("browser_version", APP_VERSION), ("browser_online", "true"),
        ("tz_name", "Etc/UTC"), ("app_name", "tiktok_web"), ("sup_ws_ds_opt", "1"), ("update_version_code", "2.0.0"), ("compress", "gzip"),
        ("webcast_language", "en"), ("ws_direct", "1"), ("aid", "1988"), ("live_id", "12"), ("app_language", "en"), ("client_enter", "1"),
        ("room_id", &room), ("identity", "audience"), ("history_comment_count", "6"), ("last_rtt", &rtt), ("heartbeat_duration", "10000"),
        ("resp_content_type", "protobuf"), ("did_rule", "3"),
    ];
    let mut u = reqwest::Url::parse("wss://webcast-ws.tiktok.com/webcast/im/ws_proxy/ws_reuse_supplement/").expect("a fixed address");
    u.query_pairs_mut().extend_pairs(q.iter());
    u.to_string()
}

/// The LIVE's chat, listened to until it ends, the connection drops, or this start isn't the one running. Why it
/// ended, in words
async fn listen(n: u64, room_id: u64, on: &Handler) -> Result<String, Trouble> {
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    let cookie = visitor().await?;
    let mut req = socket_url(room_id).into_client_request().map_err(|e| Failed(e.to_string()))?;
    let h = req.headers_mut();
    for (k, v) in [("User-Agent", UA.to_string()), ("Origin", "https://www.tiktok.com".into()), ("Referer", "https://www.tiktok.com/".into()), ("Accept-Language", "en-US,en;q=0.9".into()), ("Cache-Control", "no-cache".into()), ("Cookie", format!("ttwid={cookie}"))] {
        if let Ok(v) = v.parse() { h.insert(k, v); }
    }
    let ws = match tokio_tungstenite::connect_async(req).await {
        Ok((ws, _)) => ws,
        Err(tokio_tungstenite::tungstenite::Error::Http(r)) => {
            let why = r.headers().get("handshake-msg").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            return Err(Refused(if why.is_empty() { format!("it answered {}", r.status().as_u16()) } else { why }));
        }
        Err(e) => return Err(Failed(e.to_string())),
    };
    let (mut w, mut r) = ws.split();
    let send = |frame: Vec<u8>| Message::Binary(frame.into());
    w.send(send(frame_out("hb", 0, &pb::message(&[pb::Out::Var(1, room_id)])))).await.map_err(|e| Failed(e.to_string()))?;
    w.send(send(frame_out("im_enter_room", 0, &pb::message(&[pb::Out::Var(1, room_id), pb::Out::Var(4, 12), pb::Out::Bytes(5, b"audience"), pb::Out::Bytes(9, b"0")])))).await.map_err(|e| Failed(e.to_string()))?;
    on(json!({ "type": "state", "up": true }));
    let begun = tokio::time::Instant::now();
    let mut beat = tokio::time::interval(Duration::from_secs(10));
    beat.tick().await;
    let mut heard = tokio::time::Instant::now();
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if stale(n) { let _ = w.close().await; return Ok("stopped".into()); }
                if heard.elapsed() > Duration::from_secs(60) { return Err(Failed("TikTok went quiet".into())); }
                if w.send(send(frame_out("hb", 0, &pb::message(&[pb::Out::Var(1, room_id)])))).await.is_err() { return Err(Failed("the connection dropped".into())); }
            }
            m = r.next() => match m {
                Some(Ok(Message::Binary(b))) => {
                    heard = tokio::time::Instant::now();
                    let Some(got) = frame_in(&b) else { continue };
                    if let Some(ack) = got.ack { let _ = w.send(send(ack)).await; }
                    // (what was said before OmniPulse came is sent first: not chat's news, so not handed on)
                    let old = begun.elapsed() < Duration::from_millis(1500);
                    for ev in got.events {
                        if ev["type"] == "ended" { let _ = w.close().await; return Ok("the LIVE ended".into()); }
                        if old && ev["type"] != "viewers" { continue; }
                        on(ev);
                    }
                }
                Some(Ok(Message::Ping(p))) => { let _ = w.send(Message::Pong(p)).await; }
                Some(Ok(Message::Close(_))) | None => return Ok("TikTok closed the connection".into()),
                Some(Ok(_)) => {}
                Some(Err(e)) => return Err(Failed(e.to_string())),
            },
        }
    }
}

/// A frame to send: what kind it is, the log's number it answers (an ack's), and its payload
fn frame_out(kind: &str, log_id: u64, payload: &[u8]) -> Vec<u8> {
    let mut f = vec![];
    if log_id > 0 { f.push(pb::Out::Var(2, log_id)); }
    f.extend([pb::Out::Bytes(6, b"pb"), pb::Out::Bytes(7, kind.as_bytes()), pb::Out::Bytes(8, payload)]);
    pb::message(&f)
}

struct Got { events: Vec<Value>, ack: Option<Vec<u8>> }

/// A frame that came: its messages as events, and the ack TikTok asks for, if it does
fn frame_in(b: &[u8]) -> Option<Got> {
    let f = pb::read(b);
    if pb::text(&f, 7) != "msg" { return None; }
    let packed = pb::bytes(&f, 8)?;
    let body = if packed.starts_with(&[0x1f, 0x8b]) {
        use std::io::Read;
        let mut out = Vec::new();
        flate2::read::GzDecoder::new(packed).take(MOST_UNPACKED).read_to_end(&mut out).ok()?;
        out
    } else { packed.to_vec() };
    let resp = pb::read(&body);
    let ack = (pb::var(&resp, 9) == 1).then(|| frame_out("ack", pb::var(&f, 2), pb::bytes(&resp, 5).unwrap_or(&[])));
    let events = resp.iter().filter(|x| x.0 == 1).filter_map(|x| match x.1 { pb::In::Bytes(m) => event(m), _ => None }).collect();
    Some(Got { events, ack })
}

/// Who a message is from: (their number, their @name, the name they show)
fn who(user: &[u8]) -> (String, String, String) {
    let u = pb::read(user);
    let id = Some(pb::text(&u, 1028)).filter(|s| !s.is_empty()).unwrap_or_else(|| pb::var(&u, 1).to_string());
    let handle = pb::text(&u, 38);
    let name = Some(pb::text(&u, 3)).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| handle.clone());
    (id, handle, name)
}

/// One of TikTok's messages as an event, if it's one of the kinds that are used
fn event(m: &[u8]) -> Option<Value> {
    let m = pb::read(m);
    let (kind, body) = (pb::text(&m, 1), pb::read(pb::bytes(&m, 2)?));
    let id = format!("tt{}", pb::var(&m, 3));
    let from = |field: u32| pb::bytes(&body, field).map(who).filter(|w| !w.2.is_empty());
    match kind.as_str() {
        "WebcastChatMessage" => {
            let (user_id, login, name) = from(2)?;
            let text = pb::text(&body, 3);
            if text.trim().is_empty() { return None; }
            // (who they are to the streamer: the streamer, a moderator, a subscriber)
            let ident = pb::bytes(&body, 18).map(pb::read).unwrap_or_default();
            let badges: Vec<&str> = [(6, "broadcaster"), (5, "moderator"), (2, "subscriber")].iter().filter(|(f, _)| pb::var(&ident, *f) == 1).map(|x| x.1).collect();
            Some(json!({ "type": "chat", "id": id, "userId": user_id, "login": login, "name": name, "text": text, "badges": badges }))
        }
        "WebcastGiftMessage" => {
            let (user_id, login, name) = from(7)?;
            let gift = pb::bytes(&body, 15).map(pb::read).unwrap_or_default();
            // (a gift that can be sent in a streak comes many times while the streak goes on: told once, at its end)
            if pb::var(&gift, 11) == 1 && pb::var(&body, 9) != 1 { return None; }
            Some(json!({ "type": "gift", "id": id, "userId": user_id, "login": login, "name": name, "gift": pb::text(&gift, 16), "count": pb::var(&body, 5).max(1), "diamonds": pb::var(&gift, 12) }))
        }
        "WebcastSocialMessage" => {
            if pb::var(&body, 4) != 1 { return None; }
            let (user_id, login, name) = from(2)?;
            Some(json!({ "type": "follow", "id": id, "userId": user_id, "login": login, "name": name }))
        }
        "WebcastRoomUserSeqMessage" => Some(json!({ "type": "viewers", "count": pb::var(&body, 3) })),
        "WebcastControlMessage" => (pb::var(&body, 2) == 3).then(|| json!({ "type": "ended" })),
        _ => None,
    }
}

/// Protobuf, as much of it as this needs: a message's fields read into a list, and a message written from one
mod pb {
    pub enum In<'a> { Var(u64), Bytes(&'a [u8]) }
    pub enum Out<'a> { Var(u32, u64), Bytes(u32, &'a [u8]) }

    fn varint(b: &[u8], at: &mut usize) -> Option<u64> {
        let (mut v, mut shift) = (0u64, 0u32);
        loop {
            let x = *b.get(*at)?;
            *at += 1;
            if shift < 64 { v |= u64::from(x & 0x7f) << shift; }
            if x & 0x80 == 0 { return Some(v); }
            shift += 7;
            if shift > 70 { return None; }
        }
    }

    /// A message's fields in order: (its number, its value). What can't be read ends the list there
    pub fn read(b: &[u8]) -> Vec<(u32, In<'_>)> {
        let (mut out, mut at) = (Vec::new(), 0usize);
        while at < b.len() {
            let Some(key) = varint(b, &mut at) else { break };
            let field = (key >> 3) as u32;
            match key & 7 {
                0 => { let Some(v) = varint(b, &mut at) else { break }; out.push((field, In::Var(v))); }
                1 => { if at + 8 > b.len() { break } at += 8; }
                2 => {
                    let Some(len) = varint(b, &mut at).map(|l| l as usize) else { break };
                    let Some(end) = at.checked_add(len).filter(|e| *e <= b.len()) else { break };
                    out.push((field, In::Bytes(&b[at..end])));
                    at = end;
                }
                5 => { if at + 4 > b.len() { break } at += 4; }
                _ => break,
            }
        }
        out
    }
    pub fn var(f: &[(u32, In<'_>)], field: u32) -> u64 { f.iter().find_map(|x| match x { (n, In::Var(v)) if *n == field => Some(*v), _ => None }).unwrap_or(0) }
    pub fn bytes<'a>(f: &[(u32, In<'a>)], field: u32) -> Option<&'a [u8]> { f.iter().find_map(|x| match x { (n, In::Bytes(b)) if *n == field => Some(*b), _ => None }) }
    pub fn text(f: &[(u32, In<'_>)], field: u32) -> String { bytes(f, field).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default() }

    fn put(out: &mut Vec<u8>, mut v: u64) { while v >= 0x80 { out.push((v as u8 & 0x7f) | 0x80); v >>= 7; } out.push(v as u8); }
    pub fn message(fields: &[Out<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        for f in fields {
            match f {
                Out::Var(n, v) => { put(&mut out, u64::from(*n) << 3); put(&mut out, *v); }
                Out::Bytes(n, b) => { put(&mut out, (u64::from(*n) << 3) | 2); put(&mut out, b.len() as u64); out.extend_from_slice(b); }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pb::Out;

    fn user(id: u64, handle: &str, name: &str) -> Vec<u8> { pb::message(&[Out::Var(1, id), Out::Bytes(3, name.as_bytes()), Out::Bytes(38, handle.as_bytes())]) }
    fn wrapped(kind: &str, msg_id: u64, body: &[u8]) -> Vec<u8> { pb::message(&[Out::Bytes(1, kind.as_bytes()), Out::Bytes(2, body), Out::Var(3, msg_id)]) }

    #[test]
    fn a_name_is_read_however_it_is_typed() {
        assert_eq!(handle("  @Some.One "), "Some.One");
        assert_eq!(handle("https://www.tiktok.com/@some_one/live?lang=en"), "some_one");
        assert_eq!(handle("tiktok.com/@someone"), "someone");
        assert_eq!(handle("someone"), "someone");
        assert_eq!(handle("   "), "");
    }

    #[test]
    fn a_room_is_only_given_while_the_name_is_live() {
        let live = json!({ "statusCode": 0, "data": { "user": { "roomId": "7412345678901234567", "status": 2 }, "liveRoom": { "status": 2 } } });
        assert!(matches!(room_of(&live, "me"), Ok(Some(7412345678901234567))));
        let off = json!({ "statusCode": 0, "data": { "user": { "roomId": "7412345678901234567" }, "liveRoom": { "status": 4 } } });
        assert!(matches!(room_of(&off, "me"), Ok(None)));
        assert!(matches!(room_of(&json!({ "statusCode": 0, "data": { "user": { "roomId": "" } } }), "me"), Ok(None)));
        assert!(matches!(room_of(&json!({ "statusCode": 19881007 }), "me"), Err(Failed(e)) if e.contains("@me")));
    }

    #[test]
    fn protobuf_goes_out_and_comes_back() {
        let m = pb::message(&[Out::Var(1, 300), Out::Bytes(2, "héllo".as_bytes()), Out::Var(1028, u64::MAX)]);
        let f = pb::read(&m);
        assert_eq!((pb::var(&f, 1), pb::text(&f, 2), pb::var(&f, 1028), pb::var(&f, 9)), (300, "héllo".to_string(), u64::MAX, 0));
        // (cut short: what's whole is kept, nothing panics)
        assert_eq!(pb::read(&m[..m.len() - 3]).len(), 2);
        assert!(pb::read(&[0xff; 12]).is_empty());
    }

    #[test]
    fn a_frame_of_chat_a_gift_and_a_follow_becomes_events() {
        let chat = pb::message(&[Out::Bytes(2, &user(42, "ann", "Ann 🌸")), Out::Bytes(3, "is the keyboard new?".as_bytes()), Out::Bytes(18, &pb::message(&[Out::Var(5, 1)]))]);
        let streak = |end: u64| pb::message(&[Out::Var(5, 5), Out::Bytes(7, &user(7, "sam", "Sam")), Out::Var(9, end), Out::Bytes(15, &pb::message(&[Out::Var(11, 1), Out::Var(12, 1), Out::Bytes(16, b"Rose")]))]);
        let follow = pb::message(&[Out::Bytes(2, &user(9, "bo", "")), Out::Var(4, 1)]);
        let share = pb::message(&[Out::Bytes(2, &user(9, "bo", "")), Out::Var(4, 3)]);
        let resp = pb::message(&[
            Out::Bytes(1, &wrapped("WebcastChatMessage", 1, &chat)), Out::Bytes(1, &wrapped("WebcastGiftMessage", 2, &streak(0))), Out::Bytes(1, &wrapped("WebcastGiftMessage", 3, &streak(1))),
            Out::Bytes(1, &wrapped("WebcastSocialMessage", 4, &follow)), Out::Bytes(1, &wrapped("WebcastSocialMessage", 5, &share)), Out::Bytes(1, &wrapped("WebcastLikeMessage", 6, &[])),
            Out::Bytes(1, &wrapped("WebcastRoomUserSeqMessage", 7, &pb::message(&[Out::Var(3, 84)]))), Out::Bytes(5, b"ext"), Out::Var(9, 1),
        ]);
        // (packed, as TikTok sends it)
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut gz, &resp).unwrap();
        let frame = pb::message(&[Out::Var(2, 77), Out::Bytes(7, b"msg"), Out::Bytes(8, &gz.finish().unwrap())]);
        let got = frame_in(&frame).unwrap();
        let kinds: Vec<&str> = got.events.iter().map(|e| e["type"].as_str().unwrap()).collect();
        assert_eq!(kinds, vec!["chat", "gift", "follow", "viewers"]);
        assert_eq!(got.events[0], json!({ "type": "chat", "id": "tt1", "userId": "42", "login": "ann", "name": "Ann 🌸", "text": "is the keyboard new?", "badges": ["moderator"] }));
        assert_eq!((got.events[1]["gift"].clone(), got.events[1]["count"].clone(), got.events[1]["diamonds"].clone(), got.events[1]["id"].clone()), (json!("Rose"), json!(5), json!(1), json!("tt3")));
        // (no name shown: their @name stands in)
        assert_eq!(got.events[2]["name"], json!("bo"));
        assert_eq!(got.events[3]["count"], json!(84));
        // (the ack TikTok asked for: the log's number back, with what it said to send)
        let ack = pb::read(got.ack.as_deref().unwrap());
        assert_eq!((pb::var(&ack, 2), pb::text(&ack, 7), pb::text(&ack, 8)), (77, "ack".to_string(), "ext".to_string()));
        // (not chat's kind of frame: nothing)
        assert!(frame_in(&pb::message(&[Out::Bytes(7, b"hb")])).is_none());
        // (the LIVE's end is told)
        let end = pb::message(&[Out::Bytes(1, &wrapped("WebcastControlMessage", 8, &pb::message(&[Out::Var(2, 3)])))]);
        assert_eq!(frame_in(&pb::message(&[Out::Bytes(7, b"msg"), Out::Bytes(8, &end)])).unwrap().events[0]["type"], json!("ended"));
    }

    #[test]
    fn the_sockets_address_names_the_room() {
        let u = socket_url(7412345678901234567);
        assert!(u.starts_with("wss://webcast-ws.tiktok.com/webcast/im/ws_proxy/ws_reuse_supplement/?version_code=180800&"));
        assert!(u.contains("&room_id=7412345678901234567&") && u.contains("&identity=audience&") && u.ends_with("&did_rule=3"));
    }

    /// A real LIVE listened to for half a minute: `TIKTOK_USER=name cargo test -p omnipulse --bin OmniPulse-native tiktok::tests::a_real_live -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn a_real_live_is_heard() {
        let user = std::env::var("TIKTOK_USER").expect("set TIKTOK_USER to someone who is live");
        let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
        let seen = Arc::new(AtomicU64::new(0));
        let s = seen.clone();
        start(rt.handle(), &user, Arc::new(move |ev| { s.fetch_add(1, Ordering::SeqCst); println!("{ev}"); }));
        std::thread::sleep(Duration::from_secs(std::env::var("TIKTOK_SECS").ok().and_then(|s| s.parse().ok()).unwrap_or(30)));
        start(rt.handle(), "", Arc::new(|_| {}));
        println!("{} events", seen.load(Ordering::SeqCst));
    }
}
