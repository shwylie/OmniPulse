// OBS docks (View > Docks > Custom Browser Docks), served by the Stream Widget's server: the chat as the
// chatbot hears it (Twitch and Kick), each message with its moderation buttons, and an activity feed of
// what happened on stream (follows, subs, bits, raids, rewards...), each kind shown or hidden, each alert
// replayed. What the docks ask for (a ban, a message, an action run again) goes to the app, which hands it
// to the chatbot; what it answers comes back as a notice in the chat dock.

use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicU64, Ordering},
    sync::Mutex,
};

pub const CHAT_HTML: &str = include_str!("../widget/dock-chat.html");
pub const ACTIVITY_HTML: &str = include_str!("../widget/dock-activity.html");
pub const INFO_HTML: &str = include_str!("../widget/dock-info.html");
pub const MUSIC_HTML: &str = include_str!("../widget/dock-music.html");
/// The Combined Dock: the docks you pick, stacked and in tabs, at one address (two of them: /dock/combined, /dock/combined2)
pub const COMBINED_HTML: &str = include_str!("../widget/dock-combined.html");
/// This session's numbers: live or not, uptime, viewers, followers and subs, on each platform
pub const STATS_HTML: &str = include_str!("../widget/dock-stats.html");
/// Who's watching: the chatbot's viewer list (Twitch's chatters, and who's chatted on Kick and YouTube)
pub const VIEWERS_HTML: &str = include_str!("../widget/dock-viewers.html");
/// The multichat, on stream: the same chat, see-through, for a Browser source
pub const MULTICHAT_HTML: &str = include_str!("../widget/multichat.html");

const CHAT_KEPT: usize = 300;
const ACTIVITY_KEPT: usize = 250;

static CHAT: Mutex<VecDeque<Value>> = Mutex::new(VecDeque::new());
static CHAT_N: AtomicU64 = AtomicU64::new(0);
/// The activity feed (kept in <data>/activity.json, so it's there after a restart): None until read
static ACTIVITY: Mutex<Option<VecDeque<Value>>> = Mutex::new(None);
static ACTIVITY_N: AtomicU64 = AtomicU64::new(0);

/// Told what a dock asks for that only the chatbot can do: { do: "delete" | "timeout" | "ban" | "unban" | "say" | "rerun", ... }
pub type DockHandler = std::sync::Arc<dyn Fn(Value) + Send + Sync>;
static ON_DOCK: Mutex<Option<DockHandler>> = Mutex::new(None);
pub fn set_dock_handler(f: DockHandler) {
    if let Ok(mut h) = ON_DOCK.lock() { *h = Some(f); }
}

/// The Music Dock's: what's playing, its place, your volume (0 to 100) and whether it's liked, as the app
/// last said (it says so each time what's playing moves on, about every second)
static MUSIC: Mutex<Option<Value>> = Mutex::new(None);
pub fn music_set(v: Value) { if let Ok(mut m) = MUSIC.lock() { *m = Some(v); } }
pub fn music_json() -> Value { MUSIC.lock().ok().and_then(|m| m.clone()).unwrap_or_else(|| json!({ "playing": false })) }

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

// ---------- catching up: messages highlighted until they're dismissed (a priority viewer's, or one a
// moderator flagged), kept apart from the chat so one that's scrolled out of it is still there ----------
const HL_KEPT: usize = 50;
static HL: Mutex<Vec<Value>> = Mutex::new(Vec::new());
static HL_N: AtomicU64 = AtomicU64::new(1);

/// The Chat Dock's settings as they're kept (its Suite page): the priority viewers, whether moderators can
/// flag, where commands go
fn chat_opt() -> Value {
    PAGE_SETTINGS.lock().unwrap().as_ref().map(|a| a["chat"].clone()).unwrap_or(Value::Null)
}

/// The names in a typed list ("Ann, @bob carol"): lower case, without the @
pub fn names_in(list: &str) -> Vec<String> {
    list.split(|c: char| c == ',' || c == ';' || c.is_whitespace()).map(|n| n.trim().trim_start_matches('@').to_lowercase()).filter(|n| !n.is_empty()).collect()
}

/// A moderator's "!flag": who it names ("" when it names no one: a reply says which message itself). None:
/// the words aren't a flag. A reply's words may start with who it answers ("@ann !flag"); "!flag @ann" and
/// "!flag ann" name them outright
pub fn flag_ask(text: &str) -> Option<String> {
    let mut words = text.split_whitespace().peekable();
    let mut answered = None;
    if let Some(w) = words.peek().filter(|w| w.starts_with('@')) { answered = Some(w.trim_start_matches('@').to_lowercase()); words.next(); }
    if !words.next()?.eq_ignore_ascii_case("!flag") { return None; }
    let named = words.next().map(|w| w.trim_start_matches('@').to_lowercase()).filter(|w| !w.is_empty());
    Some(named.or(answered).unwrap_or_default())
}

