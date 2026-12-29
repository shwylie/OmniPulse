//! The Scene Creator (WIP): a whole scene put together in the app from your own pictures and OmniPulse's
//! widgets, and shown by one page (/scene), so it's one Browser source in your streaming software.
//!
//! A scene is 1920 × 1080, or 1080 × 1920 for the tall one (/scene?tall=1), each kept on its own (`k`). Each thing in it is `{ kind: "img" | "widget" | "text" | "frame", id, src, name, x, y, w, h, nw, nh, op }`:
//! where it is and how big, in the scene's pixels, its own size (a picture's pixels, a widget's source size, the
//! words' shape), and how much of it shows (op, 10 to 100; 100 when it isn't set). Words have text, color and look
//! (plain, bold, shadow, outline).
//! A frame is one of Game HUD Frames' (hud.rs), round a part of your game's HUD: its look as there (style, anim,
//! thick, round, fill, shape, pts, label, labelStyle, pad), its box free to take any shape. They're drawn over a
//! guide: a screenshot of your game, seen only in the editor (sceneGuide*), which a box drawn round a part is
//! fitted to.
//! The list's order is the order they're drawn in: the last is on top. Everything else keeps its shape.
use serde_json::{json, Value};

/// A wide scene's size (16:9, for a normal stream) and a tall one's (9:16, for a phone-shaped stream). There's one
/// of each: the editor works on one at a time (`set_tall`), and each is its own page (/scene, /scene?tall=1)
pub const WIDE: (f64, f64) = (1920.0, 1080.0);
pub const TALL: (f64, f64) = (1080.0, 1920.0);

