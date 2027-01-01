//! Smart Scenes (WIP) (Suite > Smart Scenes): one button for a kind of scene, like Gameplay. The chatbot looks at the
//! stream's category and switches to that game's scene (main.js, smartGo); with none for it, to the usual one or the one
//! used last. Here: what's kept, and its page

use crate::botpage::{f, hotkey, Field};
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};

pub const KEY: &str = "smartScenes";

/// What the overlay and the shortcuts need of one
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Smart { pub id: String, pub name: String, pub key: String, pub say: String }

pub fn list(raw: &str) -> Vec<Value> {
    serde_json::from_str::<Vec<Value>>(raw).unwrap_or_default().into_iter().filter(|x| x["id"].as_str().is_some_and(|i| !i.is_empty())).collect()
}
pub fn text(l: &[Value]) -> String { serde_json::to_string(l).unwrap_or_else(|_| "[]".into()) }
pub fn short(m: &Map<String, Value>) -> Vec<Smart> {
    let s = |x: &Value, k: &str| x[k].as_str().unwrap_or("").trim().to_string();
    list(m.get(KEY).and_then(|v| v.as_str()).unwrap_or("[]")).iter().map(|x| Smart { id: s(x, "id"), name: s(x, "name"), key: match s(x, "key").as_str() { "none" => String::new(), k => k.into() }, say: s(x, "say") }).collect()
}

thread_local! {
    /// The one open on the page
    static OPEN: RefCell<String> = const { RefCell::new(String::new()) };
    /// Delete clicked once
    static SURE: Cell<bool> = const { Cell::new(false) };
}
pub fn open(id: &str) { OPEN.with(|o| *o.borrow_mut() = id.to_string()); unsure(); }
pub fn unsure() { SURE.with(|s| s.set(false)); }
fn at(l: &[Value]) -> Option<usize> { OPEN.with(|o| l.iter().position(|x| x["id"] == o.borrow().as_str())).or((!l.is_empty()).then_some(0)) }

/// A new one, called what isn't taken
pub fn add(l: &mut Vec<Value>) -> String {
    let id = (1..).map(|n| format!("s{n}")).find(|i| !l.iter().any(|x| x["id"] == i.as_str())).unwrap_or_default();
    let has = |n: &str| l.iter().any(|x| x["name"].as_str().is_some_and(|m| m.eq_ignore_ascii_case(n)));
    let name = if !has("Gameplay") { "Gameplay".to_string() } else { (2..).map(|n| format!("Smart Scene {n}")).find(|n| !has(n)).unwrap_or_default() };
    l.push(json!({ "id": id, "name": name, "scenes": [], "other": "usual", "scene": "", "who": "mods" }));
    id
}

/// A game added to one, if it isn't there already
pub fn game(b: &mut Value, g: &str) -> bool {
    let g = g.trim();
    if g.is_empty() || b["scenes"].as_array().into_iter().flatten().any(|x| x["game"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(g))) { return false; }
    if !b["scenes"].is_array() { b["scenes"] = json!([]); }
    b["scenes"].as_array_mut().unwrap().push(json!({ "game": g, "scene": "" }));
    true
}

/// Its settings changed ("sms_<what>"): the list as it is after, if it did
pub fn set(raw: &str, key: &str, v: &str) -> Option<String> {
    unsure();
    let mut l = list(raw);
    if key == "open" { open(v); return None; }
    // (a shortcut, by whose it is: it's picked with a press, which may come after another was opened)
    if let Some(id) = key.strip_prefix("key_") { l.iter_mut().find(|x| x["id"] == id)?["key"] = json!(v); return Some(text(&l)); }
    let i = at(&l)?;
    if let Some(n) = key.strip_prefix("scene_").and_then(|n| n.parse::<usize>().ok()) { l[i]["scenes"].get_mut(n)?["scene"] = json!(v); return Some(text(&l)); }
    match key {
        "game" | "typed" => { if !game(&mut l[i], v) { return None; } }
        // (two of one name couldn't be told apart by an action or a Stream Deck key)
        "name" => { let v = v.trim(); if v.is_empty() || l.iter().enumerate().any(|(n, x)| n != i && x["name"].as_str().is_some_and(|m| m.eq_ignore_ascii_case(v))) { return None; } l[i]["name"] = json!(v.chars().take(40).collect::<String>()); }
        "command" => { let v = v.trim().to_lowercase(); l[i]["command"] = json!(if v.is_empty() || v.starts_with('!') { v } else { format!("!{v}") }); }
        "scene" | "other" | "who" | "reward" | "say" => l[i][key] = json!(v.trim()),
        _ => return None,
    }
    Some(text(&l))
}

