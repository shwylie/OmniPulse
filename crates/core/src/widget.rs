// Now playing widget for OBS: a tiny web page on this PC (127.0.0.1 only). OBS loads it as a
// Browser Source; the page asks /now.json every second for what's playing. It never plays the
// music. It can also show stream alerts over the card (follows, subs, bits...): they come from
// Streamer.bot's WebSocket (the page connects to it itself) or from a web request to /alert (Mix It
// Up's Web Request action, Streamer.bot's Fetch URL, anything), and each kind can have a sound,
// served from /sound/<kind> and played by the page, so OBS can route it. A musical alert's sound is
// played by the app instead (it pauses the music for it): the page says when it shows one (/shown).

use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    io::{ErrorKind, Read, Write},
    net::TcpListener,
    sync::atomic::{AtomicU64, Ordering},
    sync::Mutex,
    time::Duration,
};

pub static WIDGET_STATE: Mutex<Option<Value>> = Mutex::new(None);

/// Name That Tune: while a round's on, what's playing isn't shown (the Stream Widget says "Name That Tune")
static TUNE_MASK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn tune_mask(on: bool) { TUNE_MASK.store(on, std::sync::atomic::Ordering::Relaxed); }
pub static WIDGET_GEN: AtomicU64 = AtomicU64::new(0);
pub const WIDGET_HTML: &str = include_str!("../widget/widget.html");
/// The lyrics widget (/lyrics): the playing song's timed lyrics, for karaoke
pub const LYRICS_HTML: &str = include_str!("../widget/lyrics.html");
/// The Social Plug (/socials): your handles on other platforms, in turn
const SOCIALS_HTML: &str = include_str!("../widget/socials.html");
/// The Stream Suite's widgets (/goals, /timer, /latest-follow, /latest-sub, /raid): one page, each as its address says
const CAT_HTML: &str = include_str!("../widget/cat.html");
/// The Desk Pet's page, for the app's own visualiser to draw it from
pub fn pet_page() -> &'static str { CAT_HTML }
const SUITE_HTML: &str = include_str!("../widget/suite.html");
/// A webcam overlay made in the Suite's Creators (/cam/<id>): its frame and parts, live ones included, as one source
const CAM_HTML: &str = include_str!("../widget/cam.html");
/// Your channel panels (/panels), each drawn at Twitch's size, with Save as PNG
const PANELS_HTML: &str = include_str!("../widget/panels.html");
/// Frames round a game's HUD (/hud), as marked on a screenshot of it
const HUD_HTML: &str = include_str!("../widget/hud.html");
/// A whole scene (/scene), put together in the app from your pictures and the widgets: one source for all of it
const SCENE_HTML: &str = include_str!("../widget/scene.html");
/// Game HUD frames' drawing, shared by /hud and /scene (/frames.js)
const FRAMES_JS: &str = include_str!("../widget/frames.js");
/// How see-through the widgets' panels are: shared by every page with panels
const SEE_JS: &str = include_str!("../widget/see.js");
/// The GPU visualiser scenes, for OBS (/vis/<scene>), run in WebGL2
const VIS_HTML: &str = include_str!("../widget/vis.html");
/// Bumper Rally, the chat race game: its page for a Browser source
const RALLY_HTML: &str = include_str!("../widget/rally.html");
/// Bumper Rally's Start a Race and Open the Boost Window Now, from the app: counts that go up with each press,
/// for its page to see
static RALLY_GO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static RALLY_BOOST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static RALLY_STOP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// How many races Chat Games started as rounds of a break (its page tells those apart from your own)
static RALLY_ROUND: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// When the latest round was started: a page opened just after (the Chat Games stage's frame) joins it
static ROUND_AT: Mutex<Vec<(String, std::time::Instant)>> = Mutex::new(Vec::new());
fn round_mark(game: &str) { let mut g = ROUND_AT.lock().unwrap(); g.retain(|x| x.0 != game); g.push((game.to_string(), std::time::Instant::now())); }
/// How long ago the latest round of a game was started, in ms (a day, if never)
fn round_age(game: &str) -> u64 { ROUND_AT.lock().unwrap().iter().find(|x| x.0 == game).map(|x| x.1.elapsed().as_millis() as u64).unwrap_or(86_400_000) }

