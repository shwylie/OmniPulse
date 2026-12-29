// The chatbot's Simple view (Settings > Chatbot > Actions, Simple): the same actions as the Full Editor, shown
// plainly. Quick Setup's switches turn ready-made ones on and off; every other action reads as a sentence
// ("When someone raids, play Airhorn and shout them out"), or, when it won't fit one (an If, a Repeat, lots of
// steps), as a custom rule to open in the Full Editor. The command wizard builds new ones a step at a time.
// See docs/ease-of-use-pass.md and docs/mockups.

use serde_json::{json, Value};

use crate::flows;

/// Quick Setup's switches: (id, title, what it does). Their actions carry `"quick": id`
pub const QUICK: &[(&str, &str, &str)] = &[
    ("socials", "Socials Command", "!socials posts your links"),
    ("follows", "Thank New Followers", "Says thanks in chat"),
    ("raiders", "Welcome Raiders", "Welcomes a raid and shouts them out"),
    ("requests", "Song Requests", "!sr adds a song to the queue"),
    ("lurk", "Lurk Command", "!lurk thanks lurkers"),
    ("reminder", "Reminders", "Posts a tip every 15 minutes"),
    ("subs", "Thank Subs", "Says thanks when someone subscribes"),
    ("clip", "Clip Command", "!clip makes a clip and posts it"),
    ("firstchat", "Greet First-Time Chatters", "Welcomes someone's first message"),
];

/// Song Requests' switch isn't an action: it's the chatbot's own setting
pub const QUICK_SETTING: &str = "requests";

/// The template a quick switch makes, by its name in flows::templates() (None: made here)
fn quick_template(id: &str) -> Option<&'static str> {
    Some(match id {
        "follows" => "Thank New Followers",
        "raiders" => "Welcome Raiders",
        "reminder" => "A Reminder Every 15 Minutes",
        "subs" => "Thank Subs",
        "clip" => "A !clip Command",
        "firstchat" => "Greet First-Time Chatters",
        _ => return None,
    })
}

/// A quick switch's action, as it's made the first time it's turned on
pub fn quick_action(id: &str) -> Option<Value> {
    let mut a = match quick_template(id) {
        Some(name) => flows::templates().into_iter().find(|t| t.0 == name)?.1,
        None => {
            let (name, cmd, text) = match id {
                "socials" => ("Socials", "!socials", "Find me everywhere: add your links here in Edit Wording."),
                "lurk" => ("Lurk", "!lurk", "%user% is lurking. Thanks for being here!"),
                _ => return None,
            };
            let mut t = flows::defaults(flows::TRIGGERS, "command");
            t["command"] = json!(cmd);
            t["cooldown"] = json!(30);
            let mut s = flows::defaults(flows::STEPS, "say");
            s["text"] = json!(text);
            json!({ "name": name, "on": true, "trigger": t, "steps": [s] })
        }
    };
    a["quick"] = json!(id);
    Some(a)
}

/// Where a quick switch's action is: the one marked for it, or one made from the same template before Quick
/// Setup was there (same name, same kind of start)
pub fn quick_find(list: &[Value], id: &str) -> Option<usize> {
    if let Some(i) = list.iter().position(|a| a["quick"].as_str() == Some(id)) { return Some(i); }
    let made = quick_action(id)?;
    list.iter().position(|a| a["quick"].is_null() && a["name"] == made["name"] && a["trigger"]["type"] == made["trigger"]["type"])
}

/// One part of a rule's sentence: plain words (0), what starts it (1, clicked: its start), or a step (2, its number)
#[derive(Debug, Clone, PartialEq)]
pub struct Part { pub text: String, pub kind: i32, pub node: i32 }

fn plain(t: &str) -> Part { Part { text: t.to_string(), kind: 0, node: -1 } }

/// Steps that make a rule too much for one sentence
const BLOCKS: &[&str] = &["ifblock", "else", "endif", "if", "repeat", "endrepeat", "eachline", "endeachline", "randomblock", "endrandom", "stop", "run"];

/// The most steps a sentence takes
pub const MOST_STEPS: usize = 4;

/// Whether an action reads as one sentence
pub fn fits(a: &Value) -> bool {
    let steps = a["steps"].as_array().map(|l| l.as_slice()).unwrap_or(&[]);
    steps.len() <= MOST_STEPS && !steps.iter().any(|s| BLOCKS.contains(&s["type"].as_str().unwrap_or("")))
}

/// A message's words for a sentence: %user% as [Their Name], as the wizard's buttons call them
pub fn friendly(t: &str) -> String {
    let mut t = t.to_string();
    for (name, word) in WORDS { t = t.replace(word, &format!("[{name}]")); }
    t
}

