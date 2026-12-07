//! The Scene Creator (WIP): a whole scene put together in the app from your own pictures and OmniPulse's
//! widgets, and shown by one page (/scene), so it's one Browser source in your streaming software.
//!
//! A scene is 1920 × 1080. Each thing in it is `{ kind: "img" | "widget" | "text", id, src, name, x, y, w, h, nw, nh, op }`:
//! where it is and how big, in the scene's pixels, its own size (a picture's pixels, a widget's source size, the
//! words' shape), and how much of it shows (op, 10 to 100; 100 when it isn't set). Words have text, color and look
//! (plain, bold, shadow, outline).
//! The list's order is the order they're drawn in: the last is on top. Everything keeps its shape.
use serde_json::{json, Value};

/// The scene's size
pub const W: f64 = 1920.0;
pub const H: f64 = 1080.0;

/// The smallest a thing can be made, in the scene's pixels
const SMALL: f64 = 24.0;

/// The widgets a scene can hold: (id, its page, its name, its own width and height)
pub const WIDGETS: [(&str, &str, &str, f64, f64); 24] = [
    ("np", "/", "Now Playing", 920.0, 260.0),
    ("alerts", "/alerts", "Alerts", 920.0, 260.0),
    ("lyrics", "/lyrics", "Lyrics (WIP)", 1280.0, 400.0),
    ("chat", "/chat", "Multichat Overlay", 600.0, 900.0),
    ("cam", "/cam/main", "Webcam Overlay", 712.0, 432.0),
    ("socials", "/socials", "Social Plug", 920.0, 180.0),
    ("sponsors", "/sponsors", "Sponsor Plug", 920.0, 180.0),
    ("goals", "/goals", "Goals", 920.0, 520.0),
    ("timer", "/timer", "Timer", 720.0, 280.0),
    ("follow", "/latest-follow", "Latest Follow", 840.0, 180.0),
    ("sub", "/latest-sub", "Latest Sub", 840.0, 180.0),
    ("raid", "/raid", "Raid", 1120.0, 840.0),
    ("hype", "/hype", "Hype Train", 1040.0, 260.0),
    ("voteskip", "/voteskip", "Vote Skip", 1040.0, 260.0),
    ("wheel", "/wheel", "Wheel", 1040.0, 1120.0),
    ("leaderboard", "/leaderboard", "Leaderboard", 840.0, 760.0),
    ("tune", "/tune", "Name That Tune", 1040.0, 360.0),
    ("answers", "/answers", "Quick Answers", 1040.0, 400.0),
    ("quotes", "/quotes", "Quotes", 1040.0, 400.0),
    ("games", "/games", "Chat Games", 1040.0, 600.0),
    ("hud", "/hud", "Game HUD Frames", 1920.0, 1080.0),
    ("emotes", "/emotes", "Emote Rain", 1920.0, 1080.0),
    ("credits", "/credits", "Credits", 1920.0, 1080.0),
    ("vis", "/vis", "Visualiser", 1920.0, 1080.0),
];

/// The scene's things, as kept (bottom first)
pub fn items(raw: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(raw).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().into_iter().filter(|v| v.is_object()).collect()
}

/// The things, to keep
pub fn text(items: &[Value]) -> String { Value::Array(items.to_vec()).to_string() }

fn num(v: &Value, k: &str) -> f64 { v[k].as_f64().unwrap_or(0.0) }

/// A thing's place and size, in the scene's pixels
pub fn rect(v: &Value) -> (f64, f64, f64, f64) { (num(v, "x"), num(v, "y"), num(v, "w").max(1.0), num(v, "h").max(1.0)) }

/// Its own size (a picture's pixels, a widget's source size)
fn own(v: &Value) -> (f64, f64) {
    let (_, _, w, h) = rect(v);
    (v["nw"].as_f64().filter(|n| *n > 0.0).unwrap_or(w), v["nh"].as_f64().filter(|n| *n > 0.0).unwrap_or(h))
}

