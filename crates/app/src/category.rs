//! Category Switching (Suite > Category Switching): each game you play and the category it sets, in one list, and
//! Add a Game. Each one is an ordinary action (A Program Starting, then Set the Category) in the group its template
//! has, so the ones made in Actions show here, and these show there

use crate::botpage::{f, Field};
use crate::procwatch::plain;
use serde_json::{json, Map, Value};
use std::cell::{Cell, RefCell};

/// The group they're kept in: the template's own
pub const GROUP: &str = "Automatic Category Switching";

/// A game that sets a category: where it is in the actions, its program, the category, on which ("both", "twitch",
/// "kick" or "here"), and whether it's on
#[derive(Debug, PartialEq)]
pub struct Game { pub at: usize, pub program: String, pub category: String, pub place: String, pub on: bool }

/// The actions that set a category when a program opens
pub fn games(actions: &[Value]) -> Vec<Game> {
    actions.iter().enumerate().filter_map(|(at, a)| {
        let t = &a["trigger"];
        if t["type"] != "process" || t["when"] == "stop" { return None; }
        let step = a["steps"].as_array()?.iter().find(|s| s["type"] == "game")?;
        let text = |v: &Value| v.as_str().unwrap_or("").trim().to_string();
        Some(Game { at, program: plain(&text(&t["name"])), category: text(&step["text"]), place: text(&step["where"]), on: a["on"].as_bool() != Some(false) })
    }).collect()
}

/// The one for a program, if there is
pub fn find(actions: &[Value], program: &str) -> Option<Game> {
    let p = plain(program);
    games(actions).into_iter().find(|g| !p.is_empty() && g.program == p)
}

/// A program's category set: its own action changed, or a new one made (its name free). Gives where it is, and
/// whether it's new
pub fn set(actions: &mut Vec<Value>, program: &str, category: &str, place: &str, tell: bool) -> (usize, bool) {
    let (program, category) = (plain(program), category.trim());
    let say = |c: &str| json!({ "type": "say", "text": format!("Game Changed > {c}"), "reply": false, "where": place });
    if let Some(g) = find(actions, &program) {
        let a = &mut actions[g.at];
        a["on"] = json!(true);
        if a["name"].as_str() == Some(&format!("Category > {}", g.category)) { a["name"] = json!(format!("Category > {category}")); }
        if let Some(steps) = a["steps"].as_array_mut() {
            if let Some(s) = steps.iter_mut().find(|s| s["type"] == "game") { s["text"] = json!(category); s["where"] = json!(place); }
            // (what it says in chat: the old category's name in it changed too; the message as this page writes it, gone
            // when chat isn't told any more. One you've worded yourself stays)
            let ours = format!("Game Changed > {}", g.category);
            if !tell { steps.retain(|s| s["type"] != "say" || s["text"].as_str() != Some(&ours)); }
            let mut says = false;
            for s in steps.iter_mut().filter(|s| s["type"] == "say") {
                says = true;
                if s["text"].as_str() == Some(&ours) { *s = say(category); }
                else if !g.category.is_empty() { if let Some(t) = s["text"].as_str().map(|t| t.replace(&g.category, category)) { s["text"] = json!(t); } }
            }
            if tell && !says { steps.push(say(category)); }
        }
        return (g.at, false);
    }
    let want = format!("Category > {category}");
    let taken = |n: &str| actions.iter().any(|x| x["name"].as_str().is_some_and(|y| y.eq_ignore_ascii_case(n)));
    let name = if taken(&want) { (2..).map(|k| format!("{want} {k}")).find(|n| !taken(n)).unwrap_or(want) } else { want };
    let mut steps = vec![json!({ "type": "game", "text": category, "where": place })];
    if tell { steps.push(say(category)); }
    actions.push(json!({ "name": name, "on": true, "group": GROUP, "trigger": { "type": "process", "name": program, "when": "start" }, "steps": steps }));
    (actions.len() - 1, true)
}

