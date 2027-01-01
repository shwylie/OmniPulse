// The chatbot's own settings page (Settings > Streaming > OmniPulse Chatbot): what goes on it, worked out
// from the chatbot's settings (as saved, with the page's changes over them) and what the chatbot says is going
// on (asked every couple of seconds while the page is open). The first time it's a path of steps; after
// that its card, its services, what it does, and what it's done lately. See docs/ease-of-use-pass.md.

use serde_json::{json, Map, Value};

pub const BOT: &str = "chatbot";

/// OmniPulse's own apps, so you only sign in: their Client IDs (empty: not registered yet, so you make your own).
/// Kick's secret isn't here: the relay keeps it and finishes Kick's sign-ins (jam-server, /api/kick/*)
pub const TWITCH_ID: &str = "122hyd1hxg8qpi1nfzwc4oa85lolgd";
pub const KICK_ID: &str = "01M5NZG55J6HQ93XPKVQ8CHRY8";

/// Your own app wanted instead (or OmniPulse's not there yet)
fn own_app(cur: &Map<String, Value>, plat: &str) -> bool {
    let built = if plat == "kick" { KICK_ID } else { TWITCH_ID };
    built.is_empty() || on(cur, if plat == "kick" { "kickOwnApp" } else { "twitchOwnApp" }, false)
}

/// What a sign-in's given besides the page's values: OmniPulse's apps, and where to finish a Kick sign-in
pub fn sign_in_extras(vals: &mut Map<String, Value>, relay: &str) {
    // (Twitch's: its Authorize page, finished by the relay; your own public app: by device code, as before)
    if !own_app(vals, "twitch") { vals.insert("twitchClientId".into(), json!(TWITCH_ID)); vals.insert("twitchRelay".into(), json!(relay)); } else { vals.insert("twitchRelay".into(), json!("")); }
    if !own_app(vals, "kick") {
        vals.insert("kickClientId".into(), json!(KICK_ID));
        vals.insert("kickClientSecret".into(), json!(""));
        vals.insert("kickRelay".into(), json!(relay));
    } else {
        vals.insert("kickRelay".into(), json!(""));
    }
}

thread_local! {
    /// Tips and Donations' platforms clicked open
    pub static TIPS_OPEN: std::cell::RefCell<std::collections::HashSet<String>> = std::cell::RefCell::new(std::collections::HashSet::new());
    /// The webcam overlay's editor: the part picked (its id), "" for none
    pub static CAM_SEL: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
    /// Auto-Ban's term whose own reason is open to type (its place in the list), -1 for none
    pub static AB_OPEN: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
    /// The Hype Train's sheet: the special train being tried, for its preview (its kind, shared, a record). Not
    /// kept: a plain Try It, or opening a sheet, clears it
    pub static HYPE_TRY: std::cell::RefCell<(String, bool, bool)> = const { std::cell::RefCell::new((String::new(), false, false)) };
    /// Quotes' list: what it's narrowed to (a number, or words in it) and the page of it shown. Not kept
    pub static QUOTE_VIEW: std::cell::RefCell<(String, usize)> = const { std::cell::RefCell::new((String::new(), 0)) };
}

/// Quotes, each with its number (as the chatbot's quotesAll has them: its own number, kept with it; one kept
/// before numbers were, its place in the list; one whose place is taken, the next after the highest)
pub fn quotes_of(cur: &Map<String, Value>) -> Vec<Value> {
    let raw = match cur.get("quotes") { Some(Value::Array(a)) => a.clone(), Some(Value::String(t)) => serde_json::from_str::<Vec<Value>>(t).unwrap_or_default(), _ => Vec::new() };
    let mut list: Vec<Value> = raw.into_iter().filter(|q| q.is_object() && q["text"].as_str().is_some_and(|t| !t.trim().is_empty())).collect();
    let mut used = std::collections::BTreeSet::new();
    let mut ns = vec![0u64; list.len()];
    for (i, q) in list.iter().enumerate() {
        let n = q["n"].as_f64().or_else(|| q["n"].as_str().and_then(|x| x.trim().parse().ok())).map(f64::floor).filter(|n| *n > 0.0).map(|n| n as u64).unwrap_or(0);
        if n > 0 && used.insert(n) { ns[i] = n; }
    }
    for i in 0..list.len() {
        if ns[i] > 0 { continue; }
        let mut n = i as u64 + 1;
        if used.contains(&n) { n = used.iter().max().copied().unwrap_or(0) + 1; }
        used.insert(n);
        ns[i] = n;
    }
    for (q, n) in list.iter_mut().zip(ns) { q["n"] = json!(n); }
    list
}

/// A quote's media, said: "GIF: party.gif", "Sound, 0:04", "Video, 0:12"
pub fn quote_media_said(m: &Value) -> String {
    let secs = m["secs"].as_f64().unwrap_or(0.0).round() as u64;
    let len = if secs > 0 { format!(", {}:{:02}", secs / 60, secs % 60) } else { String::new() };
    let name = m["name"].as_str().filter(|x| !x.is_empty()).map(|x| format!(": {x}")).unwrap_or_default();
    match m["kind"].as_str().unwrap_or("") { "audio" => format!("Sound{len}{name}"), "video" => format!("Video{len}{name}"), "pic" => format!("GIF or picture{name}"), _ => String::new() }
}

#[cfg(test)]
mod quote_tests {
    #[test]
    fn whats_next_from_own_settings() {
        let mut cur = Map::new();
        let st = serde_json::json!({});
        let ids: Vec<_> = super::next_up(&cur, &st, 0).iter().map(|x| x.0).collect();
        assert_eq!(ids, ["command", "autoban", "points"]);
        // (a playlist to keep requests in: offered once there is one)
        assert!(super::next_up(&cur, &st, 2).iter().any(|x| x.0 == "reqpl"));
        // (hidden for good: the next one takes its place)
        cur.insert("nextHidden".into(), serde_json::json!("command|autoban"));
        let ids: Vec<_> = super::next_up(&cur, &st, 0).iter().map(|x| x.0).collect();
        assert_eq!(ids, ["points", "games"]);
    }

    use super::*;
    #[test]
    fn quotes_keep_their_numbers_as_the_chatbot_gives_them() {
        let of = |v: Value| quotes_of(v.as_object().unwrap()).iter().map(|q| q["n"].as_u64().unwrap()).collect::<Vec<_>>();
        assert_eq!(of(json!({ "quotes": [{ "text": "one" }, { "text": "two", "n": 7 }, { "text": "  " }, { "text": "three", "n": 7 }] })), [1, 7, 3]);
        assert_eq!(of(json!({ "quotes": [{ "text": "one", "n": 2 }, { "text": "two" }] })), [2, 3]);
        assert_eq!(of(json!({ "quotes": "[{\"text\":\"a\",\"n\":\"5\"}]" })), [5]);
        assert_eq!(of(json!({})), Vec::<u64>::new());
        assert_eq!(quote_media_said(&json!({ "kind": "audio", "secs": 4.2 })), "Sound, 0:04");
        assert_eq!(quote_media_said(&json!({ "kind": "pic", "name": "party.gif" })), "GIF or picture: party.gif");
    }
}

/// The webcam overlay's setup, step by step

/// A setting that changes only how widgets look or behave: taken by the running Suite as it's saved, no
/// restart. Anything to do with an account, a connection, a sign-in, commands or actions isn't
pub fn live_key(k: &str) -> bool {
    const LIVE: [&str; 32] = ["ov", "cat", "quote", "scene", "look", "games", "qa", "goal", "timer", "suite", "panel", "cam", "hud", "rain", "wheel", "hype", "skip", "sponsor", "gif", "tune", "leader", "latest", "raid", "theme", "ab", "train", "widgetsOff", "social", "fun", "voteskip", "credits", "vis"];
    const NEVER: [&str; 12] = ["token", "login", "client", "secret", "relay", "refresh", "kick", "userid", "channel", "botname", "obs", "url"];
    // (the Scene Creator's OBS layouts: read when one's applied, the connection to OBS left alone)
    let low = k.to_lowercase();
    LIVE.iter().any(|p| k.starts_with(p)) && !NEVER.iter().any(|n| low.contains(n))
}

#[cfg(test)]
mod live_tests {
    #[test]
    fn auto_ban_terms_are_added_taken_away_and_given_reasons() {
        use super::*;
        let kept = ab_term_add("", "buy free views").unwrap();
        let kept = ab_term_add(&kept, "stream.ai | Cheap Followers").unwrap();
        assert_eq!(ab_terms(&kept), ["buy free views", "stream.ai", "Cheap Followers"]);
        assert!(ab_term_add(&kept, "STREAM.AI").is_err(), "there already, whatever its capitals");
        assert!(ab_term_add(&kept, "a.").is_err(), "too short to ever be looked for");
        assert!(ab_term_add(&kept, "  ").is_err());
        // (a reason of its own for one, kept by the term; emptied, the usual one again)
        let own = ab_reason_set(&kept, "", 1, " Bot seller ");
        assert_eq!(ab_reasons(&own).get("stream.ai").map(String::as_str), Some("Bot seller"));
        assert_eq!(ab_reason_set(&kept, &own, 1, ""), "");
        // (taken away: its reason goes with it, the others keep theirs)
        let own = ab_reason_set(&kept, &own, 2, "Follower seller");
        let (kept, own) = ab_term_del(&kept, &own, 1);
        assert_eq!(ab_terms(&kept), ["buy free views", "Cheap Followers"]);
        assert_eq!(ab_reasons(&own).len(), 1);
        assert_eq!(ab_reasons(&own).get("cheap followers").map(String::as_str), Some("Follower seller"));
    }

    #[test]
    fn a_points_game_switched_on_makes_its_own_action_and_keeps_it_when_off() {
        use super::*;
        let mut actions: Vec<Value> = vec![json!({ "name": "Slots", "on": true, "trigger": { "type": "command", "command": "!hello" }, "steps": [{ "type": "say", "text": "hi" }] })];
        assert!(pgames_on(&actions).is_empty());
        // (switched on: its action made, in the Games group, with a name that's free)
        pgame_switch(&mut actions, "slots", true);
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[1]["name"], "Slots 2");
        assert_eq!(actions[1]["group"], "Games");
        assert_eq!(actions[1]["trigger"]["command"], "!slots");
        assert_eq!(pgames_on(&actions), vec!["Slots"]);
        // (its command and a number set from the page; words in a number's place, or an empty command, change nothing)
        pgame_set(&mut actions, "slots", "command", " !spin ");
        pgame_set(&mut actions, "slots", "three", "25");
        pgame_set(&mut actions, "slots", "two", "lots");
        pgame_set(&mut actions, "slots", "command", "  ");
        assert_eq!(actions[1]["trigger"]["command"], "!spin");
        assert_eq!(actions[1]["steps"][0]["three"], 25.0);
        assert_eq!(actions[1]["steps"][0]["two"], 2.0);
        // (switched off: kept, off, as it was set; on again: the same one, not another)
        pgame_switch(&mut actions, "slots", false);
        assert_eq!(actions.len(), 2);
        assert!(pgames_on(&actions).is_empty());
        pgame_switch(&mut actions, "slots", true);
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[1]["trigger"]["command"], "!spin");
        // (each of the five has a template of its own to be made from)
        for (kind, name, _) in PGAMES { let mut a = Vec::new(); pgame_switch(&mut a, kind, true); assert_eq!(a.len(), 1, "{name}"); assert_eq!(pgames_on(&a), vec![*name]); }
        // (set up before it's ever switched on: its action made, still off; on later, that same one)
        let mut a = Vec::new();
        pgame_set(&mut a, "duel", "command", "!fight");
        assert_eq!(a.len(), 1);
        assert_eq!(a[0]["on"], false);
        assert!(pgames_on(&a).is_empty());
        pgame_switch(&mut a, "duel", true);
        assert_eq!(a.len(), 1);
        assert_eq!(a[0]["trigger"]["command"], "!fight");
    }
    #[test]
    fn quick_answers_start_with_two_and_are_added_changed_and_taken_away() {
        use super::*;
        // (nothing kept: the two it starts with)
        assert_eq!(qa_list("").len(), 2);
        assert!(qa_list("")[0].1.contains("!sr"));
        // (one added, filled in, another refused while it's empty, then taken away)
        let kept = qa_add("").unwrap();
        assert_eq!(qa_list(&kept).len(), 3);
        assert!(qa_add(&kept).is_err());
        let kept = qa_set(&kept, 2, "ask", "discord, server link");
        let kept = qa_set(&kept, 2, "say", "Join us: discord.gg/example");
        assert_eq!(qa_list(&kept)[2], ("discord, server link".to_string(), "Join us: discord.gg/example".to_string()));
        assert!(qa_add(&kept).is_ok());
        let kept = qa_del(&kept, 0);
        assert_eq!(qa_list(&kept).len(), 2);
        assert_eq!(qa_list(&kept)[1].0, "discord, server link");
        // (all taken away: none, not the starting two again)
        let none = qa_del(&qa_del(&kept, 0), 0);
        assert_eq!(none, "[]");
        assert!(qa_list(&none).is_empty());
        // (an answer's kept to 200 characters)
        assert_eq!(qa_list(&qa_set(&kept, 0, "say", &"x".repeat(500)))[0].1.len(), 200);
        // (each answer's own "post it in chat too": till it's chosen, as the old switch for all of them was;
        // switched over, it's its own, and typing in it or taking another away keeps it)
        assert_eq!((qa_chats("", false), qa_chats("", true)), (vec![false, false], vec![true, true]));
        let one = qa_chat("", 1, false);
        assert_eq!((qa_chats(&one, false), qa_chats(&one, true)), (vec![false, true], vec![true, true]));
        assert_eq!(qa_chats(&qa_set(&one, 1, "say", "This is {song}!"), false), vec![false, true]);
        assert_eq!(qa_chats(&qa_del(&one, 0), false), vec![true]);
        assert_eq!(qa_chats(&qa_chat(&one, 1, false), true), vec![true, false]);
        assert_eq!(qa_chats(&qa_add(&one).unwrap(), true), vec![true, true, false]);
    }
    #[test]
    fn auto_ban_leaves_vips_and_subscribers_alone_each_by_its_own_switch() {
        use super::ab_spare_set as set;
        assert_eq!(set("mods", "vips", true), "vips");
        assert_eq!(set("vips", "subs", true), "vips,subs");
        assert_eq!(set("vips,subs", "vips", false), "subs");
        assert_eq!(set("subs", "subs", false), "mods");
        assert_eq!(set("", "subs", false), "mods");
    }

    #[test]
    fn looks_are_live_and_accounts_restart() {
        for k in ["goalStyle", "suiteTheme", "panelTheme", "camBorder", "rainDir", "wheelColors", "hypeShow", "timerLabel", "widgetsOff"] { assert!(super::live_key(k), "{k}"); }
        for k in ["twitchToken", "kickToken", "botLogin", "kofiToken", "streamlabsToken", "commands", "actions", "obsOn", "kofiUrl"] { assert!(!super::live_key(k), "{k}"); }
    }
}

/// One line of a sheet or a step, as the page draws it (BotField)
#[derive(Clone)]
pub struct Field { pub key: String, pub kind: &'static str, pub label: String, pub note: String, pub value: String, pub extra: String, pub n: i32, pub cols: Vec<String>, pub sub: bool,
    /// buttons in the same card, under it ("act=Name|act=Name"), and what they do
    pub more: String, pub more_note: String }

pub fn f(kind: &'static str, key: &str, label: &str, note: &str, value: &str, extra: &str) -> Field {
    Field { key: key.into(), kind, label: label.into(), note: note.into(), value: value.into(), extra: extra.into(), n: 0, cols: Vec::new(), sub: false, more: String::new(), more_note: String::new() }
}

/// A setting with buttons of its own, in its card, under it
fn with(mut x: Field, note: &str, buttons: &str) -> Field { x.more = buttons.into(); x.more_note = note.into(); x }

/// Chat Games' rules for the Up Next screen, each game's own until you change them (as the chatbot's CG_RULES)
pub const GAME_RULES: [(&str, &str, &str); 15] = [
    ("unscramble", "Unscramble", "The letters of a word, mixed up. Type the word in chat. The first right answer wins. Halfway through, you get its first letter."),
    ("letters", "Longest Word", "Nine letters. Type the longest real word you can make from them, using each letter once. The longest word when time runs out wins."),
    ("missing", "Missing Letters", "A hidden word. Type one letter at a time, or the whole word. Six wrong letters and it's over."),
    ("vowels", "Missing Vowels", "A word with its vowels taken out. Type the whole word. Halfway through, one vowel comes back."),
    ("type", "Typing Race", "Words appear on screen. Type them exactly. The first to get them right wins."),
    ("numbers", "Numbers Game", "Six numbers and a target. Type a sum that makes the target, like (100 + 4) x 7 - 3, using each number once at most. Closest wins."),
    ("maths", "Quick Maths", "A sum on screen. Type the answer. The fastest right answer wins."),
    ("next", "What Comes Next", "Five numbers that follow a rule. Type the sixth."),
    ("hilo", "Higher or Lower", "A hidden number from 1 to 100. Guess it. Each guess shows everyone whether it's higher or lower."),
    ("count", "Quick Count", "Shapes on screen. Count the kind asked for. One guess each."),
    ("trivia", "Trivia", "A question and four answers. Type A, B, C or D. One guess each. Halfway through, two wrong answers go."),
    ("pinball", "Chat Pinball", "Every message flips a flipper, left or right. Type !nudge to shake the table, but not too often. Everyone who plays shares the score."),
    ("rally", "Bumper Rally", "Type the join command on screen to race. When the boost window opens, type the boost command. First over the line wins."),
    ("plunge", "Plunge It!", "Chat is the plunger. Every 5 seconds it plunges, as hard as chat is busy. The screen says how hard the next plunge should be: GENTLE (only a few messages), STEADY (chat like normal) or HARD (spam it). Too hard when it wants gentle and it splashes. Three splashes floods it. Clear the clog in time and everyone who plunged wins."),
    ("pancake", "Pancake Tower", "Type join to play. Players take turns: a pancake swings over the stack on a pan, and you type drop to let it go. The pan swings wider the taller the stack gets, and luck decides how each one lands. Subs pour syrup on it: sticky pancakes slide less and hold on longer. Whoever tumbles the tower gets nothing, and everyone else shares the winnings."),
];

/// A game's own page (Suite > Games > its name): its switch, and everything that's its alone. What's shared by
/// all of them (the look, the full screen, rounds and prizes) stays on the Games page
fn game_sheet(id: &str, cur: &Map<String, Value>) -> (String, Vec<Field>) {
    let yes = |k: &str| if on(cur, k, true) { "true" } else { "false" };
    let mut v = Vec::new();
    // (a game on points: its switch, its command and its amounts; the rest in its action)
    if let Some(kind) = id.strip_prefix("pg_") {
        let Some((kind, name, note)) = PGAMES.iter().find(|g| g.0 == kind).copied() else { return ("Games".into(), v) };
        let actions = pgames_actions();
        let at = pgame_at(&actions, kind);
        let live = at.is_some_and(|i| actions[i]["on"].as_bool() != Some(false));
        v.push(f("toggle", &format!("pg_{kind}"), name, &format!("{note} It runs as an action of its own, with its command. You can set it up before you switch it on."), if live { "true" } else { "false" }, ""));
        if !on(cur, "pointsOn", false) { v.push(f("status", "", "It needs Points and Ranks switched on (Suite > Points and Ranks).", "", "warn", "")); }
        // (set whether it's on or off: with no action yet, its template's own, and a change makes the action,
        // switched off)
        let action = at.map(|i| actions[i].clone()).or_else(|| pgame_template(kind)).unwrap_or(Value::Null);
        v.push(f("text", &format!("pgc_{kind}"), "Command", "", action["trigger"]["command"].as_str().unwrap_or(""), ""));
        let step = action["steps"].as_array().and_then(|st| st.iter().find(|x| x["type"] == *kind)).cloned().unwrap_or(Value::Null);
        for fl in crate::flows::kind_of(crate::flows::STEPS, kind).map(|k| k.fields).unwrap_or(&[]).iter().filter(|fl| fl.kind == "number") {
            let val = match &step[fl.key] {
                Value::Number(x) => num_text(x),
                Value::String(x) => x.clone(),
                _ => String::new(),
            };
            v.push(f("number", &format!("pgf_{kind}_{}", fl.key), fl.label, fl.note, &val, fl.default));
        }
        let _ = live;
        v.push(f("link", "", "Open Actions", "Its messages, cooldown and who can use it are in its action.", "", "actions"));
        return (name.into(), v);
    }
    let name = GAME_RULES.iter().find(|g| g.0 == id).map(|g| g.1).unwrap_or("Games");
    match id {
        "unscramble" => {
            v.push(f("toggle", "gamesUnscramble", "Unscramble", "A word with its letters mixed up. Halfway through, its first letter is given.", yes("gamesUnscramble"), "call:suiteTest:gamesunscramble=Try"));
            game_words(&mut v, cur, "unscramble", "Unscramble");
        v.push(f("text", "gamesWords", "Your Own Words", "Added to the words it has: your in-jokes, the games you play. Commas between, letters only, 4 to 12 long.", s(cur, "gamesWords"), "speedrun, checkpoint"));
        }
        "letters" => {
            v.push(f("toggle", "gamesLetters", "Longest Word", "Nine letters. The longest real word made from them wins. Words are checked with a free online dictionary: only the word is sent, never who typed it.", yes("gamesLetters"), "call:suiteTest:gamesletters=Try"));
            game_words(&mut v, cur, "letters", "Longest Word");
        }
        "missing" => {
            v.push(f("toggle", "gamesMissing", "Missing Letters", "A hidden word. Chat finds it a letter at a time, with six misses to spare.", yes("gamesMissing"), "call:suiteTest:gamesmissing=Try"));
            game_words(&mut v, cur, "missing", "Missing Letters");
        }
        "vowels" => {
            v.push(f("toggle", "gamesVowels", "Missing Vowels", "A word with its vowels taken out. Halfway through, one is put back.", yes("gamesVowels"), "call:suiteTest:gamesvowels=Try"));
            game_words(&mut v, cur, "vowels", "Missing Vowels");
        }
        "type" => {
            v.push(f("toggle", "gamesType", "Typing Race", "Three words to type exactly. They're only on stream, never in chat.", yes("gamesType"), "call:suiteTest:gamestype=Try"));
            game_words(&mut v, cur, "type", "Typing Race");
        }
        "numbers" => {
            v.push(f("toggle", "gamesNumbers", "Numbers Game", "Six numbers and a target. Chat types a sum like (100 + 4) x 7 - 3, using each number once at most.", yes("gamesNumbers"), "call:suiteTest:gamesnumbers=Try"));
            game_words(&mut v, cur, "numbers", "Numbers Game");
        }
        "maths" => {
            v.push(f("toggle", "gamesMaths", "Quick Maths", "A sum to work out.", yes("gamesMaths"), "call:suiteTest:gamesmaths=Try"));
            game_words(&mut v, cur, "maths", "Quick Maths");
        }
        "next" => {
            v.push(f("toggle", "gamesNext", "What Comes Next", "Five numbers that follow a rule. Chat types the sixth.", yes("gamesNext"), "call:suiteTest:gamesnext=Try"));
            game_words(&mut v, cur, "next", "What Comes Next");
        v.push(f("chips", "gamesNextLevel", "How Hard", "Easy: one plain rule, like add 3 each time. Hard: two rules at once, cubes, primes and the like. Mixed: some of each.", match s(cur, "gamesNextLevel") { "easy" => "easy", "mixed" => "mixed", _ => "hard" }, "easy=Easy|mixed=Mixed|hard=Hard"));
        }
        "hilo" => {
            v.push(f("toggle", "gamesHilo", "Higher or Lower", "A hidden number from 1 to 100. Each guess narrows where it can be.", yes("gamesHilo"), "call:suiteTest:gameshilo=Try"));
            game_words(&mut v, cur, "hilo", "Higher or Lower");
        }
        "count" => {
            v.push(f("toggle", "gamesCount", "Quick Count", "Circles, squares and triangles. Chat counts one kind. One guess each.", yes("gamesCount"), "call:suiteTest:gamescount=Try"));
            game_words(&mut v, cur, "count", "Quick Count");
        }
        "trivia" => {
            v.push(f("toggle", "gamesTrivia", "Trivia", "A question and four answers on stream, from the Open Trivia Database. One guess each. Halfway through, two wrong answers go. It needs the internet.", yes("gamesTrivia"), "call:suiteTest:gamestrivia=Try"));
            game_words(&mut v, cur, "trivia", "Trivia");
        v.push(f("chips", "gamesTriviaLevel", "Trivia Questions", "How hard they are.", match s(cur, "gamesTriviaLevel") { "easy" => "easy", "medium" => "medium", "hard" => "hard", _ => "any" }, "any=Any|easy=Easy|medium=Medium|hard=Hard"));
        }
        "plunge" => {
            v.push(f("toggle", "gamesPlunge", "Plunge It!", "Chat is the plunger: every 5 seconds it plunges, as hard as chat is busy. The screen asks for gentle, steady or hard. Clear the clog before it floods. A game takes up to 3 minutes.", if on(cur, "gamesPlunge", false) { "true" } else { "false" }, "call:suiteTest:gamesplunge=Try"));
            game_words(&mut v, cur, "plunge", "Plunge It!");
        v.push(f("chips", "gamesPlungeClog", "The Clog", "What's stuck. Each one is harder than the last. The Ancient Evil fights back.", match s(cur, "gamesPlungeClog") { "hair" => "hair", "toy" => "toy", "evil" => "evil", _ => "random" }, "random=Any|hair=The Hairball|toy=The Mystery Toy|evil=The Ancient Evil"));
        }
        "pancake" => {
            v.push(f("toggle", "gamesPancake", "Pancake Tower", "Viewers type join to play, then take turns dropping pancakes onto the stack. Whoever tumbles it gets nothing, and everyone else shares the winnings. A game takes up to 6 minutes.", if on(cur, "gamesPancake", false) { "true" } else { "false" }, "call:suiteTest:gamespancake=Try"));
            game_words(&mut v, cur, "pancake", "Pancake Tower");
        v.push(f("toggle", "gamesPancakeSyrup", "Syrup From Subs", "A sub pours syrup over the top of the stack. Gifted subs pour once each. Sticky pancakes slide less and can hang further over an edge, so the stack stands longer.", if on(cur, "gamesPancakeSyrup", true) { "true" } else { "false" }, ""));
        }
        _ => {}
    }
    // (its preview, on the right: made-up rounds of it on the full screen, as the page has it now)
    if !v.is_empty() { v.insert(0, f("gameprev", "", name, "Made-up chat playing it on the full screen, with your title and rules. It changes as you change them.", id, "")); }
    (name.into(), v)
}

/// A Chat Game's title and rules, on its own page: the game's own until changed; emptied, the game's own again
fn game_words(v: &mut Vec<Field>, cur: &serde_json::Map<String, Value>, kind: &str, name: &str) {
    let own = GAME_RULES.iter().find(|g| g.0 == kind).map(|g| g.2).unwrap_or("");
    let tkey = format!("gamesTitle_{kind}");
    v.push(f("text", &tkey, "Title", "At the top of the full screen while it's on, and on the card, the wheel and the Up Next screen.", s(cur, &tkey), name));
    let key = format!("gamesRules_{kind}");
    let val = if cur.get(&key).is_some() { s(cur, &key).to_string() } else { own.to_string() };
    v.push(f("text", &key, "Rules", "On the Up Next screen. Leave it empty for the game's own.", &val, own));
}

/// A widget's address in OBS, copied with its icon (the widget server's port, as set)
fn addr(path: &str, note: &str) -> Field {
    let port = crate::SHARED.with(|s| s.borrow().as_ref().and_then(|sh| sh.try_borrow().ok().map(|a| a.web.prefs["widgetPort"].as_u64().unwrap_or(7878)))).unwrap_or(7878);
    // (the raid's clip plays only from localhost: Twitch's player checks where it's opened)
    let host = if path == "/raid" { "localhost" } else { "127.0.0.1" };
    f("addr", "", "Address", note, &format!("http://{host}:{port}{path}"), "")
}

/// What's set: the settings as saved, with the page's own changes (what differs from when it opened) over them
pub fn current(saved: &Map<String, Value>, edit: &Map<String, Value>, orig: &Map<String, Value>) -> Map<String, Value> {
    let mut cur = saved.clone();
    for (k, v) in edit { if orig.get(k) != Some(v) { cur.insert(k.clone(), v.clone()); } }
    cur
}

