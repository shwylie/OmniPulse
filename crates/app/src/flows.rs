// The chatbot's actions, as Settings' Actions page edits them (Streamer.bot's and Mix It Up's way): what
// starts one (its trigger), the steps it takes in order, and what each asks for. Each action is kept as JSON
// with the plugin's settings, { name, on, trigger: { type, ...its fields }, steps: [{ type, ...its fields }] },
// and run by the plugin (plugins/chatbot/main.js), which reads the same names.

use serde_json::{json, Map, Value};

/// One thing a trigger or a step asks for: its key in the JSON, its label, what kind of field it is
/// ("text", "number", "select", "toggle"), its choices (value, label) for a select, its default, a note
pub struct Field {
    pub key: &'static str,
    pub label: &'static str,
    pub kind: &'static str,
    pub options: &'static [(&'static str, &'static str)],
    pub default: &'static str,
    pub note: &'static str,
}

/// A kind of trigger or step: its id (the JSON's type), its label, its fields, and a note (for a trigger,
/// the variables it gives its steps)
pub struct Kind {
    pub id: &'static str,
    pub label: &'static str,
    pub fields: &'static [Field],
    pub note: &'static str,
}

const fn f(key: &'static str, label: &'static str, kind: &'static str, default: &'static str, note: &'static str) -> Field {
    Field { key, label, kind, options: &[], default, note }
}
const fn pick(key: &'static str, label: &'static str, options: &'static [(&'static str, &'static str)], default: &'static str, note: &'static str) -> Field {
    Field { key, label, kind: "select", options, default, note }
}

const VQ_DO: &[(&str, &str)] = &[("join", "Join (the Viewer)"), ("leave", "Leave (the Viewer)"), ("next", "Take the Next"), ("remove", "Remove a Viewer"), ("list", "Just Read It"), ("clear", "Empty It"), ("open", "Open It"), ("close", "Close It")];
const FROM: &[(&str, &str)] = &[("any", "Any Platform"), ("twitch", "Twitch"), ("kick", "Kick"), ("youtube", "YouTube"), ("tiktok", "TikTok")];
/// (where a channel change goes: where the action came from, or a platform, or both)
const WHERE: &[(&str, &str)] = &[("here", "Where It Came From"), ("twitch", "Twitch"), ("kick", "Kick"), ("both", "Twitch and Kick")];
const GROUP_DO: &[(&str, &str)] = &[("on", "Turn On"), ("off", "Turn Off"), ("toggle", "Switch")];
const WHO: &[(&str, &str)] = &[("everyone", "Everyone"), ("subscribers", "Subscribers"), ("vips", "VIPs"), ("mods", "Moderators"), ("you", "Only You")];
const EVENTS: &[(&str, &str)] = &[
    ("follow", "A Follow"), ("sub", "A New Sub"), ("resub", "A Resub"), ("gift", "Gifted Subs"), ("bits", "Bits"),
    ("raid", "A Raid"), ("hypetrain", "A Hype Train"), ("poll", "A Poll"), ("reward", "A Channel Points Reward"),
    ("firstmsg", "A Viewer's First Message"), ("firstwords", "A Viewer's First Words This Stream"),
    ("prediction", "A Prediction Starting"), ("predictionend", "A Prediction Ending"), ("pollend", "A Poll Ending"),
    ("hypetrainend", "A Hype Train Ending"), ("charity", "A Charity Donation"), ("shoutoutin", "A Shoutout to You"),
    ("vip", "A New VIP"), ("mod", "A New Moderator"), ("watchstreak", "A Watch Streak"), ("donation", "A Donation (Streamlabs, StreamElements)"), ("online", "Going Live"), ("offline", "Going Offline"), ("adbreak", "An Ad Break"),
    ("hypelevel", "A Hype Level Reached"), ("wheel", "The Wheel Landing"), ("voteskip", "Chat Skipping a Song"), ("tunewin", "Name That Tune Won"), ("suitetrain", "A Hype Train Starting (Every Platform)"), ("suitetrainend", "A Hype Train Ending (Every Platform)"),
    ("gamewon", "A Chat Game Won"),
    ("sharedstart", "Shared Chat Starting"), ("sharedend", "Shared Chat Ending"), ("banned", "A Viewer Banned or Timed Out"),
    ("adsoon", "An Ad Break Coming Up"),
];
const PAD: &[(&str, &str)] = &[("any", "Any"), ("1", "1"), ("2", "2"), ("3", "3"), ("4", "4")];
const PAD_BUTTON: &[(&str, &str)] = &[
    ("A", "A"), ("B", "B"), ("X", "X"), ("Y", "Y"), ("LB", "LB"), ("RB", "RB"), ("LT", "LT"), ("RT", "RT"),
    ("Up", "Up"), ("Down", "Down"), ("Left", "Left"), ("Right", "Right"), ("Start", "Start"), ("Back", "Back"),
    ("Left Stick", "Left Stick (Pressed In)"), ("Right Stick", "Right Stick (Pressed In)"),
];
const MIDI_IN: &[(&str, &str)] = &[("note", "A Note"), ("noteoff", "A Note Let Go"), ("control", "A Knob or Slider")];
const MIDI_OUT: &[(&str, &str)] = &[("note", "A Note"), ("noteoff", "A Note Off"), ("control", "A Control")];
const WL_WHEN: &[(&str, &str)] = &[("connected", "It Connects"), ("disconnected", "It Disconnects"), ("focus", "The App You're In Changes"), ("heard", "The Mix You Hear Changes"), ("mix", "A Mix Changes")];
const WL_CHANNEL_DO: &[(&str, &str)] = &[("volume", "Set the Volume"), ("mute", "Mute"), ("unmute", "Unmute"), ("toggle", "Mute or Unmute")];
const WL_INPUT_DO: &[(&str, &str)] = &[("mute", "Mute"), ("unmute", "Unmute"), ("toggle", "Mute or Unmute"), ("gain", "Set the Gain"), ("balance", "Set the Mic / PC Balance"), ("gainlock", "Lock the Gain"), ("gainunlock", "Unlock the Gain")];
const WL_OUTPUT_DO: &[(&str, &str)] = &[("main", "Listen Through It"), ("volume", "Set Its Volume"), ("mute", "Mute"), ("unmute", "Unmute"), ("toggle", "Mute or Unmute")];
const QUEUE_DO: &[(&str, &str)] = &[
    ("next", "Let the Next One Run"), ("random", "Let a Random One Run"), ("named", "Let an Action's Run Go Next"),
    ("pause", "Pause It"), ("resume", "Carry On"), ("togglepause", "Pause or Carry On"), ("shuffle", "Shuffle What's Waiting"), ("clear", "Clear What's Waiting"),
];
const OBS_WHEN: &[(&str, &str)] = &[
    ("scene", "The Scene Changes"), ("streamstart", "Streaming Starts"), ("streamstop", "Streaming Stops"),
    ("recordstart", "Recording Starts"), ("recordstop", "Recording Stops"),
    ("outputstart", "An Output Starts (Aitum Multistream)"), ("outputstop", "An Output Stops (Aitum Multistream)"),
];
const AITUM_APP: &[(&str, &str)] = &[("vertical", "Aitum Vertical"), ("multistream", "Aitum Multistream")];
const AITUM_DO: &[(&str, &str)] = &[
    ("switch_scene", "Switch Scene (Vertical)"), ("start_streaming", "Start Streaming"), ("stop_streaming", "Stop Streaming"), ("toggle_streaming", "Start or Stop Streaming"),
    ("start_recording", "Start Recording (Vertical)"), ("stop_recording", "Stop Recording (Vertical)"), ("toggle_recording", "Start or Stop Recording (Vertical)"),
    ("pause_recording", "Pause Recording (Vertical)"), ("unpause_recording", "Carry On Recording (Vertical)"), ("add_chapter", "Add a Chapter (Vertical)"),
    ("start_backtrack", "Start the Replay Buffer (Vertical)"), ("stop_backtrack", "Stop the Replay Buffer (Vertical)"), ("save_backtrack", "Save the Replay (Vertical)"),
    ("start_virtual_camera", "Start the Virtual Camera (Vertical)"), ("stop_virtual_camera", "Stop the Virtual Camera (Vertical)"),
    ("start_output", "Start an Output (Multistream)"), ("stop_output", "Stop an Output (Multistream)"),
];
const RULES: &[(&str, &str)] = &[
    ("links", "A Link"), ("caps", "Mostly Capitals"), ("words", "A Banned Word"), ("long", "Too Long"), ("emotes", "Too Many Emotes"),
];
const EXEMPT: &[(&str, &str)] = &[("none", "No One"), ("subscribers", "Subscribers"), ("vips", "VIPs"), ("mods", "Moderators")];
const TEXT_DO: &[(&str, &str)] = &[
    ("upper", "In Capitals"), ("lower", "In Small Letters"), ("title", "Each Word Capitalised"), ("trim", "Spaces Trimmed"),
    ("length", "Length"), ("first", "First Word"), ("last", "Last Word"), ("word", "Word Number..."),
    ("replace", "With a Word Replaced"), ("rest", "All but the First Word"),
];
const PREDICT_END: &[(&str, &str)] = &[("resolve", "Settle it (the outcome below wins)"), ("lock", "Lock It (no more votes)"), ("cancel", "Cancel It (points given back)")];
const REWARD_DO: &[(&str, &str)] = &[("enable", "Switch It On"), ("disable", "Switch It Off"), ("pause", "Pause It"), ("unpause", "Unpause It"), ("cost", "Change the Cost"), ("create", "Make It")];
const CHAT_MODES: &[(&str, &str)] = &[("emote", "Emote-Only"), ("subscriber", "Subscribers-Only"), ("slow", "Slow Mode"), ("follower", "Followers-Only"), ("unique", "Unique Chat")];
const BAN_DO: &[(&str, &str)] = &[("ban", "Ban"), ("unban", "Unban")];
const ROLE_DO: &[(&str, &str)] = &[("vip", "Make Them a VIP"), ("unvip", "Take Their VIP Away"), ("mod", "Make Them a Moderator"), ("unmod", "Take Their Moderator Away")];
const RAID_DO: &[(&str, &str)] = &[("start", "Start It"), ("cancel", "Cancel It")];
const GAMES_DO: &[(&str, &str)] = &[("start", "Start a Break"), ("stop", "Stop the Break"), ("toggle", "Start It, or Stop It if One's Running")];
const MEDIA_DO: &[(&str, &str)] = &[("play", "Play"), ("pause", "Pause"), ("restart", "Restart"), ("stop", "Stop"), ("next", "Next"), ("previous", "Previous")];
const PLACES: &[(&str, &str)] = &[("top", "At the Top"), ("middle", "In the Middle"), ("bottom", "At the Bottom"), ("roll", "Rolling Up (Like Credits)")];
const START_STOP: &[(&str, &str)] = &[("start", "Start"), ("stop", "Stop"), ("toggle", "Start or Stop")];
const SHOW_HIDE: &[(&str, &str)] = &[("show", "Show"), ("hide", "Hide"), ("toggle", "Show or Hide")];
const SOFTWARE: &[(&str, &str)] = &[("any", "Any"), ("obs", "OBS"), ("meld", "Meld Studio"), ("slobs", "Streamlabs Desktop"), ("aitum", "Aitum Vertical or Multistream")];
const ON_OFF_TOGGLE: &[(&str, &str)] = &[("on", "On"), ("off", "Off"), ("toggle", "On or Off")];
const MELD_EVENTS: &[(&str, &str)] = &[
    ("CONFETTIPOP_TRIGGER", "Confetti Pop"), ("CONFETTIFALL_TRIGGER", "Confetti Fall"), ("WHEELSPIN_SPIN", "Spin the Wheel"),
    ("COUNTER_INCREMENT", "Counter Up"), ("COUNTER_DECREMENT", "Counter Down"),
    ("SUBATHONTIMER_ADDTIME", "Subathon Timer: Add Time"), ("SUBATHONTIMER_PAUSE", "Subathon Timer: Pause"), ("SUBATHONTIMER_RESUME", "Subathon Timer: Resume"), ("SUBATHONTIMER_RESET", "Subathon Timer: Reset"),
    ("COUNTDOWN_PAUSE", "Countdown: Pause"), ("COUNTDOWN_RESUME", "Countdown: Resume"), ("COUNTDOWN_RESET", "Countdown: Reset"),
    ("STOPWATCH_PAUSE", "Stopwatch: Pause"), ("STOPWATCH_RESUME", "Stopwatch: Resume"), ("STOPWATCH_RESET", "Stopwatch: Reset"),
];
const MUTE: &[(&str, &str)] = &[("mute", "Mute"), ("unmute", "Unmute"), ("toggle", "Mute or Unmute")];
const ON_OFF: &[(&str, &str)] = &[("on", "On"), ("off", "Off")];
const COLOURS: &[(&str, &str)] = &[("primary", "Your Channel's Colour"), ("blue", "Blue"), ("green", "Green"), ("orange", "Orange"), ("purple", "Purple")];
const MATCH: &[(&str, &str)] = &[("contains", "Contains"), ("starts", "Starts With"), ("exact", "Is Exactly"), ("regex", "Matches (Regex)")];
const TESTS: &[(&str, &str)] = &[
    ("is", "Is"), ("isnt", "Isn't"), ("contains", "Contains"), ("more", "Is More Than"), ("less", "Is Less Than"),
    ("empty", "Is Empty"), ("notempty", "Isn't Empty"), ("oneof", "Is One Of"),
];
const LIGHT_DO: &[(&str, &str)] = &[("colour", "Change Colour"), ("flash", "Flash"), ("pulse", "Pulse"), ("strobe", "Strobe"), ("on", "Turn On"), ("off", "Turn Off")];
const FILE_DO: &[(&str, &str)] = &[("replace", "Replace What's There"), ("append", "Add a Line to the End")];
const KEY_WHEN: &[(&str, &str)] = &[("press", "Pressed"), ("release", "Let Go")];
const ALERTS: &[(&str, &str)] = &[
    ("follow", "Follow"), ("sub", "Sub"), ("gift", "Gifted Subs"), ("bits", "Bits"), ("donation", "Donation"),
    ("raid", "Raid"), ("hypetrain", "Hype Train"), ("poll", "Poll"),
];