fn cut(t: &str, n: usize) -> String {
    let t = t.trim();
    if t.chars().count() <= n { t.to_string() } else { format!("{}\u{2026}", t.chars().take(n).collect::<String>().trim_end()) }
}

fn lower_first(t: &str) -> String {
    let mut c = t.chars();
    match c.next() { Some(f) => f.to_lowercase().collect::<String>() + c.as_str(), None => String::new() }
}

fn label_of(list: &'static [flows::Kind], id: &str) -> String {
    flows::kind_of(list, id).map(|k| k.label.to_string()).unwrap_or_else(|| id.to_string())
}

/// What starts it, in words after "When" (true: it reads "Every ..." on its own, with no "When")
pub fn start_words(t: &Value) -> (String, bool) {
    let s = |k: &str| t[k].as_str().unwrap_or("").trim().to_string();
    let n = |k: &str, d: f64| t[k].as_f64().or_else(|| t[k].as_str().and_then(|x| x.parse().ok())).unwrap_or(d);
    let words = match t["type"].as_str().unwrap_or("") {
        "command" => {
            let who = match s("who").as_str() { "mods" => "a mod types", "you" => "you type", "subscribers" => "a sub types", "vips" => "a VIP types", _ => "someone types" };
            format!("{who} {}", if s("command").is_empty() { "a command".to_string() } else { s("command") })
        }
        "message" => format!("a message has \u{201c}{}\u{201d}", cut(&s("text"), 24)),
        "timer" => { let m = n("minutes", 15.0); return (format!("Every {} minute{}", m, if m == 1.0 { "" } else { "s" }), true); }
        "presence" => "each viewer is watching a while".into(),
        "clock" => "it's the set time".into(),
        "hotkey" => format!("you press {}", if s("keys").is_empty() { "a hotkey".to_string() } else { s("keys") }),
        "pad" => "you press a controller button".into(),
        "midi" => "a MIDI message comes in".into(),
        "voice" => "you say a voice command".into(),
        "manual" => "you run it".into(),
        "song" => if s("when") == "request" { "someone requests a song".into() } else { "a song starts".into() },
        "filter" => "a message breaks a rule".into(),
        "process" => format!("{} {}", if s("name").is_empty() { "a program".to_string() } else { s("name") }, if s("when") == "stop" { "closes" } else { "starts" }),
        "file" => "a file changes".into(),
        "web" => "its web address is called".into(),
        "obs" => "your streaming software changes".into(),
        "wavelink" => "Wave Link changes".into(),
        "event" => match s("event").as_str() {
            "follow" => "someone follows".into(),
            "sub" => "someone subscribes".into(),
            "resub" => "someone resubscribes".into(),
            "gift" => "someone gifts subs".into(),
            "bits" => "someone cheers bits".into(),
            "raid" => "someone raids".into(),
            "reward" => format!("someone redeems {}", if s("reward").is_empty() { "a reward".to_string() } else { s("reward") }),
            "firstmsg" => "someone chats for the first time".into(),
            "firstwords" => "a regular first chats".into(),
            "donation" | "charity" => "someone donates".into(),
            "online" => "you go live".into(),
            "offline" => "you go offline".into(),
            "hypetrain" => "a hype train starts".into(),
            _ => lower_first(&flows::summary(&json!({ "trigger": t })).split(" \u{b7}").next().unwrap_or("").trim_start_matches("On ").to_string()),
        },
        x => lower_first(&label_of(flows::TRIGGERS, x)),
    };
    (words, false)
}

