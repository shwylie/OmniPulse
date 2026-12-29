// Discord, Last.fm and the OBS widget, for the native app (as in js/integrations.js and
// js/widget.js). Their settings are the web app's own (from its saved copy) until this app has its
// Settings: Discord activity, scrobbling, the widget's design and alerts all follow what's set there.

use crate::track::{Src, Track};
use omnipulse_core as core;
use serde_json::{json, Value};

/// A web app setting that's on unless switched off
pub fn on(prefs: &Value, key: &str) -> bool {
    prefs[key].as_bool() != Some(false)
}

/// A web app setting that's off unless switched on
pub fn set(prefs: &Value, key: &str) -> bool {
    prefs[key].as_bool() == Some(true)
}

fn open_label(t: &Track) -> &'static str {
    match t.src {
        Src::Spotify(_) => "Open in Spotify",
        Src::YouTube(_) => "Open on YouTube Music",
        _ => "Open on SoundCloud",
    }
}

pub fn big_art(t: &Track) -> String {
    t.art.replace("-t200x200", "-t500x500")
}

// ---------- Discord activity ----------
/// Shows what's playing on your Discord profile (or nothing, when paused), as the web app does,
/// with its buttons: Listen along (SoundCloud, at about where you are) and Open
/// join: the Listen Along room's link (crate::together), for the Listen along and Ask to Jam buttons
pub fn presence(rt: &tokio::runtime::Handle, prefs: &Value, t: Option<&Track>, pos_ms: u64, playing: bool, join: Option<String>) {
    if !set(prefs, "presence") {
        return;
    }
    let Some(t) = t.filter(|_| playing).cloned() else {
        rt.spawn(async { let _ = core::discord::presence_clear().await; });
        return;
    };
    let (show_time, show_art, show_link, show_listen) = (on(prefs, "presTime"), on(prefs, "presArt"), on(prefs, "presLink"), on(prefs, "presListen"));
    let show_ask = set(prefs, "presAsk");
    rt.spawn(async move {
        let now = core::now_secs() as i64;
        let start = now - (pos_ms / 1000) as i64;
        let end = (t.ms > 0).then(|| start + (t.ms / 1000) as i64);
        let link = t.web_link();
        let mut buttons = Vec::new();
        if let Some(join) = join.filter(|j| !j.is_empty()) {
            // through the relay: Listen along joins your queue, Ask to Jam asks you for a Jam (two at most)
            if show_listen { buttons.push(core::discord::PresenceButton { label: "Listen Along".into(), url: join.clone() }); }
            if show_ask { buttons.push(core::discord::PresenceButton { label: "Ask to Jam".into(), url: join.replace("/join/", "/ask/") }); }
            if show_link && !link.is_empty() { buttons.push(core::discord::PresenceButton { label: open_label(&t).into(), url: link.clone() }); }
            buttons.truncate(2);
        } else if !link.is_empty() {
            if matches!(t.src, Src::SoundCloud(_)) {
                if show_listen {
                    let s = pos_ms / 1000;
                    buttons.push(core::discord::PresenceButton { label: "Listen Along".into(), url: format!("{}#t={}:{:02}", link.split('#').next().unwrap_or(&link), s / 60, s % 60) });
                }
                if show_link {
                    buttons.push(core::discord::PresenceButton { label: open_label(&t).into(), url: link });
                }
            } else if show_listen || show_link {
                // their links can't say where to start: one button, named for what it does
                buttons.push(core::discord::PresenceButton { label: open_label(&t).into(), url: link });
            }
        }
        let image = (show_art && !matches!(t.src, Src::Local(_)) && !t.art.is_empty()).then(|| big_art(&t));
        let _ = core::discord::presence_set(
            t.title.clone(),
            if t.artist.is_empty() { "Unknown".into() } else { t.artist.clone() },
            show_time.then_some(start),
            if show_time { end } else { None },
            image,
            Some(buttons),
        )
        .await;
    });
}

// ---------- Last.fm ----------
fn lfm_wanted(prefs: &Value) -> bool {
    on(prefs, "lfmOn") && set(prefs, "scrobble") && core::lastfm::lastfm_status()["connected"].as_bool() == Some(true)
}

/// Its artist and title as Last.fm knows songs (as the web app's: "Artist - Title" uploads split, the
/// bracketed parts left out, Spotify's first artist)
fn lfm_params(t: &Track) -> Vec<(String, String)> {
    let (artist, title) = crate::versions::guess_names(t);
    let mut p = vec![
        ("artist".to_string(), if artist.is_empty() { "Unknown".into() } else { artist }),
        ("track".to_string(), if title.is_empty() { if t.title.is_empty() { "Unknown".into() } else { t.title.clone() } } else { title }),
    ];
    if t.ms > 0 {
        p.push(("duration".into(), (t.ms / 1000).to_string()));
    }
    p
}

pub fn lastfm_now_playing(rt: &tokio::runtime::Handle, prefs: &Value, t: &Track) {
    if !lfm_wanted(prefs) {
        return;
    }
    let params = lfm_params(t);
    rt.spawn(async move { let _ = core::lastfm::lastfm_call("track.updateNowPlaying".into(), params).await; });
}