/// Whether a message is a moderator's or the streamer's, by its badges (Twitch's and Kick's names for them)
fn from_a_mod(m: &Value) -> bool {
    m["badges"].as_array().map(|b| b.iter().any(|x| matches!(x.as_str(), Some("moderator" | "broadcaster" | "lead_moderator")))).unwrap_or(false)
}

/// What a message that's just come in is, for catching up
#[derive(Debug, PartialEq)]
pub enum Heard {
    /// chat, as any other
    Plain,
    /// from one of your priority viewers: highlighted
    Priority,
    /// a moderator's flag that found its message: that message (as it's kept) is highlighted, and the flag
    /// itself isn't shown. With the moderator's name
    Flag(Value, String),
}

/// (`opt`: the Chat Dock's settings; `chat`: the chat so far, oldest first)
pub fn heard<'a>(opt: &Value, chat: impl DoubleEndedIterator<Item = &'a Value>, m: &Value) -> Heard {
    if m.get("notice").is_some() { return Heard::Plain; }
    let text = m["text"].as_str().unwrap_or("");
    let same = |a: &Value, b: &str| a.as_str().map(|a| a.eq_ignore_ascii_case(b)).unwrap_or(false);
    // (flagging is off until it's turned on, and only a moderator's or your own counts)
    if opt["flags"] == true && from_a_mod(m) {
        if let Some(name) = flag_ask(text) {
            let reply = m["replyTo"].as_str().unwrap_or("");
            let mut theirs = chat.rev().filter(|x| x["platform"] == m["platform"] && x.get("notice").is_none() && x["gone"] != true);
            let found = if !reply.is_empty() { theirs.find(|x| x["id"] == reply) }
                else if !name.is_empty() { theirs.find(|x| x["self"] != true && (same(&x["login"], &name) || same(&x["user"], &name))) }
                else { None };
            if let Some(x) = found { return Heard::Flag(x.clone(), m["user"].as_str().or(m["login"].as_str()).unwrap_or("a moderator").to_string()); }
        }
        return Heard::Plain;
    }
    if m["self"] == true || opt["prioOn"] == false { return Heard::Plain; }
    // (a command isn't something to answer: with commands out of the chat, a priority viewer's isn't highlighted)
    if text.trim_start().starts_with('!') && matches!(opt["cmds"].as_str(), Some("column" | "hide")) { return Heard::Plain; }
    let names = names_in(opt["prio"].as_str().unwrap_or(""));
    let has = |k: &str| m[k].as_str().map(|v| names.contains(&v.to_lowercase())).unwrap_or(false);
    if !names.is_empty() && (has("login") || has("user")) { Heard::Priority } else { Heard::Plain }
}

/// A message put among the highlighted ("priority" or "flag", and who flagged it): once each, a flag over a
/// priority highlight; the oldest let go past the most kept. Whether anything changed
fn hl_put(list: &mut Vec<Value>, m: &Value, kind: &str, by: &str) -> bool {
    let mut e = m.clone();
    e["hl"] = json!(kind);
    e["hlBy"] = json!(by);
    if let Some(have) = list.iter_mut().find(|x| x["n"] == m["n"]) {
        if have["hl"] == kind && have["hlBy"] == by { return false; }
        // (a priority viewer's message, then flagged: the flag is what it says)
        if kind != "flag" && have["hl"] == "flag" { return false; }
        *have = e;
        return true;
    }
    list.push(e);
    while list.len() > HL_KEPT { list.remove(0); }
    true
}

/// One dismissed (by its number), or the oldest (None). Whether there was one
fn hl_drop(list: &mut Vec<Value>, n: Option<u64>) -> bool {
    let at = match n { Some(n) => list.iter().position(|x| x["n"].as_u64() == Some(n)), None => (!list.is_empty()).then_some(0) };
    at.map(|i| { list.remove(i); }).is_some()
}

/// A highlighted message dismissed: that one, or the oldest (the Stream Deck key's and the hotkey's)
pub fn hl_dismiss(n: Option<u64>) -> bool {
    let done = hl_drop(&mut HL.lock().unwrap(), n);
    if done { HL_N.fetch_add(1, Ordering::SeqCst); }
    done
}

/// Every highlighted message dismissed: how many there were
pub fn hl_clear() -> usize {
    let mut l = HL.lock().unwrap();
    let n = l.len();
    l.clear();
    if n > 0 { HL_N.fetch_add(1, Ordering::SeqCst); }
    n
}

/// How many messages are highlighted now
pub fn hl_count() -> usize { HL.lock().unwrap().len() }