/// What can start an action
pub const TRIGGERS: &[Kind] = &[
    Kind { id: "command", label: "A Chat Command", note: "Gives its steps %user% (who typed it), %uptime% (how long you've been live, or offline), %rawInput% (what came after it), %input0%, %input1%... (each word of that), %emotes% and %emoteurls% (the message's emotes and their pictures), and %fromchannel% (the channel it was typed in: in a Twitch Shared Chat, it can be a partner's).", fields: &[
        f("command", "Command", "text", "!hello", "What's typed, with its !."),
        f("aliases", "Also As", "text", "", "Other names for it, with commas between (optional)."),
        pick("who", "Who Can Use It", WHO, "everyone", ""),
        f("cooldown", "Cooldown", "number", "5", "Seconds before anyone can use it again."),
        f("usercooldown", "Cooldown per Viewer", "number", "15", "Seconds before the same viewer can again."),
        pick("from", "On", FROM, "any", ""),
    ] },
    Kind { id: "message", label: "A Chat Message", note: "Gives its steps %user%, %message% (all they wrote), %emotes% and %emoteurls% (its emotes and their pictures), %fromchannel% (the channel it was sent in) and %inmychannel% (yes, or no for a Shared Chat partner's chat).", fields: &[
        pick("match", "When It", MATCH, "contains", ""),
        f("text", "Words", "text", "hello", "Not case-sensitive."),
        pick("who", "From", WHO, "everyone", ""),
        pick("from", "On", FROM, "any", ""),
    ] },
    Kind { id: "filter", label: "A Rule Broken", note: "Catches messages that break a rule. The action's steps decide what happens, like deleting the message, timing them out or warning them. Gives the steps %user% and %message%.", fields: &[
        pick("rule", "When a Message Has", RULES, "links", ""),
        f("words", "Banned Words", "text", "", "For banned words. Separate them with commas. Whole words only, and capitals don't matter."),
        f("most", "Most", "number", "300", "For Too Long, the most letters allowed. For Too Many Emotes, the most emotes allowed."),
        pick("exempt", "Except From", EXEMPT, "subscribers", "Them and anyone above them (you always are)."),
        pick("from", "On", FROM, "any", ""),
    ] },
    Kind { id: "event", label: "A Channel Event", note: "Gives the steps %user%, %amount% (bits, months, viewers, subs gifted or the donation) and %message%. Donations also give %currency%. A ban or time-out gives %reason%, %by% (the moderator), %permanent% (yes or no) and %amount% (the time-out's seconds). Shared Chat gives %host% and %channels% (everyone in it). Any step can use %sharedchat% (yes while a Shared Chat is on).", fields: &[
        pick("event", "Event", EVENTS, "follow", ""),
        f("min", "At Least", "number", "0", "The smallest amount that counts, in bits, raiders or subs gifted. Use 0 for any amount."),
        f("reward", "Reward", "reward", "", "Pick one of yours, or make a new one. Leave it empty for any reward."),
        f("alt", "Let Other Platforms Redeem It", "toggle", "false", "For platforms without your reward, like YouTube and TikTok. Viewers type a command there and pay with the chatbot's points, which they earn by chatting."),
        f("altcommand", "Their Command", "text", "", "What they type. If your reward asks for a message, they type it after the command."),
        f("altcost", "Their Price", "number", "500", "In the chatbot's points. OmniPulse can't write in YouTube or TikTok chat, so when someone there is short of points, you're told in your Chat Dock. 0 is free."),
        f("rewardid", "Reward ID", "text", "", "Filled in by an import from Streamer.bot. It matches that reward even if you rename it. Several, separated by commas, match any of them, like a Twitch one and a Kick one. Leave it empty to go by the name."),
        pick("from", "On", FROM, "any", "Kick has follows, subs, gifted subs, hosts and going live or offline."),
        f("users", "Only For", "text", "", "Viewers' names, separated by commas. Use this with First Words for an entrance greeting. Leave it empty for anyone."),
    ] },
    Kind { id: "combo", label: "An Emote Combo", note: "Different viewers send the same emote, one message after another. Runs once when the combo reaches the count, and again only after it's broken. Gives the steps %emote% (its name), %emoteurl% (its picture) and %combo% (how many in a row).", fields: &[
        f("count", "In a Row", "number", "5", "How many viewers in a row. At least 2."),
        pick("from", "On", FROM, "any", ""),
    ] },
    Kind { id: "presence", label: "Each Viewer, Every Few Minutes", note: "Runs once for each viewer who's chatted lately (Streamer.bot's present viewers): %user% is each of them in turn.", fields: &[
        f("minutes", "Every", "number", "10", "Minutes."),
        f("within", "Chatted Within", "number", "15", "Minutes: how recently they must have said something."),
    ] },
    Kind { id: "hotkey", label: "A Hotkey", note: "A keyboard shortcut, from anywhere (OmniPulse in the background too).", fields: &[
        f("keys", "Keys", "text", "Ctrl+Shift+F1", "Ctrl, Shift, Alt or Win, with + between, and a key (F1 to F24, A to Z, 0 to 9, Home, PageUp, Space...)."),
        pick("when", "When They're", KEY_WHEN, "press", "Let Go runs it when you take your fingers off the keys. With two actions on the same keys, one can start something and the other stop it."),
    ] },
    Kind { id: "pad", label: "A Controller Button", note: "An Xbox or other PC game controller's button. Gives the steps %button% and %controller%.", fields: &[
        pick("button", "Button", PAD_BUTTON, "A", ""),
        pick("when", "When It's", KEY_WHEN, "press", ""),
        pick("pad", "Controller", PAD, "any", "With more than one plugged in."),
    ] },
    Kind { id: "midi", label: "A MIDI Message", note: "From a MIDI controller plugged into this PC. Gives the steps %midivalue% (how hard, or where the knob is: 0 to 127), %midinumber%, %midichannel% and %mididevice%.", fields: &[
        pick("kind", "When", MIDI_IN, "note", ""),
        f("number", "Note or Control Number", "number", "", "0 to 127. Leave it empty for any."),
        f("channel", "Channel", "number", "", "1 to 16. Leave it empty for any."),
        f("device", "Device", "text", "", "Its name, or part of it. Leave it empty for any."),
    ] },
    Kind { id: "voice", label: "A Voice Command", note: "You say a phrase into your microphone. Windows' own speech recognition hears it, on this PC: nothing is sent anywhere. It listens only while an action like this is on. Gives the steps %phrase%.", fields: &[
        f("phrase", "Phrase", "text", "", "Words to say, like next scene. Several with commas. Short, distinct phrases work best."),
    ] },
    Kind { id: "wavelink", label: "Elgato Wave Link", note: "Wave Link 3, switched on in the Suite's Connections. For The App You're In Changes: gives the steps %app% and %channel% (the channel it's in). For The Mix You Hear Changes: gives %mix%.", fields: &[
        pick("when", "When", WL_WHEN, "connected", ""),
    ] },
    Kind { id: "clock", label: "At a Set Time", note: "At a time of day, on the days you pick. Gives the steps %time% and %day%.", fields: &[
        f("time", "Time", "text", "20:00", "Like 20:00 or 8pm. Several with commas: 12:00, 18:30."),
        f("days", "Days", "text", "", "Like Mon, Wed, Fri, or weekdays, or weekends. Leave it empty for every day."),
    ] },
    Kind { id: "timer", label: "Every Few Minutes", note: "No one's asked: %user% is empty.", fields: &[
        f("minutes", "Every", "number", "15", "Minutes."),
        f("lines", "Chat Messages Since", "number", "5", "At least this many since the last time, so it never talks to an empty chat."),
    ] },
    Kind { id: "song", label: "The Music", note: "Gives the steps %song% and %artist%. For a request, %user% is who asked.", fields: &[
        pick("when", "When", &[("start", "A Song Starts"), ("request", "A Song Is Requested")], "start", ""),
    ] },
    Kind { id: "obs", label: "Streaming Software", note: "OBS, Meld Studio or Streamlabs Desktop, switched on in the Suite's Connections. Aitum Vertical and Aitum Multistream work through OBS: pick them in In (Any leaves them out). Gives its steps %scene% (the scene now), %software% (which it was) and, for Multistream, %output% (the output's name).", fields: &[
        pick("when", "When", OBS_WHEN, "scene", ""),
        pick("app", "In", SOFTWARE, "any", "Any is whichever you have connected."),
        f("scene", "Scene", "scene", "", "For a scene change: pick it, or type its name. Leave it empty for any scene."),
    ] },
    Kind { id: "web", label: "A Web Address", note: "Another tool, like a Stream Deck plugin, a script or a bot, can run it by calling http://127.0.0.1:7879/action?key=YOUR-KEY&name=ITS-NAME. Add &user= and &input= to set %user% and %rawInput%. The key is Song Requests' secret key, in Settings > Streaming > Song Requests (turned on).", fields: &[
        f("name", "Called As", "text", "", "Leave it empty to use the action's own name."),
    ] },
    Kind { id: "process", label: "A Program Starting or Closing", note: "When a program opens or closes on this PC, like a game. Gives the steps %path% (where the program is) and %process% (its name).", fields: &[
        f("name", "Program", "program", "", "Pick it from the ones open now, or type its name as in Task Manager's Details tab, like destiny2launcher. The .exe on the end doesn't matter."),
        pick("when", "When", PROCESS_WHEN, "start", ""),
    ] },
    Kind { id: "file", label: "A File Changing", note: "When a file in a folder on this PC is added, changed or removed. Gives the steps %file% (the whole file's place), %fileName% (its name) and %change% (added, changed or removed).", fields: &[
        f("folder", "Folder", "text", "", "The folder to watch, like C:/Users/you/Documents/Stream. Folders inside it aren't watched."),
        f("pattern", "Files", "text", "*", "Which files: * for all of them, *.txt for text files, or one file's name."),
        pick("change", "When One Is", FILE_CHANGES, "any", ""),
    ] },
    Kind { id: "manual", label: "Only When Run", note: "From another action's Run Another Action, or Run Now above.", fields: &[] },
];