/// Called once a play counts (30 s, or half the track), with when it started
pub fn lastfm_scrobble(rt: &tokio::runtime::Handle, prefs: &Value, t: &Track, started_secs: u64) {
    if !lfm_wanted(prefs) {
        return;
    }
    let mut params = lfm_params(t);
    params.push(("timestamp".into(), started_secs.to_string()));
    rt.spawn(async move { let _ = core::lastfm::lastfm_call("track.scrobble".into(), params).await; });
}

// ---------- the OBS widget ----------
/// Whether the widget server's wanted: a widget on, or the Suite's widgets, while it's running
pub fn widget_wanted(prefs: &Value) -> bool {
    set(prefs, "widget") || set(prefs, "lyricsWidget") || set(prefs, "socials") || crate::plugin_runs(prefs, crate::botpage::BOT)
}

pub fn widget_start(prefs: &Value) -> Option<String> {
    if !widget_wanted(prefs) { return None; }
    // (bots on other devices: alerts from them too, with the alerts' key, as the web app's)
    let remote = set(prefs, "botRemote") && set(prefs, "alertsOn");
    core::widget::widget_start(prefs["widgetPort"].as_u64().map(|p| p as u16).unwrap_or(7878), remote, prefs["alertKey"].as_str().unwrap_or("")).ok()
}

/// The alerts' settings, for the widget (as alertsCfg in js/widget.js)
/// The collage's palettes (as js/widget.js COLLAGE_PALETTES): "alert" is each alert's own colours
const PALETTES: [(&str, &[&str]); 9] = [
    ("rainbow", &["#ff4d4d", "#ff9f1c", "#ffe74c", "#3ddc84", "#3a86ff", "#8338ec"]),
    ("neon", &["#ff00e5", "#00f0ff", "#39ff14", "#fff000", "#ff3131"]),
    ("sunset", &["#ff6b6b", "#ff9e57", "#ffd166", "#c94b7d", "#6a4c93"]),
    ("ocean", &["#0077b6", "#00b4d8", "#48cae4", "#90e0ef", "#023e8a"]),
    ("forest", &["#2d6a4f", "#40916c", "#74c69d", "#b7e4c7", "#95d5b2"]),
    ("candy", &["#ff8fab", "#ffc2d1", "#cdb4db", "#a2d2ff", "#bde0fe"]),
    ("fire", &["#d00000", "#e85d04", "#faa307", "#ffba08", "#9d0208"]),
    ("streamer", &["#ff0033", "#9146ff", "#53fc18", "#ff5500", "#1ed760"]),
    ("mono", &["#f5f5f5", "#bdbdbd", "#757575", "#424242"]),
];

/// An alert's collage colours: a preset, your own, or none (its own two)
fn alert_palette(e: &Value) -> Option<Value> {
    let id = e["cpal"].as_str().filter(|p| !p.is_empty() && *p != "alert")?;
    if id == "custom" {
        let own: Vec<Value> = e["cpalOwn"].as_array().cloned().unwrap_or_default().into_iter().take(6).collect();
        return Some(Value::Array(if own.is_empty() { vec![json!("#ff4d6d"), json!("#ffb703"), json!("#4cc9f0")] } else { own }));
    }
    PALETTES.iter().find(|(p, _)| *p == id).map(|(_, c)| json!(c))
}