/// A chat message (the chatbot's: platform, id, user, login, userId, color, badges, text, emotes, self, and
/// replyTo, the id of the message it answers), or a notice. What it highlighted, if anything: "priority" (it's
/// from a priority viewer) or "flag" (it's a moderator's flag, and the message it's for is highlighted)
pub fn chat_push(mut v: Value) -> Option<&'static str> {
    let Some(o) = v.as_object_mut() else { return None };
    if let Some(t) = o.get("text").and_then(|t| t.as_str()) { let t: String = t.chars().take(600).collect(); o.insert("text".into(), json!(t)); }
    // (their badges from outside the stream: looked up for them)
    if let (Some(p), Some(id)) = (o.get("platform").and_then(|x| x.as_str()), o.get("userId").and_then(|x| x.as_str())) { crate::badges::seen(p, id); }
    let opt = chat_opt();
    let mut q = CHAT.lock().unwrap();
    let what = heard(&opt, q.iter(), &v);
    if let Heard::Flag(m, by) = &what {
        if hl_put(&mut HL.lock().unwrap(), m, "flag", by) { HL_N.fetch_add(1, Ordering::SeqCst); }
        return Some("flag");
    }
    v["n"] = json!(CHAT_N.fetch_add(1, Ordering::SeqCst) + 1);
    v["ts"] = json!(now_ms());
    if what == Heard::Priority {
        v["hl"] = json!("priority");
        if hl_put(&mut HL.lock().unwrap(), &v, "priority", "") { HL_N.fetch_add(1, Ordering::SeqCst); }
    }
    q.push_back(v);
    while q.len() > CHAT_KEPT { q.pop_front(); }
    (what == Heard::Priority).then_some("priority")
}

/// Whether the chat from before OmniPulse opened is wanted (the Chat Dock's switch; on until it's turned off)
pub fn past_wanted() -> bool { chat_opt()["past"] != false }

/// Chat from before OmniPulse opened (or from while it was cut off), as its platform still has it: each message as
/// chat_push takes it, with its own time (ts). Put in where it belongs, once each, marked `past`: it's to be read, not
/// news, so nothing's highlighted or sounded for it. How many were new
pub fn chat_past(list: &[Value]) -> usize {
    let mut q = CHAT.lock().unwrap();
    let mut new: Vec<Value> = list.iter().filter(|m| m["id"].as_str().is_some_and(|i| !i.is_empty()) && m["ts"].as_u64().is_some_and(|t| t > 0)).cloned().collect();
    new.sort_by_key(|m| m["ts"].as_u64());
    let mut n = 0;
    for mut v in new {
        if q.iter().any(|m| m["platform"] == v["platform"] && m["id"] == v["id"]) { continue; }
        let t: String = v["text"].as_str().unwrap_or("").chars().take(600).collect();
        v["text"] = json!(t);
        if let (Some(p), Some(id)) = (v["platform"].as_str(), v["userId"].as_str()) { crate::badges::seen(p, id); }
        v["past"] = json!(true);
        v["n"] = json!(CHAT_N.fetch_add(1, Ordering::SeqCst) + 1);
        let at = q.iter().position(|m| m["ts"].as_u64() > v["ts"].as_u64()).unwrap_or(q.len());
        q.insert(at, v);
        n += 1;
    }
    while q.len() > CHAT_KEPT { q.pop_front(); }
    n
}

/// Something the chat dock should say (what a moderation button did, or why it couldn't)
pub fn notice(text: &str) {
    chat_push(json!({ "notice": text.chars().take(300).collect::<String>() }));
}

/// Messages taken down: one (its id), all of a viewer's (their login), or the whole chat (neither)
pub fn chat_gone(platform: &str, msg_id: &str, login: &str) {
    let mut q = CHAT.lock().unwrap();
    for m in q.iter_mut().filter(|m| m["platform"] == platform && m.get("notice").is_none()) {
        let hit = if !msg_id.is_empty() { m["id"] == msg_id } else if !login.is_empty() { m["login"].as_str().map(|l| l.eq_ignore_ascii_case(login)).unwrap_or(false) } else { true };
        if hit { m["gone"] = json!(true); }
    }
    // (a message taken down isn't one to answer: no longer highlighted)
    let gone: Vec<&Value> = q.iter().filter(|m| m["gone"] == true).map(|m| &m["n"]).collect();
    let mut hl = HL.lock().unwrap();
    let before = hl.len();
    hl.retain(|x| !gone.contains(&&x["n"]));
    if hl.len() != before { HL_N.fetch_add(1, Ordering::SeqCst); }
}

static VIEWERS: Mutex<Option<Value>> = Mutex::new(None);

/// The viewer list, as the chatbot last sent it
pub fn viewers_set(v: Value) {
    if let Ok(mut x) = VIEWERS.lock() { *x = Some(v); }
}