thread_local! {
    static IS_TALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Which scene the editor's working on: the tall one, or the wide one
pub fn set_tall(tall: bool) { IS_TALL.with(|t| t.set(tall)); }
pub fn tall() -> bool { IS_TALL.with(|t| t.get()) }

/// The size of the scene being worked on
pub fn dims() -> (f64, f64) { if tall() { TALL } else { WIDE } }

/// A setting's name for the scene being worked on: the wide one's as it always was (sceneItems), the tall one's
/// with Tall in it (sceneTallItems)
pub fn k(name: &str) -> String {
    match name.strip_prefix("scene") { Some(rest) if tall() => format!("sceneTall{rest}"), _ => name.to_string() }
}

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
    ("emotes", "/emotes", "Emote Rain", 1920.0, 1080.0),
    ("credits", "/credits", "Credits", 1920.0, 1080.0),
    ("vis", "/vis", "Visualiser", 1920.0, 1080.0),
    ("cat", "/pet", "Desk Pet (WIP)", 800.0, 600.0),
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
    let (sw, sh) = dims();
    let k = (sw / nw).min(sh / nh).min(1.0);
    let (w, h) = (nw * k, nh * k);
    let step = if w >= sw - 1.0 && h >= sh - 1.0 { 0.0 } else { 30.0 * (items.len() % 6) as f64 };
    ((sw - w) / 2.0 + step, (sh - h) / 2.0 + step, w, h)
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
    let (sw, sh) = dims();
    let text: String = text.chars().filter(|c| !c.is_control()).take(120).collect();
    let (x, y, w, h) = rect(v);
    let (nw, _) = own(v);
    let (nw2, nh2) = words_size(&text, 96.0);
    let k = (w / nw).min(sw * 0.96 / nw2);
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (w2, h2) = (nw2 * k, nh2 * k);
    let x = (cx - w2 / 2.0).clamp(0.0, (sw - w2).max(0.0));
    let y = (cy - h2 / 2.0).clamp(-h2 / 2.0, sh - h2 / 2.0);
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

/// The things under a point (as fractions of the scene), the one on top first (a frame's room round it counts)
fn under_point(items: &[Value], fx: f64, fy: f64) -> Vec<usize> {
    let (sw, sh) = dims();
    let (px, py) = (fx * sw, fy * sh);
    (0..items.len()).rev().filter(|i| {
        let (x, y, w, h) = rect(&items[*i]);
        let p = if is_frame(&items[*i]) { items[*i]["pad"].as_f64().unwrap_or(6.0) } else { 0.0 };
        px >= x - p && px <= x + w + p && py >= y - p && py <= y + h + p
    }).collect()
}

/// Whether a thing is a HUD frame
pub fn is_frame(v: &Value) -> bool { v["kind"] == "frame" }

/// A thing's name, as the editor's list shows it: words in quotes, a frame by its label (or "HUD Frame")
pub fn name_of(v: &Value) -> String {
    let n = v["name"].as_str().filter(|x| !x.trim().is_empty()).unwrap_or(if is_frame(v) { "HUD Frame" } else { "Picture" }).replace(['|', '='], " ");
    if is_frame(v) { return v["label"].as_str().map(str::trim).filter(|l| !l.is_empty()).map(|l| format!("HUD Frame: {}", short(l, 18))).unwrap_or(n); }
    if v["kind"] == "text" && v["text"].as_str().is_some_and(|t| !t.trim().is_empty()) { format!("\u{201c}{n}\u{201d}") } else { n }
}

/// A HUD frame added round a box (the scene's pixels), in the look of the last frame made: where it is in the list
pub fn add_frame(items: &mut Vec<Value>, mut f: Value) -> usize {
    f["kind"] = json!("frame");
    f["src"] = json!("");
    f["name"] = json!("HUD Frame");
    items.push(f);
    items.len() - 1
}

/// The last frame made, for a new one's look
pub fn last_frame(items: &[Value]) -> Option<&Value> { items.iter().rev().find(|v| is_frame(v)) }

/// A frame moved or sized by hand (its box as fractions of the scene): any shape, kept in the scene
pub fn set_free_box(v: &mut Value, fx: f64, fy: f64, fw: f64, fh: f64) {
    let (sw, sh) = dims();
    let (w, h) = ((fw * sw).clamp(4.0, sw), (fh * sh).clamp(4.0, sh));
    put(v, (fx * sw).clamp(-w / 2.0, sw - w / 2.0), (fy * sh).clamp(-h / 2.0, sh - h / 2.0), w, h);
}

/// Game HUD Frames' frames (in the pixels of their screenshot, hw × hh), brought into the scene: stretched to it,
/// as your streaming software stretches the game to the canvas. Where the scene held the HUD frames' page as a
/// widget, they go in its place in the list; else on top. How many came in
pub fn from_hud(items: &mut Vec<Value>, frames: &[Value], hw: f64, hh: f64) -> usize {
    let (kx, ky) = (WIDE.0 / hw.max(1.0), WIDE.1 / hh.max(1.0));
    let at = items.iter().position(|v| v["kind"] == "widget" && v["id"] == "hud");
    if let Some(i) = at { items.remove(i); }
    let mut at = at.unwrap_or(items.len());
    let mut n = 0;
    for f in frames.iter().filter(|f| f.is_object()) {
        let mut f = f.clone();
        let a = |k: &str| f[k].as_f64().unwrap_or(0.0);
        let (x, y, w, h, pad) = (a("x") * kx, a("y") * ky, a("w") * kx, a("h") * ky, f["pad"].as_f64().unwrap_or(6.0) * kx.min(ky));
        put(&mut f, x, y, w.max(4.0), h.max(4.0));
        f["pad"] = json!(pad.round());
        f["kind"] = json!("frame");
        f["src"] = json!("");
        f["name"] = json!("HUD Frame");
        items.insert(at, f);
        at += 1;
        n += 1;
    }
    n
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
    let (sw, sh) = dims();
    let (nw, nh) = own(v);
    let w = (fw * sw).clamp(SMALL.max(SMALL * nw / nh), sw * 4.0);
    let h = w * nh / nw;
    put(v, (fx * sw).clamp(-w / 2.0, sw - w / 2.0), (fy * sh).clamp(-h / 2.0, sh - h / 2.0), w, h);
}

/// Nudged, a pixel at a time
pub fn nudge(v: &mut Value, dx: f64, dy: f64) {
    let (sw, sh) = dims();
    let (x, y, w, h) = rect(v);
    put(v, (x + dx).clamp(-w / 2.0, sw - w / 2.0), (y + dy).clamp(-h / 2.0, sh - h / 2.0), w, h);
}

/// Made to fill the scene (covering it, so a picture of another shape runs off two edges), to fit inside it, its
/// own size, or put in the middle
pub fn fit(v: &mut Value, how: &str) {
    let (sw, sh) = dims();
    let (nw, nh) = own(v);
    let (_, _, w, h) = rect(v);
    let (w, h) = match how {
        "fill" => { let k = (sw / nw).max(sh / nh); (nw * k, nh * k) }
        "inside" => { let k = (sw / nw).min(sh / nh); (nw * k, nh * k) }
        "real" => (nw, nh),
        _ => (w, h),
    };
    put(v, (sw - w) / 2.0, (sh - h) / 2.0, w, h);
}

/// The picked thing brought to the top or sent to the bottom, or up or down by one: where it is after
pub fn order(items: &mut Vec<Value>, sel: usize, how: &str) -> usize {
    if sel >= items.len() { return sel; }
    let to = match how { "front" => items.len() - 1, "back" => 0, "up" => (sel + 1).min(items.len() - 1), "down" => sel.saturating_sub(1), _ => sel };
    let v = items.remove(sel);
    items.insert(to, v);
    to
}

/// What the scene's page is given: the things, in order (the guide isn't: it's only for the editor)
pub fn config(items: &[Value]) -> Value {
    let (w, h) = dims();
    json!({ "id": if tall() { "scene-tall" } else { "scene" }, "kind": "scene", "w": w, "h": h, "items": items })
}

/// Whether the scene holds the raid widget (its clip only plays when the page is opened as localhost)
pub fn has_raid(items: &[Value]) -> bool { items.iter().any(|v| v["id"] == "raid") }

/// A picture's name, from its file's: without its ending, kept short
pub fn picture_name(path: &std::path::Path) -> String {
    let n = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let n = n.replace(['|', '=', '_'], " ").trim().to_string();
    if n.is_empty() { "Picture".into() } else { n.chars().take(28).collect() }
}

/// A copy of the picked thing, a little down and right of it, just above it in the list: where the copy is
pub fn duplicate(items: &mut Vec<Value>, sel: usize) -> Option<usize> {
    let mut v = items.get(sel)?.clone();
    let (x, y, w, h) = rect(&v);
    let (sw, sh) = dims();
    put(&mut v, (x + 30.0).min(sw - w / 2.0), (y + 30.0).min(sh - h / 2.0), w, h);
    items.insert(sel + 1, v);
    Some(sel + 1)
}

/// The wide scene's things, for a tall scene to start from: each as big as it was, or shrunk to fit the tall
/// scene's width, its middle at the same place across and down the scene. HUD frames are left out: they're round
/// your game's HUD in the wide picture, which a tall stream crops or moves. How many came in, and how many frames
/// were left out
pub fn from_wide(wide: &[Value]) -> (Vec<Value>, usize) {
    let (tw, th) = TALL;
    let mut out = Vec::new();
    let mut left = 0;
    for v in wide {
        if is_frame(v) { left += 1; continue; }
        let (x, y, w, h) = rect(v);
        let k = (tw / w).min(1.0);
        let (w2, h2) = (w * k, h * k);
        let (cx, cy) = ((x + w / 2.0) / WIDE.0 * tw, (y + h / 2.0) / WIDE.1 * th);
        let mut v = v.clone();
        put(&mut v, (cx - w2 / 2.0).clamp(-w2 / 2.0, tw - w2 / 2.0), (cy - h2 / 2.0).clamp(-h2 / 2.0, th - h2 / 2.0), w2, h2);
        out.push(v);
    }
    (out, left)
}

thread_local! {
    // (each scene's changes, to undo and redo: what it held before each, by its setting's name)
    static HISTORY: std::cell::RefCell<std::collections::HashMap<String, (Vec<String>, Vec<String>)>> = Default::default();
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How many changes are kept to undo
const UNDOS: usize = 60;

/// A change to a scene (its setting's name, what it held, what it holds now), kept to undo. A new change can't be
/// redone over: what was undone before it is let go
pub fn remember(key: &str, before: &str, after: &str) {
    if before == after || QUIET.with(|q| q.get()) { return; }
    HISTORY.with(|h| {
        let mut h = h.borrow_mut();
        let (undo, redo) = h.entry(key.to_string()).or_default();
        undo.push(before.to_string());
        if undo.len() > UNDOS { undo.remove(0); }
        redo.clear();
    });
}

/// Something done without being kept to undo (an undo itself)
pub fn quietly<T>(f: impl FnOnce() -> T) -> T {
    QUIET.with(|q| q.set(true));
    let r = f();
    QUIET.with(|q| q.set(false));
    r
}

/// The last change undone (what the scene holds now given): what it held before it
pub fn undo(key: &str, now: &str) -> Option<String> {
    HISTORY.with(|h| { let mut h = h.borrow_mut(); let (undo, redo) = h.entry(key.to_string()).or_default(); let was = undo.pop()?; redo.push(now.to_string()); Some(was) })
}

/// The last undo done again: what the scene held after it
pub fn redo(key: &str, now: &str) -> Option<String> {
    HISTORY.with(|h| { let mut h = h.borrow_mut(); let (undo, redo) = h.entry(key.to_string()).or_default(); let next = redo.pop()?; undo.push(now.to_string()); Some(next) })
}

/// Whether there's a change to undo, and one to redo
pub fn can_undo_redo(key: &str) -> (bool, bool) {
    HISTORY.with(|h| h.borrow().get(key).map(|(u, r)| (!u.is_empty(), !r.is_empty())).unwrap_or((false, false)))
}

/// Every change forgotten (saved, or put back)
pub fn forget_history() { HISTORY.with(|h| h.borrow_mut().clear()); }

#[cfg(test)]
mod tests {
    use super::*;
    const W: f64 = 1920.0;
    const H: f64 = 1080.0;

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
    fn the_tall_scene_is_its_own_with_its_own_settings_and_page() {
        set_tall(true);
        assert_eq!(dims(), (1080.0, 1920.0));
        assert_eq!((k("sceneItems"), k("sceneSel"), k("sceneGuidePath")), ("sceneTallItems".into(), "sceneTallSel".into(), "sceneTallGuidePath".into()));
        let mut it = Vec::new();
        add_picture(&mut it, "/overlay/a.png", "Background", 1920.0, 1080.0);
        // (a wide picture fits the tall scene's width)
        assert_eq!(rect(&it[0]), (0.0, 656.0, 1080.0, 608.0));
        fit(&mut it[0], "fill");
        assert_eq!(rect(&it[0]).3, 1920.0);
        assert_eq!(config(&it)["id"], "scene-tall");
        assert_eq!(config(&it)["h"], 1920.0);
        set_tall(false);
        assert_eq!((k("sceneItems"), config(&it)["id"].as_str()), ("sceneItems".into(), Some("scene")));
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

    #[test]
    fn hud_frames_come_into_the_scene_stretched_to_it_in_place_of_the_hud_widget() {
        let mut it = Vec::new();
        add_picture(&mut it, "/overlay/a.png", "Background", 1920.0, 1080.0);
        it.push(json!({ "kind": "widget", "id": "hud", "src": "/hud", "name": "Game HUD Frames", "x": 0, "y": 0, "w": 1920, "h": 1080 }));
        add_words(&mut it);
        // (made on a 2560 × 1440 screenshot: three-quarters of that in the scene)
        let frames = vec![json!({ "x": 2120, "y": 80, "w": 400, "h": 400, "style": "glow", "label": "MAP", "pad": 8 }), json!({ "x": 90, "y": 1440, "w": 630, "h": 75, "pad": 6 })];
        assert_eq!(from_hud(&mut it, &frames, 2560.0, 1440.0), 2);
        assert_eq!(it.len(), 4);
        assert!(it.iter().all(|v| v["id"] != "hud"));
        assert!(is_frame(&it[1]) && is_frame(&it[2]) && it[3]["kind"] == "text", "{it:?}");
        assert_eq!(rect(&it[1]), (1590.0, 60.0, 300.0, 300.0));
        assert_eq!((it[1]["pad"].as_f64(), it[1]["style"].as_str()), (Some(6.0), Some("glow")));
        assert_eq!(name_of(&it[1]), "HUD Frame: MAP");
        assert_eq!(name_of(&it[2]), "HUD Frame");
        // (no HUD widget: on top)
        let mut it = vec![];
        add_words(&mut it);
        from_hud(&mut it, &frames[..1], 1920.0, 1080.0);
        assert!(is_frame(&it[1]));
    }

    #[test]
    fn a_frame_takes_any_shape_and_its_room_round_it_can_be_clicked() {
        let mut it = Vec::new();
        add_picture(&mut it, "/overlay/a.png", "Background", 1920.0, 1080.0);
        let at = add_frame(&mut it, json!({ "x": 100, "y": 100, "w": 200, "h": 50, "pad": 10 }));
        assert_eq!(last_frame(&it).map(|f| f["x"].as_f64()), Some(Some(100.0)));
        set_free_box(&mut it[at], 0.5, 0.5, 0.1, 0.4);
        assert_eq!(rect(&it[at]), (960.0, 540.0, 192.0, 432.0));
        // (just outside its box, inside its room: still the frame, not the background under it)
        assert_eq!(pick(&it, 955.0 / W, 600.0 / H), at as i64);
        assert_eq!(pick(&it, 900.0 / W, 600.0 / H), 0);
    }

    #[test]
    fn changes_undo_and_redo_and_a_new_one_drops_the_redo() {
        let k = "sceneTestItems";
        remember(k, "a", "b");
        remember(k, "b", "c");
        remember(k, "c", "c");
        assert_eq!(can_undo_redo(k), (true, false));
        assert_eq!(undo(k, "c").as_deref(), Some("b"));
        assert_eq!(undo(k, "b").as_deref(), Some("a"));
        assert_eq!(undo(k, "a"), None);
        assert_eq!(redo(k, "a").as_deref(), Some("b"));
        quietly(|| remember(k, "b", "zzz"));
        assert_eq!(can_undo_redo(k), (true, true));
        remember(k, "b", "d");
        assert_eq!(can_undo_redo(k), (true, false));
        forget_history();
        assert_eq!(can_undo_redo(k), (false, false));
    }

    #[test]
    fn a_copy_lands_beside_it_and_the_wide_scene_starts_a_tall_one() {
        let mut it = Vec::new();
        add_picture(&mut it, "/overlay/a.png", "Background", 1920.0, 1080.0);
        add_words(&mut it);
        assert_eq!(duplicate(&mut it, 1), Some(2));
        let (a, b) = (rect(&it[1]), rect(&it[2]));
        assert_eq!((b.0 - a.0, b.1 - a.1, b.2, b.3), (30.0, 30.0, a.2, a.3));
        add_frame(&mut it, json!({ "x": 100, "y": 100, "w": 200, "h": 50 }));
        let (tall, left) = from_wide(&it);
        assert_eq!((tall.len(), left), (3, 1));
        // (the background, as wide as the tall scene, its middle in the tall scene's middle)
        assert_eq!(rect(&tall[0]), (0.0, 656.0, 1080.0, 608.0));
    }
}