/// A step, in words: all of what it does, with its own names and numbers ("turn the Destiny group off",
/// not "turn a group on or off"): a vaguer line saves no room and says less
pub fn step_words(st: &Value) -> String {
    let ty = st["type"].as_str().unwrap_or("");
    let s = |k: &str| st[k].as_str().map(|x| x.trim().to_string()).or_else(|| st[k].as_f64().map(num)).unwrap_or_default();
    // (a pick's choice, in its own words, small)
    let o = |k: &str| -> String {
        let v = s(k);
        flows::kind_of(flows::STEPS, ty).and_then(|kd| kd.fields.iter().find(|f| f.key == k)).and_then(|f| f.options.iter().find(|x| x.0 == v)).map(|x| x.1.to_lowercase()).unwrap_or(v)
    };
    // (a name, or what to say when there's none)
    let nm = |k: &str, none: &str| if s(k).is_empty() { none.to_string() } else { cut(&friendly(&s(k)), 26) };
    let q = |k: &str, n: usize| format!("\u{201c}{}\u{201d}", cut(&friendly(&s(k)), n));
    let who = |k: &str| match s(k).as_str() { "" | "%user%" => "them".to_string(), "%input0%" => "who they named".to_string(), x => cut(&friendly(x), 22) };
    let secs = |k: &str| { let n = s(k); if n == "1" { "1 second".to_string() } else { format!("{n} seconds") } };
    let show = |k: &str| match s(k).as_str() { "hide" => "hide", "toggle" => "show or hide", _ => "show" };
    let mute = |k: &str| match s(k).as_str() { "unmute" => "unmute", "toggle" => "mute or unmute", _ => "mute" };
    let start = |k: &str| match s(k).as_str() { "stop" => "stop", "toggle" => "start or stop", _ => "start" };
    let onoff = |k: &str| match s(k).as_str() { "off" => "off", "toggle" => "on or off", _ => "on" };
    let pts = |k: &str| if s(k).is_empty() { "points".to_string() } else { s(k) };
    match ty {
        "say" => format!("send {}", q("text", 40)),
        "announce" => format!("announce {}", q("text", 36)),
        "random" => {
            let n = s("lines").lines().filter(|l| !l.trim().is_empty()).count();
            if n > 1 { format!("send one of {n} messages") } else { "send a random message".into() }
        }
        "sound" => {
            let f = s("file");
            let name = std::path::Path::new(&f).file_stem().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
            if name.is_empty() { "play a sound".into() } else { format!("play {}", cut(&name, 26)) }
        }
        "ifblock" | "if" => {
            let test = o("test");
            let tail = if s("test") == "empty" || s("test") == "notempty" { String::new() } else { format!(" {}", nm("right", "nothing")) };
            format!("{} {} {test}{tail}", if ty == "if" { "only go on if" } else { "if" }, nm("left", "it"))
        }
        "else" => "otherwise".into(),
        "endif" => "end the if".into(),
        "repeat" => format!("repeat {} times", s("times")),
        "endrepeat" => "end the repeat".into(),
        "eachline" => format!("for each line in {}", nm("file", "a file")),
        "endeachline" => "end each line".into(),
        "randomblock" => "pick one at random".into(),
        "endrandom" => "end the pick".into(),
        "stop" => "stop here".into(),
        "math" => format!("work out {} into {}", nm("expr", "a sum"), nm("into", "a variable")),
        "randomnum" => format!("pick a number from {} to {}", s("min"), s("max")),
        "text" => format!("change {} ({})", nm("value", "the text"), o("do")),
        "userinfo" => format!("look up {}", who("who")),
        "speak" => if s("text").is_empty() { "read it out loud".into() } else { format!("say {} out loud", q("text", 30)) },
        "overlay" => format!("show {} on stream {} for {}", if s("text").is_empty() { "a picture".to_string() } else { q("text", 26) }, o("place"), secs("seconds")),
        "wait" => format!("wait {}", secs("seconds")),
        "setvar" => format!("set {} to {}", nm("name", "a variable"), nm("value", "nothing")),
        "addvar" => format!("add {} to {}", s("amount"), nm("name", "a variable")),
        "request" => format!("request {}", nm("query", "a song")),
        "wrongsong" => "take back their last request".into(),
        "nowplaying" => "say what's playing".into(),
        "skip" => "skip the song".into(),
        "playpause" => "play or pause the music".into(),
        "alert" => if s("alert").is_empty() { "show an alert".into() } else { format!("show the {} alert", o("alert")) },
        "timeout" => format!("time them out for {}", secs("seconds")),
        "shoutout" => if who("who") == "them" { "shout them out".into() } else { format!("shout out {}", who("who")) },
        "delete" => "delete the message".into(),
        "marker" => if s("text").is_empty() { "add a stream marker".into() } else { format!("add the stream marker {}", q("text", 26)) },
        "randomclip" => format!("pick a random clip of {}", who("who")),
        "clip" => "make a clip".into(),
        "title" => format!("set the stream title to {}", q("text", 30)),
        "game" => format!("set the category to {}", nm("text", "what they named")),
        "poll" => format!("start the poll {} for {}", q("title", 26), secs("seconds")),
        "pollend" => "end the poll".into(),
        "predict" => format!("start the prediction {} for {}", q("title", 26), secs("seconds")),
        "predictend" => match s("what").as_str() { "lock" => "lock the prediction".into(), "cancel" => "cancel the prediction".into(), _ => format!("settle the prediction: {} wins", nm("winner", "the outcome")) },
        "reward" => {
            let r = format!("the {} reward", nm("title", "a"));
            match s("what").as_str() {
                "disable" => format!("switch {r} off"), "pause" => format!("pause {r}"), "unpause" => format!("unpause {r}"),
                "cost" => format!("make {r} cost {}", s("cost")), "create" => format!("make {r}"), _ => format!("switch {r} on"),
            }
        }
        "ad" => format!("run a {}-second ad", s("seconds")),
        "chatgames" => match s("what").as_str() { "stop" => "stop the Chat Games break".into(), "toggle" => "start or stop a Chat Games break".into(), _ => "start a Chat Games break".into() },
        "raid" => if s("what") == "cancel" { "cancel the raid".into() } else { format!("raid {}", who("who")) },
        "chatmode" => format!("turn {} {}", o("mode"), if st["on"].as_bool() == Some(false) { "off" } else { "on" }),
        "ban" => format!("{} {}", if s("what") == "unban" { "unban" } else { "ban" }, who("who")),
        "role" => { let w = who("who"); match s("what").as_str() {
            "unvip" => format!("take VIP from {w}"), "mod" => format!("make {w} a moderator"), "unmod" => format!("take moderator from {w}"), _ => format!("make {w} a VIP"),
        } }
        "discord" => format!("send {} to Discord", q("text", 30)),
        "obsmedia" => format!("{} {}", o("what"), nm("source", "the media")),
        "obsbrowser" => format!("point {} at {}", nm("source", "a browser source"), nm("url", "an address")),
        "obsreplay" | "slobsreplay" => "save the replay".into(),
        "obsshot" => format!("take a screenshot of {}", nm("source", "the stream")),
        "obsraw" => format!("send OBS {}", nm("request", "a request")),
        "obsscene" | "slobsscene" => if s("scene").is_empty() { "change the scene".into() } else { format!("switch to {}", cut(&s("scene"), 26)) },
        "obslayout" => if s("layout").is_empty() { "apply an OBS layout".into() } else { format!("apply the OBS layout {}", cut(&s("layout"), 26)) },
        "meldscene" => if s("scene").is_empty() { "change the Meld scene".into() } else { format!("switch Meld to {}", cut(&s("scene"), 26)) },
        "obssource" | "slobssource" => {
            let t = format!("{} {}", show("show"), nm("source", "a source"));
            if s("for").is_empty() || s("for") == "0" { t } else { format!("{t} for {}", secs("for")) }
        }
        "obstext" => format!("set {} to {}", nm("source", "a text source"), q("text", 26)),
        "obsmute" | "slobsmute" => format!("{} {}", mute("what"), nm("source", "a source")),
        "meldmute" => format!("{} {}", mute("what"), nm("track", "a track")),
        "obsfilter" => format!("turn the {} filter on {} {}", nm("filter", "a"), nm("source", "a source"), onoff("what")),
        "obsrecord" | "slobsrecord" | "meldrecord" => format!("{} recording", start("what")),
        "obsstream" | "slobsstream" | "meldstream" => format!("{} streaming", start("what")),
        "aitum" => format!("{}: {}", o("app").replace("aitum", "Aitum"), o("what")),
        "aitumsource" => format!("{} {} in Aitum Vertical", show("show"), nm("source", "a source")),
        "meldlayer" => format!("{} the {} layer", show("what"), nm("layer", "a")),
        "meldeffect" => format!("turn the {} effect {}", nm("effect", "an"), onoff("what")),
        "meldclip" => format!("record a {}-second Meld clip", s("seconds")),
        "meldshot" => "take a Meld screenshot".into(),
        "meldwidget" => format!("send Meld widgets {}", o("event")),
        "wlchannel" | "wlmix" => {
            let c = if ty == "wlmix" { nm("mix", "a mix") } else { nm("channel", "a channel") };
            if s("what") == "volume" { format!("set {c} to {}%", s("value")) } else { format!("{} {c}", mute("what")) }
        }
        "wleffect" => format!("turn {} on {} {}", nm("effect", "an effect"), nm("channel", "a channel"), onoff("what")),
        "wlinput" => { let i = nm("input", "the microphone"); match s("what").as_str() {
            "gain" => format!("set {i}'s gain to {}", s("value")), "balance" => format!("set the mic / PC balance to {}", s("value")),
            "gainlock" => format!("lock {i}'s gain"), "gainunlock" => format!("unlock {i}'s gain"), _ => format!("{} {i}", mute("what")),
        } }
        "wloutput" => { let i = nm("output", "an output"); match s("what").as_str() {
            "main" => format!("listen through {i}"), "volume" => format!("set {i}'s volume to {}", s("value")), _ => format!("{} {i}", mute("what")),
        } }
        "wlmonitor" => if s("what") == "toggle" { "switch the mix you hear".into() } else { format!("hear {}", nm("mix", "a mix")) },
        "wladdapp" => format!("add the app you're in to {}", nm("channel", "a channel")),
        "wlsound" => format!("play {} from the soundboard", nm("sound", "a sound")),
        "wlinfo" => format!("read {}", nm("channel", "a channel")),
        "wlraw" => format!("send Wave Link {}", nm("method", "a request")),
        "midiout" => format!("send MIDI {} {}", o("kind"), s("number")),
        "queue" => format!("{} ({} queue)", o("what"), nm("queue", "a")),
        "queuestate" => format!("check the {} queue", nm("queue", "a")),
        "vtshotkey" => format!("press {} in VTube Studio", nm("hotkey", "a hotkey")),
        "vtsexpression" => format!("turn the {} expression {}", nm("expression", "an"), onoff("what")),
        "vtsmodel" => format!("load the {} model", nm("model", "a")),
        "vtsraw" => format!("send VTube Studio {}", nm("request", "a request")),
        "quoteadd" => if s("text").is_empty() { "add the quote they typed".into() } else { format!("add the quote {}", q("text", 30)) },
        "quote" => if s("number").is_empty() { "read a random quote".into() } else { format!("read quote {}", nm("number", "")) },
        "points" => {
            let n = s("amount");
            match n.strip_prefix('-') { Some(m) => format!("take {m} {} from {}", pts("currency"), who("who")), None => format!("give {} {n} {}", who("who"), pts("currency")) }
        }
        "pointsgive" => format!("move {} {} from {} to {}", nm("amount", "some"), pts("currency"), who("from"), who("to")),
        "pointscheck" => format!("check {}'s {}", who("who"), pts("currency")).replace("them's", "their"),
        "gamble" => format!("gamble {} points ({}% to win)", nm("bet", "their"), s("chance")),
        "slots" => format!("spin the slots for {} points", nm("bet", "their")),
        "duel" => format!("start a duel with {} for {} points", who("who"), nm("bet", "their")),
        "heist" => format!("start or join a heist for {} points", nm("bet", "their")),
        "trivia" => format!("ask a trivia question for {} points", s("prize")),
        "strike" => format!("give {} a strike", who("who")),
        "readfile" => format!("read {} into {}", nm("file", "a file"), nm("into", "a variable")),
        "writefile" => if s("how") == "append" { format!("add a line to {}", nm("file", "a file")) } else { format!("write over {}", nm("file", "a file")) },
        "credits" => "roll the credits".into(),
        "permit" => format!("let {} post one link for {}", who("who"), secs("seconds")),
        "vqueue" => match s("do").as_str() {
            "leave" => "take them out of the viewer queue".into(),
            "next" => { let n = s("count"); if n.is_empty() || n == "1" { "take the next one from the viewer queue".into() } else { format!("take the next {n} from the viewer queue") } }
            "remove" => format!("take {} out of the viewer queue", who("who")),
            "list" => "read out the viewer queue".into(),
            "clear" => "empty the viewer queue".into(),
            "open" => "open the viewer queue".into(),
            "close" => "close the viewer queue".into(),
            _ => "add them to the viewer queue".into(),
        },
        "giveenter" => "enter them in the giveaway".into(),
        "givepick" => "pick a giveaway winner".into(),
        "fetch" => format!("fetch {}", nm("url", "a web address")),
        "lights" => match s("what").as_str() {
            "on" => "turn the lights on".into(), "off" => "turn the lights off".into(),
            "flash" | "pulse" | "strobe" => format!("{} the lights", s("what")),
            _ => if s("colour").is_empty() { "set the lights".into() } else { format!("set the lights to {}", s("colour")) },
        },
        "run" => format!("run the {} action", nm("action", "another")),
        "spin" => "spin the wheel".into(),
        "hypeadd" => format!("add {} hype", s("amount")),
        "tune" => "start Name That Tune".into(),
        "emoterain" => "make it rain emotes".into(),
        "groupstate" => {
            let g = if s("group").is_empty() { "a group".to_string() } else { format!("the {} group", cut(&s("group"), 26)) };
            match s("what").as_str() { "off" => format!("turn {g} off"), "toggle" => format!("switch {g} on or off"), _ => format!("turn {g} on") }
        }
        "keys" => format!("press {}", nm("keys", "keys")),
        "open" => format!("open {}", nm("target", "a file or web address")),
        "note" => format!("note: {}", q("text", 30)),
        "status" => format!("show {} in OmniPulse", q("text", 30)),
        x => lower_first(label_of(flows::STEPS, x).strip_prefix("OBS: ").unwrap_or(&label_of(flows::STEPS, x))),
    }
}