/// Bumper Rally asked to start a race ("go"), start one as a Chat Games round ("round"), open its boost window now
/// ("boost") or stop the race ("stop")
pub fn rally_poke(what: &str) {
    if what == "round" { RALLY_ROUND.fetch_add(1, std::sync::atomic::Ordering::Relaxed); round_mark("rally"); }
    let c = match what { "boost" => &RALLY_BOOST, "stop" => &RALLY_STOP, _ => &RALLY_GO };
    c.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The race as the copy of the page that runs it last sent it: that copy's id, when, and what's happening. With
/// the source in two scenes or the pop-out open too, one copy runs the race and the others show this
static RALLY_LIVE: Mutex<Option<(String, std::time::Instant, Value)>> = Mutex::new(None);
/// How long a copy that runs the race can go quiet before another takes it on
const RALLY_GONE_MS: u128 = 2500;

/// A copy's latest: kept if it runs the race, or none does (or the one that did has gone quiet); whether it does
pub fn rally_live(id: &str, snap: Value) -> bool {
    if id.is_empty() || id.len() > 40 { return false; }
    let mut g = RALLY_LIVE.lock().unwrap();
    let free = g.as_ref().is_none_or(|(h, at, _)| h == id || at.elapsed().as_millis() > RALLY_GONE_MS);
    if free { *g = Some((id.to_string(), std::time::Instant::now(), snap)); }
    free
}

/// Bumper Rally's state for its pages: the presses' counts, and (snap) which copy runs the race, how long since it
/// said, and what's happening
pub fn rally_state(snap: bool) -> Value {
    use std::sync::atomic::Ordering::Relaxed;
    let mut v = json!({ "go": RALLY_GO.load(Relaxed), "boost": RALLY_BOOST.load(Relaxed), "stop": RALLY_STOP.load(Relaxed), "round": RALLY_ROUND.load(Relaxed), "roundAge": round_age("rally") });
    if snap {
        let g = RALLY_LIVE.lock().unwrap();
        if let Some((h, at, s)) = g.as_ref() { v["host"] = json!(h); v["age"] = json!(at.elapsed().as_millis() as u64); v["snap"] = s.clone(); }
    }
    v
}

/// Whether a race is on now, as the copy running it last said (for Stream Deck: lobby, race or finished)
pub fn rally_racing() -> bool {
    RALLY_LIVE.lock().unwrap().as_ref().is_some_and(|(_, at, s)| at.elapsed().as_millis() <= RALLY_GONE_MS && s["state"].as_str().is_some_and(|x| x != "idle"))
}

/// Chat Pinball, the chat game every message plays: its page for a Browser source
const PINBALL_HTML: &str = include_str!("../widget/pinball.html");
/// Chat Pinball's presses from the app, Stream Deck and the pop-out: Start a Game, Stop the Game and the plunger
/// let go (counts that go up with each), and whether the plunger is held now (since when)
static PIN_GO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PIN_STOP: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PIN_LAUNCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// How many games Chat Games started as rounds of a break (they launch their balls by themselves, as nobody may be at the plunger)
static PIN_ROUND: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PIN_PULL: Mutex<Option<std::time::Instant>> = Mutex::new(None);
/// The longest the plunger stays held: a key let go that was never heard (Stream Deck unplugged) lets go by itself
const PIN_HOLD_MS: u128 = 6000;
/// The game as the copy of the page that runs it last sent it (as Bumper Rally's)
static PIN_LIVE: Mutex<Option<(String, std::time::Instant, Value)>> = Mutex::new(None);

/// Chat Pinball asked to start a game ("go"), stop it ("stop"), pull the plunger back ("pull") or let it go ("launch")
pub fn pinball_poke(what: &str) {
    use std::sync::atomic::Ordering::Relaxed;
    match what {
        "pull" => { let mut g = PIN_PULL.lock().unwrap(); if g.is_none() { *g = Some(std::time::Instant::now()); } }
        "launch" => { *PIN_PULL.lock().unwrap() = None; PIN_LAUNCH.fetch_add(1, Relaxed); }
        "stop" => { PIN_STOP.fetch_add(1, Relaxed); }
        "round" => { PIN_ROUND.fetch_add(1, Relaxed); PIN_GO.fetch_add(1, Relaxed); round_mark("pinball"); }
        _ => { PIN_GO.fetch_add(1, Relaxed); }
    }
}

/// A copy's latest: kept if it runs the game, or none does (or the one that did has gone quiet); whether it does
pub fn pinball_live(id: &str, snap: Value) -> bool {
    if id.is_empty() || id.len() > 40 { return false; }
    let mut g = PIN_LIVE.lock().unwrap();
    let free = g.as_ref().is_none_or(|(h, at, _)| h == id || at.elapsed().as_millis() > RALLY_GONE_MS);
    if free { *g = Some((id.to_string(), std::time::Instant::now(), snap)); }
    free
}

/// Chat Pinball's state for its pages: the presses' counts, the plunger held, and (snap) which copy runs the game,
/// how long since it said, and what's happening
pub fn pinball_state(snap: bool) -> Value {
    use std::sync::atomic::Ordering::Relaxed;
    // (held too long: let go)
    let pull = { let mut g = PIN_PULL.lock().unwrap(); if g.is_some_and(|at| at.elapsed().as_millis() > PIN_HOLD_MS) { *g = None; PIN_LAUNCH.fetch_add(1, Relaxed); } g.is_some() };
    let mut v = json!({ "go": PIN_GO.load(Relaxed), "stop": PIN_STOP.load(Relaxed), "launch": PIN_LAUNCH.load(Relaxed), "pull": pull, "round": PIN_ROUND.load(Relaxed), "roundAge": round_age("pinball") });
    if snap {
        let g = PIN_LIVE.lock().unwrap();
        if let Some((h, at, s)) = g.as_ref() { v["host"] = json!(h); v["age"] = json!(at.elapsed().as_millis() as u64); v["snap"] = s.clone(); }
    }
    v
}

/// Whether a game of Chat Pinball is on now, as the copy running it last said (for Stream Deck)
pub fn pinball_playing() -> bool {
    PIN_LIVE.lock().unwrap().as_ref().is_some_and(|(_, at, s)| at.elapsed().as_millis() <= RALLY_GONE_MS && s["state"].as_str().is_some_and(|x| x != "idle"))
}

/// Plunge It! and Pancake Tower, Chat Games rounds: their pages for a Browser source (the Chat Games stage shows them)
const PLUNGE_HTML: &str = include_str!("../widget/plunge.html");
const PANCAKE_HTML: &str = include_str!("../widget/pancake.html");
/// The games that share one way in: started as a round, stopped, and the copy that runs each one's latest
pub const PLAY_GAMES: [&str; 2] = ["plunge", "pancake"];
/// Each game's: rounds started, stops, and (copy id, when, snapshot) of the copy running it
static PLAY: Mutex<Vec<(u64, u64, Option<(String, std::time::Instant, Value)>)>> = Mutex::new(Vec::new());
fn play_at<R>(game: &str, f: impl FnOnce(&mut (u64, u64, Option<(String, std::time::Instant, Value)>)) -> R) -> Option<R> {
    let i = PLAY_GAMES.iter().position(|g| *g == game)?;
    let mut g = PLAY.lock().unwrap();
    while g.len() < PLAY_GAMES.len() { g.push((0, 0, None)); }
    Some(f(&mut g[i]))
}
/// One of them started as a Chat Games round ("round") or stopped ("stop")
pub fn play_poke(game: &str, what: &str) { play_at(game, |s| if what == "stop" { s.1 += 1 } else { s.0 += 1 }); if what != "stop" { round_mark(game); } }
/// A copy's latest: kept if it runs the game, or none does (or the one that did has gone quiet); whether it does
pub fn play_live(game: &str, id: &str, snap: Value) -> bool {
    if id.is_empty() || id.len() > 40 { return false; }
    play_at(game, |s| {
        let free = s.2.as_ref().is_none_or(|(h, at, _)| h == id || at.elapsed().as_millis() > RALLY_GONE_MS);
        if free { s.2 = Some((id.to_string(), std::time::Instant::now(), snap)); }
        free
    }).unwrap_or(false)
}
/// Its state for its pages: the rounds and stops, and (snap) which copy runs it, how long since it said, and what's happening
pub fn play_state(game: &str, snap: bool) -> Value {
    play_at(game, |s| {
        let mut v = json!({ "round": s.0, "stop": s.1, "roundAge": round_age(game) });
        if snap { if let Some((h, at, x)) = s.2.as_ref() { v["host"] = json!(h); v["age"] = json!(at.elapsed().as_millis() as u64); v["snap"] = x.clone(); } }
        v
    }).unwrap_or(json!({}))
}

/// The kinds of alert, as /alert?type= names them
/// (custom ones, set up in the app, come on top: see custom_kinds)
pub const ALERT_KINDS: [&str; 13] = ["follow", "sub", "gift", "bits", "kicks", "donation", "raid", "hypetrain", "poll", "ban", "watchstreak", "liked", "game"];
/// The last few alerts, for the page to pick up (it shows the ones newer than it has seen)
static ALERTS: Mutex<VecDeque<Value>> = Mutex::new(VecDeque::new());
static ALERT_ID: AtomicU64 = AtomicU64::new(0);
/// With bots on other devices allowed (widget_start's remote), the key their /alert requests need.
/// Programs on this PC never need it; other devices can only reach /alert, never the widget itself.
static ALERT_KEY: Mutex<String> = Mutex::new(String::new());
const ALERTS_KEPT: usize = 20;

/// Told when the page shows an alert (its kind), for the app to play a musical one's sound itself
pub type ShownHandler = std::sync::Arc<dyn Fn(&str) + Send + Sync>;
static ON_SHOWN: Mutex<Option<ShownHandler>> = Mutex::new(None);
pub fn set_shown_handler(f: ShownHandler) {
    if let Ok(mut h) = ON_SHOWN.lock() {
        *h = Some(f);
    }
}

// Changes whenever widget.html changes; an open widget compares it and reloads itself
pub fn widget_version() -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in WIDGET_HTML.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:x}")
}