pub fn alerts_cfg(prefs: &Value) -> Value {
    if !set(prefs, "alertsOn") {
        return json!({ "on": false });
    }
    // the built-in kinds and your own (custom alerts, by their trigger names)
    let custom: Vec<(String, String)> = prefs["alertCustom"].as_array().map(|a| a.iter().filter_map(|c| Some((c["id"].as_str()?.to_string(), c["name"].as_str().unwrap_or("").to_string()))).collect()).unwrap_or_default();
    let all: Vec<String> = core::widget::ALERT_KINDS.iter().map(|k| k.to_string()).chain(custom.iter().map(|c| c.0.clone())).collect();
    let order = crate::alerts::order(prefs);
    // each one's own settings: words, colour, length, animation, icon or picture
    let mut kinds = serde_json::Map::new();
    for k in &all {
        let e = &prefs["alertEdit"][k];
        let mut c = serde_json::Map::new();
        for f in ["head", "main", "color", "anim", "icon"] {
            if let Some(v) = e[f].as_str().filter(|v| !v.is_empty()) {
                c.insert(f.into(), json!(v));
            }
        }
        // its second colour, picture's crop, collage icons and their edits, and whether it's musical
        if e["color"].as_str().is_some_and(|v| !v.is_empty()) {
            if let Some(v) = e["color2"].as_str().filter(|v| !v.is_empty()) { c.insert("color2".into(), json!(v)); }
        }
        for f in ["crop", "cicons", "cstyle"] {
            if !e[f].is_null() && e[f] != json!("") { c.insert(f.into(), e[f].clone()); }
        }
        if e["music"].as_bool() == Some(true) { c.insert("music".into(), json!(true)); }
        if let Some(p) = alert_palette(e) { c.insert("colors".into(), p); }
        if e["secs"].as_str() == Some("sound") {
            c.insert("secs".into(), json!("sound"));
        } else if let Some(s) = e["secs"].as_f64() {
            c.insert("secs".into(), json!(s));
        }
        if let Some(d) = e["sdelay"].as_u64() { c.insert("sdelay".into(), json!(d)); }
        // (its sound trimmed: this much of its start and its end left out)
        let ms = |v: &Value| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok())).map(|x| x.max(0.0).round() as u64).unwrap_or(0);
        let (tstart, tend) = (ms(&e["tstart"]), ms(&e["tend"]));
        if tstart > 0 { c.insert("tstart".into(), json!(tstart)); }
        if tend > 0 { c.insert("tend".into(), json!(tend)); }
        if let Some(at) = prefs["alertImages"][k]["at"].as_u64() {
            c.insert("image".into(), json!(at.to_string()));
        }
        // its collage pictures (by place, so a gap stays a gap), and its sound's level and length
        if let Some(cp) = prefs["alertCollage"][k].as_array().filter(|a| a.iter().any(|x| !x.is_null())) {
            c.insert("cpics".into(), Value::Array(cp.iter().map(|p| json!(p["at"].as_u64().map(|a| a.to_string()).unwrap_or_default())).collect()));
        }
        let lv = &prefs["alertLevels"][k];
        if lv.is_object() && prefs["alertSounds"][k].is_object() {
            c.insert("gain".into(), json!(lv["auto"].as_f64().unwrap_or(0.0) + lv["adj"].as_f64().unwrap_or(0.0)));
            c.insert("sndMs".into(), json!(lv["ms"].as_u64().unwrap_or(0).saturating_sub(tstart + tend)));
        }
        if let Some((_, name)) = custom.iter().find(|x| &x.0 == k) {
            c.insert("name".into(), json!(e["name"].as_str().filter(|v| !v.is_empty()).unwrap_or(name)));
        }
        if !c.is_empty() {
            kinds.insert(k.clone(), Value::Object(c));
        }
    }
    let off: Vec<&str> = prefs["alertOff"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    let sounds: serde_json::Map<String, Value> = prefs["alertSounds"]
        .as_object()
        .map(|m| m.iter().filter_map(|(k, v)| v["at"].as_u64().map(|at| (k.clone(), json!(at.to_string())))).collect())
        .unwrap_or_default();
    json!({
        "on": true,
        "order": order.into_iter().filter(|k| !off.contains(&k.as_str())).collect::<Vec<_>>(),
        // (your own triggers; the variants of an alert apart: when each one shows in its place)
        "custom": custom.iter().map(|c| c.0.clone()).filter(|k| crate::alerts::variant_of(prefs, k).is_none()).collect::<Vec<_>>(),
        "variants": crate::alerts::variant_rules(prefs),
        "kinds": kinds,
        "anim": prefs["alertAnim"].as_str().unwrap_or("slide"),
        "transition": prefs["alertTrans"].as_str().unwrap_or("seamless"),
        "theme": prefs["alertTheme"].as_str().unwrap_or("widget"),
        "gif": prefs["alertGif"].as_str().map(str::trim).filter(|g| g.starts_with("http")).unwrap_or(""),
        "collage": { "size": prefs["alertCSize"].as_str().unwrap_or("medium"), "dir": prefs["alertCDir"].as_str().unwrap_or("diag"), "angle": prefs["alertCAngle"].as_f64().unwrap_or(0.0) },
        "accent": if set(prefs, "alertOwnCol") { prefs["alertCol1"].as_str().unwrap_or("#8e9bff") } else { "" },
        "accent2": if set(prefs, "alertOwnCol") { prefs["alertCol2"].as_str().or(prefs["alertCol1"].as_str()).unwrap_or("#b38cff") } else { "" },
        "dir": prefs["alertDir"].as_str().unwrap_or("115deg"),
        "icon_scale": prefs["alertIcon"].as_f64().unwrap_or(1.0).clamp(0.6, 2.0),
        "secs": prefs["alertSecs"].as_f64().unwrap_or(5.0),
        "volume": prefs["alertVol"].as_f64().unwrap_or(0.8),
        "sounds": sounds,
        "sb": { "on": on(prefs, "sbOn"), "host": prefs["sbHost"].as_str().unwrap_or("127.0.0.1:8080") },
    })
}