/// What an action can do, a step at a time
pub const STEPS: &[Kind] = &[
    Kind { id: "say", label: "Send a Message", note: "", fields: &[
        f("text", "Message", "text", "Hi %user%!", ""),
        pick("where", "Send To", WHERE, "here", "Where It Came From is the chat its message or event came from. Run another way, it's both."),
        f("reply", "As a Reply", "toggle", "true", "To the message that started it, when it goes to that chat."),
    ] },
    Kind { id: "random", label: "Send One of These", note: "", fields: &[
        f("lines", "Messages", "text", "Hi %user%! | Hello %user%! | Hey %user%!", "With | between them: one picked at random."),
    ] },
    Kind { id: "sound", label: "Play a Sound", note: "Plays over the music through OmniPulse's speakers, like your alert sounds.", fields: &[
        f("file", "Sound File", "text", "", "Where the file is on this PC (mp3, wav, ogg or flac). In File Explorer, right-click it and choose Copy as Path."),
        f("volume", "Volume", "number", "80", "0 to 100."),
        f("wait", "Wait Until It Ends", "toggle", "false", "The next step starts after the sound has played."),
    ] },
    Kind { id: "ifblock", label: "If", note: "The steps after it run only if this is so, up to Otherwise or End If.", fields: &[
        f("left", "This", "text", "%input0%", ""),
        pick("test", "", TESTS, "notempty", ""),
        f("right", "That", "text", "", ""),
    ] },
    Kind { id: "else", label: "Otherwise", note: "The steps after it run when the If above isn't so, up to End If.", fields: &[] },
    Kind { id: "endif", label: "End If", note: "", fields: &[] },
    Kind { id: "repeat", label: "Repeat", note: "The steps after it, up to End Repeat, again and again (%loop% is which time it is).", fields: &[f("times", "Times", "number", "3", "At most 100.")] },
    Kind { id: "endrepeat", label: "End Repeat", note: "", fields: &[] },
    Kind { id: "eachline", label: "For Each Line in a File", note: "The steps after it, up to End Each Line, once for each line of a text file that has the words in it (500 at most). %line% is the line, %linenumber% its number.", fields: &[
        f("file", "File", "text", "C:\\Stream\\list.txt", "A text file's whole place. In File Explorer, right-click it and choose Copy as Path."),
        f("find", "With", "text", "", "Words the line must have. Leave it empty for every line that isn't blank."),
        f("case", "Capitals Count", "toggle", "false", ""),
    ] },
    Kind { id: "endeachline", label: "End Each Line", note: "", fields: &[] },
    Kind { id: "randomblock", label: "Pick One at Random", note: "Only one of the steps after it runs, picked at random, up to End Pick.", fields: &[] },
    Kind { id: "endrandom", label: "End Pick", note: "", fields: &[] },
    Kind { id: "stop", label: "Stop Here", note: "The action ends: nothing after this runs.", fields: &[] },
    Kind { id: "math", label: "Do Some Maths", note: "You can use + - * / % ^, brackets, round(), floor(), ceil(), abs(), min(), max() and random(1, 6). The answer is passed to the next steps.", fields: &[
        f("expr", "Sum", "text", "%var:count% + 1", ""),
        f("into", "As", "text", "answer", "The variable it's kept in: %answer%, or whatever you name it."),
    ] },
    Kind { id: "randomnum", label: "A Random Number", note: "", fields: &[
        f("min", "From", "number", "1", ""),
        f("max", "To", "number", "100", ""),
        f("into", "As", "text", "number", "%number%, or whatever you name it."),
    ] },
    Kind { id: "text", label: "Change Text", note: "", fields: &[
        f("value", "Text", "text", "%rawInput%", ""),
        pick("do", "Make It", TEXT_DO, "upper", ""),
        f("n", "Word Number / Find", "text", "1", "For Word Number, which word (1 is the first). For Replace, the word to find."),
        f("with", "Replace With", "text", "", "For Replace."),
        f("into", "As", "text", "text", "%text%, or whatever you name it."),
    ] },
    Kind { id: "userinfo", label: "Look Up the Viewer", note: "Twitch only. Gives the next steps %followage%, %followdate%, %accountage%, %accountdate%, %subtier% (empty if not subscribed) and %displayname%.", fields: &[
        f("who", "Viewer", "text", "%user%", ""),
    ] },
    Kind { id: "speak", label: "Say It Out Loud", note: "Text to speech, in one of Windows' own voices (Settings > Time & Language > Speech has more), on OmniPulse's speakers.", fields: &[
        f("text", "Words", "text", "%user% says %rawInput%", "500 letters at most."),
        f("voice", "Voice", "text", "", "A voice's name, or part of it (David, Zira...). Leave it empty for Windows' default voice."),
        f("rate", "Speed", "number", "1", "0.5 (slow) to 3 (fast)."),
        f("volume", "Volume", "number", "80", "0 to 100."),
    ] },
    Kind { id: "overlay", label: "Show on Stream", note: "Shows on the Stream Widget, over its alerts. In OBS, the Alerts Address as a Browser source the size of your canvas works best.", fields: &[
        f("text", "Text", "text", "%user% redeemed it!", ""),
        f("image", "Picture", "text", "", "A web address, or where the picture is on this PC (png, jpg, gif, webp). Leave it empty for none."),
        f("video", "Video", "text", "", "A web address, or where the video is on this PC (mp4, webm). Leave it empty for none."),
        pick("place", "", PLACES, "middle", ""),
        f("seconds", "For", "number", "6", "Seconds. For a video, it plays to the end unless this is shorter."),
    ] },
    Kind { id: "wait", label: "Wait", note: "", fields: &[f("seconds", "Seconds", "number", "5", "")] },
    Kind { id: "if", label: "Only Go On If", note: "Otherwise the action stops here.", fields: &[
        f("left", "This", "text", "%input0%", ""),
        pick("test", "", TESTS, "notempty", ""),
        f("right", "That", "text", "", ""),
    ] },
    Kind { id: "setvar", label: "Set a Variable", note: "Use it as %var:name%.", fields: &[
        f("name", "Name", "text", "count", ""),
        f("value", "To", "text", "0", ""),
        f("per", "Each Viewer Their Own", "toggle", "false", ""),
        f("keep", "Keep It", "toggle", "true", "When OmniPulse closes."),
    ] },
    Kind { id: "addvar", label: "Add to a Variable", note: "Use it as %var:name%.", fields: &[
        f("name", "Name", "text", "count", ""),
        f("amount", "Add", "number", "1", "Take away with a minus."),
        f("per", "Each Viewer Their Own", "toggle", "false", ""),
        f("keep", "Keep It", "toggle", "true", "When OmniPulse closes."),
    ] },
    Kind { id: "request", label: "Request a Song", note: "With Song Requests' limits. Gives the steps after it %reply% (how it went).", fields: &[
        f("query", "Song", "text", "%rawInput%", "Search words or a link."),
        f("reply", "Say How It Went", "toggle", "true", ""),
    ] },
    Kind { id: "wrongsong", label: "Take Back a Request", note: "Takes back the viewer's last request. For a moderator, the last request anyone made. Gives the next steps %reply%.", fields: &[
        f("say", "Say How It Went", "toggle", "true", ""),
    ] },
    Kind { id: "nowplaying", label: "Say What's Playing", note: "Gives the steps after it %reply% (what's playing).", fields: &[
        f("say", "Say It", "toggle", "true", "When this is off, it only saves the answer in %reply% for a later step."),
    ] },
    Kind { id: "skip", label: "Skip the Song", note: "", fields: &[] },
    Kind { id: "playpause", label: "Play or Pause", note: "", fields: &[] },
    Kind { id: "alert", label: "Show an Alert", note: "On the Stream Widget.", fields: &[
        pick("alert", "Alert", ALERTS, "follow", ""),
        f("user", "Who", "text", "%user%", ""),
        f("amount", "Amount", "text", "%amount%", ""),
        f("message", "Message", "text", "%message%", ""),
    ] },
    Kind { id: "timeout", label: "Time Out the Viewer", note: "Needs you signed in to your channel again once, for the permission.", fields: &[
        f("seconds", "Seconds", "number", "60", ""),
        f("reason", "Reason", "text", "", ""),
    ] },
    Kind { id: "shoutout", label: "Shout Out", note: "Twitch's own shoutout. Needs you signed in again once, for the permission.", fields: &[
        f("who", "Channel", "text", "%input0%", "Their channel name."),
    ] },
    Kind { id: "delete", label: "Delete the Message", note: "The message that started it. Needs you signed in again once, for the permission.", fields: &[] },
    Kind { id: "announce", label: "Send an Announcement", note: "Highlighted in chat. Needs you signed in again once, for the permission.", fields: &[
        f("text", "Message", "text", "Thanks for being here!", ""),
        pick("colour", "Colour", COLOURS, "primary", ""),
    ] },
    Kind { id: "marker", label: "Add a Stream Marker", note: "Shows in your stream's video, to find later. Live only.", fields: &[f("text", "Note", "text", "%user%: %rawInput%", "")] },
    Kind { id: "randomclip", label: "Pick a Random Clip", note: "Twitch. One of a channel's clips, from its 50 most watched. Gives the steps after it %clip% (its link), %cliptitle% and %clipby% (who made it).", fields: &[
        f("who", "Channel", "text", "", "Leave it empty for yours. %input0% picks the channel typed after a command."),
        f("featured", "Featured Clips Only", "toggle", "false", "The ones the channel picked to feature."),
    ] },
    Kind { id: "clip", label: "Make a Clip", note: "Of the last 30 seconds or so. Gives the steps after it %clip% (its link). Live only.", fields: &[] },
    Kind { id: "title", label: "Set the Stream Title", note: "", fields: &[f("text", "Title", "text", "%rawInput%", "")] },
    Kind { id: "game", label: "Set the Category", note: "The category, like a game or Just Chatting, by its name.", fields: &[
        f("text", "Category", "text", "%rawInput%", ""),
        pick("where", "On", WHERE, "here", "Where It Came From is the platform its chat or event came from. Run another way, it's Twitch."),
    ] },
    Kind { id: "poll", label: "Start a Poll", note: "Twitch. Needs you signed in again once, for the permission.", fields: &[
        f("title", "Question", "text", "%rawInput%", ""),
        f("choices", "Choices", "text", "Yes | No", "With | between them (2 to 5)."),
        f("seconds", "For", "number", "60", "Seconds (15 to 1800)."),
    ] },
    Kind { id: "pollend", label: "End the Poll", note: "The one going now. Twitch.", fields: &[] },
    Kind { id: "predict", label: "Start a Prediction", note: "Twitch. Needs you signed in again once, for the permission.", fields: &[
        f("title", "Question", "text", "%rawInput%", ""),
        f("outcomes", "Outcomes", "text", "Yes | No", "With | between them (2 to 10)."),
        f("seconds", "Voting For", "number", "120", "Seconds (30 to 1800)."),
    ] },
    Kind { id: "predictend", label: "Settle the Prediction", note: "The one going now. Twitch.", fields: &[
        pick("what", "", PREDICT_END, "resolve", ""),
        f("winner", "Outcome That Won", "text", "%input0%", "For Settle It, the outcome's words, as the prediction has them."),
    ] },
    Kind { id: "reward", label: "Change a Reward", note: "A Channel Points reward. Twitch only lets an app change the rewards it made, so make it here first (Make It).", fields: &[
        f("title", "Reward", "text", "", "The reward's name."),
        pick("what", "", REWARD_DO, "enable", ""),
        f("cost", "Cost", "number", "500", "For Change the Cost and Make It."),
    ] },
    Kind { id: "ad", label: "Run an Ad", note: "Twitch. Live only.", fields: &[f("seconds", "Length", "number", "60", "Seconds: 30, 60, 90, 120, 150 or 180.")] },
    Kind { id: "chatgames", label: "Chat Games: Start or Stop a Break", note: "The games chat plays on stream (Suite > Games). A break runs them one after another until it's stopped.", fields: &[
        pick("what", "", GAMES_DO, "start", ""),
    ] },
    Kind { id: "raid", label: "Raid a Channel", note: "Twitch: it counts down, then sends your viewers.", fields: &[
        pick("what", "", RAID_DO, "start", ""),
        f("who", "Channel", "text", "%input0%", ""),
    ] },
    Kind { id: "chatmode", label: "Chat Mode", note: "Twitch.", fields: &[
        pick("mode", "Mode", CHAT_MODES, "emote", ""),
        f("on", "On", "toggle", "true", "When this is off, it goes back to normal."),
        f("seconds", "Wait", "number", "10", "For Slow Mode, the seconds between messages. For Followers-Only, how many minutes they must have followed."),
    ] },
    Kind { id: "ban", label: "Ban or Unban", note: "", fields: &[
        f("who", "Viewer", "text", "%input0%", ""),
        pick("what", "", BAN_DO, "ban", ""),
        f("reason", "Reason", "text", "", ""),
    ] },
    Kind { id: "role", label: "VIP or Moderator", note: "Twitch. A VIP for a while is taken away by itself when their time is up, if OmniPulse is running then (or the next time it starts). Gives the steps after it %viphours%, the hours they have left.", fields: &[
        f("who", "Viewer", "text", "%input0%", ""),
        pick("what", "", ROLE_DO, "vip", ""),
        f("hours", "VIP For", "number", "0", "Hours, then their VIP is taken away (0: for good). 24 is a day, 168 a week."),
        f("extend", "Add to Their Time", "toggle", "true", "A VIP for a while already gets this much more. Off, their time starts again from now."),
    ] },
    Kind { id: "discord", label: "Send to Discord", note: "Posts through a channel's webhook. In Discord, open the channel's settings, then Integrations > Webhooks > New Webhook, and click Copy Webhook URL.", fields: &[
        f("webhook", "Webhook", "text", "https://discord.com/api/webhooks/", ""),
        f("text", "Message", "text", "%user% is live!", ""),
        f("name", "As", "text", "", "The name it posts as. Leave it empty to use the webhook's own name."),
        f("card", "With a Stream Card", "toggle", "false", "A banner with your stream's title, category and the game's cover, in your widgets' colours and font, with links to watch."),
        f("ping", "Ping", "text", "", "Leave it empty for no one. Or type everyone, here, or a role's ID (right-click the role in Discord and choose Copy Role ID)."),
        f("after", "Say When It's Over", "toggle", "false", "With a Stream Card. The post changes to say the stream has ended."),
    ] },
    Kind { id: "obsmedia", label: "OBS: Media", note: "A media source (a video or a sound).", fields: &[
        f("source", "Source", "source", "", ""),
        pick("what", "", MEDIA_DO, "restart", ""),
    ] },
    Kind { id: "obsbrowser", label: "OBS: Browser Source Address", note: "", fields: &[
        f("source", "Source", "source", "", ""),
        f("url", "Address", "text", "https://", ""),
    ] },
    Kind { id: "obsreplay", label: "OBS: Save the Replay", note: "With OBS's replay buffer on.", fields: &[] },
    Kind { id: "obsshot", label: "OBS: Screenshot", note: "Of a scene or a source, to a file.", fields: &[
        f("source", "Scene or Source", "text", "", ""),
        f("file", "Saved As", "text", "C:\\Screenshots\\shot.png", "A .png file's place on this PC."),
    ] },
    Kind { id: "obsraw", label: "OBS: Any Request", note: "Sends any obs-websocket request by name, for things the other steps don't do. The answer is in %obs%.", fields: &[
        f("request", "Request", "text", "GetVersion", ""),
        f("data", "With", "text", "{}", "The request's data, as JSON."),
    ] },
    Kind { id: "obsscene", label: "OBS: Switch Scene", note: "", fields: &[f("scene", "Scene", "scene", "", "Pick it, or type its name as OBS shows it.")] },
    Kind { id: "smartscene", label: "Switch to a Smart Scene (WIP)", note: "Checks your stream's category, then switches to that game's scene. Set them up in Smart Scenes, in the Suite.", fields: &[f("name", "Smart Scene", "smart", "", "Pick it, or type its name.")] },
    Kind { id: "obssource", label: "OBS: Show or Hide", note: "A source in a scene.", fields: &[
        f("source", "Source", "source", "", "Pick it, or type its name as OBS shows it."),
        f("scene", "In Scene", "scene", "", "Leave it empty to use the current scene."),
        pick("show", "", SHOW_HIDE, "toggle", ""),
        f("for", "For", "number", "0", "Seconds, then back as it was (0: it stays)."),
    ] },
    Kind { id: "obstext", label: "OBS: Set Text", note: "A Text source's words.", fields: &[
        f("source", "Source", "source", "", ""),
        f("text", "Text", "text", "%user%", ""),
    ] },
    Kind { id: "obsmute", label: "OBS: Mute or Unmute", note: "An audio source, like a mic or desktop audio.", fields: &[
        f("source", "Source", "source", "Mic/Aux", ""),
        pick("what", "", MUTE, "toggle", ""),
    ] },
    Kind { id: "obsfilter", label: "OBS: Filter On or Off", note: "", fields: &[
        f("source", "Source", "source", "", ""),
        f("filter", "Filter", "text", "", ""),
        pick("what", "", ON_OFF, "on", ""),
    ] },
    Kind { id: "obsrecord", label: "OBS: Recording", note: "", fields: &[pick("what", "", START_STOP, "start", "")] },
    Kind { id: "aitum", label: "Aitum Vertical or Multistream", note: "OBS plugins, reached through OBS (switched on in the Suite's Connections). Vertical is your vertical canvas; Multistream sends your stream to more places.", fields: &[
        pick("app", "In", AITUM_APP, "vertical", ""),
        pick("what", "Do", AITUM_DO, "start_streaming", ""),
        f("scene", "Scene", "text", "", "For Switch Scene: a scene in Aitum Vertical."),
        f("name", "Name", "text", "", "A chapter's name, the replay's file name, or the Multistream output to start or stop."),
    ] },
    Kind { id: "aitumsource", label: "Aitum Vertical: Show or Hide", note: "A source in a scene of Aitum Vertical's canvas. Needs OBS 32 or later.", fields: &[
        f("scene", "Scene", "text", "", "Leave it empty for the scene it's showing."),
        f("source", "Source", "text", "", ""),
        pick("show", "", SHOW_HIDE, "toggle", ""),
    ] },
    Kind { id: "wlchannel", label: "Wave Link: Channel Volume or Mute", note: "A channel in Wave Link 3, like Music or Game. Pick a mix to change it in that one only.", fields: &[
        f("channel", "Channel", "text", "", "Its name, as Wave Link shows it."),
        pick("what", "Do", WL_CHANNEL_DO, "volume", ""),
        f("value", "Volume", "text", "50", "0 to 100. Or +10 or -10 to turn it up or down."),
        f("mix", "In the Mix", "text", "", "A mix's name, like Stream Mix. Leave it empty for the channel itself."),
    ] },
    Kind { id: "wleffect", label: "Wave Link: Channel Effect On or Off", note: "", fields: &[
        f("channel", "Channel", "text", "", ""),
        f("effect", "Effect", "text", "", "Its name, as Wave Link shows it."),
        pick("what", "", &[("on", "On"), ("off", "Off"), ("toggle", "On or Off")], "on", ""),
    ] },
    Kind { id: "wlmix", label: "Wave Link: Mix Volume or Mute", note: "A whole mix, like your Monitor Mix or Stream Mix.", fields: &[
        f("mix", "Mix", "text", "", "Its name, as Wave Link shows it."),
        pick("what", "Do", WL_CHANNEL_DO, "volume", ""),
        f("value", "Volume", "text", "50", "0 to 100. Or +10 or -10."),
    ] },
    Kind { id: "wlinput", label: "Wave Link: Microphone", note: "An input, like your Wave microphone: mute it, its gain, or its Mic / PC balance.", fields: &[
        f("input", "Input", "text", "", "Its name, or its device's."),
        pick("what", "Do", WL_INPUT_DO, "mute", ""),
        f("value", "Value", "text", "50", "For gain or balance: 0 to 100, or +10 or -10."),
    ] },
    Kind { id: "wloutput", label: "Wave Link: Output", note: "The headphones or speakers you hear Wave Link through.", fields: &[
        f("output", "Output", "text", "", "Its name, as Wave Link shows it."),
        pick("what", "Do", WL_OUTPUT_DO, "main", ""),
        f("value", "Volume", "text", "50", "For Set Its Volume: 0 to 100, or +10 or -10."),
    ] },
    Kind { id: "wlmonitor", label: "Wave Link: Mix You Hear", note: "Which mix your headphones play: switch to the Stream Mix to hear what your viewers hear. Gives the next steps %wlmix%, the mix it plays now.", fields: &[
        pick("what", "Do", &[("set", "Switch to a Mix"), ("toggle", "Swap Between Two Mixes")], "set", ""),
        f("mix", "Mix", "text", "", "Its name, as Wave Link shows it, like Personal Mix."),
        f("mix2", "Or the Mix", "text", "", "For Swap Between Two Mixes: the other one, like Stream Mix."),
        f("output", "Output", "text", "", "Your headphones or speakers, by name. Leave it empty for the ones you listen through now."),
    ] },
    Kind { id: "wladdapp", label: "Wave Link: Add the App You're In to a Channel", note: "Moves the app you're using now into a channel, like Wave Link's own Add to Channel.", fields: &[
        f("channel", "Channel", "text", "", ""),
    ] },
    Kind { id: "wlsound", label: "Wave Link: Play a Soundboard Sound", note: "A sound from Wave Link's own soundboard.", fields: &[
        f("sound", "Sound", "text", "", "Its name, as Wave Link shows it."),
    ] },
    Kind { id: "wlinfo", label: "Wave Link: Read a Channel", note: "Gives the next steps %wlvolume% (0 to 100), %wlmuted% (yes or no), and each mix's as %wlmix_streammix% (the mix's name, no spaces).", fields: &[
        f("channel", "Channel", "text", "", ""),
    ] },
    Kind { id: "wlraw", label: "Wave Link: Any Request", note: "Any of Wave Link 3's own requests, like getChannels. Gives the next steps %wavelink%, with its answer.", fields: &[
        f("method", "Request", "text", "getChannels", ""),
        f("params", "Parameters", "text", "", "JSON, or empty."),
    ] },
    Kind { id: "midiout", label: "Send a MIDI Message", note: "To a MIDI device on this PC, like a controller's lights or a synth.", fields: &[
        f("device", "Device", "text", "", "Its name, or part of it. Leave it empty for the first."),
        pick("kind", "Send", MIDI_OUT, "note", ""),
        f("channel", "Channel", "number", "1", "1 to 16."),
        f("number", "Note or Control Number", "number", "60", "0 to 127."),
        f("value", "Value", "number", "127", "0 to 127: how hard, or the control's value."),
    ] },
    Kind { id: "queue", label: "One at a Time: Control a Queue", note: "Actions with One at a Time on wait in their group's queue (actions in no group share one). Pause a queue and nothing in it runs until you let one out, or carry on. Paused stays paused after a restart.", fields: &[
        f("queue", "Group", "text", "", "The group's name. Leave it empty for actions in no group."),
        pick("what", "Do", QUEUE_DO, "next", ""),
        f("action", "Action", "text", "", "For Let an Action's Run Go Next: its name."),
    ] },
    Kind { id: "queuestate", label: "One at a Time: How a Queue Is", note: "Gives the next steps %queuecount% (runs waiting), %queuepaused% and %queuebusy% (yes or no).", fields: &[
        f("queue", "Group", "text", "", "Leave it empty for actions in no group."),
    ] },
    Kind { id: "vtshotkey", label: "VTube Studio: Hotkey", note: "Runs one of your model's hotkeys in VTube Studio, like an animation or a change of outfit. Switch VTube Studio on in the Suite's Connections.", fields: &[
        f("hotkey", "Hotkey", "text", "", "Its name, as VTube Studio's hotkey settings have it."),
    ] },
    Kind { id: "vtsexpression", label: "VTube Studio: Expression On or Off", note: "", fields: &[
        f("expression", "Expression", "text", "", "Its file's name, like Smile or Smile.exp3.json."),
        pick("what", "", ON_OFF, "on", ""),
    ] },
    Kind { id: "vtsmodel", label: "VTube Studio: Load a Model", note: "", fields: &[f("model", "Model", "text", "", "Its name, as VTube Studio lists it.")] },
    Kind { id: "vtsraw", label: "VTube Studio: Any Request", note: "Any request in VTube Studio's API, by its name, like ItemListRequest. Gives the next steps %vts%, with its answer.", fields: &[
        f("request", "Request", "text", "", ""),
        f("data", "Data", "text", "", "JSON, or empty."),
    ] },
    Kind { id: "obsstream", label: "OBS: Streaming", note: "", fields: &[pick("what", "", START_STOP, "start", "")] },
    Kind { id: "quoteadd", label: "Add a Quote", note: "Kept with the date. Gives the steps after it %quotenumber%.", fields: &[f("text", "Quote", "text", "%rawInput%", "")] },
    Kind { id: "quote", label: "Pick a Quote", note: "Gives the next steps %quote%, with its words, number and date.", fields: &[f("number", "Number", "text", "%input0%", "Empty, or not a number: one at random.")] },
    Kind { id: "points", label: "Give or Take Points", note: "Your own points currency. Set its name and how many viewers get for chatting in the Suite's settings. When taking points, the action stops here if they don't have enough.", fields: &[
        f("who", "Who", "text", "%user%", ""),
        f("amount", "Points", "number", "10", "Take away with a minus."),
        f("currency", "Currency", "text", "", "Leave it empty for your points. Type another name, like tickets, for a currency of its own."),
    ] },
    Kind { id: "pointsgive", label: "Give Points to Someone", note: "One viewer gives some of theirs to another, like !give @friend 50. Stops here if they haven't enough. Gives the next steps %given% and %balance% (what the giver has left).", fields: &[
        f("from", "From", "text", "%user%", ""),
        f("to", "To", "text", "%input0%", ""),
        f("amount", "How Many", "text", "%input1%", ""),
        f("currency", "Currency", "text", "", "Leave it empty for your points."),
    ] },
    Kind { id: "pointscheck", label: "Check Points", note: "Gives the next steps %balance%: how many they have.", fields: &[
        f("who", "Who", "text", "%user%", ""),
        f("currency", "Currency", "text", "", "Leave it empty for your points."),
    ] },
    Kind { id: "gamble", label: "Gamble Points", note: "Roulette: a chance to win back several times the bet. Gives the next steps %bet%, %winnings% and %won% (yes or no).", fields: &[
        f("bet", "Bet", "text", "%input0%", "A number, or all."),
        f("least", "At Least", "number", "10", ""),
        f("chance", "Chance to Win", "number", "45", "Out of 100."),
        f("payout", "Pays", "number", "2", "Times the bet."),
        f("win", "Won", "text", "%user% won %winnings% %pointsname% (%points% now)!", ""),
        f("lose", "Lost", "text", "%user% lost %bet% %pointsname%.", ""),
    ] },
    Kind { id: "slots", label: "Spin the Slots", note: "Three reels of the symbols. Gives %reels%, %bet%, %winnings% and %won%.", fields: &[
        f("bet", "Bet", "text", "%input0%", "A number, or all."),
        f("least", "At Least", "number", "10", ""),
        f("symbols", "Symbols", "text", "\u{1F352} \u{1F34B} \u{1F514} \u{2B50} 7", "With spaces between."),
        f("three", "Three the Same Pays", "number", "10", "Times the bet."),
        f("two", "Two the Same Pays", "number", "2", "Times the bet (0: nothing)."),
        f("win", "Won", "text", "[ %reels% ] %user% won %winnings% %pointsname%!", ""),
        f("lose", "Lost", "text", "[ %reels% ] no luck, %user%.", ""),
    ] },
    Kind { id: "duel", label: "Start a Duel", note: "The other viewer accepts by typing the word below in chat, in time, or the duel is off. The winner is picked by chance and takes both bets.", fields: &[
        f("who", "Against", "text", "%input0%", ""),
        f("bet", "Bet", "text", "%input1%", "A number, or all."),
        f("accept", "They Accept With", "text", "!accept", ""),
        f("seconds", "Within", "number", "30", "Seconds."),
        f("ask", "Challenge", "text", "@%target%, %user% challenges you to a duel for %bet% %pointsname%! Type %accept% within %seconds% seconds.", ""),
        f("win", "Result", "text", "%winner% beat %loser% and won %bet% %pointsname%!", ""),
        f("off", "Not Accepted", "text", "%target% didn't accept the duel.", ""),
    ] },
    Kind { id: "heist", label: "Start or Join a Heist", note: "The first viewer starts a heist. Others join with the same command and a bet while it's open. Then each one makes it out or gets caught, by chance.", fields: &[
        f("bet", "Bet", "text", "%input0%", "A number, or all."),
        f("least", "At Least", "number", "10", ""),
        f("seconds", "Open For", "number", "60", "Seconds."),
        f("chance", "Chance Each", "number", "50", "Out of 100."),
        f("payout", "Pays", "number", "2", "Times the bet."),
        f("start", "Starting", "text", "%user% is planning a heist! Join with %command% and a bet within %seconds% seconds.", ""),
        f("end", "Result", "text", "The heist is over. Made it out: %winners%. Caught: %losers%.", ""),
    ] },
    Kind { id: "trivia", label: "Ask a Trivia Question", note: "Questions from the Open Trivia Database. The first viewer to answer correctly, with the answer or its letter, wins the points.", fields: &[
        f("prize", "Prize", "number", "50", "Points."),
        f("seconds", "Within", "number", "30", "Seconds."),
        f("ask", "Question", "text", "Trivia! %question% %choices%", ""),
        f("win", "Answered", "text", "%winner% got it: %answer%! +%prize% %pointsname%", ""),
        f("none", "No One Got It", "text", "No one got it: it was %answer%.", ""),
    ] },
    Kind { id: "strike", label: "Give a Strike", note: "Moderation that steps up: first a warning, then a time-out, then a ban. Gives %strikes%, how many strikes they have.", fields: &[
        f("who", "Who", "text", "%user%", ""),
        f("reason", "Reason", "text", "", ""),
        f("warn", "Warning", "text", "@%user%, that's strike %strikes%. Please stop.", "Said for the strikes before a time-out."),
        f("timeoutat", "Time Out At", "number", "2", "Strikes (0: never)."),
        f("seconds", "Time Out For", "number", "600", "Seconds."),
        f("banat", "Ban At", "number", "3", "Strikes (0: never)."),
        f("forget", "Forgotten After", "number", "24", "Hours without one."),
    ] },
    Kind { id: "readfile", label: "Read From a File", note: "The first line of a text file with the words in it, as %line%, and its number as %linenumber% (0 if none has them). Leave the words empty for the whole file, and %linenumber% is how many lines it has.", fields: &[
        f("file", "File", "text", "C:\\Stream\\list.txt", "A text file's whole place. In File Explorer, right-click it and choose Copy as Path."),
        f("find", "Find", "text", "%input0%", ""),
        f("case", "Capitals Count", "toggle", "false", ""),
        f("into", "As", "text", "line", "%line%, or whatever you name it. Its number is that name with number on the end, like %linenumber%."),
    ] },
    Kind { id: "writefile", label: "Write to a File", note: "A text file on this PC. An OBS Text source can show it, like a counter or the latest follower.", fields: &[
        f("file", "File", "text", "C:\\Stream\\latest.txt", "A .txt file's whole place."),
        f("text", "Text", "text", "%user%", ""),
        pick("how", "", FILE_DO, "replace", ""),
    ] },
    Kind { id: "credits", label: "Roll the Credits", note: "Everyone who followed, subbed, gifted, cheered, raided, donated or chatted since you went live, rolling up the Stream Widget. %credits% has it on one line, for chat.", fields: &[
        f("title", "Title", "text", "Thanks for watching!", ""),
        f("seconds", "For", "number", "25", "Seconds."),
    ] },
    Kind { id: "permit", label: "Allow One Link", note: "The viewer can post one link within the time set. A Rule Broken (a link) lets it through. Gives the next steps %permitted% (who).", fields: &[
        f("who", "Who", "text", "%input0%", "Their name. %input0% is the first word after the command."),
        f("seconds", "For", "number", "60", "Seconds."),
    ] },
    Kind { id: "vqueue", label: "Viewer Queue", note: "Viewers line up to play with you, in order. Gives the next steps %position% (the viewer's place), %picked% (who was taken off the front), %queue% (everyone waiting), %queuelength% and %queueresult% (what happened: joined, already, full, closed, left, notin, picked, empty, removed, cleared, opened). The queue is kept when OmniPulse closes.", fields: &[
        pick("do", "Do", VQ_DO, "join", ""),
        f("most", "Most in the Queue", "number", "0", "For Join: 0 for no limit."),
        f("count", "How Many", "number", "1", "For Take the Next: how many to take off the front."),
        f("who", "Who", "text", "%input0%", "For Remove a Viewer."),
    ] },
    Kind { id: "giveenter", label: "Enter the Giveaway", note: "Once each.", fields: &[] },
    Kind { id: "givepick", label: "Pick a Giveaway Winner", note: "Gives the steps after it %winner% and %entries% (how many were in).", fields: &[f("clear", "Then Start Again", "toggle", "true", "Everyone's entry let go.")] },
    Kind { id: "fetch", label: "Fetch a Web Address", note: "Passes what it answers to the next steps, as plain text (the first 500 letters).", fields: &[
        f("url", "Address", "text", "https://", "%rawInputUrlEncoded% is what came after the command, made safe for an address."),
        f("into", "As", "text", "reply", "The variable it's kept in: %reply%, or whatever you name it."),
    ] },
    Kind { id: "lights", label: "Set the Lights (WIP)", note: "Philips Hue, Govee, Nanoleaf and Smart Life (Tuya) lights on your home network, and lights in Home Assistant. Link them first: Settings > Streaming > Suite > Lights (WIP). Strobe is kept to 3 flashes a second: faster can set off seizures in people with photosensitive epilepsy. Still being built (WIP).", fields: &[
        f("lights", "Lights", "light", "", "Pick them, or type a name. Leave it empty for all your lights. For several, put commas between the names."),
        pick("what", "", LIGHT_DO, "flash", ""),
        f("colour", "Colour", "colour", "#a970ff", "Click the square to pick one. Or type it, like #ff0000 or red."),
        f("brightness", "Brightness", "number", "100", "From 1 to 100."),
        f("for", "For", "number", "5", "Seconds, then back as they were (0: they stay)."),
    ] },
    Kind { id: "run", label: "Run Another Action", note: "", fields: &[f("action", "Action", "text", "", "The action's name.")] },
    // (Meld Studio's: switched on in the Suite's Connections)
    Kind { id: "meldscene", label: "Meld: Switch Scene", note: "", fields: &[f("scene", "Scene", "mscene", "", "Pick it, or type its name as Meld shows it.")] },
    Kind { id: "meldlayer", label: "Meld: Show or Hide a Layer", note: "", fields: &[
        f("layer", "Layer", "mlayer", "", ""),
        f("scene", "In Scene", "mscene", "", "Leave it empty to use the current scene."),
        pick("what", "", SHOW_HIDE, "toggle", ""),
    ] },
    Kind { id: "meldeffect", label: "Meld: Effect On or Off", note: "", fields: &[
        f("effect", "Effect", "meffect", "", ""),
        f("layer", "On Layer", "mlayer", "", ""),
        f("scene", "In Scene", "mscene", "", "Leave it empty to use the current scene."),
        pick("what", "", ON_OFF_TOGGLE, "toggle", ""),
    ] },
    Kind { id: "meldmute", label: "Meld: Mute or Unmute", note: "", fields: &[f("track", "Audio Track", "mtrack", "", ""), pick("what", "", MUTE, "toggle", "")] },
    Kind { id: "meldstream", label: "Meld: Streaming", note: "", fields: &[pick("what", "", START_STOP, "toggle", "")] },
    Kind { id: "meldrecord", label: "Meld: Recording", note: "", fields: &[pick("what", "", START_STOP, "toggle", "")] },
    Kind { id: "meldclip", label: "Meld: Record a Clip", note: "Of what just happened.", fields: &[f("seconds", "Length", "number", "30", "Seconds, up to 90. 0 for as long as it can.")] },
    Kind { id: "meldshot", label: "Meld: Screenshot", note: "", fields: &[f("vertical", "Vertical", "toggle", "false", "Use the vertical canvas instead.")] },
    Kind { id: "meldwidget", label: "Meld: Widget Event", note: "Meld's own widgets: confetti, its wheel, its counter and timers.", fields: &[
        pick("event", "Event", MELD_EVENTS, "CONFETTIPOP_TRIGGER", ""),
        f("seconds", "Seconds", "number", "60", "For Subathon Timer: Add Time."),
    ] },
    // (Streamlabs Desktop's: its Remote Control on, in the Suite's Connections)
    Kind { id: "slobsscene", label: "Streamlabs: Switch Scene", note: "", fields: &[f("scene", "Scene", "sscene", "", "Pick it, or type its name as Streamlabs shows it.")] },
    Kind { id: "slobssource", label: "Streamlabs: Show or Hide", note: "", fields: &[
        f("source", "Source", "ssource", "", ""),
        f("scene", "In Scene", "sscene", "", "Leave it empty to use the current scene."),
        pick("show", "", SHOW_HIDE, "toggle", ""),
    ] },
    Kind { id: "slobsmute", label: "Streamlabs: Mute or Unmute", note: "", fields: &[f("source", "Audio", "ssource", "", ""), pick("what", "", MUTE, "toggle", "")] },
    Kind { id: "slobsstream", label: "Streamlabs: Streaming", note: "", fields: &[pick("what", "", START_STOP, "toggle", "")] },
    Kind { id: "slobsrecord", label: "Streamlabs: Recording", note: "", fields: &[pick("what", "", START_STOP, "toggle", "")] },
    Kind { id: "slobsreplay", label: "Streamlabs: Save the Replay", note: "The replay buffer in Streamlabs needs to be running.", fields: &[] },
    Kind { id: "spin", label: "Spin the Wheel", note: "A free spin, for whoever started the action. You set the prizes in Stream Suite > Spin the Wheel.", fields: &[] },
    Kind { id: "hypeadd", label: "Add Hype", note: "Fills the hype meter by this much. A level's 100 unless you've changed it.", fields: &[f("amount", "Amount", "number", "20", "")] },
    Kind { id: "tune", label: "Start Name That Tune", note: "A round on what's playing now: chat guesses its name or artist. It's set up in the Suite's Name That Tune.", fields: &[] },
    Kind { id: "emoterain", label: "Make It Rain Emotes", note: "A burst of the latest emotes on the Emote Rain widget.", fields: &[] },
    Kind { id: "groupstate", label: "Turn a Group On or Off", note: "Every action in the group at once. Give actions a group next to their name.", fields: &[
        f("group", "Group", "text", "", "The group's name."),
        pick("what", "", GROUP_DO, "on", ""),
    ] },
    Kind { id: "keys", label: "Press Keys", note: "As if you'd pressed them, in whatever window is in front.", fields: &[
        f("keys", "Keys", "text", "Ctrl+Shift+F1", "Ctrl, Shift, Alt or Win, with + between, and a key (F1 to F24, A to Z, 0 to 9, Space, Enter, PageUp...)."),
    ] },
    Kind { id: "open", label: "Open a File or Web Address", note: "A program, a file or a web page, as if you'd double-clicked it. Chat can't change what it opens.", fields: &[
        f("target", "Open", "text", "https://", "A web address, or a file's or program's whole place, like C:\\Games\\game.exe."),
        f("args", "With", "text", "", "For a program: what to start it with. Most need nothing."),
    ] },
    Kind { id: "note", label: "A Note", note: "Does nothing. It's a note for you to read. Steps from a restored backup that couldn't be brought over are kept as notes.", fields: &[f("text", "Note", "text", "", "")] },
    Kind { id: "status", label: "Show in OmniPulse", note: "On OmniPulse's status line: for trying an action out.", fields: &[f("text", "Text", "text", "%user% used it.", "")] },
];