/// "a%20b+c" -> "a b c"
fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => match std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(v) => {
                    out.push(v);
                    i += 2;
                }
                None => out.push(b'%'),
            },
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_map(q: &str) -> serde_json::Map<String, Value> {
    let mut m = serde_json::Map::new();
    for pair in q.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        m.insert(url_decode(k).to_lowercase(), Value::String(url_decode(v)));
    }
    m
}

/// An alert, from a web request's fields or the app's Test button: { type, user, amount, message }.
/// The type is one of ALERT_KINDS or a custom alert's trigger name (set up in the app); unknown
/// ones are refused, so a typo shows up in the reply.
/// Something shown on stream (the chatbot's Show on Stream): its text, picture, video, where and how long,
/// sent to the widget with the alerts (its type "show": the widget shows it over them, not as one)
pub fn overlay_push(fields: &serde_json::Map<String, Value>) -> Result<Value, String> {
    let get = |k: &str| fields.get(k).map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    let media = |k: &str| Some(get(k)).filter(|u| (u.starts_with("https://") || u.starts_with("http://") || u.starts_with("/overlay/")) && u.len() <= 500).unwrap_or_default();
    let (text, image, video) = (get("text").chars().take(4000).collect::<String>(), media("image"), media("video"));
    if text.trim().is_empty() && image.is_empty() && video.is_empty() { return Err("nothing to show: give it some text, a picture or a video".into()); }
    let place = match get("place").as_str() { "top" => "top", "bottom" => "bottom", "roll" => "roll", _ => "middle" };
    let a = json!({
        "id": ALERT_ID.fetch_add(1, Ordering::SeqCst) + 1,
        "ts": crate::now_secs() * 1000,
        "type": "show",
        "text": text, "image": image, "video": video, "place": place,
        "seconds": fields.get("seconds").and_then(|v| v.as_f64()).unwrap_or(6.0).clamp(1.0, 120.0),
    });
    let mut q = ALERTS.lock().unwrap();
    q.push_back(a.clone());
    while q.len() > ALERTS_KEPT { q.pop_front(); }
    Ok(a)
}

/// A quote's media: a GIF or picture ("pic"), a video ("video") or a sound ("audio"), copied in as the rest are;
/// its address and what it is
pub fn quote_media(path: &str) -> Result<(String, &'static str), String> {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let kind = match ext.as_str() {
        "gif" | "png" | "jpg" | "jpeg" | "webp" => "pic",
        "mp4" | "webm" => "video",
        "mp3" | "wav" | "ogg" | "m4a" => "audio",
        _ => return Err("That isn't a GIF, picture, video or sound OmniPulse can play (GIF, PNG, JPG, WebP, MP4, WebM, MP3, WAV, OGG, M4A).".into()),
    };
    if kind != "audio" { return overlay_media(path, kind == "video").map(|u| (u, kind)); }
    let bytes = std::fs::read(path).map_err(|e| format!("couldn't read {path}: {e}"))?;
    if bytes.len() > 50 * 1024 * 1024 { return Err("that sound's too big (50 MB at most)".into()); }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    let name = format!("{:016x}.{ext}", h.finish());
    let dir = crate::data_dir()?.join("overlay-media");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = dir.join(&name);
    if !to.exists() { std::fs::write(&to, &bytes).map_err(|e| e.to_string())?; }
    Ok((format!("/overlay/{name}"), kind))
}

/// A picture or video of yours, for something shown on stream: copied into the widget's own folder (by what's
/// in it, so it's copied once), and its address on the widget's server
pub fn overlay_media(path: &str, video: bool) -> Result<String, String> {
    let p = std::path::Path::new(path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let ok: &[&str] = if video { &["mp4", "webm"] } else { &["png", "jpg", "jpeg", "gif", "webp"] };
    if !ok.contains(&ext.as_str()) { return Err(format!("that isn't a {} ({})", if video { "video" } else { "picture" }, ok.join(", "))); }
    let bytes = std::fs::read(p).map_err(|e| format!("couldn't read {path}: {e}"))?;
    if bytes.len() > 200 * 1024 * 1024 { return Err("that file's too big (200 MB at most)".into()); }
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut h);
    let name = format!("{:016x}.{ext}", h.finish());
    let dir = crate::data_dir()?.join("overlay-media");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let to = dir.join(&name);
    if !to.exists() { std::fs::write(&to, &bytes).map_err(|e| e.to_string())?; }
    Ok(format!("/overlay/{name}"))
}

pub fn alert_push(fields: &serde_json::Map<String, Value>) -> Result<Value, String> {
    let get = |k: &str| fields.get(k).map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string())).unwrap_or_default();
    let kind = get("type").trim().to_lowercase();
    let kind = match kind.as_str() {
        "follower" | "follows" => "follow".to_string(),
        "subscription" | "subscriber" | "resub" => "sub".to_string(),
        "giftsub" | "gifted" | "giftbomb" | "gifts" => "gift".to_string(),
        "cheer" | "bit" => "bits".to_string(),
        "kick" | "kicksgifted" | "kicks_gifted" => "kicks".to_string(),
        "tip" | "donate" => "donation".to_string(),
        "hype" | "hype_train" | "hypetrainstart" | "hypetrainlevelup" | "hypetrainend" => "hypetrain".to_string(),
        "host" | "hosts" | "raids" => "raid".to_string(),
        "banned" => "ban".to_string(),
        "watch_streak" | "streak" => "watchstreak".to_string(),
        "like" | "likedrequest" | "liked_request" => "liked".to_string(),
        "category" | "streamupdate" | "game_change" | "gamechange" => "game".to_string(),
        other => other.to_string(),
    };
    let custom = custom_kinds();
    // (one of an alert's variants, by its own name: its event, shown as that one)
    let (kind, look) = match variant_of(&kind) { Some(of) => (of, kind), None => (kind, get("look")) };
    let look = if look == kind || variant_of(&look).as_deref() == Some(kind.as_str()) { look } else { String::new() };
    if !ALERT_KINDS.contains(&kind.as_str()) && !custom.contains(&kind) {
        let mut all: Vec<String> = ALERT_KINDS.iter().map(|k| k.to_string()).collect();
        all.extend(custom);
        return Err(format!("Unknown alert type \"{kind}\". Use one of: {}.", all.join(", ")));
    }
    let a = json!({
        "id": ALERT_ID.fetch_add(1, Ordering::SeqCst) + 1,
        "ts": crate::now_secs() * 1000,
        "type": kind,
        // (the variant it's shown as, if it's asked for; else the widget picks: alertPick)
        "look": look,
        "user": get("user").chars().take(60).collect::<String>(),
        "amount": get("amount").chars().take(30).collect::<String>(),
        "message": get("message").chars().take(200).collect::<String>(),
        "test": fields.get("test").and_then(|v| v.as_bool()).unwrap_or(false),
        // (its own picture, a game's cover say: a web address only; and the platform it came from)
        "image": Some(get("image")).filter(|u| (u.starts_with("https://") || u.starts_with("http://")) && u.len() <= 500).unwrap_or_default(),
        "platform": get("platform").chars().filter(|c| c.is_ascii_alphanumeric()).take(16).collect::<String>().to_lowercase(),
    });
    // (the activity feed's too, to replay: unless it's a test, a replay, or the chatbot's, which it keeps itself)
    if a["test"] != true && fields.get("feed").and_then(|v| v.as_bool()) != Some(false) {
        crate::docks::activity_push(json!({ "type": a["type"], "platform": a["platform"], "user": a["user"], "amount": a["amount"], "message": a["message"], "alert": a }));
    }
    let mut q = ALERTS.lock().unwrap();
    q.push_back(a.clone());
    while q.len() > ALERTS_KEPT {
        q.pop_front();
    }
    Ok(a)
}