// Liking a song someone requested: the card says so for a few seconds, with a word for them (each
// line once before any repeats), as the web app's widgetLiked
const LIKE_LINES: [&str; 12] = [
    "Good choice, {user}!", "{user} has taste.", "Certified banger, {user}.", "Nice one, {user}!",
    "{user} gets it.", "This one's a keeper, {user}.", "Top-tier pick, {user}.", "{user} cooked with this one.",
    "Straight into the likes, thanks {user}!", "Great call, {user}.", "{user} knows what's up.", "Taste confirmed, {user}.",
];
const LIKE_NOTE_MS: u128 = 8000;
static LIKE_NOTE: std::sync::Mutex<Option<(String, std::time::Instant)>> = std::sync::Mutex::new(None);
static LIKE_ORDER: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// A requested song liked: an alert for whoever asked for it (Liked Requests), or with alerts off (or
/// that one switched off), the card's note for them (for LIKE_NOTE_MS)
pub fn like_banter(prefs: &Value, by: &str) {
    let mut order = LIKE_ORDER.lock().unwrap();
    if order.is_empty() {
        let mut all: Vec<usize> = (0..LIKE_LINES.len()).collect();
        crate::queue::shuffle_in_place(&mut all);
        *order = all;
    }
    let line = LIKE_LINES[order.pop().unwrap_or(0)].replace("{user}", by);
    // (off with its variants)
    let is_off = |k: &str| prefs["alertOff"].as_array().is_some_and(|l| l.iter().any(|x| x == k));
    let alert_off = is_off("liked") && crate::alerts::variants(prefs, "liked").iter().all(|v| is_off(v));
    if set(prefs, "widget") && set(prefs, "alertsOn") && !alert_off {
        let mut f = serde_json::Map::new();
        f.insert("type".into(), json!("liked"));
        f.insert("user".into(), json!(by));
        f.insert("message".into(), json!(line));
        if core::widget::alert_push(&f).is_ok() { return; }
    }
    *LIKE_NOTE.lock().unwrap() = Some((format!("\u{2665} Liked \u{b7} {line}"), std::time::Instant::now()));
}

fn like_note() -> String {
    LIKE_NOTE.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed().as_millis() < LIKE_NOTE_MS).map(|(s, _)| s.clone()).unwrap_or_default()
}

/// What the widget shows: the track, where it's up to, its colours, and the look set in Settings
/// by: who asked for it in chat ("" for none)
/// The widget's Hide This Track: the card hidden while this track (its key) plays
pub static WIDGET_HIDDEN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// A Seamless Mix under way, for the widget's crossfader: the two songs, when it began (ms since 1970) and
/// how long it takes; None when there isn't one
pub static CROSSFADE: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);
/// the playing song's lyrics' credit, where their place asks for one (Unison): { name, song_url, curator_url }
pub static LYRICS_CREDIT: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

pub fn widget_update(prefs: &Value, t: Option<&Track>, by: &str, pos_ms: u64, dur_ms: u64, playing: bool, accent: (&str, &str), lyrics: &[crate::player::Line]) {
    if !set(prefs, "widget") && !set(prefs, "lyricsWidget") && !set(prefs, "socials") && !crate::plugin_runs(prefs, crate::botpage::BOT) {
        return;
    }
    core::widget::widget_update(widget_state(prefs, t, by, pos_ms, dur_ms, playing, accent, lyrics));
}

/// A widget's outputs beyond its first (Settings > Streaming > Stream Widget / Lyrics Widget > Add): each one
/// its own settings that differ from the first's ("widgetOutputs", "lyricsOutputs"). The Stream Widget's old
/// Second Widget is its first of them, until there's a list.
pub fn outputs_of(prefs: &Value, kind: &str) -> Vec<serde_json::Map<String, Value>> {
    let key = if kind == "lyricsw" { "lyricsOutputs" } else { "widgetOutputs" };
    if let Some(a) = prefs[key].as_array() { return a.iter().map(|x| x.as_object().cloned().unwrap_or_default()).collect(); }
    if kind == "widget" && prefs["widget2Design"].is_string() {
        let mut m = serde_json::Map::new();
        for (from, to) in [("widget2Design", "widgetDesign"), ("widget2Align", "widgetAlign"), ("widget2Rounded", "widgetRounded"), ("widget2Text", "widgetText")] {
            if !prefs[from].is_null() { m.insert(to.into(), prefs[from].clone()); }
        }
        return vec![m];
    }
    Vec::new()
}

/// The Stream Widget's design from before its layout and theme were apart (Neon Sign, Frosted Glass, Minimal):
/// a Card in that theme. New Song from Fade Between Tracks (off: none) and Neon's flicker. Settings (or one
/// output's) changed in place; done again, nothing changes
pub fn widget_split(m: &mut serde_json::Map<String, Value>) {
    let old = m.get("widgetDesign").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let was = match old.as_str() { "neon" => "neon", "frosted" => "frosted", "minimal" => "clear", _ => "" };
    if !was.is_empty() {
        m.insert("widgetDesign".into(), json!("card"));
        m.entry("widgetTheme").or_insert(json!(was));
    }
    if !m.contains_key("wEnter") {
        if m.get("wFade").and_then(|v| v.as_bool()) == Some(false) { m.insert("wEnter".into(), json!("none")); }
        else if old == "neon" { m.insert("wEnter".into(), json!("flicker")); }
    }
}

/// The settings, and each of the Stream Widget's outputs, with [`widget_split`] done
pub fn widget_split_all(prefs: &mut Value) {
    let Some(o) = prefs.as_object_mut() else { return };
    widget_split(o);
    if let Some(a) = o.get_mut("widgetOutputs").and_then(|v| v.as_array_mut()) {
        for x in a { if let Some(m) = x.as_object_mut() { widget_split(m); } }
    }
}

/// The Stream Suite's widgets, as it last sent them (its goals, timer, latest follow and sub, a raid)
pub static SUITE: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

pub fn set_suite(v: Value) { if let Ok(mut g) = SUITE.lock() { *g = Some(v); } }