/// A trigger or a step as its menu lists it: its category, its name there, which kind it is, and what it's set
/// to when picked ("Twitch > Channel Points Reward": A Channel Event, its event a reward, on Twitch)
pub struct MenuItem { pub cat: &'static str, pub label: String, pub id: &'static str, pub preset: Value }

fn item(cat: &'static str, label: &str, id: &'static str, preset: Value) -> MenuItem { MenuItem { cat, label: label.to_string(), id, preset } }

/// (an event's name for a menu: "A Follow" as "Follow")
fn bare(label: &str) -> String { label.strip_prefix("A ").or_else(|| label.strip_prefix("An ")).unwrap_or(label).to_string() }

/// What can start an action, by where it comes from
pub fn trigger_menu() -> Vec<MenuItem> {
    let mut m = vec![
        item("Chat", "A Chat Command", "command", json!({})),
        item("Chat", "A Chat Message", "message", json!({})),
        item("Chat", "A Rule Broken", "filter", json!({})),
        item("Chat", "An Emote Combo", "combo", json!({})),
    ];
    // (the Suite's fun: its own events, any platform)
    const FUN: [&str; 7] = ["hypelevel", "wheel", "voteskip", "tunewin", "suitetrain", "suitetrainend", "gamewon"];
    for (e, l) in EVENTS.iter().filter(|e| e.0 != "donation" && !FUN.contains(&e.0)) { m.push(item("Twitch", &bare(l), "event", json!({ "event": e, "from": "twitch" }))); }
    for (e, l) in EVENTS.iter().filter(|e| FUN.contains(&e.0)) { m.push(item("Fun", &bare(l), "event", json!({ "event": e, "from": "any" }))); }
    for (e, l) in [("follow", "Follow"), ("sub", "New Sub"), ("resub", "Resub"), ("gift", "Gifted Subs"), ("raid", "Host"), ("reward", "Channel Points Reward"), ("online", "Going Live"), ("offline", "Going Offline")] {
        m.push(item("Kick", l, "event", json!({ "event": e, "from": "kick" })));
    }
    for (e, l) in [("follow", "Follow"), ("sub", "New Sub"), ("gift", "Gifted Subs"), ("raid", "Raid or Host"), ("reward", "Channel Points Reward"), ("online", "Going Live"), ("offline", "Going Offline")] {
        m.push(item("Twitch or Kick", l, "event", json!({ "event": e, "from": "any" })));
    }
    m.push(item("Donations", "Streamlabs or StreamElements", "event", json!({ "event": "donation", "from": "any" })));
    m.push(item("Donations", "Twitch Charity", "event", json!({ "event": "charity", "from": "twitch" })));
    // (streaming software: whichever's connected, or one of them)
    for (w, l) in OBS_WHEN { m.push(item("Streaming Software", l, "obs", json!({ "when": w, "app": "any" }))); }
    for (cat, app) in [("OBS", "obs"), ("Meld Studio", "meld"), ("Streamlabs Desktop", "slobs"), ("Aitum (in OBS)", "aitum")] {
        for (w, l) in OBS_WHEN { m.push(item(cat, l, "obs", json!({ "when": w, "app": app }))); }
    }
    m.push(item("OmniPulse", "A Song Starting", "song", json!({ "when": "start" })));
    m.push(item("OmniPulse", "A Song Requested", "song", json!({ "when": "request" })));
    m.push(item("OmniPulse", "A Web Address", "web", json!({})));
    m.push(item("OmniPulse", "Only When Run", "manual", json!({})));
    m.push(item("This PC", "A Hotkey", "hotkey", json!({})));
    m.push(item("This PC", "A Program Starting", "process", json!({ "when": "start" })));
    m.push(item("This PC", "A Program Closing", "process", json!({ "when": "stop" })));
    m.push(item("This PC", "A File Changing", "file", json!({})));
    m.push(item("This PC", "A Controller Button", "pad", json!({})));
    for (w, l) in WL_WHEN { m.push(item("Elgato Wave Link", l, "wavelink", json!({ "when": w }))); }
    m.push(item("This PC", "A MIDI Message", "midi", json!({})));
    m.push(item("This PC", "A Voice Command", "voice", json!({})));
    m.push(item("Timers", "Every Few Minutes", "timer", json!({})));
    m.push(item("Timers", "Each Viewer, Every Few Minutes", "presence", json!({})));
    m.push(item("Timers", "At a Set Time", "clock", json!({})));
    m
}