/// A number as it's written: no ".0" on a whole one
fn num(x: f64) -> String { if x.fract() == 0.0 { format!("{}", x as i64) } else { x.to_string() } }

/// An action as a sentence: "When <start>, <step>, <step> and <step>"
pub fn sentence(a: &Value) -> Vec<Part> {
    let (start, every) = start_words(&a["trigger"]);
    let mut out = Vec::new();
    if every { out.push(Part { text: start, kind: 1, node: -1 }); } else { out.push(plain("When")); out.push(Part { text: start, kind: 1, node: -1 }); }
    let steps = a["steps"].as_array().map(|l| l.as_slice()).unwrap_or(&[]);
    if steps.is_empty() { out.push(plain(", do nothing yet")); return out; }
    for (i, st) in steps.iter().enumerate() {
        out.push(plain(if i == 0 { "," } else if i + 1 == steps.len() { "and" } else { "," }));
        out.push(Part { text: step_words(st), kind: 2, node: i as i32 });
    }
    out
}

/// The sentence in plain text (its words joined), for the tests
#[cfg(test)]
pub fn sentence_text(a: &Value) -> String {
    let mut t = String::new();
    for p in sentence(a) {
        if !(t.is_empty() || p.text.starts_with(',')) { t.push(' '); }
        t.push_str(&p.text);
    }
    t
}