fn s<'a>(cur: &'a Map<String, Value>, k: &str) -> &'a str { cur.get(k).and_then(|v| v.as_str()).unwrap_or("").trim() }
fn on(cur: &Map<String, Value>, k: &str, dflt: bool) -> bool { match cur.get(k) { Some(Value::Bool(b)) => *b, Some(Value::String(x)) => x == "true", _ => dflt } }
fn n(cur: &Map<String, Value>, k: &str) -> String { cur.get(k).map(|v| match v { Value::String(x) => x.clone(), Value::Null => String::new(), Value::Number(x) => num_text(x), x => x.to_string() }).unwrap_or_default() }
/// A number as it reads in a box: a whole one without its ".0" (16, not 16.0)
fn num_text(x: &serde_json::Number) -> String {
    match x.as_f64() { Some(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", n as i64), _ => x.to_string() }
}

fn skipped(cur: &Map<String, Value>) -> Vec<String> {
    cur.get("setupSkip").and_then(|v| v.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// A service's (or a feature's) sheet: its title, and its lines
/// The Suite's widgets' theme, as it's set now (one for all of them)
fn theme_of(cur: &Map<String, Value>) -> String { if s(cur, "suiteTheme").is_empty() { "dark".into() } else { s(cur, "suiteTheme").to_string() } }

/// The wheel's prizes as the widget has them (up to 16; "x2" on the end of one, twice as likely), each with
/// where its slice starts, in degrees from the top, as big as its chance
pub fn wheel_slices(list: &str) -> Vec<(String, f32)> {
    let list = if list.trim().is_empty() { "A shoutout | 100 points | Pick the next song | Nothing! | Hydrate" } else { list };
    let items: Vec<(String, u32)> = list.split('|').map(str::trim).filter(|p| !p.is_empty()).take(16).map(|p| {
        let w = p.rsplit_once([' ', '\t']).and_then(|(name, end)| end.strip_prefix(['x', 'X', '\u{d7}']).and_then(|k| k.parse::<u32>().ok()).filter(|k| (1..=99).contains(k)).map(|k| (name.trim().to_string(), k.min(20))));
        w.unwrap_or((p.to_string(), 1))
    }).collect();
    let total = items.iter().map(|x| x.1).sum::<u32>().max(1) as f32;
    let mut at = 0.0;
    items.into_iter().map(|(name, w)| { let start = at; at += w as f32 / total * 360.0; (name, start) }).collect()
}

/// A label in Title Case, as the whole app has them: each word's first letter a capital, but the short joining
/// words ("a", "of", "to" and the like) unless first or last, or after a colon. A word already with a capital or
/// a digit in it is left as it is; a full sentence (ending in . or ?) is left alone
pub fn title_case(label: &str) -> String {
    const SMALL: [&str; 17] = ["a", "an", "the", "and", "but", "or", "nor", "for", "so", "as", "at", "by", "in", "of", "on", "per", "to"];
    if label.ends_with('.') || label.ends_with('?') { return label.to_string(); }
    let words: Vec<&str> = label.split(' ').collect();
    let last = words.len().saturating_sub(1);
    let mut after_colon = false;
    // (words in curly quotes are someone's own, like a scene's words: left as they were typed)
    let mut quoted = false;
    words.iter().enumerate().map(|(i, w)| {
        if w.starts_with('\u{201c}') { quoted = true; }
        if quoted { if w.ends_with('\u{201d}') { quoted = false; } return w.to_string(); }
        let start = i == 0 || i == last || after_colon;
        after_colon = w.ends_with(':');
        let bare = w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
        if w.chars().any(|c| c.is_uppercase() || c.is_ascii_digit()) || (!start && SMALL.contains(&bare.as_str())) { return w.to_string(); }
        let mut out = String::with_capacity(w.len());
        let mut done = false;
        for c in w.chars() { if !done && c.is_alphabetic() { out.extend(c.to_uppercase()); done = true; } else { out.push(c); } }
        out
    }).collect::<Vec<_>>().join(" ")
}

/// Every page of the Suite, for Settings' search
/// Action History: the chatbot's last runs, newest first (main.rs puts them here from its status)
pub static HISTORY: std::sync::Mutex<Vec<Value>> = std::sync::Mutex::new(Vec::new());

pub const SHEETS: [&str; 48] = ["overlay", "history", "twitch", "kick", "shared", "look", "tiktok", "lights", "obs", "youtube", "meld", "slobs", "vts", "wavelink", "streamlabs", "software", "scene", "sponsors", "panels", "cam", "tips", "kofi", "throne", "fourthwall", "streamelements", "requests", "category", "smart", "goals", "timer", "latest", "raid", "moderation", "hype", "games", "quotes", "answers", "voteskip", "wheel", "leaderboard", "tune", "emoterain", "import", "points", "credits", "vis", "cat", "alerts"];

/// A shortcut, picked by pressing it: keys, a controller's buttons, a MIDI pad or a side button of the mouse
pub fn hotkey(key: &str, label: &str, note: &str, now: &str) -> Field {
    use crate::overlay as ov;
    let picking = ov::picking(key);
    f("hotkey", key, label, note, &if picking { "Press a key, a button or a pad...".to_string() } else if now.is_empty() { "None".into() } else { ov::key_words(now) },
        &format!("ovkey:pick:{key}={}{}", if picking { "Waiting" } else { "Press a Key" }, if now.is_empty() { String::new() } else { format!("|ovkey:clear:{key}=Clear") }))
}

/// Settings > App & Look > Single Monitor (WIP): the overlay for people with one screen
fn overlay_page(cur: &Map<String, Value>, running: bool, acts: &[Value]) -> Vec<Field> {
    use crate::overlay as ov;
    let o = ov::opt(cur);
    let clean = |x: &str| x.replace(['|', '='], " ");
    let mut v = Vec::new();
    v.push(f("head", "", "Opening and Closing", "", "", ""));
    v.push(f("buttons", "", "", "Opens the overlay now, so you can see how it looks. Press Esc to close it.", "", "ovkey:show=Open the Overlay"));
    v.push(f("chips", "ovStyle", "Overlay Style", "Side Panel slides in at the side, with your game still in view. Cards lays everything out over the whole screen.", if o.cards { "cards" } else { "panel" }, "panel=Side Panel|cards=Cards"));
    if !o.cards { v.push(f("chips", "ovDim", "Dim Your Screen Behind It", "Darkens your game while the overlay is open, so the overlay stands out. It doesn't slow your game down.", match o.dim { 0 => "none", 70 => "light", 165 => "dark", _ => "normal" }, "none=Off|light=A Little|normal=Normal|dark=Dark")); }
    v.push(hotkey("ovKeyOpen", "Open and Close Shortcut", "Opens and closes the overlay from anywhere. Click Press a Key, then press the one you'd like: keys on your keyboard or a macro pad, a controller's buttons, a MIDI pad or a side button on your mouse.", &o.open_key));
    v.push(hotkey("ovKeyWide", "Whole App Shortcut", "Opens all of OmniPulse over your game, with your stream buttons beside it. The overlay also has a button for this.", &o.wide_key));
    v.push(f("toggle", "ovEdge", "Open From the Edge of the Screen", "Hold your mouse against the side of your main screen and the overlay slides in. Move away and it closes. In games that hide the mouse, or with another screen on that side, use the shortcut.", if o.edge { "true" } else { "false" }, ""));
    v.push(f("chips", "ovSide", "Which Side", "", if o.left { "left" } else { "right" }, "right=Right|left=Left"));
    if o.edge {
        v.push(f("chips", "ovHold", "How Long to Hold", "", match o.hold { 150 => "quick", 900 => "slow", _ => "normal" }, "quick=A Moment|normal=Half a Second|slow=A Second"));
        v.push(f("text", "ovNotIn", "Leave the Edge Alone In", "Games where you push the mouse to the side, by the name Task Manager shows. Put a comma between them. The shortcut still works in them.", s(cur, "ovNotIn"), "ageofempires, chess"));
    }
    v.push(f("head", "", "On the Overlay", "", "", ""));
    v.push(f("note", "", "Pick what the overlay shows. Pinned parts also stay on your screen after you close the overlay. You can change this on the overlay too: click +, or Pin beside a part's name.", "", "", ""));
    if !running { v.push(f("note", "", "Chat, alerts, stream buttons and your stream's time come from the Stream Suite. Turn it on (Streaming > Suite) to add them.", "", "", "")); }
    for (id, name) in ov::PINS.iter().filter(|p| (running || !ov::needs_suite(p.0)) && ov::offered(&o, p.0)) {
        let now = if !o.has(id) { "off" } else if o.pins.iter().any(|x| x == id) { "pin" } else { "on" };
        v.push(f("chips", &format!("ovPart_{id}"), name, ov::about(id), now, "off=Off|on=While Open|pin=Pinned"));
        if *id == "lyrics" && o.has(id) {
            let l = |x: &[(&str, &str)]| x.iter().map(|(k, n)| format!("{k}={n}")).collect::<Vec<_>>().join("|");
            v.push(f("chips", "ovLyrSize", "Lyrics Size", "You can also change all of this on the overlay: click Style beside the lyrics.", o.lyr.size, &l(&ov::LYR_SIZES.map(|x| (x.0, x.1)))));
            v.push(f("chips", "ovLyrLines", "Lyrics Lines", "", &o.lyr.lines.to_string(), "1=This Line|2=This and Next|3=Last, This and Next"));
            v.push(f("chips", "ovLyrInk", "Lyrics Colour", "", &o.lyr.ink, &l(&ov::LYR_INKS.map(|x| (x.0, x.1)))));
            v.push(f("chips", "ovLyrAlign", "Lyrics Alignment", "", if o.lyr.left { "left" } else { "center" }, "left=Left|center=Centre"));
            v.push(f("chips", "ovLyrBack", "Lyrics Background", "Words Only shows just the words over your game, once the overlay is closed and the lyrics are pinned.", if o.lyr.card { "card" } else { "none" }, "card=Card|none=Words Only"));
        }
        if *id == "window" && o.has(id) {
            v.push(f("note", "", "Your window moves onto the overlay while it's open, so you can click and type in it. It goes back where it was when you close the overlay. Windows can't hide another program's window from recordings, so your viewers can see it if you capture your whole screen.", "", "", ""));
        }
        if *id == "web" && o.has(id) {
            v.push(f("text", "ovWeb", "Web Page Address", "The page to show. You can also type it on the overlay itself. To sign in to a site, open the overlay and sign in there.", s(cur, "ovWeb"), "twitch.tv/popout/yourname/chat"));
            v.push(f("slide", "ovWebSee", "How See-Through the Web Page Is", "Both while the overlay is open and once it's closed.", &o.web_see.to_string(), "0|90|%"));
            v.push(f("chips", "ovWebSize", "Web Page Size", "With the Cards style, it takes the room under your stream buttons instead.", match o.web_size.0 { 380 => "small", 780 => "large", _ => "medium" }, "small=Small|medium=Medium|large=Large"));
        }
    }
    v.push(f("slide", "ovPinSee", "How See-Through Pinned Parts Are", "Only while the overlay is closed. While it's open, they're solid. The web page has its own slider.", &o.see.to_string(), "0|80|%"));
    v.push(f("chips", "ovPinWhen", "When Pinned Parts Show", "Clicks go straight through them to your game. To move or click one, open the overlay first, then drag it by its name.", if o.always { "always" } else { "games" }, "games=Over Full-Screen Games|always=All the Time"));
    v.push(f("buttons", "", "", "Puts everything you've moved or resized on the overlay back how it started.", "", "ovkey:tidy=Put Them Back"));
    // (the stream's own, there only with the Suite on)
    if running {
    v.push(f("head", "", "Stream Buttons", "", "", ""));
    v.push(ticks(cur, "ovKeysOff", "Which Buttons", "Click one to tick or untick it. The ticked ones show on the overlay."));
    let names: Vec<String> = acts.iter().filter_map(|a| a["name"].as_str()).filter(|n| !n.trim().is_empty() && !o.acts.iter().any(|x| x == n)).map(clean).collect();
    if !names.is_empty() {
        let now = ov::ADD.with(|a| a.borrow().clone());
        let mut c = f("choose", "ovActAdd", "Add One of Your Actions", "Pick one, then click Add. It gets a button on the overlay.", &now, &names.iter().map(|n| format!("{n}={n}")).collect::<Vec<_>>().join("|"));
        c.n = names.iter().position(|n| *n == now).map_or(-1, |i| i as i32);
        v.push(with(c, "", "ovkey:add=Add"));
    }
    if !o.acts.is_empty() { v.push(f("buttons", "", "", "Your actions on the overlay. Click one to take it off.", "", &o.acts.iter().enumerate().map(|(i, a)| format!("ovkey:drop:{i}={} ×", clean(a))).collect::<Vec<_>>().join("|"))); }
    v.push(f("toggle", "ovScenes", "Your Scenes", "A button for each scene in OBS, Streamlabs Desktop or Meld Studio, up to eight.", if o.scenes { "true" } else { "false" }, ""));
    // (the microphones your streaming software has now, by the names they have there)
    let (app, mics) = ov::mics();
    let (now, mics) = (clean(s(cur, "ovMic")), mics.iter().map(|m| clean(m)).collect::<Vec<_>>());
    let from = |m: &str| format!("{m}={m} (from {app})");
    let mut all = vec!["=First Microphone There".to_string()];
    all.extend(mics.iter().map(|m| from(m)));
    if !now.is_empty() && !mics.contains(&now) { all.push(if app.is_empty() { format!("{now}={now}") } else { format!("{now}={now} (not in {app} now)") }); }
    let mut c = f("choose", "ovMic", "Your Microphone", if app.is_empty() { "The one Mute Mic mutes on your stream. Connect OBS, Streamlabs Desktop or Meld Studio in the Stream Suite, and its microphones are listed here." } else { "The one Mute Mic mutes on your stream." }, &now, &all.join("|"));
    c.n = all.iter().position(|x| x.split('=').next() == Some(now.as_str())).map_or(0, |i| i as i32);
    v.push(c);
    v.push(hotkey("ovKeyMic", "Mute Mic Shortcut", "Mutes and unmutes that microphone from anywhere, with the overlay open or closed.", &o.mic_key));
    }
    v.push(f("head", "", "Your Voice", "", "", ""));
    v.push(f("toggle", "ovVoice", "Open and Close by Voice", "Windows listens on this PC, with the microphone Windows uses by default. Nothing is recorded or sent anywhere.", if o.voice { "true" } else { "false" }, ""));
    if o.voice {
        v.push(f("text", "ovSayUp", "Say This to Open", "Two or three words you wouldn't say by accident work best.", s(cur, "ovSayUp"), "Overlay up"));
        v.push(f("text", "ovSayDown", "Say This to Close", "", s(cur, "ovSayDown"), "Overlay down"));
    }
    v.push(f("head", "", "In Recordings and Streams", "", "", ""));
    v.push(f("toggle", "ovAppSeen", "Show OmniPulse to Viewers", "OmniPulse's main window, when you capture it or your whole screen. Turn it off to keep it private, or leave it on to show people around the app.", if o.app_seen { "true" } else { "false" }, ""));
    v.push(f("toggle", "ovSeen", "Show the Overlay to Viewers", "When this is off, your viewers don't see the overlay, even if you capture your whole screen. The eye at the top of the overlay switches this too.", if o.seen { "true" } else { "false" }, ""));
    v.push(f("note", "", "The overlay shows over games in a window or borderless full screen. A game in exclusive full screen covers it, so switch that game to borderless in its video settings.", "", "", ""));
    v
}

/// A long page's tabs: each tab's name and the heading it starts at (its label's start, as written). A widget's
/// page with a Look section has two: its settings, then its look (with its timing and motion)
fn tab_breaks(id: &str, lines: &[Field]) -> Vec<(&'static str, &'static str)> {
    match id {
        "games" => vec![("Set It Up", "1. Add It"), ("The Games", "The Games"), ("Rounds and Prizes", "Rounds and Prizes"), ("How It Looks", "How It Looks"), ("Points Games", "Games on Points")],
        "hype" => vec![("Settings", "In Your Streaming Software"), ("Special Trains and Chat", "Special Trains"), ("Look and Motion", "Look, for every widget")],
        "lights" => vec![("Philips Hue", "Philips Hue"), ("Govee", "Govee"), ("Nanoleaf", "Nanoleaf"), ("Elgato", "Elgato"), ("Smart Life", "Smart Life"), ("Home Assistant", "Home Assistant"), ("Try Them", "Try Them")],
        "requests" => vec![("Commands", "Commands"), ("Playlist", "Requests Playlist"), ("Which Songs", "Which Songs"), ("Chat Replies", "Chat Replies")],
        "panels" => vec![("Your Panels", "1. Your panels"), ("How They Look", "2. How they look"), ("Templates", "3. Templates")],
        "cat" => vec![("Your Pet", "Your Pet"), ("Wearing", "What It Wears"), ("Desk", "The Desk"), ("Bed", "The Bed"), ("Moves", "What It Does"), ("Bans", "Bans and Timeouts"), ("Away", "When You're Away"), ("Antics", "When It Does Its Own Thing"), ("Voice", "Your Voice"), ("Theme and Credit", "Theme and Credit")],
        "emoterain" => vec![("What Rains", "In Your Streaming Software"), ("How It Rains", "How it rains"), ("Bursts", "What pours a burst")],
        "overlay" => vec![("Opening and Closing", "Opening and Closing"), ("On the Overlay", "On the Overlay"), ("Stream Buttons", "Stream Buttons"), ("Voice", "Your Voice"), ("Recordings", "In Recordings and Streams")],
        _ if lines.iter().any(|x| x.kind == "head" && x.label.starts_with("Look, for every widget")) => {
            let motion = lines.iter().any(|x| x.kind == "head" && x.label.starts_with("Timing and Motion"));
            let first = lines.iter().find(|x| x.kind == "head").map(|x| x.label.as_str()).unwrap_or("");
            if first.starts_with("Look, for every widget") { return Vec::new(); }
            vec![("Settings", if first.starts_with("In Your Streaming Software") { "In Your Streaming Software" } else { "" }), (if motion { "Look and Motion" } else { "Look" }, "Look, for every widget")]
        }
        _ => Vec::new(),
    }
}

/// A page's tabs, where each starts in its lines: (name, its first line). Only tabs whose heading is there now; none
/// for a page that isn't long ("" as a tab's heading: the first heading there is)
pub fn tabs_of(id: &str, lines: &[Field]) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for (name, head) in tab_breaks(id, lines) {
        let at = lines.iter().position(|x| x.kind == "head" && if head.is_empty() { true } else { x.label.starts_with(head) });
        if let Some(at) = at { if out.last().is_none_or(|l| l.1 < at) { out.push((name.to_string(), at)); } }
    }
    out
}

/// The tabs' row, with the open one
pub fn tab_row(tabs: &[(String, usize)], open: usize) -> Field {
    f("tabs", "sheetTab", "", "", &open.to_string(), &tabs.iter().enumerate().map(|(i, t)| format!("{i}={}", t.0)).collect::<Vec<_>>().join("|"))
}

/// Its choice, on each widget's sheet (one setting, shared)
fn theme_field(cur: &Map<String, Value>) -> Field {
    f("chips", "suiteTheme", "Theme", "For all of the Suite's widgets. Sticker is made for a GIF on top.", &theme_of(cur), "dark=Dark|glass=Glass|neon=Neon|comic=Comic|minimal=Minimal|pastel=Pastel|y2k=Y2K|pixel=Pixel|edge=Edge Light|sticker=Sticker")
}

/// A list's items, as kept ("a | b | c"); an empty one kept, so a row just added shows
pub fn list_items(v: &str) -> Vec<String> {
    if v.trim().is_empty() { return Vec::new(); }
    v.split('|').map(|x| x.trim().to_string()).collect()
}

/// A channel panel as you've written it: its title, its words (**bold**, *italics*, __underline__; lines starting "- " or "1. " a list), and a
/// picture of your own for its icon ("" for none), its icon (a panelicon key; "" for the one its title picks),
/// and its picture made into an icon (its address; "" to show the picture as it is)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel { pub title: String, pub body: String, pub img: String, pub icon: String, pub mask: String }

/// The most panels made
pub const PANELS_MAX: usize = 12;
const PANELS_FIRST: &str = "About Me | My Music | PC Specs | Sponsors | Donate";

/// Your panels: as kept (panelItems), else as they were before it (panelList's "Title: words | ...", " / " a
/// new line, and panelOwnIcons in their order)
pub fn panels(cur: &Map<String, Value>) -> Vec<Panel> {
    if let Some(a) = serde_json::from_str::<Value>(s(cur, "panelItems")).ok().and_then(|v| v.as_array().cloned()) {
        let t = |p: &Value, k: &str| p[k].as_str().unwrap_or("").to_string();
        // (words typed in the app's own boxes once kept Windows' line ends: lines as the page and plugin read them)
        return a.iter().take(PANELS_MAX).map(|p| Panel { title: t(p, "title"), body: t(p, "body").replace("\r\n", "\n").replace('\r', "\n"), img: t(p, "img"), icon: t(p, "icon"), mask: t(p, "mask") }).collect();
    }
    let list = if s(cur, "panelList").is_empty() { PANELS_FIRST } else { s(cur, "panelList") };
    let icons: Vec<String> = s(cur, "panelOwnIcons").split('|').map(|x| x.trim().to_string()).collect();
    list.split('|').map(str::trim).filter(|x| !x.is_empty()).take(PANELS_MAX).enumerate().map(|(i, p)| {
        let (t, b) = p.split_once(':').map(|(a, b)| (a.trim(), b.trim())).unwrap_or((p, ""));
        Panel { title: t.into(), body: b.replace(" / ", "\n"), img: icons.get(i).cloned().unwrap_or_default(), ..Default::default() }
    }).collect()
}

/// Your panels as kept (panelItems)
pub fn panels_json(list: &[Panel]) -> String {
    Value::Array(list.iter().map(|p| serde_json::json!({ "title": p.title, "body": p.body, "img": p.img, "icon": p.icon, "mask": p.mask })).collect()).to_string()
}

/// A panel's words as plain text (its marks taken out, its lists' bullets and numbers kept)
pub fn rich_plain(text: &str) -> String {
    text.lines().map(|l| {
        let (mark, rest) = list_mark(l);
        let words = rest.replace("**", "").replace("__", "").replace('*', "");
        match mark { Some(m) if m.starts_with('-') || m.starts_with('\u{2022}') || m.starts_with('*') => format!("\u{2022} {words}"), Some(m) => format!("{} {words}", m.trim()), None => words }
    }).collect::<Vec<_>>().join("\n")
}

/// A panel's words as the app shows them formatted (Slint's markdown): its lines paragraphs, lists' lines a list
/// each, underline as <u>, anything else markdown reads as its own (# [ ` < and the like) kept as written
pub fn rich_md(text: &str) -> String {
    let inline = |s: &str| {
        let mut out = String::new();
        let mut u = false;
        let mut rest = s;
        while let Some(c) = rest.chars().next() {
            if rest.starts_with("**") { out.push_str("**"); rest = &rest[2..]; continue; }
            if rest.starts_with("__") { out.push_str(if u { "</u>" } else { "<u>" }); u = !u; rest = &rest[2..]; continue; }
            if c != '*' && "\\`#[]<>!~|_&".contains(c) { out.push('\\'); }
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
        if u { out.push_str("</u>"); }
        out
    };
    let mut out = String::new();
    let mut last: Option<u8> = None;
    for line in text.replace('\r', "").lines() {
        if line.trim().is_empty() { continue; }
        let (mark, rest) = list_mark(line);
        // (0 a paragraph, 1 a bulleted list's line, 2 a numbered one's)
        let kind = match mark { None => 0, Some(m) if m.starts_with(|c: char| c.is_ascii_digit()) => 2, _ => 1 };
        // (a paragraph from the line before, or another list: a blank line between)
        if let Some(was) = last { out.push_str(if kind > 0 && kind == was { "\n" } else { "\n\n" }); }
        match mark {
            Some(m) if m.starts_with(|c: char| c.is_ascii_digit()) => { out.push_str(m.trim_end()); out.push(' '); }
            Some(_) => out.push_str("- "),
            None => {}
        }
        out.push_str(&inline(rest.trim()));
        last = Some(kind);
    }
    out
}

/// A line's list mark, if it starts with one ("- ", "\u{2022} ", "* ", "1. ", "2) "), and the rest of it
fn list_mark(line: &str) -> (Option<&str>, &str) {
    for b in ["- ", "\u{2022} ", "* "] { if let Some(r) = line.strip_prefix(b) { return (Some(&line[..b.len()]), r); } }
    let digits = line.bytes().take_while(|c| c.is_ascii_digit()).count();
    if (1..=3).contains(&digits) && (line[digits..].starts_with(". ") || line[digits..].starts_with(") ")) { return (Some(&line[..digits + 2]), &line[digits + 2..]); }
    (None, line)
}

/// The webcam overlay's parts: (id, name, on at first, place, size)
pub const CAM_PARTS: [(&str, &str, bool, &str, &str); 12] = [("name", "Name Tag", true, "below", "medium"), ("live", "LIVE Badge", true, "corner", "small"), ("now", "Now Playing", false, "above", "medium"), ("alerts", "Alerts", true, "above", "large"), ("follow", "Latest Follow", false, "left", "medium"), ("sub", "Latest Sub", false, "left", "medium"), ("goals", "Goals", false, "left", "medium"), ("hype", "Hype Train", false, "above", "medium"), ("chat", "Chat", false, "left", "medium"), ("socials", "Social Plug", false, "below", "medium"), ("clock", "Clock", false, "in-top", "small"), ("sticker", "A GIF or Picture", false, "corner", "medium")];

/// The sides a part can go on round the camera, and the places inside it, in the order they're laid out
pub const CAM_SIDES: [(&str, &str); 6] = [("above", "Above"), ("below", "Below"), ("left", "Left"), ("right", "Right"), ("in-top", "Inside, Top"), ("in-bottom", "Inside, Bottom")];

/// A webcam overlay part where it's put: its id, its name, what it shows (the name tag's words), its box (pixels on a 1920 × 1080 canvas), and the
/// place it ended up in
#[derive(Clone, Debug, PartialEq)]
pub struct CamPart { pub id: String, pub name: String, pub label: String, pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub place: String }

/// The webcam overlay laid out: the camera first, then each part that's on; the parts moved to the other side
/// for want of room (name, the side they went to); the parts that still overlap (two names; the camera's
/// "your camera"; a part off the canvas's edge, its name and ""); and the overlay's own size (cam_laid's)
#[derive(Clone, Debug, Default)]
#[allow(dead_code)]
pub struct CamArranged { pub parts: Vec<CamPart>, pub moved: Vec<(String, String)>, pub overlaps: Vec<(String, String)>, pub w: f32, pub h: f32 }

/// The shapes a camera can have: (id, name, its size in the overlay's own pixels). The overlay is one source,
/// as big as the camera and what's round it; in OBS it's moved and resized like any source, so there's no
/// place for it to be set here
pub const CAM_RATIOS: [(&str, &str, f32, f32); 4] = [("wide", "Widescreen", 640.0, 360.0), ("classic", "Classic 4:3", 600.0, 450.0), ("square", "Square", 480.0, 480.0), ("tall", "Tall", 405.0, 720.0)];
/// The room the overlay's laid out in (more than any set of parts takes), and the room kept round it for a
/// frame's glow and extras. cam.html has the same two
const CAM_ROOM: f32 = 6000.0;
const CAM_MARGIN: f32 = 36.0;

pub fn cam_ratio(id: &str) -> (f32, f32) {
    CAM_RATIOS.iter().find(|r| r.0 == id).map_or((CAM_RATIOS[0].2, CAM_RATIOS[0].3), |r| (r.2, r.3))
}

/// The overlay laid out as cam.html's layout() does (the two kept the same): round a camera of this size with
/// all the room it wants, then cut down to what's used and a margin, so the camera and every part are where
/// they'll be in the source, and `w` x `h` is the source's size
pub fn cam_laid(rw: f32, rh: f32, parts: &[(String, String, String, String)], flows: &[(String, String)]) -> CamArranged {
    let (cx, cy) = (((CAM_ROOM - rw) / 2.0).round(), ((CAM_ROOM - rh) / 2.0).round());
    let mut a = cam_arrange_px(CAM_ROOM, CAM_ROOM, (cx, cy, rw, rh), parts, flows);
    let (x0, y0) = a.parts.iter().fold((f32::MAX, f32::MAX), |m, p| (m.0.min(p.x), m.1.min(p.y)));
    let (x1, y1) = a.parts.iter().fold((f32::MIN, f32::MIN), |m, p| (m.0.max(p.x + p.w), m.1.max(p.y + p.h)));
    let (ox, oy) = ((x0 - CAM_MARGIN).floor(), (y0 - CAM_MARGIN).floor());
    for p in a.parts.iter_mut() { p.x -= ox; p.y -= oy; }
    a.w = ((x1 + CAM_MARGIN - ox) / 2.0).ceil() * 2.0;
    a.h = ((y1 + CAM_MARGIN - oy) / 2.0).ceil() * 2.0;
    a
}

/// The overlay as its page takes it (the chatbot's camOverlay, kept the same): for its preview in the app, from
/// the settings as they are on the page, saved or not. `colors` none: the app theme's two
pub fn cam_config(cur: &Map<String, Value>, colors: Option<(String, String)>) -> Value {
    let or = |k: &str, d: &str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
    let theme = or("camTheme", "dark");
    let font = serde_json::from_str::<Value>(s(cur, "themeFonts")).ok().and_then(|m| m[&theme].as_str().map(String::from)).unwrap_or_default();
    let name = if s(cur, "camNameText").is_empty() { if s(cur, "login").is_empty() { "Your Name".to_string() } else { s(cur, "login").to_string() } } else { s(cur, "camNameText").to_string() };
    json!({
        "id": "main", "kind": "cam", "ratio": or("camRatio", "wide"),
        "shape": or("camShape", "rounded"), "border": or("camBorder", "glow"), "theme": theme, "thick": or("camThick", "normal"), "anim": or("camAnim", "none"),
        "decor": or("camDecor", "none"), "shadow": on(cur, "camShadow", false), "tagAnim": or("camTagAnim", "none"), "enter": or("camEnter", "none"),
        "colors": colors.map(|(a, b)| json!({ "c1": a, "c2": b })), "font": font,
        "flows": CAM_SIDES.iter().map(|(k, _)| (k.to_string(), json!(or(&format!("camFlow_{k}"), "auto")))).collect::<Map<String, Value>>(),
        "parts": CAM_PARTS.iter().filter(|p| on(cur, &format!("camP_{}", p.0), p.2)).map(|(id, _, _, place, size)| json!({
            "type": id, "place": or(&format!("camP_{id}Place"), place), "size": or(&format!("camP_{id}Size"), size),
            "text": if *id == "name" { name.clone() } else { String::new() }, "img": if *id == "sticker" { s(cur, "camStickerImg").to_string() } else { String::new() },
        })).collect::<Vec<_>>(),
    })
}

/// The webcam overlay laid out as cam.html lays it out (the two kept the same): the camera in its shape, each
/// part that's on round it, in the overlay's own pixels (see cam_laid). Parts sharing a side are stacked (one
/// after another, out from the camera) or side by side, as that side's flow is set ("auto": stacked)
pub fn cam_arrange(cur: &Map<String, Value>) -> CamArranged {
    let or = |k: &str, d: &str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
    let (rw, rh) = cam_ratio(&or("camRatio", "wide"));
    let parts: Vec<(String, String, String, String)> = CAM_PARTS.iter().filter(|p| on(cur, &format!("camP_{}", p.0), p.2))
        .map(|(id, name, _, place, size)| (id.to_string(), name.to_string(), or(&format!("camP_{id}Place"), place), or(&format!("camP_{id}Size"), size))).collect();
    let flows: Vec<(String, String)> = CAM_SIDES.iter().map(|(k, _)| (k.to_string(), or(&format!("camFlow_{k}"), "auto"))).collect();
    let mut a = cam_laid(rw, rh, &parts, &flows);
    for p in a.parts.iter_mut().filter(|p| p.id == "name") { p.label = or("camNameText", "Your Name"); }
    a
}

/// The layout itself (see cam_arrange): the canvas's size, the camera's box (percent of it), the parts on
/// (id, name, place, size), and each side's flow ("row", "column" or "auto")
pub fn cam_arrange_in(cw: f32, ch: f32, cam: (f32, f32, f32, f32), parts: &[(String, String, String, String)], flows: &[(String, String)]) -> CamArranged {
    cam_arrange_px(cw, ch, (cam.0 / 100.0 * cw, cam.1 / 100.0 * ch, cam.2 / 100.0 * cw, cam.3 / 100.0 * ch), parts, flows)
}

/// The same, the camera's box in the canvas's pixels
pub fn cam_arrange_px(cw: f32, ch: f32, cam: (f32, f32, f32, f32), parts: &[(String, String, String, String)], flows: &[(String, String)]) -> CamArranged {
    let (bx, by, bw, bh) = cam;
    let gap = 10.0f32;
    // (each part's size: from the camera's width, its shape as its widget's)
    let sized: Vec<(String, String, String, f32, f32)> = parts.iter().map(|(id, name, place, size)| {
        let k = match size.as_str() { "small" => 0.6, "large" => 1.1, _ => 0.85 };
        let ratio = match id.as_str() { "now" | "alerts" => 3.6, "follow" | "sub" | "hype" => 4.6, "goals" => 1.8, "chat" => 0.7, "socials" => 4.2, "name" => 4.4, "live" | "clock" => 3.2, _ => 1.0 };
        let (mut w, mut h) = (bw * k, bw * k / ratio);
        if id == "chat" { h = bh; w = h * ratio; }
        if place == "corner" { w *= 0.45; h *= 0.45; }
        let place = if CAM_SIDES.iter().any(|s| s.0 == place) || place == "corner" { place.clone() } else { "below".to_string() };
        (id.clone(), name.clone(), place, w, h)
    }).collect();
    let flow_set = |side: &str| flows.iter().find(|f| f.0 == side).map_or("auto", |f| f.1.as_str()).to_string();
    // (the room a side's parts take out from the camera: above and below, stacked their heights one after
    // another, side by side the tallest; left and right, stacked (one under another) the widest, side by side
    // their widths one after another)
    let need = |side: &str, items: &[usize], flow: &str| -> f32 {
        let deep: Vec<f32> = items.iter().map(|&i| if side == "left" || side == "right" { sized[i].3 } else { sized[i].4 }).collect();
        let all = deep.iter().sum::<f32>() + gap * (deep.len() as f32 - 1.0).max(0.0);
        let most = deep.iter().cloned().fold(0.0, f32::max);
        if (side == "left" || side == "right") == (flow == "column") { most } else { all }
    };
    let room = |side: &str| match side { "above" => by - gap, "below" => ch - by - bh - gap, "left" => bx - gap, "right" => cw - bx - bw - gap, _ => bh - gap * 2.0 };
    // (auto: stacked if that fits, else side by side; inside the camera, side by side if they fit across it)
    let resolve = |side: &str, items: &[usize]| -> String {
        let set = flow_set(side);
        if set == "row" || set == "column" { return set; }
        match side {
            "left" | "right" => { let tall: f32 = items.iter().map(|&i| sized[i].4).sum::<f32>() + gap * (items.len() as f32 - 1.0).max(0.0); if tall <= ch { "column" } else { "row" }.into() }
            "in-top" | "in-bottom" => { let wide: f32 = items.iter().map(|&i| sized[i].3).sum::<f32>() + gap * (items.len() as f32 + 1.0); if wide <= bw { "row" } else { "column" }.into() }
            _ => if need(side, items, "column") <= room(side) { "column".into() } else { "row".into() },
        }
    };
    let mut groups: Vec<(String, Vec<usize>)> = CAM_SIDES.iter().map(|(k, _)| (k.to_string(), (0..sized.len()).filter(|&i| sized[i].2 == *k).collect())).collect();
    let mut moved = Vec::new();
    // (a side without room for its parts: them on the other side, if they'd fit there with what's there already)
    for (a, b) in [("below", "above"), ("above", "below"), ("right", "left"), ("left", "right")] {
        let ia = groups.iter().position(|g| g.0 == a).unwrap_or(0);
        let ib = groups.iter().position(|g| g.0 == b).unwrap_or(0);
        if groups[ia].1.is_empty() { continue; }
        let here = need(a, &groups[ia].1, &resolve(a, &groups[ia].1));
        if here <= room(a) { continue; }
        let mut both = groups[ib].1.clone();
        both.extend(groups[ia].1.iter().cloned());
        let there = need(b, &both, &resolve(b, &both));
        if there <= room(b) || room(b) > room(a) {
            for &i in &groups[ia].1 { moved.push((sized[i].1.clone(), b.to_string())); }
            let mut items = std::mem::take(&mut groups[ia].1);
            groups[ib].1.append(&mut items);
        }
    }
    let mut out = vec![CamPart { id: "cam".into(), name: "Your Camera".into(), label: "Your Camera".into(), x: bx, y: by, w: bw, h: bh, place: String::new() }];
    let mut place_of = vec![String::new(); sized.len()];
    let mut boxes = vec![(0f32, 0f32, 0f32, 0f32); sized.len()];
    for (side, items) in &groups {
        if items.is_empty() { continue; }
        let flow = resolve(side, items);
        let n = items.len() as f32;
        let sum_w: f32 = items.iter().map(|&i| sized[i].3).sum::<f32>() + gap * (n - 1.0);
        let sum_h: f32 = items.iter().map(|&i| sized[i].4).sum::<f32>() + gap * (n - 1.0);
        let (cx, cy) = (bx + bw / 2.0, by + bh / 2.0);
        let mut at = 0.0f32;
        for &i in items {
            let (w, h) = (sized[i].3, sized[i].4);
            let (x, y) = match (side.as_str(), flow.as_str()) {
                ("above", "column") => { let y = by - gap - at - h; at += h + gap; (cx - w / 2.0, y) }
                ("above", _) => { let x = cx - sum_w / 2.0 + at; at += w + gap; (x, by - gap - h) }
                ("below", "column") => { let y = by + bh + gap + at; at += h + gap; (cx - w / 2.0, y) }
                ("below", _) => { let x = cx - sum_w / 2.0 + at; at += w + gap; (x, by + bh + gap) }
                ("left", "column") => { let y = cy - sum_h / 2.0 + at; at += h + gap; (bx - gap - w, y) }
                ("left", _) => { let x = bx - gap - at - w; at += w + gap; (x, cy - h / 2.0) }
                ("right", "column") => { let y = cy - sum_h / 2.0 + at; at += h + gap; (bx + bw + gap, y) }
                ("right", _) => { let x = bx + bw + gap + at; at += w + gap; (x, cy - h / 2.0) }
                ("in-top", "column") => { let y = by + gap + at; at += h + gap; (cx - w / 2.0, y) }
                ("in-top", _) => { let x = cx - sum_w / 2.0 + at; at += w + gap; (x, by + gap) }
                ("in-bottom", "column") => { let y = by + bh - gap - at - h; at += h + gap; (cx - w / 2.0, y) }
                (_, _) => { let x = cx - sum_w / 2.0 + at; at += w + gap; (x, by + bh - gap - h) }
            };
            boxes[i] = (x, y, w, h);
            place_of[i] = side.clone();
        }
        // (the side's parts kept on the canvas together, so they don't slide onto each other)
        let (x0, y0) = items.iter().fold((f32::MAX, f32::MAX), |a, &i| (a.0.min(boxes[i].0), a.1.min(boxes[i].1)));
        let (x1, y1) = items.iter().fold((f32::MIN, f32::MIN), |a, &i| (a.0.max(boxes[i].0 + boxes[i].2), a.1.max(boxes[i].1 + boxes[i].3)));
        let dx = if x0 < 0.0 { -x0 } else if x1 > cw { (cw - x1).max(-x0) } else { 0.0 };
        let dy = if y0 < 0.0 { -y0 } else if y1 > ch { (ch - y1).max(-y0) } else { 0.0 };
        for &i in items { boxes[i].0 += dx; boxes[i].1 += dy; }
    }
    // (on the corner: each in the first of its spots that's free, else the first: on the camera's top right
    // corner, then just inside it, inside its bottom right, top left and bottom left; more than one, each further
    // in along the edge)
    let free = |b: (f32, f32, f32, f32), boxes: &[(f32, f32, f32, f32)]| boxes.iter().all(|o| {
        o.2 <= 0.0 || (b.0 + b.2).min(o.0 + o.2) - b.0.max(o.0) <= 2.0 || (b.1 + b.3).min(o.1 + o.3) - b.1.max(o.1) <= 2.0
    });
    let mut at = 0.0f32;
    for i in (0..sized.len()).filter(|&i| sized[i].2 == "corner") {
        let (w, h) = (sized[i].3, sized[i].4);
        let spots = [(bx + bw - w * 0.6 - at, by - h * 0.45), (bx + bw - gap - w - at, by + gap), (bx + bw - gap - w - at, by + bh - gap - h), (bx + gap + at, by + gap), (bx + gap + at, by + bh - gap - h)];
        let fit = |(x, y): (f32, f32)| (x.clamp(0.0, (cw - w).max(0.0)), y.clamp(0.0, (ch - h).max(0.0)), w, h);
        boxes[i] = spots.iter().map(|&s| fit(s)).find(|&b| free(b, &boxes)).unwrap_or_else(|| fit(spots[0]));
        at += w + gap;
        place_of[i] = "corner".into();
    }
    for (i, p) in sized.iter().enumerate() {
        out.push(CamPart { id: p.0.clone(), name: p.1.clone(), label: p.1.clone(), x: boxes[i].0, y: boxes[i].1, w: boxes[i].2, h: boxes[i].3, place: place_of[i].clone() });
    }
    // (what still overlaps: two parts over each other by more than a sliver; a part outside the camera over it)
    let over = |a: &CamPart, b: &CamPart| {
        let (ix, iy) = ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y));
        ix > 2.0 && iy > 2.0 && ix * iy > 0.04 * (a.w * a.h).min(b.w * b.h)
    };
    let mut overlaps = Vec::new();
    for i in 1..out.len() {
        // (and one partly off the canvas: with "" for what it's over)
        let p = &out[i];
        if p.x < -2.0 || p.y < -2.0 || p.x + p.w > cw + 2.0 || p.y + p.h > ch + 2.0 { overlaps.push((p.name.clone(), String::new())); }
        let inside = out[i].place.starts_with("in-") || out[i].place == "corner";
        if !inside && over(&out[0], &out[i]) { overlaps.push((out[i].name.clone(), "your camera".to_string())); }
        for j in i + 1..out.len() { if over(&out[i], &out[j]) { overlaps.push((out[i].name.clone(), out[j].name.clone())); } }
    }
    CamArranged { parts: out, moved, overlaps, w: cw, h: ch }
}

/// The widgets' colours, as hex: a palette's, your own, or none (your accent)
pub fn suite_colours(cur: &Map<String, Value>) -> Option<(String, String)> {
    colours_of(cur, s(cur, "suiteColors"), "suiteC1", "suiteC2")
}

/// A colour typed in as hex (#rrggbb), if it is one
pub fn hex_of(cur: &Map<String, Value>, k: &str) -> Option<String> {
    let v = s(cur, k).trim().to_string();
    (v.len() == 7 && v.starts_with('#') && v[1..].chars().all(|c| c.is_ascii_hexdigit())).then_some(v)
}

/// The panels' colours: the Suite widgets' (the default), a palette, or their own two (None: the app's)
pub fn panel_colours(cur: &Map<String, Value>) -> Option<(String, String)> {
    match s(cur, "panelColors") {
        "" | "suite" => suite_colours(cur),
        k => colours_of(cur, k, "panelC1", "panelC2"),
    }
}

/// The Desk Pet's eyes, what it does while you're away, and what its sign can say, as "id=Name|id=Name"
const PET_EYES: &str = "dots=Simple|big=Big|sparkly=Sparkly|wide=Wide|cat=Cat Eyes|sleepy=Sleepy|happy=Happy|angry=Angry|hearts=Hearts|stars=Stars|cross=Crosses";
const PET_IDLES: &str = "sleep=Falls Asleep|phone=Gets Its Phone Out|smoke=Turns Around for a Smoke|snack=Eats a Cookie|book=Reads a Book|chair=Spins in Its Chair|knock=Knocks Things Off the Desk|sign=Holds Up a Sign|peek=Hides Under the Desk";
const PET_SIGNS: &str = "fishin=Gone Fishin'|grass=BRB, Touching Grass|404=404: Streamer Not Found|fridge=BRB, Fighting the Fridge|milk=Out Looking for Dad's Milk|bladder=Bladder Boss Fight|snack=AFK: Snack Side Quest|loading=Loading Streamer... 99%|me=I'm the Streamer Now|skill=Skill Issue, BRB|buffering=Buffering in Real Life|trust=Trust Me, They're Coming Back";
/// What it does when someone's banned, and when someone's timed out
const PET_BANS: &str = "hammer=Swings the Ban Hammer|shoo=Hisses or Barks|shades=Deal With It|card=Shows a Red Card|sign=Holds Up a Sign";
const PET_OUTS: &str = "watch=Taps Its Watch|no=Shakes Its Head|card=Shows a Yellow Card|sign=Holds Up a Sign";
/// The eyes it has for what happens (a follow, a sub, a cheer, a raid, fast typing, loud music, nearly asleep)
const PET_FEELS: [&str; 7] = ["hearts", "stars", "sparkly", "wide", "angry", "happy", "sleepy"];

/// A row of ticks: (its key, what it's called, its note, its choices). What's kept is what's been unticked, so
/// everything's ticked to start with, and one that's new is too
fn ticks_of(cur: &Map<String, Value>, key: &str) -> Vec<(String, String)> {
    let all = match key { "catEyesOff" => PET_EYES, "catIdleOff" => PET_IDLES, "catSignOff" => PET_SIGNS, "catBanOff" => PET_BANS, "catOutOff" => PET_OUTS, "ovKeysOff" => crate::overlay::KEY_TICKS, _ => "" };
    let react = key == "catEyesOff" && s(cur, "catEyesBy") == "react";
    all.split('|').filter_map(|o| o.split_once('=')).filter(|(id, _)| !react || PET_FEELS.contains(id)).map(|(i, n)| (i.to_string(), n.to_string())).collect()
}

/// Whether a choice is ticked, given the unticked ones as they're kept ("a,b")
pub fn ticked(off: &str, id: &str) -> bool { !off.split(',').any(|x| x == id) }

/// A tick clicked: what's kept after it. None: it's the last one ticked, which stays
pub fn tick(cur: &Map<String, Value>, key: &str, id: &str) -> Option<String> {
    let off = s(cur, key);
    if ticked(off, id) {
        if ticks_of(cur, key).iter().filter(|(i, _)| ticked(off, i)).count() < 2 { return None; }
        return Some(off.split(',').filter(|x| !x.is_empty()).chain([id]).collect::<Vec<_>>().join(","));
    }
    Some(off.split(',').filter(|x| !x.is_empty() && *x != id).collect::<Vec<_>>().join(","))
}

fn ticks(cur: &Map<String, Value>, key: &str, label: &str, note: &str) -> Field {
    let all = ticks_of(cur, key);
    let x = f("ticks", key, label, note, s(cur, key), &all.iter().map(|(i, n)| format!("{i}={n}")).collect::<Vec<_>>().join("|"));
    if all.iter().all(|(i, _)| ticked(s(cur, key), i)) { x } else { with(x, "", &format!("tickall:{key}=Tick All")) }
}

/// What it wore while it could only wear one thing (catWear), as each spot's choice until that's picked
fn cat_was(cur: &Map<String, Value>, spot: &str) -> &'static str {
    match (spot, s(cur, "catWear")) {
        ("hat", "beanie") => "beanie", ("hat", "party") => "party", ("hat", "crown") => "crown", ("hat", "santa") => "santa",
        ("glasses", "glasses") => "glasses", ("glasses", "shades") => "shades", ("ear", "bow") => "bow", ("ear", "flower") => "flower",
        ("phones", "headphones") => "true", ("phones", _) => "false", _ => "none",
    }
}

/// The fonts for something with words on it, as a dropdown: none picked, `first`
fn font_pick(cur: &Map<String, Value>, key: &str, label: &str, first: &str) -> Field {
    let now = s(cur, key);
    let mut c = f("choose", key, label, "", now, &std::iter::once(format!("={first}")).chain(FONTS.iter().map(|n| format!("{n}={n}"))).collect::<Vec<_>>().join("|"));
    c.n = FONTS.iter().position(|n| *n == now).map_or(0, |i| i as i32 + 1);
    c
}

/// How the pet's sign looks, whoever it's for: when you're away, and for a ban or a timeout
fn sign_look(cur: &Map<String, Value>) -> Vec<Field> {
    vec![font_pick(cur, "catSignFont", "Sign Font", "Standard"), pet_colour(cur, "catSignInk", "Sign Letter Colour", "#2b1d10"), pet_colour(cur, "catSignBoard", "Sign Colour", "#e9c48c")]
}

/// One colour of the pet's: what it is when none's picked, in `d`
fn pet_colour(cur: &Map<String, Value>, key: &str, label: &str, d: &str) -> Field { let mut c = f("colour", key, label, "", s(cur, key), d); c.n = 0; c }

/// The Desk Pet's page while it's in a bed: without what only a desk has, and the rest said as it is there
fn pet_in_bed(v: &mut Vec<Field>, bed: &str, own: Vec<Field>) {
    v.retain(|x| !matches!(x.key.as_str(), "catTable" | "catTableInk" | "catPad" | "catBoard" | "catKeyShape" | "catMouse" | "catPadLook" | "catLeft" | "catMode" | "catKeys") && !x.note.starts_with("If the paws stop typing") && !x.label.starts_with("If the paws stop typing"));
    let bed = f("chips", "catBed", "Bed", "Your Colours are the two in Look for All Widgets. The blanket is always the second one.", bed, "cosy=Cosy Brown|grey=Grey|colours=Your Colours|theme=In Your Theme|own=Colours You Pick");
    for x in v.iter_mut() {
        let said: Option<(&str, &str)> = match (x.kind, x.key.as_str(), x.label.as_str()) {
            ("head", _, "The Desk") => Some(("The Bed", "")),
            ("head", _, "When You're Away") => Some(("When It Does Its Own Thing", "")),
            ("note", _, l) if l.starts_with("It hears your keys") => Some(("In a bed, it doesn't listen to your keys or your mouse buttons at all. Its eyes still follow your mouse. It's new and still being built (WIP).", "")),
            (_, "catEyesBy", _) => Some(("Changing Eyes", "Now and Then swaps them every 15 to 45 seconds. With What Happens gives it hearts for a follow, stars for a sub, sparkles for a cheer or a donation and wide eyes for a raid.")),
            (_, "catWords", _) => Some(("Name on the Bed", "Like your pet's name. Leave it empty for none.")),
            (_, "catFlip", _) => Some(("Face the Other Way", "For the other corner of your stream.")),
            (_, "catSleep", _) => Some(("How Often", "It does something by itself after this long, however busy you are, then comes back. A follow, a sub or a raid gets it straight back up.")),
            (_, "catIdle", _) => Some(("What It Does", "Surprise Me picks a different one each time.")),
            (_, "catMic", _) => Some(("Listen When You Talk", "The ears prick up when they hear your microphone. Nothing is recorded or sent anywhere.")),
            (_, "catMicGain", _) => Some(("Sensitivity", "Pick a higher one if the ears hardly move, a lower one if they move with background noise.")),
            (_, "catBite", _) => Some(("In Its Mouth", "Bubble Gum blows up and pops with your music.")),
            _ => None,
        };
        if let Some((l, n)) = said { x.label = l.into(); x.note = n.into(); }
        if matches!(x.key.as_str(), "catIdle" | "catIdleOff") { x.extra = x.extra.replace("Spins in Its Chair", "Gets the Zoomies").replace("Off the Desk", "Off a Table").replace("Hides Under the Desk", "Hides in the Bed"); }
        if x.key == "catWords" { x.extra = "Biscuit".into(); }
    }
    if let Some(at) = v.iter().position(|x| x.label == "The Bed") { v.insert(at + 1, bed); for (i, x) in own.into_iter().enumerate() { v.insert(at + 2 + i, x); } }
}

/// The Desk Pet's settings as its page takes them: its own, and the Suite's shared look (theme, colours, background, font)
pub fn cat_config(cur: &Map<String, Value>, theme: Pair) -> Value {
    let p = |k: &str, d: &str| -> String { let v = n(cur, k); if v.is_empty() { d.to_string() } else { v } };
    let was = |spot: &str| cat_was(cur, spot);
    let look = theme_of(cur);
    let (a, b) = suite_colours(cur).or_else(|| now_colours().map(|(art, app)| if s(cur, "suiteColors") == "art" { art } else { app })).unwrap_or(theme);
    let mut all = json!({ "place": p("catPlace", "desk"), "bed": p("catBed", "cosy"), "fur": p("catFur", "white"), "animal": p("catAnimal", "cat"), "dog": p("catDog", "corgi"), "crab": p("catCrab", "red"), "eyes": p("catEyes", "dots"), "eyesBy": p("catEyesBy", "off"), "face": p("catFace", "auto"),
        "hat": p("catHat", was("hat")), "glasses": p("catGlasses", was("glasses")), "bite": p("catBite", "none"), "ear": p("catEar", was("ear")), "phones": on(cur, "catPhones", was("phones") == "true"),
        "board": p("catBoard", "white"), "mouse": p("catMouse", "gaming"), "tableTurn": p("catTableTurn", "0").parse::<u32>().unwrap_or(0), "padTurn": p("catPadTurn", "0").parse::<u32>().unwrap_or(0), "left": on(cur, "catLeft", false),
        "words": s(cur, "catWords"), "table": p("catTable", "white"), "tablePic": s(cur, "catTablePic"), "pad": p("catPad", "grey"), "padPic": s(cur, "catPadPic"), "flip": on(cur, "catFlip", false) });
    // (what's ticked, of what changes by itself)
    let on_of = |key: &str, names: bool| -> Vec<String> { ticks_of(cur, key).into_iter().filter(|(i, _)| ticked(s(cur, key), i)).map(|(i, n)| if names { n } else { i }).collect() };
    let (eyes_from, idles, signs) = (on_of("catEyesOff", false), on_of("catIdleOff", false), on_of("catSignOff", true));
    // (the rest apart: one json! only takes so many)
    let mod_does = json!({ "bans": on(cur, "catBans", true), "banDo": on_of("catBanOff", false), "outDo": on_of("catOutOff", false), "accent": p("catAccent", "any") });
    let rest = json!({ "eyesFrom": eyes_from, "idles": idles, "signs": signs,
        "mode": p("catMode", "auto"), "keys": on(cur, "catKeys", false), "music": p("catMusic", "sway"), "move": p("catMove", "song"), "notes": on(cur, "catNotes", true), "react": on(cur, "catReact", true), "glow": p("catGlow", "each"), "glowHow": p("catGlowHow", "beam"), "idle": p("catIdle", "sleep"), "nightwear": p("catNightwear", "none"), "sign": s(cur, "catSign").trim(), "drool": on(cur, "catDrool", true), "sleep": p("catSleep", "120").parse::<u32>().unwrap_or(120),
        "mic": on(cur, "catMic", false), "micName": s(cur, "catMicName"), "gain": p("catMicGain", "2").parse::<f64>().unwrap_or(2.0),
        "theme": look, "font": theme_font(cur, &look), "bg": crate::lookall::bg_of(cur), "colours": [a, b] });
    let pct = |k: &str, d: f64| p(k, "").parse::<f64>().unwrap_or(d);
    let more = json!({ "specSize": pct("catGlassesSize", 100.0), "biteSize": pct("catBiteSize", 100.0), "earSize": pct("catEarSize", 100.0),
        "wordsFont": s(cur, "catWordsFont"), "wordsLook": p("catWordsLook", "plain"), "wordsColour": s(cur, "catWordsColour"), "wordsLine": on(cur, "catWordsLine", false),
        "padLook": p("catPadLook", "mouse"), "drumSound": on(cur, "catDrumSound", false), "drumVol": pct("catDrumVol", 60.0), "shape": p("catKeyShape", "loose"), "tableInk": s(cur, "catTableInk"), "bedOut": s(cur, "catBedOut"), "bedIn": s(cur, "catBedIn") });
    // (its sign, its book and what it says: each in your own words, font and colours)
    let t = |k: &str| s(cur, k).trim();
    let props = json!({ "signFont": t("catSignFont"), "signInk": t("catSignInk"), "signBoard": t("catSignBoard"),
        "bookTitle": t("catBookTitle"), "bookFont": t("catBookFont"), "bookInk": t("catBookInk"), "bookCover": t("catBookCover"),
        "sayFont": t("catSayFont"), "sayInk": t("catSayInk"),
        "says": { "banCard": t("catSayRed"), "outCard": t("catSayYellow"), "watch": t("catSayWatch"), "no": t("catSayNo"), "shoo": t("catSayShoo"), "shades": t("catSayShades"), "banSign": t("catBanSign"), "outSign": t("catOutSign") } });
    for x in [rest, more, mod_does, props] { if let (Some(a), Value::Object(r)) = (all.as_object_mut(), x) { a.extend(r); } }
    all
}

/// The visualiser's colours in OBS: a palette, its own two, or None (your theme's, as the app's)
pub fn vis_colours(cur: &Map<String, Value>) -> Option<(String, String)> {
    colours_of(cur, s(cur, "visColors"), "visC1", "visC2")
}

/// Two colours: the first and the second
pub type Pair = (String, String);
/// The playing song's cover's colours, and the app theme's as they are now, kept for the widgets that take them
static NOW_COLOURS: std::sync::Mutex<Option<(Pair, Pair)>> = std::sync::Mutex::new(None);
pub fn now_colours_set(art: Pair, theme: Pair) { *NOW_COLOURS.lock().unwrap() = Some((art, theme)); }
pub fn now_colours() -> Option<(Pair, Pair)> { NOW_COLOURS.lock().unwrap().clone() }

/// A palette by name, "art" (the cover's), or "custom": the two typed in (c1, c2 their keys); "accent" or anything else: None
fn colours_of(cur: &Map<String, Value>, which: &str, c1: &str, c2: &str) -> Option<(String, String)> {
    let hex = |k: &str, d: &str| hex_of(cur, k).unwrap_or_else(|| d.to_string());
    let (a, b) = match which {
        "sunset" => ("#ff8a5c", "#ff4f8b"), "ocean" => ("#3ec7ff", "#5a6bff"), "candy" => ("#ff8fd8", "#b48eff"), "mint" => ("#5ef2b8", "#3ab0ff"),
        "fire" => ("#ffb03a", "#ff3d3d"), "gold" => ("#ffd76e", "#ff9f43"), "mono" => ("#f2f2f2", "#9a9aa6"),
        "custom" => return Some((hex(c1, "#8e9bff"), hex(c2, "#ff7ac8"))),
        "art" => return now_colours().map(|c| c.0),
        _ => return None,
    };
    Some((a.into(), b.into()))
}

/// The fonts offered for a theme (any other Google Font can be typed in)
pub const FONTS: [&str; 14] = ["Inter", "Poppins", "Montserrat", "Rubik", "Fredoka", "Baloo 2", "Bebas Neue", "Bangers", "Orbitron", "Press Start 2P", "Pacifico", "Permanent Marker", "Space Grotesk", "Righteous"];

/// Each theme's own font, as picked (themeFonts): none, the theme's own
pub fn theme_font(cur: &Map<String, Value>, theme: &str) -> String {
    serde_json::from_str::<Value>(s(cur, "themeFonts")).ok().and_then(|m| m[theme].as_str().map(String::from)).unwrap_or_default()
}

/// What a widget is, in a sentence or two: shown at the top of its own page (the Widgets page shows names only)
/// Text settings that only ever take a few words
const SHORT: [&str; 8] = ["pointsName", "srCommands", "songCommands", "wrongCommands", "abReason", "pointsCommand", "rankCommand", "giveCommand"];

/// A page's banner (kind "hero"): its name, how it's set up now in a line, its icon (extra), its colour (n: 0 the
/// accent, 1 gold, 2 rose, 3 violet) and its switch (key, value "true" or "false"; no key, no switch)
fn hero(id: &str, cur: &Map<String, Value>) -> Option<Field> {
    let or = |k: &str, d: &str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
    let (label, key, line, icon, tone) = match id {
        "requests" => {
            let on_ = on(cur, "requests", true);
            let cmd = or("srCommands", "!sr").split(',').map(str::trim).find(|x| !x.is_empty()).unwrap_or("!sr").to_string();
            let who = match or("srWho", "everyone").as_str() { "subscribers" => "Subscribers", "vips" => "VIPs", "mods" => "Moderators", "you" => "Only you", _ => "Everyone" };
            let max = if on(cur, "pref_reqLimits", true) { format!(", up to {} waiting", or("pref_reqMax", "10")) } else { String::new() };
            let pl = if s(cur, "pref_reqPlaylist").is_empty() { "" } else { ". Each one's saved to a playlist too" };
            ("Song Requests", "requests", if on_ { format!("{who} can type {cmd} and a song{max}{pl}.") } else { "Off. Turn it on and your chat can ask for songs.".into() }, "queue", 0)
        }
        "points" => {
            let on_ = on(cur, "pointsOn", false);
            let name = or("pointsName", "points");
            let line = if !on_ { "Off. Turn it on to give viewers points for watching, to spend on requests and games.".to_string() }
                else if s(cur, "pointsCurrency") == "channel" { "Viewers spend your channel points, through rewards they redeem.".to_string() }
                else { format!("Viewers get {} {name} every {} minutes they chat.", or("pointsAmount", "10"), or("pointsEvery", "10")) };
            ("Points and Ranks", "pointsOn", line, "coins", 1)
        }
        "moderation" => {
            let on_ = on(cur, "abOn", false);
            let own = s(cur, "abTerms").split(['|', '\n']).filter(|x| !x.trim().is_empty()).count();
            let line = if on_ { format!("Auto-Ban is taking down {own} of your terms{}.", if on(cur, "abPack", true) { ", and common spam" } else { "" }) } else { "Auto-Ban is off. Turn it on to take down spam the moment it's typed.".into() };
            ("Moderation", "abOn", line, "shield", 2)
        }
        "games" => {
            let on_ = pgames_on(&pgames_actions());
            let line = if on_.is_empty() { "Chat plays by typing, on your stream: for a break, or all the time.".to_string() } else { format!("Chat games on stream, and on points: {}.", on_.join(", ")) };
            ("Chat Games", "", line, "dice", 3)
        }
        "category" => ("Category Switching", "", "Switches your stream's category for you when a program or game opens.".to_string(), "gamepad", 0),
        "smart" => ("Smart Scenes (WIP)", "", "One button that switches to the right scene for the game you're playing.".to_string(), "scene", 0),
        "overlay" => ("Single Monitor (WIP)", "ovOn", "OmniPulse over your game, or whatever's on screen, so you don't need a second monitor.".to_string(), "panes", 1),
        _ => return None,
    };
    let mut h = f("hero", key, label, &line, if key.is_empty() { "" } else if on(cur, key, key == "requests") { "true" } else { "false" }, icon);
    h.n = tone;
    Some(h)
}

pub fn about(id: &str) -> Option<&'static str> {
    Some(match id {
        "goals" => "Bars on your stream that fill up as you get closer to a follower, sub, bits or tips goal.",
        "timer" => "A countdown or a subathon timer on your stream. Subs, bits and tips can add time to it.",
        "latest" => "Your newest follower and newest subscriber, on your stream, changing as new ones come in.",
        "raid" => "When someone raids you, a card with their name, their picture and what they were playing, to send your viewers their way.",
        "hype" => "Twitch's hype train on your stream: a bar that fills as chat subs and cheers, with its level and time left.",
        "voteskip" => "Chat votes to skip the song that's playing. When enough of them vote, it skips, and the votes show on stream.",
        "wheel" => "A prize wheel on your stream. Chat or you spin it, and it lands on one of the prizes you list.",
        "leaderboard" => "Your top viewers on stream: the most points, bits, subs gifted or messages.",
        "tune" => "A music guessing game. A song plays, and the first viewer to type its name in chat wins.",
        "emoterain" => "Emotes from chat falling down your stream as people use them.",
        "credits" => "A roll of credits for the end of your stream: everyone who followed, subbed, cheered, raided or chatted.",
        "cat" => "A pet on your stream: a cat, a dog, a frog, a horse and more. At a desk, it types when you type, moves its paw with your mouse and can talk when you do. In a bed, it does its own thing.",
        "vis" => "A visualiser on your stream that moves with the music that's playing.",
        "answers" => "Answers your chat's common questions for you. When a message has words you choose, like \"what song\", a pop-up on stream answers that viewer by name. Chat itself isn't changed.",
        "games" => "Quick games chat plays by typing, like trivia and unscramble, for a break between games or songs.",
        "quotes" => "Your chat's best lines, kept and numbered. !addquote keeps one, !quote shows one. Each quote can have a sound, video or GIF that plays on stream with it.",
        "sponsors" => "Your sponsors on your stream, one at a time or all together, each with its logo, name and a line like a code or a deal.",
        _ => return None,
    })
}