/// What an action can do, by what it's for
pub fn step_menu() -> Vec<MenuItem> {
    let cats: &[(&'static str, &[&'static str])] = &[
        ("Chat", &["say", "random", "announce", "delete", "timeout", "ban", "shoutout", "chatmode", "role", "permit"]),
        ("Viewer Queue", &["vqueue"]),
        ("Logic", &["ifblock", "else", "endif", "if", "repeat", "endrepeat", "eachline", "endeachline", "randomblock", "endrandom", "wait", "stop", "run", "groupstate", "queue", "queuestate", "note"]),
        ("Variables", &["setvar", "addvar", "math", "randomnum", "text", "userinfo"]),
        ("Twitch and Kick", &["title", "game", "marker", "clip", "randomclip", "poll", "pollend", "predict", "predictend", "reward", "ad", "raid"]),
        ("OBS", &["obsscene", "smartscene", "obssource", "obstext", "obsmute", "obsfilter", "obsmedia", "obsbrowser", "obsreplay", "obsshot", "obsrecord", "obsstream", "obsraw", "aitum", "aitumsource"]),
        ("VTube Studio", &["vtshotkey", "vtsexpression", "vtsmodel", "vtsraw"]),
        ("Elgato Wave Link", &["wlmonitor", "wlchannel", "wlmix", "wlinput", "wleffect", "wloutput", "wladdapp", "wlsound", "wlinfo", "wlraw"]),
        ("Meld Studio", &["meldscene", "meldlayer", "meldeffect", "meldmute", "meldstream", "meldrecord", "meldclip", "meldshot", "meldwidget"]),
        ("Streamlabs Desktop", &["slobsscene", "slobssource", "slobsmute", "slobsstream", "slobsrecord", "slobsreplay"]),
        ("OmniPulse", &["request", "wrongsong", "nowplaying", "skip", "playpause", "alert", "overlay", "speak", "sound", "status", "credits"]),
        ("Points and Games", &["points", "pointsgive", "pointscheck", "gamble", "slots", "duel", "heist", "trivia", "strike", "quote", "quoteadd", "giveenter", "givepick", "chatgames"]),
        ("Fun", &["spin", "hypeadd", "emoterain", "tune"]),
        ("Lights (WIP)", &["lights"]),
        ("This PC and the Web", &["keys", "open", "readfile", "writefile", "fetch", "midiout", "discord"]),
    ];
    let mut m = Vec::new();
    for (cat, ids) in cats {
        for id in *ids {
            let Some(k) = STEPS.iter().find(|k| k.id == *id) else { continue };
            m.push(item(cat, k.label.strip_prefix("OBS: ").unwrap_or(k.label), k.id, json!({})));
        }
    }
    m
}

