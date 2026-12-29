//! OBS layouts (WIP), the Scene Creator's third view: where an OBS scene's sources are, how big, and which are
//! showing, kept as a named snapshot. The Suite puts one back when its game's set, when its group of actions is
//! switched on, or from a step (plugins/chatbot/main.js reads and changes OBS; this is only what's kept).
//!
//! A layout: `{ id, name, obsSceneName, obsSceneUuid, base: { w, h }, games: [], groups: [], items: [{ obsSourceName,
//! obsSourceUuid, obsSceneItemId, nth, parentGroup, enabled, transform }] }`, its items bottom first, in the pixels of
//! OBS's canvas (base). What's inside an OBS group is kept too, but only moved with its group here.
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};

thread_local! {
    static VIEW: Cell<bool> = const { Cell::new(false) };
    /// the layout open (its id), the thing picked in it (its place in `items`), and the scene to capture ("" is the one
    /// showing in OBS)
    static OPEN: RefCell<String> = const { RefCell::new(String::new()) };
    static PICKED: Cell<i64> = const { Cell::new(-1) };
    static SCENE: RefCell<String> = const { RefCell::new(String::new()) };
}

pub const KEY: &str = "obsLayouts";

/// Whether the Scene Creator's showing the OBS layouts, not the wide or the tall scene
pub fn view() -> bool { VIEW.with(|v| v.get()) }
pub fn set_view(on: bool) { VIEW.with(|v| v.set(on)); }
pub fn open(id: &str) { OPEN.with(|o| *o.borrow_mut() = id.to_string()); pick_item(-1); }
pub fn picked() -> i64 { PICKED.with(|p| p.get()) }
pub fn pick_item(i: i64) { PICKED.with(|p| p.set(i)); }
pub fn capture_scene() -> String { SCENE.with(|s| s.borrow().clone()) }
pub fn set_capture_scene(s: &str) { SCENE.with(|x| *x.borrow_mut() = s.to_string()); }

pub fn list(raw: &str) -> Vec<Value> {
    serde_json::from_str::<Value>(raw).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().into_iter().filter(|v| v.is_object()).collect()
}
pub fn text(l: &[Value]) -> String { Value::Array(l.to_vec()).to_string() }

/// The layout open: the one picked, or the first
pub fn at(l: &[Value]) -> Option<usize> {
    let id = OPEN.with(|o| o.borrow().clone());
    l.iter().position(|x| x["id"] == id.as_str()).or(if l.is_empty() { None } else { Some(0) })
}

fn num(v: &Value, k: &str) -> f64 { v[k].as_f64().unwrap_or(0.0) }

/// OBS's canvas when it was captured
pub fn base(l: &Value) -> (f64, f64) {
    let (w, h) = (num(&l["base"], "w"), num(&l["base"], "h"));
    if w >= 1.0 && h >= 1.0 { (w, h) } else { (1920.0, 1080.0) }
}

/// The things shown on the canvas: not the ones inside an OBS group (their places in `items`)
pub fn tops(l: &Value) -> Vec<usize> {
    l["items"].as_array().into_iter().flatten().enumerate().filter(|(_, x)| x["parentGroup"].as_str().unwrap_or("").is_empty()).map(|(i, _)| i).collect()
}

/// Its size before it's turned, flipped ones negative (as OBS measures them)
fn size(t: &Value) -> (f64, f64) {
    if t["boundsType"].as_str().is_some_and(|b| b != "OBS_BOUNDS_NONE") { return (num(t, "boundsWidth"), num(t, "boundsHeight")); }
    let side = |src: &str, a: &str, b: &str, sc: &str, own: &str| {
        let full = num(t, src);
        if full > 0.0 { (full - num(t, a) - num(t, b)).max(0.0) * num(t, sc) } else { num(t, own) }
    };
    (side("sourceWidth", "cropLeft", "cropRight", "scaleX", "width"), side("sourceHeight", "cropTop", "cropBottom", "scaleY", "height"))
}

/// The box a thing takes up on the canvas, turned or not: x, y, w, h in OBS's pixels
pub fn rect(it: &Value) -> (f64, f64, f64, f64) {
    let t = &it["transform"];
    let (w, h) = size(t);
    // (OBS's alignment: 1 left, 2 right, 4 top, 8 bottom, neither the middle: the spot its position is of)
    let al = num(t, "alignment") as i64;
    let ox = if al & 1 != 0 { 0.0 } else if al & 2 != 0 { w } else { w / 2.0 };
    let oy = if al & 4 != 0 { 0.0 } else if al & 8 != 0 { h } else { h / 2.0 };
    let (sin, cos) = num(t, "rotation").to_radians().sin_cos();
    let (mut a, mut b) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (x, y) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
        let (x, y) = (x - ox, y - oy);
        let p = (num(t, "positionX") + x * cos - y * sin, num(t, "positionY") + x * sin + y * cos);
        a = (a.0.min(p.0), a.1.min(p.1));
        b = (b.0.max(p.0), b.1.max(p.1));
    }
    (a.0, a.1, b.0 - a.0, b.1 - a.1)
}

