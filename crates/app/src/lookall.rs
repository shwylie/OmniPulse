//! One look for all your widgets. With its switch on (the Suite, then Look for All Widgets), every widget on your
//! stream takes the Suite's shared theme, colours and font. A widget with no theme of that name gets its nearest.
//!
//! It's applied here, where the widgets' data is put together for their pages, so nothing a widget keeps is
//! changed: switch it off, or let one widget keep its own look, and that look is back as it was.
use serde_json::{json, Map, Value};

/// The widgets it reaches, beyond the Suite's own (which always share that look): (id, name)
pub const WIDGETS: [(&str, &str); 9] = [
    ("np", "Now Playing"), ("alerts", "Alerts"), ("lyrics", "Lyrics (WIP)"), ("socials", "Social Plug"), ("sponsors", "Sponsor Plug"),
    ("panels", "Panels"), ("cam", "Webcam Overlay"), ("chat", "Multichat Overlay"), ("vis", "Visualiser"),
];

/// What a widget's own page says while it follows the look
pub const NOTE: &str = "One Look for All Your Widgets is on, so on stream this follows that look: its theme, colours and font. What you pick here is kept. It comes back when you switch that off, or let this one keep its own look (the Suite, then Look for All Widgets).";

/// The look: the Suite's theme, that theme's font ("" for the theme's own), its two colours (None: your app
/// theme's), how solid the panels are (10 to 100; 0: as each has them), and the widgets that keep their own look
pub struct Look { pub bg: u32, pub theme: String, pub font: String, pub colours: Option<(String, String)>, own: Vec<&'static str> }

impl Look {
    /// Whether a widget follows it (it does unless it keeps its own look)
    pub fn takes(&self, id: &str) -> bool { !self.own.contains(&id) }
}

fn yes(v: Option<&Value>) -> bool { v.is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true")) }

/// How solid the Suite's panels are, as picked: 10 to 100, or 0 as each theme has them
pub fn bg_of(bot: &Map<String, Value>) -> u32 {
    bot.get("suiteBg").and_then(|v| v.as_u64().map(|n| n as u32).or_else(|| v.as_str()?.trim().parse().ok())).filter(|n| (10..=100).contains(n)).unwrap_or(0)
}

/// The look, from the Suite's settings (None: its switch is off)
pub fn of(bot: &Map<String, Value>) -> Option<Look> {
    if !yes(bot.get("lookAll")) { return None; }
    let theme = bot.get("suiteTheme").and_then(|t| t.as_str()).filter(|t| !t.is_empty()).unwrap_or("dark").to_string();
    Some(Look {
        bg: bg_of(bot),
        font: crate::botpage::theme_font(bot, &theme),
        colours: crate::botpage::suite_colours(bot),
        own: WIDGETS.iter().filter(|w| yes(bot.get(&format!("lookOwn_{}", w.0)))).map(|w| w.0).collect(),
        theme,
    })
}

/// The look, from the app's settings as kept
pub fn from_prefs(prefs: &Value) -> Option<Look> { prefs["pluginSettings"][crate::botpage::BOT].as_object().and_then(of) }

/// The settings panel whose widget follows the look (Now Playing, Alerts, the Lyrics widget, the Social Plug, the
/// Multichat Overlay): its id here
pub fn of_panel(panel: &str) -> Option<&'static str> {
    Some(match panel { "widget" => "np", "alerts" => "alerts", "lyricsw" => "lyrics", "socials" => "socials", "multichat" => "chat", _ => return None })
}

fn keep(theme: &str, has: &[&'static str], or: &'static str) -> &'static str { has.iter().copied().find(|t| *t == theme).unwrap_or(or) }

/// A widget's own name for a theme of the Suite's: the same one where it has it, else its nearest
pub fn theme_for(widget: &str, theme: &str) -> &'static str {
    match widget {
        "np" => match theme { "dark" => "solid", "glass" => "frosted", "neon" => "neon", "minimal" => "clear", _ => "colours" },
        "alerts" => match theme { "pixel" => "arcade", t => keep(t, &["glass", "neon", "comic", "minimal", "sticker"], "widget") },
        "socials" | "sponsors" => keep(theme, &["glass", "neon", "comic", "minimal"], "card"),
        "panels" => match theme { "edge" => "cyber", t => keep(t, &["glass", "neon", "comic", "pastel", "y2k", "pixel", "minimal"], "dark") },
        "cam" => match theme { "y2k" => "gradient", "edge" => "outline", t => keep(t, &["glass", "neon", "comic", "pastel", "minimal", "pixel"], "dark") },
        "chat" => match theme { "sticker" => "bubbles", t => keep(t, &["glass", "neon", "comic", "minimal", "edge", "y2k", "pastel", "pixel"], "plain") },
        _ => "",
    }
}

/// The alert looks that are a theme (the rest are built round a GIF or a picture of yours, and stay as they are)
const ALERT_THEMES: [&str; 11] = ["widget", "glass", "neon", "banner", "split", "comic", "minimal", "outline", "ribbon", "arcade", "sticker"];

/// The look's font as the widgets have it: its family, and whether it's a Google Font ("": each design's own)
fn font_of(l: &Look) -> (String, bool) {
    if !l.font.is_empty() { return (l.font.clone(), true); }
    (if l.theme == "pixel" { "Cascadia Mono".into() } else { String::new() }, false)
}

/// The widgets' data (what /now.json sends), with the look laid over each widget that follows it
pub fn apply(state: &mut Value, prefs: &Value) { apply_with(state, prefs, crate::botpage::now_colours()) }

/// The Suite's widgets given the cover's colours or the app theme's, where that's what's picked (the chatbot leaves
/// those empty, as only the app knows them): the two they take
fn fill_colours(state: &mut Value, prefs: &Value, now: &(crate::botpage::Pair, crate::botpage::Pair)) -> Option<crate::botpage::Pair> {
    let picked = |k: &str| prefs["pluginSettings"][crate::botpage::BOT][k].as_str().unwrap_or("").to_string();
    let of = |k: &str| match k { "art" => Some(now.0.clone()), "" | "accent" => Some(now.1.clone()), _ => None };
    let suite = of(&picked("suiteColors"));
    let panels = match picked("panelColors").as_str() { "" | "suite" => suite.clone(), k => of(k) };
    let Some(su) = state.get_mut("suite").filter(|x| x.is_object()) else { return suite };
    let put = |v: &mut Value, c: &Option<crate::botpage::Pair>| if let (true, Some((a, b))) = (v["colors"].is_null(), c) { v["colors"] = json!({ "c1": a, "c2": b }); };
    put(su, &suite);
    if let Some(list) = su.get_mut("creators").and_then(|c| c.as_array_mut()) {
        for c in list.iter_mut().filter(|c| c.is_object()) { let mine = if c["kind"] == "panels" { &panels } else { &suite }; put(c, mine); }
    }
    if let (Some(list), Some((a, b))) = (su.get_mut("sponsors").and_then(|s| s.get_mut("list")).and_then(|l| l.as_array_mut()), &suite) {
        for p in list.iter_mut().filter(|p| p.is_object() && p["col1"].as_str().unwrap_or("").is_empty()) { p["col1"] = json!(a); p["col2"] = json!(b); }
    }
    suite
}

fn apply_with(state: &mut Value, prefs: &Value, now: Option<(crate::botpage::Pair, crate::botpage::Pair)>) {
    let live = now.as_ref().and_then(|n| fill_colours(state, prefs, n));
    let mut look = from_prefs(prefs);
    if let (Some(l), Some(c)) = (look.as_mut(), live) { l.colours = Some(c); }
    // (the Multichat Overlay reads its settings from the docks' own answer: told there)
    omnipulse_core::docks::overall_style_set(look.as_ref().filter(|l| l.takes("chat")).map(|l| (theme_for("chat", &l.theme).to_string(), l.font.clone(), l.bg)));
    let Some(l) = look else { return };
    if !state.is_object() { return; }
    let (font, web) = font_of(&l);
    // (how see-through the panels are: only once it's picked, so each keeps its own till then. An alert goes by
    // Now Playing's unless it has its own)
    if l.bg > 0 {
        let was = state["bg"].as_str().unwrap_or("theme").to_string();
        if let Some(a) = state.get_mut("alerts_cfg").filter(|a| a.is_object()) { a["bg"] = json!(if l.takes("alerts") { l.bg.to_string() } else { was }); }
        if l.takes("np") { state["bg"] = json!(l.bg.to_string()); }
        if l.takes("lyrics") { if let Some(ly) = state.get_mut("lyrics").filter(|x| x.is_object()) { ly["boxOpacity"] = json!(l.bg as f64 / 100.0); } }
        if l.takes("socials") { if let Some(x) = state.get_mut("socials").filter(|x| x.is_object()) { x["bg"] = json!(l.bg); } }
    }
    if l.takes("np") {
        state["font"] = json!(font);
        state["font_web"] = json!(web);
        state["theme"] = json!(theme_for("np", &l.theme));
        if let Some((a, b)) = &l.colours { state["accent"] = json!(a); state["accent2"] = json!(b); }
    }
    if l.takes("alerts") {
        if let Some(a) = state.get_mut("alerts_cfg").filter(|a| a.is_object()) {
            a["font"] = json!(font);
            a["font_web"] = json!(web);
            if ALERT_THEMES.contains(&a["theme"].as_str().unwrap_or("widget")) { a["theme"] = json!(theme_for("alerts", &l.theme)); }
            if let Some((c1, c2)) = &l.colours { a["accent"] = json!(c1); a["accent2"] = json!(c2); }
        }
    }
    if l.takes("lyrics") && web {
        if let Some(ly) = state.get_mut("lyrics").filter(|x| x.is_object()) { ly["font"] = json!(font); }
    }
    if l.takes("lyrics") {
        if let (Some(ly), Some((c1, _))) = (state.get_mut("lyrics").filter(|x| x.is_object()), &l.colours) { ly["hi"] = json!(c1); }
    }
    if l.takes("socials") {
        if let Some(sx) = state.get_mut("socials").filter(|x| x.is_object()) {
            sx["style"] = json!(theme_for("socials", &l.theme));
            sx["font"] = json!(l.font);
            // (each platform's own colours only suit the Card and Pill looks)
            if !matches!(sx["style"].as_str(), Some("card" | "pill")) { sx["coloured"] = json!(false); }
        }
    }
    let suite_cols = state["suite"]["colors"].clone();
    if let Some(su) = state.get_mut("suite").filter(|x| x.is_object()) {
        if l.takes("sponsors") {
            if let Some(sp) = su.get_mut("sponsors").filter(|x| x.is_object()) { sp["style"] = json!(theme_for("sponsors", &l.theme)); sp["font"] = json!(l.font); if l.bg > 0 { sp["bg"] = json!(l.bg); } }
        }
        if let Some(list) = su.get_mut("creators").and_then(|c| c.as_array_mut()) {
            for c in list.iter_mut().filter(|c| c.is_object()) {
                let kind = c["kind"].as_str().unwrap_or("").to_string();
                if !matches!(kind.as_str(), "panels" | "cam") || !l.takes(&kind) { continue; }
                c["theme"] = json!(theme_for(&kind, &l.theme));
                c["font"] = json!(l.font);
                if l.bg > 0 { c["bg"] = json!(l.bg); }
                if kind == "panels" && suite_cols.is_object() { c["colors"] = suite_cols.clone(); }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prefs(bot: Value) -> Value { json!({ "pluginSettings": { crate::botpage::BOT: bot } }) }

    #[test]
    fn off_changes_nothing() {
        let p = prefs(json!({ "suiteTheme": "neon" }));
        let mut s = json!({ "theme": "colours", "accent": "#111111" });
        apply(&mut s, &p);
        assert_eq!(s, json!({ "theme": "colours", "accent": "#111111" }));
        assert!(from_prefs(&p).is_none());
    }

    #[test]
    fn on_lays_the_look_over_each_widget() {
        let p = prefs(json!({ "lookAll": true, "suiteTheme": "glass", "suiteColors": "ocean", "themeFonts": "{\"glass\":\"Poppins\"}", "lookOwn_cam": "true" }));
        let mut s = json!({
            "theme": "colours", "accent": "#111111", "accent2": "#222222",
            "alerts_cfg": { "theme": "widget", "accent": "", "accent2": "" },
            "lyrics": { "hi": "#333333" },
            "socials": { "style": "pill", "coloured": true },
            "suite": { "colors": { "c1": "#3ec7ff", "c2": "#5a6bff" }, "sponsors": { "style": "pill" },
                "creators": [{ "kind": "cam", "theme": "tape", "font": "" }, { "kind": "panels", "theme": "ticket", "font": "Rubik", "colors": { "c1": "#000000", "c2": "#000000" } }, { "kind": "hud" }] },
        });
        apply(&mut s, &p);
        assert_eq!((s["theme"].as_str(), s["accent"].as_str(), s["accent2"].as_str()), (Some("frosted"), Some("#3ec7ff"), Some("#5a6bff")));
        assert_eq!((s["alerts_cfg"]["theme"].as_str(), s["alerts_cfg"]["accent"].as_str()), (Some("glass"), Some("#3ec7ff")));
        assert_eq!(s["lyrics"]["hi"].as_str(), Some("#3ec7ff"));
        // (its font too, in every one that follows it)
        assert_eq!((s["font"].as_str(), s["font_web"].as_bool()), (Some("Poppins"), Some(true)));
        for f in [&s["alerts_cfg"]["font"], &s["lyrics"]["font"], &s["socials"]["font"], &s["suite"]["sponsors"]["font"]] { assert_eq!(f.as_str(), Some("Poppins")); }
        assert_eq!((s["socials"]["style"].as_str(), s["socials"]["coloured"].as_bool()), (Some("glass"), Some(false)));
        assert_eq!(s["suite"]["sponsors"]["style"].as_str(), Some("glass"));
        // (the webcam overlay keeps its own; the panels follow, colours and font too)
        assert_eq!(s["suite"]["creators"][0]["theme"].as_str(), Some("tape"));
        assert_eq!((s["suite"]["creators"][1]["theme"].as_str(), s["suite"]["creators"][1]["font"].as_str(), s["suite"]["creators"][1]["colors"]["c1"].as_str()), (Some("glass"), Some("Poppins"), Some("#3ec7ff")));
    }

    #[test]
    fn album_art_and_the_app_theme_each_give_their_own_colours() {
        let two = |a: &str, b: &str| (a.to_string(), b.to_string());
        let now = Some((two("#aa0000", "#bb0000"), two("#0000aa", "#0000bb")));
        let start = || json!({ "accent": "#111111", "suite": { "colors": null, "creators": [{ "kind": "cam", "colors": null }, { "kind": "panels", "colors": null }], "sponsors": { "list": [{ "col1": "", "col2": "" }] } } });
        let mut s = start();
        apply_with(&mut s, &prefs(json!({ "suiteColors": "art", "panelColors": "accent" })), now.clone());
        let c1 = |v: &Value| v["c1"].as_str().unwrap_or("").to_string();
        assert_eq!((c1(&s["suite"]["colors"]), c1(&s["suite"]["creators"][0]["colors"]), c1(&s["suite"]["creators"][1]["colors"])), ("#aa0000".into(), "#aa0000".into(), "#0000aa".into()));
        assert_eq!((s["suite"]["sponsors"]["list"][0]["col2"].as_str(), s["accent"].as_str()), (Some("#bb0000"), Some("#111111")));
        // (with one look for them all: Now Playing too)
        let mut s = start();
        apply_with(&mut s, &prefs(json!({ "suiteColors": "accent", "lookAll": true })), now.clone());
        assert_eq!((c1(&s["suite"]["colors"]), s["accent"].as_str()), ("#0000aa".into(), Some("#0000aa")));
        // (a palette's left as it is)
        let mut s = start(); s["suite"]["colors"] = json!({ "c1": "#123456", "c2": "#123456" });
        apply_with(&mut s, &prefs(json!({ "suiteColors": "ocean" })), now);
        assert_eq!((c1(&s["suite"]["colors"]), s["suite"]["sponsors"]["list"][0]["col1"].as_str()), ("#123456".into(), Some("")));
    }

    #[test]
    fn the_background_reaches_each_widget_that_follows() {
        let now = || json!({ "bg": "theme", "alerts_cfg": { "theme": "widget" }, "lyrics": { "boxOpacity": 0.62 }, "socials": {}, "suite": { "sponsors": {}, "creators": [{ "kind": "cam" }] } });
        let mut s = now();
        apply(&mut s, &prefs(json!({ "lookAll": true, "suiteBg": "50", "lookOwn_alerts": true })));
        assert_eq!((s["bg"].as_str(), s["alerts_cfg"]["bg"].as_str(), s["lyrics"]["boxOpacity"].as_f64()), (Some("50"), Some("theme"), Some(0.5)));
        assert_eq!((s["socials"]["bg"].as_u64(), s["suite"]["sponsors"]["bg"].as_u64(), s["suite"]["creators"][0]["bg"].as_u64()), (Some(50), Some(50), Some(50)));
        // (none picked: each keeps its own)
        let mut s = now();
        apply(&mut s, &prefs(json!({ "lookAll": true, "suiteBg": "own" })));
        assert_eq!((s["bg"].as_str(), s["alerts_cfg"].get("bg"), s["lyrics"]["boxOpacity"].as_f64()), (Some("theme"), None, Some(0.62)));
    }

    #[test]
    fn a_gif_alert_keeps_its_look_and_your_app_colours_stay() {
        let p = prefs(json!({ "lookAll": "true", "suiteTheme": "pixel" }));
        let mut s = json!({ "theme": "clear", "accent": "#111111", "alerts_cfg": { "theme": "gifpop", "accent": "" } });
        apply(&mut s, &p);
        assert_eq!((s["theme"].as_str(), s["accent"].as_str()), (Some("colours"), Some("#111111")));
        assert_eq!((s["alerts_cfg"]["theme"].as_str(), s["alerts_cfg"]["accent"].as_str()), (Some("gifpop"), Some("")));
    }

    #[test]
    fn every_theme_has_a_nearest_in_every_widget() {
        for t in ["dark", "glass", "neon", "comic", "minimal", "pastel", "y2k", "pixel", "edge", "sticker"] {
            for w in ["np", "alerts", "socials", "sponsors", "panels", "cam", "chat"] { assert!(!theme_for(w, t).is_empty(), "{w} {t}"); }
        }
        assert_eq!((theme_for("panels", "edge"), theme_for("cam", "y2k"), theme_for("chat", "dark"), theme_for("alerts", "pixel")), ("cyber", "gradient", "plain", "arcade"));
    }
}