/// The menu item a trigger or step is: of its kind, the one whose presets it matches most of
pub fn menu_find<'a>(menu: &'a [MenuItem], v: &Value) -> Option<&'a MenuItem> {
    let id = v["type"].as_str().unwrap_or("");
    menu.iter().filter(|m| m.id == id)
        .filter(|m| m.preset.as_object().is_none_or(|p| p.iter().all(|(k, x)| v.get(k).is_some_and(|y| y == x) || ((k == "from" || k == "app") && x == "any" && v[k].is_null()))))
        .max_by_key(|m| m.preset.as_object().map_or(0, |p| p.len()))
}

/// The menus' sections for what you don't use, left out (Mix It Up's hiding of platforms' actions and events):
/// Kick, Meld Studio, Streamlabs Desktop and OBS until they're switched on; Twitch when you use Kick without
/// it. `set`: the chatbot's settings. Actions that have them already keep them, as they are
pub fn hidden_cats(set: &Value) -> Vec<&'static str> {
    let on = |k: &str| set[k].as_bool() == Some(true) || set[k].as_str() == Some("true");
    let mut out = Vec::new();
    if !on("kickOn") { out.push("Kick"); }
    if on("kickOn") && set["login"].as_str().unwrap_or("").is_empty() { out.push("Twitch"); }
    if !on("obsOn") { out.push("OBS"); out.push("Aitum (in OBS)"); }
    if !on("meldOn") { out.push("Meld Studio"); }
    if !on("slobsOn") { out.push("Streamlabs Desktop"); }
    if !on("vtsOn") { out.push("VTube Studio"); }
    if !on("wlOn") { out.push("Elgato Wave Link"); }
    if !on("obsOn") && !on("meldOn") && !on("slobsOn") { out.push("Streaming Software"); }
    out
}

/// A step and, if it opens a block (If, Repeat, Pick, For Each Line), every step to its end, nested ones too
pub fn step_block(steps: &[Value], i: usize) -> Vec<Value> {
    let Some(first) = steps.get(i) else { return Vec::new() };
    let close = |t: &str| match t { "ifblock" => Some("endif"), "repeat" => Some("endrepeat"), "randomblock" => Some("endrandom"), "eachline" => Some("endeachline"), _ => None };
    let Some(end) = close(first["type"].as_str().unwrap_or("")) else { return vec![first.clone()] };
    let open = first["type"].as_str().unwrap_or("").to_string();
    let mut depth = 0;
    for (j, st) in steps.iter().enumerate().skip(i) {
        let t = st["type"].as_str().unwrap_or("");
        if t == open { depth += 1; }
        if t == end { depth -= 1; if depth == 0 { return steps[i..=j].to_vec(); } }
    }
    // (left open: to the last step, as it runs)
    steps[i..].to_vec()
}