fn round(x: f64) -> f64 { (x * 1000.0).round() / 1000.0 }

pub fn nudge(it: &mut Value, dx: f64, dy: f64) {
    let (x, y) = (num(&it["transform"], "positionX"), num(&it["transform"], "positionY"));
    it["transform"]["positionX"] = json!(round(x + dx));
    it["transform"]["positionY"] = json!(round(y + dy));
}

/// Moved and sized: its box's left, top and width on the canvas, its shape and its turn kept
pub fn set_box(it: &mut Value, x: f64, y: f64, w: f64) {
    let had = rect(it);
    if had.2 > 0.0 && w >= 1.0 && (w - had.2).abs() > 0.01 {
        let s = w / had.2;
        let t = &mut it["transform"];
        let keys: &[&str] = if t["boundsType"].as_str().is_some_and(|b| b != "OBS_BOUNDS_NONE") { &["boundsWidth", "boundsHeight"] } else { &["scaleX", "scaleY", "width", "height"] };
        for k in keys { if let Some(v) = t[*k].as_f64() { t[*k] = json!((v * s * 1e6).round() / 1e6); } }
    }
    let now = rect(it);
    nudge(it, x - now.0, y - now.1);
}

/// "fill" as big as covers the canvas, "inside" as big as fits it, "centre" as it is: in the middle
pub fn fit(it: &mut Value, how: &str, (bw, bh): (f64, f64)) {
    let (_, _, w, h) = rect(it);
    if w <= 0.0 || h <= 0.0 { return; }
    let s = match how { "fill" => (bw / w).max(bh / h), "inside" => (bw / w).min(bh / h), _ => 1.0 };
    set_box(it, (bw - w * s) / 2.0, (bh - h * s) / 2.0, w * s);
}

/// What's at a spot (OBS's pixels), the top one first, hidden ones left out; `under` gives the next one below that
pub fn pick(l: &Value, x: f64, y: f64, under: Option<i64>) -> i64 {
    let empty = Vec::new();
    let items = l["items"].as_array().unwrap_or(&empty);
    let hit: Vec<i64> = tops(l).into_iter().rev().filter(|i| items[*i]["enabled"].as_bool() != Some(false))
        .filter(|i| { let r = rect(&items[*i]); r.2 > 0.0 && r.3 > 0.0 && x >= r.0 && x <= r.0 + r.2 && y >= r.1 && y <= r.1 + r.3 }).map(|i| i as i64).collect();
    let next = under.and_then(|u| hit.iter().position(|h| *h == u)).map(|p| (p + 1) % hit.len()).unwrap_or(0);
    hit.get(next).copied().unwrap_or(-1)
}

/// A snapshot (the Suite's obsCapture) added as a layout of its own, or put in place of one's things (its name, games
/// and groups kept): its id
pub fn add(l: &mut Vec<Value>, snap: &Value, into: Option<usize>) -> String {
    if let Some(have) = into.and_then(|i| l.get_mut(i)) {
        for k in ["obsSceneName", "obsSceneUuid", "base", "items"] { have[k] = snap[k].clone(); }
        return have["id"].as_str().unwrap_or("").to_string();
    }
    let free = |f: &dyn Fn(usize) -> String, k: &str| (1..).map(f).find(|n| !l.iter().any(|x| x[k].as_str().is_some_and(|v| v.eq_ignore_ascii_case(n)))).unwrap_or_default();
    let id = free(&|n| format!("l{n}"), "id");
    let scene = snap["obsSceneName"].as_str().unwrap_or("Layout").to_string();
    let name = free(&|n| if n == 1 { scene.clone() } else { format!("{scene} {n}") }, "name");
    l.push(json!({ "id": id, "name": name, "obsSceneName": snap["obsSceneName"], "obsSceneUuid": snap["obsSceneUuid"], "base": snap["base"], "games": [], "groups": [], "items": snap["items"] }));
    id
}

pub fn names(l: &Value, k: &str) -> Vec<String> { l[k].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() }

/// A game or a group linked to a layout: to that one only (taken off any other that had it)
pub fn link(l: &mut [Value], at: usize, k: &str, name: &str) {
    let name = name.trim();
    if name.is_empty() || at >= l.len() { return; }
    for x in l.iter_mut() { let kept: Vec<String> = names(x, k).into_iter().filter(|n| !n.eq_ignore_ascii_case(name)).collect(); x[k] = json!(kept); }
    if let Some(a) = l[at][k].as_array_mut() { a.push(json!(name)); }
}

