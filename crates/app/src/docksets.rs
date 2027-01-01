// The Chat Dock's, the Activity Feed's, the Viewer List's, Stream Info's, Session Stats' and the Multichat
// Overlay's settings, on pages of their own (Settings > Streaming > Suite, each one's gear). Kept in prefs.dockSet
// by page ("chat", "activity", "viewers", "info", "stats", "multichat"), handed
// to the widget server for the pages to follow, and taken back when they're changed on the page itself (its
// gear in OBS), so the two never differ.

use serde_json::{json, Map, Value};

/// A panel's page: dockchat, dockfeed, dockviewers, dockinfo, dockstats, multichat
pub fn page_of(panel: &str) -> Option<&'static str> {
    Some(match panel { "dockchat" => "chat", "dockfeed" => "activity", "dockviewers" => "viewers", "dockinfo" => "info", "dockstats" => "stats", "dockcombined" => "combined", "multichat" => "multichat", "rally" => "rally", "pinball" => "pinball", _ => return None })
}

/// The Combined Dock's docks, in the order their tabs are in: (its key, its name)
pub const COMBINED_DOCKS: [(&str, &str); 6] = [("chat", "Chat Dock"), ("activity", "Activity Feed"), ("info", "Stream Info"), ("viewers", "Viewer List"), ("stats", "Session Stats"), ("mod", "Moderation Dock")];
/// What the Combined Dock changes itself (dragged, folded, clicked there), not its settings page
const COMBINED_OWN: [&str; 3] = ["size", "folded", "front"];

/// The Combined Dock's ready-made arrangements: everything in Combined Dock 1 (an app with room for one dock),
/// or split across the two (as it starts)
pub fn combined_preset(two: bool) -> Vec<(&'static str, &'static str)> {
    if two { vec![("chat", "1a"), ("activity", "2a"), ("info", "2c"), ("viewers", "1c"), ("stats", "2c"), ("mod", "1c")] }
    else { vec![("chat", "1a"), ("activity", "1b"), ("info", "1c"), ("viewers", "1c"), ("stats", "1c"), ("mod", "1c")] }
}

pub fn title(panel: &str) -> &'static str {
    match panel { "dockchat" => "Chat Dock", "dockfeed" => "Activity Feed", "dockviewers" => "Viewer List", "dockinfo" => "Stream Info", "dockstats" => "Session Stats", "dockcombined" => "Combined Dock", "rally" => "Bumper Rally", "pinball" => "Chat Pinball", _ => "Multichat Overlay" }
}

/// Whether a panel's preview is its real page, given the settings as they're changed (a dock's, the games')
pub fn live_preview(panel: &str) -> bool { is_dock(panel) || panel == "rally" || panel == "pinball" }

/// Whether a panel is a dock with a preview of the real thing on its page
pub fn is_dock(panel: &str) -> bool { matches!(panel, "dockchat" | "dockfeed" | "dockviewers" | "dockinfo" | "dockstats" | "dockcombined") }

/// Each page's settings as the page starts them
fn defaults(page: &str) -> Map<String, Value> {
    let v = match page {
        "chat" => json!({ "twitch": true, "kick": true, "time": false, "badges": true, "hover": false, "confirm": true, "secs": "600", "size": "13", "to": "all", "bttv": true, "ffz": true, "stv": true,
            "modPile": true, "lkPile": true, "pileMin": "3", "modLock": true, "modModes": true, "modShield": true, "modAb": true, "lkShield": true, "lkFollow": true, "lkSlow": true, "lkEmote": false, "lkSub": false,
            "split": false, "look": "app", "style": "plain", "accent": "app", "font": "app", "corners": "app", "density": "normal" }),
        "viewers" => json!({ "mods": true, "vips": true, "subs": true, "viewers": true, "counts": true, "search": true, "marks": true, "colors": true, "ago": true, "dot": true, "sort": "active", "size": "13",
            "secs": "600", "hover": true, "follow": true, "look": "app", "style": "plain", "accent": "app", "font": "app", "corners": "app", "density": "normal" }),
        // (the Music Dock: wide or tall (auto: by its shape), Up Next shown, and the other docks' look)
        "music" => json!({ "layout": "auto", "queue": true, "size": "13", "follow": true, "look": "app", "style": "plain", "accent": "app", "font": "app", "corners": "app", "density": "normal" }),
        "info" => json!({ "now": true, "count": true, "art": true, "hint": true, "size": "13", "follow": true, "look": "app", "style": "plain", "accent": "app", "font": "app", "corners": "app", "density": "normal" }),
        "stats" => json!({ "twitch": true, "kick": true, "live": true, "uptime": true, "viewers": true, "followers": true, "subs": true, "clips": true, "layout": "stack", "size": "13", "follow": true, "look": "app", "style": "plain", "accent": "app", "font": "app", "corners": "app", "density": "normal" }),
        // (the Combined Dock: where each dock goes, "1a" Combined Dock 1's top part, "2c" Combined Dock 2's bottom,
        // "off" nowhere; and what's changed in the dock itself: the parts' sizes, the folded, the tabs in front)
        "combined" => json!({ "chat": "1a", "activity": "2a", "info": "2c", "viewers": "1c", "stats": "2c", "mod": "1c", "counts": true, "size": {}, "folded": [], "front": [], "follow": true, "look": "app", "accent": "app", "font": "app" }),
        "activity" => json!({ "hidden": ["firstwords"], "newest": true, "space": "tight", "platform": true, "msg": true, "cmds": false, "size": "13", "from": "all", "follow": true, "look": "app", "style": "plain", "accent": "app", "font": "app", "corners": "app", "density": "normal" }),
        // (Bumper Rally, the race game: as rally.html's DEFAULTS)
        "rally" => json!({ "pv": "wide", "theme": "neon", "veh": "auto", "pics": "", "sit": "stand", "size": "m", "hue": true, "ring": true, "vis": "both", "colours": true, "flair": true,
            "laps": "3", "max": "24", "lobby": "30", "join": "!join", "startCmd": "!race", "auto": "0", "boostOn": true, "boostCmd": "!boost", "boostLen": "10", "boostWhen": "0.43",
            "bubbles": true, "say": true, "prize": "0",
            "visRoad": "plain", "visAround": "none", "visColour": "theme", "visStrength": "normal", "backdrop": "theme", "bgc": "#07061a", "hud": "m", "board": "left", "lapShow": true, "camShow": true, "camera": "director", "between": "hide", "vignette": true }),
        // (Chat Pinball: as pinball.html's DEFAULTS)
        "pinball" => json!({ "layout": "centre", "tallLayout": "stack", "pv": "wide", "holes": true, "scheme": "neon", "c1": "#5fd4ff", "c2": "#ff5fa2", "c3": "#1d1450", "room": "scheme", "roomc": "#101018", "roomPic": "", "field": "scheme", "fieldPic": "", "dim": "55", "art": "both",
            "tables": "all", "balls": "3", "flipMode": "direct", "nudge": true, "autoLaunch": "0", "startCmd": "!pinball", "auto": "0", "again": false, "between": "hide",
            "subBall": "1", "giftBall": "each", "bitsBall": "100", "goldBall": true, "maxBalls": "6", "say": true, "points": "100" }),
        _ => json!({ "from": "all", "cmds": false, "bot": true, "badges": true, "marks": true, "style": "plain", "size": 20, "bg": "0", "shadow": true, "dir": "bottom", "align": "left", "flow": "stack", "out": "fade", "speed": "normal", "rcol": "sunset", "ricon": "chat", "rdots": true, "rglow": false, "rshine": false, "fade": 0, "max": 30, "bttv": true, "ffz": true, "stv": true, "name": "beside", "anim": "rise", "events": false, "pronouns": false, "first": true }),
    };
    let mut m = v.as_object().cloned().unwrap_or_default();
    // (the Chat Dock's catching up: grouping, folded repeats, where commands go, the highlighted and their
    // sound and keys. Apart from the rest: one list of them all is more than the json macro takes)
    if page == "chat" {
        let more = json!({ "past": true, "gifs": true, "once": true, "group": false, "fold": true, "cmds": "chat", "prioOn": true, "prio": "", "flags": false, "hlTop": true,
            "hlKey": "", "hlKeyAll": "", "hlSound": false, "hlTone": "chime", "hlVol": "0.6", "hlDevice": "" });
        if let Some(o) = more.as_object() { for (k, x) in o { m.insert(k.clone(), x.clone()); } }
    }
    // (the Multichat Overlay's look over every theme)
    if page == "multichat" {
        let more = json!({ "accent": "platform", "accentc": "#a970ff", "ncol": "user", "nsize": "normal", "upper": false, "bpos": "before", "bsize": "normal",
            "font": "theme", "corner": "theme", "width": "full", "space": "normal", "outline": false, "time": false, "tspeed": "normal", "sharedtag": "icon" });
        if let Some(o) = more.as_object() { for (k, x) in o { m.insert(k.clone(), x.clone()); } }
    }
    m
}