/// One of the Simple view's rules: which action (its place in the list), its name, on or off, its sentence (or
/// none: a custom rule), and a line about it
pub struct Rule { pub at: usize, pub name: String, pub on: bool, pub parts: Vec<Part>, pub custom: bool, pub group: String }

/// The Simple view's rules: every action but Quick Setup's and the one the wizard's making, by category
/// (the Full Editor's groups, A to Z, those in none last) and by name in each
pub fn rules(list: &[Value], drafting: Option<usize>) -> Vec<Rule> {
    let quick: Vec<usize> = QUICK.iter().filter_map(|q| quick_find(list, q.0)).collect();
    let mut out: Vec<Rule> = list.iter().enumerate().filter(|(i, _)| !quick.contains(i) && Some(*i) != drafting).map(|(i, a)| {
        let custom = !fits(a);
        Rule { at: i, name: a["name"].as_str().unwrap_or("").to_string(), on: a["on"].as_bool() != Some(false), parts: if custom { Vec::new() } else { sentence(a) }, custom, group: a["group"].as_str().unwrap_or("").trim().to_string() }
    }).collect();
    out.sort_by_key(|r| (r.group.is_empty(), r.group.to_lowercase(), r.name.to_lowercase()));
    out
}

/// The wizard's first step: what can start a rule (id, title, what it is, icon name, the trigger made)
pub const STARTS: &[(&str, &str, &str, &str)] = &[
    ("command", "A Chat Command", "Like !hug or !dice", "chat"),
    ("event", "A Follow, Sub or Raid", "Thank your supporters", "heart-out"),
    ("reward", "Channel Points", "A reward is redeemed", "star-out"),
    ("message", "A Word in Chat", "Someone says \u{201c}gg\u{201d}", "search"),
    ("timer", "A Timer", "Every few minutes", "repeat"),
    ("hotkey", "A Hotkey", "A keyboard shortcut", "key"),
    ("request", "A Song Request", "Someone asks for a song", "queue"),
    ("manual", "A Stream Deck Button", "Or any button that runs it", "actions"),
];