/// The games your actions set, and their groups: what a layout can be linked to
pub fn known(actions: &Value) -> (Vec<String>, Vec<String>) {
    let (mut games, mut groups) = (std::collections::BTreeSet::new(), std::collections::BTreeSet::new());
    for a in actions.as_array().into_iter().flatten() {
        if let Some(g) = a["group"].as_str().map(str::trim).filter(|g| !g.is_empty()) { groups.insert(g.to_string()); }
        for s in a["steps"].as_array().into_iter().flatten().filter(|s| s["type"] == "game") {
            if let Some(g) = s["text"].as_str().map(str::trim).filter(|g| !g.is_empty() && !g.contains('%')) { games.insert(g.to_string()); }
        }
    }
    (games.into_iter().collect(), groups.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn it(name: &str, t: Value) -> Value { json!({ "obsSourceName": name, "parentGroup": "", "enabled": true, "transform": t }) }
    fn near(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) { assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01 && (a.2 - b.2).abs() < 0.01 && (a.3 - b.3).abs() < 0.01, "{a:?} {b:?}"); }

    #[test]
    fn a_source_is_where_obs_draws_it_and_moves_and_sizes_as_its_box_does() {
        // (cropped and scaled, held by its middle)
        let mut a = it("Cam", json!({ "positionX": 500.0, "positionY": 300.0, "scaleX": 0.5, "scaleY": 0.5, "alignment": 0, "sourceWidth": 1920.0, "sourceHeight": 1080.0, "cropLeft": 120, "cropRight": 0, "boundsType": "OBS_BOUNDS_NONE" }));
        near(rect(&a), (50.0, 30.0, 900.0, 540.0));
        set_box(&mut a, 0.0, 0.0, 450.0);
        near(rect(&a), (0.0, 0.0, 450.0, 270.0));
        assert_eq!(a["transform"]["scaleX"], json!(0.25));
        // (flipped: OBS puts it to the left of its position)
        near(rect(&it("Flip", json!({ "positionX": 100.0, "positionY": 0.0, "scaleX": -1.0, "scaleY": 1.0, "alignment": 5, "sourceWidth": 100.0, "sourceHeight": 50.0 }))), (0.0, 0.0, 100.0, 50.0));
        // (turned a quarter, in a box of its own)
        let mut b = it("Turned", json!({ "positionX": 200.0, "positionY": 0.0, "rotation": 90.0, "alignment": 5, "boundsType": "OBS_BOUNDS_SCALE_INNER", "boundsWidth": 100.0, "boundsHeight": 200.0 }));
        near(rect(&b), (0.0, 0.0, 200.0, 100.0));
        set_box(&mut b, 10.0, 20.0, 400.0);
        near(rect(&b), (10.0, 20.0, 400.0, 200.0));
        assert_eq!(b["transform"]["boundsWidth"], json!(200.0));
        fit(&mut b, "inside", (1920.0, 1080.0));
        near(rect(&b), (0.0, 60.0, 1920.0, 960.0));
    }

    #[test]
    fn layouts_are_added_recaptured_picked_from_and_linked() {
        let full = json!({ "positionX": 0, "positionY": 0, "scaleX": 1, "scaleY": 1, "alignment": 5, "sourceWidth": 1920, "sourceHeight": 1080 });
        let snap = json!({ "obsSceneName": "Gameplay", "obsSceneUuid": "u", "base": { "w": 1920, "h": 1080 }, "items": [it("Game", full.clone()), it("Cam", full.clone()), { "obsSourceName": "Inside", "parentGroup": "Cam", "transform": full }] });
        let mut l = Vec::new();
        assert_eq!((add(&mut l, &snap, None), add(&mut l, &snap, None)), ("l1".into(), "l2".into()));
        assert_eq!(l[1]["name"], "Gameplay 2");
        assert_eq!(tops(&l[0]), vec![0, 1]);
        assert_eq!((pick(&l[0], 5.0, 5.0, None), pick(&l[0], 5.0, 5.0, Some(1)), pick(&l[0], 5.0, 5.0, Some(0))), (1, 0, 1));
        l[0]["items"][1]["enabled"] = json!(false);
        assert_eq!(pick(&l[0], 5.0, 5.0, None), 0);
        link(&mut l, 0, "games", "Destiny 2");
        link(&mut l, 1, "games", "destiny 2");
        assert_eq!((names(&l[0], "games").len(), names(&l[1], "games")), (0, vec!["destiny 2".to_string()]));
        add(&mut l, &snap, Some(1));
        assert_eq!((l.len(), l[1]["name"].as_str(), names(&l[1], "games").len()), (2, Some("Gameplay 2"), 1));
        let (games, groups) = known(&json!([{ "group": "Games", "steps": [{ "type": "game", "text": "Marathon" }, { "type": "game", "text": "%rawInput%" }] }]));
        assert_eq!((games, groups), (vec!["Marathon".to_string()], vec!["Games".to_string()]));
    }
}