/// The feed's kinds of event, as its page lists them: (id, name, group); read from the page itself, so a kind
/// added there shows here too
pub fn kinds() -> Vec<(String, String, String)> {
    static K: std::sync::OnceLock<Vec<(String, String, String)>> = std::sync::OnceLock::new();
    K.get_or_init(|| {
        let page = include_str!("../../core/widget/dock-activity.html");
        let rx = regex::Regex::new(r##"^\s*\["([a-z]+)", "([^"]+)", "[^"]*", "#[0-9a-fA-F]+", "([A-Za-z]+)""##).unwrap();
        page.lines().filter_map(|l| rx.captures(l).map(|c| (c[1].to_string(), c[2].to_string(), c[3].to_string()))).collect()
    }).clone()
}

/// What's kept for a page: its defaults, with what's been changed over them
pub fn kept(prefs: &Value, page: &str) -> Map<String, Value> {
    let mut m = defaults(page);
    if let Some(o) = prefs["dockSet"][page].as_object() { for (k, v) in o { if m.contains_key(k) { m.insert(k.clone(), v.clone()); } } }
    m
}

/// Its settings page's values: the feed's hidden kinds as a switch for each ("show:follow")
pub fn values(prefs: &Value, panel: &str) -> Map<String, Value> {
    let Some(page) = page_of(panel) else { return Map::new() };
    let mut m = kept(prefs, page);
    if page == "activity" {
        let hidden: Vec<String> = m.remove("hidden").and_then(|h| h.as_array().cloned()).unwrap_or_default().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        for (k, _, _) in kinds() { m.insert(format!("show:{k}"), json!(!hidden.contains(&k))); }
    }
    m
}

/// The page's values, as kept: back to the page's own keys (the switches as the feed's hidden list)
pub fn saved(prefs: &Value, panel: &str, vals: &Map<String, Value>) -> Value {
    let mut all = prefs["dockSet"].as_object().cloned().unwrap_or_default();
    let Some(page) = page_of(panel) else { return Value::Object(all) };
    let mut m = defaults(page);
    for (k, v) in vals { if m.contains_key(k) { m.insert(k.clone(), v.clone()); } }
    if page == "activity" {
        let hidden: Vec<String> = kinds().into_iter().filter(|(k, _, _)| vals.get(&format!("show:{k}")).and_then(|v| v.as_bool()) == Some(false)).map(|(k, _, _)| k).collect();
        m.insert("hidden".into(), json!(hidden));
    }
    // (what's changed in the Combined Dock itself is never the settings page's to put back: its parts' sizes, the
    // folded and the tabs in front stay as they're kept now, however long the page has been open)
    if page == "combined" { for k in COMBINED_OWN { if let Some(v) = prefs["dockSet"]["combined"].get(k) { m.insert(k.into(), v.clone()); } } }
    all.insert(page.into(), Value::Object(m));
    Value::Object(all)
}

/// A change made on the page itself (its gear): kept, as the page sent it (only the keys it has). What the
/// page doesn't send (the Chat Dock's sound and hotkeys, which only OmniPulse uses) stays as it's kept
pub fn from_page(prefs: &Value, page: &str, opt: &Value) -> Value {
    let mut all = prefs["dockSet"].as_object().cloned().unwrap_or_default();
    let base = page.trim_end_matches(|c: char| c.is_ascii_digit());
    if !matches!(base, "chat" | "activity" | "viewers" | "info" | "stats" | "multichat" | "music") && page != "combined" && page != "rally" && page != "pinball" { return Value::Object(all); }
    let base = if page == "rally" || page == "pinball" { page } else { base };
    let base = if page == "combined" { page } else { base };
    let mut m = defaults(base);
    if let Some(o) = prefs["dockSet"][page].as_object() { for (k, v) in o { if m.contains_key(k) { m.insert(k.clone(), v.clone()); } } }
    if let Some(o) = opt.as_object() { for (k, v) in o { if m.contains_key(k) { m.insert(k.clone(), v.clone()); } } }
    all.insert(page.into(), Value::Object(m));
    Value::Object(all)
}

/// This PC's sound outputs by name, for where the highlighted messages' sound plays (looked up at most every
/// ten seconds: the page is drawn again with each change)
pub fn outputs() -> Vec<String> {
    if cfg!(test) { return Vec::new(); }
    static SEEN: std::sync::Mutex<Option<(std::time::Instant, Vec<String>)>> = std::sync::Mutex::new(None);
    let mut s = SEEN.lock().unwrap();
    if let Some((at, list)) = s.as_ref() { if at.elapsed().as_secs() < 10 { return list.clone(); } }
    let list = omnipulse_audio::Engine::devices();
    *s = Some((std::time::Instant::now(), list.clone()));
    list
}

/// How loud the highlighted messages' sound is, from its setting
pub fn cue_volume(set: &Map<String, Value>) -> f32 {
    set.get("hlVol").and_then(|v| v.as_str().and_then(|s| s.parse::<f32>().ok()).or(v.as_f64().map(|n| n as f32))).unwrap_or(0.6).clamp(0.0, 1.0)
}

fn typed(key: &str, label: &str, note: &str) -> Value { json!({ "key": key, "label": label, "note": note, "type": "text" }) }
fn press(key: &str, label: &str, says: &str, note: &str) -> Value { json!({ "key": key, "label": label, "note": note, "type": "button", "value": says }) }
fn tog(key: &str, label: &str, note: &str) -> Value { json!({ "key": key, "label": label, "note": note, "type": "toggle" }) }
fn color(key: &str, label: &str, note: &str) -> Value { json!({ "key": key, "label": label, "note": note, "type": "color" }) }
fn note(t: &str) -> Value { json!({ "key": "", "label": t, "note": "", "type": "note" }) }
fn info(label: &str, value: &str, n: &str) -> Value { json!({ "key": "", "label": label, "note": n, "type": "info", "value": value, "copy": value }) }
fn sel(key: &str, label: &str, n: &str, opts: &[(Value, &str)]) -> Value {
    json!({ "key": key, "label": label, "note": n, "type": "select", "options": opts.iter().map(|o| o.0.clone()).collect::<Vec<_>>(), "labels": opts.iter().map(|o| o.1).collect::<Vec<_>>() })
}

/// Chat Pinball's and Bumper Rally's Chat Games round, at the top of their pages: the Suite's own settings ("bot:")
fn round_fields(kind: &str, cap: &str) -> Vec<Value> {
    let name = if kind == "pinball" { "Chat Pinball" } else { "Bumper Rally" };
    vec![
        note("In Chat Games"),
        tog(&format!("bot:games{cap}"), "A Round in Your Breaks", "The Chat Games wheel can land on it, like any other game. A game takes a few minutes."),
        typed(&format!("bot:gamesTitle_{kind}"), "Title", &format!("At the top of the Chat Games full screen while it's on, and on the card, the wheel and the Up Next screen. Leave it empty for its own name, {name}.")),
        typed(&format!("bot:gamesRules_{kind}"), "Rules", "On the Up Next screen before it starts."),
        sel("bot:gamesFullLook", "On the Chat Games Full Screen", "Chat Pinball and Bumper Rally both follow this.", &[(json!("theme"), "In Your Chat Games Colours"), (json!("own"), "The Game's Own Look")]),
    ]
}

/// Bumper Rally's page: where it goes, starting a race, the track, what they race in, the viewers, the race,
/// the boost window and the winner
fn rally_fields(vals: &Map<String, Value>, base: &str) -> Vec<Value> {
    let s = |k: &str| vals.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let pics = s("pics").split('|').filter(|p| !p.trim().is_empty()).count();
    let veh = s("veh");
    let theme = s("theme");
    // (pictures race: a sample, your own, or the Grill's patties)
    let pictures = matches!(veh.as_str(), "duck" | "potato" | "patty" | "own") || (veh == "auto" && theme == "grill");
    let patties = veh == "patty" || (veh == "auto" && theme == "grill");
    let mut f = vec![
        note("In Your Streaming Software"),
        info("Address", &format!("{base}/rally"), "Add it as a Browser source, 1920 wide and 1080 high. It shows nothing between races, so you can leave it in your scene."),
        info("Portrait Version", &format!("{base}/rally?tall=1"), "For a vertical stream (TikTok, YouTube Shorts) or a vertical scene: add this as a Browser source 1080 wide and 1920 high, as well as the one above or instead. It shows the same race, with the track turned to fill the tall screen."),
        sel("pv", "The Preview Shows", "", &[(json!("wide"), "Landscape (1920 × 1080)"), (json!("tall"), "Portrait (1080 × 1920)")]),
        note("Starting a Race"),
        press("rallyGo", "Start a Race", "Start a Race", "Opens the lobby now. Chat types the join command to race. The preview starts one too."),
        press("rallyPop", "Pop-Out Race Window", "Pop Out", "The race in a window of its own, with buttons to start a race, open the boost window and stop the race. Click Full Screen in it to fill your screen. It shows the same race as your stream."),
        press("rallyStop", "Stop the Race", "Stop", "Ends the race now, with no winner."),
        typed("startCmd", "Start Command", "You and your moderators can type this in chat to start a race, like !race."),
        sel("auto", "Start One by Itself", "A new race this long after the last one ends.", &[(json!("0"), "Off"), (json!("10"), "Every 10 Minutes"), (json!("15"), "Every 15 Minutes"), (json!("20"), "Every 20 Minutes"), (json!("30"), "Every 30 Minutes"), (json!("60"), "Every Hour")]),
        note("The Track"),
        sel("theme", "Theme", "", &[(json!("neon"), "Neon Night"), (json!("funfair"), "Funfair"), (json!("desert"), "Desert Dusk"), (json!("snow"), "Snow Cup"), (json!("grill"), "Grill")]),
        note("Visualiser"),
        sel("vis", "Lights", "The track moves to the song OmniPulse is playing. On the Walls: the barriers rise with the music. On the Kerbs: the kerb lights chase the beat.", &[(json!("off"), "Off"), (json!("walls"), "On the Walls"), (json!("kerbs"), "On the Kerbs"), (json!("both"), "Walls and Kerbs")]),
        sel("visRoad", "The Road", "Lit Road: light washes along the road with the music. Spectrum Road: the track itself is the visualiser, the music flowing around it from the start line. Wave Road: the track's edges ripple with it.", &[(json!("plain"), "Plain"), (json!("lit"), "Lit Road"), (json!("bars"), "Spectrum Road"), (json!("wave"), "Wave Road")]),
        sel("visAround", "Around the Track", "Equaliser Towers stand in a ring around the track. Rings spread across the ground on each beat.", &[(json!("none"), "Nothing"), (json!("towers"), "Equaliser Towers"), (json!("rings"), "Rings on the Beat"), (json!("both"), "Towers and Rings")]),
        sel("visColour", "Colours", "For the road, the towers and the rings.", &[(json!("theme"), "The Track's Own"), (json!("rainbow"), "Rainbow")]),
        sel("visStrength", "Strength", "How much it moves.", &[(json!("subtle"), "Subtle"), (json!("normal"), "Normal"), (json!("wild"), "Wild")]),
        note("What They Race In"),
        sel("veh", "Racers", "The Track's Own is bumper cars, and patties on the Grill. Your Own Pictures lets you race your brand: ducks, potatoes, anything.", &[(json!("auto"), "The Track's Own"), (json!("bumper"), "Bumper Cars"), (json!("duck"), "Ducks"), (json!("potato"), "Potatoes"), (json!("patty"), "Patties"), (json!("own"), "Your Own Pictures")]),
    ];
    if veh == "own" {
        let have = match pics { 0 => "You haven't added one yet.".to_string(), 1 => "You have 1.".to_string(), n => format!("You have {n}.") };
        f.push(press("rallyPic", "Add a Picture", "Add a Picture", &format!("PNG, JPG, GIF or WebP. A see-through background looks best. Add as many as you like: each racer gets one of them. {have}")));
        if pics > 0 { f.push(press("rallyPicsClear", "Your Pictures", "Remove All", "Takes all your pictures away.")); }
    }
    if patties { f.push(note("Patties lie flat on the grill and cook as they race, from raw to well done.")); }
    if pictures {
        if !patties { f.push(sel("sit", "How It Sits", "Standing Up works with any picture. Lying Flat is for pictures drawn from above: they turn with the road.", &[(json!("stand"), "Standing Up"), (json!("flat"), "Lying Flat")])); }
        f.push(sel("size", "Size", "", &[(json!("s"), "Small"), (json!("m"), "Medium"), (json!("l"), "Large")]));
        f.push(tog("hue", "Colour Per Racer", "One picture is enough: each racer's copy is turned to their own colour. Whites, greys and blacks stay as they are."));
        f.push(tog("ring", "Colour Ring", "A ring in each racer's colour under them, so racers with the same picture can be told apart."));
    }
    f.extend([
        note("On Your Screen"),
        sel("backdrop", "Backdrop", "See-Through shows the track alone, over your stream.", &[(json!("theme"), "The Track's Own Ground"), (json!("colour"), "A Colour"), (json!("clear"), "See-Through")]),
    ]);
    if s("backdrop") == "colour" { f.push(color("bgc", "Backdrop Colour", "")); }
    f.extend([
        sel("between", "Between Races", "Hidden leaves nothing on your stream between races. The Track shows it, with the time to the next race if Start One by Itself is on.", &[(json!("hide"), "Hidden"), (json!("track"), "The Track")]),
        sel("camera", "Camera", "The Director cuts between the leader, the closest battles, the pack and wide shots.", &[(json!("director"), "The Director"), (json!("wide"), "Wide Only"), (json!("leader"), "Follow the Leader")]),
        sel("hud", "Text Size", "The standings, lap count, banners and chat bubbles.", &[(json!("s"), "Small"), (json!("m"), "Normal"), (json!("l"), "Large")]),
        sel("board", "Standings", "", &[(json!("left"), "On the Left"), (json!("right"), "On the Right"), (json!("off"), "Hidden")]),
        tog("lapShow", "Lap Count", "The lap count at the top."),
        tog("camShow", "Camera Name", "The shot's name in the corner, like LEADER CAM."),
        tog("vignette", "Darker Edges", "A soft shadow around the edges of the screen."),
        note("Viewers"),
        tog("colours", "Chat Colours", "Each racer is in their chat colour. Off, each gets a colour of its own."),
        tog("flair", "Badges and Trails", "Moderator, VIP, subscriber and giver badges by their names. Subscribers leave sparkles. Viewers who gave a tip, bits or Kicks this stream leave coins."),
        tog("bubbles", "Chat on Screen", "Joins and boosts show as chat bubbles in the corner."),
        note("The Race"),
        sel("laps", "Laps", "", &[(json!("1"), "1 Lap"), (json!("2"), "2 Laps"), (json!("3"), "3 Laps"), (json!("4"), "4 Laps"), (json!("5"), "5 Laps")]),
        sel("max", "Most Racers", "Once it's full, more joins are left out.", &[(json!("8"), "8"), (json!("16"), "16"), (json!("24"), "24"), (json!("32"), "32"), (json!("48"), "48")]),
        sel("lobby", "Lobby", "How long chat has to join before the countdown.", &[(json!("15"), "15 Seconds"), (json!("30"), "30 Seconds"), (json!("45"), "45 Seconds"), (json!("60"), "1 Minute"), (json!("90"), "1.5 Minutes"), (json!("120"), "2 Minutes")]),
        typed("join", "Join Command", "What chat types to race, like !join."),
        note("Boost Window"),
        tog("boostOn", "Boost Window", "Once a race, for a short time, racers who type the boost command get a burst of speed, once each. Outside the window it does nothing."),
        typed("boostCmd", "Boost Command", "Like !boost."),
        sel("boostLen", "How Long It's Open", "", &[(json!("5"), "5 Seconds"), (json!("10"), "10 Seconds"), (json!("15"), "15 Seconds"), (json!("20"), "20 Seconds")]),
        sel("boostWhen", "When It Opens", "", &[(json!("0.2"), "Early in the Race"), (json!("0.43"), "Around the Middle"), (json!("0.7"), "Near the End"), (json!("random"), "A Random Time")]),
        press("rallyBoost", "Open It Now", "Open It Now", "During a race, opens the boost window now, even if it's already been open."),
        note("When Someone Wins"),
        tog("say", "Say It in Chat", "The bot says when the lobby opens, when the boost window opens and who won. The chatbot needs to be on."),
        sel("prize", "Points for the Winner", "Your chat's points, if you've turned them on in the chatbot.", &[(json!("0"), "None"), (json!("10"), "10"), (json!("25"), "25"), (json!("50"), "50"), (json!("100"), "100"), (json!("250"), "250")]),
        info("Your Own Actions", "A Chat Game Won", "To do more for the winner (an alert, a sound, a shoutout), add an action in the chatbot with this trigger. Its message is Bumper Rally."),
    ]);
    f
}

/// Chat Pinball's page: where it goes, playing, the plunger, the tables, the look, supporters and the points
fn pinball_fields(vals: &Map<String, Value>, base: &str) -> Vec<Value> {
    let s = |k: &str| vals.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let pic = |k: &str| if s(k).is_empty() { "You haven't added one yet." } else { "You've added one." };
    let mut f = vec![
        note("In Your Streaming Software"),
        info("Address", &format!("{base}/pinball"), "Add it as a Browser source, 1920 wide and 1080 high. It shows nothing between games, so you can leave it in your scene."),
        info("Portrait Version", &format!("{base}/pinball?tall=1"), "For a vertical stream (TikTok, YouTube Shorts) or a vertical scene: add this as a Browser source 1080 wide and 1920 high, as well as the one above or instead. It shows the same game. Pick its layout under On Your Screen."),
        sel("pv", "The Preview Shows", "", &[(json!("wide"), "Landscape (1920 × 1080)"), (json!("tall"), "Portrait (1080 × 1920)")]),
        note("Playing"),
        press("pinGo", "Start a Game", "Start a Game", "Starts a new game now. Every message in chat flips a flipper. The preview starts one too."),
        press("pinPop", "Pop-Out Game Window", "Pop Out", "The game in a window of its own, with a Hold to Launch button (or hold Space), and buttons to start and stop a game. Click Full Screen in it to fill your screen. It shows the same game as your stream."),
        press("pinStop", "Stop the Game", "Stop", "Ends the game now. Nobody gets points."),
        typed("startCmd", "Start Command", "You and your moderators can type this in chat to start a game, like !pinball."),
        sel("auto", "Start One by Itself", "A new game this long after the last one ends.", &[(json!("0"), "Off"), (json!("10"), "Every 10 Minutes"), (json!("15"), "Every 15 Minutes"), (json!("20"), "Every 20 Minutes"), (json!("30"), "Every 30 Minutes"), (json!("60"), "Every Hour")]),
        tog("again", "Start Another Straight After", "A new game starts 9 seconds after the last one ends, until you stop it."),
        sel("between", "Between Games", "Hidden leaves nothing on your stream between games. The Table shows it, with the time to the next game if Start One by Itself is on.", &[(json!("hide"), "Hidden"), (json!("table"), "The Table")]),
        note("The Plunger"),
        note("You launch each ball. Hold the launch button to pull the plunger back, then let go. A short pull drops the ball into the top lanes; a full pull sends it around the top. Hold to Launch is in the pop-out window, and on a Stream Deck key (Launch Chat Pinball)."),
        press("pinLaunch", "Launch the Ball", "Launch", "Launches the ball waiting now, at a medium pull. To choose how far, use the pop-out window or Stream Deck."),
        sel("autoLaunch", "Launch by Itself", "For when you're away: the ball goes by itself, at a random pull, this long after it's ready.", &[(json!("0"), "Off"), (json!("10"), "After 10 Seconds"), (json!("20"), "After 20 Seconds")]),
        note("The Game"),
        sel("tables", "Tables", "One After Another moves on to the next table when chat meets a table's goal. After the last, it's back to the first, a little faster.", &[(json!("all"), "One After Another"), (json!("0"), "Orbit Only (Easy)"), (json!("1"), "Neon Lanes Only (Normal)"), (json!("2"), "Pin Garden Only (Hard)")]),
        sel("balls", "Balls a Game", "", &[(json!("3"), "3"), (json!("5"), "5")]),
        sel("flipMode", "How Messages Flip", "At Once flips a flipper the moment a message comes in. Stream delay makes it hard to time, so it plays as happy chaos. Stored Until the Ball Comes keeps each message's flip until a ball reaches that flipper.", &[(json!("direct"), "At Once"), (json!("charge"), "Stored Until the Ball Comes")]),
        tog("nudge", "Nudges", "Chat can type !nudge to shake the table. More than 3 in 6 seconds is a TILT: the flippers stop until that ball drains."),
        note("On Your Screen"),
        sel("layout", "Layout", "Some layouts leave space for your webcam, chat or alerts. The preview marks those spaces; your stream never shows the marks.", &[(json!("centre"), "Centre Stage"), (json!("left"), "Table Left, Space on the Right"), (json!("right"), "Table Right, Space on the Left"), (json!("beside"), "Space Beside the Table"), (json!("corner"), "Small, in a Corner")]),
        sel("tallLayout", "Portrait Layout", "For the portrait version. Some leave space for your webcam, chat or the game you're playing. Pick Portrait under The Preview Shows to see it.", &[(json!("stack"), "Table in the Middle"), (json!("cam"), "Space for Webcam and Chat"), (json!("low"), "Table Low, Space Above")]),
        tog("holes", "Show the Empty Spaces", "In the preview only, so you can line up your own sources."),
        sel("scheme", "Colours", "", &[(json!("neon"), "Neon"), (json!("sunset"), "Sunset"), (json!("arcade"), "Arcade"), (json!("ice"), "Ice"), (json!("toxic"), "Toxic"), (json!("mono"), "Black and White"), (json!("own"), "Your Own")]),
    ];
    if s("scheme") == "own" {
        f.extend([color("c1", "Walls", ""), color("c2", "Bumpers and Flippers", ""), color("c3", "The Table", "The rest of the colours are worked out from these three.")]);
    }
    f.push(sel("room", "Behind the Table", "See-Through shows your stream behind the table. Small, in a Corner looks best with it.", &[(json!("scheme"), "The Colours'"), (json!("colour"), "A Colour"), (json!("pic"), "Your Picture"), (json!("clear"), "See-Through")]));
    match s("room").as_str() {
        "colour" => f.push(color("roomc", "Background Colour", "")),
        "pic" => f.push(press("pinRoomPic", "Background Picture", "Choose a Picture", &format!("PNG, JPG, GIF or WebP, cropped to fill the screen. {}", pic("roomPic")))),
        _ => {}
    }
    f.push(sel("field", "The Table", "", &[(json!("scheme"), "The Colours'"), (json!("pic"), "Your Picture")]));
    if s("field") == "pic" { f.push(press("pinFieldPic", "Table Picture", "Choose a Picture", &format!("Shown under the glass, cropped to fit the table. {}", pic("fieldPic")))); }
    if s("room") == "pic" || s("field") == "pic" {
        f.push(sel("dim", "Picture Brightness", "Darker pictures make the ball easier to see.", &[(json!("25"), "Very Dark"), (json!("40"), "Dark"), (json!("55"), "Medium"), (json!("75"), "Bright"), (json!("100"), "As It Is")]));
    }
    f.extend([
        sel("art", "Table Art", "Drawn under the glass.", &[(json!("both"), "Starburst and Grid"), (json!("burst"), "Starburst"), (json!("grid"), "Grid"), (json!("none"), "None")]),
        note("Subs, Gifts and Bits"),
        sel("subBall", "A Sub", "Subs and resubs.", &[(json!("1"), "Tosses In an Extra Ball"), (json!("0"), "Nothing")]),
        sel("giftBall", "Gift Subs", "", &[(json!("each"), "A Ball Each"), (json!("one"), "One Ball for the Lot"), (json!("0"), "Nothing")]),
        sel("bitsBall", "Bits, Kicks and Tips", "", &[(json!("100"), "A Ball per 100 Bits or $1"), (json!("500"), "A Ball per 500 Bits or $5"), (json!("0"), "Nothing")]),
        tog("goldBall", "Gold Balls", "A supporter's ball is gold, with their name on it, and scores double."),
        sel("maxBalls", "Most Balls at Once", "Past this, a supporter's ball gives 1,000 points instead.", &[(json!("4"), "4"), (json!("6"), "6"), (json!("8"), "8")]),
        note("When a Game Ends"),
        note("Everyone who played (sent a message, subbed or gave during the game) shares the score equally."),
        sel("points", "Points for Each Player", "Each player's share of the score, turned into your chat's points, if you've turned them on in the chatbot.", &[(json!("0"), "None"), (json!("1000"), "1 Point per 1,000"), (json!("100"), "1 Point per 100"), (json!("10"), "1 Point per 10")]),
        tog("say", "Say It in Chat", "The bot says when a game starts and how the score was shared. The chatbot needs to be on."),
        info("Your Own Actions", "A Chat Game Won", "To do more when a game ends (an alert, a sound, a shoutout), add an action in the chatbot with this trigger. Its message is Chat Pinball, and its user is the player who flipped the most."),
    ]);
    f
}

/// A dock's design, the Chat Dock's five and Cards: how it's drawn, in the colours chosen
fn design() -> Value {
    sel("style", "Design", "How the dock is drawn, in the colours above. The same five as the Chat Dock's, so they can match, and Cards.", &[(json!("plain"), "Plain"), (json!("glass"), "Glass"), (json!("bubbles"), "Bubbles"), (json!("neon"), "Neon"), (json!("ribbon"), "Ribbon"), (json!("cards"), "Cards")])
}

/// A dock's look: the app theme's, or Classic; its accent, font, corners and spacing. A dock other than the
/// chat's follows the Chat Dock's look unless its switch is off; the rest apply when it's off
fn look(spacing: bool) -> Vec<Value> { look_for(spacing, true) }
fn look_for(spacing: bool, follows: bool) -> Vec<Value> {
    let mut v = vec![note("Look")];
    if follows { v.push(tog("follow", "Same Look as the Chat Dock", "On, this dock takes the Chat Dock's colours, accent, font, corners, spacing and design, so every dock matches. Off, the choices below are its own.")); }
    v.extend([
        sel("look", "Colours", "Your App Theme follows your theme in App & Look as you change it. Classic is the dock's own dark grey.", &[(json!("app"), "Your App Theme"), (json!("classic"), "Classic")]),
        sel("accent", "Accent", "The colour of links, highlights and pressed buttons.", &[(json!("app"), "Your Theme's"), (json!("sunset"), "Sunset"), (json!("ocean"), "Ocean"), (json!("candy"), "Candy"), (json!("mint"), "Mint"), (json!("fire"), "Fire"), (json!("gold"), "Gold"), (json!("mono"), "Mono")]),
        sel("font", "Font", "Your Theme's is the heading font of the theme you picked in App & Look.", &[(json!("app"), "Standard"), (json!("theme"), "Your Theme's")]),
        sel("corners", "Corners", "As Set in App follows Rounded Corners in Settings > App.", &[(json!("app"), "As Set in App"), (json!("rounded"), "Rounded"), (json!("square"), "Square")]),
    ]);
    if spacing { v.push(sel("density", "Spacing", "How much room each line gets.", &[(json!("compact"), "Tight"), (json!("normal"), "Normal"), (json!("roomy"), "Roomy")])); }
    v
}

/// Its page: what you'd change most first, what it shows, how it looks, then where it goes in OBS
pub fn fields(panel: &str, vals: &Map<String, Value>, port: u64) -> Vec<Value> {
    let base = format!("http://127.0.0.1:{port}");
    match panel {
        "dockchat" => vec![
            note("What It Shows"),
            tog("twitch", "Twitch Chat", ""),
            tog("kick", "Kick Chat", ""),
            tog("badges", "Badges", "Subscriber, moderator and VIP badges next to names."),
            tog("gifs", "GIFs", "GIFs sent in Twitch chat show as pictures. Off, you see each GIF's name in words."),
            tog("time", "Times", "When each message was sent."),
            tog("past", "Earlier Messages", "When OmniPulse opens, the dock fills in what was already said in your Twitch and Kick chats. Twitch doesn't offer its own, so OmniPulse asks recent-messages.robotty.de, a free service other chat apps use too. It's told your channel's name and nothing else, and the first time it may have nothing yet."),
            tog("split", "Split by Stream", "Co-Stream only: your channels' chat on the left, the guest's on the right. Off, it's one chat, the guest's messages marked with their channel."),
            sel("size", "Text Size", "", &[(json!("12"), "Small"), (json!("13"), "Normal"), (json!("15"), "Large"), (json!("17"), "Larger")]),
            note("Catching Up in a Fast Chat"),
            tog("group", "Group Each Person's Messages", "Messages someone sends one after another join into one, so you answer them once. Each line keeps its own delete button."),
            tog("fold", "Fold Repeats", "When several viewers send the same thing, it shows once: the message, then \"sent by 3 viewers\". Point at the count to see who sent it. Click it to see each message with its buttons."),
            tog("once", "Show the Bot's Messages Once", "When the bot (or you) sends the same message to Twitch and Kick, it shows once, with each platform's mark beside it."),
            sel("cmds", "Commands", "Messages starting with !, like !sr. In Their Own Column takes them out of your chat and shows them beside it, so you can still moderate them. Hidden keeps them out of sight.", &[(json!("chat"), "In Chat"), (json!("column"), "In Their Own Column"), (json!("hide"), "Hidden")]),
            note("Highlighted Messages"),
            tog("prioOn", "Highlight Priority Viewers", "Messages from the viewers you name below stay highlighted until you dismiss them."),
            typed("prio", "Priority Viewers", "Type their names with commas between, like ann, bob. You can also click the star on one of their messages in the dock."),
            tog("flags", "Mods Can Flag Messages", "Off until you turn it on. A moderator replies to a message with !flag, or types !flag and a name, and that message is highlighted for you with the moderator's name. In Mod View, every message has a flag button that does it."),
            tog("hlTop", "Keep Them at the Top", "Highlighted messages also stay in a list above chat, so one that has scrolled away is still there. Click its tick when you've answered it."),
            typed("hlKey", "Hotkey: Dismiss the Oldest", "For example Ctrl+Alt+D. It works from anywhere, with a game in front too. Use Ctrl, Shift, Alt or Win, with + between, and a key. Stream Deck has a key for this too: Dismiss Highlighted Message."),
            typed("hlKeyAll", "Hotkey: Dismiss All", "For example Ctrl+Alt+Shift+D. Stream Deck's key for it is Dismiss All Highlighted."),
            note("Sound for Highlighted Messages"),
            tog("hlSound", "Play a Sound", "OmniPulse plays it itself, not your streaming software, so you choose where it's heard."),
            sel("hlTone", "Sound", "", &omnipulse_audio::cue::TONES.map(|(id, name)| (json!(id), name))),
            sel("hlVol", "Volume", "", &[(json!("0.3"), "Quiet"), (json!("0.6"), "Normal"), (json!("1"), "Loud")]),
            {
                // (where it plays: Windows' default, or one of this PC's outputs; one picked that's since been unplugged is still listed, and says so)
                let now = vals.get("hlDevice").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let mut names = outputs();
                let missing = !now.is_empty() && !names.contains(&now);
                if missing { names.push(now.clone()); }
                let labels: Vec<String> = std::iter::once("Windows' Default".to_string()).chain(names.iter().map(|n| if missing && *n == now { format!("{n} (Not Connected)") } else { n.clone() })).collect();
                let options: Vec<String> = std::iter::once(String::new()).chain(names.iter().cloned()).collect();
                json!({ "key": "hlDevice", "label": "Plays On", "note": "To hear it without your viewers hearing it, pick your headphones or any output your stream doesn't capture. Windows' Default follows your PC's sound.", "type": "select", "options": options, "labels": labels })
            },
            press("hlTest", "Test the Sound", "Play It", "Plays it once, as it's set here, saved or not."),
        ].into_iter().chain(look_for(true, false)).chain([
            sel("style", "Design", "How the dock is drawn, in the colours above. Each one keeps every message on a band of its own so chat is easy to read, and dresses the Moderation panel to match. The other docks follow it unless told not to.", &[(json!("plain"), "Plain"), (json!("glass"), "Glass"), (json!("bubbles"), "Bubbles"), (json!("neon"), "Neon"), (json!("ribbon"), "Ribbon")]),
            note("Emotes"),
            tog("stv", "7TV Emotes", "Your channel's and 7TV's global ones, on Twitch and Kick."),
            tog("bttv", "BetterTTV Emotes", "Your channel's and BetterTTV's global ones."),
            tog("ffz", "FrankerFaceZ Emotes", "Your channel's and FrankerFaceZ's global ones."),
            note("Moderating"),
            sel("secs", "Time-Out Length", "How long the time-out button times someone out for.", &[(json!("60"), "1 minute"), (json!("300"), "5 minutes"), (json!("600"), "10 minutes"), (json!("3600"), "1 hour"), (json!("86400"), "1 day")]),
            tog("confirm", "Ask Before Banning", "A ban asks you to click again first, so a slip doesn't ban anyone."),
            note("Moderation (the dock's shield)"),
            tog("modPile", "Pile-Up", "The switch is in the panel. While it's on, the same message from several accounts folds into one card above chat, to ban them all at once. It's off until you switch it on, as a friendly raid's message repeats too."),
            tog("modLock", "Raid Lockdown", "One button for a hate raid: it turns on what you choose below, and turns them off again."),
            tog("modModes", "Chat Modes", "Slow, followers only, subscribers only, emotes only and unique chat, each a click. Twitch's."),
            tog("modShield", "Shield Mode and Clear Chat", "Twitch's Shield Mode, and clearing chat (asked twice)."),
            tog("modAb", "Auto-Ban", "Your banned words and phrases: add one in a moment, or take one off. Each message's shield button puts its words in."),
            note("Raid Lockdown Turns On"),
            tog("lkPile", "Pile-Up", ""),
            tog("lkShield", "Shield Mode", ""),
            tog("lkFollow", "Followers Only", "For as long as its own choice in the dock says (10 minutes at first)."),
            tog("lkSlow", "Slow", ""),
            tog("lkEmote", "Emotes Only", ""),
            tog("lkSub", "Subscribers Only", ""),
            tog("hover", "Buttons Only on Hover", "Delete, time-out and ban show when you point at a message. Off, they're always there."),
            note("Chatting Back"),
            sel("to", "Your Messages Go To", "Where what you type in the dock is sent.", &[(json!("all"), "Twitch and Kick"), (json!("twitch"), "Twitch"), (json!("kick"), "Kick")]),
            note("In Your Streaming Software"),
            info("Address", &format!("{base}/dock/chat"), "Add this address as a custom browser dock in your streaming software. Changes here show there within a few seconds."),
            info("Moderation Dock", &format!("{base}/dock/mod"), "Moderation on its own: Pile-Up, Raid Lockdown, chat modes, Shield Mode and Auto-Ban, as a dock beside your chat. These settings are its too."),
        ]).collect(),
        "dockviewers" => vec![
            note("Who It Lists"),
            tog("mods", "Moderators", ""),
            tog("vips", "VIPs", ""),
            tog("subs", "Subscribers", ""),
            tog("viewers", "Everyone Else", "Viewers who aren't moderators, VIPs or subscribers."),
            sel("sort", "Order", "Within each group.", &[(json!("active"), "Chatting Now First"), (json!("name"), "A to Z")]),
            note("What It Shows"),
            tog("counts", "How Many Are Here", "The count for each platform, at the top."),
            tog("search", "Search Box", "To find someone by name."),
            tog("marks", "Platform Marks", "A small Twitch, Kick, YouTube or TikTok mark before each name."),
            tog("colors", "Names in Their Chat Colours", "Off, every name is the same colour, which is easier to read."),
            tog("ago", "When They Last Chatted", ""),
            tog("dot", "Chatting Now Dot", "A green dot beside anyone who chatted in the last ten minutes."),
            sel("size", "Text Size", "", &[(json!("12"), "Small"), (json!("13"), "Normal"), (json!("15"), "Large"), (json!("17"), "Larger")]),
        ].into_iter().chain(look(true)).chain([
            design(),
            note("Moderating"),
            sel("secs", "Time-Out Length", "How long the time-out button times someone out for.", &[(json!("60"), "1 minute"), (json!("300"), "5 minutes"), (json!("600"), "10 minutes"), (json!("3600"), "1 hour"), (json!("86400"), "1 day")]),
            tog("hover", "Buttons Only on Hover", "Time-out and ban show when you point at someone. Off, they're always there."),
            note("In Your Streaming Software"),
            info("Address", &format!("{base}/dock/viewers"), "Add this address as a custom browser dock in your streaming software. Changes here show there within a few seconds."),
        ]).collect(),
        "dockcombined" => {
            let places = [(json!("1a"), "Dock 1, Top"), (json!("1b"), "Dock 1, Middle"), (json!("1c"), "Dock 1, Bottom"), (json!("2a"), "Dock 2, Top"), (json!("2b"), "Dock 2, Middle"), (json!("2c"), "Dock 2, Bottom"), (json!("off"), "Not Shown")];
            let mut f = vec![note("What Goes Where")];
            for (i, (key, name)) in COMBINED_DOCKS.iter().enumerate() {
                f.push(sel(key, name, if i == 0 { "Each Combined Dock has a top, a middle and a bottom. Docks you put in the same place share it as tabs." } else { "" }, &places));
            }
            f.extend([
                press("comboOne", "Everything in One Dock", "Use One Dock", "For an app with room for one dock. Chat goes on top, the Activity Feed under it, and the rest in tabs at the bottom of Combined Dock 1."),
                press("comboTwo", "Split Across Two Docks", "Use Two Docks", "Chat in Combined Dock 1 and the Activity Feed in Combined Dock 2, each with two more in tabs under it."),
                note("In the Dock"),
                tog("counts", "Counts on Tabs", "A tab you're not looking at shows how many new messages or events it has. The Chat tab shows your highlighted messages first."),
                note("To resize a part, drag its bar in the dock. To fold a part away, click the arrow on its bar. OmniPulse remembers both."),
            ]);
            f.extend(look_for(false, true).into_iter().filter(|x| x["key"] != "corners"));
            f.extend([
                note("In Your Streaming Software"),
                info("Combined Dock 1", &format!("{base}/dock/combined"), "Add this address as a custom browser dock in your streaming software. In Meld Studio, that's Settings > User Interface: turn on Use Custom Chat Dock and paste it as the Chat URL. Changes here show there within a few seconds."),
                info("Combined Dock 2", &format!("{base}/dock/combined2"), "For a second dock, if your app has room for one."),
            ]);
            f
        }
        "dockinfo" => vec![
            note("What It Shows"),
            tog("now", "What's Set Now", "Your title and category on each platform as they are, under the boxes."),
            tog("count", "Title Length", "How many of the title's 140 characters you've used."),
            tog("art", "Category Pictures", "Each category's box art, as you search."),
            tog("hint", "Help Note", "The short note at the foot of the dock."),
            sel("size", "Text Size", "", &[(json!("12"), "Small"), (json!("13"), "Normal"), (json!("15"), "Large"), (json!("17"), "Larger")]),
        ].into_iter().chain(look(true)).chain([
            design(),
            note("In Your Streaming Software"),
            info("Address", &format!("{base}/dock/info"), "Add this address as a custom browser dock in your streaming software. Changes here show there within a few seconds."),
        ]).collect(),
        "dockstats" => vec![
            note("What It Shows"),
            tog("twitch", "Twitch", ""),
            tog("kick", "Kick", ""),
            tog("live", "Live or Not", "Each platform's state, with a red light while you're live."),
            tog("uptime", "Uptime", "How long you've been live, beside the live light."),
            tog("viewers", "Viewers", "Who's watching right now."),
            tog("followers", "Followers", "Your follower count on each."),
            tog("subs", "Subs", "Your subscriber count on each. Kick's needs your Kick sign-in in the Suite; without it, its tile counts the subs of this stream."),
            tog("clips", "Clips", "How many clips have been made of this stream, on each."),
            note("How It Looks"),
            sel("layout", "Layout", "Stacked suits a tall, narrow dock. Across puts the platforms side by side, for a wide, short one along the top or bottom of your streaming software.", &[(json!("stack"), "Stacked"), (json!("row"), "Across")]),
            sel("size", "Text Size", "", &[(json!("12"), "Small"), (json!("13"), "Normal"), (json!("15"), "Large"), (json!("17"), "Larger")]),
        ].into_iter().chain(look(true)).chain([
            design(),
            note("In Your Streaming Software"),
            info("Address", &format!("{base}/dock/stats"), "Add this address as a custom browser dock in your streaming software. Changes here show there within a few seconds. The numbers are read every minute while the Stream Suite is on."),
        ]).collect(),
        "dockfeed" => {
            let mut f = vec![
                note("What It Shows"),
                sel("from", "Platforms", "", &[(json!("all"), "Twitch and Kick"), (json!("twitch"), "Twitch"), (json!("kick"), "Kick")]),
                tog("msg", "Their Message", "What they wrote with a sub, cheer or reward."),
                tog("platform", "Platform", "A small Twitch or Kick mark on each."),
                tog("cmds", "Chat Commands", "Each command someone uses that runs one of your actions, like !discord, with who used it."),
                note("How It Looks"),
                tog("newest", "Newest at the Top", ""),
                sel("space", "Spacing", "How much room each event gets. Smallest puts each one on a single line.", &[(json!("tiny"), "Smallest"), (json!("tight"), "Tight"), (json!("normal"), "Normal"), (json!("roomy"), "Roomy")]),
                sel("size", "Text Size", "", &[(json!("12"), "Small"), (json!("13"), "Normal"), (json!("15"), "Large")]),
            ];
            f.extend(look(false));
            f.push(design());
            // (the kinds of event: a switch for each, in their groups)
            let all = kinds();
            let mut groups: Vec<String> = Vec::new();
            for (_, _, g) in &all { if !groups.contains(g) { groups.push(g.clone()); } }
            for g in groups {
                f.push(note(&format!("Events: {g}")));
                for (k, name, _) in all.iter().filter(|x| &x.2 == &g) { f.push(tog(&format!("show:{k}"), name, "")); }
            }
            f.push(note("In Your Streaming Software"));
            f.push(info("Address", &format!("{base}/dock/activity"), "Add this address as a custom browser dock in your streaming software. Changes here show there within a few seconds."));
            let _ = vals;
            f
        }
        "rally" => [round_fields("rally", "Rally"), rally_fields(vals, &base)].concat(),
        "pinball" => [round_fields("pinball", "Pinball"), pinball_fields(vals, &base)].concat(),
        _ => {
            let plain = vals.get("style").and_then(|v| v.as_str()).unwrap_or("plain") == "plain";
            let mut f = vec![
                note("In Your Streaming Software"),
                info("Address", &format!("{base}/chat"), "Add it as a Browser source. Changes here show there within a few seconds. For another with its own settings, add /2 to the end of the address, then change those in your streaming software: right-click it, choose Interact, and click its gear."),
                note("How It Looks"),
                sel("style", "Theme", "The preview shows it with made-up chat.", &[(json!("plain"), "Plain"), (json!("bubbles"), "Bubbles"), (json!("glass"), "Glass"), (json!("neon"), "Neon"), (json!("cards"), "Cards"), (json!("terminal"), "Terminal"), (json!("comic"), "Comic"), (json!("minimal"), "Minimal"), (json!("edge"), "Edge Light"), (json!("y2k"), "Y2K Window"), (json!("pastel"), "Pastel"), (json!("pixel"), "Pixel"), (json!("ribbon"), "Ribbon"), (json!("tab"), "Tab"), (json!("outline"), "Outline"), (json!("gradient"), "Gradient"), (json!("sticky"), "Sticky Notes"), (json!("messenger"), "Messenger"), (json!("glitch"), "Glitch"), (json!("luxe"), "Luxe")]),
                sel("name", "Names", "", &[(json!("beside"), "Beside the Message"), (json!("above"), "Above It")]),
                sel("accent", "Accent Colour", "The colour of the theme's edges, lines and bubbles.", &[(json!("platform"), "The Platform's (Twitch Purple, Kick Green)"), (json!("user"), "Each Chatter's Own"), (json!("theme"), "Your App Theme's"), (json!("custom"), "A Colour You Pick")]),
            ];
            if vals.get("accent").and_then(|v| v.as_str()) == Some("custom") { f.push(color("accentc", "Your Accent Colour", "")); }
            f.extend([
                sel("ncol", "Name Colour", "", &[(json!("user"), "Each Chatter's Own"), (json!("accent"), "The Accent Colour"), (json!("white"), "White")]),
                sel("nsize", "Name Size", "", &[(json!("small"), "Small"), (json!("normal"), "Normal"), (json!("large"), "Large")]),
                tog("upper", "Names in Capitals", ""),
                sel("font", "Font", "The Theme's keeps each theme's own.", &[(json!("theme"), "The Theme's"), (json!("segoe"), "Clean"), (json!("condensed"), "Condensed"), (json!("rounded"), "Friendly"), (json!("mono"), "Typewriter"), (json!("serif"), "Serif"), (json!("hand"), "Handwritten"), (json!("heavy"), "Heavy")]),
                sel("corner", "Corners", "", &[(json!("theme"), "The Theme's"), (json!("square"), "Square"), (json!("soft"), "Slightly Round"), (json!("round"), "Round"), (json!("pill"), "Pill")]),
                sel("width", "Width", "As Wide as the Words keeps short messages short.", &[(json!("full"), "Full Width"), (json!("fit"), "As Wide as the Words"), (json!("half"), "At Most Half")]),
                sel("space", "Space Between Messages", "", &[(json!("tight"), "Tight"), (json!("normal"), "Normal"), (json!("roomy"), "Roomy")]),
                tog("outline", "Letter Outline", "A thin black line around the letters, easier to read over a bright game."),
            ]);
            // (Ribbon's own: its colours, its corner icon, its effects)
            if vals.get("style").and_then(|v| v.as_str()) == Some("ribbon") {
                f.extend([
                    sel("rcol", "Ribbon Colours", "Each card takes the next pair, so the row shifts along.", &[(json!("sunset"), "Sunset"), (json!("ocean"), "Ocean"), (json!("candy"), "Candy"), (json!("forest"), "Forest"), (json!("fire"), "Fire"), (json!("mono"), "Mono"), (json!("theme"), "Your Theme's")]),
                    sel("ricon", "Corner Icon", "", &[(json!("chat"), "Chat Bubble"), (json!("heart"), "Heart"), (json!("star"), "Star"), (json!("note"), "Music Note"), (json!("platform"), "The Platform's"), (json!("none"), "None")]),
                    tog("rdots", "Joining Dots", "Little lights between the cards, In a Row."),
                    tog("rglow", "Glow", "Each card glows in its own colour."),
                    tog("rshine", "Shine", "A soft light sweeps across each card now and then."),
                ]);
            }
            f.extend([
                sel("flow", "Layout", "In a Row puts them side by side, sliding along as new ones come in. Scrolling Ticker moves them right to left all the time, like a news ticker along the top or bottom of your stream.", &[(json!("stack"), "Stacked"), (json!("row"), "In a Row"), (json!("ticker"), "Scrolling Ticker")]),
                sel("anim", "How Messages Come In", "", &[(json!("rise"), "Rise"), (json!("slide"), "Slide"), (json!("pop"), "Pop"), (json!("fade"), "Fade"), (json!("none"), "No Animation")]),
                sel("out", "How Messages Go Out", "When they fade after a while, or there are too many.", &[(json!("fade"), "Fade"), (json!("slide"), "Slide"), (json!("shrink"), "Shrink"), (json!("none"), "No Animation")]),
                sel("speed", "Animation Speed", "", &[(json!("slow"), "Slow"), (json!("normal"), "Normal"), (json!("fast"), "Fast")]),
                sel("size", "Text Size", "", &[(json!(16), "Small"), (json!(20), "Normal"), (json!(26), "Large"), (json!(34), "Huge")]),
            ]);
            // (the Scrolling Ticker's speed, after its Layout)
            if vals.get("flow").and_then(|v| v.as_str()) == Some("ticker") {
                if let Some(at) = f.iter().position(|x| x["key"] == "flow") {
                    f.insert(at + 1, sel("tspeed", "Ticker Speed", "It speeds up by itself when chat's busy, so nobody waits long to be seen. Fade After isn't used: messages leave by scrolling off.", &[(json!("slow"), "Slow"), (json!("normal"), "Normal"), (json!("fast"), "Fast")]));
                }
            }
            // (only Plain has a background of your choosing: the others bring their own)
            if plain { f.push(sel("bg", "Background", "Behind each message. None lets your stream show through.", &[(json!("0"), "None"), (json!("0.35"), "Faint"), (json!("0.6"), "Half"), (json!("0.85"), "Solid")])); }
            f.extend([
                tog("shadow", "Shadow", "Makes the words easier to read over a busy picture."),
                sel("align", "Line Up", "Right suits chat placed on the right of your stream.", &[(json!("left"), "Left"), (json!("right"), "Right")]),
                sel("dir", "Newest Messages", "", &[(json!("bottom"), "At the Bottom, Older Ones Pushed Up"), (json!("down"), "At the Bottom, Filling From the Top"), (json!("top"), "At the Top")]),
                note("What It Shows"),
                sel("from", "Chat From", "", &[(json!("all"), "Every Platform"), (json!("twitch"), "Twitch"), (json!("kick"), "Kick"), (json!("youtube"), "YouTube"), (json!("tiktok"), "TikTok")]),
                tog("badges", "Badges", "Subscriber, moderator and VIP badges next to names."),
                sel("bpos", "Badges Go", "", &[(json!("before"), "Before the Name"), (json!("after"), "After the Name")]),
                sel("bsize", "Badge Size", "", &[(json!("small"), "Small"), (json!("normal"), "Normal"), (json!("large"), "Large")]),
                tog("time", "Times", "The time each message was sent, before the name."),
                tog("marks", "Platform Marks", "A small Twitch or Kick mark before each name."),
                sel("sharedtag", "Shared Chat Mark", "On messages from a channel you're sharing chat with, or a Co-Stream guest's. The small picture is that channel's own, and sits beside the name.", &[(json!("icon"), "Small Picture"), (json!("name"), "Channel's Name"), (json!("none"), "None")]),
                tog("events", "Follows, Subs and Raids", "Shown in with chat, as cards of their own: follows, subs, gifts, cheers, Kicks, donations and raids."),
                tog("first", "First-Time Chatters Stand Out", "A NEW tag and a glow on someone's first message in your channel, so you can say hello. Twitch tells OmniPulse who they are."),
                tog("pronouns", "Pronouns", "Twitch viewers' pronouns after their names, as they've set them at pronouns.alejo.io."),
                tog("bot", "The Bot's Own Messages", ""),
                tog("cmds", "Commands", "Messages starting with !, like !sr. Most streamers leave them out."),
                tog("stv", "7TV Emotes", "Your channel's and 7TV's global ones, on Twitch and Kick."),
                tog("bttv", "BetterTTV Emotes", "Your channel's and BetterTTV's global ones."),
                tog("ffz", "FrankerFaceZ Emotes", "Your channel's and FrankerFaceZ's global ones."),
                note("How Long They Stay"),
                sel("fade", "Fade After", "", &[(json!(0), "Never"), (json!(15), "15 seconds"), (json!(30), "30 seconds"), (json!(60), "1 minute"), (json!(120), "2 minutes")]),
                sel("max", "At Most", "How many show at once.", &[(json!(10), "10"), (json!(20), "20"), (json!(30), "30"), (json!(50), "50"), (json!(100), "100")]),
            ]);
            let _ = vals;
            f
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_combined_docks_places_are_kept_and_its_own_changes_left_alone() {
        // (as it starts: split across the two)
        let v = values(&json!({}), "dockcombined");
        assert_eq!((v["chat"].clone(), v["activity"].clone(), v["mod"].clone()), (json!("1a"), json!("2a"), json!("1c")));
        // (dragged and folded in the dock since the settings page was opened: saving the page doesn't put the old back)
        let prefs = json!({ "dockSet": { "combined": { "chat": "1a", "size": { "1a": 2.5 }, "folded": ["1c"], "front": ["mod"] } } });
        let mut stale = values(&json!({ "dockSet": { "combined": { "size": { "1a": 9 } } } }), "dockcombined");
        stale.insert("viewers".into(), json!("off"));
        let all = saved(&prefs, "dockcombined", &stale);
        assert_eq!(all["combined"]["viewers"], json!("off"));
        assert_eq!(all["combined"]["size"], json!({ "1a": 2.5 }));
        assert_eq!((all["combined"]["folded"].clone(), all["combined"]["front"].clone()), (json!(["1c"]), json!(["mod"])));
        // (the dock's own: only what it sent changes)
        let all = from_page(&prefs, "combined", &json!({ "folded": [], "nonsense": 1 }));
        assert_eq!((all["combined"]["folded"].clone(), all["combined"]["size"].clone(), all["combined"]["chat"].clone()), (json!([]), json!({ "1a": 2.5 }), json!("1a")));
        assert!(all["combined"].get("nonsense").is_none());
        // (every dock has a place to be chosen, and both addresses are on the page)
        let f = fields("dockcombined", &v, 7878);
        for (k, _) in COMBINED_DOCKS { assert!(f.iter().any(|x| x["key"] == k && x["options"].as_array().is_some_and(|o| o.len() == 7)), "{k}"); }
        assert!(f.iter().any(|x| x["value"] == "http://127.0.0.1:7878/dock/combined") && f.iter().any(|x| x["value"] == "http://127.0.0.1:7878/dock/combined2"));
        // (the ready-made arrangements: one puts everything in Combined Dock 1)
        assert!(combined_preset(false).iter().all(|(_, p)| p.starts_with('1')) && combined_preset(true).iter().any(|(_, p)| p.starts_with('2')));
    }
    #[test]
    fn the_feeds_kinds_are_read_from_its_page() {
        let k = kinds();
        assert!(k.len() > 20, "{k:?}");
        assert!(k.iter().any(|x| x.0 == "follow" && x.1 == "Follows" && x.2 == "Community"));
    }
    #[test]
    fn a_feeds_switches_are_its_hidden_list() {
        let prefs = json!({ "dockSet": { "activity": { "hidden": ["firstwords", "raid"] } } });
        let mut v = values(&prefs, "dockfeed");
        assert_eq!(v["show:raid"], json!(false));
        assert_eq!(v["show:follow"], json!(true));
        v.insert("show:raid".into(), json!(true));
        v.insert("show:bits".into(), json!(false));
        let all = saved(&prefs, "dockfeed", &v);
        assert_eq!(all["activity"]["hidden"], json!(["bits", "firstwords"]));
    }
    #[test]
    fn the_viewer_list_and_stream_info_have_pages_of_their_own() {
        for (panel, page, key) in [("dockviewers", "viewers", "sort"), ("dockinfo", "info", "now"), ("dockstats", "stats", "layout")] {
            assert_eq!(page_of(panel), Some(page));
            let v = values(&json!({}), panel);
            let f = fields(panel, &v, 7878);
            // (every setting on the page is one that's kept, and it has a design and an address)
            for x in f.iter().filter(|x| x["key"] != "") { assert!(v.contains_key(x["key"].as_str().unwrap()), "{panel}: {}", x["key"]); }
            assert!(f.iter().any(|x| x["key"] == "style") && f.iter().any(|x| x["key"] == key) && f.iter().any(|x| x["type"] == "info"));
            let mut changed = v.clone();
            changed.insert("style".into(), json!("neon"));
            assert_eq!(saved(&json!({}), panel, &changed)[page]["style"], json!("neon"));
        }
    }

    #[test]
    fn the_chat_docks_catching_up_settings_are_all_kept() {
        let v = values(&json!({}), "dockchat");
        let f = fields("dockchat", &v, 7878);
        for x in f.iter().filter(|x| x["key"] != "" && x["type"] != "button") { assert!(v.contains_key(x["key"].as_str().unwrap()), "{}", x["key"]); }
        for k in ["group", "fold", "cmds", "prio", "prioOn", "flags", "hlTop", "hlKey", "hlKeyAll", "hlSound", "hlTone", "hlVol", "hlDevice"] { assert!(f.iter().any(|x| x["key"] == k), "{k}"); }
        // (as they start: repeats folded, the rest off until they're turned on)
        assert_eq!((v["fold"].clone(), v["group"].clone(), v["flags"].clone(), v["hlSound"].clone(), v["cmds"].clone()), (json!(true), json!(false), json!(false), json!(false), json!("chat")));
        // (a device picked that isn't connected any more is still on the list, and says so)
        let mut gone = v.clone();
        gone.insert("hlDevice".into(), json!("Old Headphones"));
        let dev = fields("dockchat", &gone, 7878).into_iter().find(|x| x["key"] == "hlDevice").unwrap();
        assert_eq!(dev["labels"].as_array().unwrap().last().unwrap(), "Old Headphones (Not Connected)");
        assert_eq!(dev["options"][0], "");
        assert_eq!((cue_volume(&v), cue_volume(&gone)), (0.6, 0.6));
    }

    #[test]
    fn a_change_made_on_the_dock_keeps_what_the_dock_does_not_send() {
        let prefs = json!({ "dockSet": { "chat": { "hlSound": true, "hlDevice": "Headphones", "hlKey": "Ctrl+Alt+D", "prio": "ann", "size": "15" } } });
        let all = from_page(&prefs, "chat", &json!({ "size": "17", "prio": "ann, bob", "fold": false }));
        let c = &all["chat"];
        assert_eq!((c["size"].as_str(), c["prio"].as_str(), c["fold"].as_bool()), (Some("17"), Some("ann, bob"), Some(false)));
        assert_eq!((c["hlSound"].as_bool(), c["hlDevice"].as_str(), c["hlKey"].as_str()), (Some(true), Some("Headphones"), Some("Ctrl+Alt+D")));
    }

    #[test]
    fn bumper_rallys_settings_are_its_pages_own() {
        // (the same keys as rally.html's DEFAULTS, so what's set in the app is what the race reads)
        let page = include_str!("../../core/widget/rally.html");
        let line = page.lines().skip_while(|l| !l.starts_with("const DEFAULTS")).take(4).collect::<String>();
        let rx = regex::Regex::new(r#"(\w+): "#).unwrap();
        let keys: Vec<String> = rx.captures_iter(&line).map(|c| c[1].to_string()).collect();
        let d = defaults("rally");
        assert!(keys.len() > 20, "{line}");
        for k in &keys { assert!(d.contains_key(k), "{k} missing"); }
        assert_eq!(keys.len(), d.len());
        let all = from_page(&json!({}), "rally", &json!({ "theme": "grill", "nonsense": 1 }));
        assert_eq!(all["rally"]["theme"], json!("grill"));
        assert!(all["rally"].get("nonsense").is_none());
    }

    #[test]
    fn chat_pinballs_settings_are_its_pages_own() {
        // (the same keys as pinball.html's DEFAULTS, so what's set in the app is what the game reads)
        let page = include_str!("../../core/widget/pinball.html");
        let line = page.lines().skip_while(|l| !l.starts_with("const DEFAULTS")).take_while(|l| !l.starts_with("let OPT")).collect::<String>();
        let rx = regex::Regex::new(r#"(\w+): "#).unwrap();
        let keys: Vec<String> = rx.captures_iter(&line).map(|c| c[1].to_string()).collect();
        let d = defaults("pinball");
        assert!(keys.len() > 20, "{line}");
        for k in &keys { assert!(d.contains_key(k), "{k} missing"); }
        assert_eq!(keys.len(), d.len());
        // (every setting on its page is one that's kept, whatever's picked)
        let mut v = values(&json!({}), "pinball");
        for (k, x) in [("scheme", "own"), ("room", "pic"), ("field", "pic")] { v.insert(k.into(), json!(x)); }
        // (its "In Chat Games" settings are the chatbot's, loaded with the page's by panels::values)
        for x in fields("pinball", &v, 7878).iter().filter(|x| x["key"] != "" && x["type"] != "button" && !x["key"].as_str().unwrap_or("").starts_with("bot:")) { assert!(v.contains_key(x["key"].as_str().unwrap()), "{}", x["key"]); }
        let all = from_page(&json!({}), "pinball", &json!({ "layout": "corner", "nonsense": 1 }));
        assert_eq!(all["pinball"]["layout"], json!("corner"));
        assert!(all["pinball"].get("nonsense").is_none());
    }

    #[test]
    fn a_pages_own_change_is_kept_by_its_name() {
        let all = from_page(&json!({}), "multichat2", &json!({ "size": 30, "nonsense": 1 }));
        assert_eq!(all["multichat2"]["size"], json!(30));
        assert!(all["multichat2"].get("nonsense").is_none());
    }
}
