// The widget's alerts, and their order (the web app's js/widget.js and js/alertmedia.js), as settings
// pages: the list (each switched on or off, opened, tried, moved up or down: the higher, the sooner when
// several are waiting; + a custom one, set off by a web request with its trigger), and an alert's own
// page (its name and words, colours, how long, animation, icon or picture, sound with its level, delay
// and whether the app plays it itself). The web app's prefs: alertOrder, alertOff, alertEdit,
// alertCustom, alertSounds, alertImages, alertLevels. (A picture's crop and a collage's own pictures are
// still set in the web app.)

use serde_json::{json, Map, Value};

/// [id, name in Settings, test values, heading, main line]
pub const KINDS: [(&str, &str, &str, &str, &str); 13] = [
    ("follow", "Follows", r#"{"user":"A new friend"}"#, "New Follower", "{user}"),
    ("sub", "Subscriptions", r#"{"user":"A loyal viewer","amount":"6","message":"Six months already!"}"#, "New Subscriber", "{user}"),
    ("gift", "Gifted Subs", r#"{"user":"A generous viewer","amount":"5"}"#, "Gifted Subs", "{user} gifted {amount} subs"),
    ("bits", "Bits", r#"{"user":"A cheerful viewer","amount":"500","message":"gg!"}"#, "{amount} Bits", "{user}"),
    ("kicks", "Kicks", r#"{"user":"A kind viewer","amount":"100","message":"Love it"}"#, "{amount} Kicks", "{user}"),
    ("donation", "Donations", r#"{"user":"A kind viewer","amount":"$10.00","message":"Love the stream"}"#, "Donation", "{user} · {amount}"),
    ("raid", "Raids & Hosts", r#"{"user":"A fellow streamer","amount":"42"}"#, "{amount} Raiders", "{user} is here!"),
    ("hypetrain", "Hype Trains", r#"{"amount":"3"}"#, "Hype Train", "Level {amount}"),
    ("poll", "Polls", r#"{"user":"Which track next?","message":"Vote now!"}"#, "Poll", "{user}"),
    ("ban", "Bans", r#"{"user":"A troll"}"#, "Banned", "{user}"),
    ("watchstreak", "Watch Streaks", r#"{"user":"A regular","amount":"10"}"#, "Watch Streak", "{user} · {amount} streams"),
    // (a song request you like while it plays: a thank-you to whoever asked for it)
    ("liked", "Liked Requests", r#"{"user":"A viewer","message":"Great call, A viewer."}"#, "Request Liked", "{user}"),
    // (the stream's game changing, from Streamer.bot: its cover art as the alert's picture)
    ("game", "Game Changes", r#"{"user":"Elden Ring","message":"Back in the Lands Between","image":"https://static-cdn.jtvnw.net/ttv-boxart/512953-285x380.jpg","platform":"twitch"}"#, "Now Streaming", "{user}"),
];
const ICONS: [(&str, &str); 17] = [
    ("follow", "Heart"), ("sub", "Star"), ("gift", "Gift"), ("bits", "Gem"), ("kicks", "Lightning"), ("donation", "Money"),
    ("raid", "People"), ("hypetrain", "Train"), ("poll", "Chart"), ("ban", "No Entry"), ("watchstreak", "Flame"),
    ("bell", "Bell"), ("trophy", "Trophy"), ("hammer", "Hammer"), ("rocket", "Rocket"), ("music", "Music"), ("sparkle", "Sparkles"),
];
const PALETTES: [(&str, &str); 11] = [("alert", "Alert's Colours"), ("rainbow", "Rainbow"), ("neon", "Neon"), ("sunset", "Sunset"), ("ocean", "Ocean"), ("forest", "Forest"), ("candy", "Candy"), ("fire", "Fire"), ("streamer", "Streaming Sites"), ("mono", "Black & White"), ("custom", "Your Own")];
const COLLAGE_MAX: usize = 6;
const ANIMS: [(&str, &str); 5] = [("slide", "Slide"), ("pop", "Pop"), ("fade", "Fade"), ("bounce", "Bounce"), ("flip", "Flip")];

fn builtin(k: &str) -> Option<&'static (&'static str, &'static str, &'static str, &'static str, &'static str)> { KINDS.iter().find(|x| x.0 == k) }

fn custom(prefs: &Value) -> Vec<Value> {
    prefs["alertCustom"].as_array().cloned().unwrap_or_default().into_iter().filter(|c| c["id"].as_str().is_some_and(|s| !s.is_empty())).collect()
}

fn edits(prefs: &Value, k: &str) -> Map<String, Value> { prefs["alertEdit"][k].as_object().cloned().unwrap_or_default() }

pub fn name(prefs: &Value, k: &str) -> String {
    if let Some(n) = edits(prefs, k).get("name").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) { return n.to_string(); }
    if let Some(b) = builtin(k) { return b.1.to_string(); }
    custom(prefs).iter().find(|c| c["id"] == k).and_then(|c| c["name"].as_str().map(String::from)).unwrap_or_else(|| k.to_string())
}

/// The alert this one's a variant of (Follows 2 is one of Follows), or None if it's an alert of its own
pub fn variant_of(prefs: &Value, k: &str) -> Option<String> {
    if builtin(k).is_some() { return None; }
    custom(prefs).iter().find(|c| c["id"] == k).and_then(|c| c["of"].as_str().filter(|s| !s.is_empty()).map(String::from))
}

/// An alert's variants, in the order they were added
pub fn variants(prefs: &Value, k: &str) -> Vec<String> {
    custom(prefs).iter().filter(|c| c["of"] == k).filter_map(|c| c["id"].as_str().map(String::from)).collect()
}

/// The alert whose event sets this one off: itself, or the one it's a variant of
fn base(prefs: &Value, k: &str) -> String { variant_of(prefs, k).unwrap_or_else(|| k.to_string()) }

/// Every alert, highest first: your order, then any new ones (a new variant right after its alert)
pub fn order(prefs: &Value) -> Vec<String> {
    let all: Vec<String> = KINDS.iter().map(|k| k.0.to_string()).chain(custom(prefs).iter().filter_map(|c| c["id"].as_str().map(String::from))).collect();
    let mut out: Vec<String> = prefs["alertOrder"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).filter(|k| all.contains(k)).collect();
    for k in all {
        if out.contains(&k) { continue; }
        let of = variant_of(prefs, &k);
        let after = of.and_then(|b| out.iter().rposition(|x| *x == b || variant_of(prefs, x).as_ref() == Some(&b)));
        match after { Some(i) => out.insert(i + 1, k), None => out.push(k) }
    }
    out
}

fn off(prefs: &Value, k: &str) -> bool { prefs["alertOff"].as_array().is_some_and(|l| l.iter().any(|x| x == k)) }

// ---------- the list ----------
/// An alert as its tile (and the editor's canvas) shows it: its words filled in with its test values, its
/// colours (its own, or none for the ones set for all), its icon as a character, whether it has a picture
/// and a sound
pub struct Tile { pub key: String, pub name: String, pub head: String, pub line: String, pub on: bool, pub c1: Option<String>, pub c2: Option<String>, pub icon: &'static str, pub pic: bool, pub sound: bool, pub own: bool, pub of: String }

/// An icon's character, for a tile: the alert's own icon, or the one picked for it
fn icon_char(id: &str) -> &'static str {
    match id {
        "follow" => "\u{2665}", "sub" => "\u{2605}", "gift" => "\u{2756}", "bits" => "\u{25C6}", "kicks" => "\u{26A1}", "donation" => "$",
        "raid" => "\u{00BB}", "hypetrain" => "\u{25B2}", "poll" => "\u{2261}", "ban" => "\u{00D7}", "watchstreak" => "\u{25CF}", "liked" => "\u{2665}", "game" => "\u{25B6}",
        "bell" => "\u{266B}", "trophy" => "\u{2605}", "hammer" => "\u{00D7}", "rocket" => "\u{25B2}", "music" => "\u{266A}", "sparkle" => "\u{2605}",
        _ => "\u{25C6}",
    }
}

/// Its words with the test values in: {user}, {amount}, {message}
fn filled(t: &str, k: &str) -> String {
    let s = sample(k);
    let g = |x: &str| s.get(x).and_then(|v| v.as_str()).unwrap_or("").to_string();
    t.replace("{user}", &g("user")).replace("{amount}", &g("amount")).replace("{message}", &g("message"))
}

/// One alert's tile; `e` its settings as they are (the page's, unsaved, on its own page)
pub fn tile_of(prefs: &Value, k: &str, e: &Map<String, Value>, on: bool) -> Tile {
    let of = variant_of(prefs, k);
    let bk = base(prefs, k);
    let b = builtin(&bk);
    let get = |x: &str| e.get(x).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(String::from);
    let head = get("head").unwrap_or_else(|| b.map(|b| b.3).unwrap_or("{user}").to_string());
    let line = get("main").unwrap_or_else(|| b.map(|b| b.4).unwrap_or("{message}").to_string());
    let icon = get("icon").unwrap_or_else(|| if b.is_some() { bk.clone() } else { "bell".into() });
    Tile {
        key: k.to_string(), name: name(prefs, k), head: filled(&head, &bk), line: filled(&line, &bk), on,
        c1: get("color"), c2: get("color2"), icon: icon_char(&icon),
        pic: prefs["alertImages"][k].is_object(), sound: prefs["alertSounds"][k].is_object(), own: b.is_none() && of.is_none(), of: of.map(|o| name(prefs, &o)).unwrap_or_default(),
    }
}

/// Every alert's tile, in their order, switched on or off as the page has them
pub fn tiles(prefs: &Value, vals: &Map<String, Value>) -> Vec<Tile> {
    order(prefs).into_iter().map(|k| {
        let on = vals.get(&format!("on:{k}")).and_then(|v| v.as_bool()).unwrap_or(!off(prefs, &k));
        tile_of(prefs, &k, &edits(prefs, &k), on)
    }).collect()
}

/// The editor's own settings as a tile's (the page's values: e.color only with Own Colours on)
pub fn edit_tile(prefs: &Value, k: &str, vals: &Map<String, Value>) -> Tile {
    let own = vals.get("own").and_then(|v| v.as_bool()) == Some(true);
    let mut e = Map::new();
    for key in EDIT_KEYS {
        if let Some(v) = vals.get(&format!("e.{key}")) { if (key != "color" && key != "color2") || own { e.insert(key.into(), v.clone()); } }
    }
    tile_of(prefs, k, &e, !off(prefs, k))
}

pub fn list_values(prefs: &Value) -> Map<String, Value> {
    order(prefs).into_iter().map(|k| (format!("on:{k}"), json!(!off(prefs, &k)))).collect()
}

pub fn list_fields(prefs: &Value) -> Vec<Value> {
    let _ = prefs;
    let mut f = vec![json!({ "key": "", "label": "Click an alert to change its words, picture and sound. Test shows it on stream. When several are waiting, the one further left shows first: move one with its arrows. For a second look for the same event, open its alert and click Variants.", "note": "", "type": "note" })];
    // (each one as a tile: a small picture of the alert itself, its place, its name and switch)
    f.push(json!({ "key": "alTiles", "label": "", "note": "", "type": "alerttiles" }));
    f.push(json!({ "key": "alNew", "label": "", "note": "One of your own, set off by a web request with its trigger.", "type": "button", "value": "New Alert" }));
    f
}

/// Saved: the ones switched off
pub fn list_save(prefs: &Value, vals: &Map<String, Value>) -> Vec<(&'static str, Value)> {
    let offs: Vec<Value> = order(prefs).into_iter().filter(|k| vals.get(&format!("on:{k}")).and_then(|v| v.as_bool()) == Some(false)).map(|k| json!(k)).collect();
    vec![("alertOff", json!(offs))]
}

/// Moved up (by -1) or down (by 1)
pub fn moved(prefs: &Value, k: &str, by: i32) -> Value {
    let mut ks = order(prefs);
    if let Some(i) = ks.iter().position(|x| x == k) {
        let j = (i as i32 + by).clamp(0, ks.len() as i32 - 1) as usize;
        ks.swap(i, j);
    }
    json!(ks)
}

/// A new custom alert's trigger, and the list with it
pub fn added(prefs: &Value) -> (String, Value) {
    let have = |id: &str| builtin(id).is_some() || custom(prefs).iter().any(|c| c["id"] == id);
    let (mut n, mut id) = (1, "custom".to_string());
    while have(&id) { n += 1; id = format!("custom-{n}"); }
    let mut all = custom(prefs);
    all.push(json!({ "id": id, "name": format!("New Alert{}", if n > 1 { format!(" {n}") } else { String::new() }) }));
    (id, json!(all))
}

/// A new variant of an alert (of the same one, if it's a variant itself), starting as a copy of it: what to
/// save, and its id. (Its sound and pictures are copied by the caller)
pub fn variant_added(prefs: &Value, from: &str) -> (String, Vec<(&'static str, Value)>) {
    let of = base(prefs, from);
    let stem: String = of.chars().take(26).collect();
    let mut n = 2;
    while builtin(&format!("{stem}_{n}")).is_some() || custom(prefs).iter().any(|c| c["id"] == format!("{stem}_{n}")) { n += 1; }
    let id = format!("{stem}_{n}");
    let mut all = custom(prefs);
    all.push(json!({ "id": id, "name": format!("{} {n}", name(prefs, &of)), "of": of }));
    let copied = |key: &str| {
        let mut m = prefs[key].as_object().cloned().unwrap_or_default();
        if let Some(mut v) = m.get(from).cloned() {
            if key == "alertEdit" { if let Some(o) = v.as_object_mut() { for x in ["name", "vmin", "vplat", "vwho", "vfreq"] { o.remove(x); } } }
            m.insert(id.clone(), v);
        }
        Value::Object(m)
    };
    let out = vec![("alertCustom", json!(all)), ("alertEdit", copied("alertEdit")), ("alertSounds", copied("alertSounds")), ("alertImages", copied("alertImages")), ("alertLevels", copied("alertLevels")), ("alertCollage", copied("alertCollage"))];
    (id, out)
}

/// What an alert's amount counts, for a variant's lowest one; None when it has none
fn amount_name(k: &str) -> Option<&'static str> {
    Some(match k {
        "sub" => "Months Subscribed", "gift" => "Subs Gifted", "bits" => "Bits", "kicks" => "Kicks", "raid" => "Raiders", "hypetrain" => "Level", "watchstreak" => "Streams in a Row",
        "follow" | "poll" | "ban" | "liked" | "game" => return None,
        _ => "Amount",
    })
}

/// When a variant shows, as the widget reads it: what it's of, and its conditions (none: it takes turns)
pub fn variant_rules(prefs: &Value) -> Value {
    let mut m = Map::new();
    for c in custom(prefs) {
        let (Some(id), Some(of)) = (c["id"].as_str(), c["of"].as_str().filter(|s| !s.is_empty())) else { continue };
        let e = edits(prefs, id);
        let num = |k: &str| e.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().replace(',', "").parse().ok()))).filter(|x| *x > 0.0);
        let who: Vec<String> = e.get("vwho").and_then(|v| v.as_str()).unwrap_or("").split(',').map(|s| s.trim().trim_start_matches('@').to_lowercase()).filter(|s| !s.is_empty()).collect();
        m.insert(id.into(), json!({ "of": of, "min": num("vmin").unwrap_or(0.0), "plat": e.get("vplat").and_then(|v| v.as_str()).unwrap_or(""), "who": who, "freq": num("vfreq").unwrap_or(1.0) }));
    }
    Value::Object(m)
}

/// A variant's conditions in a few words, for its alert's page
fn variant_says(prefs: &Value, k: &str) -> String {
    let r = &variant_rules(prefs)[k];
    let mut say = Vec::new();
    if let Some(w) = r["who"].as_array().filter(|w| !w.is_empty()) { say.push(format!("only for {}", w.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", "))); }
    if r["min"].as_f64().unwrap_or(0.0) > 0.0 { say.push(format!("from {} up", r["min"].as_f64().unwrap_or(0.0))); }
    if let Some(p) = PLATFORMS.iter().find(|p| !p.0.is_empty() && r["plat"] == p.0) { say.push(format!("on {}", p.1)); }
    let t = if say.is_empty() { "takes turns with the main one".to_string() } else { say.join(", ") };
    let mut c = t.chars();
    let t = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    if off(prefs, k) { format!("Switched off. {t}.") } else { format!("{t}.") }
}

const PLATFORMS: [(&str, &str); 5] = [("", "Any"), ("twitch", "Twitch"), ("kick", "Kick"), ("youtube", "YouTube"), ("tiktok", "TikTok")];

/// A custom alert gone, with its settings (its files are taken out by the caller)
pub fn deleted(prefs: &Value, k: &str) -> Vec<(&'static str, Value)> {
    let without = |key: &str| { let mut m = prefs[key].as_object().cloned().unwrap_or_default(); m.remove(k); Value::Object(m) };
    let list = |key: &str| json!(prefs[key].as_array().cloned().unwrap_or_default().into_iter().filter(|x| x != k).collect::<Vec<_>>());
    vec![
        ("alertCustom", json!(custom(prefs).into_iter().filter(|c| c["id"] != k).collect::<Vec<_>>())),
        ("alertEdit", without("alertEdit")), ("alertSounds", without("alertSounds")), ("alertImages", without("alertImages")), ("alertLevels", without("alertLevels")), ("alertCollage", without("alertCollage")),
        ("alertOrder", list("alertOrder")), ("alertOff", list("alertOff")),
    ]
}

/// What Test sends: its event's test values, shown as this very alert (never another of its variants)
pub fn test_alert(prefs: &Value, k: &str) -> Map<String, Value> {
    let mut m = sample(&base(prefs, k));
    m.insert("look".into(), json!(k));
    m
}

/// An event's test values (a custom one: someone, 1)
fn sample(k: &str) -> Map<String, Value> {
    let sample: Value = builtin(k).and_then(|b| serde_json::from_str(b.2).ok()).unwrap_or_else(|| json!({ "user": "Someone", "amount": "1", "message": "" }));
    let mut m = Map::new();
    for (a, b) in [("type", json!(k)), ("user", json!("")), ("amount", json!("")), ("message", json!(""))] { m.insert(a.into(), b); }
    if let Some(o) = sample.as_object() { for (a, b) in o { m.insert(a.clone(), b.clone()); } }
    m.insert("test".into(), json!(true));
    m
}

// ---------- an alert's own page ----------
const EDIT_KEYS: [&str; 16] = ["vmin", "vplat", "vwho", "vfreq", "name", "head", "main", "color", "color2", "secs", "anim", "icon", "sdelay", "music", "tstart", "tend"];

/// A number field's value (typed in: a number, or text of one); 0 if it isn't one
fn ms_of(v: Option<&Value>) -> u64 {
    v.and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()))).map(|x| x.max(0.0).round() as u64).unwrap_or(0)
}

/// Its sound's waveform: its measured outline's 160 steps, each as loud as it plays (0 to 1, with its
/// automatic level and your own change, `gain` dB)
fn wave_heights(env: &[Value], gain: f64) -> Vec<String> {
    let g = 10f64.powf(gain / 20.0);
    env.iter().filter_map(|x| x.as_f64()).map(|a| format!("{:.3}", (a * g).clamp(0.02, 1.0))).collect()
}

/// The gain its sound plays at, in dB, as its page has it now: the automatic level, and your own change
pub fn gain_of(vals: &Map<String, Value>) -> f64 {
    let n = |k: &str| vals.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
    n("lv.auto") + n("adj")
}

/// Its trims as its page has them now, in ms
pub fn trims_of(vals: &Map<String, Value>) -> (u64, u64) { (ms_of(vals.get("e.tstart")), ms_of(vals.get("e.tend"))) }

/// Its sound's waveform row, as its page has it now (none until it's measured)
pub fn wave_field(prefs: &Value, k: &str, vals: &Map<String, Value>) -> Option<Value> {
    let file = prefs["alertSounds"][k]["name"].as_str()?;
    let lv = &prefs["alertLevels"][k];
    let env = lv["env"].as_array().filter(|e| !e.is_empty())?;
    let ms = lv["ms"].as_u64().unwrap_or(0).max(1);
    let (ts, te) = trims_of(vals);
    let frac = |x: u64| format!("{:.4}", (x as f64 / ms as f64).clamp(0.0, 1.0));
    let wave: Vec<String> = [frac(ts), frac(te)].into_iter().chain(wave_heights(env, gain_of(vals))).collect();
    let kept = ms.saturating_sub(ts + te);
    Some(json!({ "key": "", "type": "wave", "label": file, "note": format!("Drag either edge to trim it. The shaded parts are left out. The taller it is, the louder it plays. It plays for {:.1} s.", kept as f64 / 1000.0), "labels": wave, "ms": ms, "kind": k }))
}

/// How long its sound goes on after the alert shows, in seconds (its trims and delay in it); 0 with none
fn sound_secs(prefs: &Value, k: &str, (ts, te): (u64, u64), delay: u64) -> f64 {
    if !prefs["alertSounds"][k].is_object() { return 0.0; }
    match prefs["alertLevels"][k]["ms"].as_u64().unwrap_or(0).saturating_sub(ts + te) { 0 => 0.0, ms => (ms + delay) as f64 / 1000.0 }
}

/// What an alert's page says when its sound outlasts the duration picked there ("" when it doesn't)
pub fn longer_here(prefs: &Value, k: &str, vals: &Map<String, Value>) -> String {
    let n = |v: Option<&Value>| v.and_then(|v| v.as_f64());
    let picked = match vals.get("dur").and_then(|v| v.as_str()).unwrap_or("") {
        "sound" => return String::new(),
        "own" => n(vals.get("e.secs")).unwrap_or(5.0),
        _ => prefs["alertSecs"].as_f64().unwrap_or(5.0),
    };
    let snd = sound_secs(prefs, k, trims_of(vals), ms_of(vals.get("e.sdelay")));
    if snd > picked { format!("The sound is longer than this ({snd:.1} s), so the alert stays up until it ends.") } else { String::new() }
}

/// What Alert Duration says, for all of them
pub fn duration_note(prefs: &Value, secs: f64) -> String {
    format!("How long each alert stays up. For one alert to have a different time, click it below, then Duration. {}", longer_note(prefs, secs)).trim().to_string()
}

/// The alerts that stay up past the time set for all of them, for their sound: what to say about them
pub fn longer_note(prefs: &Value, secs: f64) -> String {
    let long: Vec<String> = order(prefs).into_iter().filter(|k| {
        let e = edits(prefs, k);
        let own = e.get("secs").is_some_and(|v| !v.is_null() && v != "");
        !own && !prefs["alertOff"].as_array().is_some_and(|o| o.iter().any(|x| x == k.as_str()))
            && sound_secs(prefs, k, (ms_of(e.get("tstart")), ms_of(e.get("tend"))), ms_of(e.get("sdelay"))) > secs
    }).map(|k| name(prefs, &k)).collect();
    match long.len() {
        0 => String::new(),
        1..=3 => format!("Stays up longer, until the sound ends: {}.", long.join(", ")),
        n => format!("Stays up longer, until the sound ends: {}, and {} more.", long[..3].join(", "), n - 3),
    }
}

pub fn edit_values(prefs: &Value, k: &str) -> Map<String, Value> {
    let e = edits(prefs, k);
    let mut m = Map::new();
    for key in EDIT_KEYS { m.insert(format!("e.{key}"), e.get(key).cloned().unwrap_or(json!(""))); }
    // (its duration: as set for all, its own in seconds, or its sound's)
    m.insert("dur".into(), json!(match e.get("secs") { Some(v) if v == "sound" => "sound", Some(v) if v.is_number() => "own", _ => "" }));
    if !m["e.secs"].is_number() { m.insert("e.secs".into(), json!(prefs["alertSecs"].as_f64().unwrap_or(5.0))); }
    m.insert("own".into(), json!(e.get("color").and_then(|v| v.as_str()).is_some_and(|s| !s.is_empty())));
    if m["e.color"] == "" { m.insert("e.color".into(), json!("#8e9bff")); }
    if m["e.color2"] == "" { m.insert("e.color2".into(), json!("#b38cff")); }
    m.insert("e.music".into(), json!(e.get("music").and_then(|v| v.as_bool()).unwrap_or(false)));
    m.insert("adj".into(), json!(prefs["alertLevels"][k]["adj"].as_f64().unwrap_or(0.0)));
    // (what brings it to about as loud as the others: measured again as it's trimmed)
    m.insert("lv.auto".into(), json!(prefs["alertLevels"][k]["auto"].as_f64().unwrap_or(0.0)));
    // its picture's crop (the web app's: where the middle is, 0 to 100; zoom 1 to 4; fit or fill)
    let c = e.get("crop").cloned().unwrap_or(Value::Null);
    m.insert("crop.fit".into(), json!(c["fit"].as_str().unwrap_or("contain")));
    m.insert("crop.z".into(), json!(c["z"].as_f64().unwrap_or(1.0)));
    m.insert("crop.x".into(), json!(c["x"].as_f64().unwrap_or(50.0)));
    m.insert("crop.y".into(), json!(c["y"].as_f64().unwrap_or(50.0)));
    // its collage: the icons chosen, the tiles' colours
    let chosen: Vec<String> = e.get("cicons").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    for (id, _) in ICONS { m.insert(format!("ci:{id}"), json!(chosen.iter().any(|c| c == id))); }
    m.insert("cpal".into(), json!(e.get("cpal").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("alert")));
    let own: Vec<String> = e.get("cpalOwn").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    m.insert("cpalOwn".into(), json!(if own.is_empty() { "#ff4d6d, #ffb703, #4cc9f0".to_string() } else { own.join(", ") }));
    if builtin(k).is_none() { m.insert("e.name".into(), json!(name(prefs, k))); }
    m
}

pub fn edit_fields(prefs: &Value, k: &str, vals: &Map<String, Value>) -> Vec<Value> {
    let of = variant_of(prefs, k);
    let bk = base(prefs, k);
    // (its event, for its usual words and icon; its name and Delete are a custom one's)
    let b = builtin(&bk);
    let own = builtin(k).is_none();
    let s = |key: &str| vals.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let field = |key: &str, label: &str, note: &str, kind: &str| json!({ "key": key, "label": label, "note": note, "type": kind });
    let sel = |key: &str, label: &str, note: &str, opts: Vec<(Value, String)>| json!({ "key": key, "label": label, "note": note, "type": "select", "options": opts.iter().map(|o| o.0.clone()).collect::<Vec<_>>(), "labels": opts.iter().map(|o| o.1.clone()).collect::<Vec<_>>() });
    let button = |key: String, label: &str, press: &str, note: &str| json!({ "key": key, "label": label, "note": note, "type": "button", "value": press });
    // (a few buttons on one line, beside a name: one card, not one each)
    let buttons = |label: &str, note: &str, acts: Vec<(String, &str)>| json!({ "key": "", "label": label, "note": note, "type": "hit", "actions": acts.iter().map(|a| a.0.clone()).collect::<Vec<_>>(), "labels": acts.iter().map(|a| a.1).collect::<Vec<_>>() });
    let note = |t: &str| json!({ "key": "", "label": t, "note": "", "type": "note" });
    let mut f = Vec::new();
    // (the alert itself, to type on, above the tabs; its waveform and the rest in them)
    f.push(json!({ "key": "alCanvas", "label": "", "note": "", "type": "alertcanvas", "kind": k }));

    // When: a variant's conditions
    if let Some(of) = &of {
        let main = name(prefs, of);
        f.push(note("When It Shows"));
        f.push(note(&format!("This is a variant of {main}. Leave everything here empty and it takes turns with {main} at random. Fill something in and it shows every time that fits, in place of {main}.")));
        if let Some(label) = amount_name(of) { f.push(field("e.vmin", &format!("{label}, at Least"), "Empty: any. If several variants fit, the highest one shows.", "number")); }
        if of == "game" { f.push(field("e.vwho", "Only for These Games", "Empty: any. Put commas between them.", "text")); }
        else if of != "poll" && of != "hypetrain" { f.push(field("e.vwho", "Only for These People", "Their names, with commas between. Empty: anyone.", "text")); }
        f.push(sel("e.vplat", "Only On", "Needs your bot to say where it came from. Streamer.bot does.", PLATFORMS.iter().map(|(v, l)| (json!(v), l.to_string())).collect()));
        f.push(sel("e.vfreq", "How Often", "When it's taking turns.", vec![(json!(0.25), "Rarely".into()), (json!(0.5), "Half as Often".into()), (json!(""), "As Often as the Others".into()), (json!(2), "Twice as Often".into()), (json!(4), "Most of the Time".into())]));
    }

    // Words: what it says, how long it shows, how it comes in, its colours
    f.push(note("Words"));
    match b.filter(|_| !own) {
        Some(b) => f.push(field("e.name", "Name", &format!("In Settings. Empty: {}.", b.1), "text")),
        None => {
            f.push(field("e.name", "Name", "", "text"));
            let says = if of.is_some() { "Optional: your bot's web request with this type always shows this variant." } else { "Your bot's web request sets it off with this type." };
            f.push(json!({ "key": "", "label": "Trigger", "note": says, "type": "info", "value": format!("type={k}"), "copy": k }));
        }
    }
    let (head, main) = b.map(|b| (b.3, b.4)).unwrap_or(("{user}", "{message}"));
    f.push(field("e.head", "Heading", &format!("Empty: \"{head}\". {{user}}, {{amount}} and {{message}} are filled in."), "text"));
    f.push(field("e.main", "Main Line", &format!("Empty: \"{main}\"."), "text"));
    let collage = prefs["alertTrans"].as_str() == Some("collage");
    f.push(sel("e.anim", "Animation", if collage { "Not used with Collage: its tiles bring the alert in." } else { "" }, std::iter::once((json!(""), "As set for all".to_string())).chain(ANIMS.iter().map(|(v, l)| (json!(v), l.to_string()))).collect()));
    f.push(field("own", "Own Colours", "Off: the colours set for all the alerts.", "toggle"));
    if vals.get("own").and_then(|v| v.as_bool()) == Some(true) {
        f.push(field("e.color", "Colour", "As #rrggbb: where the gradient starts.", "text"));
        f.push(field("e.color2", "Second Colour", "As #rrggbb: where it ends.", "text"));
        f.push(button("alSwap".to_string(), "", "Swap the Two Colours", ""));
    }
    if own { f.push(button(format!("alDelete:{k}"), "", if of.is_some() { "Delete This Variant" } else { "Delete This Alert" }, "")); }
    else if !edits(prefs, k).is_empty() { f.push(button(format!("alReset:{k}"), "", "Back to How It Was", "")); }

    // Duration: as set for all of them, or its own
    f.push(note("Duration"));
    let all = prefs["alertSecs"].as_f64().unwrap_or(5.0);
    let mut how = vec![(json!(""), format!("As Set for All Alerts ({all} s)")), (json!("own"), "My Own for This Alert".to_string())];
    if prefs["alertSounds"][k].is_object() || s("dur") == "sound" { how.push((json!("sound"), "As Long as the Sound".into())); }
    let longer = longer_here(prefs, k, vals);
    f.push(sel("dur", "Duration", if s("dur") == "own" { "" } else { &longer }, how));
    if s("dur") == "own" { f.push(json!({ "key": "e.secs", "label": "Stay Up For", "note": longer, "type": "range", "min": 2.0, "max": 30.0, "step": 1.0, "unit": " s" })); }

    // Picture: an icon, or your own
    f.push(note("Picture"));
    match prefs["alertImages"][k]["name"].as_str() {
        Some(file) => {
            f.push(buttons("Your Picture", file, vec![(format!("alPic:{k}"), "Change"), (format!("alPicClear:{k}"), "Use an Icon")]));
            let steps = |from: f64, to: f64, by: f64, show: &dyn Fn(f64) -> String| { let mut o = Vec::new(); let mut v = from; while v <= to + 1e-9 { o.push((json!((v * 100.0).round() / 100.0), show(v))); v += by; } o };
            f.push(sel("crop.fit", "Crop", "", vec![(json!("contain"), "Fit in the Tile".into()), (json!("cover"), "Fill the Tile".into())]));
            f.push(sel("crop.z", "Zoom", "", steps(1.0, 4.0, 0.25, &|v| format!("{v}×"))));
            f.push(sel("crop.x", "Across", "Which part is in the middle: 0 is the left edge, 100 the right.", steps(0.0, 100.0, 10.0, &|v| format!("{v}"))));
            f.push(sel("crop.y", "Down", "0 is the top, 100 the bottom.", steps(0.0, 100.0, 10.0, &|v| format!("{v}"))));
        }
        None => {
            let dflt = if b.is_some() { bk.as_str() } else { "bell" };
            let mut icons: Vec<(Value, String)> = vec![(json!(""), format!("{} (the usual one)", ICONS.iter().find(|i| i.0 == dflt).map(|i| i.1).unwrap_or("Bell")))];
            icons.extend(ICONS.iter().filter(|i| i.0 != dflt).map(|(v, l)| (json!(v), l.to_string())));
            f.push(sel("e.icon", "Icon", "", icons));
            f.push(buttons("Your Own Picture", "A picture, GIF or video in place of the icon.", vec![(format!("alPic:{k}"), "Choose a File...")]));
        }
    }

    // Sound: its waveform to trim, its level, and a new one from your PC or MyInstants
    f.push(note("Sound"));
    match prefs["alertSounds"][k]["name"].as_str() {
        Some(file) => {
            match wave_field(prefs, k, vals) {
                Some(w) => {
                    f.push(w);
                    f.push(buttons("This Sound", "", vec![(format!("alSndClear:{k}"), "Remove It")]));
                }
                None => {
                    f.push(note(&format!("Sound: {file}.")));
                    f.push(buttons("This Sound", "It hasn't been measured, so it plays as loud as the file is.", vec![(format!("alMeasure:{k}"), "Measure It"), (format!("alSndClear:{k}"), "Remove It")]));
                }
            }
            f.push(json!({ "key": "adj", "label": "Volume", "note": "OmniPulse makes your alert sounds about as loud as each other. Slide this to make this one louder or quieter.", "type": "range", "min": -12.0, "max": 12.0, "step": 0.5, "unit": " dB" }));
            f.push(field("e.sdelay", "Delay", "In ms: how long after the alert shows the sound starts.", "number"));
            f.push(field("e.music", "Musical Alert", "The app plays the sound itself. Your music fades out as it starts, and fades back in as it ends.", "toggle"));
            f.push(field("e.tstart", "Trim Start", "In ms, if you'd rather type it than drag.", "number"));
            f.push(field("e.tend", "Trim End", "In ms, from the end.", "number"));
        }
        None => f.push(note("No sound yet. Add one below.")),
    }
    // (a new sound: from your PC, or found on MyInstants, listened to and used without saving it first)
    f.push(note("New Sound"));
    f.push(buttons("From Your PC", "It's measured as it's added, so it plays about as loud as the others.", vec![(format!("alSnd:{k}"), "Choose a File...")]));
    f.push(json!({ "key": "mi.q", "label": "From MyInstants", "note": "Type what you want, like airhorn or bruh, then press Enter or click Search.", "type": "search", "value": "Search", "press": format!("alMiFind:{k}") }));
    if let Some(hits) = vals.get("mi.hits").and_then(|h| h.as_array()) {
        if hits.is_empty() { f.push(note("MyInstants found nothing for that. Try other words.")); }
        for (n, h) in hits.iter().enumerate() {
            f.push(json!({ "key": "", "label": h["name"].as_str().unwrap_or(""), "note": "", "type": "hit", "actions": [format!("miHear:{n}"), format!("miUse:{k}:{n}")], "labels": ["Listen", "Use It"] }));
        }
    }

    // Collage (with the Collage transition): its icons, its own pictures, its tiles' colours
    f.push(note("Collage"));
    f.push(note(if collage { "The tiles show this alert's own picture, then these (nothing chosen: its icon, with a couple that go with it)." } else { "Used with the Collage transition: the tiles show this alert's own picture, then these." }));
    for (id, label) in ICONS { f.push(field(&format!("ci:{id}"), &format!("Icon: {label}"), "", "toggle")); }
    let pics = prefs["alertCollage"][k].as_array().cloned().unwrap_or_default();
    for i in 0..COLLAGE_MAX {
        match pics.get(i).and_then(|p| p["name"].as_str()) {
            Some(file) => f.push(buttons(&format!("Picture {}", i + 1), file, vec![(format!("clrm:{i}:{k}"), "Take It Out")])),
            None => f.push(buttons(&format!("Picture {}", i + 1), "", vec![(format!("cladd:{i}:{k}"), "Add...")])),
        }
    }
    f.push(sel("cpal", "Tile Colours", "", PALETTES.iter().map(|(v, l)| (json!(v), l.to_string())).collect()));
    if s("cpal") == "custom" { f.push(field("cpalOwn", "Your Colours", "Two to six, as #rrggbb, with commas between.", "text")); }
    f.push(note("Each tile's own position and background are set in the web app for now."));

    // Variants: other looks for the same event
    if of.is_none() {
        f.push(note("Variants"));
        f.push(note("A variant is another alert for the same event, with its own words, picture and sound. It can take turns with this one, or show only for a big amount, certain people or one platform."));
        for v in variants(prefs, k) {
            f.push(buttons(&name(prefs, &v), &variant_says(prefs, &v), vec![(format!("alEdit:{v}"), "Edit"), (format!("alTest:{v}"), "Test")]));
        }
        f.push(button(format!("alVariant:{k}"), "", "Add a Variant", "It starts as a copy of this alert."));
    }
    f
}

/// Saved: its own settings (empty ones left out), its name (a custom one's), its level
pub fn edit_save(prefs: &Value, k: &str, vals: &Map<String, Value>) -> Vec<(&'static str, Value)> {
    let mut e = edits(prefs, k);
    let own = vals.get("own").and_then(|v| v.as_bool()) == Some(true);
    for key in EDIT_KEYS {
        let mut v = vals.get(&format!("e.{key}")).cloned().unwrap_or(json!(""));
        if key == "secs" { match vals.get("dur").and_then(|v| v.as_str()).unwrap_or("") { "own" => {} "sound" => v = json!("sound"), _ => v = json!("") } }
        let empty = v.is_null() || v == "" || v == json!(false) || (matches!(key, "sdelay" | "tstart" | "tend") && v.as_f64() == Some(0.0)) || (matches!(key, "color" | "color2") && !own);
        if empty || (key == "name" && builtin(k).is_none()) { e.remove(key); } else { e.insert(key.into(), v); }
    }
    // the crop: kept unless it's as it starts
    let n = |key: &str, d: f64| vals.get(key).and_then(|v| v.as_f64()).unwrap_or(d);
    let fit = vals.get("crop.fit").and_then(|v| v.as_str()).unwrap_or("contain").to_string();
    let (cx, cy, cz) = (n("crop.x", 50.0), n("crop.y", 50.0), n("crop.z", 1.0));
    if prefs["alertImages"][k].is_object() && (fit != "contain" || (cx - 50.0).abs() > 1e-9 || (cy - 50.0).abs() > 1e-9 || (cz - 1.0).abs() > 1e-9) {
        e.insert("crop".into(), json!({ "x": cx.round(), "y": cy.round(), "z": (cz * 100.0).round() / 100.0, "fit": fit }));
    } else { e.remove("crop"); }
    let chosen: Vec<&str> = ICONS.iter().map(|i| i.0).filter(|id| vals.get(&format!("ci:{id}")).and_then(|v| v.as_bool()) == Some(true)).collect();
    if chosen.is_empty() { e.remove("cicons"); } else { e.insert("cicons".into(), json!(chosen)); }
    let pal = vals.get("cpal").and_then(|v| v.as_str()).unwrap_or("alert").to_string();
    if pal == "alert" { e.remove("cpal"); } else { e.insert("cpal".into(), json!(pal)); }
    if pal == "custom" {
        let own: Vec<String> = vals.get("cpalOwn").and_then(|v| v.as_str()).unwrap_or("").split(',').map(|c| c.trim().to_string())
            .filter(|c| c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|h| h.is_ascii_hexdigit())).take(COLLAGE_MAX).collect();
        if own.len() >= 2 { e.insert("cpalOwn".into(), json!(own)); }
    }
    let mut all = prefs["alertEdit"].as_object().cloned().unwrap_or_default();
    if e.is_empty() { all.remove(k); } else { all.insert(k.into(), Value::Object(e)); }
    let mut out = vec![("alertEdit", Value::Object(all))];
    if builtin(k).is_none() {
        let n = vals.get("e.name").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
        out.push(("alertCustom", json!(custom(prefs).into_iter().map(|mut c| { if c["id"] == k && !n.is_empty() { c["name"] = json!(n); } c }).collect::<Vec<_>>())));
    }
    if prefs["alertLevels"][k].is_object() {
        let mut lv = prefs["alertLevels"].as_object().cloned().unwrap_or_default();
        if let Some(o) = lv.get_mut(k).and_then(|x| x.as_object_mut()) {
            o.insert("adj".into(), vals.get("adj").cloned().unwrap_or(json!(0)));
            if let Some(a) = vals.get("lv.auto").filter(|a| a.is_number()) { o.insert("auto".into(), a.clone()); }
        }
        out.push(("alertLevels", Value::Object(lv)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_list_its_order_and_an_alerts_own_settings() {
        let p = json!({ "alertOrder": ["raid", "follow"], "alertOff": ["bits"] });
        let o = order(&p);
        assert_eq!(&o[..3], ["raid", "follow", "sub"]);
        assert_eq!(list_values(&p)["on:bits"], false);
        assert_eq!(moved(&p, "follow", -1)[0], "follow");
        let (id, all) = added(&p);
        assert_eq!(id, "custom");
        let p2 = json!({ "alertCustom": all });
        assert!(order(&p2).contains(&"custom".to_string()));
        assert_eq!(name(&p2, "custom"), "New Alert");
        // an alert's page: the heading set, its colours only with its own on
        let mut v = edit_values(&p, "follow");
        v.insert("e.head".into(), json!("Thanks {user}!"));
        let saved = edit_save(&p, "follow", &v);
        assert_eq!(saved[0].1["follow"]["head"], "Thanks {user}!");
        assert!(saved[0].1["follow"].get("color").is_none());
        assert_eq!(test_alert(&p, "raid")["amount"], "42");
        // its collage: icons chosen, a palette of your own (the bad colour left out)
        let mut v = edit_values(&p, "raid");
        v.insert("ci:rocket".into(), json!(true));
        v.insert("cpal".into(), json!("custom"));
        v.insert("cpalOwn".into(), json!("#112233, nope, #445566"));
        let e = &edit_save(&p, "raid", &v)[0].1["raid"];
        assert_eq!(e["cicons"], json!(["rocket"]));
        assert_eq!(e["cpalOwn"], json!(["#112233", "#445566"]));
        assert!(e.get("crop").is_none());
    }

    #[test]
    fn a_variant_starts_as_a_copy_with_conditions_of_its_own() {
        let mut p = json!({ "alertEdit": { "follow": { "head": "Hi {user}", "name": "New Friends" } }, "alertSounds": { "follow": { "name": "a.ogg", "at": 1 } } });
        let mut put = |p: &mut Value, c: Vec<(&str, Value)>| for (k, v) in c { p[k] = v; };
        let (id, c) = variant_added(&p, "follow");
        put(&mut p, c);
        assert_eq!((id.as_str(), name(&p, &id).as_str()), ("follow_2", "New Friends 2"));
        assert_eq!((&p["alertEdit"][&id]["head"], &p["alertSounds"][&id]["name"]), (&json!("Hi {user}"), &json!("a.ogg")));
        // (right after its alert; a variant of a variant is one of the same alert's)
        let o = order(&p);
        assert_eq!(&o[..3], ["follow", "follow_2", "sub"]);
        let (id3, c) = variant_added(&p, &id);
        put(&mut p, c);
        assert_eq!((id3.as_str(), variant_of(&p, &id3).as_deref()), ("follow_3", Some("follow")));
        assert_eq!(&order(&p)[..4], ["follow", "follow_2", "follow_3", "sub"]);
        // tested as itself, with its event's values
        let t = test_alert(&p, &id);
        assert_eq!((&t["type"], &t["look"], &t["user"]), (&json!("follow"), &json!("follow_2"), &json!("A new friend")));
        // its conditions, saved and read as the widget has them
        let mut v = edit_values(&p, &id);
        v.insert("e.vwho".into(), json!("@Amy, bob ,"));
        v.insert("e.vplat".into(), json!("kick"));
        let c = edit_save(&p, &id, &v);
        put(&mut p, c);
        let r = variant_rules(&p);
        assert_eq!((&r[&id]["who"], &r[&id]["plat"], &r[&id]["of"]), (&json!(["amy", "bob"]), &json!("kick"), &json!("follow")));
        assert_eq!(variant_says(&p, &id), "Only for amy, bob, on Kick.");
        assert_eq!(variant_says(&p, &id3), "Takes turns with the main one.");
        // its page starts with when it shows; the main one's ends with its variants
        let has = |k: &str, l: &str| edit_fields(&p, k, &edit_values(&p, k)).iter().any(|f| f["label"] == l);
        assert!(has(&id, "When It Shows") && !has(&id, "Variants") && has("follow", "Variants") && !has("follow", "When It Shows"));
    }

    #[test]
    fn a_sounds_level_shows_in_its_waveform_and_keeps_the_alert_up() {
        let p = json!({ "alertSecs": 5, "alertSounds": { "raid": { "name": "a.ogg", "at": 1 } }, "alertLevels": { "raid": { "ms": 12000, "auto": -6.0, "adj": 0, "env": [1.0, 0.5] } } });
        let mut v = edit_values(&p, "raid");
        let top = |v: &Map<String, Value>| wave_field(&p, "raid", v).unwrap()["labels"][2].as_str().unwrap().parse::<f64>().unwrap();
        assert!((top(&v) - 0.501).abs() < 0.01);
        v.insert("adj".into(), json!(3.0));
        assert!((top(&v) - 0.708).abs() < 0.01);
        v.insert("adj".into(), json!(12.0));
        assert_eq!(top(&v), 1.0);
        assert_eq!(gain_of(&v), 6.0);
        // (longer than the 5 s set for all of them: said on its page, and on theirs; not once it's trimmed under it)
        let says = |v: &Map<String, Value>| edit_fields(&p, "raid", v).iter().find(|f| f["key"] == if v["dur"] == "own" { "e.secs" } else { "dur" }).unwrap()["note"].as_str().unwrap().to_string();
        assert!(says(&v).contains("12.0 s"), "{}", says(&v));
        assert!(longer_note(&p, 5.0).contains(&name(&p, "raid")));
        assert_eq!(longer_note(&p, 12.0), "");
        // (its own duration: said beside it, kept as it is, and gone again as set for all)
        v.insert("dur".into(), json!("own"));
        v.insert("e.secs".into(), json!(8.0));
        assert!(says(&v).contains("12.0 s"));
        v.insert("e.secs".into(), json!(20.0));
        assert_eq!(says(&v), "");
        let kept = edit_save(&p, "raid", &v)[0].1.clone();
        assert_eq!(kept["raid"]["secs"], 20.0);
        assert_eq!(edit_values(&json!({ "alertEdit": kept }), "raid")["dur"], "own");
        v.insert("dur".into(), json!(""));
        assert!(edit_save(&p, "raid", &v)[0].1["raid"].get("secs").is_none());
        v.insert("e.tend".into(), json!(8000));
        assert_eq!(says(&v), "");
        // (its level as trimmed, kept when it's saved)
        v.insert("lv.auto".into(), json!(-2.5));
        let saved = edit_save(&p, "raid", &v);
        assert_eq!(saved.iter().find(|x| x.0 == "alertLevels").unwrap().1["raid"]["auto"], -2.5);
    }
}