/// A start picked: its trigger
pub fn start_trigger(id: &str) -> Value {
    let (kind, set) = match id {
        "event" => ("event", json!({ "event": "follow", "from": "any" })),
        "reward" => ("event", json!({ "event": "reward", "from": "any" })),
        "request" => ("song", json!({ "when": "request" })),
        "command" => ("command", json!({ "command": "!hug", "cooldown": 30 })),
        "message" => ("message", json!({ "text": "gg" })),
        x => (x, json!({})),
    };
    let mut t = flows::defaults(flows::TRIGGERS, kind);
    if let (Some(o), Some(s)) = (t.as_object_mut(), set.as_object()) { for (k, v) in s { o.insert(k.clone(), v.clone()); } }
    t
}

/// Which start a trigger is (for its tile shown picked), or "" for one only the More list has
pub fn start_of(t: &Value) -> &'static str {
    match (t["type"].as_str().unwrap_or(""), t["event"].as_str().unwrap_or(""), t["when"].as_str().unwrap_or("")) {
        ("event", "reward", _) => "reward",
        ("event", _, _) => "event",
        ("song", _, "request") => "request",
        (x, _, _) => STARTS.iter().find(|s| s.0 == x).map(|s| s.0).unwrap_or(""),
    }
}

/// The wizard's second step: what a rule can do (step kind, title, icon name)
pub const DOS: &[(&str, &str, &str)] = &[
    ("say", "Send a Message", "send"),
    ("random", "Send One of These", "dice"),
    ("sound", "Play a Sound", "volume"),
    ("alert", "Show an Alert", "bell"),
    ("shoutout", "Shout Them Out", "broadcast"),
    ("clip", "Make a Clip", "copy"),
    ("obsscene", "Change a Scene", "panes"),
    ("speak", "Read It Out Loud", "lyrics"),
    ("lights", "Set the Lights (WIP)", "bulb"),
];