/// What the bot says back about requests, each in your own words or OmniPulse's (the app's own setting, reqMsgs)
pub fn replies(cur: &Map<String, Value>) -> Vec<Field> {
    let mut v = vec![
        f("head", "", "Chat Replies", "", "", ""),
        f("note", "", "What the bot says when someone asks for a song. Leave a box empty to use the words shown in grey. The words in curly brackets are filled in for you, like {user} with the viewer's name.", "", "", ""),
    ];
    for (k, label) in crate::requests::MSG_KEYS {
        if let Some(h) = crate::requests::MSG_HEADS.iter().find(|h| h.0 == k) { v.push(f("head", "", h.1, "", "", "")); }
        let key = format!("pref_msg:{k}");
        v.push(f("text", &key, label, crate::requests::msg_words(k), s(cur, &key), crate::requests::default_msg(k)));
    }
    v
}

/// A Suite widget's sheet, with its look's choices after its theme: the colours, and a GIF with it
pub fn sheet(id: &str, cur: &Map<String, Value>) -> (String, Vec<Field>) {
    let (title, mut v) = sheet_of(id, cur);
    // (a few words only (a name, commands, a reason): a short box at the end of its row)
    if matches!(id, "requests" | "points" | "moderation" | "games") {
        for x in v.iter_mut().filter(|x| x.kind == "text" && (SHORT.contains(&x.key.as_str()) || x.key.ends_with("Command") || x.key.ends_with("Commands"))) { x.kind = "short"; }
    }
    // (Song Requests, Points, Moderation and Games: a banner first, saying how it's set up now, with its switch)
    if let Some(h) = hero(id, cur) {
        if !h.key.is_empty() { if let Some(at) = v.iter().position(|x| x.key == h.key && x.kind == "toggle") { v.remove(at); } }
        // (Moderation's heading over its switch: the banner says it)
        if id == "moderation" && v.first().is_some_and(|x| x.kind == "head") { v.remove(0); }
        let at = v.iter().position(|x| x.kind != "suiteprev").unwrap_or(0);
        v.insert(at, h);
    }
    // (what it is, at the top: the page's own first line about it goes, so it isn't said twice)
    if about(id).is_some() {
        if let Some(at) = v.iter().take(4).position(|x| x.kind == "note") { v.remove(at); }
    }
    // (One Look for All Your Widgets on: a widget that follows it says so, before its own settings)
    // (and has its switch to keep its own instead, right there)
    if let Some(l) = crate::lookall::of(cur).filter(|_| matches!(id, "panels" | "cam" | "sponsors" | "vis")) {
        let at = v.iter().position(|x| !matches!(&*x.kind, "wizard" | "suiteprev")).unwrap_or(0);
        let own = !l.takes(id);
        v.insert(at, f("toggle", &format!("lookOwn_{id}"), "Keep This Widget's Own Look", if own { "On: this uses the look you pick on this page. Switch it off to match your other widgets again." } else { "One Look for All Your Widgets is on, so this takes its theme, colours and font from there. Switch this on to use the look you pick on this page instead." }, if own { "true" } else { "false" }, ""));
        // (the Sponsor Plug's Style does nothing while it follows: not shown then)
        if !own && id == "sponsors" { v.retain(|x| x.key != "sponsorStyle"); }
    }
    // (Colours, wherever it is: "Yours" is the app theme's own two, and Your Own shows its two boxes)
    for x in v.iter_mut().filter(|x| x.key == "suiteColors") {
        x.extra = x.extra.replace("accent=Yours", "accent=Your App Theme's");
        x.note = "Shared by all the Suite's widgets. Your App Theme's means the two colours of OmniPulse's own theme (App & Look). Album Art takes them from the cover of the song that's playing, and changes with each song. Click a pair to use it, or Your Own to choose both colours yourself.".into();
    }
    if s(cur, "suiteColors") == "custom" && !v.iter().any(|x| x.key == "suiteC1") {
        if let Some(at) = v.iter().position(|x| x.key == "suiteColors") {
            v.insert(at + 1, f("text", "suiteC2", "Second colour", "", s(cur, "suiteC2"), "#ff7ac8"));
            v.insert(at + 1, f("text", "suiteC1", "First colour", "As hex, like #8e9bff. Your theme's colours and the album art's don't change it.", s(cur, "suiteC1"), "#8e9bff"));
        }
    }
    // (a font for the theme picked here: kept for that theme, any Google Font)
    if let Some(at) = v.iter().position(|x| matches!(x.key.as_str(), "suiteTheme" | "panelTheme" | "camTheme")) {
        let theme = if v[at].value.is_empty() { "dark".to_string() } else { v[at].value.clone() };
        let now = theme_font(cur, &theme);
        // (each option "theme:font", as "|" is what's between options)
        let opts = std::iter::once(format!("{theme}:=Theme's Own")).chain(FONTS.iter().map(|n| format!("{theme}:{n}={n}"))).collect::<Vec<_>>().join("|");
        let picked = if now.is_empty() || FONTS.contains(&now.as_str()) { format!("{theme}:{now}") } else { String::new() };
        let fonts = vec![
            f("chips", "fontPick", "Font", "For this theme. Each theme keeps its own.", &picked, &opts),
            f("textenter", "fontCustom", "Or any Google Font", "Type its name as fonts.google.com shows it, like Lobster, then press Enter or click Use It.", if picked.is_empty() { &now } else { "" }, "Lobster"),
        ];
        let after = v.iter().position(|x| x.key == "suiteColors").filter(|c| *c > at).map(|c| c + if s(cur, "suiteColors") == "custom" { 3 } else { 1 }).unwrap_or(at + 1);
        v.splice(after..after, fonts);
    }
    let gif = match id { "goals" => "gifGoals", "timer" => "gifTimer", "latest" => "gifLatest", "raid" => "gifRaid", "hype" => "gifHype", "voteskip" => "gifVoteskip", "wheel" => "gifWheel", "leaderboard" => "gifLeaderboard", "tune" => "gifTune", _ => "" };
    if let Some(at) = v.iter().position(|x| x.key == "suiteTheme") {
        let pal = if s(cur, "suiteColors").is_empty() { "accent" } else { s(cur, "suiteColors") };
        let mut more = vec![f("chips", "suiteColors", "Colours", "Shared by all the Suite's widgets. Your App Theme's uses OmniPulse's own colours. Album Art takes them from the cover of the song that's playing, and changes with each song. Click a pair to use it, or Your Own to choose both colours yourself.", pal, "accent=Your App Theme's|art=Album Art|sunset=Sunset|ocean=Ocean|candy=Candy|mint=Mint|fire=Fire|gold=Gold|mono=Mono|custom=Your Own")];
        if pal == "custom" {
            more.push(f("text", "suiteC1", "First colour", "As hex, like #8e9bff.", s(cur, "suiteC1"), "#8e9bff"));
            more.push(f("text", "suiteC2", "Second colour", "", s(cur, "suiteC2"), "#ff7ac8"));
        }
        // (how see-through the panels are, as Now Playing has it; the wheel and the credits have none)
        if !matches!(id, "wheel" | "credits") {
            let bg = crate::lookall::bg_of(cur);
            more.push(f("chips", "suiteBg", "Background", "How see-through the panels are. As Designed keeps each theme's own. Solid hides what's behind them.", &if bg == 0 { "own".to_string() } else { bg.to_string() }, "own=As Designed|100=Solid|90=90%|75=75%|50=50%|25=25%"));
        }
        if !gif.is_empty() {
            more.push(f("text", gif, "A GIF with it", "A GIF's address (from GIPHY or Tenor: right-click the GIF, Copy Image Address), shown with this widget. Leave it empty for none.", s(cur, gif), "https://…/your.gif"));
            if !s(cur, gif).trim().is_empty() {
                more.push(f("chips", "gifPlace", "Where It Goes", "", if s(cur, "gifPlace").is_empty() { "top" } else { s(cur, "gifPlace") }, "top=On Top|left=Left|right=Right|corner=In the Corner"));
                more.push(f("chips", "gifSize", "GIF Size", "", if s(cur, "gifSize").is_empty() { "medium" } else { s(cur, "gifSize") }, "small=Small|medium=Medium|large=Large"));
            }
        }
        v.splice(at + 1..at + 1, more);
    }
    // (a widget's page, the same order on each: In OBS (its address, and its Try buttons) at the top, under
    // its preview; then its own settings; then the look every widget shares; then its Timing and Motion)
    if matches!(id, "goals" | "timer" | "latest" | "raid" | "hype" | "voteskip" | "wheel" | "leaderboard" | "tune" | "emoterain" | "credits" | "vis" | "cat" | "answers" | "quotes") {
        let obs = |x: &Field| x.kind == "addr" || (x.kind == "link" && x.label.starts_with("Try"));
        let (mut top, rest): (Vec<Field>, Vec<Field>) = std::mem::take(&mut v).into_iter().partition(|x| obs(x));
        // (its address first, then its Try buttons)
        top.sort_by_key(|x| x.kind != "addr");
        let (prev, rest): (Vec<Field>, Vec<Field>) = rest.into_iter().partition(|x| x.kind == "suiteprev");
        v = prev;
        if !top.is_empty() { v.push(f("head", "", "In Your Streaming Software", "", "", "")); v.extend(top); }
        if !rest.is_empty() && rest.first().is_some_and(|x| x.kind != "head") { v.push(f("head", "", "Settings", "", "", "")); }
        v.extend(rest);
        let shared = |k: &str| matches!(k, "suiteTheme" | "suiteColors" | "suiteBg" | "suiteC1" | "suiteC2" | "fontPick" | "fontCustom" | "gifPlace" | "gifSize") || k.starts_with("gif");
        let (look, own): (Vec<Field>, Vec<Field>) = std::mem::take(&mut v).into_iter().partition(|x| shared(&x.key));
        v = own;
        if !look.is_empty() {
            v.push(f("head", "", "Look, for every widget", "", "", ""));
            v.push(f("note", "", "The theme, colours and font are shared by all the Suite's widgets, so they match on stream.", "", "", ""));
            v.push(f("link", "", "One Look for All Your Widgets", if on(cur, "lookAll", false) { "On: Now Playing, alerts, lyrics, panels and the rest take this look too." } else { "Make Now Playing, alerts, lyrics, panels and the rest take this look too." }, "", "sheet:look"));
            v.extend(look);
        }
    }
    // (what it is: first, after its preview; a page with a banner says it there)
    if let Some(t) = about(id).filter(|_| !matches!(id, "requests" | "points" | "moderation" | "games")) {
        let at = v.iter().position(|x| x.kind != "suiteprev").unwrap_or(v.len());
        v.insert(at, f("note", "", t, "", "", ""));
    }
    // (its own Timing and Motion, last: how it comes in and goes out, and how fast)
    let motion = match id { "goals" | "timer" | "latest" | "raid" | "hype" | "voteskip" | "wheel" | "leaderboard" | "tune" => id, _ => "" };
    if !motion.is_empty() {
        let (a, sp) = (format!("{motion}Anim"), format!("{motion}Speed"));
        v.push(f("head", "", "Timing and Motion", "", "", ""));
        v.push(f("chips", &a, "How It Comes In and Goes Out", "As the Suite's is the Suite's Widget Animation, for every widget.", s(cur, &a), "=As the Suite's|rise=Rise|slide=Slide|flip=Flip|pop=Pop|none=Still"));
        v.push(f("chips", &sp, "How Fast", "", if s(cur, &sp).is_empty() { "normal" } else { s(cur, &sp) }, "slow=Slow|normal=Normal|fast=Fast"));
    }
    // (actions side by side: two or more in a row (not web links), one card of buttons, "act=Label|..."; their
    // notes, if any, as its note)
    let mut grouped: Vec<Field> = Vec::with_capacity(v.len());
    let act = |x: &Field| x.kind == "link" && !x.extra.starts_with("url:") && !x.extra.starts_with("http") && !x.extra.is_empty();
    let mut i = 0;
    while i < v.len() {
        let mut j = i;
        while j < v.len() && act(&v[j]) { j += 1; }
        if j - i >= 2 {
            let run: Vec<Field> = v[i..j].to_vec();
            let opts = run.iter().map(|x| format!("{}={}", x.extra.replace(['|', '='], " "), x.label)).collect::<Vec<_>>().join("|");
            let notes = run.iter().filter(|x| !x.note.is_empty()).map(|x| x.note.clone()).collect::<Vec<_>>().join(" ");
            grouped.push(f("buttons", "", "", &notes, "", &opts));
            i = j;
        } else { grouped.push(v[i].clone()); i += 1; }
    }
    let mut v = grouped;
    // (the preview: the colours as hex in its note, and whether there's a GIF)
    let col = suite_colours(cur).map(|(a, b)| format!("{a},{b}")).unwrap_or_default();
    let has_gif = !gif.is_empty() && !s(cur, gif).trim().is_empty();
    for x in v.iter_mut().filter(|x| x.kind == "suiteprev") { x.note = col.clone(); x.n = if has_gif { 1 } else { 0 } + 10 * crate::lookall::bg_of(cur) as i32; }
    looks_shown(cur, &mut v);
    (title, colour_pairs(v))
}

/// Your own two colours (a first and a second, one after the other) as one card: how they blend, each one's swatch
/// and code, and a button that swaps them. The first's key is the card's; the second's key and code are in extra
fn colour_pairs(v: Vec<Field>) -> Vec<Field> {
    let mut out: Vec<Field> = Vec::with_capacity(v.len());
    for x in v {
        let second = x.kind == "colour" && x.key.ends_with("C2") && out.last().is_some_and(|a| a.kind == "colour" && a.key.ends_with("C1") && a.key[..a.key.len() - 1] == x.key[..x.key.len() - 1]);
        if !second { out.push(x); continue; }
        let Some(a) = out.last_mut() else { continue };
        a.kind = "colourpair";
        a.label = "Your Two Colours".into();
        a.note = "Click a colour to change it, or type its code.".into();
        a.extra = format!("{}={}", x.key, x.value);
    }
    out
}

/// Colours and themes as you'd pick them by eye: a palette's choices each with its two colours beside it, your own
/// colours as a swatch to click (Windows' colour picker), the panels' and the webcam overlay's themes as a grid of
/// small previews. (Colours left "" are the app theme's own, filled in as the page is drawn)
fn looks_shown(cur: &Map<String, Value>, v: &mut [Field]) {
    for x in v.iter_mut() {
        match x.key.as_str() {
            "panelColors" | "suiteColors" | "visColors" if x.kind == "chips" => {
                x.kind = "palettes";
                let own = |a: &str, b: &str| (hex_of(cur, a).unwrap_or_default(), hex_of(cur, b).unwrap_or_default());
                x.cols = x.extra.split('|').filter_map(|o| o.split_once('=')).flat_map(|(id, _)| {
                    let (a, b) = match id {
                        "suite" => suite_colours(cur).unwrap_or_default(),
                        "custom" => match x.key.as_str() { "panelColors" => own("panelC1", "panelC2"), "visColors" => own("visC1", "visC2"), _ => own("suiteC1", "suiteC2") },
                        k => colours_of(cur, k, "", "").unwrap_or_default(),
                    };
                    [a, b]
                }).collect();
            }
            "panelLogoColours" if x.kind == "chips" => {
                x.kind = "palettes";
                let (a, b) = panel_colours(cur).unwrap_or_default();
                x.cols = vec![a, b, "#00e5ff".into(), "#ff2bd0".into(), "#ffffff".into(), "#ffffff".into()];
            }
            "panelTheme" if x.kind == "chips" => x.kind = "panelthemes",
            "camTheme" if x.kind == "chips" => x.kind = "camthemes",
            // (your own colours: a swatch; the words' and the background's can go back to the theme's own)
            "panelC1" | "panelC2" | "suiteC1" | "suiteC2" | "visC1" | "visC2" | "panelInk" | "panelBg" if x.kind == "text" => {
                x.kind = "colour";
                x.n = i32::from(matches!(x.key.as_str(), "panelInk" | "panelBg"));
                x.note = x.note.replace("As hex, like #8e9bff. ", "").replace("As hex, like #8e9bff.", "").replace("As hex, like #ffffff. ", "").replace("Leave it empty for the theme's own.", "").trim().to_string();
            }
            _ => {}
        }
    }
}

thread_local! { /// Games: its other sizes shown
    pub static GAMES_MORE: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// When Chat Games run: "scene", "hand" or "always" (not picked yet: as the old Always On switch was)
fn games_when(cur: &Map<String, Value>) -> &str {
    match s(cur, "gamesWhen") { x @ ("scene" | "hand" | "always") => x, _ if on(cur, "gamesAlways", false) => "always", _ => "hand" }
}

/// An account's name as Twitch shows it, capitals and all, once the chatbot's asked for it; its login till then
fn shown_name<'a>(cur: &'a Map<String, Value>, login: &str, name: &str) -> &'a str {
    let (l, n) = (s(cur, login), s(cur, name));
    if n.to_lowercase() == l.to_lowercase() { n } else { l }
}