/// The song coming next (Now and Next: its name, artist, cover and who asked for it), as the queue has it
pub static NEXT: std::sync::Mutex<Option<Value>> = std::sync::Mutex::new(None);

pub fn set_next(t: Option<&Track>, by: &str) {
    let v = t.map(|t| json!({ "title": t.title, "artist": t.artist, "artwork": big_art(t), "requested_by": by }));
    if let Ok(mut g) = NEXT.lock() { *g = v; }
}

/// The settings with an output's own over them
pub fn merged(prefs: &Value, over: &serde_json::Map<String, Value>) -> Value {
    let mut p = prefs.clone();
    if let Some(o) = p.as_object_mut() { for (k, v) in over { o.insert(k.clone(), v.clone()); } }
    p
}

/// The Stream Widget's look, as these settings have it: its design and size, its colours (its own, or the
/// app's), its motion
fn np_look(prefs: &Value, accent: (&str, &str)) -> Value {
    let own = set(prefs, "widgetOwnCol");
    let (font, web) = crate::panels::widget_font(prefs);
    json!({
        "font": font, "font_web": web,
        "accent": if own { prefs["widgetCol1"].as_str().unwrap_or("#8e9bff") } else { accent.0 },
        "accent2": if own { prefs["widgetCol2"].as_str().unwrap_or("#b48eff") } else { accent.1 },
        "design": prefs["widgetDesign"].as_str().unwrap_or("card"),
        "theme": prefs["widgetTheme"].as_str().unwrap_or("colours"),
        // (how see-through its panels are: "theme" as the theme has them, else a percentage)
        "bg": prefs["widgetBg"].as_str().unwrap_or("theme"),
        "rounded": on(prefs, "widgetRounded"),
        "align": if prefs["widgetAlign"].as_str() == Some("right") { "right" } else { "left" },
        "text_scale": prefs["widgetText"].as_f64().unwrap_or(1.0),
    })
}

fn np_anim(prefs: &Value) -> Value {
    json!({ "fade": on(prefs, "wFade"), "enter": prefs["wEnter"].as_str().unwrap_or("fade"), "scroll": on(prefs, "wScroll"), "spin": on(prefs, "wSpin"), "spinpic": prefs["wSpinPic"].as_bool() == Some(true), "upnext": prefs["wUpNext"].as_str().unwrap_or("soon"), "color": prefs["wColor"].as_f64().unwrap_or(1.2) })
}

/// What the widgets are sent: the track, where it's up to, its look, the alerts' settings, the lyrics
#[allow(clippy::too_many_arguments)]
pub fn widget_state(prefs: &Value, t: Option<&Track>, by: &str, pos_ms: u64, dur_ms: u64, playing: bool, accent: (&str, &str), lyrics: &[crate::player::Line]) -> Value {
    // (hidden until the next track)
    let t = t.filter(|t| WIDGET_HIDDEN.lock().map(|h| h.is_empty() || *h != t.key).unwrap_or(true));
    let mut look = np_look(prefs, accent);
    if let Some(o) = look.as_object_mut() {
        o.insert("alerts_cfg".into(), alerts_cfg(prefs));
        // alerts in a Browser source of their own (/alerts), not over Now Playing
        // (on their own (their own source, /alerts) unless they're set to show in the widget)
        o.insert("alert_split".into(), json!(!set(prefs, "alertInWidget")));
        // each other output's own look (/2, /3...): its settings over the first's
        let outs: serde_json::Map<String, Value> = outputs_of(prefs, "widget").iter().enumerate().map(|(i, over)| {
            let p = merged(prefs, over);
            let mut l = np_look(&p, accent);
            l["anim"] = np_anim(&p);
            l["show_requester"] = json!(on(&p, "wRequester"));
            ((i + 2).to_string(), l)
        }).collect();
        o.insert("outputs".into(), Value::Object(outs));
    }
    let mut state = match t {
        None => json!({ "playing": false }),
        Some(t) => json!({
            "playing": playing,
            "title": t.title, "artist": t.artist, "artwork": big_art(t), "url": t.web_link(), "platform": t.plat(),
            "requested_by": if on(prefs, "wRequester") { by } else { "" },
            // (for an output that shows it when the first doesn't)
            "requested_by_any": by,
            "like_note": if by.is_empty() { String::new() } else { like_note() },
            "duration_ms": if dur_ms > 0 { dur_ms } else { t.ms }, "position_ms": pos_ms,
            "updated_at": core::now_secs() * 1000 + (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_millis() as u64).unwrap_or(0)),
            "anim": np_anim(prefs),
        }),
    };
    if let (Some(o), Some(l)) = (state.as_object_mut(), look.as_object()) {
        o.extend(l.clone());
    }
    // the lyrics widget's: the playing song's lines (ms, words) and its look (Settings > Streaming > Lyrics Widget)
    if set(prefs, "lyricsWidget") {
        let none = Track::default();
        if let (Some(o), Some(t)) = (state.as_object_mut(), t.or(Some(&none))) {
            let mut l = lyrics_look(prefs, accent);
            l["key"] = json!(t.key);
            l["lines_n"] = json!(lyrics.len());
            // (a line synced word by word: its words too, [ms, end, text] each)
            l["text"] = json!(lyrics.iter().map(|l| if l.words.is_empty() { json!([l.ms, l.text]) } else { json!([l.ms, l.text, l.words.iter().map(|w| json!([w.ms, w.end, w.text])).collect::<Vec<_>>()]) }).collect::<Vec<_>>());
            if let Some(c) = LYRICS_CREDIT.lock().ok().and_then(|c| c.clone()) { l["credit"] = c; }
            o.insert("lyrics".into(), l);
            let outs: serde_json::Map<String, Value> = outputs_of(prefs, "lyricsw").iter().enumerate().map(|(i, over)| ((i + 2).to_string(), lyrics_look(&merged(prefs, over), accent))).collect();
            o.insert("lyricsOutputs".into(), Value::Object(outs));
        }
    }
    // (the Waveform design's, where it's in use: the song's shape)
    let wave_on = prefs["widgetDesign"].as_str() == Some("wave") || outputs_of(prefs, "widget").iter().any(|o| o.get("widgetDesign").and_then(|d| d.as_str()) == Some("wave"));
    if let (true, Some(o), Some(t)) = (wave_on, state.as_object_mut(), t) {
        let db = core::rhythm::known(&format!("full:{}", t.key)).or_else(|| core::rhythm::known(&t.key)).map(|m| m.rhythm.bar_db).unwrap_or_default();
        o.insert("wave".into(), json!(wave_bars(&db, WAVE_BARS)));
    }
    if let (Some(o), Some(x)) = (state.as_object_mut(), CROSSFADE.lock().ok().and_then(|c| c.clone())) { o.insert("crossfade".into(), x); }
    if let (Some(o), Some(x)) = (state.as_object_mut(), NEXT.lock().ok().and_then(|c| c.clone())) { o.insert("next".into(), x); }
    if let (Some(o), Some(x)) = (state.as_object_mut(), SUITE.lock().ok().and_then(|c| c.clone())) { o.insert("suite".into(), x); }
    // (the Social Plug's platforms and look, with it on)
    if set(prefs, "socials") { if let Some(o) = state.as_object_mut() { o.insert("socials".into(), crate::socials::widget_json(prefs)); } }
    // (One Look for All Your Widgets: laid over each widget that follows it)
    crate::lookall::apply(&mut state, prefs);
    state
}