/// A step added from the wizard: its defaults, with words to start from
pub fn do_step(id: &str) -> Value {
    let mut s = flows::defaults(flows::STEPS, id);
    match id {
        "say" if s["text"].as_str().unwrap_or("").is_empty() => s["text"] = json!("Thanks, %user%!"),
        "shoutout" if s["who"].as_str().unwrap_or("").is_empty() => s["who"] = json!("%user%"),
        _ => {}
    }
    s
}

/// The wizard's words to add to a message: (button, what it adds)
pub const WORDS: &[(&str, &str)] = &[("Their Name", "%user%"), ("Who They Named", "%input0%"), ("What They Typed", "%rawInput%")];

/// Steps whose message takes those words
pub fn takes_words(id: &str) -> Option<&'static str> {
    match id { "say" | "announce" | "speak" => Some("text"), "random" => Some("lines"), _ => None }
}

/// One line of Try It Out's pretend chat: who (empty: what happens, not a message), and what
#[derive(Debug, Clone, PartialEq)]
pub struct Line { pub who: String, pub text: String }

const VIEWER: &str = "pixelfox";
const NAMED: &str = "moonbean";

/// A message's words filled in as they'd be for the pretend viewer
pub fn filled(text: &str, typed: &str) -> String {
    text.replace("%user%", VIEWER).replace("%input0%", &format!("@{NAMED}")).replace("%rawInput%", typed)
        .replace("%amount%", "5").replace("%song%", "Midnight City").replace("%currency%", "USD").replace("%clip%", "clips.twitch.tv/...")
}

/// Try It Out: how the rule plays, with a pretend viewer. Nothing is sent
pub fn preview(a: &Value) -> Vec<Line> {
    let t = &a["trigger"];
    let steps = a["steps"].as_array().map(|l| l.as_slice()).unwrap_or(&[]);
    let names = steps.iter().any(|s| s.to_string().contains("%input0%") || s.to_string().contains("%rawInput%"));
    let ev = |x: &str| Line { who: String::new(), text: x.to_string() };
    let mut typed = String::new();
    let mut out = vec![match t["type"].as_str().unwrap_or("") {
        "command" => {
            let cmd = t["command"].as_str().unwrap_or("!command");
            if names { typed = format!("@{NAMED}"); }
            Line { who: VIEWER.into(), text: if names { format!("{cmd} @{NAMED}") } else { cmd.to_string() } }
        }
        "message" => { let w = t["text"].as_str().unwrap_or(""); typed = format!("that was {w}"); Line { who: VIEWER.into(), text: typed.clone() } }
        "timer" => ev(&format!("{} pass", start_words(t).0.trim_start_matches("Every ").to_string())),
        _ => { let (w, _) = start_words(t); ev(&format!("When {}", w.replace("someone", VIEWER))) }
    }];
    for st in steps {
        let s = |k: &str| st[k].as_str().unwrap_or("").to_string();
        out.push(match st["type"].as_str().unwrap_or("") {
            "say" | "announce" => Line { who: "OmniPulse".into(), text: filled(&s("text"), &typed) },
            "random" => Line { who: "OmniPulse".into(), text: filled(s("lines").lines().find(|l| !l.trim().is_empty()).unwrap_or("(one of your messages)"), &typed) },
            "speak" => ev(&format!("Reads out: {}", filled(&s("text"), &typed))),
            _ => ev(&format!("Then it'll {}", step_words(st).replace("them", VIEWER))),
        });
    }
    out
}

#[cfg(test)]
mod tests_sorted {
    use super::*;