/// One of its buttons ("add", "del", "ungame:<n>"): the list as it is after, if it changed
pub fn act(raw: &str, a: &str) -> Option<String> {
    let mut l = list(raw);
    if a == "add" { let id = add(&mut l); open(&id); return Some(text(&l)); }
    let i = at(&l)?;
    if let Some(n) = a.strip_prefix("ungame:").and_then(|n| n.parse::<usize>().ok()) {
        unsure();
        let games = l[i]["scenes"].as_array_mut()?;
        if n < games.len() { games.remove(n); }
        return Some(text(&l));
    }
    if a != "del" { return None; }
    if !SURE.with(|s| s.replace(true)) { return None; }
    l.remove(i);
    open("");
    Some(text(&l))
}
/// The one open now, for Try It
pub fn now(raw: &str) -> String { let l = list(raw); at(&l).and_then(|i| l[i]["id"].as_str().map(String::from)).unwrap_or_default() }

/// Its page. `soft`: the streaming software that's connected, and its scenes; `games`: the categories Category Switching sets
pub fn page(cur: &Map<String, Value>, running: bool, soft: (String, Vec<String>), games: &[String]) -> Vec<Field> {
    let clean = |x: &str| x.replace(['|', '='], " ");
    let all = list(cur.get(KEY).and_then(|v| v.as_str()).unwrap_or("[]"));
    let (app, scenes) = soft;
    let scenes: Vec<String> = scenes.iter().map(|x| clean(x)).collect();
    let mut v = Vec::new();
    v.push(f("note", "", "One button for all your games. Press it and OmniPulse checks your stream's category, then switches to the scene you've made for that game.", "", "", ""));
    if !running { v.push(f("status", "", "The Suite isn't running, so scenes won't switch. Turn it on at the top of the Suite's page.", "", "warn", "")); }
    else if app.is_empty() { v.push(f("buttons", "", "", "Connect OBS, Streamlabs Desktop or Meld Studio to pick your scenes from a list.", "", "sheet:software=Connect Your Streaming Software")); }
    let Some(i) = at(&all) else {
        v.push(f("buttons", "", "", "It's called Gameplay to start with. You can change that.", "", "smart:add=Add a Smart Scene"));
        return v;
    };
    let b = &all[i];
    let s = |k: &str| b[k].as_str().unwrap_or("");
    let id = s("id");
    if all.len() > 1 { v.push(f("chips", "sms_open", "Your Smart Scenes", "", id, &all.iter().map(|x| format!("{}={}", x["id"].as_str().unwrap_or(""), clean(x["name"].as_str().unwrap_or("")))).collect::<Vec<_>>().join("|"))); }
    // (a scene: picked from the list when there is one, or typed)
    let scene = |key: &str, label: &str, note: &str, now: &str| {
        let now = clean(now);
        if scenes.is_empty() { return f("text", key, label, note, &now, "The scene's name, as it is in your streaming software"); }
        let mut l = scenes.clone();
        if !now.is_empty() && !l.contains(&now) { l.insert(0, now.clone()); }
        let mut c = f("choose", key, label, note, &now, &l.iter().map(|x| if scenes.contains(x) { format!("{x}={x}") } else { format!("{x}={x} (not in {app} now)") }).collect::<Vec<_>>().join("|"));
        c.n = l.iter().position(|x| *x == now).map_or(-1, |i| i as i32);
        c
    };
    v.push(f("text", "sms_name", "Name", "This is what the button says.", s("name"), "Gameplay"));
    v.push(f("buttons", "", "", "Try It switches your scene now, for the category you have now. Click Save first if you've changed anything.", "", "smart:try=Try It|smart:add=Add Another"));
    v.push(f("head", "", "A Scene for Each Game", "", "", ""));
    let have: Vec<&Value> = b["scenes"].as_array().into_iter().flatten().collect();
    if have.is_empty() { v.push(f("note", "", "None yet. Add a game below, then pick its scene.", "", "", "")); }
    for (n, x) in have.iter().enumerate() {
        let mut c = scene(&format!("sms_scene_{n}"), x["game"].as_str().unwrap_or(""), "", x["scene"].as_str().unwrap_or(""));
        c.more = format!("smart:ungame:{n}=Remove");
        v.push(c);
    }
    let left: Vec<String> = games.iter().filter(|g| !g.trim().is_empty() && !have.iter().any(|x| x["game"].as_str().is_some_and(|x| x.eq_ignore_ascii_case(g)))).map(|g| clean(g)).collect();
    if !left.is_empty() {
        let mut c = f("choose", "sms_game", "Add a Game", "The games in your Category Switching list.", "", &left.iter().map(|x| format!("{x}={x}")).collect::<Vec<_>>().join("|"));
        c.n = -1;
        v.push(c);
    }
    v.push(f("textenter", "sms_typed", if left.is_empty() { "Add a Game" } else { "Or Type Its Name" }, "As Twitch or Kick calls it, then press Enter.", "", "Apex Legends"));
    v.push(f("buttons", "", "", "Playing it now? Add the category your stream has at the moment.", "", "smart:mine=Add My Category"));
    v.push(f("head", "", "When a Game Has No Scene", "", "", ""));
    let last = s("other") == "last";
    v.push(f("chips", "sms_other", "Switch To", "", if last { "last" } else { "usual" }, "usual=The Usual Scene|last=The Last One Used"));
    v.push(scene("sms_scene", "The Usual Scene", if last { "Used until there's a last one." } else { "Works for any game without a scene of its own." }, s("scene")));
    v.push(f("head", "", "Ways to Press It", "", "", ""));
    v.push(hotkey(&format!("sms_key_{id}"), "Shortcut", "Keys, a controller's buttons, a MIDI pad or a side button of your mouse.", if s("key") == "none" { "" } else { s("key") }));
    v.push(f("text", "sms_command", "Chat Command", "Type it in your chat to switch. Leave it empty for none.", s("command"), "!gameplay"));
    if !s("command").is_empty() { v.push(f("chips", "sms_who", "Who Can Use the Command", "", if s("who") == "all" { "all" } else { "mods" }, "mods=You and Your Mods|all=Everyone")); }
    v.push(f("text", "sms_reward", "Channel Point Reward", "The name of a reward you've made on Twitch or Kick. Redeeming it switches the scene.", s("reward"), "Switch the Scene"));
    v.push(f("text", "sms_say", "Voice Command", "Say this out loud to switch. OmniPulse only listens for the words you've set, on this PC.", s("say"), "Gameplay scene"));
    v.push(f("note", "", "On a Stream Deck, add the Smart Scene key and pick this one in its settings. On the Single Monitor overlay, click Add and tick it. In Actions, use the step Switch to a Smart Scene.", "", "", ""));
    v.push(f("buttons", "", "", "Your scenes stay as they are.", "", if SURE.with(|s| s.get()) { "smart:del=Delete It?" } else { "smart:del=Delete This Smart Scene" }));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smart_scene_is_made_and_filled_in() {
        let raw = act("[]", "add").unwrap();
        assert_eq!((list(&raw)[0]["name"].as_str(), now(&raw).as_str()), (Some("Gameplay"), "s1"));
        let raw = set(&raw, "typed", " Apex Legends ").unwrap();
        assert!(set(&raw, "game", "apex legends").is_none(), "already there");
        let raw = set(&raw, "scene_0", "Apex Gameplay").unwrap();
        let raw = set(&raw, "command", "GamePlay").unwrap();
        let raw = set(&raw, "key_s1", "Ctrl+Alt+G").unwrap();
        let raw = set(&raw, "say", " Gameplay scene ").unwrap();
        let b = &list(&raw)[0];
        assert_eq!((&b["scenes"], b["command"].as_str()), (&json!([{ "game": "Apex Legends", "scene": "Apex Gameplay" }]), Some("!gameplay")));
        let m = json!({ KEY: raw.clone() }).as_object().unwrap().clone();
        assert_eq!(short(&m), [Smart { id: "s1".into(), name: "Gameplay".into(), key: "Ctrl+Alt+G".into(), say: "Gameplay scene".into() }]);
        // another: a name and an id of its own, and it can't take the first one's
        let raw = act(&raw, "add").unwrap();
        assert_eq!((list(&raw)[1]["name"].as_str(), now(&raw).as_str()), (Some("Smart Scene 2"), "s2"));
        assert!(set(&raw, "name", "gameplay").is_none());
        // the page has its things, a scene that's gone marked so, and what's left to add
        open("s1");
        let m = json!({ KEY: raw.clone() }).as_object().unwrap().clone();
        let p = page(&m, true, ("OBS".into(), vec!["BRB".into()]), &["Apex Legends".into(), "Rust".into()]);
        assert!(p.iter().any(|x| x.key == "sms_scene_0" && x.label == "Apex Legends" && x.extra.contains("(not in OBS now)") && x.more == "smart:ungame:0=Remove"));
        assert_eq!(p.iter().find(|x| x.key == "sms_game").unwrap().extra, "Rust=Rust");
        // deleted on the second click
        assert!(act(&raw, "del").is_none());
        let raw = act(&raw, "del").unwrap();
        assert_eq!((list(&raw).len(), now(&raw).as_str()), (1, "s2"));
        assert!(list("nonsense").is_empty());
    }
}