fn put(v: &mut Value, x: f64, y: f64, w: f64, h: f64) {
    v["x"] = json!(x.round()); v["y"] = json!(y.round()); v["w"] = json!(w.round().max(1.0)); v["h"] = json!(h.round().max(1.0));
}

/// A new thing: its own size, or as big as fits the scene if that's bigger, in the middle. Each one added lands a
/// little down and right of the last, so two of a kind aren't hidden one under the other
fn place(items: &[Value], nw: f64, nh: f64) -> (f64, f64, f64, f64) {
    let k = (W / nw).min(H / nh).min(1.0);
    let (w, h) = (nw * k, nh * k);
    let step = if w >= W - 1.0 && h >= H - 1.0 { 0.0 } else { 30.0 * (items.len() % 6) as f64 };
    ((W - w) / 2.0 + step, (H - h) / 2.0 + step, w, h)
}

/// A picture added (its address on the widgets' server, its name, its pixels): where it is in the list
pub fn add_picture(items: &mut Vec<Value>, url: &str, name: &str, iw: f64, ih: f64) -> usize {
    let (nw, nh) = (iw.max(1.0), ih.max(1.0));
    let (x, y, w, h) = place(items, nw, nh);
    let mut v = json!({ "kind": "img", "src": url, "name": name.chars().take(28).collect::<String>(), "nw": nw, "nh": nh });
    put(&mut v, x, y, w, h);
    items.push(v);
    items.len() - 1
}

/// A widget added (its id here; `size`: its own size where it isn't the list's, the Webcam Overlay's): where it is
pub fn add_widget(items: &mut Vec<Value>, id: &str, size: Option<(f64, f64)>) -> Option<usize> {
    let w = WIDGETS.iter().find(|w| w.0 == id)?;
    let (nw, nh) = size.filter(|s| s.0 >= 8.0 && s.1 >= 8.0).unwrap_or((w.3, w.4));
    let (x, y, bw, bh) = place(items, nw, nh);
    let mut v = json!({ "kind": "widget", "id": w.0, "src": w.1, "name": w.2, "nw": nw, "nh": nh });
    put(&mut v, x, y, bw, bh);
    items.push(v);
    Some(items.len() - 1)
}

/// The words a new text thing starts with
pub const WORDS: &str = "Your words here";

/// About how big some words are at a font size: (width, height) in the scene's pixels. The page measures the real
/// words and fits them to the box, so this only gives the box its shape
pub fn words_size(text: &str, fs: f64) -> (f64, f64) {
    let longest = text.chars().count().max(1) as f64;
    ((longest * 0.56 * fs + 0.5 * fs).round(), (1.3 * fs).round())
}

/// Your own words added, white and bold: where they are in the list
pub fn add_words(items: &mut Vec<Value>) -> usize {
    let (nw, nh) = words_size(WORDS, 96.0);
    let (x, y, w, h) = place(items, nw, nh);
    let mut v = json!({ "kind": "text", "src": "", "name": WORDS, "text": WORDS, "color": "#ffffff", "look": "bold", "nw": nw, "nh": nh });
    put(&mut v, x, y, w, h);
    items.push(v);
    items.len() - 1
}

/// The words changed: the box takes the new words' shape at the same size of letters, round the same middle. Words
/// that'd be wider than the scene are made smaller to fit it, and the box is kept inside the scene's edges
pub fn set_words(v: &mut Value, text: &str) {
    let text: String = text.chars().filter(|c| !c.is_control()).take(120).collect();
    let (x, y, w, h) = rect(v);
    let (nw, _) = own(v);
    let (nw2, nh2) = words_size(&text, 96.0);
    let k = (w / nw).min(W * 0.96 / nw2);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (w2, h2) = (nw2 * k, nh2 * k);
    let x = (cx - w2 / 2.0).clamp(0.0, (W - w2).max(0.0));
    let y = (cy - h2 / 2.0).clamp(-h2 / 2.0, H - h2 / 2.0);
    v["text"] = json!(text);
    v["name"] = json!(if text.trim().is_empty() { "Your Words".to_string() } else { short(text.trim(), 26) });
    v["nw"] = json!(nw2);
    v["nh"] = json!(nh2);
    put(v, x, y, w2, h2);
}