/// The viewer list for its dock (none yet: an empty one, so the dock says the chatbot isn't sending one)
pub fn viewers_json() -> Value {
    VIEWERS.lock().ok().and_then(|x| x.clone()).unwrap_or_else(|| json!({ "rows": [], "platforms": {}, "at": 0 }))
}

/// The chat dock's poll: the messages after the last it has, and which of all it has are now gone. And the
/// highlighted messages, when they aren't as the dock last had them (`hl_have`: the count it was given then)
pub fn chat_json(after: u64, hl_have: Option<u64>) -> Value {
    let q = CHAT.lock().unwrap();
    let items: Vec<&Value> = q.iter().filter(|m| m["n"].as_u64().unwrap_or(0) > after).collect();
    let gone: Vec<&Value> = q.iter().filter(|m| m["gone"] == true).map(|m| &m["n"]).collect();
    let mut j = json!({ "items": items, "gone": gone, "last": CHAT_N.load(Ordering::SeqCst) });
    let hl = HL.lock().unwrap();
    let n = HL_N.load(Ordering::SeqCst);
    j["hln"] = json!(n);
    if hl_have != Some(n) { j["hl"] = json!(*hl); }
    j
}

fn activity_file() -> Option<std::path::PathBuf> {
    crate::data_dir().ok().map(|d| d.join("activity.json"))
}

fn with_activity<T>(f: impl FnOnce(&mut VecDeque<Value>) -> T) -> T {
    let mut g = ACTIVITY.lock().unwrap();
    if g.is_none() {
        let list: VecDeque<Value> = activity_file().filter(|_| !cfg!(test)).and_then(|p| std::fs::read(p).ok()).and_then(|b| serde_json::from_slice::<Vec<Value>>(&b).ok()).unwrap_or_default().into();
        let top = list.iter().filter_map(|x| x["n"].as_u64()).max().unwrap_or(0);
        ACTIVITY_N.fetch_max(top, Ordering::SeqCst);
        *g = Some(list);
    }
    f(g.as_mut().unwrap())
}

fn activity_save(list: &VecDeque<Value>) {
    // (never a test's: the feed on this PC is the user's)
    if cfg!(test) || std::env::var_os("OMNIPULSE_SELFTEST").is_some() { return; }
    if let Some(p) = activity_file() {
        let _ = std::fs::write(p, serde_json::to_vec(&list.iter().collect::<Vec<_>>()).unwrap_or_default());
    }
}

/// Something that happened on stream: { type, platform, user, amount, message, ... }, with its alert (to
/// replay) if it had one, and from the chatbot (its actions can run again) or not
pub fn activity_push(mut v: Value) {
    if !v.is_object() { return; }
    with_activity(|list| {
        v["n"] = json!(ACTIVITY_N.fetch_add(1, Ordering::SeqCst) + 1);
        v["ts"] = json!(now_ms());
        // (one that takes the place of others: an ad's warning the last warning's, the ad itself both)
        if let Some(gone) = v["replaces"].as_array().map(|g| g.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>()).filter(|g| !g.is_empty()) {
            list.retain(|x| !gone.iter().any(|g| x["type"].as_str() == Some(g.as_str())));
        }
        list.push_back(v);
        while list.len() > ACTIVITY_KEPT { list.pop_front(); }
        activity_save(list);
    });
}

pub fn activity_json(after: u64) -> Value {
    with_activity(|list| json!({ "items": list.iter().filter(|x| x["n"].as_u64().unwrap_or(0) > after).collect::<Vec<_>>(), "last": ACTIVITY_N.load(Ordering::SeqCst) }))
}

/// The docks' and the Multichat Overlay's settings, as OmniPulse keeps them (its Suite page): each page's by
/// its name ("chat", "activity", "multichat", "multichat2"...), and a count that goes up with each change, so a
/// page knows when to take them again
static PAGE_SETTINGS: Mutex<Option<Value>> = Mutex::new(None);
static PAGE_SETTINGS_N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn page_settings_set(all: Value) {
    *PAGE_SETTINGS.lock().unwrap() = Some(all);
    PAGE_SETTINGS_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The app theme's look, for the docks to follow: its colours (bg, panel, line, text, muted, accent), whether
/// it's light, its headings' font and whether its corners are rounded
static APP_THEME: Mutex<Value> = Mutex::new(Value::Null);

pub fn app_theme_set(t: Value) { *APP_THEME.lock().unwrap() = t; }

/// A page's settings as they're being changed on its settings page, not saved yet: for the preview there
/// (the page asked for with ?preview=1), never for the dock in OBS
static PAGE_PREVIEW: Mutex<Option<(String, Value)>> = Mutex::new(None);
static PAGE_PREVIEW_N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1_000_000);