/// How many bars the Waveform design's waveform has
const WAVE_BARS: usize = 36;

/// A song's shape in `n` bars (0.15 to 1), from its bars' loudness as measured: each the average of its share
/// of them, 24 dB under the loudest bar the lowest, as the seek bar's waveform; nothing measured, none
fn wave_bars(db: &[f32], n: usize) -> Vec<f32> {
    if db.is_empty() || n == 0 { return Vec::new(); }
    let top = db.iter().copied().fold(f32::MIN, f32::max);
    (0..n).map(|i| {
        let (a, b) = (i * db.len() / n, ((i + 1) * db.len() / n).max(i * db.len() / n + 1).min(db.len()));
        let x = db[a.min(db.len() - 1)..b].iter().sum::<f32>() / (b - a.min(db.len() - 1)).max(1) as f32;
        (((x - (top - 24.0)) / 24.0).clamp(0.15, 1.0) * 100.0).round() / 100.0
    }).collect()
}

/// The Lyrics Widget's look, as these settings have it (its lines aside)
fn lyrics_look(prefs: &Value, accent: (&str, &str)) -> Value {
            let s = |k: &str, d: &str| prefs[k].as_str().unwrap_or(d).to_string();
            json!({
                "lines": prefs["lyricsLines"].as_u64().unwrap_or(3), "before": set(prefs, "lyricsBefore"),
                "scroll": s("lyricsScroll", "smooth"), "scrollMs": prefs["lyricsScrollMs"].as_u64().unwrap_or(600),
                "scrollPlace": s("lyricsScrollPlace", "top"), "fadeEdges": set(prefs, "lyricsFadeEdges"),
                "size": prefs["lyricsSize"].as_u64().unwrap_or(48), "font": s("lyricsFont", "sans"),
                "align": s("lyricsAlign", "center"), "place": s("lyricsPlace", ""), "style": s("lyricsStyle", "karaoke"),
                "color": s("lyricsColor", "#ffffff"), "hi": if set(prefs, "lyricsOwnHi") { s("lyricsHi", "#8e9bff") } else { accent.0.to_string() },
                "dim": prefs["lyricsDim"].as_f64().unwrap_or(0.45), "box": set(prefs, "lyricsBox"),
                // (Capitals, before Text Transform replaced it: uppercase)
                "transform": prefs["lyricsTransform"].as_str().map(String::from).unwrap_or_else(|| if set(prefs, "lyricsUpper") { "uppercase".into() } else { "none".into() }),
                "shadow": on(prefs, "lyricsShadow"), "title": on(prefs, "lyricsTitle"), "offset": prefs["lyricsOffset"].as_i64().unwrap_or(0),
                "hidePaused": on(prefs, "lyricsHidePaused"), "hideNone": on(prefs, "lyricsHideNone"),
                "textGrad": set(prefs, "lyricsTextGrad"), "color2": s("lyricsColor2", "#9ad1ff"),
                "hiGrad": set(prefs, "lyricsHiGrad"), "hi2": s("lyricsHi2", "#ff8ad8"), "gradDir": s("lyricsGradDir", "90deg"),
                "outline": set(prefs, "lyricsOutline"), "outlineSize": prefs["lyricsOutlineSize"].as_u64().unwrap_or(4), "outlineColor": s("lyricsOutlineColor", "#000000"),
                "outlineOpacity": prefs["lyricsOutlineOpacity"].as_f64().unwrap_or(1.0),
                "boxColor": s("lyricsBoxColor", "#0a0a0e"), "boxGrad": set(prefs, "lyricsBoxGrad"), "boxColor2": s("lyricsBoxColor2", "#2a1450"),
                "boxDir": s("lyricsBoxDir", "135deg"), "boxOpacity": prefs["lyricsBoxOpacity"].as_f64().unwrap_or(0.62),
            })
}