/// The custom alerts' trigger names, from the settings the app last sent
fn custom_kinds() -> Vec<String> {
    WIDGET_STATE
        .lock()
        .ok()
        .and_then(|g| g.as_ref().and_then(|s| s["alerts_cfg"]["custom"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())))
        .unwrap_or_default()
}

/// The alert this one's a variant of, from the settings the app last sent
fn variant_of(id: &str) -> Option<String> {
    if id.is_empty() { return None; }
    WIDGET_STATE.lock().ok().and_then(|g| g.as_ref().and_then(|s| s["alerts_cfg"]["variants"][id]["of"].as_str().map(String::from)))
}

/// A custom alert's trigger name: lower-case letters, digits, - and _ (it goes in a web address and a file name)
pub fn kind_ok(kind: &str) -> bool {
    !kind.is_empty() && kind.len() <= 32 && kind.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

// ---------- an alert's sound and picture: one file each, in <data>/alert-sounds and alert-images ----------
// (and its collage's pictures, in alert-collage, named <kind>-<n>)
fn media_dir(slot: &str) -> Result<std::path::PathBuf, String> {
    let d = crate::data_dir()?.join(match slot {
        "image" => "alert-images",
        "collage" => "alert-collage",
        _ => "alert-sounds",
    });
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d)
}

fn media_file(kind: &str, slot: &str) -> Option<std::path::PathBuf> {
    let d = media_dir(slot).ok()?;
    std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(kind))
}

const SOUND_EXTS: [&str; 6] = ["mp3", "wav", "ogg", "m4a", "aac", "flac"];
pub const IMAGE_EXTS: [&str; 5] = ["gif", "png", "webp", "jpg", "jpeg"];
/// (an alert's picture can be a video too: played muted, looping)
pub const VIDEO_EXTS: [&str; 2] = ["webm", "mp4"];

/// Copies a sound or a picture (a GIF, say) in for one alert, replacing its old one; returns its file name
pub fn alert_media_set(kind: &str, slot: &str, path: &str) -> Result<String, String> {
    if !kind_ok(kind) {
        return Err("unknown alert type".into());
    }
    let pic = slot == "image" || slot == "collage";
    let exts: &[&str] = if pic { &IMAGE_EXTS } else { &SOUND_EXTS };
    let src = std::path::Path::new(path);
    let ext = src.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).unwrap_or_default();
    if !exts.contains(&ext.as_str()) && !(slot == "image" && VIDEO_EXTS.contains(&ext.as_str())) {
        return Err(format!("Pick {} file ({}).", if pic { "an image or GIF" } else { "a sound" }, exts.join(", ")));
    }
    let size = std::fs::metadata(src).map_err(|e| e.to_string())?.len();
    if size > 20 * 1024 * 1024 {
        return Err("That file is over 20 MB; alerts want something smaller.".into());
    }
    alert_media_clear(kind, slot);
    std::fs::copy(src, media_dir(slot)?.join(format!("{kind}.{ext}"))).map_err(|e| e.to_string())?;
    Ok(src.file_name().and_then(|n| n.to_str()).unwrap_or("file").to_string())
}

pub fn alert_media_clear(kind: &str, slot: &str) {
    if !kind_ok(kind) {
        return;
    }
    if let Some(p) = media_file(kind, slot) {
        let _ = std::fs::remove_file(p);
    }
}

/// An alert's sound and pictures copied for another one (a variant, starting as it is)
pub fn alert_media_copy(from: &str, to: &str) {
    if !kind_ok(from) || !kind_ok(to) || from == to { return; }
    let names = [("sound", from.to_string(), to.to_string()), ("image", from.to_string(), to.to_string())].into_iter()
        .chain((1..=6).map(|n| ("collage", format!("{from}-{n}"), format!("{to}-{n}"))));
    for (slot, a, b) in names {
        let Some(f) = media_file(&a, slot) else { continue };
        alert_media_clear(&b, slot);
        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
        let _ = std::fs::copy(&f, f.with_file_name(format!("{b}.{ext}")));
    }
}

/// An alert's sound or picture as it's kept, for the app to measure (a sound's loudness) or show
pub fn alert_media_bytes(kind: &str, slot: &str) -> Result<Vec<u8>, String> {
    let f = kind_ok(kind).then(|| media_file(kind, slot)).flatten().ok_or("That alert has no file there.")?;
    std::fs::read(f).map_err(|e| e.to_string())
}

fn media_type(p: &std::path::Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).map(|e| e.to_lowercase()).as_deref() {
        Some("wav") => "audio/wav",
        Some("ogg") => "audio/ogg",
        Some("m4a") | Some("aac") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("gif") => "image/gif",
        Some("png") => "image/png",
        Some("webp") => "image/webp",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        _ => "audio/mpeg",
    }
}