pub fn page_preview_set(v: Option<(String, Value)>) {
    let mut g = PAGE_PREVIEW.lock().unwrap();
    if *g != v { *g = v; PAGE_PREVIEW_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
}

/// The Chat Dock's look, carried to another dock that follows it (its "follow", on unless switched off): its
/// colours, accent, font, corners, spacing and design. A design the other hasn't is its nearest (the pages
/// map Bubbles to Cards and Ribbon to Plain themselves)
pub const LOOK_KEYS: [&str; 6] = ["look", "accent", "font", "corners", "density", "style"];

/// One Look for All Your Widgets: the Multichat Overlay's design while it follows that look (None: its own)
static OVERALL_STYLE: std::sync::Mutex<Option<(String, String, u32)>> = std::sync::Mutex::new(None);

/// (its theme, and its font: a Google Font's name, or "" for the theme's own, and how solid its panels are:
/// 10 to 100, or 0 as its design has them)
pub fn overall_style_set(v: Option<(String, String, u32)>) {
    let mut g = OVERALL_STYLE.lock().unwrap();
    if *g != v { *g = v; PAGE_SETTINGS_N.fetch_add(1, std::sync::atomic::Ordering::Relaxed); }
}

fn with_overall(page: &str, mut opt: Value) -> Value {
    if page.starts_with("multichat") {
        if let (Some(s), Some(o)) = (OVERALL_STYLE.lock().unwrap().clone(), opt.as_object_mut()) {
            o.insert("style".into(), json!(s.0));
            if !s.1.is_empty() { o.insert("webfont".into(), json!(s.1)); }
            if s.2 > 0 { o.insert("seebg".into(), json!(s.2)); }
        }
    }
    opt
}

pub fn with_chat_look(page: &str, opt: Value, chat: &Value) -> Value {
    if page == "chat" || page.starts_with("multichat") || !chat.is_object() { return opt; }
    let follows = opt.get("follow").map(|f| f != false).unwrap_or(true);
    if !follows { return opt; }
    let mut o = match opt { Value::Object(o) => o, _ => serde_json::Map::new() };
    for k in LOOK_KEYS {
        if let Some(v) = chat.get(k) { o.insert(k.to_string(), v.clone()); }
    }
    Value::Object(o)
}

/// One page's: { n, opt, theme } (opt null: none kept yet, the page's own are sent to be kept). A preview gets
/// what's being changed, if it's this page's. A dock that follows the Chat Dock's look gets it in its opt
pub fn page_settings(page: &str, preview: bool) -> Value {
    let chat = PAGE_SETTINGS.lock().unwrap().as_ref().map(|a| a["chat"].clone()).unwrap_or(Value::Null);
    if preview {
        if let Some((_, opt)) = PAGE_PREVIEW.lock().unwrap().as_ref().filter(|x| x.0 == page) {
            return json!({ "n": PAGE_PREVIEW_N.load(std::sync::atomic::Ordering::Relaxed), "opt": with_overall(page, with_chat_look(page, opt.clone(), &chat)), "theme": APP_THEME.lock().unwrap().clone() });
        }
    }
    let opt = PAGE_SETTINGS.lock().unwrap().as_ref().map(|a| a[page].clone()).unwrap_or(Value::Null);
    // (none kept yet: the chat's look alone, so a fresh dock matches it from the start)
    let opt = if opt.is_null() && chat.is_object() { with_chat_look(page, json!({}), &chat) } else { with_chat_look(page, opt, &chat) };
    let n = PAGE_SETTINGS_N.load(std::sync::atomic::Ordering::Relaxed);
    json!({ "n": n, "opt": with_overall(page, opt), "theme": APP_THEME.lock().unwrap().clone() })
}

/// Who may ask a dock to do something: a page of the widget's own server (OBS's dock), never another site
/// (any web page can send a request to this PC; its Origin says where it's from) or another name for this PC
pub fn trusted(req: &str, port: u16) -> bool {
    let header = |name: &str| req.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()));
    let ours = |h: &str| h == format!("127.0.0.1:{port}") || h == format!("localhost:{port}");
    let host_ok = header("host").map(|h| ours(&h)).unwrap_or(false);
    let origin_ok = match header("origin") { None => true, Some(o) => o.strip_prefix("http://").map(ours).unwrap_or(false) };
    host_ok && origin_ok
}

/// An event's alert shown again, without another line in the feed for it
fn alert_again(ev: &Value) -> Result<(), String> {
    let Some(mut a) = ev["alert"].as_object().cloned() else { return Err("that one had no alert".into()) };
    a.insert("feed".into(), json!(false));
    crate::widget::alert_push(&a).map(|_| ())
}