/// Two colours from a cover (its upper-left and lower-right halves), bright enough to tint the
/// widget: the same idea as the web app's accent colours
/// The cover's two colours, as the web app's artPalette: the cover seen at 32 x 32, its vivid pixels
/// sorted into twelve hues, the strongest hue, and a clearly different one (two hues away, at least
/// 15% as strong) if there is one, else "" (apply_look then uses a darker shade of the first). Tuned
/// to the theme in apply_look (look::tune_art)
pub fn accents(px: &slint::SharedPixelBuffer<slint::Rgba8Pixel>) -> (String, String) {
    let (w, h) = (px.width() as usize, px.height() as usize);
    let data = px.as_slice();
    if w == 0 || h == 0 {
        return ("#8e9bff".into(), String::new());
    }
    // [r, g, b, weight] for each twelfth of the hue circle
    let mut buckets = [[0f32; 4]; 12];
    for y in 0..32 {
        for x in 0..32 {
            let p = data[(y * h / 32) * w + x * w / 32];
            let (r, g, b) = (p.r as f32 / 255.0, p.g as f32 / 255.0, p.b as f32 / 255.0);
            let (max, min) = (r.max(g).max(b), r.min(g).min(b));
            let l = (max + min) / 2.0;
            let d = max - min;
            if d == 0.0 {
                continue;
            }
            let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
            let sixths = if max == r { (g - b) / d + if g < b { 6.0 } else { 0.0 } } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
            let hue = sixths / 6.0;
            // vivid and mid-bright counts; greys, near-blacks and near-whites don't
            let wt = s * (1.0 - (l - 0.5).abs() * 1.8).max(0.0);
            if wt < 0.05 {
                continue;
            }
            let k = ((hue * 12.0) as usize) % 12;
            buckets[k][0] += p.r as f32 * wt;
            buckets[k][1] += p.g as f32 * wt;
            buckets[k][2] += p.b as f32 * wt;
            buckets[k][3] += wt;
        }
    }
    let mut order: Vec<usize> = (0..12).filter(|&k| buckets[k][3] > 0.0).collect();
    order.sort_by(|a, b| buckets[*b][3].total_cmp(&buckets[*a][3]));
    let Some(&first) = order.first() else { return ("#8e9bff".into(), String::new()) };
    let apart = |a: usize, b: usize| (a as i32 - b as i32).abs().min(12 - (a as i32 - b as i32).abs());
    let second = order.iter().copied().find(|&k| apart(k, first) >= 2 && buckets[k][3] >= buckets[first][3] * 0.15);
    let hex = |k: usize| {
        let s = buckets[k];
        format!("#{:02x}{:02x}{:02x}", (s[0] / s[3]).round() as u8, (s[1] / s[3]).round() as u8, (s[2] / s[3]).round() as u8)
    };
    (hex(first), second.map(hex).unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_songs_waveform_is_its_bars_loudness() {
        // (quiet intro, loud middle, quiet end: in 4 bars, the loudest full, 24 dB under it the lowest)
        let db = [-30.0, -30.0, -6.0, -6.0, -6.0, -6.0, -18.0, -18.0];
        assert_eq!(wave_bars(&db, 4), vec![0.15, 1.0, 1.0, 0.5]);
        // (more bars than measured: each one still from one of them)
        assert_eq!(wave_bars(&[-6.0, -18.0], 4).len(), 4);
        assert!(wave_bars(&[], 4).is_empty());
    }

    /// Neon Sign, Frosted Glass and Minimal: a Card in that theme (Neon flickering on); done again, the same
    #[test]
    fn the_old_designs_become_a_layout_and_a_theme() {
        let mut p = json!({ "widgetDesign": "neon", "widgetOutputs": [{ "widgetDesign": "minimal", "wFade": false }, { "widgetDesign": "vinyl" }] });
        widget_split_all(&mut p);
        assert_eq!((&p["widgetDesign"], &p["widgetTheme"], &p["wEnter"]), (&json!("card"), &json!("neon"), &json!("flicker")));
        let o = &p["widgetOutputs"];
        assert_eq!((&o[0]["widgetDesign"], &o[0]["widgetTheme"], &o[0]["wEnter"]), (&json!("card"), &json!("clear"), &json!("none")));
        assert!(o[1]["widgetTheme"].is_null() && o[1]["widgetDesign"] == "vinyl");
        // (a theme picked since: kept)
        let mut q = json!({ "widgetDesign": "frosted", "widgetTheme": "paper" });
        widget_split_all(&mut q);
        assert_eq!((&q["widgetDesign"], &q["widgetTheme"]), (&json!("card"), &json!("paper")));
        let again = p.clone();
        widget_split_all(&mut p);
        assert_eq!(p, again);
    }

    #[test]
    fn alerts_follow_the_web_apps_settings() {
        let prefs = json!({ "alertsOn": true, "alertOrder": ["bits", "nonsense"], "alertOff": ["ban"], "alertSounds": { "follow": { "name": "a.mp3", "at": 5 } } });
        let c = alerts_cfg(&prefs);
        let order: Vec<&str> = c["order"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(order[0], "bits");
        assert!(!order.contains(&"ban") && !order.contains(&"nonsense") && order.contains(&"watchstreak"));
        assert_eq!(c["sounds"]["follow"], "5");
        assert_eq!(alerts_cfg(&json!({}))["on"], false);
        let c = alerts_cfg(&json!({ "alertsOn": true, "alertCustom": [{ "id": "hydrate", "name": "Hydrate" }], "alertEdit": { "ban": { "color": "#ff0000", "secs": 8 } }, "alertImages": { "ban": { "at": 7 } } }));
        assert_eq!(c["custom"][0], "hydrate");
        assert_eq!((c["kinds"]["ban"]["color"].as_str(), c["kinds"]["ban"]["secs"].as_f64(), c["kinds"]["ban"]["image"].as_str()), (Some("#ff0000"), Some(8.0), Some("7")));
        assert_eq!(c["kinds"]["hydrate"]["name"], "Hydrate");
        assert!(c["order"].as_array().unwrap().iter().any(|k| k == "hydrate"));
    }

    #[test]
    fn a_red_cover_gives_red_accents() {
        let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(20, 20);
        for p in px.make_mut_slice() {
            *p = slint::Rgba8Pixel { r: 120, g: 10, b: 10, a: 255 };
        }
        let (a, b) = accents(&px);
        assert_eq!((a.as_str(), b.as_str()), ("#780a0a", ""));
        // half red, half blue: the two, the bigger first
        let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(20, 20);
        for (i, p) in px.make_mut_slice().iter_mut().enumerate() {
            *p = if i % 20 < 12 { slint::Rgba8Pixel { r: 200, g: 30, b: 30, a: 255 } } else { slint::Rgba8Pixel { r: 30, g: 30, b: 200, a: 255 } };
        }
        assert_eq!(accents(&px), ("#c81e1e".to_string(), "#1e1ec8".to_string()));
        // grey: nothing to take
        let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(8, 8);
        for p in px.make_mut_slice() { *p = slint::Rgba8Pixel { r: 90, g: 90, b: 90, a: 255 }; }
        assert_eq!(accents(&px).1, "");
    }
}

#[cfg(test)]
mod alert_tests {
    use super::*;

    #[test]
    fn the_widget_hears_each_alerts_own_settings() {
        let prefs = json!({
            "alertsOn": true, "alertTrans": "collage", "alertCAngle": 30, "alertCDir": "ltr",
            "alertEdit": { "follow": { "color": "#2ecc71", "color2": "#3b82f6", "cpal": "sunset", "cicons": ["rocket"], "cstyle": { "icon:rocket": { "bg": "#ff8800" } }, "music": true, "secs": "sound", "sdelay": 500, "crop": { "x": 70 } } },
            "alertSounds": { "follow": { "name": "ding.wav", "at": 1 } },
            "alertLevels": { "follow": { "auto": -1.0, "adj": 2.0, "ms": 1200 } },
            "alertCollage": { "follow": [{ "name": "a.png", "at": 5 }, null] },
        });
        let c = alerts_cfg(&prefs);
        let f = &c["kinds"]["follow"];
        assert_eq!(f["color2"], "#3b82f6");
        assert_eq!(f["colors"][0], "#ff6b6b");
        assert_eq!(f["cicons"][0], "rocket");
        assert_eq!(f["cstyle"]["icon:rocket"]["bg"], "#ff8800");
        assert_eq!((f["music"].clone(), f["secs"].clone(), f["sdelay"].clone()), (json!(true), json!("sound"), json!(500)));
        assert_eq!((f["gain"].as_f64(), f["sndMs"].as_u64()), (Some(1.0), Some(1200)));
        assert_eq!(f["cpics"], json!(["5", ""]));
        assert_eq!(c["collage"]["angle"], 30.0);
        assert_eq!(c["collage"]["dir"], "ltr");
    }
}

#[cfg(test)]
mod banter_tests {
    #[test]
    fn each_line_once_before_any_repeats() {
        let mut seen = std::collections::HashSet::new();
        for _ in 0..super::LIKE_LINES.len() {
            super::like_banter(&serde_json::json!({}), "amy");
            seen.insert(super::like_note());
        }
        assert_eq!(seen.len(), super::LIKE_LINES.len());
        assert!(seen.iter().all(|s| s.contains("amy") && s.starts_with('\u{2665}')));
    }
}