pub fn kind_of(list: &'static [Kind], id: &str) -> Option<&'static Kind> {
    list.iter().find(|k| k.id == id)
}

/// Its fields that matter as it's set now: a reward's only for a reward, and its other platforms' command only once
/// that's on
pub fn shown(k: &'static Kind, v: &Value) -> Vec<&'static Field> {
    let on = |x: &Value| x.as_bool() == Some(true) || x.as_str() == Some("true");
    k.fields.iter().filter(|fl| k.id != "event" || match fl.key {
        "reward" | "rewardid" | "alt" => v["event"] == "reward",
        "altcommand" | "altcost" => v["event"] == "reward" && on(&v["alt"]),
        "min" => v["event"] != "reward",
        _ => true,
    }).collect()
}

/// A reward just opened to other platforms: a command from its name and its own price, for what's not been filled in.
/// `taken`: commands other actions have
pub fn alt_fill(t: &mut Value, cost: i64, taken: &[String]) {
    if t["alt"].as_bool() != Some(true) { return; }
    let name: String = t["reward"].as_str().unwrap_or("").to_lowercase().chars().filter(|c| c.is_alphanumeric()).take(24).collect();
    if t["altcommand"].as_str().unwrap_or("").trim().is_empty() && !name.is_empty() {
        let plain = format!("!{name}");
        t["altcommand"] = json!(if taken.contains(&plain) { format!("!redeem{name}") } else { plain });
    }
    if cost > 0 && t["altcost"].as_f64().is_none_or(|n| n == 500.0) { t["altcost"] = json!(cost); }
}

/// Every command the actions answer to, and the ones built in
pub fn commands_of(list: &[Value]) -> Vec<String> {
    let mut out: Vec<String> = ["!sr", "!request", "!song", "!wrongsong", "!skip", "!spin", "!tune", "!credits", "!quote", "!addquote", "!timer"].map(String::from).to_vec();
    for t in list.iter().map(|a| &a["trigger"]) {
        for k in ["command", "aliases", "altcommand"] { out.extend(t[k].as_str().unwrap_or("").split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty())); }
    }
    out
}

/// A trigger's or a step's defaults, as JSON (its type and each field's default)
pub fn defaults(list: &'static [Kind], id: &str) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!(id));
    if let Some(k) = kind_of(list, id) {
        for fl in k.fields {
            let v = match fl.kind {
                "toggle" => json!(fl.default == "true"),
                "number" => fl.default.parse::<f64>().map(|n| json!(n)).unwrap_or(json!(0)),
                _ => json!(fl.default),
            };
            m.insert(fl.key.into(), v);
        }
    }
    Value::Object(m)
}

/// New Action's blank starts, by what sets the action off: (the trigger, its name, what it's for)
pub const STARTERS: &[(&str, &str, &str)] = &[
    ("command", "A Chat Command", "Someone types !something in chat."),
    ("event", "A Channel Event", "A follow, sub, bits, raid, reward or donation."),
    ("timer", "Every Few Minutes", "It runs by itself, on a timer."),
    ("message", "A Chat Message", "A message with a word or phrase in it."),
    ("hotkey", "A Hotkey", "A keyboard shortcut, from anywhere."),
    ("process", "A Program Starting", "A game or app opens on this PC."),
    ("file", "A File Changing", "A file in a folder is added, changed or removed."),
    ("song", "The Music", "A song starts, or one is requested."),
    ("obs", "Streaming Software", "A scene changes, or you go live."),
    ("manual", "Only When Run", "From Run Now, or from another action."),
];

/// A blank action that one of them starts
pub fn starter(i: usize) -> Option<Value> {
    let id = STARTERS.get(i)?.0;
    Some(json!({ "name": "New Action", "on": true, "trigger": defaults(TRIGGERS, id), "steps": [] }))
}

/// New Action's page: each template under its heading, in plain words: (its number in templates(), heading, name, what it does)
pub fn gallery() -> Vec<(usize, &'static str, &'static str, String)> {
    let told: &[(&str, &str, &str)] = &[
        ("A Command That Answers", "Chat and Commands", "Someone types !hello, and the bot replies."),
        ("A Counter (!deaths)", "Chat and Commands", "Your mods type !deaths, and it counts up and says the total."),
        ("A !clip Command", "Chat and Commands", "Chat types !clip, and it makes a clip and posts its link."),
        ("Quotes (!quote and !addquote)", "Chat and Commands", "!quote says one of your saved quotes."),
        ("Add Quotes (!addquote)", "Chat and Commands", "Your mods save a new quote with !addquote."),
        ("Shout Out on !so", "Chat and Commands", "!so and a name gives that streamer a shout-out."),
        ("A Reminder Every 15 Minutes", "Chat and Commands", "Posts a message in chat by itself, every so often."),
        ("Uptime (!uptime)", "Chat and Commands", "!uptime says how long you've been live."),
        ("Magic 8-Ball (!8ball)", "Chat and Commands", "Ask it a question, and it answers from a list you can change."),
        ("Cheer an Emote Combo", "Chat and Commands", "Cheers when several viewers in a row send the same emote."),
        ("Allow a Link (!permit)", "Keeping Chat Clean", "Your mods let one viewer post a link for a minute, past No Links in Chat."),
        ("Viewer Queue: Join (!join)", "Viewer Queue", "Viewers line up to play with you. Change !join to any word you like."),
        ("Viewer Queue: Leave (!leave)", "Viewer Queue", "A viewer takes themselves out of the queue."),
        ("Viewer Queue: Show It (!queue)", "Viewer Queue", "Says who's waiting, in order."),
        ("Viewer Queue: Take the Next (!next)", "Viewer Queue", "You or your mods take the next viewer off the front."),
        ("Thank New Followers", "Thank-Yous and Welcomes", "Says thanks in chat when someone follows."),
        ("Thank Subs", "Thank-Yous and Welcomes", "Says thanks in chat when someone subscribes."),
        ("Thank Bits", "Thank-Yous and Welcomes", "Says thanks in chat for bits, with how many."),
        ("Thank Donations", "Thank-Yous and Welcomes", "Says thanks in chat for a tip or donation."),
        ("Welcome Raiders", "Thank-Yous and Welcomes", "Welcomes a raid and shouts out who brought it."),
        ("Greet First-Time Chatters", "Thank-Yous and Welcomes", "Welcomes someone the first time they ever chat."),
        ("Entrance Greeting", "Thank-Yous and Welcomes", "Greets your regulars the first time they chat each stream."),
        ("Thank Whoever Requests a Song", "Thank-Yous and Welcomes", "Tells a viewer their song is in the queue."),
        ("No Links in Chat", "Keeping Chat Clean", "Deletes messages with links, and says why."),
        ("No Banned Words", "Keeping Chat Clean", "Deletes messages with words you choose, with a short time-out."),
        ("Points (!points)", "Points and Games", "Viewers check how many points they have."),
        ("A Giveaway (!enter)", "Points and Games", "Viewers type !enter to join your giveaway."),
        ("Pick a Giveaway Winner (!winner)", "Points and Games", "You type !winner, and it draws one."),
        ("Slots", "Points and Games", "Viewers bet points on a spin."),
        ("Gamble", "Points and Games", "Viewers bet points on a roll."),
        ("Duel", "Points and Games", "Two viewers bet points against each other."),
        ("Heist", "Points and Games", "Chat pools its points for a heist."),
        ("Trivia", "Points and Games", "A question in chat, with points for the first right answer."),
        ("Show a Camera on a Reward", "Your Stream", "A channel reward shows a source in OBS for 30 seconds."),
        ("Automatic Category Switching", "Your Stream", "Opening a game sets your stream's category to it."),
    ];
    let mut v: Vec<(usize, &'static str, &'static str, String)> = templates().into_iter().enumerate().skip(1).map(|(i, (name, a))| match told.iter().find(|t| t.0 == name) {
        Some(t) => (i, t.1, name, t.2.to_string()),
        None => (i, "More", name, summary(&a)),
    }).collect();
    // (in the headings' order above, each heading's as templates() has them)
    let at = |g: &str| told.iter().position(|t| t.1 == g).unwrap_or(usize::MAX);
    v.sort_by_key(|x| (at(x.1), x.0));
    v
}

/// A new action from a template: (its label in New Action's list, the action)
pub fn templates() -> Vec<(&'static str, Value)> {
    let step = |id: &str, set: Value| { let mut d = defaults(STEPS, id); if let (Some(o), Some(s)) = (d.as_object_mut(), set.as_object()) { for (k, v) in s { o.insert(k.clone(), v.clone()); } } d };
    let trig = |id: &str, set: Value| { let mut d = defaults(TRIGGERS, id); if let (Some(o), Some(s)) = (d.as_object_mut(), set.as_object()) { for (k, v) in s { o.insert(k.clone(), v.clone()); } } d };
    let act = |name: &str, t: Value, steps: Vec<Value>| json!({ "name": name, "on": true, "trigger": t, "steps": steps });
    vec![
        ("Start From Scratch", act("New Action", trig("command", json!({ "command": "!new" })), vec![])),
        ("A Command That Answers", act("Hello", trig("command", json!({ "command": "!hello" })), vec![step("say", json!({ "text": "Hi %user%!" }))])),
        ("Thank New Followers", act("Thank Followers", trig("event", json!({ "event": "follow" })), vec![step("say", json!({ "text": "Thanks for the follow, %user%!", "reply": false }))])),
        ("Thank Subs", act("Thank Subs", trig("event", json!({ "event": "sub" })), vec![step("say", json!({ "text": "Thank you for subscribing, %user%!", "reply": false }))])),
        ("Thank Bits", act("Thank Bits", trig("event", json!({ "event": "bits" })), vec![step("say", json!({ "text": "Thanks for the %amount% bits, %user%!", "reply": false }))])),
        ("Thank Donations", act("Thank Donations", trig("event", json!({ "event": "donation" })), vec![step("say", json!({ "text": "Thank you for the %amount% %currency%, %user%!", "reply": false }))])),
        ("Welcome Raiders", act("Welcome Raiders", trig("event", json!({ "event": "raid" })), vec![
            step("say", json!({ "text": "Welcome, raiders! Go and check out %user%.", "reply": false })),
            step("shoutout", json!({ "who": "%user%" })),
        ])),
        ("A Reminder Every 15 Minutes", act("Reminder", trig("timer", json!({})), vec![step("say", json!({ "text": "Remember to drink some water!", "reply": false }))])),
        ("A Counter (!deaths)", act("Deaths", trig("command", json!({ "command": "!deaths", "who": "mods" })), vec![
            step("addvar", json!({ "name": "deaths" })),
            step("say", json!({ "text": "Deaths so far: %var:deaths%" })),
        ])),
        ("Thank Whoever Requests a Song", act("Request Thanks", trig("song", json!({ "when": "request" })), vec![step("say", json!({ "text": "Thanks %user%, %song% is in the queue.", "reply": false }))])),
        ("Greet First-Time Chatters", act("First Message", trig("event", json!({ "event": "firstmsg" })), vec![step("say", json!({ "text": "Welcome to the stream, %user%!" }))])),
        ("Entrance Greeting", act("Entrance Greeting", trig("event", json!({ "event": "firstwords", "users": "" })), vec![step("say", json!({ "text": "Welcome back, %user%!", "reply": false }))])),
        ("A !clip Command", act("Clip", trig("command", json!({ "command": "!clip", "cooldown": 60 })), vec![step("clip", json!({})), step("say", json!({ "text": "Clipped: %clip%" }))])),
        ("Show a Camera on a Reward", act("Camera", trig("event", json!({ "event": "reward", "reward": "Show the Cam" })), vec![step("obssource", json!({ "source": "Camera", "show": "show", "for": 30 }))])),
        ("No Links in Chat", act("No Links", trig("filter", json!({ "rule": "links" })), vec![step("delete", json!({})), step("say", json!({ "text": "@%user%, no links in chat please.", "reply": false }))])),
        ("No Banned Words", act("Banned Words", trig("filter", json!({ "rule": "words", "words": "word1, word2", "exempt": "mods" })), vec![step("delete", json!({})), step("timeout", json!({ "seconds": 60, "reason": "A banned word" }))])),
        ("Quotes (!quote and !addquote)", act("Quote", trig("command", json!({ "command": "!quote" })), vec![step("quote", json!({})), step("say", json!({ "text": "%quote%" }))])),
        ("Add Quotes (!addquote)", act("Add Quote", trig("command", json!({ "command": "!addquote", "who": "mods" })), vec![step("quoteadd", json!({})), step("say", json!({ "text": "Quote #%quotenumber% added." }))])),
        ("Points (!points)", act("Points", trig("command", json!({ "command": "!points" })), vec![step("say", json!({ "text": "%user%, you have %points% %pointsname%." }))])),
        ("A Giveaway (!enter)", act("Enter", trig("command", json!({ "command": "!enter", "cooldown": 0, "usercooldown": 5 })), vec![step("giveenter", json!({}))])),
        ("Pick a Giveaway Winner (!winner)", act("Winner", trig("command", json!({ "command": "!winner", "who": "you" })), vec![step("givepick", json!({})), step("say", json!({ "text": "And the winner, of %entries%, is... %winner%!", "reply": false }))])),
        // (a game opened on this PC: your category changed to it on Twitch and Kick, and chat told. One for each game:
        // duplicate it, and change the program's name and the category)
        ("Automatic Category Switching", { let mut a = act("Category > Your Game", trig("process", json!({ "name": "yourgame" })), vec![
            step("game", json!({ "text": "Your Game", "where": "both" })),
            step("say", json!({ "text": "Game Changed > Your Game", "reply": false, "where": "both" })),
        ]); a["group"] = json!("Automatic Category Switching"); a }),
        ("Slots", act("Slots", trig("command", json!({ "command": "!slots", "cooldown": 0 })), vec![defaults(STEPS, "slots")])),
        ("Gamble", act("Gamble", trig("command", json!({ "command": "!gamble", "cooldown": 0 })), vec![defaults(STEPS, "gamble")])),
        ("Duel", act("Duel", trig("command", json!({ "command": "!duel", "cooldown": 0 })), vec![defaults(STEPS, "duel")])),
        ("Heist", act("Heist", trig("command", json!({ "command": "!heist", "cooldown": 0, "usercooldown": 0 })), vec![defaults(STEPS, "heist")])),
        ("Trivia", act("Trivia", trig("command", json!({ "command": "!trivia", "who": "mods" })), vec![defaults(STEPS, "trivia")])),
        ("Uptime (!uptime)", act("Uptime", trig("command", json!({ "command": "!uptime" })), vec![
            step("ifblock", json!({ "left": "%uptime%", "test": "is", "right": "offline" })),
            step("say", json!({ "text": "The stream isn't live right now." })),
            step("else", json!({})),
            step("say", json!({ "text": "Live for %uptime%." })),
            step("endif", json!({})),
        ])),
        ("Allow a Link (!permit)", act("Permit", trig("command", json!({ "command": "!permit", "who": "mods" })), vec![
            step("if", json!({ "left": "%input0%", "test": "notempty" })),
            step("permit", json!({})),
            step("say", json!({ "text": "%input0%, you can post one link in the next minute.", "reply": false })),
        ])),
        ("Magic 8-Ball (!8ball)", { let mut a = act("8-Ball", trig("command", json!({ "command": "!8ball", "aliases": "!ask" })), vec![step("say", json!({ "text": "\u{1f3b1} %answers%" }))]);
            a["lists"] = json!([{ "name": "answers", "per": "", "items": ["It is certain.", "Without a doubt.", "Yes, definitely.", "Most likely.", "Signs point to yes.", "Ask again later.", "Better not tell you now.", "Cannot predict now.", "Don't count on it.", "My sources say no.", "Very doubtful.", "Outlook not so good."] }]); a }),
        // (the Viewer Queue: four actions in one group; change any command's word to your own)
        ("Viewer Queue: Join (!join)", { let mut a = act("Join the Queue", trig("command", json!({ "command": "!join", "cooldown": 0, "usercooldown": 5 })), vec![
            step("vqueue", json!({ "do": "join" })),
            step("ifblock", json!({ "left": "%queueresult%", "test": "is", "right": "joined" })),
            step("say", json!({ "text": "You're in the queue, at number %position%." })),
            step("endif", json!({})),
            step("ifblock", json!({ "left": "%queueresult%", "test": "is", "right": "already" })),
            step("say", json!({ "text": "You're already in the queue, at number %position%." })),
            step("endif", json!({})),
            step("ifblock", json!({ "left": "%queueresult%", "test": "is", "right": "closed" })),
            step("say", json!({ "text": "The queue's closed right now." })),
            step("endif", json!({})),
            step("ifblock", json!({ "left": "%queueresult%", "test": "is", "right": "full" })),
            step("say", json!({ "text": "The queue's full right now." })),
            step("endif", json!({})),
        ]); a["group"] = json!("Viewer Queue"); a }),
        ("Viewer Queue: Leave (!leave)", { let mut a = act("Leave the Queue", trig("command", json!({ "command": "!leave", "cooldown": 0, "usercooldown": 5 })), vec![
            step("vqueue", json!({ "do": "leave" })),
            step("ifblock", json!({ "left": "%queueresult%", "test": "is", "right": "left" })),
            step("say", json!({ "text": "You've left the queue." })),
            step("endif", json!({})),
        ]); a["group"] = json!("Viewer Queue"); a }),
        ("Viewer Queue: Show It (!queue)", { let mut a = act("Show the Queue", trig("command", json!({ "command": "!queue", "cooldown": 10 })), vec![
            step("vqueue", json!({ "do": "list" })),
            step("say", json!({ "text": "In the queue (%queuelength%): %queue%" })),
        ]); a["group"] = json!("Viewer Queue"); a }),
        ("Viewer Queue: Take the Next (!next)", { let mut a = act("Next From the Queue", trig("command", json!({ "command": "!next", "who": "mods", "cooldown": 0 })), vec![
            step("vqueue", json!({ "do": "next" })),
            step("say", json!({ "text": "Up next: %picked%!", "reply": false })),
        ]); a["group"] = json!("Viewer Queue"); a }),
        ("Cheer an Emote Combo", act("Emote Combo", trig("combo", json!({})), vec![step("say", json!({ "text": "%combo%x %emote% combo!", "reply": false }))])),
        ("Shout Out on !so", act("Shout Out", trig("command", json!({ "command": "!so", "who": "mods" })), vec![
            step("if", json!({ "left": "%input0%", "test": "notempty" })),
            step("say", json!({ "text": "Go and check out %input0%!", "reply": false })),
            step("shoutout", json!({ "who": "%input0%" })),
        ])),
    ]
}

/// The old way's commands ("!name = its reply; ..."), as actions: each a command that answers
pub fn from_commands(text: &str) -> Vec<Value> {
    text.split(';').filter_map(|pair| {
        let (name, reply) = pair.split_once('=')?;
        let name = name.trim().to_lowercase();
        if !name.starts_with('!') || reply.trim().is_empty() { return None; }
        let mut t = defaults(TRIGGERS, "command");
        t["command"] = json!(name);
        t["cooldown"] = json!(0);
        t["usercooldown"] = json!(3);
        let mut s = defaults(STEPS, "say");
        s["text"] = json!(reply.trim().replace("{user}", "%user%").replace("{args}", "%rawInput%"));
        Some(json!({ "name": name, "on": true, "trigger": t, "steps": [s] }))
    }).collect()
}

fn label(options: &[(&str, &str)], v: &str) -> String {
    options.iter().find(|o| o.0 == v).map(|o| o.1.to_string()).unwrap_or_else(|| v.to_string())
}

/// A program's trigger: when it opens, or when it closes
pub const PROCESS_WHEN: &[(&str, &str)] = &[("start", "It Starts"), ("stop", "It Closes")];

/// A file's trigger: which changes set it off
pub const FILE_CHANGES: &[(&str, &str)] = &[("any", "Added, Changed or Removed"), ("added", "Added"), ("changed", "Changed"), ("removed", "Removed")];

/// An action in a line, for the list: what starts it, and how many steps it takes
/// (a reward opened to other platforms: " or !hydrate")
pub fn alt_words(t: &Value) -> String {
    let c = t["altcommand"].as_str().unwrap_or("").trim();
    if t["event"] == "reward" && t["alt"].as_bool() == Some(true) && !c.is_empty() { format!(" or {c}") } else { String::new() }
}

pub fn summary(a: &Value) -> String {
    let t = &a["trigger"];
    let s = |k: &str| t[k].as_str().unwrap_or("").to_string();
    let when = match t["type"].as_str().unwrap_or("") {
        "command" => format!("When someone types {}", s("command")),
        "message" => format!("When a message {} \u{201c}{}\u{201d}", label(MATCH, &s("match")).to_lowercase(), s("text")),
        "event" => format!("On {}{}", label(EVENTS, &s("event")).to_lowercase(), alt_words(t)),
        "timer" => format!("Every {} minutes", t["minutes"].as_f64().unwrap_or(15.0)),
        "song" => if s("when") == "request" { "When a song is requested".into() } else { "When a song starts".into() },
        "obs" => format!("When OBS: {}", label(OBS_WHEN, &s("when")).to_lowercase()),
        "combo" => format!("When {} viewers in a row send the same emote", t["count"].as_f64().unwrap_or(5.0)),
        "presence" => format!("Each viewer, every {} minutes", t["minutes"].as_f64().unwrap_or(10.0)),
        "hotkey" => format!("On {}", s("keys")),
        "process" => format!("When {} {}", if s("name").is_empty() { "a program".to_string() } else { s("name") }, if s("when") == "stop" { "closes" } else { "starts" }),
        "file" => format!("When a file in {} is {}", if s("folder").is_empty() { "a folder".to_string() } else { s("folder") }, if s("change").is_empty() || s("change") == "any" { "added, changed or removed".to_string() } else { label(FILE_CHANGES, &s("change")).to_lowercase() }),
        "web" => format!("When its address is called{}", if s("name").is_empty() { String::new() } else { format!(" ({})", s("name")) }),
        "filter" => format!("When a message has {}", label(RULES, &s("rule")).to_lowercase()),
        _ => "Only when run".into(),
    };
    let n = a["steps"].as_array().map(|l| l.len()).unwrap_or(0);
    format!("{when} \u{b7} {}", if n == 1 { "1 step".to_string() } else { format!("{n} steps") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reward_opens_to_other_platforms() {
        let k = kind_of(TRIGGERS, "event").unwrap();
        let keys = |t: &Value| shown(k, t).iter().map(|f| f.key).collect::<Vec<_>>();
        let mut t = defaults(TRIGGERS, "event");
        assert!(!keys(&t).iter().any(|x| x.starts_with("alt") || x.starts_with("reward")));
        t["event"] = json!("reward");
        assert!(keys(&t).contains(&"alt") && !keys(&t).contains(&"altcommand"));
        t["alt"] = json!(true);
        assert!(keys(&t).contains(&"altcommand") && keys(&t).contains(&"altcost"));
        // (its command and price from the reward; one that's taken gets another; what's typed is left alone)
        t["reward"] = json!("Hydrate Now!");
        let mut u = t.clone();
        alt_fill(&mut t, 300, &[]);
        assert_eq!((t["altcommand"].as_str(), t["altcost"].as_i64()), (Some("!hydratenow"), Some(300)));
        alt_fill(&mut u, 300, &commands_of(&[json!({ "trigger": t })]));
        assert_eq!(u["altcommand"], json!("!redeemhydratenow"));
        t["altcommand"] = json!("!drink"); t["altcost"] = json!(50);
        alt_fill(&mut t, 300, &[]);
        assert_eq!((t["altcommand"].as_str(), t["altcost"].as_i64()), (Some("!drink"), Some(50)));
        assert!(summary(&json!({ "trigger": t })).contains("or !drink"));
    }

    #[test]
    fn menus_leave_out_what_you_dont_use() {
        let none = hidden_cats(&json!({}));
        assert!(none.contains(&"Kick") && none.contains(&"Meld Studio") && none.contains(&"Streaming Software") && !none.contains(&"Twitch"));
        let kick_only = hidden_cats(&json!({ "kickOn": true, "obsOn": "true" }));
        assert!(kick_only.contains(&"Twitch") && !kick_only.contains(&"Kick") && !kick_only.contains(&"OBS") && !kick_only.contains(&"Streaming Software"));
        assert!(!hidden_cats(&json!({ "kickOn": true, "login": "me" })).contains(&"Twitch"));
    }

    #[test]
    fn a_copied_block_takes_its_steps_to_its_end() {
        let st = |t: &str| json!({ "type": t });
        let l = vec![st("say"), st("ifblock"), st("say"), st("repeat"), st("say"), st("endrepeat"), st("else"), st("say"), st("endif"), st("say")];
        assert_eq!(step_block(&l, 0).len(), 1);
        assert_eq!(step_block(&l, 1).len(), 8);
        assert_eq!(step_block(&l, 3).len(), 3);
        assert!(step_block(&l, 20).is_empty());
        // (an If left open: to the end)
        assert_eq!(step_block(&[st("ifblock"), st("say")], 0).len(), 2);
    }

    #[test]
    fn new_actions_page_has_every_template_under_a_heading() {
        let g = gallery();
        assert_eq!(g.len(), templates().len() - 1);
        assert!(g.iter().all(|x| x.1 != "More" && !x.3.is_empty()), "{:?}", g.iter().filter(|x| x.1 == "More").map(|x| x.2).collect::<Vec<_>>());
        assert_eq!(g[0].1, "Chat and Commands");
        for i in 0..STARTERS.len() { assert_eq!(starter(i).unwrap()["trigger"]["type"], STARTERS[i].0); }
    }

    #[test]
    fn every_kind_has_its_defaults() {
        for k in TRIGGERS.iter().chain(STEPS) {
            let d = defaults(if TRIGGERS.iter().any(|t| t.id == k.id) { TRIGGERS } else { STEPS }, k.id);
            assert_eq!(d["type"], json!(k.id));
            for fl in k.fields {
                assert!(d.get(fl.key).is_some(), "{} {}", k.id, fl.key);
                if fl.kind == "select" { assert!(fl.options.iter().any(|o| o.0 == fl.default), "{} {}", k.id, fl.key); }
            }
        }
    }

    #[test]
    fn the_old_commands_become_actions() {
        let a = from_commands("!discord = Join: https://x.y; !hi = Hi {user}, you said {args}; nonsense");
        assert_eq!(a.len(), 2);
        assert_eq!(a[1]["trigger"]["command"], json!("!hi"));
        assert_eq!(a[1]["steps"][0]["text"], json!("Hi %user%, you said %rawInput%"));
        assert!(summary(&a[0]).starts_with("When someone types !discord"));
    }

    #[test]
    fn every_step_is_in_one_menu_category_and_every_trigger_kind_in_one() {
        let steps = step_menu();
        for k in STEPS { assert_eq!(steps.iter().filter(|m| m.id == k.id).count(), 1, "{}", k.id); }
        let trig = trigger_menu();
        for k in TRIGGERS { assert!(trig.iter().any(|m| m.id == k.id), "{}", k.id); }
        // (a reward on Twitch: found as Twitch's)
        let t = json!({ "type": "event", "event": "reward", "from": "twitch" });
        let m = menu_find(&trig, &t).unwrap();
        assert_eq!((m.cat, m.label.as_str()), ("Twitch", "Channel Points Reward"));
    }

    #[test]
    fn templates_are_whole() {
        for (_, a) in templates() {
            assert!(kind_of(TRIGGERS, a["trigger"]["type"].as_str().unwrap()).is_some());
            for s in a["steps"].as_array().unwrap() { assert!(kind_of(STEPS, s["type"].as_str().unwrap()).is_some()); }
        }
    }
}