/// What a dock asks: the feed's own (replay an alert, clear it) done here; the rest the chatbot's
pub fn dock_do(cmd: Value) -> Result<String, String> {
    match cmd["do"].as_str().unwrap_or("") {
        "replay" => {
            let n = cmd["n"].as_u64().unwrap_or(0);
            let Some(ev) = with_activity(|list| list.iter().find(|x| x["n"].as_u64() == Some(n)).cloned()) else { return Err("that one's gone from the feed".into()) };
            alert_again(&ev)?;
            // (and the Suite's widgets react to it, with nothing counted twice: the chatbot's part)
            if ev["chatbot"] == true { if let Some(h) = ON_DOCK.lock().ok().and_then(|h| h.clone()) { h(json!({ "do": "rewidget", "event": ev })); } }
            Ok("Replayed.".into())
        }
        "clearfeed" => {
            with_activity(|list| { list.clear(); activity_save(list); });
            Ok("Cleared.".into())
        }
        // (a highlighted message dismissed, or all of them: the dock's own, nothing for the chatbot to do)
        "hldismiss" => { hl_dismiss(cmd["n"].as_u64()); Ok(String::new()) }
        "hlclear" => { hl_clear(); Ok(String::new()) }
        // (its settings changed on the page itself, its gear in OBS: kept by OmniPulse, as its own page's)
        "delete" | "timeout" | "ban" | "unban" | "say" | "rerun" | "settings" | "autoban" | "chatmode" | "shield" | "clearchat" | "lockdown" | "info" | "catsearch" | "setinfo" | "refund" | "stats"
        | "raid" | "unraid" | "raidfind" | "shoutout" | "announce" | "marker" | "ad" | "rally" | "pinball" | "plunge" | "pancake" | "music" => {
            // (a self-test's game: shown in its log, never sent on to the chatbot and your real chat)
            if matches!(cmd["do"].as_str(), Some("rally" | "pinball" | "plunge" | "pancake")) && std::env::var_os("OMNIPULSE_SELFTEST").is_some() {
                println!("selftest: dock do {} {} players {} share {}", cmd["do"].as_str().unwrap_or(""), cmd["ev"].as_str().unwrap_or(""), cmd["players"].as_array().map_or(0, |a| a.len()), cmd["share"]);
                return Ok(String::new());
            }
            let mut cmd = cmd;
            // (an action run again: the event as it was kept, from the feed)
            if cmd["do"] == "rerun" {
                let n = cmd["n"].as_u64().unwrap_or(0);
                let Some(ev) = with_activity(|list| list.iter().find(|x| x["n"].as_u64() == Some(n) && x["chatbot"] == true).cloned()) else { return Err("only the chatbot's events can run their actions again".into()) };
                // (all of it again: its alert too, if it had one)
                let _ = alert_again(&ev);
                cmd["event"] = ev;
            }
            match ON_DOCK.lock().ok().and_then(|h| h.clone()) {
                Some(h) => { h(cmd); Ok(String::new()) }
                None => Err("OmniPulse isn't ready for that yet".into()),
            }
        }
        other => Err(format!("a dock can't {other}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chat from before goes in by its time, once each, and isn't news
    #[test]
    fn chat_from_before_goes_in_by_its_time_once() {
        let of = || chat_json(0, None)["items"].as_array().unwrap().iter().filter(|m| m["platform"] == "pasttest").map(|m| (m["id"].as_str().unwrap().to_string(), m["past"] == true)).collect::<Vec<_>>();
        chat_push(json!({ "platform": "pasttest", "id": "live", "user": "a", "text": "now" }));
        let old = [json!({ "platform": "pasttest", "id": "p2", "ts": 2000, "text": "b" }), json!({ "platform": "pasttest", "id": "p1", "ts": 1000, "text": "a" }), json!({ "platform": "pasttest", "id": "live", "ts": 3000, "text": "now" }), json!({ "platform": "pasttest", "id": "", "ts": 1, "text": "no id" })];
        assert_eq!((chat_past(&old), chat_past(&old)), (2, 0));
        assert_eq!(of(), vec![("p1".into(), true), ("p2".into(), true), ("live".into(), false)]);
        chat_gone("pasttest", "p1", "");
        assert!(chat_json(0, None)["items"].as_array().unwrap().iter().any(|m| m["id"] == "p1" && m["gone"] == true));
    }

    #[test]
    fn chat_is_kept_and_taken_down() {
        chat_push(json!({ "platform": "twitch", "id": "a", "login": "bad", "text": "spam" }));
        chat_push(json!({ "platform": "twitch", "id": "b", "login": "good", "text": "hi" }));
        chat_push(json!({ "platform": "kick", "id": "c", "login": "bad", "text": "spam too" }));
        let last = CHAT_N.load(Ordering::SeqCst);
        chat_gone("twitch", "", "BAD");
        let j = chat_json(last - 3, None);
        assert_eq!(j["items"].as_array().unwrap().len(), 3);
        let gone: Vec<u64> = j["gone"].as_array().unwrap().iter().filter_map(|x| x.as_u64()).collect();
        assert!(gone.contains(&(last - 2)) && !gone.contains(&(last - 1)) && !gone.contains(&last), "{j}");
        assert_eq!(chat_json(last, None)["items"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn a_typed_list_of_names_is_read() {
        assert_eq!(names_in("Ann, @bob  carol;DAVE\n"), vec!["ann", "bob", "carol", "dave"]);
        assert!(names_in(" , ").is_empty());
    }

    #[test]
    fn a_flag_is_only_the_word_flag() {
        assert_eq!(flag_ask("!flag"), Some(String::new()));
        assert_eq!(flag_ask("@Ann !flag"), Some("ann".into()));
        assert_eq!(flag_ask("!FLAG @Bob please"), Some("bob".into()));
        assert_eq!(flag_ask("@Ann !flag carol"), Some("carol".into()));
        assert_eq!(flag_ask("!flagged"), None);
        assert_eq!(flag_ask("please !flag this"), None);
        assert_eq!(flag_ask(""), None);
    }

    #[test]
    fn a_priority_viewers_message_is_highlighted() {
        let opt = json!({ "prio": "Ann, @bob", "prioOn": true });
        let none: Vec<Value> = Vec::new();
        let m = |login: &str, text: &str| json!({ "platform": "twitch", "id": "1", "user": login, "login": login.to_lowercase(), "text": text, "badges": [] });
        assert_eq!(heard(&opt, none.iter(), &m("Ann", "hello")), Heard::Priority);
        assert_eq!(heard(&opt, none.iter(), &m("BOB", "hello")), Heard::Priority);
        assert_eq!(heard(&opt, none.iter(), &m("Carol", "hello")), Heard::Plain);
        // (switched off, or no one picked: no one's)
        assert_eq!(heard(&json!({ "prio": "ann", "prioOn": false }), none.iter(), &m("Ann", "hello")), Heard::Plain);
        assert_eq!(heard(&json!({}), none.iter(), &m("Ann", "hello")), Heard::Plain);
        // (your own, and a notice: never)
        let mut own = m("Ann", "hello"); own["self"] = json!(true);
        assert_eq!(heard(&opt, none.iter(), &own), Heard::Plain);
        assert_eq!(heard(&opt, none.iter(), &json!({ "notice": "Banned Ann." })), Heard::Plain);
        // (a command: highlighted while commands show in chat, not once they're out of it)
        assert_eq!(heard(&opt, none.iter(), &m("Ann", "!sr a song")), Heard::Priority);
        assert_eq!(heard(&json!({ "prio": "ann", "cmds": "column" }), none.iter(), &m("Ann", "!sr a song")), Heard::Plain);
    }

    #[test]
    fn a_moderators_flag_highlights_the_message_it_answers() {
        let chat = vec![
            json!({ "n": 1, "platform": "twitch", "id": "a", "user": "Ann", "login": "ann", "text": "what mic is that?", "badges": [] }),
            json!({ "n": 2, "platform": "kick", "id": "a", "user": "Ann", "login": "ann", "text": "on Kick", "badges": [] }),
            json!({ "n": 3, "platform": "twitch", "id": "b", "user": "Ann", "login": "ann", "text": "second one", "badges": [] }),
            json!({ "n": 4, "platform": "twitch", "id": "c", "user": "Gone", "login": "gone", "text": "taken down", "badges": [], "gone": true }),
        ];
        let on = json!({ "flags": true });
        let flag = |text: &str, reply: &str, badges: Value| json!({ "platform": "twitch", "id": "f", "user": "Mo", "login": "mo", "text": text, "badges": badges, "replyTo": reply });
        // (a reply: the message it answers, by its id, on the same platform)
        match heard(&on, chat.iter(), &flag("@Ann !flag", "a", json!(["moderator"]))) { Heard::Flag(m, by) => { assert_eq!((m["n"].as_u64(), by.as_str()), (Some(1), "Mo")); } x => panic!("{x:?}") }
        // (a name: their latest message there)
        match heard(&on, chat.iter(), &flag("!flag @ann", "", json!(["broadcaster", "subscriber"]))) { Heard::Flag(m, _) => assert_eq!(m["n"], 3), x => panic!("{x:?}") }
        // (not a moderator, flagging off, no such message, one taken down, or no one named: chat as any other)
        assert_eq!(heard(&on, chat.iter(), &flag("!flag ann", "", json!(["subscriber"]))), Heard::Plain);
        assert_eq!(heard(&json!({}), chat.iter(), &flag("!flag ann", "", json!(["moderator"]))), Heard::Plain);
        assert_eq!(heard(&on, chat.iter(), &flag("!flag", "zzz", json!(["moderator"]))), Heard::Plain);
        assert_eq!(heard(&on, chat.iter(), &flag("!flag gone", "", json!(["moderator"]))), Heard::Plain);
        assert_eq!(heard(&on, chat.iter(), &flag("!flag", "", json!(["moderator"]))), Heard::Plain);
    }

    #[test]
    fn highlighted_messages_are_kept_once_and_dismissed() {
        let mut l = Vec::new();
        let m = |n: u64| json!({ "n": n, "user": "Ann", "text": "hi" });
        assert!(hl_put(&mut l, &m(1), "priority", ""));
        assert!(!hl_put(&mut l, &m(1), "priority", ""));
        // (flagged after: the flag is what it says, and stays)
        assert!(hl_put(&mut l, &m(1), "flag", "Mo"));
        assert!(!hl_put(&mut l, &m(1), "priority", ""));
        assert_eq!((l.len(), l[0]["hl"].as_str(), l[0]["hlBy"].as_str()), (1, Some("flag"), Some("Mo")));
        assert!(hl_put(&mut l, &m(2), "priority", ""));
        assert!(hl_put(&mut l, &m(3), "priority", ""));
        // (the oldest, then one by its number; none left: nothing)
        assert!(hl_drop(&mut l, None));
        assert_eq!(l.iter().map(|x| x["n"].as_u64().unwrap()).collect::<Vec<_>>(), vec![2, 3]);
        assert!(hl_drop(&mut l, Some(3)) && !hl_drop(&mut l, Some(3)));
        assert!(hl_drop(&mut l, None) && !hl_drop(&mut l, None));
        // (no more than are kept: the oldest let go)
        for n in 0..(HL_KEPT as u64 + 5) { hl_put(&mut l, &m(n), "priority", ""); }
        assert_eq!((l.len(), l[0]["n"].as_u64()), (HL_KEPT, Some(5)));
    }

    #[test]
    fn a_dock_follows_the_chat_docks_look_unless_told_not_to() {
        let chat = json!({ "look": "classic", "accent": "fire", "font": "theme", "corners": "square", "density": "roomy", "style": "neon", "twitch": true });
        let v = with_chat_look("stats", json!({ "layout": "row", "accent": "mint", "style": "plain" }), &chat);
        assert_eq!((v["accent"].as_str(), v["style"].as_str(), v["layout"].as_str(), v["look"].as_str()), (Some("fire"), Some("neon"), Some("row"), Some("classic")));
        assert!(v.get("twitch").is_none());
        let own = with_chat_look("viewers", json!({ "follow": false, "accent": "mint" }), &chat);
        assert_eq!(own["accent"], "mint");
        assert_eq!(with_chat_look("chat", json!({ "accent": "mint" }), &chat)["accent"], "mint");
        assert_eq!(with_chat_look("stats", json!({}), &Value::Null), json!({}));
    }

    #[test]
    fn only_the_docks_own_pages_are_trusted() {
        let r = |host: &str, origin: Option<&str>| format!("POST /dock/do HTTP/1.1\r\nHost: {host}\r\n{}Content-Type: application/json\r\n\r\n{{}}", origin.map(|o| format!("Origin: {o}\r\n")).unwrap_or_default());
        assert!(trusted(&r("127.0.0.1:7878", Some("http://127.0.0.1:7878")), 7878));
        assert!(trusted(&r("localhost:7878", None), 7878));
        assert!(!trusted(&r("127.0.0.1:7878", Some("https://evil.example")), 7878));
        assert!(!trusted(&r("evil.example:7878", None), 7878));
        assert!(!trusted(&r("127.0.0.1:7878", Some("null")), 7878));
    }

    #[test]
    fn a_feeds_alert_replays_and_others_go_to_the_chatbot() {
        let _ = with_activity(|l| l.len());
        activity_push(json!({ "type": "follow", "user": "Ann", "alert": { "type": "follow", "user": "Ann" }, "chatbot": true }));
        let n = ACTIVITY_N.load(Ordering::SeqCst);
        assert_eq!(dock_do(json!({ "do": "replay", "n": n })), Ok("Replayed.".to_string()));
        let asked = std::sync::Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_dock_handler(std::sync::Arc::new(move |v| a2.lock().unwrap().push(v)));
        assert!(dock_do(json!({ "do": "rerun", "n": n })).is_ok());
        assert_eq!(asked.lock().unwrap()[0]["event"]["user"], "Ann");
        assert!(dock_do(json!({ "do": "format" })).is_err());
    }
}