    #[test]
    fn rules_come_by_category_then_name() {
        let a = |name: &str, group: &str| json!({ "name": name, "group": group, "on": true, "trigger": { "type": "command", "command": "!x" }, "steps": [] });
        let list = vec![a("Zebra", ""), a("Dice", "Games"), a("Ban Words", "Moderation"), a("Apple", ""), a("Coin", "games")];
        let got: Vec<(String, String)> = rules(&list, None).into_iter().map(|r| (r.group, r.name)).collect();
        let want: Vec<(String, String)> = [("Games", "Dice"), ("games", "Coin"), ("Moderation", "Ban Words"), ("", "Apple"), ("", "Zebra")].iter().map(|(g, n)| (g.to_string(), n.to_string())).collect();
        // (Games and games: the same category, A to Z by name in it)
        let mut want = want; want.swap(0, 1);
        assert_eq!(got, want);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_switches_make_and_find_their_actions() {
        for (id, _, _) in QUICK.iter().filter(|q| q.0 != QUICK_SETTING) {
            let a = quick_action(id).unwrap_or_else(|| panic!("{id}"));
            assert_eq!(a["quick"], json!(id));
            assert_eq!(quick_find(&[json!({ "name": "x" }), a], id), Some(1));
        }
        // (made from the template before Quick Setup: found by its name)
        let old = flows::templates().into_iter().find(|t| t.0 == "Thank New Followers").unwrap().1;
        assert_eq!(quick_find(&[old], "follows"), Some(0));
        assert_eq!(quick_find(&[], "follows"), None);
    }

    #[test]
    fn rules_read_as_sentences() {
        let a = json!({ "name": "Raid", "trigger": { "type": "event", "event": "raid" }, "steps": [
            { "type": "sound", "file": "C:\\Sounds\\Airhorn.mp3" }, { "type": "shoutout", "who": "%user%" } ] });
        assert_eq!(step_words(&json!({ "type": "groupstate", "group": "Destiny", "what": "off" })), "turn the Destiny group off");
        assert_eq!(step_words(&json!({ "type": "obsfilter", "source": "Cam", "filter": "Blur", "what": "on" })), "turn the Blur filter on Cam on");
        assert_eq!(step_words(&json!({ "type": "wait", "seconds": 5 })), "wait 5 seconds");
        assert_eq!(sentence_text(&a), "When someone raids, play Airhorn and shout them out");
        let c = json!({ "trigger": { "type": "command", "command": "!discord", "who": "mods" }, "steps": [{ "type": "say", "text": "Join us" }] });
        assert_eq!(sentence_text(&c), "When a mod types !discord, send \u{201c}Join us\u{201d}");
        let t = json!({ "trigger": { "type": "timer", "minutes": 15 }, "steps": [{ "type": "say", "text": "Hydrate" }, { "type": "clip" }, { "type": "alert" }] });
        assert_eq!(sentence_text(&t), "Every 15 minutes, send \u{201c}Hydrate\u{201d}, make a clip and show an alert");
        let w = json!({ "trigger": { "type": "command", "command": "!hug" }, "steps": [{ "type": "say", "text": "%user% hugs %input0%" }] });
        assert_eq!(sentence_text(&w), "When someone types !hug, send \u{201c}[Their Name] hugs [Who They Named]\u{201d}");
    }

    #[test]
    fn big_or_branching_rules_are_custom() {
        let st = |t: &str| json!({ "type": t });
        assert!(fits(&json!({ "steps": [st("say"), st("clip")] })));
        assert!(!fits(&json!({ "steps": [st("ifblock"), st("say"), st("endif")] })));
        assert!(!fits(&json!({ "steps": [st("say"), st("say"), st("say"), st("say"), st("say")] })));
        let list = vec![quick_action("lurk").unwrap(), json!({ "name": "Big", "trigger": { "type": "manual" }, "steps": [st("repeat"), st("endrepeat")] }), json!({ "name": "Hi", "trigger": { "type": "manual" }, "steps": [] })];
        let r = rules(&list, Some(2));
        assert_eq!(r.len(), 1);
        assert!(r[0].custom && r[0].at == 1);
    }

    #[test]
    fn every_start_and_do_is_a_real_kind() {
        for (id, ..) in STARTS { let t = start_trigger(id); assert!(flows::kind_of(flows::TRIGGERS, t["type"].as_str().unwrap()).is_some(), "{id}"); assert_eq!(start_of(&t), *id); }
        for (id, ..) in DOS { assert!(flows::kind_of(flows::STEPS, id).is_some(), "{id}"); }
    }

    #[test]
    fn try_it_out_fills_in_a_pretend_viewer() {
        let a = json!({ "trigger": { "type": "command", "command": "!hug" }, "steps": [{ "type": "say", "text": "%user% hugs %input0%!" }, { "type": "sound", "file": "chime.wav" }] });
        let p = preview(&a);
        assert_eq!(p[0], Line { who: "pixelfox".into(), text: "!hug @moonbean".into() });
        assert_eq!(p[1].text, "pixelfox hugs @moonbean!");
        assert_eq!(p[2], Line { who: String::new(), text: "Then it'll play chime".into() });
    }
}