/// What to search for, from a window's title ("ELDEN RING™", "Hades II - v1.0") or, with none, its program's name
pub fn guess(title: &str, program: &str) -> String {
    let t: String = title.chars().filter(|c| !matches!(c, '\u{2122}' | '\u{ae}' | '\u{a9}' | '\u{200b}')).collect();
    let t = t.split(['(', '[', '|']).next().unwrap_or("");
    let t = t.split(" - ").next().unwrap_or("");
    let version = |w: &str| { let w = w.strip_prefix(['v', 'V']).unwrap_or(w); w.contains('.') && w.chars().all(|c| c.is_ascii_digit() || c == '.') };
    let mut words: Vec<&str> = t.split_whitespace().collect();
    while words.len() > 1 && words.last().is_some_and(|w| version(w)) { words.pop(); }
    let t = words.join(" ");
    if t.chars().filter(|c| c.is_alphanumeric()).count() >= 2 { return t; }
    let mut p = plain(program);
    for end in ["-win64-shipping", "-win64", "_x64", "-x64", "_dx12", "launcher"] { if let Some(x) = p.strip_suffix(end).filter(|x| !x.is_empty()) { p = x.to_string(); } }
    // (its words: "destiny2" is "destiny 2")
    let mut out = String::new();
    let mut last = ' ';
    for c in p.chars() {
        let c = if matches!(c, '_' | '-' | '.') { ' ' } else { c };
        if c.is_ascii_digit() && last.is_alphabetic() { out.push(' '); }
        out.push(c);
        last = c;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The category that's the same name, whatever its case and punctuation ("ELDEN RING", "Elden Ring"); none is
/// picked for you otherwise
pub fn pick(found: &[String], want: &str) -> Option<String> {
    let key = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect::<String>();
    let w = key(want);
    found.iter().find(|x| !w.is_empty() && key(x) == w).cloned()
}

/// Add a Game, as it's being filled in
#[derive(Clone)]
pub struct Draft { pub program: String, pub category: String, pub search: String, pub found: Vec<String>, pub place: String, pub tell: bool, pub looking: bool, pub note: String }
impl Default for Draft {
    fn default() -> Self { Draft { program: String::new(), category: String::new(), search: String::new(), found: Vec::new(), place: String::new(), tell: true, looking: false, note: String::new() } }
}

thread_local! {
    static DRAFT: RefCell<Draft> = RefCell::new(Draft::default());
    /// The programs open when the page was (or Look Again was clicked)
    static OPEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// The game Remove was clicked on once
    static SURE: Cell<Option<usize>> = const { Cell::new(None) };
}
pub fn draft() -> Draft { DRAFT.with(|d| d.borrow().clone()) }
pub fn change(f: impl FnOnce(&mut Draft)) { DRAFT.with(|d| f(&mut d.borrow_mut())) }
pub fn look() { let l = crate::procwatch::programs(); OPEN.with(|o| *o.borrow_mut() = l); }
/// The page opened: nothing filled in, and what's open now
pub fn fresh() { DRAFT.with(|d| *d.borrow_mut() = Draft::default()); SURE.with(|s| s.set(None)); look(); }
/// Remove clicked: whether it was the second time, on the same one
pub fn sure(at: usize) -> bool { SURE.with(|s| if s.get() == Some(at) { s.set(None); true } else { s.set(Some(at)); false }) }
pub fn unsure() { SURE.with(|s| s.set(None)); }

/// Where it's set, with none picked: the accounts that are signed in
pub fn place_of(cur: &Map<String, Value>, picked: &str) -> &'static str {
    let up = |k: &str| cur.get(k).and_then(|v| v.as_str()).is_some_and(|v| !v.is_empty());
    match (picked, up("login"), up("kickLogin")) { ("twitch", ..) | ("", true, false) => "twitch", ("kick", ..) | ("", false, true) => "kick", _ => "both" }
}
fn place_words(p: &str) -> &'static str { match p { "both" => "on Twitch and Kick", "kick" => "on Kick", _ => "on Twitch" } }

/// Its page
pub fn page(cur: &Map<String, Value>, actions: &[Value], running: bool) -> Vec<Field> {
    let d = draft();
    let clean = |x: &str| x.replace(['|', '='], " ");
    let choose = |key: &str, label: &str, note: &str, now: &str, list: &[String]| {
        let mut c = f("choose", key, label, note, now, &list.iter().map(|x| format!("{0}={0}", clean(x))).collect::<Vec<_>>().join("|"));
        c.n = list.iter().position(|x| x == now).map_or(-1, |i| i as i32);
        c
    };
    let mut v = Vec::new();
    if !running { v.push(f("status", "", "The Suite isn't running, so your category won't change. Switch it on at the top of the Suite's page.", "", "warn", "")); }
    v.push(f("head", "", "Add a Game", "", "", ""));
    if !d.note.is_empty() && d.program.is_empty() { v.push(f("status", "", &d.note, "", "warn", "")); }
    let mut open = OPEN.with(|o| o.borrow().clone());
    if !d.program.is_empty() && !open.contains(&d.program) { open.insert(0, d.program.clone()); }
    v.push(choose("catg_program", "Program", "Open your game first, then pick it from what's open on this PC.", &d.program, &open));
    // (once one's picked, only what's left to choose, so its category is in sight)
    if d.program.is_empty() {
        v.push(f("textenter", "catg_typed", "Or Type Its Name", "As in Task Manager's Details tab, like destiny2. The .exe on the end doesn't matter.", "", "destiny2"));
        v.push(f("buttons", "", "", "Opened your game just now? Look again and it's in the list.", "", "category:look=Look Again"));
    }
    if !d.program.is_empty() {
        let have = find(actions, &d.program);
        if let Some(h) = &have { v.push(f("status", "", &format!("{} is in your list already. It sets your category to {}. You can change it here.", d.program, h.category), "", "ok", "")); }
        v.push(f("textenter", "catg_find", "Search for the Category", "Its name or part of it, then press Enter.", &d.search, "Destiny 2"));
        if d.looking { v.push(f("note", "", "Searching...", "", "", "")); }
        else {
            if !d.note.is_empty() { v.push(f("note", "", &d.note, "", "", "")); }
            let mut found = d.found.clone();
            if !d.category.is_empty() && !found.contains(&d.category) { found.insert(0, d.category.clone()); }
            if !found.is_empty() { v.push(choose("catg_category", "Category", "What your stream changes to when it opens.", &d.category, &found)); }
        }
        v.push(f("chips", "catg_place", "Where", "", place_of(cur, &d.place), "both=Twitch and Kick|twitch=Twitch|kick=Kick"));
        v.push(f("toggle", "catg_tell", "Tell Chat", "Says the new game in chat when your category changes.", if d.tell { "true" } else { "false" }, ""));
        let what = if have.is_some() { "Save the Change" } else { "Add Game" };
        v.push(f("buttons", "", "", "Open It in Actions saves it first, then opens it there, for anything more you'd like it to do.", "", &format!("category:add={what}|category:addopen=Open It in Actions|category:clear=Cancel")));
    }
    let list = games(actions);
    v.push(f("head", "", &format!("Your Games ({})", list.len()), "", "", ""));
    if list.is_empty() { v.push(f("note", "", "None yet. Add your first one above.", "", "", "")); }
    let sure = SURE.with(|s| s.get());
    for g in &list {
        let (what, program) = (if g.category.is_empty() { "No Category Yet" } else { &g.category }, if g.program.is_empty() { "a program" } else { &g.program });
        // (its words as they are now, in the key too, so a change to them alone is drawn)
        v.push(f("togglepage", &format!("catg_on_{}", g.at), &clean(what), &format!("When {program} opens, {}.", place_words(if g.place == "here" || g.place.is_empty() { "twitch" } else { &g.place })), if g.on { "true" } else { "false" },
            &format!("category:del:{}={}|category:open:{}=Open", g.at, if sure == Some(g.at) { "Remove It?" } else { "Remove" }, g.at)));
    }
    v.push(f("head", "", "Add a Game While You Play", "", "", ""));
    let key = crate::overlay::opt(cur).cat_key;
    v.push(crate::botpage::hotkey("catKey", "Add This Game Shortcut", "Optional. Click your game's window, or be in it, then press this. This page opens with that game picked. It can be keys, a controller's buttons, a MIDI pad or a side button on your mouse.", &key));
    v.push(f("note", "", "The Add This Game key on a Stream Deck and the Add This Game button on the Single Monitor overlay do the same.", "", "", ""));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_game_is_added_then_changed_as_one_action() {
        let mut l = vec![json!({ "name": "Hi", "trigger": { "type": "command", "command": "!hi" }, "steps": [] })];
        assert_eq!(set(&mut l, "C:\\Games\\Destiny2.exe", "Destiny 2", "both", true), (1, true));
        assert_eq!(games(&l), [Game { at: 1, program: "destiny2".into(), category: "Destiny 2".into(), place: "both".into(), on: true }]);
        assert_eq!((l[1]["name"].as_str(), l[1]["group"].as_str()), (Some("Category > Destiny 2"), Some(GROUP)));
        assert_eq!(l[1]["steps"][1]["text"], "Game Changed > Destiny 2");
        // the same program again: changed where it is, its name and what it says with it
        l[1]["on"] = json!(false);
        assert_eq!(set(&mut l, "destiny2", "Marathon", "kick", true), (1, false));
        assert_eq!(l.len(), 2);
        assert_eq!((l[1]["name"].as_str(), l[1]["on"].as_bool(), l[1]["steps"][0]["where"].as_str()), (Some("Category > Marathon"), Some(true), Some("kick")));
        assert_eq!((l[1]["steps"][1]["text"].as_str(), l[1]["steps"][1]["where"].as_str()), (Some("Game Changed > Marathon"), Some("kick")));
        // chat not told any more: our message goes, one of your own stays (the game's name in it changed)
        set(&mut l, "destiny2", "Marathon", "kick", false);
        assert_eq!(l[1]["steps"].as_array().unwrap().len(), 1);
        l[1]["steps"].as_array_mut().unwrap().push(json!({ "type": "say", "text": "Time for Marathon!" }));
        set(&mut l, "destiny2", "Hades II", "kick", false);
        assert_eq!(l[1]["steps"][1]["text"], "Time for Hades II!");
        // another program for the same game: a name of its own
        set(&mut l, "hades2demo", "Hades II", "both", false);
        assert_eq!(l[2]["name"], "Category > Hades II 2");
    }

    #[test]
    fn the_template_and_only_openings_are_games() {
        let t = crate::flows::templates().into_iter().find(|t| t.0 == GROUP).unwrap().1;
        assert_eq!(games(&[t.clone()])[0].category, "Your Game");
        let mut closing = t;
        closing["trigger"]["when"] = json!("stop");
        assert!(games(&[closing, json!({ "trigger": { "type": "process", "name": "x" }, "steps": [] }), json!(null)]).is_empty());
        assert!(find(&[], "").is_none());
    }

    #[test]
    fn a_title_becomes_what_to_search_for() {
        for (t, p, want) in [("ELDEN RING\u{2122}", "eldenring", "ELDEN RING"), ("Hades II - v1.0", "hades2", "Hades II"), ("Minecraft 1.21.4", "javaw", "Minecraft"), ("Rust (64-bit, D3D11)", "x", "Rust"), ("Destiny 2", "destiny2", "Destiny 2"),
            ("", "destiny2launcher", "destiny 2"), ("", "MarvelRivals-Win64-Shipping.exe", "marvelrivals"), ("", "launcher", "launcher")] { assert_eq!(guess(t, p), want, "{t} {p}"); }
        let l: Vec<String> = ["Elden Ring Nightreign", "Elden Ring"].map(String::from).to_vec();
        assert_eq!(pick(&l, "ELDEN RING").as_deref(), Some("Elden Ring"));
        assert_eq!(pick(&l, "Elden"), None);
        assert_eq!(pick(&l, "\u{2122}"), None);
    }

    #[test]
    fn it_goes_where_you_are_signed_in() {
        let of = |v: Value| v.as_object().unwrap().clone();
        assert_eq!(place_of(&of(json!({ "login": "a" })), ""), "twitch");
        assert_eq!(place_of(&of(json!({ "kickLogin": "a" })), ""), "kick");
        assert_eq!(place_of(&of(json!({ "login": "a", "kickLogin": "a" })), ""), "both");
        assert_eq!(place_of(&of(json!({ "login": "a" })), "both"), "both");
    }

    #[test]
    fn the_page_lists_them_and_asks_before_removing() {
        let mut l = Vec::new();
        set(&mut l, "destiny2", "Destiny 2", "both", true);
        let row = |l: &[Value]| page(&Map::new(), l, true).into_iter().find(|x| x.kind == "togglepage").unwrap();
        assert_eq!((row(&l).label.as_str(), row(&l).value.as_str()), ("Destiny 2", "true"));
        assert!(row(&l).extra.contains("=Remove|"));
        assert!(!sure(0));
        assert!(row(&l).extra.contains("=Remove It?|"));
        assert!(sure(0));
        // a game picked that's in the list: said, and the button changes it
        change(|d| { d.program = "destiny2".into(); d.category = "Destiny 2".into(); });
        let p = page(&Map::new(), &l, true);
        assert!(p.iter().any(|x| x.kind == "status" && x.label.contains("already")));
        assert!(p.iter().any(|x| x.extra.contains("=Save the Change|")));
        assert_eq!(p.iter().find(|x| x.key == "catg_category").unwrap().n, 0);
        change(|d| *d = Draft::default());
    }
}
