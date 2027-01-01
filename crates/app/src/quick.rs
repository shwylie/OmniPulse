// Quick Setup's ready-made actions (the chatbot's Simple view): what each is called, the group it's under, the
// action it makes, and its blanks: the few things only you can say (which sound, which source, which reward), asked
// for on one small card. Everything else is already filled in; More Settings opens the rest.
// See docs/mockups/quick-actions-1.html and -2.html.

use serde_json::{json, Value};

use crate::flows;

/// One of Quick Setup's: `top` puts it under Most Used too
pub struct Quick { pub id: &'static str, pub title: &'static str, pub note: &'static str, pub group: &'static str, pub top: bool }

/// The groups, in the order of their pills (Most Used first, made of the ones marked `top`)
pub const GROUPS: &[(&str, &str)] = &[("top", "Most Used"), ("fun", "Fun and Random"), ("rewards", "Rewards"), ("big", "Big Moments"), ("handy", "Handy Commands")];

const fn q(id: &'static str, title: &'static str, note: &'static str, group: &'static str, top: bool) -> Quick { Quick { id, title, note, group, top } }

pub const QUICK: &[Quick] = &[
    q("socials", "Socials Command", "!socials posts your links", "handy", true),
    q("follows", "Thank New Followers", "Says thanks in chat", "big", true),
    q("raiders", "Welcome Raiders", "Welcomes a raid and shouts them out", "big", true),
    q("requests", "Song Requests", "!sr adds a song to the queue", "handy", true),
    q("lurk", "Lurk Command", "!lurk thanks lurkers", "handy", true),
    q("reminder", "Reminders", "Posts a tip every 15 minutes", "handy", true),
    q("subs", "Thank Subs", "Says thanks when someone subscribes", "big", true),
    q("clip", "Clip Command", "!clip makes a clip and posts it", "handy", true),
    q("firstchat", "Greet First-Time Chatters", "Welcomes someone's first message", "big", true),
    q("coin", "Coin Flip", "!flip says heads or tails", "fun", false),
    q("dice", "Roll the Dice", "!roll gives a number, 1 to 100", "fun", false),
    q("rate", "Rate Me", "!rate says how goblin you are today", "fun", false),
    q("roulette", "Roulette", "!roulette: 1 in 6 gets timed out", "fun", false),
    q("hug", "Hug Someone", "!hug @friend, with a random line", "fun", false),
    q("sound", "Random Sound", "Plays one of your sounds, at random", "fun", true),
    q("rclip", "Random Clip", "!randomclip posts one of your clips", "fun", false),
    q("8ball", "Magic 8-Ball", "!8ball answers a question", "fun", false),
    q("hydrate", "Hydrate!", "A sip reminder on stream", "rewards", false),
    q("posture", "Posture Check", "Tells you to sit up straight", "rewards", false),
    q("read", "Read My Message", "Says their message out loud", "rewards", false),
    q("lights", "Change the Lights (WIP)", "They type a colour, your lights change", "rewards", false),
    q("mute", "Mute Me", "Mutes your mic for 30 seconds", "rewards", false),
    q("petcam", "Show the Pet Cam", "Shows a source for a minute", "rewards", false),
    q("vipday", "VIP for a Day", "A VIP, taken away again by itself", "rewards", false),
    q("raidparty", "Raid Party", "Emotes rain and your lights flash", "big", false),
    q("subhype", "Sub Hype", "Your lights flash and a sound plays", "big", false),
    q("save", "Save That!", "!save clips it and saves your replay", "big", false),
    q("live", "We're Live", "Posts to Discord when you go live", "big", true),
    q("ads", "Ads Coming Up", "Warns chat before an ad break", "big", false),
    q("end", "Thanks for Watching", "!end rolls the credits", "big", false),
    q("uptime", "How Long You've Been Live", "!uptime", "handy", false),
    q("followage", "How Long They've Followed", "!followage", "handy", false),
    q("count", "Count Something", "!deaths, or any word you like", "handy", false),
    q("so", "Shout Someone Out", "!so @friend", "handy", true),
    q("brb", "Be Right Back", "!brb: your BRB scene, mic muted", "handy", false),
    q("discord", "Discord Link", "!discord posts your invite", "handy", false),
];

