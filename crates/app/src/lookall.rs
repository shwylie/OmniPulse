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
/// theme's), and the widgets that keep their own look
pub struct Look { pub theme: String, pub font: String, pub colours: Option<(String, String)>, own: Vec<&'static str> }

impl Look {
    /// Whether a widget follows it (it does unless it keeps its own look)
    pub fn takes(&self, id: &str) -> bool { !self.own.contains(&id) }
}

fn yes(v: Option<&Value>) -> bool { v.is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true")) }

/// The look, from the Suite's settings (None: its switch is off)
pub fn of(bot: &Map<String, Value>) -> Option<Look> {
    if !yes(bot.get("lookAll")) { return None; }
    let theme = bot.get("suiteTheme").and_then(|t| t.as_str()).filter(|t| !t.is_empty()).unwrap_or("dark").to_string();
    Some(Look {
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

/// The widgets' data (what /now.json sends), with the look laid over each widget that follows it
pub fn apply(state: &mut Value, prefs: &Value) {
    let look = from_prefs(prefs);
    // (the Multichat Overlay reads its settings from the docks' own answer: told there)
    omnipulse_core::docks::overall_style_set(look.as_ref().filter(|l| l.takes("chat")).map(|l| theme_for("chat", &l.theme).to_string()));
    let Some(l) = look else { return };
    if !state.is_object() { return; }
    if l.takes("np") {
        state["theme"] = json!(theme_for("np", &l.theme));
        if let Some((a, b)) = &l.colours { state["accent"] = json!(a); state["accent2"] = json!(b); }
    }
    if l.takes("alerts") {
        if let Some(a) = state.get_mut("alerts_cfg").filter(|a| a.is_object()) {
            if ALERT_THEMES.contains(&a["theme"].as_str().unwrap_or("widget")) { a["theme"] = json!(theme_for("alerts", &l.theme)); }
            if let Some((c1, c2)) = &l.colours { a["accent"] = json!(c1); a["accent2"] = json!(c2); }
        }
    }
    if l.takes("lyrics") {
        if let (Some(ly), Some((c1, _))) = (state.get_mut("lyrics").filter(|x| x.is_object()), &l.colours) { ly["hi"] = json!(c1); }
    }
    if l.takes("socials") {
        if let Some(sx) = state.get_mut("socials").filter(|x| x.is_object()) {
            sx["style"] = json!(theme_for("socials", &l.theme));
            // (each platform's own colours only suit the Card and Pill looks)
            if !matches!(sx["style"].as_str(), Some("card" | "pill")) { sx["coloured"] = json!(false); }
        }
    }
    let suite_cols = state["suite"]["colors"].clone();
    if let Some(su) = state.get_mut("suite").filter(|x| x.is_object()) {
        if l.takes("sponsors") {
            if let Some(sp) = su.get_mut("sponsors").filter(|x| x.is_object()) { sp["style"] = json!(theme_for("sponsors", &l.theme)); }
        }
        if let Some(list) = su.get_mut("creators").and_then(|c| c.as_array_mut()) {
            for c in list.iter_mut().filter(|c| c.is_object()) {
                let kind = c["kind"].as_str().unwrap_or("").to_string();
                if !matches!(kind.as_str(), "panels" | "cam") || !l.takes(&kind) { continue; }
                c["theme"] = json!(theme_for(&kind, &l.theme));
                c["font"] = json!(l.font);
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
        assert_eq!((s["socials"]["style"].as_str(), s["socials"]["coloured"].as_bool()), (Some("glass"), Some(false)));
        assert_eq!(s["suite"]["sponsors"]["style"].as_str(), Some("glass"));
        // (the webcam overlay keeps its own; the panels follow, colours and font too)
        assert_eq!(s["suite"]["creators"][0]["theme"].as_str(), Some("tape"));
        assert_eq!((s["suite"]["creators"][1]["theme"].as_str(), s["suite"]["creators"][1]["font"].as_str(), s["suite"]["creators"][1]["colors"]["c1"].as_str()), (Some("glass"), Some("Poppins"), Some("#3ec7ff")));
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