fn sheet_of(id: &str, cur: &Map<String, Value>) -> (String, Vec<Field>) {
    let step = |k: i32, label: &str, value: &str, url: &str, tip: &str| { let mut x = f("step", "", label, tip, value, url); x.n = k; x };
    let account = |key: &str, label: &str, who: &str, bot: bool, plat: &str| f("account", key, label, if bot { "bot" } else { "channel" }, who, plat);
    match id {
        "history" => ("Action History".into(), {
            let find = s(cur, "historyFind").trim().to_lowercase();
            let all = HISTORY.lock().map(|h| h.clone()).unwrap_or_default();
            let mut v = vec![
                f("note", "", "Every time an action ran, newest first: the last 300 since the chatbot started.", "", "", ""),
                f("text", "historyFind", "Find", "An action's name, a viewer, or what started it.", s(cur, "historyFind"), "Type to find"),
            ];
            let t = |x: &Value, k: &str| x[k].as_str().unwrap_or("").to_string();
            let hits: Vec<&Value> = all.iter().filter(|x| find.is_empty() || [t(x, "name"), t(x, "who"), t(x, "from")].iter().any(|y| y.to_lowercase().contains(&find))).collect();
            if hits.is_empty() { v.push(f("note", "", if all.is_empty() { "Nothing has run yet." } else { "Nothing matches that." }, "", "", "")); }
            for x in hits.into_iter().take(150) {
                let by = [t(x, "who"), t(x, "from")].into_iter().filter(|y| !y.is_empty()).collect::<Vec<_>>().join(", ");
                let how = if t(x, "error").is_empty() { format!("{} ms", x["ms"].as_u64().unwrap_or(0)) } else { format!("didn't finish: {}", t(x, "error")) };
                v.push(f("note", "", &format!("{}  {}{}  ({how})", t(x, "time"), t(x, "name"), if by.is_empty() { String::new() } else { format!(", from {by}") }), "", "", ""));
            }
            v
        }),
        "twitch" => ("Twitch".into(), { let own = own_app(cur, "twitch"); let mut v = vec![
            f("head", "", "Make your own Twitch app (once, about 3 minutes)", "", "", ""),
            step(1, "Open the Twitch developer console and click Register Your Application. Give it any name.", "", "https://dev.twitch.tv/console/apps/create", "Open the Twitch developer console"),
            step(2, "Under OAuth Redirect URLs, add this address:", "http://localhost", "", ""),
            step(3, "Set Category to Chat Bot and Client Type to Public. Then click Create.", "", "", ""),
            step(4, "Click Manage on your new app. Copy its Client ID and paste it below.", "", "", ""),
            f("text", "twitchClientId", "Client ID", "", s(cur, "twitchClientId"), "Paste your Client ID here"),
            f("head", "", "Sign in", "", "", ""),
            account("twitch:channel", "Your channel", shown_name(cur, "login", "loginName"), false, "twitch"),
            account("twitch:bot", "Bot account", shown_name(cur, "botLogin", "botName"), true, "twitch"),
            f("note", "", "To sign in as a different account, copy the link instead. Then open it in a private window or another browser.", "", "", ""),
        ];
            // (OmniPulse's own app: nothing to make, only the sign-ins)
            if !own { v.drain(0..6); }
            if !TWITCH_ID.is_empty() { v.push(f("toggle", "twitchOwnApp", "Use my own Twitch app", "For developers. Most people can leave this off.", if own { "true" } else { "false" }, "")); }
            // (Twitch Shared Chat: a partner's chatters in your chat)
            v.push(f("head", "", "Shared Chat", "", "", ""));
            v.push(f("toggle", "sharedCommands", "Their chatters can use your commands", "When you share chat with another streamer, their viewers' messages show in your Chat Dock, marked with their channel. With this off, they can't use your song requests, actions, games or points. Auto-Ban applies to them either way.", if on(cur, "sharedCommands", false) { "true" } else { "false" }, ""));
            // (a Channel Points reward with a message: a "!command" typed in it isn't run as one, if you say so)
            v.push(f("head", "", "Channel Points", "", "", ""));
            v.push(f("toggle", "rewardCommandsOff", "Ignore commands typed in a reward's message", "When a viewer redeems a reward that asks for a message and types a command in it, like !sr, it isn't run as a command. The reward's own actions still run.", if on(cur, "rewardCommandsOff", false) { "true" } else { "false" }, ""));
            v }),
        "kick" => ("Kick".into(), { let own = own_app(cur, "kick"); let mut v = vec![
            f("toggle", "kickOn", "Use Kick", "The chatbot also answers your Kick chat.", if on(cur, "kickOn", false) { "true" } else { "false" }, ""),
            f("head", "", "Make your own Kick app (once, about 3 minutes)", "", "", ""),
            step(1, "Open Kick's developer settings and click Create App.", "", "https://kick.com/settings/developer", "Open Kick's developer settings"),
            step(2, "For the Redirect URL, use this address:", "http://localhost:8476/kick", "", ""),
            step(3, "Tick every scope, then create the app.", "", "", ""),
            step(4, "Copy the app's Client ID and Client Secret, and paste them below.", "", "", ""),
            f("text", "kickClientId", "Client ID", "", s(cur, "kickClientId"), "Paste your Client ID here"),
            f("password", "kickClientSecret", "Client Secret", "", s(cur, "kickClientSecret"), "Paste your Client Secret here"),
            f("text", "kickChannel", "Your Kick channel", "The name in your kick.com address. It's filled in when you sign in.", s(cur, "kickChannel"), "yourname"),
            f("head", "", "Sign in", "", "", ""),
            account("kick:channel", "Your channel", s(cur, "kickLogin"), false, "kick"),
            account("kick:bot", "Bot account", s(cur, "kickBotLogin"), true, "kick"),
            f("note", "", "To sign in as a different account, copy the link instead. Then open it in a private window on this PC.", "", "", ""),
        ];
            if !own { v.drain(1..8); }
            if !KICK_ID.is_empty() { v.push(f("toggle", "kickOwnApp", "Use my own Kick app", "For developers. Most people can leave this off.", if own { "true" } else { "false" }, "")); }
            v }),
        // (Co-Stream: a guest streamer's accounts beside yours for one event; off, they're signed out and forgotten)
        "shared" => ("Co-Stream".into(), {
            let on_now = on(cur, "sharedOn", false);
            let mut v = vec![
                f("toggle", "sharedOn", "Co-Stream", "Two of you streaming from this PC, one feed, each on your own channel. The guest's chat, follows, subs, gifts, bits and raids come in with yours, marked with their channel. Switching it off signs the guest's accounts out and forgets them.", if on_now { "true" } else { "false" }, ""),
            ];
            if on_now {
                v.push(f("head", "", "Your Guests", "", "", ""));
                v.push(f("note", "", "Add as many guests as are streaming with you, each on Twitch, Kick or YouTube, whether or not you stream there yourself. They're kept only while Co-Stream is on.", "", "", ""));
                for g in shared_guests(cur) {
                    let plat = g["plat"].as_str().unwrap_or("");
                    if !matches!(plat, "twitch" | "kick" | "youtube") { continue; }
                    // (shown by their name; told apart by their login on Twitch, their short name elsewhere)
                    let name = g["login"].as_str().filter(|x| !x.is_empty()).or(g["slug"].as_str()).unwrap_or("");
                    let id = if plat == "twitch" { name } else { g["slug"].as_str().filter(|x| !x.is_empty()).unwrap_or(name) };
                    if name.is_empty() { continue; }
                    let signed = g["token"].as_str().is_some_and(|t| !t.is_empty());
                    let label = format!("Guest's {} Channel", match plat { "kick" => "Kick", "youtube" => "YouTube", _ => "Twitch" });
                    // (one added by name: its row says so, and its last button takes it away)
                    v.push(f("account", &format!("{plat}:guest:{id}"), &label, if signed { "channel" } else { "name" }, name, plat));
                }
                v.push(f("head", "", "Sign a Guest In", "", "", ""));
                v.push(f("note", "", "You get their chat and alerts, and you can send messages as them. To sign in as a guest, copy the link (the second button) and open it in a private window, so your own sign-in stays as it is. Add another guest the same way.", "", "", ""));
                v.push(account("twitch:guest", "Add a Guest's Twitch Channel", "", false, "twitch"));
                v.push(account("kick:guest", "Add a Guest's Kick Channel", "", false, "kick"));
                v.push(f("guestadd", "", "Or Add a Channel by Its Name", "No sign-in. You get their chat (and their alerts on Kick and YouTube), but you can't send messages as them. YouTube guests are added this way.", "", ""));
                v.push(f("head", "", "While it's on", "", "", ""));
                v.push(f("note", "", "The Chat Dock can split by stream (its settings, Split by Stream), a column for you and one for each guest, and its send-to list offers each account. The bot answers commands in the chat they came from. Session Stats shows your numbers; the guests' follow in a later update.", "", "", ""));
            }
            v }),
        // (One Look for All Your Widgets: the Suite's shared look, taken by every widget on stream)
        "look" => ("Look for All Widgets".into(), {
            let on_now = on(cur, "lookAll", false);
            // (its preview: a few widgets as they'd look, each with its own name for the theme; only the Suite's
            // own while the switch is off, and not one that keeps its own look)
            let look = crate::lookall::of(cur);
            let theme = theme_of(cur);
            let mut shown: Vec<String> = ["np", "alerts", "chat", "sponsors"].iter().filter(|w| look.as_ref().is_some_and(|l| l.takes(w))).map(|w| format!("{w}={}", crate::lookall::theme_for(w, &theme))).collect();
            shown.extend(["goals", "latest"].iter().map(|w| format!("{w}={theme}")));
            let mut v = vec![
                f("suiteprev", &shown.join("|"), "", "", "look", &theme),
                f("toggle", "lookAll", "One Look for All Your Widgets", "Every widget on your stream takes the theme, colours, background and font you pick below, so they all match. A widget with no theme of that name gets its nearest. Each widget's own look is kept, and comes back when you switch this off.", if on_now { "true" } else { "false" }, ""),
                f("head", "", "The Look", "", "", ""),
                theme_field(cur),
            ];
            if !on_now { v.push(f("note", "", "The preview shows the Suite's own widgets, as they always share this look. Switch this on to see the rest take it too.", "", "", "")); }
            if on_now {
                v.push(f("head", "", "Widgets That Keep Their Own Look", "", "", ""));
                v.push(f("note", "", "Switch one on and that widget uses the look set on its own page. The Suite's own widgets (goals, the timer, the wheel and the rest) always share the look above.", "", "", ""));
                for (id, name) in crate::lookall::WIDGETS {
                    let key = format!("lookOwn_{id}");
                    v.push(f("toggle", &key, name, match id {
                        "np" => "Its theme and its two colours. Its design (Card, Ticker and the rest) is always its own.",
                        "alerts" => "Their theme and colours. An alert built around a GIF keeps its look either way.",
                        "lyrics" => "The colour of the line being sung.",
                        "chat" => "Its design.",
                        "vis" => "Its colours.",
                        _ => "",
                    }, if on(cur, &key, false) { "true" } else { "false" }, ""));
                }
            }
            v }),
        "tiktok" => ("TikTok (WIP)".into(), vec![
            f("toggle", "ttOn", "Read your TikTok LIVE chat", "TikTok chat shows in your Chat Dock and the Multichat Overlay, its commands start your actions, and gifts and follows become alerts.", if on(cur, "ttOn", false) { "true" } else { "false" }, ""),
            f("text", "ttUser", "Your TikTok name", "Your @name, like @yourname, or your profile's link. OmniPulse connects once you're live.", s(cur, "ttUser"), "@yourname"),
            f("note", "", "Still being built (WIP). No sign-in needed: it reads your LIVE's chat by your name. TikTok has no official way for apps to read chat, so this can miss messages, and it can stop working when TikTok changes something. It's read only, so the Suite doesn't post replies in TikTok's chat.", "", "", ""),
        ]),
        "lights" => ("Lights (WIP)".into(), {
            let st = lights_now();
            let count = |n: usize, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
            let mut v = vec![
                f("note", "", "Your actions can change your lights: a colour, a flash or a pulse for a gifted sub, a raid, or anything else. Link your lights here. Then add a Set the Lights step to an action (Actions, then Add a Step > Lights). OmniPulse reaches them on your home network. Still being built (WIP).", "", "", ""),
                f("note", "", "Don't have Hue, Govee or Nanoleaf? Most low-cost Wi-Fi bulbs and strips are Smart Life (Tuya) lights, whatever the brand on the box. Home Assistant, at the bottom, reaches most of the rest.", "", "", ""),
                f("head", "", "Philips Hue (WIP)", "", "", ""),
            ];
            match &st.hue {
                Some(h) => {
                    v.push(f("status", "", &format!("Linked to your Hue Bridge: {}{}.", count(h.lights.len(), "light", "lights"), if h.rooms.is_empty() { String::new() } else { format!(" in {}", count(h.rooms.len(), "room", "rooms")) }), "ok", "", ""));
                    v.push(f("buttons", "", "", "Look for New Lights also picks up lights and rooms you've renamed in the Hue app.", "", "lights:hue:refresh=Look for New Lights|lights:hue:forget=Unlink"));
                }
                None => {
                    v.push(step(1, "Click Find My Bridge. You need a Hue Bridge on your home network: bulbs set up over Bluetooth alone can't be reached.", "", "", ""));
                    v.push(step(2, "Press the round button on top of the bridge.", "", "", ""));
                    v.push(step(3, "Click Link. You have 30 seconds from when you press the button.", "", "", ""));
                    v.push(f("text", "hueAddress", "Bridge Address", "Find My Bridge fills this in. Or type it: the Hue app shows it under Settings > My Hue System, then your bridge.", s(cur, "hueAddress"), "192.168.1.20"));
                    v.push(f("buttons", "", "", "", "", "lights:hue:find=Find My Bridge|lights:hue:link=Link"));
                }
            }
            v.push(f("head", "", "Govee (WIP)", "", "", ""));
            if !st.govee.is_empty() { v.push(f("status", "", &format!("{} found.", count(st.govee.len(), "Govee light", "Govee lights")), "ok", "", "")); }
            v.push(step(1, "In the Govee Home app, open a light, tap the gear, and switch on LAN Control. Do this for each light. A light with no LAN Control switch can't be reached.", "", "", ""));
            v.push(step(2, "Click Find My Govee Lights.", "", "", ""));
            v.push(f("buttons", "", "", "A Govee light is listed by its model and the end of its ID. Use Try Them below to see which is which.", "", if st.govee.is_empty() { "lights:govee:find=Find My Govee Lights" } else { "lights:govee:find=Find My Govee Lights|lights:govee:forget=Forget Them" }));
            v.push(f("head", "", "Nanoleaf (WIP)", "", "", ""));
            if !st.nanoleaf.is_empty() { v.push(f("status", "", &format!("Linked: {}.", st.nanoleaf.iter().map(|n| n.name.as_str()).collect::<Vec<_>>().join(", ")), "ok", "", "")); }
            v.push(step(1, "Click Find My Nanoleaf. This works for panels with their own controller (Light Panels, Canvas, Shapes, Elements, Lines). Bulbs and strips that only pair over Bluetooth or Thread can't be reached.", "", "", ""));
            v.push(step(2, "On the controller, hold the power button for 5 to 7 seconds, until its light starts flashing.", "", "", ""));
            v.push(step(3, "Click Link. You have 30 seconds.", "", "", ""));
            v.push(f("text", "nanoAddress", "Panels' Address", "Find My Nanoleaf fills this in. Or type it: the Nanoleaf app shows it in the device's settings, as its IP address.", s(cur, "nanoAddress"), "192.168.1.30"));
            v.push(f("buttons", "", "", "", "", if st.nanoleaf.is_empty() { "lights:nano:find=Find My Nanoleaf|lights:nano:link=Link" } else { "lights:nano:find=Find My Nanoleaf|lights:nano:link=Link|lights:nano:forget=Unlink" }));
            v.push(f("head", "", "Elgato (WIP)", "", "", ""));
            if !st.elgato.is_empty() { v.push(f("status", "", &format!("Linked: {}.", st.elgato.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ")), "ok", "", "")); }
            v.push(step(1, "Click Find My Elgato Lights. This works for Key Light, Key Light Air, Ring Light and Light Strip, on the same network as this PC. Nothing needs switching on in Control Center.", "", "", ""));
            v.push(f("text", "elgatoAddress", "Light's Address", "If it isn't found, type its IP address: Control Center shows it in the light's settings.", s(cur, "elgatoAddress"), "192.168.1.40"));
            v.push(f("buttons", "", "", "Elgato lights are white only: a colour sets how warm the light is.", "", if st.elgato.is_empty() { "lights:elgato:find=Find My Elgato Lights|lights:elgato:add=Add by Address" } else { "lights:elgato:find=Find My Elgato Lights|lights:elgato:add=Add by Address|lights:elgato:forget=Forget Them" }));
            v.push(f("head", "", "Smart Life and Tuya (WIP)", "", "", ""));
            let ready = omnipulse_core::lights::counts(&st).4;
            let waiting = st.tuya.len() - ready.min(st.tuya.len());
            if ready > 0 { v.push(f("status", "", &format!("{} linked.", count(ready, "Smart Life light", "Smart Life lights")), "ok", "", "")); }
            if waiting > 0 { v.push(f("status", "", &format!("{} found on your home network yet. Switch {} on at the wall, then click Look for Them Again.", if waiting == 1 { "1 more device hasn't been".to_string() } else { format!("{waiting} more devices haven't been") }, if waiting == 1 { "it" } else { "them" }), "", "warn", "")); }
            if !st.tuya.is_empty() { v.push(f("buttons", "", "", "Look for Them Again finds lights that were switched off, or that have moved on your home network.", "", "lights:tuya:refresh=Look for Them Again|lights:tuya:forget=Forget Them")); }
            match if cfg!(test) { None } else { omnipulse_core::lights_tuya::qr_waiting() } {
                Some(code) => {
                    v.push(step(1, "Open the Smart Life app on your phone. Tap the scan icon at the top right (or +, then Scan) and scan this code.", "", "", ""));
                    v.push(f("qr", "", "", "", &code, ""));
                    v.push(step(2, "Tap Confirm on your phone. Then click I've Scanned It.", "", "", ""));
                    v.push(f("buttons", "", "", "Your lights need to be switched on at the wall. OmniPulse listens for them for about 10 seconds.", "", "lights:tuya:done=I've Scanned It|lights:tuya:cancel=Cancel"));
                }
                None => {
                    v.push(f("note", "", "For lights you set up in the Smart Life or Tuya Smart app. You sign in once, with a QR code. OmniPulse reads each light's own key, signs out again, and from then on talks to your lights on your home network. It's the same sign-in Home Assistant uses.", "", "", ""));
                    v.push(step(1, "In the Smart Life app, tap Me, then the gear at the top right, then Account and Security. Your User Code is on that page.", "", "", ""));
                    v.push(step(2, "Type your User Code below. Then click Show My QR Code.", "", "", ""));
                    v.push(f("text", "tuyaCode", "User Code", "Capital and small letters matter.", s(cur, "tuyaCode"), "Type your User Code here"));
                    v.push(f("buttons", "", "", if st.tuya.is_empty() { "" } else { "Added a light in the Smart Life app? Sign in again to link it." }, "", "lights:tuya:qr=Show My QR Code"));
                    v.push(f("note", "", "Another way, if the QR code ever stops working: make a free account at iot.tuya.com, create a cloud project, and link your Smart Life app to it (Devices, then Link Tuya App Account). Then paste the project's Access ID and Access Secret here. OmniPulse uses them once and doesn't keep them.", "", "", ""));
                    v.push(f("text", "tuyaId", "Access ID", "", s(cur, "tuyaId"), "From your project's Overview"));
                    v.push(f("password", "tuyaSecret", "Access Secret", "", s(cur, "tuyaSecret"), "From your project's Overview"));
                    v.push(f("buttons", "", "", "", "", "lights:tuya:dev=Find My Lights With These"));
                }
            }
            v.push(f("head", "", "Home Assistant (WIP)", "", "", ""));
            match &st.ha {
                Some(a) => {
                    v.push(f("status", "", &format!("Linked to Home Assistant: {}.", count(a.lights.len(), "light", "lights")), "ok", "", ""));
                    v.push(f("buttons", "", "", "Look for New Lights also picks up lights you've renamed in Home Assistant.", "", "lights:ha:refresh=Look for New Lights|lights:ha:forget=Unlink"));
                }
                None => {
                    v.push(f("note", "", "Home Assistant is a free program you run at home. It reaches most lights, including ones that otherwise only work through their maker's app (Kasa, Wyze and more).", "", "", ""));
                    v.push(step(1, "In Home Assistant, click your name (bottom left) and open the Security tab. Under Long-Lived Access Tokens, click Create Token. Copy the token.", "", "", ""));
                    v.push(step(2, "Paste the token below, with Home Assistant's address. Then click Link.", "", "", ""));
                    v.push(f("text", "haAddress", "Address", "Where you open Home Assistant in your browser.", s(cur, "haAddress"), "homeassistant.local:8123"));
                    v.push(f("password", "haToken", "Token", "", s(cur, "haToken"), "Paste the token here"));
                    v.push(f("buttons", "", "", "", "", "lights:ha:link=Link"));
                }
            }
            v.push(f("head", "", "Try Them", "", "", ""));
            let names = omnipulse_core::lights::names(&st);
            if names.is_empty() { v.push(f("note", "", "Nothing's linked yet. Once a light is, you can try it here.", "", "", "")); }
            else {
                v.push(f("note", "", "Each one flashes green for 3 seconds, then goes back to how it was.", "", "", ""));
                // (a few to a row, by how wide their names are, so a row never runs off the page)
                let (mut row, mut wide) = (Vec::new(), 0usize);
                for (i, n) in names.iter().enumerate().take(60) {
                    let w = n.chars().count() * 8 + 46;
                    if !row.is_empty() && wide + w > 700 { v.push(f("buttons", "", "", "", "", &row.join("|"))); row.clear(); wide = 0; }
                    row.push(format!("lights:try:{i}={}", n.replace(['|', '='], " ")));
                    wide += w;
                }
                if !row.is_empty() { v.push(f("buttons", "", "", "", "", &row.join("|"))); }
            }
            v.push(f("head", "", "Other Lights", "", "", ""));
            v.push(f("note", "", "Lights that only work through Google Home, Alexa or their maker's own app can't be reached directly yet. If yours were set up in the Smart Life or Tuya Smart app, use Smart Life and Tuya above. Home Assistant can reach most others.", "", "", ""));
            v }),
        "obs" => ("OBS".into(), vec![
            f("toggle", "obsOn", "Connect to OBS", "Your actions can switch scenes, show or hide sources, and more.", if on(cur, "obsOn", false) { "true" } else { "false" }, ""),
            step(1, "In OBS, open Tools, then WebSocket Server Settings. Tick Enable WebSocket server.", "", "", ""),
            step(2, "Click Show Connect Info. Copy the password and paste it below.", "", "", ""),
            f("password", "obsPassword", "Password", "", s(cur, "obsPassword"), "Paste the OBS password here"),
            f("text", "obsAddress", "Address", "Leave this as it is if OBS runs on this PC.", s(cur, "obsAddress"), "127.0.0.1:4455"),
            f("note", "", "Use Aitum Vertical or Aitum Multistream in OBS? Your actions can reach them too, through this connection. Nothing else needs setting up.", "", "", ""),
        ]),
        "wavelink" => ("Elgato Wave Link (WIP)".into(), vec![
            f("toggle", "wlOn", "Connect to Wave Link", "Your actions can change Wave Link's channels, mixes and microphone: volumes, mutes, effects, and which headphones you hear it through.", if on(cur, "wlOn", false) { "true" } else { "false" }, ""),
            step(1, "Open Wave Link 3 on this PC. Nothing needs setting up in it: OmniPulse finds it.", "", "", ""),
            f("note", "", "Wave Link 3 only. Elgato hasn't published a way for other apps to control it, so this talks to it the way Elgato's own Stream Deck plugin does. An update to Wave Link could stop it working until OmniPulse catches up.", "", "", ""),
        ]),
        "vts" => ("VTube Studio".into(), vec![
            f("toggle", "vtsOn", "Connect to VTube Studio", "Your actions can run your model's hotkeys, turn expressions on or off, and load a model.", if on(cur, "vtsOn", false) { "true" } else { "false" }, ""),
            step(1, "In VTube Studio, open Settings, then General. Turn on Start API.", "", "", ""),
            step(2, "Switch Connect to VTube Studio on above. VTube Studio asks whether to allow OmniPulse: click Allow.", "", "", ""),
            f("text", "vtsAddress", "Address", "Leave this as it is if VTube Studio runs on this PC.", s(cur, "vtsAddress"), "127.0.0.1:8001"),
        ]),
        "youtube" => ("YouTube".into(), vec![
            f("toggle", "ytOn", "Read your YouTube live chat", "YouTube chat shows in your Chat Dock and the Multichat Overlay, its commands start your actions, and Super Chats, new members and gifted memberships become alerts.", if on(cur, "ytOn", false) { "true" } else { "false" }, ""),
            f("text", "ytChannel", "Your channel", "Your @handle, like @yourname, or your channel's link. OmniPulse finds your stream once you're live. A stream's own link works too.", s(cur, "ytChannel"), "@yourname"),
            f("note", "", "No sign-in needed: it reads your chat as YouTube's own chat window does. For now it's read only, so the Suite doesn't post replies in YouTube's chat.", "", "", ""),
        ]),
        "meld" => ("Meld Studio".into(), vec![
            f("toggle", "meldOn", "Connect to Meld Studio", "Your actions can switch scenes, show or hide layers, turn effects on or off, record clips, and more. Changing scenes or going live in Meld can start actions too.", if on(cur, "meldOn", false) { "true" } else { "false" }, ""),
            step(1, "Open Meld Studio on this PC. Nothing needs setting up in it: OmniPulse finds it.", "", "", ""),
            f("text", "meldAddress", "Address", "Leave this as it is if Meld runs on this PC. For another PC, turn on Allow remote connections in Meld's Settings > Advanced, and put that PC's address here.", s(cur, "meldAddress"), "127.0.0.1:13376"),
        ]),
        "slobs" => ("Streamlabs Desktop".into(), vec![
            f("toggle", "slobsOn", "Connect to Streamlabs Desktop", "Your actions can switch scenes, show or hide sources, mute, and start or stop the stream. Changing scenes or going live in Streamlabs can start actions too.", if on(cur, "slobsOn", false) { "true" } else { "false" }, ""),
            step(1, "In Streamlabs Desktop, open Settings, then Remote Control.", "", "", ""),
            step(2, "Click the QR code, then Show Details. Copy the API Token and paste it below.", "", "", ""),
            f("password", "slobsToken", "API Token", "", s(cur, "slobsToken"), "Paste the API Token here"),
            f("text", "slobsAddress", "Address", "Leave this as it is if Streamlabs runs on this PC.", s(cur, "slobsAddress"), "127.0.0.1:59650"),
        ]),
        "streamlabs" => ("Streamlabs".into(), vec![
            step(1, "Open your Streamlabs API settings and go to API Tokens.", "", "https://streamlabs.com/dashboard#/settings/api-settings", "Open Streamlabs' API settings"),
            step(2, "Copy your Socket API Token and paste it below.", "", "", ""),
            f("password", "streamlabsToken", "Socket API Token", "Donations then show as alerts, and can start your actions. Leave it empty to turn this off.", s(cur, "streamlabsToken"), "Paste your Socket API Token here"),
        ]),
        "software" => ("Streaming Software".into(), {
            let app = if s(cur, "streamApp").is_empty() { if on(cur, "meldOn", false) { "meld" } else if on(cur, "slobsOn", false) { "slobs" } else { "obs" } } else { s(cur, "streamApp") };
            let mut v = vec![
                f("note", "", "The app you stream with. Your actions can switch its scenes, show or hide sources, and more, and its scene changes can start actions. You can connect more than one.", "", "", ""),
                f("chips", "streamApp", "Your App", "", app, "obs=OBS|meld=Meld Studio|slobs=Streamlabs Desktop|vts=VTube Studio|wavelink=Wave Link"),
            ];
            v.extend(sheet_of(app, cur).1);
            v
        }),
        // (the Scene Creator: a whole scene from your pictures, your words, the widgets and frames round your game's
        // HUD, shown by one page. Its editor fills the page; these rows are the column beside it: what's picked, or
        // the scene's own settings when nothing is)
        "scene" => ("Scene Creator (WIP)".into(), {
            // (the wide scene or the tall one: each with its own settings)
            let tall = crate::scene::tall();
            let (sw, sh) = crate::scene::dims();
            let items = crate::scene::items(s(cur, &crate::scene::k("sceneItems")));
            let sel = n(cur, &crate::scene::k("sceneSel")).parse::<f64>().unwrap_or(-1.0) as i64;
            let mut v = vec![f("sceneedit", "", "", "", "", "")];
            if let Some(it) = usize::try_from(sel).ok().and_then(|i| items.get(i)) {
                let (x, y, w, h) = crate::scene::rect(it);
                v.push(f("head", "", &crate::scene::name_of(it), "", "", ""));
                let frame = crate::scene::is_frame(it);
                if it["kind"] == "text" {
                    v.push(f("text", "sceneTxt", "Words", "", it["text"].as_str().unwrap_or(""), crate::scene::WORDS));
                    v.push(f("text", "sceneTxtCol", "Colour", "As hex, like #ffffff for white.", it["color"].as_str().unwrap_or("#ffffff"), "#ffffff"));
                    v.push(f("chips", "sceneTxtLook", "Look", "", it["look"].as_str().unwrap_or("bold"), "plain=Plain|bold=Bold|shadow=Bold With a Shadow|outline=Outlined"));
                }
                if frame {
                    let g = |k: &str, d: &str| it[k].as_str().map(String::from).unwrap_or_else(|| d.to_string());
                    v.push(f("chips", "sceneF_style", "Style", "", &g("style", "brackets"), "brackets=Corner Brackets|glow=Glow|neon=Neon|double=Double Line|tech=Tech|soft=Soft Gradient|ribbon=Ribbon|dashed=Dashed|dots=Corner Dots|glass=Glass"));
                    v.push(f("chips", "sceneF_anim", "Animation", "A Light Running Round and Scan Line draw the eye most. Still is the calmest.", &it["anim"].as_str().map(String::from).unwrap_or_else(|| if it["pulse"].as_bool() == Some(true) { "pulse".into() } else { "none".into() }), "none=Still|pulse=Slow Pulse|breathe=Breathing Glow|run=A Light Running Round|march=Marching Dashes|spin=Spinning Segments|scan=Scan Line|draw=Draws Itself|flicker=Flicker"));
                    v.push(f("chips", "sceneF_thick", "Line", "", &it["thick"].as_f64().unwrap_or(1.0).to_string(), "0.6=Thin|1=Normal|1.6=Thick|2.4=Heavy"));
                    v.push(f("toggle", "sceneF_round", "Rounded Corners", "", if it["round"].as_bool() == Some(true) { "true" } else { "false" }, ""));
                    v.push(f("toggle", "sceneF_fill", "A Faint Tint Inside", "", if it["fill"].as_bool() == Some(true) { "true" } else { "false" }, ""));
                    v.push(f("chips", "sceneF_shape", "Shape", "Traced follows the part's own outline in your screenshot, like a slanted ability slot. The others are drawn in its box.", &g("shape", "rect"), &crate::hud::SHAPES.iter().map(|(k, n)| format!("{k}={n}")).collect::<Vec<_>>().join("|")));
                    v.push(f("text", "sceneF_label", "Label", "Words above it, like MAP. Leave it empty for none.", &g("label", ""), "MAP"));
                    v.push(f("chips", "sceneF_labelStyle", "Label Style", "", &g("labelStyle", "plain"), "plain=Plain|glow=Glowing|tag=Tag|pill=Pill|cut=Cut Corner"));
                    v.push(f("chips", "sceneF_pad", "Room Around It", "", &it["pad"].as_f64().unwrap_or(6.0).to_string(), "0=None|6=A Little|14=More|24=Lots"));
                    v.push(f("buttons", "", "", "Fit It Again wraps it around the part under it again, after you've moved it. Same Look for All gives every frame this one's look.", "", "scene:snap=Fit It Again|scene:same=Same Look for All"));
                }
                let op = it["op"].as_f64().unwrap_or(100.0);
                let op = [100.0, 75.0, 50.0, 25.0].into_iter().min_by(|a: &f64, b: &f64| (a - op).abs().total_cmp(&(b - op).abs())).unwrap_or(100.0);
                v.push(f("chips", "sceneOp", "See-Through", "How much of what's under it shows through it.", &op.to_string(), "100=Not at All|75=A Little|50=Half|25=Mostly"));
                // (where it is, said under the buttons: in the row's value too, so the row's drawn again when it moves)
                let place = format!("It's {w} × {h} now, {x} from the left and {y} from the top. The scene is {sw} × {sh}.");
                // (in a narrow column: two buttons to a row)
                if frame { v.push(f("note", "", &place, "", "", "")); }
                else {
                    v.push(f("buttons", "", "", "", "", "scene:fill=Fill the Scene|scene:inside=Fit Inside"));
                    v.push(f("buttons", "", "", &place, &place, "scene:real=Real Size|scene:centre=Centre It"));
                }
                v.push(f("buttons", "", "", "", "", "scene:front=Bring to Front|scene:back=Send to Back"));
                v.push(f("buttons", "", "", "The ones higher in the list cover the ones under them.", "", "scene:up=Up One|scene:down=Down One"));
                v.push(f("buttons", "", "", "Make a Copy puts another one just beside it (Ctrl+D).", "", "scene:dup=Make a Copy|scene:del=Take It Away"));
                v.push(f("buttons", "", "", "", "", "scene:none=Done With It"));
                return ("Scene Creator (WIP)".into(), v);
            }
            v.push(f("note", "", "Put a whole scene together from your pictures, your words, OmniPulse's widgets and frames around your game's HUD. It goes in your streaming software as one Browser source. It's new and still being built (WIP).", "", "", ""));
            if tall {
                v.push(f("note", "", "This is your tall scene (9:16), for a phone-shaped stream like TikTok or YouTube Shorts. It's separate from your wide one: click Wide above the scene to go back to that.", "", "", ""));
                if items.is_empty() && !crate::scene::items(s(cur, "sceneItems")).is_empty() {
                    v.push(f("buttons", "", "", "Copies what's in your wide scene, in the same places across and down, for you to move where they suit a tall stream.", "", "scene:fromwide=Copy From Your Wide Scene"));
                }
            }
            v.push(f("chips", "sceneAdd", "Add a Widget", "It lands in the middle of your scene. Each widget keeps its settings on its own page. One that only shows when something happens, like an alert, is an empty box till then.", "", &crate::scene::WIDGETS.iter().map(|w| format!("{}={}", w.0, w.2)).collect::<Vec<_>>().join("|")));
            v.push(f("head", "", "Your Game's Screenshot", "", "", ""));
            if s(cur, &crate::scene::k("sceneGuidePath")).is_empty() {
                v.push(f("note", "", "Put a screenshot of your game under your scene while you work, to line things up with your game and frame its HUD. It's never shown on stream. Take one with Win+Shift+S at the resolution you stream.", "", "", ""));
                v.push(f("buttons", "", "", "", "", "scene:guide:paste=Paste a Screenshot|scene:guide:choose=Choose a File"));
            } else {
                v.push(f("toggle", "sceneGuideShow", "Show It Under Your Scene", "Only you see it, here. It's never shown on stream.", if cur.get("sceneGuideShow").and_then(|v| v.as_bool()) == Some(false) { "false" } else { "true" }, ""));
                v.push(f("buttons", "", "", "", "", "scene:guide:paste=Paste a New One|scene:guide:choose=Choose a File"));
                v.push(f("buttons", "", "", "Your frames stay where they are. Move them if your HUD has moved.", "", "scene:guide:forget=Take the Screenshot Away"));
            }
            v.push(f("chips", "suiteColors", "Frame Colours", "Shared with the Suite's widgets.", if s(cur, "suiteColors").is_empty() { "accent" } else { s(cur, "suiteColors") }, "accent=Yours|art=Album Art|sunset=Sunset|ocean=Ocean|candy=Candy|mint=Mint|fire=Fire|gold=Gold|mono=Mono|custom=Your Own"));
            v.push(f("head", "", "Add It to Your Stream", "", "", ""));
            let mut a = if tall { addr("/scene?tall=1", "Click Save first: your stream shows the scene as it was last saved. Then add this address as a Browser source the size of your vertical canvas, 1080 × 1920. A widget in it doesn't need a source of its own any more.") }
                else { addr("/scene", "Click Save first: your stream shows the scene as it was last saved. Then add this address as a Browser source the size of your canvas, 1920 × 1080. A widget in it doesn't need a source of its own any more.") };
            // (the raid's clip plays only from localhost: Twitch's player checks where it's opened)
            if crate::scene::has_raid(&items) { a.value = a.value.replace("127.0.0.1", "localhost"); }
            v.push(a);
            if !tall && items.iter().any(crate::scene::is_frame) && cur.get("sceneHudMoved").is_some_and(|v| v.as_bool() == Some(true) || v.as_str() == Some("true")) {
                v.push(f("note", "", "Your HUD frames used to have their own address (/hud). If you added that as a source, you can take it out once the scene's in: the frames are part of your scene now.", "", "", ""));
            }
            v.push(f("link", "", "See It in a Window", "The real scene, on a checked ground, with each widget showing a sample.", "", "realprev:scene"));
            v }),
        "sponsors" => ("Sponsor Plug".into(), {
            let or = |k: &str, d: &'static str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
            // (its preview: the first sponsor (or a made-up one), its name in look, its line in spot)
            let first = list_items(s(cur, "sponsorList")).into_iter().find(|x| !x.trim().is_empty()).unwrap_or_else(|| "Vex Milk: Code YOU for 10% off".into());
            let (name, line) = first.split_once(':').map(|(a, b)| (a.trim().to_string(), b.trim().to_string())).unwrap_or((first.trim().to_string(), String::new()));
            vec![
                // (its logo's letter in extra: the first of its name)
                f("suiteprev", &line, &name, "", "sponsors", &name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_else(|| "S".into())),
                f("note", "", "Your sponsors, one at a time (or all together), each with its logo, its name and a line: a code, a link or a deal.", "", "", ""),
                f("list", "sponsorList", "Your sponsors", "One each, its name, a colon, then its line, like Vex Milk: Code YOU for 10% off.", s(cur, "sponsorList"), ""),
                f("list", "sponsorLogos", "Their logos", "A logo's address for each, in the same order (a PNG with a see-through background is best). Leave one empty for its first letter.", s(cur, "sponsorLogos"), ""),
                f("text", "sponsorTag", "Heading", "Shown small above each one. Leave it empty for none.", s(cur, "sponsorTag"), "Sponsored by"),
                f("head", "", "How it looks", "", "", ""),
                f("chips", "sponsorStyle", "Style", "", &or("sponsorStyle", "card"), "card=Card|pill=Pill|glass=Glass|neon=Neon|comic=Comic|minimal=Minimal"),
                f("toggle", "sponsorColoured", "In your colours", "The card in the two colours you picked for the Suite's widgets.", if on(cur, "sponsorColoured", false) { "true" } else { "false" }, ""),
                f("chips", "sponsorAlign", "Alignment", "", &or("sponsorAlign", "left"), "left=Left|centre=Centre|right=Right"),
                f("chips", "sponsorMotion", "How Each Comes In", "", &or("sponsorMotion", "rise"), "rise=Rise|slide=Slide|flip=Flip|pop=Pop|type=Typewriter|none=None"),
                f("toggle", "sponsorAll", "All together", "Side by side, not one at a time.", if on(cur, "sponsorAll", false) { "true" } else { "false" }, ""),
                f("chips", "sponsorSecs", "Each One Shows For", "", &or("sponsorSecs", "10"), "5=5 s|10=10 s|15=15 s|30=30 s|60=1 min"),
                addr("/sponsors", "About 920 × 180."),
            ]
        }),
        "panels" => ("Panels".into(), {
            let or = |k: &str, d: &'static str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
            // (your saved templates: their names, to load or delete)
            let tpls: Vec<String> = serde_json::from_str::<Value>(s(cur, "panelTemplates")).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter_map(|t| t["name"].as_str().map(String::from)).collect();
            let chips = tpls.iter().map(|n| format!("{}={}", n.replace(['|', '='], " "), n.replace(['|', '='], " "))).collect::<Vec<_>>().join("|");
            // (the preview and Save are the page's right half: these are its left)
            let mut v = vec![
                f("note", "", "Make your channel's panels here, watch them change on the right, then click Open in Your Browser. Each panel there has a Save as PNG button: add them on Twitch (your channel, About, Edit Panels) or Kick.", "", "", ""),
                f("head", "", "1. Your panels", "", "", ""),
                f("note", "", "Give each panel a title, and any words to go under it. Click a panel's words, or Edit Words, to write them. Format them as in any word processor: Ctrl+B for bold, Ctrl+I for italics, and the list buttons for a list. Each panel's icon is picked from its title. Click the icon to choose another, or to use a picture of your own.", "", "", ""),
            ];
            // (each panel its own card: its title, its words with their buttons, its icon, moved or taken out)
            let list = panels(cur);
            for (i, p) in list.iter().enumerate() {
                // (its icon chosen, and its picture made into an icon, in its note: "key|address")
                let mut card = f("panelcard", &format!("pnl:{i}"), &p.title, &format!("{}|{}", p.icon, p.mask), &p.body, &p.img);
                card.n = i as i32;
                v.push(card);
            }
            if list.len() < PANELS_MAX { v.push(f("buttons", "", "", "", "", "pnl:add=+ Add a Panel")); }
            v.extend([
                f("toggle", "panelExtended", "Always put the words under the title", "Each panel shows its title with all its words under it, as tall as they need (up to Twitch's 600). When this is off, a few words show beside the title instead, and a panel with more words, or a list, grows to fit them anyway.", if on(cur, "panelExtended", false) { "true" } else { "false" }, ""),
                f("toggle", "panelPowered", "Add a Powered by OmniPulse panel", "One more at the end, in the same look, with OmniPulse's logo, so viewers can find the app your stream runs on.", if on(cur, "panelPowered", true) { "true" } else { "false" }, ""),
                f("chips", "panelLogoColours", "Logo Colours", "", if s(cur, "panelLogoColours").is_empty() { "theme" } else { s(cur, "panelLogoColours") }, "theme=Your Colours|omnipulse=OmniPulse's Own|plain=Plain"),
                f("head", "", "2. How they look", "", "", ""),
                f("chips", "panelTheme", "Theme", "", &or("panelTheme", "dark"), "dark=Dark|glass=Glass|neon=Neon|comic=Comic|pastel=Pastel|y2k=Y2K|pixel=Pixel|gradient=Gradient|minimal=Minimal|synthwave=Synthwave|paper=Paper Note|bauhaus=Bauhaus|holo=Holo Foil|terminal=Terminal|watercolour=Watercolour|cyber=Cyber|galaxy=Galaxy|ticket=Ticket"),
                f("chips", "panelColors", "Colours", "The theme's two colours. Same as Your Widgets uses the Suite widgets' colours.", if s(cur, "panelColors").is_empty() { "suite" } else { s(cur, "panelColors") }, "suite=Same as Your Widgets|accent=OmniPulse's Look|art=Album Art|sunset=Sunset|ocean=Ocean|candy=Candy|mint=Mint|fire=Fire|gold=Gold|mono=Mono|custom=Your Own"),
            ]);
            // (the logo's colours: only with its panel on)
            if !on(cur, "panelPowered", true) { v.retain(|x| x.key != "panelLogoColours"); }
            if s(cur, "panelColors") == "custom" {
                v.push(f("text", "panelC1", "First colour", "As hex, like #8e9bff.", s(cur, "panelC1"), "#8e9bff"));
                v.push(f("text", "panelC2", "Second colour", "", s(cur, "panelC2"), "#ff7ac8"));
            }
            v.extend([
                f("text", "panelInk", "Words colour", "As hex, like #ffffff. Leave it empty for the theme's own.", s(cur, "panelInk"), "The theme's own"),
                f("text", "panelBg", "Background colour", "Replaces a plain background (Dark, Neon, Comic, Y2K, Pastel, Pixel, Paper Note, Bauhaus, Terminal, Watercolour, Galaxy, Ticket). Leave it empty for the theme's own.", s(cur, "panelBg"), "The theme's own"),
                f("chips", "panelShape", "Corners", "", &or("panelShape", "rounded"), "rounded=Rounded|square=Square|pill=Round Ends"),
                f("chips", "panelHeight", "Size", "Header is Twitch's usual 320 × 100. Square (320 × 320) suits a badge or a partner's logo.", &or("panelHeight", "medium"), "short=Short|medium=Header|tall=Tall|square=Square"),
                f("toggle", "panelIcons", "Icons", "An icon beside each title.", if on(cur, "panelIcons", true) { "true" } else { "false" }, ""),
                f("chips", "panelScale", "Sharpness", "Sharp saves them at twice the size, so words and logos stay crisp on high-density screens. Twitch shows them the same size either way.", &or("panelScale", "2"), "2=Sharp|1=Standard"),
                f("head", "", "3. Templates", "", "", ""),
                f("text", "panelTplName", "Template name", "Save this look and these panels under a name, to come back and change them later.", s(cur, "panelTplName"), "My panels"),
                f("link", "", "Save as a template", "A template with the same name is replaced.", "", "tpl:save"),
            ]);
            if !tpls.is_empty() {
                v.push(f("chips", "panelTplLoad", "Load a Template", "Brings back the look and the panels you saved.", "", &chips));
                v.push(f("chips", "panelTplDel", "Delete a Template", "", "", &chips));
            }
            v
        }),
        // (the Webcam Overlay: its editor fills the page (the overlay, its parts listed beside it, each picked by a
        // click and dragged to another side); these rows are the column beside it: the picked part's, else the
        // frame's look, how the parts look, and how to add it to your stream)
        "cam" => ("Webcam Overlay (WIP)".into(), {
            let or = |k: &str, d: &'static str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
            let mut v = vec![f("camedit", "", "", "", "", "")];
            let a = cam_arrange(cur);
            let sel = CAM_SEL.with(|c| c.borrow().clone());
            if let Some((id, name, dflt, place, size)) = CAM_PARTS.iter().find(|p| p.0 == sel) {
                let k = format!("camP_{id}");
                let is = on(cur, &k, *dflt);
            v.push(f("head", "", name, "", "", ""));
            v.push(f("campart", &k, if is { "Shown" } else { "Hidden" }, "", if is { "true" } else { "false" }, &format!("{}|{}", or(&format!("{k}Place"), place), or(&format!("{k}Size"), size))));
                if *id == "name" { v.push(f("text", "camNameText", "Name Tag Text", "Your name, or anything you like.", s(cur, "camNameText"), if s(cur, "login").is_empty() { "Your Name" } else { s(cur, "login") })); }
                if *id == "sticker" { v.push(f("text", "camStickerImg", "Picture Address", "A GIF's or picture's address (on GIPHY or Tenor: right-click it, Copy Image Address).", s(cur, "camStickerImg"), "https://…/your.gif")); }
                if !matches!(*id, "name" | "live" | "clock" | "sticker") { v.push(f("note", "", "It shows your widget as you've set it up on its own page.", "", "", "")); }
            v.push(f("buttons", "", "", "", "", "cam:sel:=Done With It"));
                return ("Webcam Overlay (WIP)".into(), v);
            }
            v.push(f("note", "", "The frame goes around your camera on stream. Switch parts on in the list, then drag them to where they go around your camera. In your streaming software you move and size the whole overlay like any source.", "", "", ""));
            v.push(f("head", "", "Frame", "", "", ""));
            v.push(f("chips", "camRatio", "Your Camera's Shape", "Pick the shape your camera has on stream, so the frame fits it.", &or("camRatio", "wide"), &CAM_RATIOS.iter().map(|r| format!("{}={}", r.0, r.1)).collect::<Vec<_>>().join("|")));
            v.push(f("chips", "camShape", "Frame Shape", "", &or("camShape", "rounded"), "rounded=Rounded|square=Square|circle=Circle|hex=Hexagon|arch=Arch"));
            v.push(f("chips", "camBorder", "Border", "", &or("camBorder", "glow"), "thin=Thin|thick=Thick|double=Double|glow=Glow|neon=Neon Tube|gradient=Gradient|duo=Two-Tone|brackets=Corner Brackets|edge=Edge Light|dashed=Dashed|dotted=Dotted|comic=Comic|glass=Glass"));
            v.push(f("chips", "camThick", "Line", "How heavy the border is.", &or("camThick", "normal"), "thin=Thin|normal=Normal|thick=Thick|heavy=Heavy"));
            v.push(f("chips", "suiteColors", "Colours", "Shared with the Suite's widgets.", if s(cur, "suiteColors").is_empty() { "accent" } else { s(cur, "suiteColors") }, "accent=Yours|art=Album Art|sunset=Sunset|ocean=Ocean|candy=Candy|mint=Mint|fire=Fire|gold=Gold|mono=Mono|custom=Your Own"));
            v.push(f("head", "", "Extras", "", "", ""));
            v.push(f("chips", "camAnim", "Animation", "Something moving on the frame. Still keeps it calm.", &or("camAnim", "none"), "none=Still|light=A Light Running Round|pulse=Slow Pulse|breathe=Breathing|hue=Colours Shifting|flash=A Flash Now and Then"));
            v.push(f("chips", "camDecor", "Decoration", "Something more around the frame.", &or("camDecor", "none"), "none=None|ticks=Corner Ticks|bars=Top and Bottom Bars|sparkle=Sparkles"));
            v.push(f("toggle", "camShadow", "A Shadow Under It", "Lifts the frame off the game a little.", if on(cur, "camShadow", false) { "true" } else { "false" }, ""));
            let names = |l: &[String]| match l.len() { 0 => String::new(), 1 => l[0].clone(), n => format!("{} and {}", l[..n - 1].join(", "), l[n - 1]) };
            if !a.overlaps.is_empty() {
                let mut said: Vec<String> = a.overlaps.iter().filter(|(_, y)| !y.is_empty()).map(|(x, y)| format!("{x} is over {y}")).collect();
                said.dedup();
                if !said.is_empty() { v.push(f("status", "", &format!("{}. Move one somewhere else, or make it smaller.", names(&said)), "", "warn", "")); }
            }
            // (a side with two or more parts: stacked or side by side)
            let shared: Vec<_> = CAM_SIDES.iter().filter(|(side, _)| a.parts.iter().skip(1).filter(|p| p.place == *side).count() >= 2).collect();
            if !shared.is_empty() { v.push(f("head", "", "Parts Sharing a Side", "", "", "")); }
            for (side, side_name) in shared {
                let k = format!("camFlow_{side}");
            v.push(f("chips", &k, &format!("{side_name} Your Camera"), "How the parts there sit together.", &or(&k, "auto"), "auto=Automatic|column=Stacked|row=Side by Side"));
            }
            let (tag, clock) = (on(cur, "camP_name", true), on(cur, "camP_clock", false));
            v.push(f("head", "", "How They Look", "", "", ""));
            if tag || clock { v.push(f("chips", "camTheme", "Theme", if tag && clock { "For the name tag and the clock." } else if tag { "For the name tag." } else { "For the clock." }, &or("camTheme", "dark"), "dark=Dark|glass=Glass|neon=Neon|comic=Comic|pastel=Pastel|gradient=Gradient|minimal=Minimal|ribbon=Ribbon|outline=Outline|pixel=Pixel|tape=Label Tape")); }
            if tag { v.push(f("chips", "camTagAnim", "Name Tag Animation", "", &or("camTagAnim", "none"), "none=Still|shine=A Shine Across It|float=Floating|glow=Glowing")); }
            v.push(f("chips", "camEnter", "How the Parts Come In", "When the overlay loads, or you change it.", &or("camEnter", "none"), "none=Just There|fade=Fade In|slide=Slide Up|pop=Pop"));
            v.push(f("head", "", "Add It to Your Stream", "", "", ""));
            let (w, h) = (a.w.round() as i64, a.h.round() as i64);
            let url = addr("/cam/main", "").value;
            v.push(f("note", "", "Add it to your streaming software once. After that, what you change here shows there by itself.", "", "", ""));
            v.push(step(1, "In your streaming software, add a Browser source. Give it a name, like Webcam Overlay.", "", "", ""));
            v.push(step(2, &format!("Paste this address. Set Width to {w} and Height to {h}, then click OK."), &url, "", ""));
            v.push(step(3, "Drag it to where you want your camera. Resize it by its corners, like any source.", "", "", ""));
            v.push(step(4, "Put your camera under it in your list of sources. Drag your camera's corners until it fills the frame. To trim a side, most streaming software lets you hold Alt while you drag it.", "", "", ""));
            v.push(step(5, "To move the two together later, click one, hold Ctrl and click the other, then drag.", "", "", ""));
            v.push(f("status", "", &format!("The overlay is {w} × {h} with the parts you have on now. If you add or take away parts, come back for the new size and set it in the source's Properties. Until you do, it shrinks to fit."), "ok", "", ""));
            v.push(f("link", "", "See It in a Window", "The real overlay, moving as it will on stream.", "", "realprev:cam"));
            v
        }),
        "tips" => ("Tips and Donations".into(), {
            let mut v = vec![
                f("note", "", "Tips and donations from Streamlabs, StreamElements, Ko-fi, Throne or Fourthwall show as alerts, and can start your actions. Click the ones you use to set them up.", "", "", ""),
            ];
            // (each a row of its own: clicked open for its steps, shut again with another click)
            for (id, name, set) in [("streamlabs", "Streamlabs", !s(cur, "streamlabsToken").is_empty()), ("streamelements", "StreamElements", !s(cur, "streamelementsToken").is_empty()), ("kofi", "Ko-fi", !s(cur, "kofiToken").is_empty()), ("throne", "Throne", on(cur, "throneOn", false)), ("fourthwall", "Fourthwall", !s(cur, "fourthwallSecret").is_empty())] {
                let open = TIPS_OPEN.with(|o| o.borrow().contains(id));
                v.push(f("fold", id, name, if set { "Set up" } else { "Not set up" }, if set { "ok" } else { "off" }, if open { "open" } else { "shut" }));
                if open { v.extend(sheet_of(id, cur).1); }
            }
            v
        }),
        // (Ko-fi: its webhook to the relay, a hook of your own; Ko-fi's token checked by the chatbot)
        "kofi" => ("Ko-fi".into(), vec![
            step(1, "Open Ko-fi's webhooks page (More, then API, then Webhooks).", "", "https://ko-fi.com/manage/webhooks", "Open Ko-fi's webhooks page"),
            step(2, "Copy your webhook address below and paste it into Webhook URL there. Click Update.", "", "", ""),
            f("addr", "", "Your webhook address", "It's yours alone. Don't show it on stream.", s(cur, "kofiUrl"), ""),
            step(3, "On the same page, open Advanced, copy your Verification Token and paste it below.", "", "", ""),
            f("password", "kofiToken", "Verification Token", "Tips, memberships and shop orders then show as alerts, and can start your actions. Leave it empty to turn this off.", s(cur, "kofiToken"), "Paste your Verification Token here"),
            f("note", "", "To check it works, save this, then click Send Single Donation Test on Ko-fi's page.", "", "", ""),
        ]),
        // (Throne: its webhook to the relay, which checks Throne's signature)
        "throne" => ("Throne".into(), vec![
            step(1, "On Throne, open your webhook settings (Throne's help page shows where) and switch webhooks on.", "", "https://help.throne.com/en/articles/15935990-how-do-i-set-up-webhook-integration", "How to find Throne's webhook settings"),
            step(2, "Copy your webhook address below and paste it in as a subscriber URL there. Save it.", "", "", ""),
            f("addr", "", "Your webhook address", "It's yours alone. Don't show it on stream.", s(cur, "throneUrl"), ""),
            f("toggle", "throneOn", "Show Throne gifts", "Gifts, contributions and fully funded gifts then show as alerts, and can start your actions.", if on(cur, "throneOn", false) { "true" } else { "false" }, ""),
            f("note", "", "Throne signs each one, and only signed ones from Throne are shown.", "", "", ""),
        ]),
        // (Fourthwall: its webhook to the relay; its signature checked by the chatbot, with your shop's secret)
        "fourthwall" => ("Fourthwall".into(), vec![
            step(1, "In your Fourthwall dashboard, open Settings, then For Developers, and add a webhook.", "", "https://docs.fourthwall.com/webhooks/getting-started", "Fourthwall's webhook guide"),
            step(2, "Copy your webhook address below and paste it in there. Pick the events Donation, Order placed, Gift purchase and Subscription purchased.", "", "", ""),
            f("addr", "", "Your webhook address", "It's yours alone. Don't show it on stream.", s(cur, "fourthwallUrl"), ""),
            step(3, "On the same page, copy your shop's secret key and paste it below.", "", "", ""),
            f("password", "fourthwallSecret", "Secret key", "Donations, orders, gifts and memberships then show as alerts, and can start your actions. Leave it empty to turn this off.", s(cur, "fourthwallSecret"), "Paste your secret key here"),
            f("note", "", "To check it works, save this, then send a test from Fourthwall's webhook page.", "", "", ""),
        ]),
        "streamelements" => ("StreamElements".into(), vec![
            step(1, "Open your StreamElements channels page and click Show Secrets.", "", "https://streamelements.com/dashboard/account/channels", "Open StreamElements' channels page"),
            step(2, "Copy your JWT Token and paste it below.", "", "", ""),
            f("password", "streamelementsToken", "JWT Token", "Tips then show as alerts, and can start your actions. Leave it empty to turn this off.", s(cur, "streamelementsToken"), "Paste your JWT Token here"),
        ]),
        // (all here while the chatbot's on: it takes the requests itself, so there are no addresses to set up)
        "requests" => ("Song Requests".into(), {
            let mut v = vec![
                f("toggle", "requests", "Song requests from chat", "Viewers can ask for songs in your Twitch and Kick chat.", if on(cur, "requests", true) { "true" } else { "false" }, ""),
                f("head", "", "Commands", "", "", ""),
                f("text", "srCommands", "Request", "What viewers type, then a song. Separate them with commas.", s(cur, "srCommands"), "!sr, !request"),
                f("text", "songCommands", "Now playing", "Says what's playing.", s(cur, "songCommands"), "!song"),
                f("text", "wrongCommands", "Wrong song", "Takes back the viewer's last request. For a moderator, the last one anyone made.", s(cur, "wrongCommands"), "!wrongsong"),
                f("head", "", "Who and how often", "", "", ""),
                f("who", "srWho", "Who Can Request", "", if s(cur, "srWho").is_empty() { "everyone" } else { s(cur, "srWho") }, ""),
                f("number", "srCooldown", "Wait between requests", "Seconds before the same viewer can request again. 0 for no wait.", &n(cur, "srCooldown"), "0"),
            ];
            if on(cur, "pointsOn", false) { v.push(f("number", "srCost", "Points per request", "Taken when the song is added. 0 for free.", &n(cur, "srCost"), "0")); }
            // (a playlist of yours that every request also goes into, marked with who asked for it)
            v.push(f("head", "", "Requests Playlist", "", "", ""));
            let pls = s(cur, "_playlists");
            let now = s(cur, "pref_reqPlaylist");
            v.push(f("chips", "pref_reqPlaylist", "Add Requests to a Playlist", if pls.is_empty() { "Make a playlist in OmniPulse first. Then every request can go into it too, marked with who asked for it." } else { "Every request also goes into this playlist, as well as the queue. Each song shows who asked for it." }, if now.is_empty() { "" } else { &now }, &format!("=None{}{}", if pls.is_empty() { "" } else { "|" }, pls)));
            // (which songs, and how many: here with the rest, not a page away. They're the app's own settings
            // (pref_...), kept as you change them)
            v.push(f("head", "", "Which Songs", "", "", ""));
            v.push(f("toggle", "pref_reqRadioEdit", "Prefer Radio Edits", "Plays a long song's radio edit, if there is one.", if on(cur, "pref_reqRadioEdit", false) { "true" } else { "false" }, ""));
            v.push(f("toggle", "pref_reqNoAi", "Keep Out AI Music", "Requests never play AI-made music: artists on Soul Over AI's list of confirmed AI artists, and anything whose title or artist says it's AI, like Suno, Udio or an \"AI cover\".", if on(cur, "pref_reqNoAi", false) { "true" } else { "false" }, ""));
            v.push(f("head", "", "Limits", "", "", ""));
            v.push(f("toggle", "pref_reqLimits", "Limit Requests", "The most songs waiting, and the most per viewer. When this is off, chat can request as many songs as it likes.", if on(cur, "pref_reqLimits", true) { "true" } else { "false" }, ""));
            if on(cur, "pref_reqLimits", true) {
                v.push(f("number", "pref_reqMax", "Most Waiting", "How many requests can wait at once (1 to 50).", &n(cur, "pref_reqMax"), "10"));
                v.push(f("number", "pref_reqPerUser", "Most per Viewer", "How many of one viewer's can wait at once (1 to 10).", &n(cur, "pref_reqPerUser"), "2"));
            }
            v.extend(replies(cur));
            v
        }),
        // (the Suite's widgets: where each goes in OBS, then how it's set; Try It sends a pretend one)
        "goals" => ("Goals".into(), {
            let style = if s(cur, "goalStyle").is_empty() { "bars" } else { s(cur, "goalStyle") };
            // (your goals first, what they count to; then how they look; then when they start again)
            // (the preview: your goals that are on, by name and target, as "name=target|…" in its key)
            let num = |k: &str, d: i64| n(cur, k).trim().parse::<f64>().map_or(d, |x| x as i64).max(1);
            let named = |k: &str, d: &str| if s(cur, k).trim().is_empty() { d.to_string() } else { s(cur, k).trim().replace(['|', '='], " ") };
            let mut shown: Vec<String> = [("Follow", "Followers", 10), ("Sub", "Subs", 5), ("Bits", "Bits", 1000), ("Dono", "Donations", 50)].iter()
                .filter(|(k, _, _)| on(cur, &format!("goal{k}On"), true))
                .map(|(k, name, d)| format!("{}={}", named(&format!("goal{k}Label"), name), num(&format!("goal{k}Target"), *d))).collect();
            if on(cur, "goalCommonOn", false) { shown.push(format!("{}={}", named("goalCommonLabel", "Community goal"), num("goalCommonTarget", 100))); }
            let mut v = vec![f("suiteprev", &shown.join("|"), style, "", "goals", &theme_of(cur))];
            v.push(addr("/goals", "All your goals in one source, about 920 × 520. To show one goal on its own, use the copy button on that goal's row."));
            v.push(f("link", "", "Try it", "Adds one of each, to see it fill.", "", "call:suiteTest:goals"));
            // (each goal one row: shown or not, its name, its target; key: its prefix, label: what it counts,
            // value: on, extra: its name, note: its target, n: its default target)
            v.push(f("head", "", "Your goals", "", "", ""));
            for (k, name, dflt) in [("Follow", "Followers", 10), ("Sub", "Subs", 5), ("Bits", "Bits", 1000), ("Dono", "Donations", 50)] {
                let mut row = f("goalrow", &format!("goal{k}"), name, &n(cur, &format!("goal{k}Target")), if on(cur, &format!("goal{k}On"), true) { "true" } else { "false" }, s(cur, &format!("goal{k}Label")));
                row.n = dflt;
                v.push(row);
            }
            v.push(f("text", "goalCurrency", "Donation currency", "Shown before amounts, like $ or £.", s(cur, "goalCurrency"), "$"));
            // (the Common Goal: one goal everything counts toward)
            v.push(f("head", "", "Common goal", "", "", ""));
            v.push(f("toggle", "goalCommonOn", "Show it", "One goal that follows, subs, bits, donations and raids all count toward, from Twitch, Kick and YouTube.", if on(cur, "goalCommonOn", false) { "true" } else { "false" }, ""));
            if on(cur, "goalCommonOn", false) {
                v.push(f("text", "goalCommonLabel", "Goal name", "", s(cur, "goalCommonLabel"), "Community goal"));
                v.push(f("number", "goalCommonTarget", "Target (points)", "", &n(cur, "goalCommonTarget"), "100"));
                v.push(f("number", "goalPtsFollow", "Points for a follow", "", &n(cur, "goalPtsFollow"), "1"));
                v.push(f("number", "goalPtsSub", "Points for a sub", "A gift of 5 subs counts 5 times.", &n(cur, "goalPtsSub"), "5"));
                v.push(f("number", "goalPtsBits", "Points for every 100 bits", "", &n(cur, "goalPtsBits"), "1"));
                v.push(f("number", "goalPtsDono", "Points for every 1 donated", "", &n(cur, "goalPtsDono"), "1"));
                v.push(f("number", "goalPtsRaid", "Points for each raider", "0 leaves raids out.", &n(cur, "goalPtsRaid"), "0"));
            }
            v.push(f("head", "", "How they look", "", "", ""));
            v.push(f("chips", "goalStyle", "Look", "Liquid fills a shape. Jar drops sweets in, a few for each step. Hourglass pours sand, and turns over when it's full to start the next round.", style, "bars=Bars|rings=Rings|liquid=Liquid|jar=Jar|hourglass=Hourglass"));
            // (the shape, for the liquid and the jar; the drops, for the jar)
            let shape = if s(cur, "goalShape").is_empty() { "jar" } else { s(cur, "goalShape") };
            if style == "liquid" || style == "jar" {
                v.push(f("chips", "goalShape", "Shape", "", shape, "jar=Jar|potion=Potion|heart=Heart|cup=Cup|star=Star|ghost=Ghost|bubble=Bubble"));
            }
            if style == "jar" {
                v.push(f("chips", "goalDrops", "What Drops In", "", if s(cur, "goalDrops").is_empty() { "mixed" } else { s(cur, "goalDrops") }, "mixed=A Mix|heart=Hearts|star=Stars|candy=Sweets|gem=Gems|coin=Coins"));
            }
            if style == "liquid" {
                v.push(f("text", "goalImage", "Your own shape", "A picture's address (a PNG with a see-through background). The liquid fills its outline. Leave it empty for the shape above.", s(cur, "goalImage"), "https://…/shape.png"));
            }
            v.push(f("toggle", "goalPercent", "Show a percentage", "In place of the count, like 7 / 10.", if on(cur, "goalPercent", false) { "true" } else { "false" }, ""));
            v.push(theme_field(cur));
            v.push(f("head", "", "Starting again", "", "", ""));
            v.push(f("reset", "goalReset", "Start Again", "", if s(cur, "goalReset").is_empty() { "stream" } else { s(cur, "goalReset") }, ""));
            v.push(f("link", "", "Start again now", "Puts every goal back to 0.", "", "call:suiteTest:goalsreset"));
            v
        }),
        "timer" => ("Timer".into(), {
            let mut v = vec![
                // (the preview: its title, its starting minutes, and which way it counts, as "a|b|c" in its key)
                f("suiteprev", &format!("{}|{}|{}", s(cur, "timerLabel").replace('|', "/"), n(cur, "timerStart").trim().parse::<f64>().map_or(60, |m| m.max(0.0) as i64), if on(cur, "timerStopwatch", false) { "up" } else { "down" }), "", "", "timer", &theme_of(cur)),
                theme_field(cur),
                addr("/timer", "About 720 × 280. Moderators can control it with the chat command: start, pause, add 5, remove 5, reset."),
                f("toggle", "timerStopwatch", "Count up", "A stopwatch. When this is off, it counts down.", if on(cur, "timerStopwatch", false) { "true" } else { "false" }, ""),
                f("number", "timerStart", "Starting Time (Minutes)", "Where the countdown starts, and goes back to on reset.", &n(cur, "timerStart"), "60"),
                f("text", "timerLabel", "Title", "Shown above the timer. Leave it empty for none.", s(cur, "timerLabel"), "Subathon"),
                f("text", "timerCommand", "Chat command", "", s(cur, "timerCommand"), "!timer"),
                f("link", "", "Start or resume", "", "", "call:suiteTimer:start"),
                f("link", "", "Pause", "", "", "call:suiteTimer:pause"),
                f("link", "", "Add 5 minutes", "", "", "call:suiteTimer:add:5"),
                f("link", "", "Reset", "", "", "call:suiteTimer:reset"),
                f("head", "", "Subathon", "", "", ""),
                f("toggle", "timerSubathon", "Add time as things happen", "Each sub, bits, donation and follow adds the time set here.", if on(cur, "timerSubathon", false) { "true" } else { "false" }, ""),
            ];
            if on(cur, "timerSubathon", false) {
                v.extend([
                    f("number", "timerSub1", "Minutes per tier 1 sub", "Gifted subs count each one.", &n(cur, "timerSub1"), "5"),
                    f("number", "timerSub2", "Minutes per tier 2 sub", "", &n(cur, "timerSub2"), "10"),
                    f("number", "timerSub3", "Minutes per tier 3 sub", "", &n(cur, "timerSub3"), "25"),
                    f("number", "timerBits", "Minutes per 100 bits", "", &n(cur, "timerBits"), "1"),
                    f("number", "timerDono", "Minutes per 1 donated", "In your donations' currency.", &n(cur, "timerDono"), "1"),
                    f("number", "timerFollow", "Seconds per follow", "0 for none.", &n(cur, "timerFollow"), "0"),
                    f("number", "timerCap", "Most added (hours)", "0 for no limit.", &n(cur, "timerCap"), "0"),
                ]);
            }
            v
        }),
        "latest" => ("Latest Follow and Sub".into(), vec![
            f("suiteprev", "", if s(cur, "latestLook").is_empty() { "card" } else { s(cur, "latestLook") }, "", "latest", &theme_of(cur)),
            f("chips", "latestLook", "Look", "Just the Name shows only who it was: no panel, icon or label. It suits an overlay that already says Latest Follower.", if s(cur, "latestLook").is_empty() { "card" } else { s(cur, "latestLook") }, "card=Card|text=Just the Name"),
            theme_field(cur),
            addr("/latest-follow", "Who followed last. About 840 × 180."),
            addr("/latest-sub", "Who subscribed last, with their months or gifts. About 840 × 180."),
            f("link", "", "Try a follow", "", "", "call:suiteTest:follow"),
            f("link", "", "Try a sub", "", "", "call:suiteTest:sub"),
        ]),
        "raid" => ("Raid Shoutout".into(), vec![
            f("suiteprev", "", "", "", "raid", &theme_of(cur)),
            theme_field(cur),
            f("note", "", "Your latest raider is remembered. Press Raid Shoutout on your Stream Deck (or Show Shoutout here) to put them on screen, with one of their clips and a follow them animation.", "", "", ""),
            addr("/raid", "About 1120 × 840. Open it as localhost (as here), or Twitch won't play the clip."),
            f("number", "raidMin", "Smallest raid", "Raids with fewer viewers than this aren't remembered for a shoutout.", &n(cur, "raidMin"), "1"),
            f("number", "raidSecs", "Shown for (seconds)", "Longer if their clip is.", &n(cur, "raidSecs"), "20"),
            f("toggle", "raidChat", "Shout out in chat too", "Said when you show the shoutout.", if on(cur, "raidChat", true) { "true" } else { "false" }, ""),
            f("text", "raidMessage", "Shoutout message", "{user} is the raider, {viewers} how many came.", s(cur, "raidMessage"), "Thanks for the raid, {user}!"),
            f("toggle", "raidClip", "Play one of their clips", "A random clip of theirs from the last 60 days (Twitch only).", if on(cur, "raidClip", false) { "true" } else { "false" }, ""),
            f("link", "", "Show shoutout", "Your latest raider, now.", "", "call:suiteShoutout"),
            f("link", "", "Try it", "A pretend raider, to see how it looks.", "", "call:suiteTest:raid"),
        ]),
        // (moderation: Auto-Ban, then where the other rules are)
        "moderation" => ("Moderation".into(), {
            let what = if s(cur, "abDo").is_empty() { "ban" } else { s(cur, "abDo") };
            let mut v = vec![
                f("head", "", "Auto-Ban", "", "", ""),
                f("toggle", "abOn", "Take down spam at once", "A message with one of the terms below is deleted, and its sender dealt with as you choose. You and your moderators are never affected.", if on(cur, "abOn", false) { "true" } else { "false" }, ""),
                {
                    // (each term on a row of its own, its reason (if it has one of its own) beside it: the reasons as a
                    // list in extra, in the terms' order)
                    let reasons = ab_reasons(s(cur, "abReasons"));
                    let own: Vec<String> = ab_terms(s(cur, "abTerms")).iter().map(|t| reasons.get(&t.to_lowercase()).cloned().unwrap_or_default()).collect();
                    let mut t = f("terms", "abTerms", "Your Terms", "Type a word, a phrase or an address, then press Enter. Shorter catches more: an address alone catches every message with it. Click a term's × to take it off the list, or its cog to give it a ban reason of its own.", s(cur, "abTerms"), &serde_json::json!(own).to_string());
                    t.n = AB_OPEN.with(|c| c.get());
                    t
                },
                f("toggle", "abPack", "Common spam too", "Phrases viewer-bot and follower sellers use, like buy followers and best viewers on.", if on(cur, "abPack", true) { "true" } else { "false" }, ""),
                f("toggle", "abLoose", "Match loosely", "Capitals, spaces, dots and symbols don't count, nor numbers for letters, so stream . ai and STR3AM.ai are both caught.", if on(cur, "abLoose", true) { "true" } else { "false" }, ""),
                f("chips", "abDo", "What Happens", "", what, "ban=Ban|timeout=Time Out|delete=Delete the Message"),
            ];
            if what == "timeout" { v.push(f("number", "abSecs", "Time-out length (seconds)", "600 is 10 minutes.", &n(cur, "abSecs"), "600")); }
            if what != "delete" { v.push(f("text", "abReason", "Reason", "Shown to them, and in your ban list. A term with a reason of its own (its cog) uses that one.", s(cur, "abReason"), "Spam (auto-ban)")); }
            let spare = s(cur, "abSpare");
            v.extend([
                // (who's left alone: a switch each, not one choice out of three that read as if each included the last)
                f("head", "", "Who It Never Affects", "", "", ""),
                f("note", "", "You and your moderators are never checked. Switch on anyone else you'd like left alone.", "", "", ""),
                f("toggle", "abSpare_vips", "Your VIPs", "A VIP's messages are never checked.", if spare.contains("vips") { "true" } else { "false" }, ""),
                f("toggle", "abSpare_subs", "Your Subscribers", "A subscriber's messages are never checked.", if spare.contains("subs") { "true" } else { "false" }, ""),
                f("toggle", "abFirstOnly", "Anyone Who's Chatted Before", "Only someone's first message is checked. Most spam is a first message, so your regulars are left alone.", if on(cur, "abFirstOnly", false) { "true" } else { "false" }, ""),
                f("note", "", "Each one taken down is said in your Chat Dock with the term that caught it, and kept in the Activity Feed.", "", "", ""),
                f("head", "", "Other rules", "", "", ""),
                f("note", "", "Links, too many capitals or emotes, too long, or words of your own: make an action with A Rule Broken (in Chat), then choose what happens, like deleting the message or a time-out.", "", "", ""),
                f("link", "", "Open Actions", "", "", "actions"),
            ]);
            v
        }),
        // (the fun's: chat playing along)
        "hype" => ("Hype Train".into(), {
            let mode = if s(cur, "hypeMode").is_empty() { "train" } else { s(cur, "hypeMode") };
            let train = mode == "train";
            let mut v = vec![
                f("suiteprev", &hype_try_key(train && on(cur, "hypeSpecial", true)), mode, "", "hype", &theme_of(cur)),
                theme_field(cur),
                f("link", "", "Try it", if train { "Starts a test train." } else { "Adds a level's worth of hype." }, "", "call:suiteTest:hype"),
                f("chips", "hypeMode", "How It Works", if train { "A hype train for every platform at once: subs, gifts, bits, Kicks, donations and Super Chats from Twitch, Kick and YouTube all keep it going. Twitch's own hype train starts it too." } else { "A meter that's always there: chat, follows, subs, bits, donations and raids fill it, and it cools slowly while things are quiet." }, mode, "train=A Hype Train|meter=An Always-On Meter"),
            ];
            if train {
                v.push(f("chips", "hypeShow", "On Stream", "", if s(cur, "hypeShow").is_empty() { "train" } else { s(cur, "hypeShow") }, "train=Only During a Train|always=All the Time"));
                v.push(f("chips", "hypeStart", "A Train Starts With", "", if s(cur, "hypeStart").is_empty() { "any" } else { s(cur, "hypeStart") }, "any=Enough on Any Platform|twitch=Twitch's Own Only"));
                if s(cur, "hypeStart") != "twitch" { v.push(f("number", "hypeStartPts", "Points to start one", "Within 5 minutes. A sub is 25, 100 bits or Kicks 10, each 1 donated 10.", &n(cur, "hypeStartPts"), "50")); }
                v.push(f("number", "hypeSecs", "How long it waits", "Seconds without anything coming in before it ends. Twitch's waits 5 minutes (300).", &n(cur, "hypeSecs"), "300"));
                v.push(f("number", "hypeLevel", "Points per level", "", &n(cur, "hypeLevel"), "100"));
            } else {
                v.push(f("number", "hypeLevel", "Points per level", "A follow is 10, a sub 25, 100 bits 10, a raid 1 per viewer.", &n(cur, "hypeLevel"), "100"));
                v.push(f("number", "hypeChatPts", "Per Chatter", "For each viewer who chats, at most once every 10 seconds.", &n(cur, "hypeChatPts"), "2"));
                v.push(f("number", "hypeCool", "Cooling", "How fast it empties while quiet, in percent of a level every 5 seconds.", &n(cur, "hypeCool"), "2"));
            }
            v.push(f("toggle", "hypeRace", "Platforms race", if train { "With hype from more than one of Twitch, Kick and YouTube, each gets a lane and its own train, racing the others." } else { "With hype from more than one of Twitch, Kick and YouTube, they fight over the meter: two pull it like a tug of war, three take squares from each other." }, if on(cur, "hypeRace", true) { "true" } else { "false" }, ""));
            v.push(f("text", "hypeLabel", "Title", "Shown on the meter.", s(cur, "hypeLabel"), if train { "Hype Train" } else { "Hype" }));
            if train {
                v.push(f("head", "", "Special Trains", "", "", ""));
                v.push(f("toggle", "hypeSpecial", "Give Them Their Own Look", "Twitch sometimes starts a special train: a Golden Kappa Train, a Treasure Train or a Mythic Train. The widget takes that train's colours and names it in its title. A train shared with other channels gets a Shared tag, and one that passes your best level gets a New Record tag. A kind Twitch adds later is named and lit up too.", if on(cur, "hypeSpecial", true) { "true" } else { "false" }, ""));
                if on(cur, "hypeSpecial", true) {
                    v.push(f("buttons", "", "", "", "", "call:suiteTest:hypegold=Try Golden Kappa|call:suiteTest:hypetreasure=Try Treasure|call:suiteTest:hypemythic=Try Mythic"));
                    v.push(f("buttons", "", "", "Only Twitch starts these for real. Click one to see how it looks on the preview and on your stream. Try It, at the top, goes back to a regular train.", "", "call:suiteTest:hypeshared=Try Shared|call:suiteTest:hyperecord=Try a Record"));
                }
            }
            v.push(f("head", "", "In chat", "", "", ""));
            v.push(f("toggle", "hypeChat", "Say it in chat", if train { "When a train starts, at each level, and when it ends." } else { "At each level." }, if on(cur, "hypeChat", true) { "true" } else { "false" }, ""));
            if on(cur, "hypeChat", true) {
                if train { v.push(f("text", "hypeStartMessage", "When it starts", "", s(cur, "hypeStartMessage"), "🚂 A hype train's started! Subs, bits, Kicks and donations on any platform keep it going.")); }
                if train && on(cur, "hypeSpecial", true) { v.push(f("text", "hypeSpecialMessage", "When a special one starts", "{kind} is its name, like Golden Kappa.", s(cur, "hypeSpecialMessage"), "✨ A {kind} Train's started! Keep it going.")); }
                v.push(f("text", "hypeMessage", "Each level", "{level} is the level reached.", s(cur, "hypeMessage"), "Hype level {level}! 🔥"));
                if train { v.push(f("text", "hypeEndMessage", "When It Ends", "{level} is the level it got to, {top} who gave the most.", s(cur, "hypeEndMessage"), "The hype train ended at level {level}. Thank you!{top}")); }
            }
            v.push(f("note", "", "Actions can run on these: Fun > A Hype Level Reached, A Hype Train Starting and A Hype Train Ending. In A Hype Train Starting, %message% is a special train's name.", "", "", ""));
            v.push(addr("/hype", "About 1040 × 260."));
            v
        }),
        "games" => ("Games (WIP)".into(), {
            let open_more = GAMES_MORE.with(|g| g.get());
            let yes = |k: &str| if on(cur, k, true) { "true" } else { "false" };
            let mut v = vec![
                f("suiteprev", "", "", "", "games", &theme_of(cur)),
                f("note", "", "Games your chat plays by typing, one after another, for when you step away. There are two things to do: add it to your stream, then pick when the games run.", "", "", ""),
                f("head", "", "1. Add It to Your Stream", "", "", ""),
                addr("/games/full", "1920 × 1080. Add it as a Browser source to the scene you use for breaks, the size of your canvas."),
                f("link", "", "See It in a Window", "How it looks on your stream. Click Full Screen in it, or press F, to fill your screen.", "", "realprev:games"),
                f("buttons", "", "", "", "", if open_more { "gamesmore=Hide the Other Sizes" } else { "gamesmore=Other Sizes" }),
            ];
            if open_more {
                v.push(addr("/games/full?tall=1", "1080 × 1920. For a vertical stream, like TikTok or YouTube Shorts. You can use both at once."));
                v.push(addr("/games", "About 1040 × 600. Only the game, to lay over another scene. It only shows while a game's on."));
            }
            // (when they run: with a scene, by hand, or always)
            let when = games_when(cur);
            v.push(f("head", "", "2. When the Games Run", "", "", ""));
            v.push(f("chips", "gamesWhen", "When They Run", "", when, "scene=When a Scene Is Live|hand=When I Start Them|always=All the Time"));
            if when == "scene" {
                let (app, list) = crate::overlay::scenes();
                let clean = |x: &str| x.replace(['|', '='], " ");
                let (now, list) = (clean(s(cur, "gamesScene")), list.iter().map(|x| clean(x)).collect::<Vec<_>>());
                if list.is_empty() {
                    v.push(f("text", "gamesScene", "Your Break Scene", "Type its name as it is in your streaming software. Connect OBS, Streamlabs Desktop or Meld Studio in the Suite to pick it from a list.", &now, "BRB"));
                    v.push(f("status", "", "No streaming software is connected, so the games can't tell when your scene is live.", "", "warn", ""));
                } else {
                    let mut all = list.clone();
                    if !now.is_empty() && !all.contains(&now) { all.insert(0, now.clone()); }
                    let mut c = f("choose", "gamesScene", "Your Break Scene", &format!("Your scenes in {app}. Pick the one you added the games to."), &now, &all.iter().map(|x| if list.contains(x) { format!("{x}={x}") } else { format!("{x}={x} (not in {app} now)") }).collect::<Vec<_>>().join("|"));
                    c.n = all.iter().position(|x| *x == now).map_or(-1, |i| i as i32);
                    v.push(c);
                }
                if !now.is_empty() { v.push(f("status", "", &format!("The games start when {now} goes live, and stop when you switch away. Until then, the source shows a sample game, so you can move and size it."), "", "ok", "")); }
            } else if when == "always" {
                v.push(f("note", "", "The games run one after another for as long as OmniPulse and the Suite are on.", "", "", ""));
            } else {
                v.push(f("buttons", "", "", "They keep going until you stop them.", "", "call:suiteTest:gamesbreak=Start the Games|call:suiteTest:gamesstop=Stop the Games"));
                v.push(f("link", "", "Start Them From a Stream Deck or an Action", "On a Stream Deck, use OmniPulse's Chat Games key. In Actions, add the step Chat Games: Start or Stop a Break.", "", "actions"));
            }
            if when != "always" { v.push(f("text", "gamesCommand", "Chat Command", "You and your mods can start and stop the games with it.", s(cur, "gamesCommand"), "!break")); }
            v.push(f("link", "", "Try One Now", "Plays one round on your stream's source. Type in your own chat to play it.", "", "call:suiteTest:gamesnextup"));
            v.push(f("head", "", "The Games", "", "", ""));
            v.push(f("note", "", "Switch on the ones you want. The gear has a game's own settings, like its title and rules. Try plays one round: type in your own chat to play it.", "", "", ""));
            v.push(f("togglepage", "gamesUnscramble", "Unscramble", "A word with its letters mixed up. Halfway through, its first letter is given.", yes("gamesUnscramble"), "call:suiteTest:gamesunscramble=Try|sheet:game:unscramble=Settings"));
            v.push(f("togglepage", "gamesLetters", "Longest Word", "Nine letters. The longest real word made from them wins. Words are checked with a free online dictionary: only the word is sent, never who typed it.", yes("gamesLetters"), "call:suiteTest:gamesletters=Try|sheet:game:letters=Settings"));
            v.push(f("togglepage", "gamesMissing", "Missing Letters", "A hidden word. Chat finds it a letter at a time, with six misses to spare.", yes("gamesMissing"), "call:suiteTest:gamesmissing=Try|sheet:game:missing=Settings"));
            v.push(f("togglepage", "gamesVowels", "Missing Vowels", "A word with its vowels taken out. Halfway through, one is put back.", yes("gamesVowels"), "call:suiteTest:gamesvowels=Try|sheet:game:vowels=Settings"));
            v.push(f("togglepage", "gamesType", "Typing Race", "Three words to type exactly. They're only on stream, never in chat.", yes("gamesType"), "call:suiteTest:gamestype=Try|sheet:game:type=Settings"));
            v.push(f("togglepage", "gamesNumbers", "Numbers Game", "Six numbers and a target. Chat types a sum like (100 + 4) x 7 - 3, using each number once at most.", yes("gamesNumbers"), "call:suiteTest:gamesnumbers=Try|sheet:game:numbers=Settings"));
            v.push(f("togglepage", "gamesMaths", "Quick Maths", "A sum to work out.", yes("gamesMaths"), "call:suiteTest:gamesmaths=Try|sheet:game:maths=Settings"));
            v.push(f("togglepage", "gamesNext", "What Comes Next", "Five numbers that follow a rule. Chat types the sixth.", yes("gamesNext"), "call:suiteTest:gamesnext=Try|sheet:game:next=Settings"));
            v.push(f("togglepage", "gamesHilo", "Higher or Lower", "A hidden number from 1 to 100. Each guess narrows where it can be.", yes("gamesHilo"), "call:suiteTest:gameshilo=Try|sheet:game:hilo=Settings"));
            v.push(f("togglepage", "gamesCount", "Quick Count", "Circles, squares and triangles. Chat counts one kind. One guess each.", yes("gamesCount"), "call:suiteTest:gamescount=Try|sheet:game:count=Settings"));
            v.push(f("togglepage", "gamesTrivia", "Trivia", "A question and four answers on stream, from the Open Trivia Database. One guess each. Halfway through, two wrong answers go. It needs the internet.", yes("gamesTrivia"), "call:suiteTest:gamestrivia=Try|sheet:game:trivia=Settings"));
            v.push(f("togglepage", "gamesPinball", "Chat Pinball", "Every message flips a flipper, and everyone who plays shares the score. A game takes a few minutes. In a break its balls launch by themselves, so you can step away.", if on(cur, "gamesPinball", false) { "true" } else { "false" }, "call:suiteTest:gamespinball=Try|dockset:pinball=Settings"));
            v.push(f("togglepage", "gamesRally", "Bumper Rally", "Chat joins a bumper-car race, then boosts when the window opens. A race takes a few minutes.", if on(cur, "gamesRally", false) { "true" } else { "false" }, "call:suiteTest:gamesrally=Try|dockset:rally=Settings"));
            v.push(f("togglepage", "gamesPlunge", "Plunge It!", "Chat is the plunger: every 5 seconds it plunges, as hard as chat is busy. The screen asks for gentle, steady or hard. Clear the clog before it floods. A game takes up to 3 minutes.", if on(cur, "gamesPlunge", false) { "true" } else { "false" }, "call:suiteTest:gamesplunge=Try|sheet:game:plunge=Settings"));
            v.push(f("togglepage", "gamesPancake", "Pancake Tower", "Viewers type join to play, then take turns dropping pancakes onto the stack. Whoever tumbles it gets nothing, and everyone else shares the winnings. A game takes up to 6 minutes.", if on(cur, "gamesPancake", false) { "true" } else { "false" }, "call:suiteTest:gamespancake=Try|sheet:game:pancake=Settings"));
            v.extend([
                f("chips", "gamesOrder", "The Order They Come In", "Shuffled plays every game once before any comes back.", if s(cur, "gamesOrder") == "turn" { "turn" } else { "shuffle" }, "shuffle=Shuffled|turn=In Turn"),
                f("toggle", "gamesWheel", "Spin a Wheel for the Next Game", "Before each shuffled round, a wheel of your games spins and lands on the next one.", yes("gamesWheel"), "call:suiteTest:gameswheel=Try"),
                f("head", "", "Rounds and Prizes", "", "", ""),
                f("number", "gamesSecs", "A Round Lasts", "Seconds.", &n(cur, "gamesSecs"), "45"),
                f("number", "gamesGap", "Between Rounds", "Seconds. The wins so far show meanwhile.", &n(cur, "gamesGap"), "15"),
                f("number", "gamesPrize", "Points for a win", "Given when Points and Ranks is on. 0 for none.", &n(cur, "gamesPrize"), "25"),
                f("chips", "gamesTalk", "In Chat", "What the games post in your chat. Nothing keeps them on screen only.", match s(cur, "gamesTalk") { "all" => "all", "wins" => "wins", "none" => "none", _ => if on(cur, "gamesChat", true) { "all" } else { "none" } }, "all=Rounds and Results|wins=Only Who Won|none=Nothing"),
                f("note", "", "Actions can run on a win: Fun > A Chat Game Won. In it, %user% is the winner and %message% is the game.", "", "", ""),
                f("head", "", "How It Looks", "", "", ""),
                theme_field(cur),
                f("chips", "gamesFullBg", "Backdrop", "See-Through shows only the games, over your scene.", match s(cur, "gamesFullBg") { "dark" => "dark", "clear" => "clear", _ => "glow" }, "glow=Your Colours, Glowing|dark=Dark|clear=See-Through"),
                f("chips", "gamesFullSize", "Size", "How big the games are on the full screen.", match s(cur, "gamesFullSize") { "s" => "s", "l" => "l", _ => "m" }, "s=Small|m=Normal|l=Large"),
                f("text", "gamesFullTitle", "Title Between Games", "At the top while no game's on. Leave it empty for none.", s(cur, "gamesFullTitle"), "Back Soon"),
                f("toggle", "gamesFullBoard", "Show the Wins", "Who has won the most this break, on the right.", yes("gamesFullBoard"), ""),
                f("toggle", "gamesFullTop", "Show the Top Points", "Your leaderboard's top five, under the wins. It needs Points and Ranks on.", yes("gamesFullTop"), ""),
                f("toggle", "gamesFullHow", "Show How to Play", "One line along the bottom.", yes("gamesFullHow"), ""),
                f("chips", "gamesFullIdle", "On Your Stream With No Games Running", "What viewers see if the source is live but no games are.", if s(cur, "gamesFullIdle") == "hide" { "hide" } else { "card" }, "card=A Message|hide=Nothing"),
            ]);
            if s(cur, "gamesFullIdle") != "hide" { v.push(f("text", "gamesFullIdleText", "The Message", "", if cur.get("gamesFullIdleText").is_some() { s(cur, "gamesFullIdleText") } else { "Back soon. Chat games start here on the next break." }, "Back soon.")); }
            v.extend([
                f("chips", "gamesIntro", "Up Next Screen", "Before each round: the game's name and rules, then a countdown.", match s(cur, "gamesIntro") { "0" => "0", "5" => "5", "12" => "12", _ => "8" }, "0=Off|5=5 Seconds|8=8 Seconds|12=12 Seconds"),
                f("chips", "gamesIntroAnim", "How It Comes In", "", match s(cur, "gamesIntroAnim") { x @ ("zoom" | "flip" | "glitch" | "type") => x, _ => "slide" }, "slide=Slide|zoom=Zoom|flip=Flip|glitch=Glitch|type=Typewriter"),
                f("head", "", "Games on Points", "", "", ""),
                f("note", "", "Viewers bet the points they've earned. Switch a game on and it makes its own action, with its command. Switch it off and the action is kept, switched off, with what you set.", "", "", ""),
                f("toggle", "gamesFx", "Show Them on Stream", "A slot machine for slots, a wheel for gamble, a face-off for duels, a vault for heists, on a screen of their own (not the Chat Games screen). Add the address below as a Browser source. The games play the same in chat with this off, or with no source.", if on(cur, "gamesFx", true) { "true" } else { "false" }, ""),
                addr("/games/fx", "1920 × 1080, or 1080 × 1920 for a vertical stream. It only shows while one's playing, so you can leave it in your scene."),
                f("link", "", "Try Them", "Shows one of each with pretend players. Nobody's points change.", "", "call:suiteTest:fxall"),
            ]);
            if !on(cur, "pointsOn", false) { v.push(f("status", "", "These need Points and Ranks switched on (Suite > Points and Ranks).", "", "warn", "")); }
            let actions = pgames_actions();
            for (kind, name, note) in PGAMES {
                let live = pgame_at(&actions, kind).is_some_and(|i| actions[i]["on"].as_bool() != Some(false));
                v.push(f("togglepage", &format!("pg_{kind}"), name, note, if live { "true" } else { "false" }, &format!("sheet:game:pg_{kind}=Settings")));
            }
            v.push(f("link", "", "Open Actions", "Each game's messages, cooldowns and who can use it are in its action.", "", "actions"));
            v
        }),
        x if x.starts_with("game:") => game_sheet(&x[5..], cur),
        // (Quotes: !addquote keeps one, !quote says one, !quote 549 that one; each can have a sound, video or GIF)
        "quotes" => ("Quotes".into(), {
            let list = quotes_of(cur);
            let (find, page) = QUOTE_VIEW.with(|v| v.borrow().clone());
            let sample = list.last().map(|q| format!("#{}{}\t{}", q["n"], q["date"].as_str().filter(|d| !d.is_empty()).map(|d| format!("   {d}")).unwrap_or_default(), q["text"].as_str().unwrap_or("")))
                .unwrap_or_else(|| "#1   2026-12-04\tIt works on my machine.".into());
            let or = |k: &str, d: &str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
            let mut v = vec![
                f("suiteprev", &sample, "", "", "quotes", &theme_of(cur)),
                theme_field(cur),
                f("note", "", "Your chat's best lines, kept. !addquote keeps one, !quote says one at random, and !quote 549 says that one alone. Any quote can have a sound, a video or a GIF with it, which plays on your stream when that quote comes up.", "", "", ""),
                f("toggle", "quotesOn", "Quotes", "Off, the two commands do nothing. If one of your actions uses the same command, the action runs instead (and still shows the quote on stream).", if on(cur, "quotesOn", true) { "true" } else { "false" }, ""),
                f("text", "quoteCommand", "Command to Say One", "On its own, a quote at random. With a number, like !quote 12, that one alone. With words, one with those words in it.", s(cur, "quoteCommand"), "!quote"),
                f("text", "quoteAddCommand", "Command to Add One", "The command and the words, like !addquote It works on my machine. It gets the next number.", s(cur, "quoteAddCommand"), "!addquote"),
                f("chips", "quoteAddWho", "Who Can Add Quotes", "", &or("quoteAddWho", "mods"), "everyone=Everyone|subscribers=Subscribers|vips=VIPs|mods=Moderators"),
                f("toggle", "quoteChat", "Say It in Chat", "The quote goes to chat as well as on your stream.", if on(cur, "quoteChat", true) { "true" } else { "false" }, ""),
                f("number", "quoteSecs", "How Long It Shows", "Seconds. A quote with a sound or a video shows until that ends, if it's longer (90 seconds at most).", &n(cur, "quoteSecs"), "8"),
                f("number", "quoteVolume", "Media Volume", "0 to 100, for the sounds and videos with your quotes.", &n(cur, "quoteVolume"), "80"),
                addr("/quotes", "About 1040 × 400 (more if your quotes have videos). It only shows while a quote is up. The sounds and videos play through this source, so leave its audio on in your streaming software."),
                f("link", "", "Try It", "A quote at random on your stream, with its media.", "", "call:suiteTest:quotes"),
                f("head", "", &format!("Your Quotes ({})", list.len()), "", "", ""),
                f("quoteadd", "", "Add a Quote", "Type it and press Enter, or click Add Quote. It gets the next number. To add a sound, video or GIF, click Add Media on it below.", "", ""),
            ];
            if list.len() > 8 || !find.is_empty() { v.push(f("quotefind", "", "Find a Quote", "Its number, or words in it.", &find, "")); }
            // (newest first; narrowed to a number, or to the words; twenty at a time)
            let want: Vec<String> = find.to_lowercase().split_whitespace().map(String::from).collect();
            let num = find.trim().trim_start_matches('#').parse::<u64>().ok();
            let shown: Vec<&Value> = list.iter().rev().filter(|q| match num {
                Some(k) => q["n"].as_u64() == Some(k),
                None => { let t = q["text"].as_str().unwrap_or("").to_lowercase(); want.iter().all(|w| t.contains(w.as_str())) }
            }).collect();
            const PER: usize = 20;
            let pages = shown.len().div_ceil(PER).max(1);
            let page = page.min(pages - 1);
            if shown.is_empty() {
                v.push(f("note", "", if list.is_empty() { "No quotes yet. Add one above, or let your moderators add them in chat." } else { "No quote matches that. Click Show All to see them all again." }, "", "", ""));
            }
            for q in shown.iter().skip(page * PER).take(PER) {
                let m = &q["media"];
                let kind = m["kind"].as_str().filter(|k| matches!(*k, "pic" | "video" | "audio") && m["src"].as_str().is_some_and(|x| x.starts_with("/overlay/"))).unwrap_or("");
                let by = q["by"].as_str().filter(|b| !b.is_empty()).map(|b| format!("Added by {b}")).unwrap_or_else(|| "Added".into());
                let day = q["date"].as_str().filter(|d| !d.is_empty()).map(|d| format!(" on {d}")).unwrap_or_default();
                let media = if kind.is_empty() { String::new() } else { format!("{}\t{}", m["src"].as_str().unwrap_or(""), quote_media_said(m)) };
                // (its words as the row's note, as they are: a label is cut at a "|")
                v.push(f("quoterow", &q["n"].to_string(), &format!("{by}{day}"), q["text"].as_str().unwrap_or(""), kind, &media));
            }
            if pages > 1 {
                let mut b = Vec::new();
                if page > 0 { b.push("quote:page:prev=Newer"); }
                if page + 1 < pages { b.push("quote:page:next=Older"); }
                v.push(f("buttons", "", "", &format!("Page {} of {}.", page + 1, pages), "", &b.join("|")));
            }
            v }),
        "overlay" => ("Single Monitor (WIP)".into(), overlay_page(cur, crate::plugrun::get(BOT).is_some(), &pgames_actions())),
        "category" => ("Category Switching".into(), crate::category::page(cur, &pgames_actions(), crate::plugrun::get(BOT).is_some())),
        "smart" => ("Smart Scenes (WIP)".into(), {
            let mut games: Vec<String> = crate::category::games(&pgames_actions()).into_iter().map(|g| g.category).filter(|c| !c.is_empty()).collect();
            games.sort_by_key(|g| g.to_lowercase());
            games.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
            crate::smartscene::page(cur, crate::plugrun::get(BOT).is_some(), crate::overlay::scenes(), &games)
        }),
        "answers" => ("Quick Answers".into(), vec![
            f("suiteprev", &qa_list(s(cur, "qaList")).first().map(|a| a.1.replace("{user}", "ZiplineZoe").replace("{song}", "A Song You Love by Your Favourite Artist")).unwrap_or_default(), "", "", "answers", &theme_of(cur)),
            theme_field(cur),
            f("note", "", "A pop-up on your stream that answers a viewer by name. When a message has the words you list, it shows @their name and your answer. It never hides or skips a message: your chat stays as it is.", "", "", ""),
            f("answers", "qaList", "Your Answers", "", if s(cur, "qaList").trim().is_empty() { QA_DEFAULT } else { s(cur, "qaList") }, if on(cur, "qaChat", false) { "1" } else { "0" }),
            f("number", "qaSecs", "How long it shows", "Seconds. If more are waiting, each takes its turn.", &n(cur, "qaSecs"), "10"),
            f("number", "qaCool", "Before the same answer again", "Seconds. So a busy chat doesn't get the same pop-up over and over.", &n(cur, "qaCool"), "30"),
            addr("/answers", "About 1040 × 400. It only shows while it's answering someone."),
            f("link", "", "Try it", "Your first answer, to you.", "", "call:suiteTest:answers"),
        ]),
        "voteskip" => ("Vote Skip".into(), vec![
            f("suiteprev", "", "", "", "voteskip", &theme_of(cur)),
            theme_field(cur),
            f("toggle", "skipOn", "Let chat vote to skip", "Off until you switch it on, so it doesn't take a command you already use.", if on(cur, "skipOn", false) { "true" } else { "false" }, ""),
            f("text", "skipCommand", "Chat command", "", s(cur, "skipCommand"), "!skip"),
            f("number", "skipVotes", "Votes needed", "Each viewer once a song. A new song starts the count again.", &n(cur, "skipVotes"), "5"),
            addr("/voteskip", "About 1040 × 260. It only shows while there are votes."),
            f("link", "", "Try it", "Two test votes, to see it.", "", "call:suiteTest:voteskip"),
        ]),
        "wheel" => ("Spin the Wheel".into(), { let mut v = vec![
            // (the preview: each prize and where its slice starts, in degrees, as "name=start|…" in its key;
            // its colours in its look)
            f("suiteprev", &wheel_slices(s(cur, "wheelPrizes")).iter().map(|(n, a)| format!("{}={a}", n.replace(['|', '='], " "))).collect::<Vec<_>>().join("|"), if s(cur, "wheelColors").is_empty() { "theme" } else { s(cur, "wheelColors") }, "", "wheel", &theme_of(cur)),
            theme_field(cur),
            f("link", "", "Try it", "A free spin, to see it on the preview and on your stream.", "", "call:suiteTest:wheel"),
            f("chips", "wheelColors", "Colours", "", if s(cur, "wheelColors").is_empty() { "theme" } else { s(cur, "wheelColors") }, "theme=Your Colours|alternate=Two Colours|rainbow=Rainbow|pastel=Pastel"),
            f("chips", "wheelSecs", "How Long It Spins", "", if s(cur, "wheelSecs").is_empty() { "6" } else { s(cur, "wheelSecs") }, "3=3 s|6=6 s|9=9 s|12=12 s"),
            f("toggle", "wheelHide", "Only show it while it spins", "Hidden the rest of the time, and for a few seconds after it lands.", if on(cur, "wheelHide", false) { "true" } else { "false" }, ""),
            f("head", "", "Prizes", "", "", ""),
            f("list", "wheelPrizes", "Prizes", "2 to 16. Add x2 or x3 to the end of one to make it twice or three times as likely, like Nothing! x3.", s(cur, "wheelPrizes"), "A shoutout | 100 points | Pick the next song | Nothing! | Hydrate"),
            f("head", "", "Who can spin", "", "", ""),
            f("toggle", "wheelOn", "Chat can spin it", "With its command. Actions can spin it too, with the Spin the Wheel step: from a Channel Points reward, say.", if on(cur, "wheelOn", false) { "true" } else { "false" }, ""),
        ];
            if on(cur, "wheelOn", false) {
                v.push(f("text", "wheelCommand", "Command", "", s(cur, "wheelCommand"), "!spin"));
                v.push(f("number", "wheelCooldown", "Wait between spins", "Seconds before the same viewer can spin again. 0 for no wait.", &n(cur, "wheelCooldown"), "0"));
                if on(cur, "pointsOn", false) { v.push(f("number", "wheelCost", "Points for a spin", "0 for free.", &n(cur, "wheelCost"), "0")); }
            }
            v.push(f("head", "", "When it lands", "", "", ""));
            v.push(f("toggle", "wheelChat", "Say it in chat", "", if on(cur, "wheelChat", true) { "true" } else { "false" }, ""));
            if on(cur, "wheelChat", true) { v.push(f("text", "wheelMessage", "Message", "{user} is who spun it, {prize} what it landed on.", s(cur, "wheelMessage"), "{user} spun the wheel: {prize}!")); }
            v.push(f("note", "", "To make something happen for a prize, add an action with Fun > The Wheel Landing as its trigger. %message% is the prize.", "", "", ""));
            v.push(addr("/wheel", "About 1040 × 1120."));
            v
        }),
        "cat" => ("Desk Pet (WIP)".into(), {
            let p = |k: &str, d: &str| -> String { let v = n(cur, k); if v.is_empty() { d.to_string() } else { v } };
            let t = |k: &str, d: bool| if on(cur, k, d) { "true" } else { "false" };
            let was = |spot: &str| cat_was(cur, spot);
            // (a picture of yours: chosen and turned in the choice's own card)
            let pic = |key: &str, pic: &str, act: &str, fits: &str, x: Field| {
                if p(key, "") != "own" { return x; }
                let has = !s(cur, pic).is_empty();
                with(x, &format!("PNG, JPG, GIF or WebP. A wide one fits best, as it's cropped to {fits}."), &if has { format!("pet:{act}=Choose Another Picture|pet:turn:{act}=Rotate It") } else { format!("pet:{act}=Choose a Picture") })
            };
            let glow = f("chips", "catGlow", "Neon Glow", "Lights up a neon outline around your pet when someone follows, subs, gifts, cheers, donates or raids. Your Colours are the two in Look for All Widgets.", &p("catGlow", "each"), "off=Off|each=A Colour for Each|colours=Your Colours");
            let glow = if p("catGlow", "each") == "off" { glow } else { with(glow, "Click one to see it, here and on your stream.", "call:suiteTest:glowfollow=Follow|call:suiteTest:glowsub=Sub|call:suiteTest:glowgift=Gifted Subs|call:suiteTest:glowbits=Cheer|call:suiteTest:glowdonation=Donation|call:suiteTest:glowraid=Raid") };
            let mut v = vec![
                f("suiteprev", "", "", "", "cat", &theme_of(cur)),
                addr("/pet", "Add it as a Browser source, 800 × 600. Around it is see-through. What you pick below shows on stream once you click Save."),
                f("note", "", "It hears your keys and your mouse only while your streaming software has it open, or you're on this page. Your stream sees which side of the keyboard you hit, never what you type. It's new and still being built (WIP).", "", "", ""),
                f("head", "", "Your Pet", "", "", ""),
                f("chips", "catPlace", "Where It Is", "At a Desk, it plays as you, with your keyboard, mouse or controller. In a Bed, it's a pet that hangs out on your stream and does its own thing.", &p("catPlace", "desk"), "desk=At a Desk|bed=In a Bed"),
                f("chips", "catAnimal", "Animal", "", &p("catAnimal", "cat"), "cat=Cat|dog=Dog|bunny=Bunny|fox=Fox|bear=Bear|panda=Panda|redpanda=Red Panda|tiger=Tiger|raccoon=Raccoon|hamster=Hamster|sheep=Sheep|horse=Horse|frog=Frog|duck=Duck|penguin=Penguin|dolphin=Dolphin|crab=Crab|capybara=Capybara|axolotl=Axolotl"),
                // (a cat's coats and a dog's breeds: the others have the one)
                if p("catAnimal", "cat") == "crab" {
                    f("chips", "catCrab", "Shell", "In Your Colours uses the two colours in Look for All Widgets.", &p("catCrab", "red"), "red=Red|silver=Silver|gold=Gold|sapphire=Sapphire|emerald=Emerald|ruby=Ruby|diamond=Diamond|jet=Jet Black|glimmer=Glimmer|chrome=Chrome|vampire=Vampire|heat=Heat|butter=Butter|nebula=Nebula|kaleidoscope=Kaleidoscope|prismatic=Prismatic|own=In Your Colours")
                } else if !matches!(p("catAnimal", "cat").as_str(), "cat" | "dog") { f("note", "", "", "", "", "") } else if p("catAnimal", "cat") == "dog" {
                    f("chips", "catDog", "Breed", "In Your Colours uses the two colours in Look for All Widgets.", &p("catDog", "corgi"), "corgi=Corgi|shiba=Shiba Inu|husky=Husky|golden=Golden Retriever|shepherd=German Shepherd|collie=Collie|beagle=Beagle|dalmatian=Dalmatian|pug=Pug|frenchie=French Bulldog|poodle=Poodle|own=In Your Colours")
                } else {
                    f("chips", "catFur", "Breed and Coat", "In Your Colours uses the two colours in Look for All Widgets.", &p("catFur", "white"), "white=White|ginger=Ginger|black=Black|grey=Grey Tabby|calico=Calico|tuxedo=Tuxedo|siamese=Siamese|cream=Scottish Fold|coon=Maine Coon|own=In Your Colours")
                },
                f("chips", "catEyes", "Eyes", "They follow your mouse.", &p("catEyes", "dots"), PET_EYES),
                f("chips", "catEyesBy", "Changing Eyes", "Now and Then swaps them every 15 to 45 seconds. With What Happens gives it hearts for a follow, stars for a sub, sparkles for a cheer or a donation and wide eyes for a raid. They also narrow when you type fast, close happily when the music's loud and droop before it falls asleep.", &p("catEyesBy", "off"), "off=Always the Same|random=Now and Then|react=With What Happens|both=Both"),
                f("chips", "catFace", "Face Spacing", "Fits What It Wears moves the mouth down to make room for glasses and for what's in its mouth.", &p("catFace", "auto"), "auto=Fits What It Wears|classic=Classic|roomy=Spread Out|close=Close Together"),
                f("head", "", "What It Wears", "", "", ""),
                f("chips", "catHat", "Hat", "Your pet can wear something from each of these at once. With the beanie, the ears poke out through it.", &p("catHat", was("hat")), "none=None|beanie=Beanie|santa=Santa Hat|cowboy=Cowboy Hat|wizard=Wizard Hat|tophat=Top Hat|chef=Chef's Hat|propeller=Propeller Cap|crown=Crown|party=Party Hat|cone=Traffic Cone|halo=Halo|duck=Rubber Duck|egg=Fried Egg"),
                f("chips", "catGlasses", "Glasses", "", &p("catGlasses", was("glasses")), "none=None|glasses=Glasses|shades=Thug Life Glasses|hearts=Heart Glasses|3d=3D Glasses|monocle=Monocle|patch=Eye Patch"),
                f("chips", "catBite", "In Its Mouth", "It moves with its mouth when you talk. Bubble Gum blows up and pops with your music.", &p("catBite", "none"), "none=Nothing|joint=Joint|cigar=Cigar|lolly=Lollipop|gum=Bubble Gum|rose=Rose|fish=Fish|bone=Bone"),
                f("chips", "catEar", "By Its Ear", "", &p("catEar", was("ear")), "none=Nothing|bow=Bow|flower=Flower|star=Star|leaf=Weed Leaf"),
                f("toggle", "catPhones", "Headphones", "They light up with your music.", t("catPhones", was("phones") == "true"), ""),
                f("head", "", "The Desk", "", "", ""),
                f("text", "catWords", "Words on the Desk", "Like your name. Leave it empty for none.", s(cur, "catWords"), "Your name"),
                pic("catTable", "catTablePic", "desk", "fill the desk", f("chips", "catTable", "Desk", "See-Through leaves only the edge of the desk, so your stream shows under it.", &p("catTable", "white"), "white=White|wood=Wood|one=A Colour You Pick|colours=Your Colours|theme=In Your Theme|own=Your Picture|clear=See-Through")),
                pic("catPad", "catPadPic", "pad", "fill the mousepad", f("chips", "catPad", "Mousepad", "Your Colours are the two in Look for All Widgets.", &p("catPad", "grey"), "grey=Grey|colours=Your Colours|paws=Paw Prints|check=Checkers|own=Your Picture")),
                f("chips", "catKeyShape", "Keyboard Shape", "", &p("catKeyShape", "loose"), "loose=Loose Keys|case=In a Case|caps=Chunky Keycaps|round=Round Keys|ears=Cat Ears|hearts=Hearts|split=Split in Two"),
                f("chips", "catBoard", "Keyboard Colours", "Pastel uses the two colours in Look for All Widgets.", &p("catBoard", "white"), "white=White|dark=Dark|retro=Retro|rainbow=Rainbow|candy=Pastel|typewriter=Typewriter"),
                f("chips", "catMouse", "Mouse", "Only the two gaming ones show your thumb buttons.", &p("catMouse", "gaming"), "gaming=Gaming, White|dark=Gaming, Dark|simple=Round|retro=Retro|rodent=A Real Mouse"),
                f("chips", "catPadLook", "Controller", "It's made to match, buttons and all. Your desk and your mousepad stay as they are.", &p("catPadLook", "mouse"), "mouse=Matches Your Mouse|board=Matches Your Keyboard"),
                f("toggle", "catLeft", "Left-Handed", "Your pet holds the mouse in its other paw, and the keyboard swaps sides.", t("catLeft", false), ""),
                f("toggle", "catFlip", "Mirror the Desk", "The desk slopes the other way, for the other corner of your stream. Your pet keeps the mouse in the same paw.", t("catFlip", false), ""),
                f("head", "", "What It Does", "", "", ""),
                f("chips", "catMode", "Playing With", "Whatever You're Using swaps to the controller when you pick one up.", &p("catMode", "auto"), "auto=Whatever You're Using|desk=Keyboard and Mouse|keys=Keyboard, Both Paws|pad=Controller|bongos=Bongos"),
                f("note", "", "If the paws stop typing while OBS or a game is in front, that program is running as administrator, and Windows hides your keys and clicks from OmniPulse. Run it normally, or right-click OmniPulse and choose Run as administrator too. The mouse still moves, unless the game hides the pointer.", "", "", ""),
                f("toggle", "catKeys", "Show Game Keys", "Lights up the real key when you press Q, W, E, R, A, S, D, Space or 1 to 7. Only while a game is full screen, so nothing you type elsewhere shows. With this off, the key that lights isn't the one you pressed.", t("catKeys", false), ""),
                f("chips", "catMusic", "With Your Music", "It moves to the song's own beat. A song OmniPulse hasn't played before takes about 20 seconds to learn. Until then, your pet listens and decides if it likes it.", &p("catMusic", "sway"), "off=Nothing|sway=Dance|drum=Drum on the Beat"),
                f("chips", "catMove", "How Much It Moves", "Follow the Song nods lightly in the quiet parts and headbangs in the loud ones, always on the beat.", &p("catMove", "song"), "song=Follow the Song|small=A Little|normal=Normal|big=A Lot"),
                f("toggle", "catNotes", "Music Notes", "Little notes float up while it dances.", t("catNotes", true), ""),
                f("toggle", "catReact", "Cheer for Your Viewers", "It throws its paws up for a follow, a sub or a raid.", t("catReact", true), ""),
                glow,
                f("head", "", "Bans and Timeouts", "It never shows who it was. This works for Twitch and Kick.", "", ""),
                with(f("toggle", "catBans", "React to Bans and Timeouts", "It does one of these when you or a moderator bans someone or times them out. Several at once count as one.", t("catBans", true), ""), "Click one to see it, here and on your stream.", "call:suiteTest:modban=Ban|call:suiteTest:modtimeout=Timeout"),
                f("head", "", "When You're Away", "", "", ""),
                f("chips", "catSleep", "After", "When you haven't touched anything for this long.", &p("catSleep", "120"), "0=Never|30=30 Seconds|60=1 Minute|120=2 Minutes|300=5 Minutes|600=10 Minutes|1200=20 Minutes|1800=30 Minutes"),
                f("head", "", "Your Voice", "", "", ""),
                f("toggle", "catMic", "Talk When You Talk", "Its mouth moves with your microphone. It matches the sounds you make, so a long \"ooo\" stays round and an \"aah\" opens wide. It never works out your words, and nothing is recorded or sent anywhere.", t("catMic", false), ""),
            ];
            // (an animal with the one coat has no row for it)
            v.retain(|x| x.kind != "note" || !x.label.is_empty());
            if p("catGlow", "each") != "off" {
                if let Some(at) = v.iter().position(|x| x.key == "catGlow") {
                    v.insert(at + 1, f("chips", "catGlowHow", "How It Glows", "Beam of Light runs around the outline, and in time with your music while a song plays.", &p("catGlowHow", "beam"), "beam=Beam of Light|twin=Two Beams|draw=Draws Itself On|beat=Flashes on the Beat|breathe=Breathes|steady=Steady"));
                }
            }
            // (what goes with something picked above it: right under it)
            let mut under = |key: &str, more: Vec<Field>| if let Some(at) = v.iter().position(|x| x.key == key) { for (i, x) in more.into_iter().enumerate() { v.insert(at + 1 + i, x); } };
            let size = |key: &str, label: &str| f("slide", key, label, "", &p(key, "100"), "50|200|%");
            if !matches!(p("catGlasses", was("glasses")).as_str(), "" | "none") { under("catGlasses", vec![size("catGlassesSize", "Glasses Size")]); }
            if p("catBite", "none") != "none" { under("catBite", vec![size("catBiteSize", "Mouth Item Size")]); }
            if !matches!(p("catEar", was("ear")).as_str(), "" | "none") { under("catEar", vec![size("catEarSize", "Ear Item Size")]); }
            if p("catTable", "white") == "one" { under("catTable", vec![pet_colour(cur, "catTableInk", "Desk Colour", "#ffffff")]); }
            if !s(cur, "catWords").trim().is_empty() {
                let look = p("catWordsLook", "plain");
                let mut w = vec![
                    f("chips", "catWordsFont", "Words Font", "Same as Your Widgets uses the font in Look for All Widgets.", s(cur, "catWordsFont"), &std::iter::once("=Same as Your Widgets".to_string()).chain(FONTS.iter().map(|n| format!("{n}={n}"))).collect::<Vec<_>>().join("|")),
                    f("chips", "catWordsLook", "Letter Colours", "Your Colours are the two in Look for All Widgets.", &look, "plain=Matches the Desk|own=One Colour|blend=Your Colours, Blended|turns=Your Colours, in Turn|rainbow=Rainbow"),
                ];
                if look == "own" { let mut c = f("colour", "catWordsColour", "Letter Colour", "", s(cur, "catWordsColour"), "#000000"); c.n = 0; w.push(c); }
                w.push(f("toggle", "catWordsLine", "Letter Outline", "A line around each letter, so they stand out on wood or a picture.", if on(cur, "catWordsLine", false) { "true" } else { "false" }, ""));
                under("catWords", w);
            }
            if (p("catMode", "auto") == "bongos" && p("catPlace", "desk") != "bed") || p("catMusic", "sway") == "drum" {
                let on_ = on(cur, "catDrumSound", false);
                let mut w = vec![f("toggle", "catDrumSound", "Bongo Sound", "A soft tap each time a paw hits a drum. You hear it from your streaming software, not here. To set how loud it is in OBS too, tick Control Audio via OBS on the Browser source.", if on_ { "true" } else { "false" }, "")];
                if on_ { w.push(f("slide", "catDrumVol", "Bongo Volume", "", &p("catDrumVol", "60"), "5|100|%")); }
                under("catMusic", w);
            }
            if p("catEyesBy", "off") != "off" {
                if let Some(at) = v.iter().position(|x| x.key == "catEyesBy") { v.insert(at + 1, ticks(cur, "catEyesOff", "Eyes It Can Use", "Click one to tick or untick it. It never shows the ones that aren't ticked.")); }
            }
            if p("catSleep", "120") != "0" {
                if let Some(at) = v.iter().position(|x| x.key == "catSleep") {
                    let idle = p("catIdle", "sleep");
                    v.insert(at + 1, f("chips", "catIdle", "What It Does Then", "Surprise Me picks a different one each time you go.", &idle, &format!("{PET_IDLES}|mix=Surprise Me")));
                    let mut more = Vec::new();
                    // (what's under it: for the one picked, or each one ticked)
                    let does = |id: &str| idle == id || (idle == "mix" && ticked(s(cur, "catIdleOff"), id));
                    if idle == "mix" { more.push(ticks(cur, "catIdleOff", "What It Can Do", "Click one to tick or untick it. Surprise Me only picks from the ones that are ticked.")); }
                    if does("sleep") {
                        more.push(f("chips", "catNightwear", "Wears to Bed", "It puts these on when it falls asleep, in place of its hat or its glasses.", &p("catNightwear", "none"), "none=Nothing Extra|mask=Sleep Mask|cap=Nightcap|both=Both"));
                        more.push(f("toggle", "catDrool", "Drool", "Every so often while it's asleep.", t("catDrool", true), ""));
                    }
                    if does("sign") {
                        more.push(f("text", "catSign", "What the Sign Says", "Up to 60 letters. Leave it empty for a funny one, a different one each time.", s(cur, "catSign"), "Your own words"));
                        if s(cur, "catSign").trim().is_empty() { more.push(ticks(cur, "catSignOff", "Funny Signs", "Click one to tick or untick it. It never holds up the ones that aren't ticked.")); }
                        if !on(cur, "catBans", true) { more.extend(sign_look(cur)); }
                    }
                    if does("book") {
                        more.push(f("text", "catBookTitle", "Book Title", "Up to 40 letters. Leave it empty for How to Human, or How to Cat for a dog.", s(cur, "catBookTitle"), "How to Human"));
                        more.push(font_pick(cur, "catBookFont", "Book Font", "Standard"));
                        more.push(pet_colour(cur, "catBookInk", "Book Title Colour", "#ffffff"));
                        more.push(pet_colour(cur, "catBookCover", "Book Cover Colour", "Second colour"));
                    }
                    for (i, x) in more.into_iter().enumerate() { v.insert(at + 2 + i, x); }
                }
            }
            if on(cur, "catBans", true) {
                if let Some(at) = v.iter().position(|x| x.key == "catBans") {
                    v.insert(at + 1, ticks(cur, "catBanOff", "For a Ban", "Click one to tick or untick it. It picks from the ones that are ticked."));
                    v.insert(at + 2, ticks(cur, "catOutOff", "For a Timeout", ""));
                    // (what goes with each one that's ticked: words of your own)
                    let (ban, out) = (|id: &str| ticked(s(cur, "catBanOff"), id), |id: &str| ticked(s(cur, "catOutOff"), id));
                    let words = |key: &str, label: &str, note: &str, eg: &str| f("text", key, label, note, s(cur, key), eg);
                    let mut w = vec![f("head", "", "Words and Colours", "Leave any of these empty for no words.", "", "")];
                    if ban("card") { w.push(words("catSayRed", "Words With the Red Card", "", "Sent off!")); }
                    if out("card") { w.push(words("catSayYellow", "Words With the Yellow Card", "", "Time out!")); }
                    if out("watch") { w.push(words("catSayWatch", "Words With the Watch", "", "Tick tock")); }
                    if out("no") { w.push(words("catSayNo", "Words With the Head Shake", "", "Nope")); }
                    if ban("shoo") { w.push(words("catSayShoo", "Words After the Hiss or Bark", "Leave it empty for Stay Out!", "STAY OUT!")); }
                    if ban("shades") { w.push(words("catSayShades", "Words With the Shades", "Leave it empty for Deal With It.", "DEAL WITH IT")); }
                    if ban("sign") { w.push(words("catBanSign", "Ban Sign", "Leave it empty for a funny one, a different one each time.", "Touch Grass")); }
                    if out("sign") { w.push(words("catOutSign", "Timeout Sign", "Leave it empty for a funny one, a different one each time.", "Naughty Corner")); }
                    w.push(font_pick(cur, "catSayFont", "Font for These Words", "Each Its Own"));
                    w.push(pet_colour(cur, "catSayInk", "Colour for These Words", "Each its own"));
                    w.extend(sign_look(cur));
                    for (i, x) in w.into_iter().enumerate() { v.insert(at + 3 + i, x); }
                }
            }
            if on(cur, "catMic", false) {
                let mics = crate::cat::mics();
                let ids: Vec<String> = mics.iter().map(|m| crate::cat::mic_id(m)).collect();
                let now = s(cur, "catMicName");
                let mut c = f("choose", "catMicName", "Microphone", if now.is_empty() || ids.iter().any(|i| i == now) { "" } else { "The one you picked isn't plugged in now." }, now, &format!("=Windows' Own Choice{}", ids.iter().map(|i| format!("|{i}={i}")).collect::<String>()));
                c.n = if now.is_empty() { 0 } else { ids.iter().position(|i| i == now).map_or(-1, |i| i as i32 + 1) };
                v.push(c);
                v.push(f("chips", "catAccent", "Your \"Oo\"", "In Scotland and Northern Ireland, the \"oo\" in \"food\" sounds closer to an \"ee\". Pick that if the mouth goes wide when you say it.", &p("catAccent", "any"), "any=Work It Out|scots=Scottish or Northern Irish"));
                v.push(f("chips", "catMicGain", "Sensitivity", "Pick a higher one if its mouth hardly opens, a lower one if it moves with background noise.", &p("catMicGain", "2"), "1=Low|2=Normal|4=High|8=Very High"));
            }
            if p("catPlace", "desk") == "bed" {
                let bed = p("catBed", "cosy");
                pet_in_bed(&mut v, &bed, if bed == "own" { vec![pet_colour(cur, "catBedOut", "Bed Colour", "#d9a574"), pet_colour(cur, "catBedIn", "Cushion Colour", "#fff3e0")] } else { Vec::new() });
            }
            v.push(f("head", "", "Theme and Credit", "", "", ""));
            v.push(theme_field(cur));
            v.push(f("link", "", "Bongobs Cat Plugin", "This widget is inspired by the OBS plugin by Weng Y.", "", "url:https://obsproject.com/forum/resources/bongobs-cat-plugin.992/"));
            v.push(f("note", "", "It's also inspired by Bongo Cat, first drawn by StrayRogue and given its bongos by DitzyFlama. OmniPulse isn't affiliated with any of them.", "", "", ""));
            v
        }),
        // (the GPU scenes in OBS: its address made from what's picked)
        "vis" => {
            let pick = |k: &str, d: &'static str| -> String { let v = s(cur, k); if v.is_empty() { d.to_string() } else { v.to_string() } };
            let (scene, scale, fps) = (Some(pick("visScene", "bars")).filter(|s| s != "depths" && s != "phosphor").unwrap_or_else(|| "smoke".into()), pick("visScale", "1"), pick("visFps", "60"));
            // (one address: what it shows is kept here, and OBS's picks it up when it's saved)
            let path = "/vis".to_string();
            let mut v = vec![
                f("widgetlive", "", "", "", "vis", ""),
                f("note", "", "The app's visualisers on stream, drawn by your streaming software. The GPU scenes are still being built, so they may change, and some may not look right yet.", "", "", ""),
                addr(&path, "Add it as a Browser source the size of your canvas, like 1920 × 1080. What you pick below shows on stream once you click Save. The app's own styles lay over your stream as they are; a GPU scene fills its source."),
                f("chips", "visScene", "Style", "The app's own styles, drawn see-through so they lay straight over your stream.", &scene, "bars=Bars|mirror=Mirror|peaks=Peaks|blocks=Blocks|dots=Dots|wave=Wave|solid=Solid Wave|centre=Centre|halo=Halo|pulse=Pulse|pet=Desk Pet"),
            ];
            if scene == "pet" || scene == "galaxy" { v.push(f("buttons", "", "", if scene == "galaxy" { "Your Desk Pet, at the desk you've picked for it, dancing to the song. Other pets drift past behind it, some asleep in their beds and some spinning in a chair. It doesn't follow your keyboard or mouse here." } else { "Your Desk Pet, at the desk you've picked for it, dancing to the song. It doesn't follow your keyboard or mouse here." }, "", "sheet:cat=Change Your Pet")); }
            let flat = !matches!(scene.as_str(), "smoke" | "swarm" | "ink" | "galaxy" | "pet");
            if flat {
                let pal = if s(cur, "visColors").is_empty() { "accent" } else { s(cur, "visColors") };
                v.push(f("chips", "visColors", "Colours", "Your App Theme's means the two colours of OmniPulse's own theme (App & Look). Album Art takes them from the cover of the song that's playing. Click a pair to use it, or Your Own to choose both colours yourself.", pal, "accent=Your App Theme's|art=Album Art|sunset=Sunset|ocean=Ocean|candy=Candy|mint=Mint|fire=Fire|gold=Gold|mono=Mono|custom=Your Own"));
                if pal == "custom" {
                    v.push(f("text", "visC1", "First colour", "As hex, like #8e9bff.", s(cur, "visC1"), "#8e9bff"));
                    v.push(f("text", "visC2", "Second colour", "", s(cur, "visC2"), "#ff7ac8"));
                }
                v.push(f("chips", "visTrail", "Motion Blur", "Leaves a fading trail behind what moves.", if s(cur, "visTrail").is_empty() { "off" } else { s(cur, "visTrail") }, "off=Off|short=Short|long=Long"));
            }
            v.extend([
                f("chips", "visScene", "Or a GPU Scene (WIP)", "Fuller pictures, drawn on your graphics card.", &scene, "smoke=Smoke|swarm=Swarm|ink=Ink|galaxy=Desk Pet and Galaxy"),
                f("chips", "visScale", "Detail", "Lower draws it smaller and stretches it to fit, for less work on your graphics card.", &scale, "0.5=Low|0.75=Medium|1=Full"),
                f("chips", "visFps", "Frame Rate", "", &fps, "30=30 a Second|60=60 a Second"),
                f("toggle", "visOffset", "Keep in time with OmniPulse Offset", "Holds it back by the Offset's delay, so it lands with what viewers hear. This only applies while OmniPulse Offset is on.", if on(cur, "visOffset", true) { "true" } else { "false" }, ""),
                f("note", "", "It disappears while nothing's playing, and the app only reads the music while your streaming software has it open.", "", "", ""),
            ]);
            ("Visualiser".into(), v)
        }
        "credits" => {
            let mut v = vec![
                f("suiteprev", "", "", "", "credits", &theme_of(cur)),
                theme_field(cur),
                f("note", "", "Rolls a thank-you to everyone who followed, subscribed, gifted, cheered, raided, donated or chatted since you went live, and the songs you played. Roll it at the end of your stream.", "", "", ""),
                addr("/credits", "Add it as a Browser source the size of your canvas, like 1920 × 1080. It's see-through until it rolls."),
                f("link", "", "Try it", "Rolls them now. With no one in them yet, it uses made-up names.", "", "call:suiteTest:credits"),
                f("text", "creditsTitle", "Title", "Shown first.", s(cur, "creditsTitle"), "Thanks for watching!"),
                f("text", "creditsEnd", "Last line", "Shown at the end. Leave it empty for none.", if cur.get("creditsEnd").is_none() { "See you next stream!" } else { s(cur, "creditsEnd") }, ""),
                f("chips", "creditsSpeed", "Speed", "", if s(cur, "creditsSpeed").is_empty() { "normal" } else { s(cur, "creditsSpeed") }, "slow=Slow|normal=Normal|fast=Fast"),
                f("toggle", "creditsLoop", "Roll again when it ends", "Keeps rolling, for an ending screen.", if on(cur, "creditsLoop", false) { "true" } else { "false" }, ""),
                f("text", "creditsCommand", "Chat command", "You and your moderators roll the credits with it. So can an action, with the Roll the Credits step.", s(cur, "creditsCommand"), "!credits"),
                f("head", "", "What they list", "", "", ""),
            ];
            for p in ["Followers", "Subscribers", "Gifted Subs", "Cheers", "Raiders", "Donations", "Chatters", "Songs Played"] {
                let k = format!("credits_{}", p.replace(' ', ""));
                v.push(f("toggle", &k, p, "", if on(cur, &k, true) { "true" } else { "false" }, ""));
            }
            ("Stream Credits".into(), v)
        }
        "leaderboard" => ("Leaderboard".into(), vec![
            f("suiteprev", "", "", "", "leaderboard", &theme_of(cur)),
            theme_field(cur),
            f("note", "", "The viewers with the most points. Points need to be on (Chatbot > Points and ranks).", "", "", ""),
            f("number", "boardCount", "How many", "3 to 10.", &n(cur, "boardCount"), "5"),
            addr("/leaderboard", "About 840 × 760."),
        ]),
        "tune" => ("Name That Tune".into(), vec![
            f("suiteprev", "", "", "", "tune", &theme_of(cur)),
            theme_field(cur),
            f("note", "", "Chat guesses the song you're playing. While a round's on, the Stream Widget hides the song's name and artist, and this widget shows a little more of the name as time goes. The first viewer to type the name or the artist wins.", "", "", ""),
            f("toggle", "tuneOn", "Start rounds from chat", "You and your moderators can start a round with the chat command. Actions can start one too, with the Start Name That Tune step (from a reward, say).", if on(cur, "tuneOn", false) { "true" } else { "false" }, ""),
            f("text", "tuneCommand", "Command", "", s(cur, "tuneCommand"), "!tune"),
            f("toggle", "tuneAnyone", "Anyone can start a round", "", if on(cur, "tuneAnyone", false) { "true" } else { "false" }, ""),
            f("number", "tuneSecs", "Seconds to guess", "15 to 300. A new song ends the round too.", &n(cur, "tuneSecs"), "60"),
            f("number", "tunePoints", "Points for winning", "With Points on. Actions can run on a win: Fun > Name That Tune Won.", &n(cur, "tunePoints"), "100"),
            f("text", "tuneMessage", "Round message", "Said when a round starts. {points} is the points, {pointsname} what they're called.", s(cur, "tuneMessage"), "🎵 Name That Tune! First to type the song's name or its artist wins {points} {pointsname}."),
            addr("/tune", "About 1040 × 360."),
            f("link", "", "Try it", "A round on what's playing now.", "", "call:suiteTest:tune"),
        ]),
        "emoterain" => ("Emote Rain".into(), {
            let or = |k: &str, d: &'static str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
            let (dir, from, src) = (or("rainDir", "down"), or("rainFrom", "all"), or("rainSource", "chat"));
            // (its look: which way, then the size and whether they spin, after "|")
            let mut prev = f("suiteprev", &from, &format!("{dir}|{}|{}", or("rainSize", "medium"), if on(cur, "rainSpin", true) { "spin" } else { "still" }), "", "emoterain", &theme_of(cur));
            prev.key = from.clone();
            let mut v = vec![
                prev,
                f("link", "", "Try it", "A burst, as it's set.", "", "call:suiteTest:emoterain"),
                f("head", "", "What rains", "", "", ""),
                f("chips", "rainSource", "Emotes", "Chat's are Twitch's, Kick's, 7TV's, BetterTTV's and FrankerFaceZ's, as your viewers use them.", &src, "chat=Chat's Emotes|mine=Your Own Pictures|both=Both"),
            ];
            if src != "chat" { v.push(f("text", "rainImages", "Your pictures", "Their addresses (PNG or GIF), with | between them. Up to 20.", s(cur, "rainImages"), "https://…/heart.png | https://…/star.gif")); }
            if src != "mine" { v.push(f("toggle", "rainChat", "Each emote said rains", "One for each emote in a chat message. When this is off, only bursts rain.", if on(cur, "rainChat", true) { "true" } else { "false" }, "")); }
            v.extend([
                f("head", "", "How it rains", "", "", ""),
                f("chips", "rainDir", "Which Way", "Fountain throws them up from the spot and lets them fall. Burst throws them out all around it. Float drifts them up like bubbles.", &dir, "down=Down|up=Up|left=To the Left|right=To the Right|fountain=Fountain|burst=Burst|float=Float"),
                f("chips", "rainFrom", "From Where", "A spot, such as where your camera is, or all over.", &from, "all=All Over|bl=Bottom Left|br=Bottom Right|tl=Top Left|tr=Top Right|b=Bottom Middle|c=Middle|custom=Your Own Spot"),
            ]);
            if from == "custom" {
                v.push(f("number", "rainX", "Across (%)", "0 is the left edge, 100 the right.", &n(cur, "rainX"), "85"));
                v.push(f("number", "rainY", "Down (%)", "0 is the top, 100 the bottom.", &n(cur, "rainY"), "85"));
            }
            v.extend([
                f("chips", "rainSize", "Size", "", &or("rainSize", "medium"), "small=Small|medium=Medium|large=Large"),
                f("chips", "rainSpeed", "Speed", "", &or("rainSpeed", "normal"), "slow=Slow|normal=Normal|fast=Fast"),
                f("chips", "rainAmount", "Emotes per Burst", "", &or("rainAmount", "30"), "15=15|30=30|60=60|100=100"),
                f("toggle", "rainSpin", "They spin", "", if on(cur, "rainSpin", true) { "true" } else { "false" }, ""),
                f("head", "", "What pours a burst", "", "", ""),
                f("toggle", "rainOnSub", "A sub or gift", "", if on(cur, "rainOnSub", true) { "true" } else { "false" }, ""),
                f("toggle", "rainOnRaid", "A raid", "", if on(cur, "rainOnRaid", true) { "true" } else { "false" }, ""),
                f("toggle", "rainOnBits", "A cheer of 100 bits or more", "", if on(cur, "rainOnBits", true) { "true" } else { "false" }, ""),
                f("toggle", "rainOnDono", "A donation", "", if on(cur, "rainOnDono", true) { "true" } else { "false" }, ""),
                f("toggle", "rainOnFollow", "A follow", "", if on(cur, "rainOnFollow", false) { "true" } else { "false" }, ""),
                f("note", "", "A new hype level pours one too, and so does the Make It Rain Emotes step in your actions (from a Channel Points reward, say).", "", "", ""),
                addr("/emotes", "Make it as big as your canvas (1920 × 1080), on top. It's see-through."),
            ]);
            v
        }),
        "import" => ("Import from Another Bot".into(), vec![
            f("note", "", "Your commands, timers and actions from another bot become the Suite's actions. Nothing in the other bot changes.", "", "", ""),
            f("link", "", "From a backup file", "Streamer.bot (an export, a .sb file or its backup zip) or Mix It Up (a .miubackup or .miucommand).", "", "import:file"),
            f("link", "", "Paste from Streamer.bot", "In Streamer.bot, click Export and copy the code it gives you. Then click this.", "", "import:paste"),
        ]),
        "points" => ("Points".into(), {
            let channel = s(cur, "pointsCurrency") == "channel";
            let mut v = vec![
                f("toggle", "pointsOn", "Points and ranks", "A currency viewers spend on song requests, the wheel and your actions, and ranks for your regulars.", if on(cur, "pointsOn", false) { "true" } else { "false" }, ""),
                f("chips", "pointsCurrency", "What Viewers Spend", if channel { "Twitch and Kick don't let any app see or take channel points, so paid things become rewards viewers redeem. If one can't be done, their points are given back." } else { "The chatbot's own points: viewers earn them by chatting." }, if channel { "channel" } else { "app" }, "app=The Chatbot's Points|channel=Channel Points"),
            ];
            if channel {
                v.push(f("note", "", "Request a Song and Spin the Wheel become channel points rewards, at the prices set on their pages (Song Requests, and the wheel's). Click below to make them, and again after changing a price. Games that bet points (gamble, duels, heists) are off.", "", "", ""));
                v.push(f("buttons", "", "", "OmniPulse makes its own rewards, because Twitch only lets the app that made a reward give its points back.", "", "pts:rewards=Make the Rewards"));
                // (the chatbot's own points still have a use: rewards opened to other platforms)
                v.push(f("note", "", "YouTube and TikTok have no channel points. To let viewers there redeem one of your rewards, open its action and turn on Let Other Platforms Redeem It. They earn and spend the chatbot's points, set below.", "", "", ""));
                v.extend([
                    f("text", "pointsName", "Name", "What the chatbot's points are called in chat.", s(cur, "pointsName"), "points"),
                    f("number", "pointsAmount", "Points Each Time", "Given to each viewer who chatted since the last time.", &n(cur, "pointsAmount"), "10"),
                    f("number", "pointsEvery", "How often (minutes)", "", &n(cur, "pointsEvery"), "10"),
                ]);
            } else {
                v.extend([
                    f("text", "pointsName", "Name", "What points are called in chat.", s(cur, "pointsName"), "points"),
                    f("number", "pointsAmount", "Points Each Time", "Given to each viewer who chatted since the last time.", &n(cur, "pointsAmount"), "10"),
                    f("number", "pointsEvery", "How often (minutes)", "", &n(cur, "pointsEvery"), "10"),
                    f("toggle", "pointsOffline", "Also while you're offline", "When this is off, viewers only earn points while you're live.", if on(cur, "pointsOffline", false) { "true" } else { "false" }, ""),
                    f("toggle", "pointsLurkers", "Lurkers earn too", "Everyone in your Twitch chat earns, not only those who chatted. Kick and YouTube don't list who's watching, so there it's still those who chatted.", if on(cur, "pointsLurkers", false) { "true" } else { "false" }, ""),
                    f("number", "pointsSubX", "Subscribers Earn Times", "Like 2 for double. 1 is the same as everyone.", &n(cur, "pointsSubX"), "1"),
                    f("number", "pointsVipX", "VIPs Earn Times", "", &n(cur, "pointsVipX"), "1"),
                    f("number", "pointsModX", "Moderators Earn Times", "", &n(cur, "pointsModX"), "1"),
                    f("number", "pointsCap", "Most a Viewer Can Earn", "They stop earning from chatting at this many. 0 means no limit. Games and actions can still give more.", &n(cur, "pointsCap"), "0"),
                    f("note", "", "Want a second currency, like tickets? Use Give or Take Points in an action and type its name in Currency. Give Points to Someone lets viewers pass points on.", "", "", ""),
                ]);
            }
            let by = s(cur, "pointsRankBy");
            let by = if by.is_empty() { if channel { "spent" } else { "points" } } else { by };
            v.push(f("chips", "pointsRankBy", "Ranks Count", "Channel points spent counts what viewers spend on any of your rewards from now on.", by, "points=The Chatbot's Points|spent=Channel Points Spent|both=Both, Added Up"));
            v.push(f("text", "pointsRanks", "Ranks", "Each rank is a number and a name, separated by commas.", s(cur, "pointsRanks"), "0 Newcomer, 100 Regular, 500 Veteran"));
            v
        }),
        _ => (String::new(), Vec::new()),
    }
}

/// The setup path's steps: (id, title, note, done, optional); the step's own lines from sheet()
pub fn steps(cur: &Map<String, Value>) -> Vec<(&'static str, String, String, bool, bool)> {
    let tw = s(cur, "login");
    let kk = s(cur, "kickLogin");
    let yt = on(cur, "ytOn", false) && !s(cur, "ytChannel").is_empty();
    let tt = on(cur, "ttOn", false) && !s(cur, "ttUser").is_empty();
    // (the streaming apps connected, by name)
    let app = [("OBS", on(cur, "obsOn", false)), ("Meld Studio", on(cur, "meldOn", false)), ("Streamlabs Desktop", on(cur, "slobsOn", false) && !s(cur, "slobsToken").is_empty())].iter().filter(|x| x.1).map(|x| x.0).collect::<Vec<_>>().join(" and ");
    vec![
        ("twitch", "Your Twitch channel".into(), if tw.is_empty() { "Connect the channel you stream on. Only stream on Kick or YouTube? Skip this.".into() } else { format!("Signed in as {tw}") }, !tw.is_empty(), true),
        ("twitchbot", "A bot account for Twitch".into(), if s(cur, "botLogin").is_empty() { "Optional. A second account that posts the chatbot's replies.".into() } else { format!("{} posts the replies", shown_name(cur, "botLogin", "botName")) }, !s(cur, "botLogin").is_empty(), true),
        ("kick", "Kick".into(), if kk.is_empty() { "Optional. Connect your Kick chat too.".into() } else { format!("Signed in as {kk}") }, !kk.is_empty(), true),
        ("kickbot", "A bot account for Kick".into(), if s(cur, "kickBotLogin").is_empty() { "Optional. A second Kick account that posts the replies.".into() } else { format!("{} posts the replies", s(cur, "kickBotLogin")) }, !s(cur, "kickBotLogin").is_empty(), true),
        ("youtube", "YouTube".into(), if yt { format!("Reading {}'s live chat", s(cur, "ytChannel")) } else { "Optional. Read your YouTube live chat too. No sign-in needed.".into() }, yt, true),
        ("tiktok", "TikTok (WIP)".into(), if tt { format!("Reading {}'s LIVE chat", s(cur, "ttUser")) } else { "Optional. Read your TikTok LIVE chat too. No sign-in needed.".into() }, tt, true),
        // (kept as "obs": what's skipped is remembered by it)
        ("obs", "Your streaming software".into(), if app.is_empty() { "Optional. OBS, Meld Studio or Streamlabs Desktop. Lets your actions change scenes and sources.".into() } else { format!("Connected to {app}.") }, !app.is_empty(), true),
        ("import", "Coming from another bot?".into(), if on(cur, "imported", false) { "Your commands and actions came across.".into() } else { "Optional. Bring your commands and actions from Streamer.bot or Mix It Up.".into() }, on(cur, "imported", false), true),
        ("features", "Choose what it does".into(), "Song requests, alerts and points. You can add games, timers and more in Actions later.".into(), on(cur, "setupDone", false), false),
    ]
}

/// A setup step's own lines: its sheet's, the bot ones only their account
pub fn step_fields(id: &str, cur: &Map<String, Value>) -> Vec<Field> {
    match id {
        "twitch" => sheet("twitch", cur).1.into_iter().filter(|x| x.key != "twitch:bot").collect(),
        "kick" => sheet("kick", cur).1.into_iter().filter(|x| x.key != "kick:bot" && x.key != "kickOn").collect(),
        "twitchbot" | "kickbot" => {
            let plat = if id == "kickbot" { "kick" } else { "twitch" };
            let mut v = vec![f("note", "", "Use a second account you've made for the bot, so replies don't come from your channel. Copy the sign-in link, open it in a private window, and sign in as the bot there. You stay signed in to your own account in your normal browser.", "", "", "")];
            v.extend(sheet(plat, cur).1.into_iter().filter(|x| x.key == format!("{plat}:bot")));
            v
        }
        "youtube" => sheet("youtube", cur).1,
        "tiktok" => sheet("tiktok", cur).1,
        "obs" => sheet("software", cur).1,
        "import" => sheet("import", cur).1,
        "features" => vec![
            f("toggle", "requests", "Song requests", "Viewers can ask for songs with !sr.", if on(cur, "requests", true) { "true" } else { "false" }, ""),
            f("toggle", "alerts", "Alerts", "Shows follows, subs, bits and raids on the Stream Widget.", if on(cur, "alerts", true) { "true" } else { "false" }, ""),
            f("toggle", "pointsOn", "Points", "Viewers earn points by chatting.", if on(cur, "pointsOn", false) { "true" } else { "false" }, ""),
        ],
        _ => Vec::new(),
    }
}

/// Which step is being done: the one asked for, else the first neither done nor skipped
pub fn step_now(cur: &Map<String, Value>, focus: &str) -> String {
    let skip = skipped(cur);
    let all = steps(cur);
    if all.iter().any(|x| x.0 == focus) { return focus.into(); }
    all.iter().find(|x| !x.3 && !skip.iter().any(|k| k == x.0)).map(|x| x.0.to_string()).unwrap_or_else(|| "features".into())
}

pub fn step_state(cur: &Map<String, Value>, id: &str, done: bool, now: &str) -> &'static str {
    if id == now { "now" } else if done { "done" } else if skipped(cur).iter().any(|k| k == id) { "skipped" } else { "todo" }
}

/// The services' tiles: (id, name, light, line1, line2), from what the chatbot says (or, not running, from what's set)
pub fn tiles(cur: &Map<String, Value>, st: &Value, running: bool) -> Vec<(&'static str, String, &'static str, String, String)> {
    let up = |k: &str| st[k]["up"].as_bool().unwrap_or(false);
    let light = |set: bool, k: &str| if !set { "off" } else if up(k) { "ok" } else { "warn" };
    // (your name as Twitch shows it, once the chatbot's asked; the lower-case login till then)
    let tw = st["twitch"]["name"].as_str().filter(|n| !n.is_empty() && n.eq_ignore_ascii_case(s(cur, "login"))).unwrap_or(shown_name(cur, "login", "loginName"));
    let kk = s(cur, "kickLogin");
    let wait = if running { "Connecting..." } else { "The chatbot is stopped" };
    vec![
        ("twitch", "Twitch".into(), light(!tw.is_empty(), "twitch"), if tw.is_empty() { "Not signed in".into() } else if up("twitch") { tw.to_string() } else { format!("{tw}: {}", wait.to_lowercase()) }, if s(cur, "botLogin").is_empty() { "No bot account".into() } else { format!("Bot: {}", shown_name(cur, "botLogin", "botName")) }),
        ("kick", "Kick".into(), light(on(cur, "kickOn", false) && !kk.is_empty(), "kick"), if !on(cur, "kickOn", false) { "Off".into() } else if kk.is_empty() { "Not signed in".into() } else if up("kick") { kk.to_string() } else { format!("{kk}: {}", wait.to_lowercase()) }, if s(cur, "kickBotLogin").is_empty() { "No bot account".into() } else { format!("Bot: {}", s(cur, "kickBotLogin")) }),
        ("youtube", "YouTube".into(), light(on(cur, "ytOn", false) && !s(cur, "ytChannel").is_empty(), "youtube"), if !on(cur, "ytOn", false) { "Off".into() } else if s(cur, "ytChannel").is_empty() { "Needs your channel".into() } else if up("youtube") { "Reading your live chat".into() } else { "Waiting for you to go live".into() }, "Chat, Super Chats, members".into()),
        ("tiktok", "TikTok (WIP)".into(), light(on(cur, "ttOn", false) && !s(cur, "ttUser").is_empty(), "tiktok"), if !on(cur, "ttOn", false) { "Off".into() } else if s(cur, "ttUser").is_empty() { "Needs your TikTok name".into() } else if up("tiktok") { "Reading your LIVE chat".into() } else { "Waiting for you to go live".into() }, "Chat, gifts, follows".into()),
        software(cur, st),
        lights_tile(),
        tips(cur, st),
        shared(cur, st),
    ]
}

/// The guests signed in (sharedGuests: a list kept as text by the chatbot)
pub fn shared_guests(cur: &Map<String, Value>) -> Vec<Value> {
    cur.get("sharedGuests").and_then(|v| v.as_str()).and_then(|t| serde_json::from_str::<Value>(t).ok()).and_then(|v| v.as_array().cloned()).unwrap_or_default()
}

/// Co-Stream, in one tile: off, or the guests' channels, lit while their chats are up
fn shared(cur: &Map<String, Value>, st: &Value) -> (&'static str, String, &'static str, String, String) {
    if !on(cur, "sharedOn", false) { return ("shared", "Co-Stream".into(), "off", "Off".into(), "Guest streamers' channels beside yours, for one event".into()); }
    let list = shared_guests(cur);
    if list.is_empty() { return ("shared", "Co-Stream".into(), "warn", "On, no guest signed in yet".into(), "Sign the guests in below".into()); }
    let ups: Vec<&Value> = st["shared"]["guests"].as_array().map(|a| a.iter().collect()).unwrap_or_default();
    let up = !ups.is_empty() && ups.iter().all(|g| g["up"].as_bool().unwrap_or(false));
    let names: Vec<String> = list.iter().map(|g| format!("{}: {}", if g["plat"] == "kick" { "Kick" } else { "Twitch" }, g["login"].as_str().filter(|x| !x.is_empty()).or(g["slug"].as_str()).unwrap_or("?"))).collect();
    ("shared", "Co-Stream".into(), if up { "ok" } else { "warn" }, names.join(", "), format!("{} guest{}: their chat and alerts come in with yours", list.len(), if list.len() == 1 { "" } else { "s" }))
}

/// Your streaming software, in one tile: OBS, Meld Studio or Streamlabs Desktop, whichever are on
fn software(cur: &Map<String, Value>, st: &Value) -> (&'static str, String, &'static str, String, String) {
    let up = |k: &str| st[k]["up"].as_bool().unwrap_or(false);
    let apps = [("obs", "OBS", on(cur, "obsOn", false)), ("meld", "Meld Studio", on(cur, "meldOn", false)), ("slobs", "Streamlabs Desktop", on(cur, "slobsOn", false) && !s(cur, "slobsToken").is_empty()), ("vts", "VTube Studio", on(cur, "vtsOn", false)), ("wavelink", "Wave Link", on(cur, "wlOn", false))];
    let set: Vec<_> = apps.iter().filter(|a| a.2).collect();
    if set.is_empty() { return ("software", "Streaming Software".into(), "off", "Not connected".into(), "OBS, Meld Studio or Streamlabs Desktop".into()); }
    let ok = set.iter().any(|a| up(a.0));
    let line = set.iter().map(|a| format!("{}: {}", a.1, if up(a.0) { "connected" } else { "waiting for it to open" })).collect::<Vec<_>>().join(", ");
    ("software", "Streaming Software".into(), if ok { "ok" } else { "warn" }, line, "Scenes, sources and more".into())
}

/// What's linked in Lights (nothing, in a test: a test doesn't read this PC's own)
fn lights_now() -> omnipulse_core::lights::Store { if cfg!(test) { Default::default() } else { omnipulse_core::lights::store() } }

/// Your lights, in one tile: how many are linked, by make
fn lights_tile() -> (&'static str, String, &'static str, String, String) {
    let (h, g, n, a, t) = omnipulse_core::lights::counts(&lights_now());
    let e = lights_now().elgato.len();
    if h + g + n + a + t + e == 0 { return ("lights", "Lights (WIP)".into(), "off", "Not set up".into(), "Hue, Govee, Nanoleaf, Smart Life, Home Assistant".into()); }
    let line = [(h, "Hue"), (g, "Govee"), (n, "Nanoleaf"), (e, "Elgato"), (t, "Smart Life"), (a, "Home Assistant")].iter().filter(|x| x.0 > 0).map(|x| format!("{} {}", x.0, x.1)).collect::<Vec<_>>().join(", ");
    ("lights", "Lights (WIP)".into(), "ok", line, "For your actions".into())
}

/// Tips and donations, in one tile: Streamlabs' and StreamElements'
fn tips(cur: &Map<String, Value>, st: &Value) -> (&'static str, String, &'static str, String, String) {
    let up = |k: &str| st[k]["up"].as_bool().unwrap_or(false);
    let apps = [("streamlabs", "Streamlabs", !s(cur, "streamlabsToken").is_empty()), ("streamelements", "StreamElements", !s(cur, "streamelementsToken").is_empty()), ("kofi", "Ko-fi", !s(cur, "kofiToken").is_empty() && !s(cur, "kofiUrl").is_empty()), ("throne", "Throne", on(cur, "throneOn", false) && !s(cur, "throneUrl").is_empty()), ("fourthwall", "Fourthwall", !s(cur, "fourthwallSecret").is_empty() && !s(cur, "fourthwallUrl").is_empty())];
    let set: Vec<_> = apps.iter().filter(|a| a.2).collect();
    if set.is_empty() { return ("tips", "Tips and Donations".into(), "off", "Not set up".into(), "Streamlabs, StreamElements, Ko-fi, Throne or Fourthwall".into()); }
    let line = set.iter().map(|a| format!("{}: {}", a.1, if up(a.0) { "listening" } else { "not connected" })).collect::<Vec<_>>().join(", ");
    ("tips", "Tips and Donations".into(), if set.iter().all(|a| up(a.0)) { "ok" } else { "warn" }, line, "As alerts, and for your actions".into())
}

/// What it does: (id, name, note, on, has a sheet)
pub fn feats(cur: &Map<String, Value>, st: &Value) -> Vec<(&'static str, String, String, bool, bool)> {
    let (all, live) = (st["actions"]["all"].as_u64(), st["actions"]["on"].as_u64());
    let name = if s(cur, "pointsName").is_empty() { "points".to_string() } else { s(cur, "pointsName").to_string() };
    vec![
        ("requests", "Song requests".into(), {
            let or = |k: &str, d: &str| if s(cur, k).is_empty() { d.to_string() } else { s(cur, k).to_string() };
            format!("{}, {}, {}", or("srCommands", "!sr, !request"), or("songCommands", "!song"), or("wrongCommands", "!wrongsong"))
        }, on(cur, "requests", true), true),
        ("alerts", "Alerts".into(), "Follows, subs, bits and raids, on stream".into(), on(cur, "alerts", true), true),
        ("points", "Points and ranks".into(), format!("{} {name} every {} minutes", if n(cur, "pointsAmount").is_empty() { "10".into() } else { n(cur, "pointsAmount") }, if n(cur, "pointsEvery").is_empty() { "10".into() } else { n(cur, "pointsEvery") }), on(cur, "pointsOn", false), true),
        // (moderation: Auto-Ban first; the rules, for links, caps and emote spam, are Actions' A Rule Broken)
        ("moderation", "Moderation".into(), if on(cur, "abOn", false) {
            let own = s(cur, "abTerms").split(['|', '\n']).filter(|x| !x.trim().is_empty()).count();
            format!("Auto-Ban on: {own} of your terms{}", if on(cur, "abPack", true) { ", and common spam" } else { "" })
        } else { "Auto-Ban spam and anything you name".into() }, on(cur, "abOn", false), true),
        ("games", "Games (WIP)".into(), {
            let on = pgames_on(&pgames_actions());
            if on.is_empty() { "Chat games on stream for your breaks, and games on points".into() } else { format!("Chat games on stream, and on points: {}", on.join(", ")) }
        // (its switch is Chat Games' own, as on its tile in Widgets)
        }, !s(cur, "widgetsOff").split('|').any(|x| x.trim() == "games"), true),
        // (each game's an action of its own: no switch for all of them here)
        ("category", "Category Switching".into(), "Switches your stream's category when a program or game opens".into(), !crate::category::games(&pgames_actions()).is_empty(), true),
        ("smart", "Smart Scenes (WIP)".into(), "One button that switches to the right scene for your game".into(), !crate::smartscene::list(s(cur, crate::smartscene::KEY)).is_empty(), true),
        ("actions", "Actions".into(), match (all, live) { (Some(a), Some(l)) => format!("{a} made, {l} on"), _ => "Commands, timers, events".into() }, true, false),
    ]
}

/// What's Next on the Suite's page: up to three things worth trying, from OmniPulse's own settings and the
/// chatbot's own counts only (never an account's details): (id, title, line, act, icon). One hidden with its ×
/// is kept in "nextHidden" and not offered again
pub fn next_up(cur: &Map<String, Value>, st: &Value, playlists: usize) -> Vec<(&'static str, &'static str, &'static str, &'static str, &'static str)> {
    let actions = pgames_actions();
    let hidden: Vec<&str> = s(cur, "nextHidden").split('|').filter(|x| !x.is_empty()).collect();
    let has_trigger = |t: &str| actions.iter().any(|a| a["trigger"]["type"] == t);
    let requests = st["counts"]["requests"].as_u64().unwrap_or(0);
    let mut v = Vec::new();
    if actions.is_empty() { v.push(("command", "Make Your First Command", "Someone types a word in chat, the chatbot answers. Start from a ready-made one.", "actions", "actions")); }
    if on(cur, "requests", true) && requests >= 10 && !on(cur, "pref_reqLimits", true) { v.push(("reqlimit", "Lots of Requests Today", "Set how many can wait at once, so your queue doesn't run away.", "sheet:requests", "queue")); }
    if on(cur, "requests", true) && playlists > 0 && s(cur, "pref_reqPlaylist").is_empty() { v.push(("reqpl", "Keep Your Requests in a Playlist", "Every song your chat asks for is saved, with who asked for it.", "sheet:requests", "queue")); }
    if !on(cur, "abOn", false) { v.push(("autoban", "Stop Spam Bots Before They Post", "Auto-Ban takes down follower-seller messages the moment they're typed.", "sheet:moderation", "shield")); }
    if !on(cur, "pointsOn", false) { v.push(("points", "Give Your Regulars Points", "They earn them by chatting, and spend them on requests and games.", "sheet:points", "coins")); }
    if !actions.is_empty() && !has_trigger("timer") { v.push(("timer", "Remind Your Chat Now and Then", "A timer says your socials or a tip every so often. Add one in Actions.", "actions", "clock")); }
    if pgames_on(&actions).is_empty() { v.push(("games", "Try a Chat Game in Your Next Break", "Chat plays by typing while you step away. Start a break from the Games page.", "sheet:games", "dice")); }
    if !on(cur, "alerts", true) { v.push(("alerts", "Turn On Alerts", "Follows, subs, bits and raids, shown on your stream.", "sheet:alerts", "bell")); }
    v.into_iter().filter(|x| !hidden.contains(&x.0)).take(3).collect()
}

/// The card's name and line, and its counts
pub fn card(cur: &Map<String, Value>, st: &Value, running: bool) -> (String, String, String) {
    let name = [shown_name(cur, "botLogin", "botName"), shown_name(cur, "login", "loginName"), s(cur, "kickBotLogin"), s(cur, "kickLogin")].into_iter().find(|x| !x.is_empty()).unwrap_or("Your chatbot").to_string();
    let mut on_ = Vec::new();
    if st["twitch"]["up"].as_bool() == Some(true) { on_.push("Twitch"); }
    if st["kick"]["up"].as_bool() == Some(true) { on_.push("Kick"); }
    let sub = if !running { "Stopped. Start it to answer your chat.".to_string() }
        else if on_.is_empty() { "Running, but not connected to a chat yet. Sign in below.".to_string() }
        else { format!("Answering in your {} chat{}", on_.join(" and "), if on_.len() > 1 { "s" } else { "" }) };
    let c = &st["counts"];
    let stats = if running { format!("Since it started: {} replies, {} song requests and {} alerts", c["replies"].as_u64().unwrap_or(0), c["requests"].as_u64().unwrap_or(0), c["alerts"].as_u64().unwrap_or(0)) } else { String::new() };
    (name, sub, stats)
}

/// Some to try in its test chat, from what it answers: a request, then the actions' own commands, then points
pub fn examples(cur: &Map<String, Value>) -> Vec<String> {
    let mut out = Vec::new();
    if on(cur, "requests", true) {
        let sr = s(cur, "srCommands").split(',').map(|x| x.trim()).find(|x| !x.is_empty()).unwrap_or("!sr").to_string();
        out.push(format!("{sr} take on me"));
    }
    let actions = match cur.get("actions") { Some(Value::String(t)) => serde_json::from_str::<Value>(t).unwrap_or(Value::Null), Some(v) => v.clone(), None => Value::Null };
    for a in actions.as_array().into_iter().flatten() {
        if out.len() >= 3 { break; }
        if a["on"] == false || a["trigger"]["type"] != "command" { continue; }
        if let Some(c) = a["trigger"]["command"].as_str().map(str::trim).filter(|c| c.starts_with('!') && !out.iter().any(|x| x == c)) { out.push(c.to_string()); }
    }
    if out.len() < 3 && on(cur, "pointsOn", false) { out.push("!points".into()); }
    if out.len() < 3 && on(cur, "requests", true) { out.push("!song".into()); }
    out
}

/// A special hype train tried from the sheet (the plugin's suiteTest's kind: "hype", "hypegold", "hypeshared"…):
/// what its preview shows from then on. A plain "hype" is a regular train again
pub fn hype_try(kind: &str) {
    HYPE_TRY.with(|t| {
        let mut t = t.borrow_mut();
        match kind.strip_prefix("hype").unwrap_or("") {
            "gold" => t.0 = "golden_kappa".into(),
            "treasure" => t.0 = "treasure".into(),
            "mythic" => t.0 = "mythic".into(),
            "shared" => t.1 = true,
            "record" => t.2 = true,
            _ => *t = Default::default(),
        }
    });
}
/// What the Hype Train's preview is told: "kind|shared|record", each empty when it isn't
fn hype_try_key(on: bool) -> String {
    if !on { return String::new(); }
    HYPE_TRY.with(|t| { let t = t.borrow(); if t.0.is_empty() && !t.1 && !t.2 { String::new() } else { format!("{}|{}|{}", t.0, if t.1 { "shared" } else { "" }, if t.2 { "record" } else { "" }) } })
}

/// The games on points, each an action step's kind: its name and what it is
pub const PGAMES: &[(&str, &str, &str)] = &[
    ("slots", "Slots", "Viewers bet points on a spin of three reels."),
    ("gamble", "Gamble", "Viewers bet points on a roll, for a chance at several times the bet."),
    ("duel", "Duel", "Two viewers bet points against each other."),
    ("heist", "Heist", "Chat pools its points for a heist. Each one makes it out, or gets caught."),
    ("trivia", "Trivia", "A question in chat, with points for the first right answer."),
];
/// The chatbot's actions, as kept
pub fn pgames_actions() -> Vec<Value> {
    crate::SHARED.with(|s| s.borrow().as_ref().and_then(|sh| sh.try_borrow().ok().and_then(|a| a.web.prefs["pluginSettings"][BOT]["actions"].as_array().cloned()))).unwrap_or_default()
}
/// The action that is a points game (the first with that game's step), if there's one
pub fn pgame_at(actions: &[Value], kind: &str) -> Option<usize> {
    actions.iter().position(|a| a["steps"].as_array().is_some_and(|st| st.iter().any(|x| x["type"] == kind)))
}
/// The points games switched on, by name
pub fn pgames_on(actions: &[Value]) -> Vec<&'static str> {
    PGAMES.iter().filter(|g| pgame_at(actions, g.0).is_some_and(|i| actions[i]["on"].as_bool() != Some(false))).map(|g| g.1).collect()
}
/// A points game switched on or off, from the Games page: its action switched with it; with none yet and it
/// going on, one made (the Actions template of that game, in a Games group, its name free)
pub fn pgame_switch(actions: &mut Vec<Value>, kind: &str, on: bool) {
    match pgame_at(actions, kind) {
        Some(i) => actions[i]["on"] = json!(on),
        None if on => { pgame_make(actions, kind, true); }
        None => {}
    }
}
/// A points game's action as Actions' template has it
fn pgame_template(kind: &str) -> Option<Value> {
    crate::flows::templates().into_iter().find(|t| t.1["steps"].as_array().is_some_and(|st| st.len() == 1 && st[0]["type"] == kind)).map(|t| t.1)
}
/// A points game's action made from its template, in a Games group, its name free; where it is in the list
fn pgame_make(actions: &mut Vec<Value>, kind: &str, on: bool) -> Option<usize> {
    let mut a = pgame_template(kind)?;
    let want = a["name"].as_str().unwrap_or("Game").to_string();
    let taken = |n: &str| actions.iter().any(|x| x["name"].as_str().is_some_and(|y| y.eq_ignore_ascii_case(n)));
    let name = if !taken(&want) { want.clone() } else { (2..).map(|k| format!("{want} {k}")).find(|n| !taken(n)).unwrap_or(want) };
    a["name"] = json!(name);
    a["on"] = json!(on);
    a["group"] = json!("Games");
    actions.push(a);
    Some(actions.len() - 1)
}
/// A points game's command, or one of its numbers, as typed on the Games page: into its action
pub fn pgame_set(actions: &mut Vec<Value>, kind: &str, field: &str, text: &str) {
    // (changed while it's off and never made: made now, still off)
    let Some(i) = pgame_at(actions, kind).or_else(|| pgame_make(actions, kind, false)) else { return };
    if field == "command" {
        let c = text.trim();
        if !c.is_empty() { actions[i]["trigger"]["command"] = json!(c); }
        return;
    }
    let Ok(x) = text.trim().parse::<f64>() else { return };
    if let Some(step) = actions[i]["steps"].as_array_mut().and_then(|st| st.iter_mut().find(|x| x["type"] == kind)) { step[field] = json!(x); }
}

/// Quick Answers' own, until you change them (the plugin starts with the same)
pub const QA_DEFAULT: &str = r#"[{"ask":"how request, how song request, request a song","say":"Here's how! Type !sr and a song's name or its link."},{"ask":"what song, song name, whats playing","say":"This is {song}."}]"#;
/// Quick Answers as kept (a list of what to listen for and what to say); nothing kept yet: the ones it starts with
pub fn qa_list(kept: &str) -> Vec<(String, String)> {
    qa_full(kept).into_iter().map(|a| (a.0, a.1)).collect()
}
/// Each answer with its own "post it in chat too" (None: not chosen for it yet, so it goes by the old switch
/// that was for all of them)
fn qa_full(kept: &str) -> Vec<(String, String, Option<bool>)> {
    let kept = if kept.trim().is_empty() { QA_DEFAULT } else { kept };
    serde_json::from_str::<Vec<Value>>(kept).unwrap_or_default().iter().map(|a| (a["ask"].as_str().unwrap_or("").to_string(), a["say"].as_str().unwrap_or("").to_string(), a["chat"].as_bool())).collect()
}
fn qa_keep(list: &[(String, String, Option<bool>)]) -> String {
    Value::Array(list.iter().map(|(ask, say, chat)| match chat { Some(c) => json!({ "ask": ask, "say": say, "chat": c }), None => json!({ "ask": ask, "say": say }) }).collect()).to_string()
}
/// Whether each answer is posted in chat too (`all`: the old switch for all of them, for any not chosen yet)
pub fn qa_chats(kept: &str, all: bool) -> Vec<bool> {
    qa_full(kept).iter().map(|a| a.2.unwrap_or(all)).collect()
}
/// One answer's "post it in chat too", switched over
pub fn qa_chat(kept: &str, i: usize, all: bool) -> String {
    let mut list = qa_full(kept);
    if let Some(a) = list.get_mut(i) { a.2 = Some(!a.2.unwrap_or(all)); }
    qa_keep(&list)
}
/// An empty answer added at the end, to fill in (30 at most; one still empty isn't added to)
pub fn qa_add(kept: &str) -> Result<String, String> {
    let mut list = qa_full(kept);
    if list.len() >= 30 { return Err("That's 30 answers, the most there can be. Take one away first.".into()); }
    if list.last().is_some_and(|a| a.0.trim().is_empty() && a.1.trim().is_empty()) { return Err("Fill in the empty one first.".into()); }
    list.push((String::new(), String::new(), Some(false)));
    Ok(qa_keep(&list))
}
/// One taken away
pub fn qa_del(kept: &str, i: usize) -> String {
    let mut list = qa_full(kept);
    if i < list.len() { list.remove(i); }
    qa_keep(&list)
}
/// One's words to listen for ("ask") or its answer ("say"), as typed: 200 characters at most
pub fn qa_set(kept: &str, i: usize, part: &str, text: &str) -> String {
    let mut list = qa_full(kept);
    if let Some(a) = list.get_mut(i) {
        let t: String = text.chars().take(200).collect();
        if part == "ask" { a.0 = t } else { a.1 = t }
    }
    qa_keep(&list)
}

/// Auto-Ban's own terms, as kept ("a | b", or a line each)
pub fn ab_terms(kept: &str) -> Vec<String> {
    kept.split(['|', '\n']).map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect()
}

/// Auto-Ban's terms' own reasons, as kept: each by its term, in small letters
pub fn ab_reasons(kept: &str) -> std::collections::BTreeMap<String, String> {
    serde_json::from_str(kept).unwrap_or_default()
}

/// Terms added to Auto-Ban's (one typed, or several pasted with | or a line between them): the terms to keep, or
/// why not. One there already (whatever its capitals) isn't added twice; one under three letters and numbers is
/// refused, as it would never be looked for
pub fn ab_term_add(kept: &str, typed: &str) -> Result<String, String> {
    let mut terms = ab_terms(kept);
    let new = ab_terms(typed);
    if new.is_empty() { return Err("Type a term first.".into()); }
    let before = terms.len();
    for t in new {
        let t: String = t.chars().take(100).collect();
        if t.chars().filter(|c| c.is_alphanumeric()).count() < 3 { return Err(format!("\"{t}\" is too short: a term needs at least 3 letters or numbers.")); }
        if !terms.iter().any(|x| x.to_lowercase() == t.to_lowercase()) { terms.push(t); }
    }
    if terms.len() == before { return Err("That term is on your list already.".into()); }
    Ok(terms.join(" | "))
}

/// A term taken off Auto-Ban's list, its own reason with it: the terms and the reasons to keep
pub fn ab_term_del(kept: &str, reasons: &str, i: usize) -> (String, String) {
    let mut terms = ab_terms(kept);
    let mut own = ab_reasons(reasons);
    if i < terms.len() { own.remove(&terms.remove(i).to_lowercase()); }
    (terms.join(" | "), if own.is_empty() { String::new() } else { serde_json::json!(own).to_string() })
}

/// A term's own reason set (empty: the usual one again): the reasons to keep
pub fn ab_reason_set(kept: &str, reasons: &str, i: usize, reason: &str) -> String {
    let mut own = ab_reasons(reasons);
    if let Some(t) = ab_terms(kept).get(i) {
        let reason: String = reason.trim().chars().take(200).collect();
        if reason.is_empty() { own.remove(&t.to_lowercase()); } else { own.insert(t.to_lowercase(), reason); }
    }
    if own.is_empty() { String::new() } else { serde_json::json!(own).to_string() }
}

/// Who Auto-Ban leaves alone besides you and your moderators ("mods": no one else, "vips", "subs", "vips,subs"),
/// with VIPs or subscribers switched on or off
pub fn ab_spare_set(kept: &str, who: &str, on: bool) -> String {
    let has = |w: &str| if w == who { on } else { kept.contains(w) };
    match (has("vips"), has("subs")) { (true, true) => "vips,subs", (true, false) => "vips", (false, true) => "subs", (false, false) => "mods" }.into()
}

/// A page key as the settings have it (a feature's switch: its setting's own name)
pub fn key_of(k: &str) -> &str {
    match k { "feat:requests" => "requests", "feat:alerts" => "alerts", "feat:points" => "pointsOn", "feat:moderation" => "abOn", "feat:overlay" => "ovOn", x => x }
}

/// A value as its field's type keeps it
pub fn value_of(manifest: &Value, key: &str, v: &str) -> Value {
    let kind = manifest.as_array().into_iter().flatten().find(|x| x["key"] == key).and_then(|x| x["type"].as_str()).unwrap_or("text");
    match kind {
        "toggle" => json!(v == "true"),
        "number" => v.trim().parse::<f64>().map(|x| json!(x)).unwrap_or(Value::Null),
        _ => json!(v),
    }
}

/// An account's icons: the plugin's method for each (in: sign in here; link: its link copied; out: signed out)
pub fn method(act: &str) -> Option<&'static str> {
    // (Co-Stream's guests: any number, each row's key ending in their name; a sign-out names them (guestOut))
    if act.starts_with("out:twitch:guest:") { return Some("signOutGuest"); }
    if act.starts_with("out:kick:guest:") { return Some("signOutKickGuest"); }
    if act.starts_with("out:youtube:guest:") { return Some("signOutYouTubeGuest"); }
    if act.starts_with("in:twitch:guest") { return Some("signInGuest"); }
    if act.starts_with("link:twitch:guest") { return Some("signInGuestCopy"); }
    if act.starts_with("in:kick:guest") { return Some("signInKickGuest"); }
    if act.starts_with("link:kick:guest") { return Some("signInKickGuestCopy"); }
    Some(match act {
        "in:twitch:channel" => "signInChannel", "link:twitch:channel" => "signInChannelCopy", "out:twitch:channel" => "signOutChannel",
        "in:twitch:bot" => "signInBot", "link:twitch:bot" => "signInBotCopy", "out:twitch:bot" => "signOutBot",
        "in:kick:channel" => "signInKick", "link:kick:channel" => "signInKickCopy", "out:kick:channel" => "signOutKickChannel",
        "in:kick:bot" => "signInKickBot", "link:kick:bot" => "signInKickBotCopy", "out:kick:bot" => "signOutKickBot",

        // (channel points as the currency: its rewards made on Twitch and Kick)
        "pts:rewards" => "makePointRewards",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_webcam_overlay_is_one_source_the_size_of_what_it_holds() {
        let p = |id: &str, place: &str, size: &str| (id.to_string(), id.to_string(), place.to_string(), size.to_string());
        // (a camera alone: its own size, with the margin round it)
        let a = cam_laid(640.0, 360.0, &[], &[]);
        assert_eq!((a.w, a.h), (640.0 + 72.0, 360.0 + 72.0));
        assert_eq!((a.parts[0].x, a.parts[0].y, a.parts[0].w, a.parts[0].h), (36.0, 36.0, 640.0, 360.0));
        // (parts round it: all of them inside it, none moved for want of room, nothing overlapping; it's wider
        // with one on the left, taller with ones above and below)
        let parts = [p("name", "below", "medium"), p("live", "corner", "small"), p("alerts", "above", "large"), p("now", "above", "medium"), p("chat", "left", "medium")];
        let b = cam_laid(640.0, 360.0, &parts, &[]);
        assert!(b.moved.is_empty() && b.overlaps.is_empty(), "{:?} {:?}", b.moved, b.overlaps);
        assert!(b.parts.iter().all(|q| q.x >= 35.0 && q.y >= 35.0 && q.x + q.w <= b.w - 35.0 && q.y + q.h <= b.h - 35.0), "{b:?}");
        assert!(b.w > a.w + 200.0 && b.h > a.h + 200.0 && b.w % 2.0 == 0.0 && b.h % 2.0 == 0.0, "{} {}", b.w, b.h);
        // (its page's settings: the shape asked for, and no place on a canvas anywhere)
        let cur: Map<String, Value> = serde_json::from_value(json!({ "camRatio": "square", "camP_alerts": false, "camP_live": false, "camP_name": false })).unwrap();
        let c = cam_arrange(&cur);
        assert_eq!((c.parts.len(), c.w, c.h), (1, 480.0 + 72.0, 480.0 + 72.0));
        let cfg = cam_config(&cur, None);
        assert!(cfg["ratio"] == "square" && cfg["parts"].as_array().unwrap().is_empty() && cfg.get("spot").is_none());
        // (its page: nothing asking where the camera is, with a part picked or not)
        for sel in ["", "name", "alerts"] {
            CAM_SEL.with(|s| *s.borrow_mut() = sel.into());
            let f = sheet("cam", &cur).1;
            assert!(f.iter().all(|x| !x.key.starts_with("camSpot") && !matches!(x.key.as_str(), "camX" | "camY" | "camW" | "camH")), "picked {sel}");
            assert_eq!(f.iter().any(|x| x.kind == "campart"), !sel.is_empty());
        }
        CAM_SEL.with(|s| s.borrow_mut().clear());
    }

    #[test]
    fn webcam_parts_sharing_a_side_dont_overlap() {
        let p = |id: &str, place: &str, size: &str| (id.to_string(), id.to_string(), place.to_string(), size.to_string());
        // (the camera bottom right: no room under it, so the name tag goes above, with the rest stacked there)
        let parts = [p("name", "below", "medium"), p("live", "corner", "small"), p("now", "above", "medium"), p("alerts", "above", "large"), p("hype", "above", "medium"), p("follow", "left", "medium"), p("sub", "left", "medium")];
        let a = cam_arrange_in(1920.0, 1080.0, (72.0, 62.0, 26.0, 34.0), &parts, &[]);
        assert!(a.overlaps.is_empty(), "{:?}", a.overlaps);
        assert_eq!(a.moved, vec![("name".to_string(), "above".to_string())]);
        assert!(a.parts.iter().all(|q| q.x >= 0.0 && q.y >= 0.0 && q.x + q.w <= 1920.1 && q.y + q.h <= 1080.1));
        // (side by side above, as asked: one row, not one over another)
        let a = cam_arrange_in(1920.0, 1080.0, (72.0, 62.0, 26.0, 34.0), &parts[2..4], &[("above".into(), "row".into())]);
        assert!((a.parts[1].y + a.parts[1].h - (a.parts[2].y + a.parts[2].h)).abs() < 0.5);
        assert!(a.overlaps.is_empty(), "{:?}", a.overlaps);
        // (the corner badge kept off the clock inside the top, with something above the camera too)
        let a = cam_arrange_in(1920.0, 1080.0, (72.0, 62.0, 26.0, 34.0), &[p("live", "corner", "small"), p("alerts", "above", "large"), p("clock", "in-top", "small")], &[]);
        assert!(a.overlaps.is_empty(), "{:?}", a.overlaps);
        // (too many for anywhere: the overlap's found)
        let big: Vec<_> = (0..6).map(|_| p("chat", "left", "large")).collect();
        let a = cam_arrange_in(1920.0, 1080.0, (40.0, 30.0, 26.0, 34.0), &big, &[("left".into(), "column".into())]);
        assert!(!a.overlaps.is_empty());
    }

    #[test]
    fn panel_words_show_formatted() {
        let md = rich_md("Hi, I'm **Sam** and *you* __rock__\r\n- one\n- two #3\n\n1. first\n2. second\nThe end <3");
        assert_eq!(md, "Hi, I'm **Sam** and *you* <u>rock</u>\n\n- one\n- two \\#3\n\n1. first\n2. second\n\nThe end \\<3");
        let st = slint::StyledText::from_markdown(&md);
        assert!(st.is_ok(), "{:?}", st.err());
    }

    #[test]
    fn panels_kept_before_their_list_came_in() {
        let mut cur = Map::new();
        cur.insert("panelList".into(), json!("About Me: Music / Good vibes | Rules"));
        cur.insert("panelOwnIcons".into(), json!(" | /overlay/r.png"));
        let p = panels(&cur);
        assert_eq!(p, vec![Panel { title: "About Me".into(), body: "Music\nGood vibes".into(), ..Default::default() }, Panel { title: "Rules".into(), img: "/overlay/r.png".into(), ..Default::default() }]);
        cur.insert("panelItems".into(), json!(panels_json(&p)));
        cur.insert("panelList".into(), json!("Something else"));
        assert_eq!(panels(&cur), p);
        assert_eq!(rich_plain("**Hi** *there*\n- one\n2. two"), "Hi there\n\u{2022} one\n2. two");
    }

    #[test]
    fn labels_in_title_case() {
        assert_eq!(title_case("Wait between requests"), "Wait Between Requests");
        assert_eq!(title_case("Points for every 100 bits"), "Points for Every 100 Bits");
        assert_eq!(title_case("Start or resume"), "Start or Resume");
        assert_eq!(title_case("Picked: \u{201c}be right back, grabbing\u{2026}\u{201d} now"), "Picked: \u{201c}be right back, grabbing\u{2026}\u{201d} Now");
        assert_eq!(title_case("Who it's for"), "Who It's For");
        assert_eq!(title_case("A GIF with it"), "A GIF With It");
        assert_eq!(title_case("Shown for (seconds)"), "Shown for (Seconds)");
        assert_eq!(title_case("Leave it empty."), "Leave it empty.");
    }

    #[test]
    fn a_prize_marked_x3_gets_three_times_the_slice() {
        let w = wheel_slices("Nothing! x3 | A shoutout");
        assert_eq!(w, vec![("Nothing!".to_string(), 0.0), ("A shoutout".to_string(), 270.0)]);
        assert_eq!(wheel_slices("").len(), 5);
    }

    fn m(v: Value) -> Map<String, Value> { v.as_object().unwrap().clone() }

    #[test]
    fn the_path_goes_on_from_what_is_done_and_skipped() {
        let cur = m(json!({ "login": "Me", "setupSkip": ["twitchbot"] }));
        assert_eq!(step_now(&cur, ""), "kick");
        assert_eq!(step_now(&cur, "twitch"), "twitch");
        let st = steps(&cur);
        assert_eq!(step_state(&cur, "twitch", st[0].3, "kick"), "done");
        assert_eq!(step_state(&cur, "twitchbot", st[1].3, "kick"), "skipped");
        assert_eq!(step_state(&cur, "obs", st[6].3, "kick"), "todo");
        assert_eq!((st[5].0, st[6].0), ("tiktok", "obs"));
        // (any of the streaming apps counts, and YouTube once it has a channel)
        let st = steps(&m(json!({ "meldOn": true, "ytOn": true, "ytChannel": "@me" })));
        assert!(st[4].3 && !st[5].3 && st[5].0 == "tiktok" && st[6].3 && st[6].2.contains("Meld Studio"));
    }

    #[test]
    fn the_page_shows_its_changes_over_what_is_saved() {
        let saved = m(json!({ "login": "Me", "requests": true, "token": "new" }));
        let orig = m(json!({ "login": "", "requests": true, "token": "" }));
        let edit = m(json!({ "login": "", "requests": false, "token": "" }));
        let cur = current(&saved, &edit, &orig);
        assert_eq!((cur["login"].as_str(), cur["requests"].as_bool(), cur["token"].as_str()), (Some("Me"), Some(false), Some("new")));
    }

    #[test]
    fn omnipulses_own_apps_need_only_a_sign_in() {
        // (nothing to make: no Client ID to paste, only the accounts and the switch for your own app)
        let keys = |id: &str, cur: &Map<String, Value>| sheet(id, cur).1.into_iter().map(|x| x.key).filter(|k| !k.is_empty()).collect::<Vec<_>>();
        // (and Shared Chat's switch: whether a partner's chatters use your commands)
        assert_eq!(keys("twitch", &m(json!({}))), vec!["twitch:channel", "twitch:bot", "twitchOwnApp", "sharedCommands", "rewardCommandsOff"]);
        assert_eq!(keys("kick", &m(json!({}))), vec!["kickOn", "kickChannel", "kick:channel", "kick:bot", "kickOwnApp"]);
        assert!(keys("twitch", &m(json!({ "twitchOwnApp": true }))).contains(&"twitchClientId".to_string()));
        // (and a sign-in's given them, Kick's to be finished by the relay)
        let mut v = m(json!({}));
        sign_in_extras(&mut v, "https://relay");
        assert_eq!((v["twitchClientId"].as_str(), v["twitchRelay"].as_str(), v["kickClientId"].as_str(), v["kickClientSecret"].as_str(), v["kickRelay"].as_str()), (Some(TWITCH_ID), Some("https://relay"), Some(KICK_ID), Some(""), Some("https://relay")));
        let mut own = m(json!({ "kickOwnApp": true, "kickClientId": "mine", "kickClientSecret": "s" }));
        sign_in_extras(&mut own, "https://relay");
        assert_eq!((own["kickClientId"].as_str(), own["kickRelay"].as_str()), (Some("mine"), Some("")));
    }

    #[test]
    fn examples_come_from_what_it_answers() {
        let cur = m(json!({ "requests": true, "srCommands": "!request, !sr", "actions": [{ "on": true, "trigger": { "type": "command", "command": "!hello" } }, { "on": false, "trigger": { "type": "command", "command": "!off" } }] }));
        assert_eq!(examples(&cur), vec!["!request take on me", "!hello", "!song"]);
    }

    #[test]
    fn tiles_light_as_the_chatbot_says() {
        let cur = m(json!({ "login": "Me", "kickOn": true, "kickLogin": "", "obsOn": true }));
        let t = tiles(&cur, &json!({ "twitch": { "up": true }, "obs": { "up": false } }), true);
        let light = |id: &str| t.iter().find(|x| x.0 == id).map(|x| x.2).unwrap_or("");
        assert_eq!((light("twitch"), light("kick"), light("software"), light("youtube"), light("tiktok"), light("tips")), ("ok", "off", "warn", "off", "off", "off"));
        assert_eq!(t[0].3, "Me");
        assert!(method("link:kick:bot") == Some("signInKickBotCopy") && method("out:twitch:channel") == Some("signOutChannel"));
    }
}

#[cfg(test)]
mod pet_tests {
    use serde_json::{json, Value};

    /// Everything the Desk Pet's page offers is drawn, every breed that's drawn is offered, and each choice can be kept
    #[test]
    fn what_the_pet_offers_is_what_it_draws() {
        let html = include_str!("../../core/widget/cat.html");
        let manifest = include_str!("../../../plugins/chatbot/manifest.json");
        let page = |v: Value| super::sheet("cat", v.as_object().unwrap()).1;
        let mut lines = page(json!({ "catAnimal": "dog", "catIdle": "mix", "catMic": true, "catGlasses": "shades", "catBite": "lolly", "catEar": "bow", "catWords": "Hi", "catWordsLook": "own", "catMode": "bongos", "catDrumSound": true }));
        lines.extend(page(json!({ "catAnimal": "cat", "catIdle": "sign", "catEyesBy": "both" })));
        lines.extend(page(json!({ "catAnimal": "crab" })));
        let ids = |key: &str| -> Vec<String> { lines.iter().find(|x| x.key == key).unwrap_or_else(|| panic!("{key} isn't on the page")).extra.split('|').filter_map(|o| o.split_once('=')).map(|o| o.0.to_string()).collect() };
        for (list, key) in [("const DOGS = {", "catDog"), ("const CATS = {", "catFur"), ("const CRABS = {", "catCrab"), ("const WILD = {", "catAnimal")] {
            let from = html.find(list).unwrap() + list.len();
            let drawn: Vec<&str> = html[from..from + html[from..].find("  };").unwrap()].lines().filter_map(|l| l.trim().split_once(": {")).map(|l| l.0).collect();
            assert!(drawn.len() >= 9, "{key}: {drawn:?}");
            let offered = ids(key);
            for d in &drawn { assert!(offered.iter().any(|o| o == d), "{key}: {d} is drawn but can't be picked"); }
            for o in offered.iter().filter(|o| !matches!(o.as_str(), "own" | "cat" | "dog")) { assert!(drawn.contains(&o.as_str()), "{key}: {o} can be picked but isn't drawn"); }
        }
        // (each spot's first choice is what's drawn when nothing else is)
        for key in ["catHat", "catGlasses", "catBite", "catEar", "catEyes", "catBoard", "catKeyShape", "catMouse", "catGlowHow", "catIdle", "catNightwear", "catFace"] {
            for id in ids(key).iter().skip(1).filter(|o| !matches!(o.as_str(), "none" | "classic" | "steady")) {
                assert!(html.contains(&format!("\"{id}\"")) || html.contains(&format!(" {id}: {{")), "{key}: {id} can be picked but isn't drawn");
            }
        }
        // (ticks: all of them to start with; one unticked is gone from what the pet's told; the last one stays)
        let cur = json!({ "catIdle": "mix", "catEyesBy": "random" }).as_object().unwrap().clone();
        let two = || (String::from("#000000"), String::from("#ffffff"));
        assert_eq!(super::cat_config(&cur, two())["idles"].as_array().unwrap().len(), ids("catIdle").len() - 1);
        let mut cur2 = cur.clone();
        for id in ids("catIdle").iter().filter(|i| !matches!(i.as_str(), "mix" | "knock")) { let v = super::tick(&cur2, "catIdleOff", id).unwrap(); cur2.insert("catIdleOff".into(), json!(v)); }
        assert_eq!(super::cat_config(&cur2, two())["idles"], json!(["knock"]));
        assert!(super::tick(&cur2, "catIdleOff", "knock").is_none());
        cur2.insert("catIdleOff".into(), json!(super::tick(&cur2, "catIdleOff", "book").unwrap()));
        assert_eq!(super::cat_config(&cur2, two())["idles"], json!(["book", "knock"]));
        // (everything the page is told, it draws with; and each word of its own reaches it)
        let told = super::cat_config(json!({ "catSayRed": " Bye! ", "catKeyShape": "caps", "catSignBoard": "#112233", "catBookTitle": "Mine" }).as_object().unwrap(), two());
        for k in ["shape", "tableInk", "bedOut", "bedIn", "signFont", "signInk", "signBoard", "bookTitle", "bookFont", "bookInk", "bookCover", "sayFont", "sayInk"] { assert!(told.get(k).is_some() && (html.contains(&format!("o.{k}")) || html.contains(&format!("O.{k}"))), "{k} isn't drawn"); }
        for k in told["says"].as_object().unwrap().keys() { assert!(html.contains(&format!("says.{k}")) || html.contains(&format!("\"{k}\"")), "says {k} isn't drawn"); }
        assert_eq!((&told["says"]["banCard"], &told["shape"], &told["signBoard"], &told["bookTitle"]), (&json!("Bye!"), &json!("caps"), &json!("#112233"), &json!("Mine")));
        // (in a bed: nothing only a desk has, and what's left is all drawn and kept too)
        let bed = json!({ "catPlace": "bed", "catIdle": "mix", "catMic": true }).as_object().unwrap().clone();
        let there = super::sheet("cat", &bed).1;
        for k in ["catBoard", "catKeyShape", "catTableInk", "catMouse", "catPad", "catTable", "catKeys", "catMode", "catLeft", "catPadLook"] { assert!(there.iter().all(|x| x.key != k), "{k} is only for a desk"); }
        assert!(there.iter().any(|x| x.key == "catBed") && there.iter().filter(|x| x.key != "catPlace").all(|x| !x.label.contains("Desk") && !x.extra.contains("Desk")), "{:?}", there.iter().filter(|x| x.label.contains("Desk") || x.extra.contains("Desk")).map(|x| &x.label).collect::<Vec<_>>());
        let tabs = |lines: &Vec<super::Field>| super::tabs_of("cat", lines).into_iter().map(|t| t.0.to_string()).collect::<Vec<_>>();
        assert_eq!(tabs(&there), ["Your Pet", "Wearing", "Bed", "Moves", "Bans", "Antics", "Voice", "Theme and Credit"]);
        assert_eq!(tabs(&lines), ["Your Pet", "Wearing", "Desk", "Moves", "Bans", "Away", "Voice", "Theme and Credit"]);
        for (key, to) in [("catBanOff", "BANS"), ("catOutOff", "OUTS")] { for id in ids(key) { let list = &html[html.find(&format!("{to} = {{")).unwrap()..]; assert!(list[..list.find('}').unwrap()].contains(&format!("{id}: ")), "{key} {id} isn't drawn"); } }
        assert_eq!(super::cat_config(json!({ "catBanOff": "hammer,sign" }).as_object().unwrap(), two())["banDo"], json!(["shoo", "shades", "card"]));
        for id in ["cosy", "grey", "colours", "theme"] { assert!(html.contains(&format!("{id}: ")), "the {id} bed isn't drawn"); }
        assert_eq!(super::cat_config(&bed, two())["place"], "bed");
        assert_eq!(super::cat_config(&cur, two())["place"], "desk");
        for x in lines.iter().chain(&there).filter(|x| x.key.starts_with("cat")) { assert!(manifest.contains(&format!("\"key\": \"{}\"", x.key)), "{} isn't kept", x.key); }
    }
}

#[cfg(test)]
mod tab_tests {
    /// Every long page splits into tabs of about a screen each, and a short page has none
    #[test]
    fn long_pages_split_at_their_headings() {
        let cur = serde_json::Map::new();
        for (id, n) in [("games", 5), ("hype", 3), ("lights", 7), ("panels", 3), ("emoterain", 3), ("goals", 2), ("wheel", 2), ("tune", 2), ("credits", 2), ("quotes", 2), ("timer", 2), ("latest", 2)] {
            let lines = super::sheet(id, &cur).1;
            let tabs = super::tabs_of(id, &lines);
            assert_eq!(tabs.len(), n, "{id}: {:?}", tabs.iter().map(|t| &t.0).collect::<Vec<_>>());
            assert!(tabs.windows(2).all(|w| w[0].1 < w[1].1), "{id}");
            assert_eq!(lines[tabs[0].1].kind, "head", "{id}");
        }
        for id in ["twitch", "kick", "moderation", "cam", "scene"] {
            assert!(super::tabs_of(id, &super::sheet(id, &cur).1).is_empty(), "{id}");
        }
        let row = super::tab_row(&[("A".into(), 1), ("B".into(), 4)], 1);
        assert_eq!((row.kind, row.value.as_str(), row.extra.as_str()), ("tabs", "1", "0=A|1=B"));
    }
}