/// Song Requests' switch isn't an action: it's the chatbot's own setting
pub const QUICK_SETTING: &str = "requests";

/// What the actions are made for: the program you stream with, whether you've lights linked, and whether Welcome
/// Raiders is already on (it shouts raiders out, and Twitch only takes one at a time)
#[derive(Clone, Copy, Default)]
pub struct Setup { pub stage: Stage, pub lights: bool, pub raiders: bool }

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Stage { #[default] Obs, Meld, Slobs }

fn step(id: &str, set: Value) -> Value { let mut d = flows::defaults(flows::STEPS, id); put(&mut d, set); d }
fn trig(id: &str, set: Value) -> Value { let mut d = flows::defaults(flows::TRIGGERS, id); put(&mut d, set); d }
fn put(d: &mut Value, set: Value) { if let (Some(o), Some(s)) = (d.as_object_mut(), set.as_object()) { for (k, v) in s { o.insert(k.clone(), v.clone()); } } }
fn say(text: &str) -> Value { step("say", json!({ "text": text })) }
/// (said to everyone, not as a reply)
fn tell(text: &str) -> Value { step("say", json!({ "text": text, "reply": false })) }
fn cmd(word: &str) -> Value { trig("command", json!({ "command": word })) }
fn cmd_for(word: &str, who: &str) -> Value { trig("command", json!({ "command": word, "who": who })) }
fn event(ev: &str) -> Value { trig("event", json!({ "event": ev })) }
fn list(name: &str, items: &[&str]) -> Value { json!([{ "name": name, "per": "each", "items": items }]) }

impl Stage {
    fn mute(self, what: &str) -> Value {
        match self {
            Stage::Obs => step("obsmute", json!({ "what": what })),
            Stage::Meld => step("meldmute", json!({ "what": what })),
            Stage::Slobs => step("slobsmute", json!({ "what": what })),
        }
    }
    fn scene(self) -> Value { step(match self { Stage::Obs => "obsscene", Stage::Meld => "meldscene", Stage::Slobs => "slobsscene" }, json!({})) }
    fn show(self, how: &str) -> Value {
        match self {
            Stage::Obs => step("obssource", json!({ "source": "", "show": how })),
            Stage::Meld => step("meldlayer", json!({ "what": how })),
            Stage::Slobs => step("slobssource", json!({ "show": how })),
        }
    }
}

/// The ones a reward or a command can start, and the command each has
fn command_of(id: &str) -> Option<(&'static str, &'static str)> {
    Some(match id {
        "sound" => ("!sound", "everyone"),
        "hydrate" => ("!hydrate", "everyone"),
        "posture" => ("!posture", "everyone"),
        "read" => ("!tts", "everyone"),
        "lights" => ("!lights", "everyone"),
        "mute" => ("!mute", "mods"),
        "petcam" => ("!petcam", "everyone"),
        _ => return None,
    })
}

/// Whether its card asks what starts it: a reward or a command
pub fn either_start(id: &str) -> bool { command_of(id).is_some() }

/// What starts it, changed to a reward or a command
pub fn set_start(a: &mut Value, how: &str) {
    let Some((word, who)) = a["quick"].as_str().and_then(command_of) else { return };
    let now = if a["trigger"]["type"] == "command" { "command" } else { "reward" };
    if how != now { a["trigger"] = if how == "command" { trig("command", json!({ "command": word, "who": who, "cooldown": 30 })) } else { event("reward") }; }
}

/// A quick switch's action, as it's made the first time it's turned on
pub fn quick_action(id: &str, on: Setup) -> Option<Value> {
    let from = |name: &str| flows::templates().into_iter().find(|t| t.0 == name).map(|t| t.1);
    let act = |name: &str, t: Value, steps: Vec<Value>| Some(json!({ "name": name, "on": true, "trigger": t, "steps": steps }));
    let with = |a: Option<Value>, lists: Value| a.map(|mut a| { a["lists"] = lists; a });
    let block = |left: &str, test: &str, right: &str| step("ifblock", json!({ "left": left, "test": test, "right": right }));
    let (no, end) = (|| step("else", json!({})), || step("endif", json!({})));
    let flash = |colour: &str| on.lights.then(|| step("lights", json!({ "what": "flash", "colour": colour, "for": 6 })));
    let mut a = match id {
        "follows" => from("Thank New Followers"),
        "raiders" => from("Welcome Raiders"),
        "reminder" => from("A Reminder Every 15 Minutes"),
        "subs" => from("Thank Subs"),
        "clip" => from("A !clip Command"),
        "firstchat" => from("Greet First-Time Chatters"),
        "8ball" => from("Magic 8-Ball (!8ball)"),
        "uptime" => from("Uptime (!uptime)"),
        "socials" => act("Socials", trig("command", json!({ "command": "!socials", "cooldown": 30 })), vec![say("Find me everywhere: add your links here in Edit.")]),
        "lurk" => act("Lurk", trig("command", json!({ "command": "!lurk", "cooldown": 30 })), vec![say("%user% is lurking. Thanks for being here!")]),
        "coin" => with(act("Coin Flip", cmd("!flip"), vec![say("The coin lands on... %side%!")]), list("side", &["heads", "tails"])),
        "dice" => act("Roll the Dice", cmd("!roll"), vec![step("randomnum", json!({ "min": 1, "max": 100 })), say("%user% rolled %number%.")]),
        "rate" => with(act("Rate Me", cmd("!rate"), vec![step("randomnum", json!({ "min": 0, "max": 100 })), say("%user%, you're %number%% %thing% today.")]),
            list("thing", &["goblin", "main character", "NPC", "sleep deprived", "cool", "gremlin", "potato", "final boss"])),
        "roulette" => act("Roulette", trig("command", json!({ "command": "!roulette", "usercooldown": 30 })), vec![
            step("randomnum", json!({ "min": 1, "max": 6 })),
            block("%number%", "is", "1"),
            say("Bang! %user% is out for a bit."),
            step("timeout", json!({ "seconds": 30, "reason": "Lost at !roulette" })),
            no(),
            say("Click. %user% lives another day."),
            end(),
        ]),
        "hug" => with(act("Hug Someone", cmd("!hug"), vec![
            block("%input0%", "notempty", ""), tell("%user% %hugs% %input0%."), no(), tell("%user% hugs the whole chat."), end(),
        ]), list("hugs", &["gives a big warm hug to", "bear hugs", "sneaks up and hugs", "wraps a blanket around", "sends a slightly awkward side hug to", "tackle hugs"])),
        "sound" => with(act("Random Sound", event("reward"), vec![step("sound", json!({ "file": "%sounds%" }))]), list("sounds", &[])),
        "rclip" => act("Random Clip", trig("command", json!({ "command": "!randomclip", "cooldown": 30 })), vec![step("randomclip", json!({})), say("%cliptitle%: %clip%")]),
        "hydrate" => act("Hydrate", event("reward"), vec![step("overlay", json!({ "text": "Drink some water! (from %user%)" })), step("sound", json!({}))]),
        "posture" => act("Posture Check", event("reward"), vec![step("overlay", json!({ "text": "Sit up straight! (from %user%)" })), step("sound", json!({}))]),
        "read" => act("Read My Message", event("reward"), vec![step("speak", json!({}))]),
        "lights" => act("Change the Lights", event("reward"), vec![step("lights", json!({ "what": "colour", "colour": "%rawInput%", "for": 0 }))]),
        "mute" => act("Mute Me", event("reward"), vec![on.stage.mute("mute"), step("wait", json!({ "seconds": 30 })), on.stage.mute("unmute")]),
        "petcam" => act("Show the Pet Cam", event("reward"), vec![on.stage.show("show"), step("wait", json!({ "seconds": 60 })), on.stage.show("hide")]),
        "vipday" => act("VIP for a Day", trig("event", json!({ "event": "reward", "from": "twitch" })), vec![step("role", json!({ "who": "%user%", "what": "vip", "hours": 24 })), say("%user% is a VIP for the day!")]),
        "raidparty" => {
            let mut s = vec![tell("RAID PARTY! Welcome in, everyone from %user%'s stream!"), step("emoterain", json!({}))];
            s.extend(flash("#a970ff"));
            // (Welcome Raiders does it already when it's on)
            if !on.raiders { s.push(step("shoutout", json!({ "who": "%user%" }))); }
            act("Raid Party", event("raid"), s)
        }
        "subhype" => { let mut s = vec![step("sound", json!({}))]; s.extend(flash("#ffd400")); act("Sub Hype", event("sub"), s) }
        "save" => {
            let mut s = vec![step("clip", json!({})), say("Saved: %clip%")];
            if on.stage == Stage::Obs { s.push(step("obsreplay", json!({}))); }
            act("Save That", cmd_for("!save", "mods"), s)
        }
        "live" => act("We're Live", event("online"), vec![step("discord", json!({ "webhook": "", "text": "I'm live! Come and say hi.", "card": true, "after": true }))]),
        "ads" => act("Ads Coming Up", event("adsoon"), vec![tell("Heads up: ads in about %minutes% min. Back right after!")]),
        "end" => act("Thanks for Watching", cmd_for("!end", "you"), vec![tell("That's it for today. Thanks for watching!"), step("credits", json!({}))]),
        "followage" => act("Followage", trig("command", json!({ "command": "!followage", "from": "twitch" })), vec![
            block("%input0%", "notempty", ""), step("userinfo", json!({ "who": "%input0%" })), no(), step("userinfo", json!({ "who": "%user%" })), end(),
            block("%followage%", "notempty", ""), say("%displayname% has followed for %followage%."), no(), say("%displayname% isn't following yet."), end(),
        ]),
        "count" => { let mut a = act("Count Something", cmd_for("!deaths", "mods"), vec![step("addvar", json!({})), tell("")]); if let Some(a) = a.as_mut() { count_set(a, "deaths"); } a }
        "so" => act("Shout Someone Out", cmd_for("!so", "mods"), vec![step("userinfo", json!({ "who": "%input0%" })), tell("Go and check out %displayname%: twitch.tv/%displayname%"), step("shoutout", json!({ "who": "%input0%" }))]),
        "brb" => act("Be Right Back", trig("command", json!({ "command": "!brb", "aliases": "!back", "who": "mods", "cooldown": 0, "usercooldown": 0 })), vec![
            block("%command%", "isnt", "!back"), on.stage.scene(), on.stage.mute("mute"), tell("Be right back!"),
            no(), on.stage.scene(), on.stage.mute("unmute"), tell("And we're back!"), end(),
        ]),
        "discord" => act("Discord Link", trig("command", json!({ "command": "!discord", "cooldown": 30 })), vec![say("")]),
        _ => None,
    }?;
    a["quick"] = json!(id);
    Some(a)
}

/// The ones there were templates for before Quick Setup: an action made from one counts as its switch's. Never
/// any other: an action of yours that only has the same name is left alone
const FROM_BEFORE: &[&str] = &["socials", "follows", "raiders", "lurk", "reminder", "subs", "clip", "firstchat", "8ball", "uptime"];

/// Where a quick switch's action is: the one marked for it, or one made from the same template before Quick
/// Setup was there (same name, same kind of start)
pub fn quick_find(list: &[Value], id: &str) -> Option<usize> {
    if let Some(i) = list.iter().position(|a| a["quick"].as_str() == Some(id)) { return Some(i); }
    if !FROM_BEFORE.contains(&id) { return None; }
    let made = quick_action(id, Setup::default())?;
    list.iter().position(|a| a["quick"].is_null() && a["name"] == made["name"] && a["trigger"]["type"] == made["trigger"]["type"])
}

/// What's being counted, as its command has it
fn count_word(a: &Value) -> String { a["trigger"]["command"].as_str().unwrap_or("").trim_start_matches('!').to_string() }

/// Count Something, for a word: its command, its counter and what it says
fn count_set(a: &mut Value, word: &str) {
    let w: String = word.trim().trim_start_matches('!').chars().filter(|c| c.is_alphanumeric() || *c == '_').collect::<String>().to_lowercase();
    a["trigger"]["command"] = json!(format!("!{w}"));
    let mut cap = w.chars();
    let shown = cap.next().map(|c| c.to_uppercase().collect::<String>() + cap.as_str()).unwrap_or_default();
    for s in a["steps"].as_array_mut().into_iter().flatten() {
        match s["type"].as_str() { Some("addvar") => s["name"] = json!(w), Some("say") => s["text"] = json!(format!("{shown} so far: %var:{w}%")), _ => {} }
    }
}

/// One of a card's blanks: where it goes (a step's number, -1 what starts it, or LIST / COUNT / REPLAY below), the
/// field there, how the card words it, whether it can't be left empty, and the other places the same answer goes
#[derive(Debug, Clone, PartialEq)]
pub struct Blank { pub node: i32, pub key: &'static str, pub label: String, pub note: String, pub must: bool, pub also: Vec<i32> }

/// (the action's first random list, one to a line; its sounds, picked as files; what's counted; the replay saved too)
pub const LIST: i32 = -2;
pub const COUNT: i32 = -3;
pub const REPLAY: i32 = -4;

/// Whether an action's list is one of sound files
pub fn has_files(a: &Value) -> bool { a["quick"] == "sound" && a["lists"][0].is_object() }

/// The blanks its card shows, for the action as it is now (one changed in the Full Editor shows only what's still there)
pub fn blanks(a: &Value) -> Vec<Blank> {
    let id = a["quick"].as_str().unwrap_or("");
    let steps: Vec<&str> = a["steps"].as_array().into_iter().flatten().map(|s| s["type"].as_str().unwrap_or("")).collect();
    // (the nth step of any of these kinds)
    let nth = |kinds: &[&str], n: usize| steps.iter().enumerate().filter(|(_, t)| kinds.contains(t)).nth(n).map(|(i, _)| i as i32);
    let mut out: Vec<Blank> = Vec::new();
    let mut add = |node: Option<i32>, key: &'static str, label: &str, note: &str, must: bool, also: Vec<i32>| {
        if let Some(node) = node { out.push(Blank { node, key, label: label.into(), note: note.into(), must, also }); }
    };
    let t = &a["trigger"];
    // what starts it
    if t["type"] == "event" && t["event"] == "reward" {
        add(Some(-1), "reward", "Reward", "Pick one of yours, or make a new one.", true, vec![]);
        if id != "vipday" {
            add(Some(-1), "alt", "Let Other Platforms Redeem It", "For YouTube and TikTok. Viewers there type a command and pay with the chatbot's points.", false, vec![]);
            if t["alt"] == true || t["alt"] == "true" {
                add(Some(-1), "altcommand", "Their Command", "", false, vec![]);
                add(Some(-1), "altcost", "Their Price", "In the chatbot's points.", false, vec![]);
            }
        }
    }
    if id == "count" { add(Some(COUNT), "", "What Are You Counting?", "One word, like deaths. Typing it with a ! adds one.", true, vec![]); }
    else if t["type"] == "command" { add(Some(-1), "command", "What They Type", if id == "brb" { "To come back, type !back." } else { "" }, true, vec![]); }
    if t["type"] == "command" { add(Some(-1), "who", "Who Can Use It", "", false, vec![]); }
    if t["type"] == "timer" { add(Some(-1), "minutes", "Every", "Minutes.", false, vec![]); }
    // what it does
    if has_files(a) { add(Some(LIST), "files", "Your Sounds", "One of these plays each time.", true, vec![]); }
    else if a["lists"][0].is_object() { add(Some(LIST), "", match id { "8ball" => "Answers", "rate" => "What They Could Be", "coin" => "Sides", _ => "Lines" }, "Put | between them. One is picked each time.", true, vec![]); }
    match id {
        "hydrate" | "posture" => {
            add(nth(&["overlay"], 0), "text", "On Stream", "%user% is whoever redeemed it.", true, vec![]);
            add(nth(&["overlay"], 0), "image", "Picture", "A web address, or where it is on this PC. You can leave it empty.", false, vec![]);
            add(nth(&["sound"], 0), "file", "Sound", "You can leave it empty.", false, vec![]);
        }
        "subhype" => add(nth(&["sound"], 0), "file", "Sound", "", true, vec![]),
        "read" => { add(nth(&["speak"], 0), "text", "What It Says", "%rawInput% is their message.", true, vec![]); add(nth(&["speak"], 0), "volume", "Volume", "0 to 100.", false, vec![]); }
        "lights" => add(nth(&["lights"], 0), "lights", "Lights", "Leave it empty for all of them. Link them first in Settings > Streaming > Suite > Lights (WIP).", false, vec![]),
        "mute" => {
            let k = &["obsmute", "meldmute", "slobsmute"];
            let key = if steps.contains(&"meldmute") { "track" } else { "source" };
            add(nth(k, 0), key, "Your Mic", "", true, nth(k, 1).into_iter().collect());
            add(nth(&["wait"], 0), "seconds", "For", "Seconds.", false, vec![]);
        }
        "petcam" => {
            let k = &["obssource", "meldlayer", "slobssource"];
            let key = if steps.contains(&"meldlayer") { "layer" } else { "source" };
            add(nth(k, 0), key, "What to Show", "", true, nth(k, 1).into_iter().collect());
            add(nth(k, 0), "scene", "In Scene", "Leave it empty for whichever scene is on.", false, nth(k, 1).into_iter().collect());
            add(nth(&["wait"], 0), "seconds", "For", "Seconds.", false, vec![]);
        }
        "vipday" => add(nth(&["role"], 0), "hours", "VIP For", "Hours. 24 is a day, 168 a week.", false, vec![]),
        "dice" => { add(nth(&["randomnum"], 0), "min", "From", "", false, vec![]); add(nth(&["randomnum"], 0), "max", "To", "", false, vec![]); }
        "roulette" => add(nth(&["timeout"], 0), "seconds", "Timed Out For", "Seconds. Twitch only.", false, vec![]),
        "save" => add(Some(REPLAY), "", "Save an OBS Replay Too", "Needs OBS's replay buffer running.", false, vec![]),
        "live" => {
            add(nth(&["discord"], 0), "webhook", "Discord Webhook", "In Discord, open the channel's settings, then Integrations > Webhooks > New Webhook. Click Copy Webhook URL and paste it here.", true, vec![]);
            add(nth(&["discord"], 0), "ping", "Ping", "Leave it empty for no one. Or type everyone, or a role's ID (right-click the role in Discord and choose Copy Role ID).", false, vec![]);
            add(nth(&["discord"], 0), "after", "Say When It's Over", "The post changes to say the stream has ended.", false, vec![]);
        }
        "end" => { add(nth(&["credits"], 0), "title", "Credits Title", "", false, vec![]); add(nth(&["credits"], 0), "seconds", "Credits For", "Seconds.", false, vec![]); }
        "brb" => {
            let (s, m) = (&["obsscene", "meldscene", "slobsscene"], &["obsmute", "meldmute", "slobsmute"]);
            add(nth(s, 0), "scene", "Your BRB Scene", "", true, vec![]);
            add(nth(s, 1), "scene", "Scene to Come Back To", "", true, vec![]);
            add(nth(m, 0), if steps.contains(&"meldmute") { "track" } else { "source" }, "Your Mic", "", true, nth(m, 1).into_iter().collect());
        }
        _ => {}
    }
    // what's said in chat (each of its lines)
    let label = |n: usize| match (id, n) {
        ("discord", _) => ("Message", "Paste your invite link in it."),
        ("socials", _) => ("Message", "Put your links in it."),
        ("roulette", 0) => ("If They Lose", ""), ("roulette", _) => ("If They Live", ""),
        ("hug", 0) => ("With a Name", ""), ("hug", _) => ("Without a Name", ""),
        ("brb", 0) => ("When You Leave", ""), ("brb", _) => ("When You're Back", ""),
        ("uptime", 0) | ("followage", 1) => ("If Not", ""), ("uptime", _) | ("followage", _) => ("Message", ""),
        _ => ("Message", ""),
    };
    for (n, i) in steps.iter().enumerate().filter(|(_, t)| **t == "say").map(|(i, _)| i as i32).enumerate() {
        let (l, note) = label(n);
        add(Some(i), "text", l, note, matches!(id, "discord"), vec![]);
    }
    add(nth(&["discord"], 0), "text", "Message", "", false, vec![]);
    out
}

/// A blank's answer now, as text
pub fn value(a: &Value, b: &Blank) -> String {
    let v = match b.node {
        LIST => return a["lists"][0]["items"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | "),
        COUNT => return count_word(a),
        REPLAY => return a["steps"].as_array().into_iter().flatten().any(|s| s["type"] == "obsreplay").to_string(),
        -1 => &a["trigger"][b.key],
        n => &a["steps"][n as usize][b.key],
    };
    v.as_str().map(String::from).unwrap_or_else(|| if v.is_null() { String::new() } else { v.to_string() })
}

/// One of the card's own (not a field of a step's) answered
pub fn set_own(a: &mut Value, node: i32, v: &str) {
    match node {
        LIST => a["lists"][0]["items"] = json!(v.split('|').map(str::trim).filter(|x| !x.is_empty()).collect::<Vec<_>>()),
        COUNT => count_set(a, v),
        REPLAY => if let Some(s) = a["steps"].as_array_mut() { s.retain(|x| x["type"] != "obsreplay"); if v == "true" { s.push(step("obsreplay", json!({}))); } },
        _ => {}
    }
}

/// The first blank still to fill in, by what the card calls it
pub fn missing(a: &Value) -> Option<String> {
    blanks(a).into_iter().filter(|b| b.must).find(|b| {
        let v = value(a, b);
        v.trim().trim_start_matches('!').is_empty() || (b.key == "webhook" && !v.trim().trim_end_matches('/').contains("/api/webhooks/"))
    }).map(|b| b.label)
}

/// Whether turning it on opens its card: something's still to fill in, or it's worth a look first
pub fn asks(a: &Value) -> bool { missing(a).is_some() || a["quick"] == "save" || a["quick"] == "count" }

/// What Try It pretends was typed (None: it can't be tried on yourself)
pub fn sample(id: &str) -> Option<&'static str> {
    match id { "vipday" => None, "read" => Some("Hello from OmniPulse!"), "lights" => Some("blue"), "8ball" => Some("Will I win?"), _ => Some("") }
}

/// The ones under a group's pill, or found by what's typed (in all of them)
pub fn shown(group: &str, find: &str) -> Vec<&'static Quick> {
    let f = find.trim().to_lowercase();
    if !f.is_empty() { return QUICK.iter().filter(|x| format!("{} {}", x.title, x.note).to_lowercase().contains(&f)).collect(); }
    QUICK.iter().filter(|x| if group == "top" { x.top } else { x.group == group }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Setup> {
        [Stage::Obs, Stage::Meld, Stage::Slobs].into_iter().flat_map(|stage| [Setup { stage, lights: true, raiders: false }, Setup { stage, lights: false, raiders: true }]).collect()
    }

    #[test]
    fn every_quick_action_is_whole_and_its_blanks_are_real() {
        for on in all() {
            for x in QUICK.iter().filter(|x| x.id != QUICK_SETTING) {
                let a = quick_action(x.id, on).unwrap_or_else(|| panic!("{}", x.id));
                assert_eq!(a["quick"], json!(x.id));
                assert!(flows::kind_of(flows::TRIGGERS, a["trigger"]["type"].as_str().unwrap()).is_some(), "{}", x.id);
                let open = |t: &str| a["steps"].as_array().unwrap().iter().filter(|s| s["type"] == t).count();
                assert_eq!(open("ifblock"), open("endif"), "{}", x.id);
                for s in a["steps"].as_array().unwrap() { assert!(flows::kind_of(flows::STEPS, s["type"].as_str().unwrap()).is_some(), "{} {}", x.id, s["type"]); }
                for b in blanks(&a) {
                    if b.node < -1 { continue; }
                    let (kinds, v) = if b.node < 0 { (flows::TRIGGERS, &a["trigger"]) } else { (flows::STEPS, &a["steps"][b.node as usize]) };
                    let k = flows::kind_of(kinds, v["type"].as_str().unwrap()).unwrap();
                    assert!(flows::shown(k, v).iter().any(|f| f.key == b.key), "{}: {} isn't one of {}'s", x.id, b.key, k.id);
                    for n in &b.also { assert_eq!(a["steps"][*n as usize]["type"], v["type"], "{}", x.id); }
                }
                assert!(GROUPS.iter().any(|g| g.0 == x.group), "{}", x.id);
            }
        }
    }

    #[test]
    fn only_what_it_cant_guess_is_asked_for() {
        let on = Setup::default();
        for id in ["coin", "dice", "rate", "roulette", "hug", "rclip", "8ball", "ads", "end", "uptime", "followage", "so", "raidparty", "follows"] { assert!(!asks(&quick_action(id, on).unwrap()), "{id}"); }
        for (id, want) in [("sound", "Reward"), ("subhype", "Sound"), ("live", "Discord Webhook"), ("brb", "Your BRB Scene"), ("petcam", "Reward"), ("discord", "Message")] { assert_eq!(missing(&quick_action(id, on).unwrap()).as_deref(), Some(want), "{id}"); }
        // (a command instead of a reward: then only the sounds)
        let mut s = quick_action("sound", on).unwrap();
        set_start(&mut s, "command");
        assert_eq!(missing(&s).as_deref(), Some("Your Sounds"));
        set_own(&mut s, LIST, "C:\\a.mp3 | C:\\b.mp3");
        assert_eq!((missing(&s), s["lists"][0]["items"].clone()), (None, json!(["C:\\a.mp3", "C:\\b.mp3"])));
        let mut d = quick_action("live", on).unwrap();
        d["steps"][0]["webhook"] = json!("https://discord.com/api/webhooks/");
        assert!(missing(&d).is_some());
        d["steps"][0]["webhook"] = json!("https://discord.com/api/webhooks/1/x");
        assert!(missing(&d).is_none());
    }

    #[test]
    fn an_action_of_yours_with_the_same_name_is_left_alone() {
        let mine = json!({ "name": "Hydrate", "on": true, "trigger": { "type": "event", "event": "reward", "reward": "Water" }, "steps": [] });
        assert_eq!(quick_find(&[mine], "hydrate"), None);
    }

    #[test]
    fn counting_a_word_changes_all_of_it() {
        let mut a = quick_action("count", Setup::default()).unwrap();
        set_own(&mut a, COUNT, "!Jump Scares");
        assert_eq!((a["trigger"]["command"].as_str(), a["steps"][0]["name"].as_str(), a["steps"][1]["text"].as_str()), (Some("!jumpscares"), Some("jumpscares"), Some("Jumpscares so far: %var:jumpscares%")));
        let mut s = quick_action("save", Setup::default()).unwrap();
        set_own(&mut s, REPLAY, "false");
        assert_eq!(value(&s, &blanks(&s).into_iter().find(|b| b.node == REPLAY).unwrap()), "false");
    }

    #[test]
    fn groups_and_search_find_them() {
        assert!(shown("top", "").len() >= 9 && shown("fun", "").len() == 8 && shown("rewards", "").len() == 7);
        assert_eq!(shown("top", "discord").iter().map(|x| x.id).collect::<Vec<_>>(), vec!["live", "discord"]);
    }
}