/// Words kept short for a name: cut after a whole word, with … after them
fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most { return text.to_string(); }
    let cut: String = text.chars().take(most).collect();
    let cut = match cut.rfind(' ') { Some(i) if i > most / 2 => cut[..i].to_string(), _ => cut };
    format!("{}\u{2026}", cut.trim_end_matches([' ', ',', '.', ':', ';']))
}

/// A colour as typed (#rgb or #rrggbb, with or without its #): kept only when it's one
pub fn colour(s: &str) -> Option<String> {
    let h = s.trim().trim_start_matches('#');
    (matches!(h.len(), 3 | 6) && h.chars().all(|c| c.is_ascii_hexdigit())).then(|| format!("#{}", h.to_ascii_lowercase()))
}

/// How much of a thing shows: 100 all of it, down to 10
pub fn set_see(v: &mut Value, op: f64) { v["op"] = json!(op.clamp(10.0, 100.0).round()); }

/// The things under a point (as fractions of the scene), the one on top first
fn under_point(items: &[Value], fx: f64, fy: f64) -> Vec<usize> {
    let (px, py) = (fx * W, fy * H);
    (0..items.len()).rev().filter(|i| { let (x, y, w, h) = rect(&items[*i]); px >= x && px <= x + w && py >= y && py <= y + h }).collect()
}

/// The thing a click picks: the one on top there, -1 for none
pub fn pick(items: &[Value], fx: f64, fy: f64) -> i64 { under_point(items, fx, fy).first().map(|i| *i as i64).unwrap_or(-1) }

/// Clicked where the picked one is: the next one under it there (round to the top one again), so a thing that's
/// covered is never out of reach
pub fn pick_under(items: &[Value], sel: i64, fx: f64, fy: f64) -> i64 {
    let at = under_point(items, fx, fy);
    match at.iter().position(|i| *i as i64 == sel) { Some(p) => at[(p + 1) % at.len()] as i64, None => at.first().map(|i| *i as i64).unwrap_or(-1) }
}

/// A thing moved or sized by hand (its box as fractions of the scene). It keeps its shape: the box's width is
/// taken, its height follows. At least half of it stays in the scene, so it can't be lost off an edge
pub fn set_box(v: &mut Value, fx: f64, fy: f64, fw: f64) {
    let (nw, nh) = own(v);
    let w = (fw * W).clamp(SMALL.max(SMALL * nw / nh), W * 4.0);
    let h = w * nh / nw;
    put(v, (fx * W).clamp(-w / 2.0, W - w / 2.0), (fy * H).clamp(-h / 2.0, H - h / 2.0), w, h);
}

/// Nudged, a pixel at a time
pub fn nudge(v: &mut Value, dx: f64, dy: f64) {
    let (x, y, w, h) = rect(v);
    put(v, (x + dx).clamp(-w / 2.0, W - w / 2.0), (y + dy).clamp(-h / 2.0, H - h / 2.0), w, h);
}

/// Made to fill the scene (covering it, so a picture of another shape runs off two edges), to fit inside it, its
/// own size, or put in the middle
pub fn fit(v: &mut Value, how: &str) {
    let (nw, nh) = own(v);
    let (_, _, w, h) = rect(v);
    let (w, h) = match how {
        "fill" => { let k = (W / nw).max(H / nh); (nw * k, nh * k) }
        "inside" => { let k = (W / nw).min(H / nh); (nw * k, nh * k) }
        "real" => (nw, nh),
        _ => (w, h),
    };
    put(v, (W - w) / 2.0, (H - h) / 2.0, w, h);
}