fn reply(stream: &mut std::net::TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Headers: Content-Type\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

/// A reply for this PC's own pages only (the docks): no other site may read it
fn reply_own(stream: &mut std::net::TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
}

pub fn widget_serve(listener: TcpListener, gen: u64) {
    let _ = listener.set_nonblocking(true);
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
    let mut last = std::time::Instant::now();
    loop {
        if WIDGET_GEN.load(Ordering::SeqCst) != gen {
            break; // switched off or restarted
        }
        match listener.accept() {
            Ok((stream, peer)) => {
                last = std::time::Instant::now();
                // (each on its own thread: one slow to send its request, or a big picture or sound on its way,
                // never holds up the rest; the docks gave up on a wait of a few seconds and said OmniPulse was gone)
                let _ = std::thread::Builder::new().name("widget request".into()).spawn(move || widget_handle(stream, peer, port));
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => // (looked for often while a page is asking: at 60 ms, what moves on one got about 12 pictures a second)
                std::thread::sleep(Duration::from_millis(if last.elapsed() < Duration::from_secs(2) { 10 } else { 60 })),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

/// The Desk Pet's page asks about 30 times a second: answered on the one connection for as long as it does, not on a
/// new one each time. Something else asked for on it is answered as usual, and closes it
fn pet_serve(mut stream: std::net::TcpStream, peer: std::net::SocketAddr, port: u16, mut live: bool) {
    let gen = WIDGET_GEN.load(Ordering::SeqCst);
    let _ = stream.set_nodelay(true);
    const ASK: &[u8] = b"GET /pet.json";
    let mut buf = [0u8; 8192];
    loop {
        let ask = CAT.lock().ok().and_then(|mut c| { c.1 = Some(std::time::Instant::now()); c.0 });
        let body = ask.map(|f| f(live)).unwrap_or_else(|| "{}".into());
        // (in one piece: in two, the second can wait on the first)
        let r = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\n{body}", body.len());
        if stream.write_all(r.as_bytes()).is_err() { return; }
        // (the next one: none in 2 seconds, and it's let go)
        let mut n = 0;
        loop {
            match stream.peek(&mut buf) { Ok(0) | Err(_) => return, Ok(k) => { if k == n { std::thread::sleep(Duration::from_millis(1)); } n = k; } }
            if WIDGET_GEN.load(Ordering::SeqCst) != gen { return; }
            if n >= ASK.len() && !buf.starts_with(ASK) { return widget_handle(stream, peer, port); }
            if let Some(end) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
                live = buf[..end].split(|b| *b == b'\r').next().is_some_and(|l| l.windows(6).any(|w| w == b"live=1"));
                if stream.read_exact(&mut buf[..end + 4]).is_err() { return; }
                break;
            }
            if n == buf.len() { return; }
        }
    }
}

/// One request to the widget server, answered (on a thread of its own)
fn widget_handle(mut stream: std::net::TcpStream, peer: std::net::SocketAddr, port: u16) {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut buf = vec![0u8; 8192];
                let mut n = stream.read(&mut buf).unwrap_or(0);
                // (a body longer than the first read (Bumper Rally's race, sent by its page): read to its length, 1 MB at most)
                if let Some(head_end) = buf[..n].windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..head_end]).to_lowercase();
                    let want = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0).min(1 << 20);
                    let total = head_end + 4 + want;
                    if total > buf.len() { buf.resize(total, 0); }
                    while n < total { match stream.read(&mut buf[n..total]) { Ok(0) | Err(_) => break, Ok(m) => n += m } }
                }
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let mut first = req.split_whitespace();
                let method = first.next().unwrap_or("GET").to_string();
                let target = first.next().unwrap_or("/").to_string();
                let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
                // another device (a bot elsewhere, through your router): only /alert, and only with the key
                if !peer.ip().is_loopback() {
                    let key = ALERT_KEY.lock().map(|k| k.clone()).unwrap_or_default();
                    let given = query_map(query).get("key").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
                    if path != "/alert" || key.is_empty() || given != key {
                        reply(&mut stream, "403 Forbidden", "application/json", json!({ "ok": false, "error": "Wrong or missing key." }).to_string().as_bytes());
                        return;
                    }
                }
                match path {
                    "/now.json" => {
                        let preview = query.split('&').any(|q| q == "preview=1");
                        let mut v = WIDGET_STATE.lock().ok().and_then(|g| g.clone()).unwrap_or_else(|| json!({ "playing": false }));
                        // (the preview: the settings being edited over it)
                        if preview {
                            if let (Some(o), Some(Value::Object(p))) = (v.as_object_mut(), PREVIEW.lock().ok().and_then(|g| g.clone())) { o.extend(p); }
                        }
                        if let Some(o) = v.as_object_mut() {
                            // (Name That Tune: what's playing kept from the stream while chat guesses it)
                            if !preview && TUNE_MASK.load(std::sync::atomic::Ordering::Relaxed) {
                                o.insert("title".into(), json!("Name That Tune"));
                                o.insert("artist".into(), json!("Guess the song in chat!"));
                                o.insert("artwork".into(), json!(""));
                                o.insert("requested_by".into(), json!(""));
                                // (the lyrics would give it away too)
                                if let Some(Value::Object(l)) = o.get_mut("lyrics") { l.insert("text".into(), json!([])); l.insert("key".into(), json!("tune")); }
                            }
                            o.insert("v".to_string(), Value::String(widget_version()));
                            o.insert("alerts".to_string(), Value::Array(ALERTS.lock().unwrap().iter().cloned().collect()));
                        }
                        reply(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    // (something shown on stream: a picture or video copied for it, by its name: never a place outside)
                    p if p.starts_with("/overlay/") => {
                        let name = &p[9..];
                        let safe = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.') && !name.starts_with('.');
                        let file = crate::data_dir().ok().map(|d| d.join("overlay-media").join(name)).filter(|f| safe && f.is_file());
                        match file.and_then(|f| std::fs::read(&f).ok().map(|b| (b, f))) {
                            Some((b, f)) => reply(&mut stream, "200 OK", media_type(&f), &b),
                            None => reply(&mut stream, "404 Not Found", "text/plain", b"Not found."),
                        }
                    }
                    // (OBS's docks: the chat, with its moderation; the activity feed, its alerts replayed)
                    "/dock/chat" | "/dock/mod" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::CHAT_HTML.as_bytes()),
                    p if p == "/chat" || p.strip_prefix("/chat/").is_some_and(|n| !n.is_empty() && n.len() < 4 && n.bytes().all(|b| b.is_ascii_digit())) => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::MULTICHAT_HTML.as_bytes()),
                    "/dock/activity" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::ACTIVITY_HTML.as_bytes()),
                    "/dock/info" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::INFO_HTML.as_bytes()),
                    // (the Music Dock: what's playing and the buttons for it)
                    "/dock/music" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::MUSIC_HTML.as_bytes()),
                    "/dock/music.json" => reply_own(&mut stream, "200 OK", "application/json", crate::docks::music_json().to_string().as_bytes()),
                    // (the Combined Dock, 1 and 2: the docks you pick in one, for an app with room for a dock or two)
                    "/dock/combined" | "/dock/combined2" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::COMBINED_HTML.as_bytes()),
                    "/dock/stats" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::STATS_HTML.as_bytes()),
                    "/dock/viewers" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::docks::VIEWERS_HTML.as_bytes()),
                    "/dock/viewers.json" => reply_own(&mut stream, "200 OK", "application/json", crate::docks::viewers_json().to_string().as_bytes()),
                    "/dock/chat.json" | "/dock/activity.json" => {
                        let asked = query_map(query);
                        let after = asked.get("after").and_then(|v| v.as_str().and_then(|a| a.parse().ok())).unwrap_or(0);
                        // (hl: the highlighted messages as the dock last had them, so they're only sent again when they change)
                        let hl_have = asked.get("hl").and_then(|v| v.as_str().and_then(|a| a.parse().ok()));
                        let v = if path == "/dock/chat.json" { crate::docks::chat_json(after, hl_have) } else { crate::docks::activity_json(after) };
                        reply_own(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    "/dock/emotes.json" => reply_own(&mut stream, "200 OK", "application/json", crate::emotes::json().to_string().as_bytes()),
                    "/dock/badges.json" => reply_own(&mut stream, "200 OK", "application/json", crate::badges::json().to_string().as_bytes()),
                    "/dock/settings.json" => {
                        let page = query_map(query).get("page").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
                        let preview = query.split('&').any(|q| q == "preview=1");
                        reply_own(&mut stream, "200 OK", "application/json", crate::docks::page_settings(&page, preview).to_string().as_bytes());
                    }
                    "/dock/do" => {
                        let body = req.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
                        let answer = if method != "POST" || !crate::docks::trusted(&req, port) { Err("only OmniPulse's own docks can".to_string()) } else {
                            serde_json::from_str::<Value>(body).map_err(|_| "that isn't JSON".to_string()).and_then(crate::docks::dock_do)
                        };
                        let (status, v) = match answer { Ok(m) => ("200 OK", json!({ "ok": true, "message": m })), Err(e) => ("400 Bad Request", json!({ "ok": false, "error": e })) };
                        reply_own(&mut stream, status, "application/json", v.to_string().as_bytes());
                    }
                    // (Mod View: its page, its state, its chat, and what it asks)
                    "/mod" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", crate::modsuite::MOD_HTML.as_bytes()),
                    "/creators-preview.json" => reply_own(&mut stream, "200 OK", "application/json", CREATORS_PREVIEW.lock().unwrap().clone().unwrap_or(json!({})).to_string().as_bytes()),
                    "/mod/state.json" => reply_own(&mut stream, "200 OK", "application/json", crate::modsuite::state_json().to_string().as_bytes()),
                    "/mod/chat.json" => {
                        let after = query_map(query).get("after").and_then(|v| v.as_str().and_then(|a| a.parse().ok())).unwrap_or(0);
                        reply_own(&mut stream, "200 OK", "application/json", crate::modsuite::chat_json(after).to_string().as_bytes());
                    }
                    "/mod/do" => {
                        let body = req.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
                        let answer = if method != "POST" || !crate::docks::trusted(&req, port) { Err("only OmniPulse's own pages can".to_string()) } else {
                            serde_json::from_str::<Value>(body).map_err(|_| "that isn't JSON".to_string()).and_then(crate::modsuite::mod_do)
                        };
                        let (status, v) = match answer { Ok(m) => ("200 OK", json!({ "ok": true, "message": m })), Err(e) => ("400 Bad Request", json!({ "ok": false, "error": e })) };
                        reply_own(&mut stream, status, "application/json", v.to_string().as_bytes());
                    }
                    "/hud" => reply(&mut stream, "200 OK", "text/html; charset=utf-8", HUD_HTML.as_bytes()),
                    // (Bumper Rally: its page (its own, as the docks are, so it can tell OmniPulse who won), and when to start)
                    "/rally" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", RALLY_HTML.as_bytes()),
                    "/rally/state.json" => {
                        let v = rally_state(query.split('&').any(|q| q == "snap=1"));
                        reply_own(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    // (the copy running the race, saying what's happening; the pop-out's buttons)
                    "/rally/live" | "/rally/poke" => {
                        let body = req.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
                        let asked = if method != "POST" || !crate::docks::trusted(&req, port) { None } else { serde_json::from_str::<Value>(body).ok() };
                        let v = match (asked, path) {
                            (Some(a), "/rally/live") => json!({ "host": rally_live(a["id"].as_str().unwrap_or(""), a["snap"].clone()) }),
                            (Some(a), _) if matches!(a["what"].as_str(), Some("go" | "boost" | "stop")) => { rally_poke(a["what"].as_str().unwrap_or("")); json!({ "ok": true }) }
                            _ => json!({ "ok": false }),
                        };
                        reply_own(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    // (Chat Pinball: its page (its own, so it can tell OmniPulse the score), the presses and the plunger)
                    "/pinball" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", PINBALL_HTML.as_bytes()),
                    "/pinball/state.json" => {
                        let v = pinball_state(query.split('&').any(|q| q == "snap=1"));
                        reply_own(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    "/pinball/live" | "/pinball/poke" => {
                        let body = req.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
                        let asked = if method != "POST" || !crate::docks::trusted(&req, port) { None } else { serde_json::from_str::<Value>(body).ok() };
                        let v = match (asked, path) {
                            (Some(a), "/pinball/live") => json!({ "host": pinball_live(a["id"].as_str().unwrap_or(""), a["snap"].clone()) }),
                            (Some(a), _) if matches!(a["what"].as_str(), Some("go" | "stop" | "pull" | "launch")) => { pinball_poke(a["what"].as_str().unwrap_or("")); json!({ "ok": true }) }
                            _ => json!({ "ok": false }),
                        };
                        reply_own(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    "/plunge" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", PLUNGE_HTML.as_bytes()),
                    "/pancake" => reply_own(&mut stream, "200 OK", "text/html; charset=utf-8", PANCAKE_HTML.as_bytes()),
                    "/play/state.json" => {
                        let game = query.split('&').find_map(|q| q.strip_prefix("g=")).unwrap_or("");
                        let v = play_state(game, query.split('&').any(|q| q == "snap=1"));
                        reply_own(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    "/play/live" => {
                        let body = req.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
                        let asked = if method != "POST" || !crate::docks::trusted(&req, port) { None } else { serde_json::from_str::<Value>(body).ok() };
                        let v = match asked { Some(a) => json!({ "host": play_live(a["g"].as_str().unwrap_or(""), a["id"].as_str().unwrap_or(""), a["snap"].clone()) }), None => json!({ "ok": false }) };
                        reply_own(&mut stream, "200 OK", "application/json", v.to_string().as_bytes());
                    }
                    "/scene" => reply(&mut stream, "200 OK", "text/html; charset=utf-8", SCENE_HTML.as_bytes()),
                    "/see.js" => reply(&mut stream, "200 OK", "text/javascript; charset=utf-8", SEE_JS.as_bytes()),
                    "/frames.js" => reply(&mut stream, "200 OK", "text/javascript; charset=utf-8", FRAMES_JS.as_bytes()),
                    "/panels" => reply(&mut stream, "200 OK", "text/html; charset=utf-8", PANELS_HTML.as_bytes()),
                    p if p == "/cam" || p.starts_with("/cam/") => reply(&mut stream, "200 OK", "text/html; charset=utf-8", CAM_HTML.as_bytes()),
                    "/socials" | "/socials.html" | "/sponsors" => reply(&mut stream, "200 OK", "text/html; charset=utf-8", SOCIALS_HTML.as_bytes()),
                    p if p.starts_with("/goals/") && p.len() < 24 => reply(&mut stream, "200 OK", "text/html; charset=utf-8", SUITE_HTML.as_bytes()),
                    "/goals" | "/timer" | "/latest-follow" | "/latest-sub" | "/raid" | "/hype" | "/voteskip" | "/wheel" | "/leaderboard" | "/emotes" | "/tune" | "/credits" | "/answers" | "/games" | "/games/full" | "/games/fx" | "/quotes" => reply(&mut stream, "200 OK", "text/html; charset=utf-8", SUITE_HTML.as_bytes()),
                    // (the GPU visualiser for OBS: its page, its scenes, the sound's latest frame (asking for it
                    // keeps the app reading the sound), and the cover)
                    p if p == "/vis" || p.strip_prefix("/vis/").is_some_and(|n| !n.is_empty() && n.len() < 20 && n.bytes().all(|b| b.is_ascii_lowercase())) => {
                        reply(&mut stream, "200 OK", "text/html; charset=utf-8", VIS_HTML.as_bytes());
                    }
                    "/vis/scenes.json" => {
                        let s = VIS.lock().map(|v| v.scenes.clone()).unwrap_or_default();
                        reply(&mut stream, "200 OK", "application/json", if s.is_empty() { b"{\"scenes\":{}}".to_vec() } else { s.into_bytes() }.as_slice());
                    }
                    // (the pets drifting behind yours in the galaxy)
                    "/vis/pets.json" => reply(&mut stream, "200 OK", "application/json", VIS_PETS.get().map_or_else(|| "[]".to_string(), |f| f()).as_bytes()),
                    "/vis/frame.json" => {
                        let body = VIS.lock().map(|mut v| {
                            v.asked = Some(std::time::Instant::now());
                            format!(r#"{{"playing":{},"offset":{},"art":{},"opts":{},"frame":{}}}"#, v.playing, v.offset, v.art_n, if v.opts.is_empty() { "{}" } else { &v.opts }, if v.frame.is_empty() { "null" } else { &v.frame })
                        }).unwrap_or_else(|_| "{}".into());
                        reply(&mut stream, "200 OK", "application/json", body.as_bytes());
                    }
                    "/vis/art.png" => {
                        let png = VIS.lock().map(|v| v.art.clone()).unwrap_or_default();
                        if png.is_empty() { reply(&mut stream, "404 Not Found", "text/plain", b"No cover yet") } else { reply(&mut stream, "200 OK", "image/png", &png) }
                    }
                    // (the Desk Pet: its page, and how things are now. For this PC's own pages only)
                    "/pet" => reply(&mut stream, "200 OK", "text/html; charset=utf-8", CAT_HTML.as_bytes()),
                    "/pet.json" => return pet_serve(stream, peer, port, query.contains("live=1")),
                    "/levels.json" => {
                        let v = LEVELS.lock().map(|g| g.clone()).unwrap_or_default();
                        reply_own(&mut stream, "200 OK", "application/json", serde_json::to_string(&v).unwrap_or_else(|_| "[]".into()).as_bytes());
                    }
                    p if p == "/lyrics" || p == "/lyrics.html" || p.strip_prefix("/lyrics/").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => {
                        reply(&mut stream, "200 OK", "text/html; charset=utf-8", LYRICS_HTML.as_bytes());
                    }
                    // (the widget; its other outputs (/2, /3...), each in a look of its own; and the alerts alone: one
                    // page, each as its address says)
                    p if p == "/" || p == "/index.html" || p == "/alerts" || (p.len() > 1 && p.len() < 5 && p[1..].bytes().all(|b| b.is_ascii_digit())) => {
                        reply(&mut stream, "200 OK", "text/html; charset=utf-8", WIDGET_HTML.replace("__WIDGET_VERSION__", &widget_version()).as_bytes());
                    }
                    // an alert: GET with ?type=&user=&amount=&message=, or POST with those as JSON
                    // or a form; the reply says what was understood
                    "/alert" => {
                        if method == "OPTIONS" {
                            reply(&mut stream, "204 No Content", "text/plain", b"");
                            return;
                        }
                        let mut fields = query_map(query);
                        if method == "POST" {
                            let body = req.split_once("\r\n\r\n").map(|x| x.1).unwrap_or("");
                            match serde_json::from_str::<Value>(body) {
                                Ok(Value::Object(o)) => fields.extend(o.into_iter().map(|(k, v)| (k.to_lowercase(), v))),
                                _ => fields.extend(query_map(body.trim())),
                            }
                        }
                        match alert_push(&fields) {
                            Ok(a) => reply(&mut stream, "200 OK", "application/json", json!({ "ok": true, "alert": a }).to_string().as_bytes()),
                            Err(e) => reply(&mut stream, "400 Bad Request", "application/json", json!({ "ok": false, "error": e }).to_string().as_bytes()),
                        }
                    }
                    // the page is showing an alert: the app plays a musical one's sound
                    "/shown" => {
                        let kind = query_map(query).get("type").and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
                        if kind_ok(&kind) {
                            if let Some(h) = ON_SHOWN.lock().ok().and_then(|h| h.clone()) {
                                h(&kind);
                            }
                        }
                        reply(&mut stream, "204 No Content", "text/plain", b"");
                    }
                    // an alert's sound, picture or collage picture
                    p if p.starts_with("/sound/") || p.starts_with("/image/") || p.starts_with("/collage/") => {
                        let (slot, kind) = p[1..].split_once('/').unwrap_or(("", ""));
                        match kind_ok(kind).then(|| media_file(kind, slot)).flatten().and_then(|f| std::fs::read(&f).ok().map(|b| (f, b))) {
                            Some((f, bytes)) => reply(&mut stream, "200 OK", media_type(&f), &bytes),
                            None => reply(&mut stream, "404 Not Found", "text/plain", b"Nothing there"),
                        }
                    }
                    _ => reply(&mut stream, "404 Not Found", "text/plain", b"Not found"),
                }
}

/// The settings page's preview (the app's pop-out): what's on the page so far, unsaved, over the widget's
/// state, for a page asking with ?preview=1. None: no page open, the state as it is
static PREVIEW: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);
/// The Suite's creators (the Webcam Overlay, the HUD frames) as they are on their settings pages, changes not saved
/// yet among them: for their live previews in the app ({ list: [...] }; /creators-preview.json)
static CREATORS_PREVIEW: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);
pub fn creators_preview_set(v: Option<Value>) { *CREATORS_PREVIEW.lock().unwrap() = v; }

pub fn preview_set(v: Option<Value>) {
    if let Ok(mut p) = PREVIEW.lock() { *p = v; }
}

pub fn preview_on() -> bool {
    PREVIEW.lock().map(|p| p.is_some()).unwrap_or(false)
}

/// remote: bots on other devices may send alerts too (they need key); otherwise only this PC is heard
/// The running server's port, whether it's open to other devices, its key, and its generation
static SERVING: Mutex<Option<(u16, bool, String, u64)>> = Mutex::new(None);

pub fn widget_start(port: u16, remote: bool, key: &str) -> Result<String, String> {
    // (already running as asked: left running, so the docks and widgets in OBS never lose it for a moment)
    if SERVING.lock().ok().and_then(|s| s.clone()).is_some_and(|(p, r, k, g)| p == port && r == remote && k == key && g == WIDGET_GEN.load(Ordering::SeqCst)) {
        return Ok(format!("http://127.0.0.1:{port}/"));
    }
    // Stops any earlier server first
    let gen = WIDGET_GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if let Ok(mut k) = ALERT_KEY.lock() {
        *k = if remote { key.to_string() } else { String::new() };
    }
    let host = if remote { "0.0.0.0" } else { "127.0.0.1" };
    let mut last_err = String::new();
    for _ in 0..15 {
        match TcpListener::bind((host, port)) {
            Ok(listener) => {
                if let Ok(mut s) = SERVING.lock() { *s = Some((port, remote, key.to_string(), gen)); }
                std::thread::spawn(move || widget_serve(listener, gen));
                return Ok(format!("http://127.0.0.1:{port}/"));
            }
            Err(e) => {
                last_err = e.to_string();
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    Err(format!("Port {port} is in use or blocked ({last_err}). Try another port."))
}

pub fn widget_stop() {
    WIDGET_GEN.fetch_add(1, Ordering::SeqCst);
}

/// The music's levels, 0 to 1, low to high (the app's, while the Equaliser design is in use): /levels.json
pub static LEVELS: Mutex<Vec<f32>> = Mutex::new(Vec::new());

pub fn set_levels(v: Vec<f32>) {
    if let Ok(mut g) = LEVELS.lock() { *g = v; }
}

/// The GPU visualiser for OBS (/vis): the scenes (from the app, as JSON), the sound's latest frame, whether
/// something's playing, how far behind viewers hear it (the OmniPulse Offset's delay, ms), the cover (PNG, and
/// a count that's new with each), and when the page last asked for a frame
#[derive(Default)]
pub struct Vis { pub scenes: String, pub opts: String, pub frame: String, pub playing: bool, pub offset: i64, pub art: Vec<u8>, pub art_n: u64, pub asked: Option<std::time::Instant> }

/// The pets that drift past in the galaxy, as a list of pictures: drawn by the app, the first time a page asks
pub static VIS_PETS: std::sync::OnceLock<fn() -> String> = std::sync::OnceLock::new();

pub static VIS: Mutex<Vis> = Mutex::new(Vis { scenes: String::new(), opts: String::new(), frame: String::new(), playing: false, offset: 0, art: Vec::new(), art_n: 0, asked: None });

/// The Desk Pet (/pet): who tells its page how things are now (the app), and when it last asked
static CAT: Mutex<(Option<fn(bool) -> String>, Option<std::time::Instant>)> = Mutex::new((None, None));
pub fn cat_reader(f: fn(bool) -> String) { if let Ok(mut c) = CAT.lock() { c.0 = Some(f); } }
/// Whether its page is open somewhere: asked for in the last few seconds
pub fn cat_wanted() -> bool { CAT.lock().ok().and_then(|c| c.1).is_some_and(|t| t.elapsed().as_secs() < 4) }

/// Whether OBS has the visualiser up: a frame asked for in the last few seconds
pub fn vis_wanted() -> bool { VIS.lock().ok().and_then(|v| v.asked).is_some_and(|t| t.elapsed().as_secs() < 4) }

pub fn widget_update(state: Value) {
    if let Ok(mut g) = WIDGET_STATE.lock() {
        *g = Some(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Connections that send nothing (a browser's opened ahead of time) don't hold up a dock's request: each
    /// is answered on a thread of its own (the Chat Dock said "Can't reach OmniPulse" while they waited)
    #[test]
    fn a_silent_connection_never_holds_up_the_rest() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let gen = WIDGET_GEN.load(Ordering::SeqCst);
        std::thread::spawn(move || widget_serve(listener, gen));
        let idle: Vec<std::net::TcpStream> = (0..6).map(|_| std::net::TcpStream::connect(("127.0.0.1", port)).unwrap()).collect();
        std::thread::sleep(Duration::from_millis(150));
        let t = std::time::Instant::now();
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(b"GET /dock/activity.json?after=0 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut got = String::new();
        let _ = s.read_to_string(&mut got);
        assert!(got.starts_with("HTTP/1.1 200"), "{got}");
        assert!(t.elapsed() < Duration::from_millis(1000), "took {:?}", t.elapsed());
        drop(idle);
    }

    /// The Desk Pet's page asks again and again on one connection, and something else asked for on it is still answered
    #[test]
    fn the_pet_is_answered_on_one_connection() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let gen = WIDGET_GEN.load(Ordering::SeqCst);
        std::thread::spawn(move || widget_serve(listener, gen));
        let mut s = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let t = std::time::Instant::now();
        for _ in 0..20 {
            s.write_all(b"GET /pet.json?live=1 HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
            let mut buf = [0u8; 4096];
            let n = s.read(&mut buf).unwrap();
            let got = String::from_utf8_lossy(&buf[..n]).to_string();
            assert!(got.starts_with("HTTP/1.1 200") && got.contains("keep-alive") && got.ends_with("{}"), "{got}");
        }
        assert!(t.elapsed() < Duration::from_millis(1000), "took {:?}", t.elapsed());
        s.write_all(b"GET /pet HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut got = String::new();
        let _ = s.read_to_string(&mut got);
        assert!(got.starts_with("HTTP/1.1 200") && got.contains("<!doctype html>"));
    }

    #[test]
    fn web_request_fields_are_read() {
        assert_eq!(url_decode("a%20b+c%26d"), "a b c&d");
        assert_eq!(url_decode("100%"), "100%");
        let m = query_map("type=Cheer&user=Ninja%20Fan&amount=500&message=gg+wp");
        let a = alert_push(&m).unwrap();
        assert_eq!((a["type"].as_str(), a["user"].as_str(), a["amount"].as_str(), a["message"].as_str()), (Some("bits"), Some("Ninja Fan"), Some("500"), Some("gg wp")));
        assert!(alert_push(&query_map("type=raidd&user=x")).is_err());
        assert_eq!(alert_push(&query_map("type=host&user=x&amount=12")).unwrap()["type"], "raid");
        // a custom alert works once the app has said it exists
        assert!(alert_push(&query_map("type=hydrate")).is_err());
        widget_update(json!({ "alerts_cfg": { "custom": ["hydrate"], "variants": { "raid_2": { "of": "raid" } } } }));
        assert_eq!(alert_push(&query_map("type=Hydrate&user=Me")).unwrap()["type"], "hydrate");
        // a variant, asked for by its own name: its event, shown as that one; never as another alert's
        let v = alert_push(&query_map("type=raid_2&user=Me")).unwrap();
        assert_eq!((v["type"].as_str(), v["look"].as_str()), (Some("raid"), Some("raid_2")));
        assert_eq!(alert_push(&query_map("type=follow&user=Me&look=raid_2")).unwrap()["look"], "");
        assert!(kind_ok("hydrate_2") && !kind_ok("../x") && !kind_ok("Ab"));
    }
}

#[cfg(test)]
mod overlay_tests {
    use super::*;
    #[test]
    fn what_is_shown_on_stream_goes_with_the_alerts() {
        let m = |v: Value| v.as_object().unwrap().clone();
        assert!(overlay_push(&m(json!({ "text": " " }))).is_err());
        let a = overlay_push(&m(json!({ "text": "Hi", "image": "file:///C:/x.png", "video": "/overlay/ab.mp4", "place": "top", "seconds": 500 }))).unwrap();
        assert_eq!((a["type"].as_str(), a["image"].as_str(), a["video"].as_str(), a["place"].as_str(), a["seconds"].as_f64()), (Some("show"), Some(""), Some("/overlay/ab.mp4"), Some("top"), Some(120.0)));
        assert!(ALERTS.lock().unwrap().iter().any(|x| x["id"] == a["id"]));
        assert!(overlay_media("C:/Windows/notepad.exe", false).is_err());
    }
}