/// The picked thing brought to the top or sent to the bottom, or up or down by one: where it is after
pub fn order(items: &mut Vec<Value>, sel: usize, how: &str) -> usize {
    if sel >= items.len() { return sel; }
    let to = match how { "front" => items.len() - 1, "back" => 0, "up" => (sel + 1).min(items.len() - 1), "down" => sel.saturating_sub(1), _ => sel };
    let v = items.remove(sel);
    items.insert(to, v);
    to
}

/// What the scene's page is given: the things, in order
pub fn config(items: &[Value]) -> Value { json!({ "id": "scene", "kind": "scene", "w": W, "h": H, "items": items }) }

/// Whether the scene holds the raid widget (its clip only plays when the page is opened as localhost)
pub fn has_raid(items: &[Value]) -> bool { items.iter().any(|v| v["id"] == "raid") }

/// A picture's name, from its file's: without its ending, kept short
pub fn picture_name(path: &std::path::Path) -> String {
    let n = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let n = n.replace(['|', '=', '_'], " ").trim().to_string();
    if n.is_empty() { "Picture".into() } else { n.chars().take(28).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_background_fills_the_scene_and_a_big_picture_is_shrunk_to_fit() {
        let mut it = Vec::new();
        add_picture(&mut it, "/overlay/a.png", "Background", 1920.0, 1080.0);
        assert_eq!(rect(&it[0]), (0.0, 0.0, 1920.0, 1080.0));
        add_picture(&mut it, "/overlay/b.png", "Huge", 3840.0, 2160.0);
        assert_eq!(rect(&it[1]), (0.0, 0.0, 1920.0, 1080.0));
        add_picture(&mut it, "/overlay/c.png", "Logo", 200.0, 100.0);
        // (its own size, near the middle, stepped down and right of where the one before would be)
        assert_eq!(rect(&it[2]), (920.0, 550.0, 200.0, 100.0));
    }

    #[test]
    fn a_widget_comes_in_at_its_own_size_and_a_tall_one_is_shrunk() {
        let mut it = Vec::new();
        assert_eq!(add_widget(&mut it, "goals", None), Some(0));
        assert_eq!((it[0]["src"].as_str(), rect(&it[0])), (Some("/goals"), (500.0, 280.0, 920.0, 520.0)));
        add_widget(&mut it, "wheel", None);
        let (_, _, w, h) = rect(&it[1]);
        assert!(h <= 1080.0 && (w / h - 1040.0 / 1120.0).abs() < 0.01, "{w} {h}");
        assert_eq!(add_widget(&mut it, "nope", None), None);
        add_widget(&mut it, "cam", Some((800.0, 500.0)));
        assert_eq!((it[2]["nw"].as_f64(), it[2]["nh"].as_f64()), (Some(800.0), Some(500.0)));
    }

    #[test]
    fn a_click_picks_the_top_one_and_again_the_one_under_it() {
        let mut it = Vec::new();
        add_picture(&mut it, "/overlay/a.png", "Background", 1920.0, 1080.0);
        add_widget(&mut it, "goals", None);
        assert_eq!(pick(&it, 0.5, 0.5), 1);
        assert_eq!(pick(&it, 0.02, 0.02), 0);
        assert_eq!(pick_under(&it, 1, 0.5, 0.5), 0);
        assert_eq!(pick_under(&it, 0, 0.5, 0.5), 1);
        assert_eq!(pick(&[], 0.5, 0.5), -1);
    }

    #[test]
    fn sizing_keeps_its_shape_and_it_cant_be_lost_off_an_edge() {
        let mut it = Vec::new();
        add_widget(&mut it, "goals", None);
        set_box(&mut it[0], 0.0, 0.0, 0.25);
        let (x, y, w, h) = rect(&it[0]);
        assert_eq!((x, y, w), (0.0, 0.0, 480.0));
        assert!((h - 480.0 * 520.0 / 920.0).abs() <= 1.0);
        set_box(&mut it[0], 5.0, -5.0, 0.25);
        let (x, y, w, h) = rect(&it[0]);
        assert_eq!((x, y), (1920.0 - (w / 2.0).round(), -(h / 2.0).round()));
        set_box(&mut it[0], 0.0, 0.0, 0.0);
        assert!(rect(&it[0]).3 >= 24.0);
        for _ in 0..3000 { nudge(&mut it[0], -1.0, 0.0); }
        assert!(rect(&it[0]).0 >= -rect(&it[0]).2 / 2.0 - 1.0);
    }

    #[test]
    fn fill_covers_the_scene_and_the_order_changes() {
        let mut it = Vec::new();
        add_picture(&mut it, "/overlay/a.png", "Square", 500.0, 500.0);
        add_widget(&mut it, "timer", None);
        add_widget(&mut it, "goals", None);
        fit(&mut it[0], "fill");
        assert_eq!(rect(&it[0]), (0.0, -420.0, 1920.0, 1920.0));
        fit(&mut it[0], "inside");
        assert_eq!(rect(&it[0]), (420.0, 0.0, 1080.0, 1080.0));
        fit(&mut it[0], "real");
        assert_eq!(rect(&it[0]), (710.0, 290.0, 500.0, 500.0));
        assert_eq!(order(&mut it, 0, "front"), 2);
        assert_eq!(it[2]["name"], "Square");
        assert_eq!(order(&mut it, 2, "down"), 1);
        assert_eq!(order(&mut it, 1, "back"), 0);
        assert_eq!(it.iter().map(|v| v["name"].as_str().unwrap_or("")).collect::<Vec<_>>(), ["Square", "Timer", "Goals"]);
        assert!(!has_raid(&it));
        assert_eq!(config(&it)["items"].as_array().map(|a| a.len()), Some(3));
    }

    #[test]
    fn words_keep_their_letter_size_when_changed_and_colours_are_checked() {
        let mut it = Vec::new();
        assert_eq!(add_words(&mut it), 0);
        assert_eq!((it[0]["kind"].as_str(), it[0]["text"].as_str()), (Some("text"), Some(WORDS)));
        set_box(&mut it[0], 0.3, 0.3, 0.2);
        let (x, y, w, h) = rect(&it[0]);
        set_words(&mut it[0], "Be right back, grabbing a drink");
        let (x2, y2, w2, h2) = rect(&it[0]);
        // (the same size of letters, round the same middle)
        assert!(w2 > w * 1.5 && (h2 - h).abs() <= 1.0, "{w} {h} {w2} {h2}");
        assert!(((x2 + w2 / 2.0) - (x + w / 2.0)).abs() <= 1.0 && ((y2 + h2 / 2.0) - (y + h / 2.0)).abs() <= 1.0);
        // (too wide for the scene: smaller, and inside it)
        set_box(&mut it[0], 0.3, 0.5, 0.6);
        set_words(&mut it[0], "Be right back, I'm grabbing a drink and some snacks");
        let (x3, _, w3, _) = rect(&it[0]);
        assert!(x3 >= 0.0 && x3 + w3 <= 1920.0 + 1.0, "{x3} {w3}");
        assert_eq!(it[0]["name"], "Be right back, I'm\u{2026}");
        set_words(&mut it[0], "");
        assert_eq!(it[0]["name"], "Your Words");
        assert_eq!(colour("FFF"), Some("#fff".into()));
        assert_eq!(colour(" #8E9bff "), Some("#8e9bff".into()));
        assert_eq!(colour("red"), None);
        assert_eq!(colour("#12345"), None);
        set_see(&mut it[0], 5.0);
        assert_eq!(it[0]["op"], 10.0);
    }
}
