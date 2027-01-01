//! Settings > App & Look > Single Monitor (WIP): OmniPulse over your game, for people with one screen. It
//! opens when you hold the mouse against the screen's edge, press its key or say its phrase, as a side panel (the
//! music, what's next, your scenes and stream buttons, chat), which grows into the whole app with the buttons beside it;
//! or as cards over the dimmed game. Chat and alerts can stay up while it's closed, clicks going through them. It's
//! off until it's switched on, and hidden from OBS and Meld unless you'd like it seen. Its windows are all app.slint's
//! OverlayWindow, each showing one part; what its keys do is the chatbot's (ovDo)

use crate::*;
use omnipulse_core::emotes::Piece;
use serde_json::{json, Map, Value};
use std::time::{Duration, Instant};

/// The keys there are: (id, its name, its icon). Your scenes and actions are added to these
pub const KEYS: &[(&str, &str, &str)] = &[
    ("mic", "Mute Mic", "mic"), ("clip", "Clip It", "clip"), ("marker", "Marker", "marker"), ("ad", "Run an Ad", "ad"), ("shoutout", "Shoutout", "shoutout"),
    ("replay", "Save Replay", "replay"), ("record", "Record", "record"), ("wheel", "Spin Wheel", "wheel"), ("add-game", "Add This Game", "add-game"),
];
/// The keys' ticks on its page
pub const KEY_TICKS: &str = "mic=Mute Mic|clip=Clip It|marker=Marker|ad=Run an Ad|shoutout=Shoutout|replay=Save Replay|record=Record|wheel=Spin Wheel|add-game=Add This Game";
pub const OPEN_KEY: &str = "Ctrl+Alt+O";

/// The overlay as it's set
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Opt { pub on: bool, pub edge: bool, pub left: bool, pub hold: u64, pub open_key: String, pub mic_key: String, pub seen: bool, pub not_in: Vec<String>, pub keys_off: String, pub acts: Vec<String>, pub mic: String, pub scenes: bool,
    pub cards: bool, pub wide_key: String, pub pins: Vec<String>, pub always: bool, pub spots: Value, pub voice: bool, pub say_up: String, pub say_down: String, pub see: u8,
    /// the parts taken off it and the ones added, how dark it goes behind it, the category page's shortcut, your notes, and
    /// whether the Suite's there for its own parts (chat, alerts, the stream's buttons)
    pub off: Vec<String>, pub extra: Vec<String>, pub dim: u8, pub cat_key: String, pub notes: String, pub suite: bool,
    /// the web page's address, how see-through it is, and its size
    pub web: String, pub web_see: u8, pub web_size: (i32, i32), pub smart: Vec<crate::smartscene::Smart> }

/// What's on it: all of it while it's open, and what's pinned while it's closed too
pub const PINS: &[(&str, &str)] = &[("chat", "Chat"), ("alerts", "Alerts"), ("music", "Music"), ("next", "Queue"), ("keys", "Stream Buttons"), ("lyrics", "Lyrics"), ("notes", "Notes"), ("web", "Web Page"), ("clock", "Clock"), ("live", "Stream Time")];
/// The ones that are added, not there from the start; and the ones that are the Suite's
const EXTRAS: [&str; 5] = ["clock", "live", "lyrics", "notes", "web"];
const SUITE_PARTS: [&str; 4] = ["chat", "alerts", "keys", "live"];
/// What each is, for the picker and its page
pub fn about(part: &str) -> &'static str {
    match part {
        "chat" => "Your chat, and a box to reply in.", "alerts" => "Follows, subs, bits and raids as they happen.", "music" => "What's playing, with its controls.", "next" => "The next songs, and who asked for them.",
        "keys" => "Your scenes, mic, clips and more.", "lyrics" => "The line being sung now, and the next one.", "notes" => "Reminders you type yourself.", "web" => "Any page you like, as see-through as you like.",
        "clock" => "The time.", _ => "How long you've been live, and viewers.",
    }
}
pub fn needs_suite(part: &str) -> bool { SUITE_PARTS.contains(&part) }

impl Opt {
    /// Whether a part's on it: there from the start unless it's taken off, or added
    pub fn has(&self, part: &str) -> bool {
        (self.suite || !needs_suite(part)) && if EXTRAS.contains(&part) { self.extra.iter().any(|x| x == part) } else { !self.off.iter().any(|x| x == part) }
    }
    fn pinned(&self, part: &str) -> bool { self.has(part) && self.pins.iter().any(|x| x == part) }
}

/// A part set to "off", "on" (there while it's open) or "pin" (there once it's closed too): what's kept, by setting
pub fn part_set(o: &Opt, part: &str, how: &str) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    let with = |l: &[String], add: bool| { let mut l: Vec<String> = l.iter().filter(|x| *x != part).cloned().collect(); if add { l.push(part.into()); } l.join(",") };
    if EXTRAS.contains(&part) { out.push(("ovExtra", with(&o.extra, how != "off"))); } else { out.push(("ovOff", with(&o.off, how == "off"))); }
    out.push(("ovPins", pin(o, part, how == "pin")));
    out
}

/// A web address as it was typed, whole: only a web page's (never a file or a script), https unless it's on this PC
pub fn web_url(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() || s.contains(char::is_whitespace) || s.len() > 2000 { return None; }
    let low = s.to_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") { return (s.len() > 9).then(|| s.to_string()); }
    let host = low.split(['/', '?', '#']).next().unwrap_or("");
    let (name, port) = host.split_once(':').map_or((host, None), |(n, p)| (n, Some(p)));
    if port.is_some_and(|p| p.is_empty() || !p.chars().all(|c| c.is_ascii_digit())) { return None; }
    let here = name == "localhost" || name == "127.0.0.1";
    if name.starts_with('.') || name.ends_with('.') || !(here || name.contains('.')) || !name.chars().all(|c| c.is_alphanumeric() || c == '.' || c == '-') { return None; }
    Some(format!("{}://{s}", if here { "http" } else { "https" }))
}

/// What's pinned after one's pinned or unpinned, as it's kept
pub fn pin(o: &Opt, part: &str, on: bool) -> String {
    let l: Vec<&str> = PINS.iter().map(|p| p.0).filter(|p| if *p == part { on } else { o.pins.iter().any(|x| x == p) }).collect();
    if l.is_empty() { "none".into() } else { l.join(",") }
}

fn or(s: String, d: &str) -> String { if s.is_empty() { d.into() } else { s } }

pub fn opt(m: &Map<String, Value>) -> Opt {
    let s = |k: &str| m.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let b = |k: &str, d: bool| m.get(k).map_or(d, |v| v.as_bool().unwrap_or_else(|| v.as_str() == Some("true")));
    let list = |k: &str, by: char| s(k).split(by).map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect::<Vec<_>>();
    let num = |k: &str, d: f64| m.get(k).and_then(|v| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())).unwrap_or(d);
    Opt {
        on: b("ovOn", false), edge: b("ovEdge", true), left: s("ovSide") == "left",
        hold: match s("ovHold").as_str() { "quick" => 150, "slow" => 900, _ => 400 },
        // (its key: the usual one until it's changed; "none" once it's taken away)
        open_key: match s("ovKeyOpen").as_str() { "" => OPEN_KEY.into(), "none" => String::new(), k => k.into() },
        mic_key: match s("ovKeyMic").as_str() { "none" => String::new(), k => k.into() },
        seen: b("ovSeen", false), not_in: list("ovNotIn", ',').iter().map(|x| procwatch::plain(x)).collect(), keys_off: s("ovKeysOff"), acts: list("ovActs", '|'), mic: s("ovMic"),
        scenes: b("ovScenes", true),
        cards: s("ovStyle") == "cards", wide_key: match s("ovKeyWide").as_str() { "none" => String::new(), k => k.into() },
        // (chat and alerts stay up until they're unpinned; "none" once they all are)
        pins: if s("ovPins").is_empty() { vec!["chat".into(), "alerts".into()] } else { list("ovPins", ',').into_iter().filter(|p| PINS.iter().any(|x| x.0 == p)).collect() },
        always: s("ovPinWhen") == "always", spots: serde_json::from_str(&s("ovSpots")).unwrap_or(Value::Null),
        voice: b("ovVoice", false), say_up: or(s("ovSayUp"), "Overlay up"), say_down: or(s("ovSayDown"), "Overlay down"),
        // (how see-through what's pinned is, in hundredths)
        off: list("ovOff", ','), extra: list("ovExtra", ','), cat_key: match s("catKey").as_str() { "none" => String::new(), k => k.into() },
        notes: m.get("ovNotes").and_then(|v| v.as_str()).unwrap_or("").to_string(), suite: true, smart: crate::smartscene::short(m),
        web: web_url(&s("ovWeb")).unwrap_or_default(), web_see: num("ovWebSee", 20.0).clamp(0.0, 90.0) as u8,
        web_size: match s("ovWebSize").as_str() { "small" => (380, 300), "large" => (780, 560), _ => (540, 400) },
        // (what's behind it, darker: one flat window, so the game's picture isn't touched and costs nothing to redraw)
        dim: match s("ovDim").as_str() { "none" => 0, "light" => 70, "dark" => 165, _ => 115 },
        see: num("ovPinSee", 40.0).clamp(0.0, 80.0) as u8,
    }
}

/// Holding the mouse against the edge: open once it's been there long enough, and gone once it's been away a moment
#[derive(Default)]
pub struct Edge { there: Option<u64>, away: Option<u64> }
impl Edge {
    pub fn open(&mut self, now: u64, at: bool, hold: u64) -> bool {
        if !at { self.there = None; return false; }
        let since = *self.there.get_or_insert(now);
        if now - since >= hold { self.there = None; self.away = None; return true; }
        false
    }
    pub fn shut(&mut self, now: u64, inside: bool) -> bool {
        if inside { self.away = None; return false; }
        let since = *self.away.get_or_insert(now);
        now - since >= 450
    }
}

/// How a key looks, from how things are: 0 as usual, 1 lit, 2 red, 3 not to be used now; and its name, if it changes
pub fn look(id: &str, st: &Value) -> (i32, Option<&'static str>) {
    let soft = !st["app"].as_str().unwrap_or("").is_empty();
    match id {
        "mic" => match st["muted"].as_bool() { Some(true) => (2, Some("Mic Muted")), Some(false) => (0, None), None => (3, None) },
        "record" => match st["recording"].as_bool() { Some(true) => (2, Some("Recording")), Some(false) => (0, None), None => (3, None) },
        "replay" => match st["replay"].as_bool() { Some(true) => (1, None), Some(false) if soft => (0, Some("Start Replay")), _ => (if soft { 0 } else { 3 }, None) },
        "clip" | "marker" | "ad" => (if st["twitch"] == true { 0 } else { 3 }, None),
        "shoutout" => (if st["raided"] == true { 0 } else { 3 }, None),
        _ => (0, None),
    }
}

/// A key pressed on this PC, as it's kept: "Ctrl+Alt+O", "pad:Back+Start", "midi:<device>|note|1|60", "mouse:4"
pub fn key_words(k: &str) -> String {
    if let Some(p) = k.strip_prefix("pad:") { return format!("Controller: {}", p.replace('+', " + ")); }
    if let Some(m) = k.strip_prefix("mouse:") { return format!("Mouse Button {m}"); }
    if let Some(m) = k.strip_prefix("midi:") {
        let p: Vec<&str> = m.split('|').collect();
        let what = if p.get(1) == Some(&"control") { "Knob or Slider" } else { "Pad or Key" };
        return format!("{}: {what} {}", p.first().filter(|x| !x.is_empty()).unwrap_or(&"MIDI"), p.get(3).unwrap_or(&""));
    }
    k.replace('+', " + ")
}

/// A shortcut Windows is asked for (not a controller's, MIDI's or the mouse's, which are watched for)
pub fn is_hotkey(k: &str) -> bool { !k.is_empty() && !k.starts_with("pad:") && !k.starts_with("midi:") && !k.starts_with("mouse:") }

/// Why a key can't be used by itself: it'd stop working everywhere else on the PC
pub fn alone(k: &str) -> bool {
    if k.contains('+') { return false; }
    k.chars().count() == 1 || matches!(k, "Space" | "Enter" | "Tab" | "Backspace" | "Escape" | "Up" | "Down" | "Left" | "Right" | "Delete")
}

/// Windows' number for a key, as global-hotkey calls it
pub fn vk_name(vk: i32) -> Option<String> {
    Some(match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        0x6A => "NumpadMultiply".into(), 0x6B => "NumpadAdd".into(), 0x6D => "NumpadSubtract".into(), 0x6E => "NumpadDecimal".into(), 0x6F => "NumpadDivide".into(),
        0x08 => "Backspace".into(), 0x09 => "Tab".into(), 0x0D => "Enter".into(), 0x13 => "Pause".into(), 0x1B => "Escape".into(), 0x20 => "Space".into(),
        0x21 => "PageUp".into(), 0x22 => "PageDown".into(), 0x23 => "End".into(), 0x24 => "Home".into(), 0x25 => "Left".into(), 0x26 => "Up".into(), 0x27 => "Right".into(), 0x28 => "Down".into(),
        0x2C => "PrintScreen".into(), 0x2D => "Insert".into(), 0x2E => "Delete".into(), 0x91 => "ScrollLock".into(),
        0xAD => "VolumeMute".into(), 0xAE => "VolumeDown".into(), 0xAF => "VolumeUp".into(), 0xB2 => "MediaStop".into(),
        0xBA => "Semicolon".into(), 0xBB => "Equal".into(), 0xBC => "Comma".into(), 0xBD => "Minus".into(), 0xBE => "Period".into(), 0xBF => "Slash".into(), 0xC0 => "Backquote".into(),
        0xDB => "BracketLeft".into(), 0xDC => "Backslash".into(), 0xDD => "BracketRight".into(), 0xDE => "Quote".into(),
        _ => return None,
    })
}

// ---------- Windows' side ----------
#[cfg(windows)]
mod win {
    use windows::Win32::Foundation::{COLORREF, HWND, POINT};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_WINDOW_CORNER_PREFERENCE};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// The pointer: where it is, and whether it's to be seen (a game that's hidden it is steering with it)
    pub fn pointer() -> Option<(i32, i32, bool)> {
        let mut c = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
        unsafe { GetCursorInfo(&mut c).ok()? };
        Some((c.ptScreenPos.x, c.ptScreenPos.y, c.flags == CURSOR_SHOWING))
    }
    pub fn held(vk: i32) -> bool { unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 } }
    /// The screen a point's on: all of it, and the part the taskbar leaves (left, top, right, bottom)
    pub fn screen(x: i32, y: i32) -> Option<([i32; 4], [i32; 4])> {
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        unsafe { if !GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut mi).as_bool() { return None; } }
        let r = |r: windows::Win32::Foundation::RECT| [r.left, r.top, r.right, r.bottom];
        Some((r(mi.rcMonitor), r(mi.rcWork)))
    }
    /// The main screen: the one Windows counts every other from
    pub fn main_screen() -> Option<([i32; 4], [i32; 4])> { screen(0, 0) }
    /// Whether what's in front is on the main screen (what's done on another isn't the overlay's business)
    pub fn front_on_main() -> bool { front_screen().map(|s| s.0) == main_screen().map(|s| s.0) }
    /// What's on top on the main screen: (it covers all of it, it's OmniPulse). With something on another screen in
    /// front, the game's still found under it
    pub fn on_main() -> (bool, bool) {
        if front_on_main() { return (crate::desktop::dock::other_full_screen(), front_is_ours()); }
        let Some((m, _)) = main_screen() else { return (false, false) };
        let (cx, cy) = ((m[0] + m[2]) / 2, (m[1] + m[3]) / 2);
        unsafe {
            let mut next = GetTopWindow(None).ok();
            while let Some(w) = next {
                next = GetWindow(w, GW_HWNDNEXT).ok();
                if !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() { continue; }
                if GetWindowLongPtrW(w, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0 | WS_EX_NOACTIVATE.0) != 0 && !is_desktop(w) { continue; }
                let mut cloaked = 0u32;
                let _ = DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
                if cloaked != 0 { continue; }
                let Some(r) = rect(w.0 as isize) else { continue };
                if cx < r.0 || cx >= r.0 + r.2 || cy < r.1 || cy >= r.1 + r.3 { continue; }
                if is_desktop(w) { return (false, false); }
                let mut pid = 0u32;
                GetWindowThreadProcessId(w, Some(&mut pid));
                if pid == std::process::id() { return (false, true); }
                return (r.0 <= m[0] && r.1 <= m[1] && r.0 + r.2 >= m[2] && r.1 + r.3 >= m[3], false);
            }
        }
        (false, false)
    }
    fn is_desktop(w: HWND) -> bool {
        let mut name = [0u16; 32];
        let n = unsafe { GetClassNameW(w, &mut name) } as usize;
        matches!(String::from_utf16_lossy(&name[..n.min(32)]).as_str(), "Progman" | "WorkerW")
    }
    pub fn front() -> isize { unsafe { GetForegroundWindow().0 as isize } }
    pub fn front_is_ours() -> bool {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
        pid == std::process::id()
    }
    /// Given the focus (from a Stream Deck or a phrase too: Windows only lets the program in front hand it on, so
    /// the two threads are joined for the moment it takes)
    pub fn focus(h: isize) {
        use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
        if h == 0 { return; }
        unsafe {
            let (me, them) = (GetCurrentThreadId(), GetWindowThreadProcessId(GetForegroundWindow(), None));
            let join = them != 0 && them != me && AttachThreadInput(me, them, true).as_bool();
            let _ = SetForegroundWindow(HWND(h as _));
            if join { let _ = AttachThreadInput(me, them, false); }
        }
    }
    /// The screen the program in front is on
    pub fn front_screen() -> Option<([i32; 4], [i32; 4])> {
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(GetForegroundWindow(), &mut r).ok()? };
        screen((r.left + r.right) / 2, (r.top + r.bottom) / 2)
    }
    /// Put where it goes, over everything (or no longer over everything)
    pub fn put(h: isize, (x, y, w, ht): (i32, i32, i32, i32), top: bool) {
        unsafe { let _ = SetWindowPos(HWND(h as _), Some(if top { HWND_TOPMOST } else { HWND_NOTOPMOST }), x, y, w, ht, SWP_NOACTIVATE | SWP_NOOWNERZORDER); }
    }
    pub fn rect(h: isize) -> Option<(i32, i32, i32, i32)> {
        let mut r = windows::Win32::Foundation::RECT::default();
        unsafe { GetWindowRect(HWND(h as _), &mut r).ok()? };
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
    /// How far down it is among all the windows there are (0: the top one)
    pub fn depth(h: isize) -> usize {
        let (mut n, mut at) = (0, unsafe { GetTopWindow(None) });
        while let Ok(w) = at { if w.0 as isize == h || n > 5000 { break; } n += 1; at = unsafe { GetWindow(w, GW_HWNDNEXT) }; }
        n
    }
    /// Clicks going through it to the game, or stopping at it
    /// (with the rest of how these windows are: every time one's shown, winit writes its own style over ours, and
    /// what lets it be see-through goes with it.) Whether it had to be put right: its fade's then to be set again
    pub fn keep(h: isize, through: bool) -> bool {
        unsafe {
            let h = HWND(h as _);
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            let (ours, t) = ((WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0) as isize, WS_EX_TRANSPARENT.0 as isize);
            let want = (ex | ours | if through { t } else { 0 }) & !(WS_EX_APPWINDOW.0 as isize | if through { 0 } else { t });
            if ex == want { return false; }
            SetWindowLongPtrW(h, GWL_EXSTYLE, want);
            let _ = SetWindowPos(h, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
            true
        }
    }
    /// How solid Windows has it: 255 if it isn't see-through at all
    pub fn solid(h: isize) -> u8 {
        let (mut a, mut how) = (255u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        unsafe {
            let on = GetWindowLongPtrW(HWND(h as _), GWL_EXSTYLE) & WS_EX_LAYERED.0 as isize != 0;
            if !on || GetLayeredWindowAttributes(HWND(h as _), None, Some(&mut a), Some(&mut how)).is_err() || how.0 & LWA_ALPHA.0 == 0 { return 255; }
        }
        a
    }
    /// Picked up by its head: moved by Windows till it's let go of
    pub fn drag(h: isize) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
        let Some((x, y, _)) = pointer() else { return };
        let at = ((y as i16 as u16 as u32) << 16) | (x as i16 as u16 as u32);
        unsafe { let _ = ReleaseCapture(); let _ = PostMessageW(Some(HWND(h as _)), WM_NCLBUTTONDOWN, WPARAM(2), LPARAM(at as isize)); }
    }
    /// How the app's own window was, to be put back as it was
    #[derive(Clone, Copy)]
    pub struct Placed(WINDOWPLACEMENT, bool);
    pub fn placed(h: isize) -> Option<Placed> {
        let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        unsafe { GetWindowPlacement(HWND(h as _), &mut p).ok()? };
        Some(Placed(p, unsafe { IsWindowVisible(HWND(h as _)).as_bool() }))
    }
    pub fn unplaced(h: isize) { if let Some(Placed(mut p, _)) = placed(h) { p.showCmd = SW_SHOWNORMAL.0 as u32; unsafe { let _ = SetWindowPlacement(HWND(h as _), &p); } } }
    /// Put back; whether it was to be seen (not in the tray)
    pub fn put_back(h: isize, p: &Placed) -> bool { unsafe { let _ = SetWindowPlacement(HWND(h as _), &p.0); } p.1 }
    /// No taskbar button, never takes the focus by itself, able to fade, round corners
    pub fn style(h: isize) {
        let h = HWND(h as _);
        unsafe {
            let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0) as isize) & !(WS_EX_APPWINDOW.0 as isize));
            let pref = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const DWM_WINDOW_CORNER_PREFERENCE as _, std::mem::size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32);
        }
    }
    pub fn fade(h: isize, a: u8) { unsafe { let _ = SetLayeredWindowAttributes(HWND(h as _), COLORREF(0), a, LWA_ALPHA); } }
    /// Kept out of OBS, Meld and screenshots, or let in them. Whether Windows agreed
    pub fn hide_from_capture(h: isize, hide: bool) -> bool {
        unsafe { SetWindowDisplayAffinity(HWND(h as _), if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE }).is_ok() }
    }
    pub fn hidden_from_capture(h: isize) -> bool { let mut v = 0u32; unsafe { GetWindowDisplayAffinity(HWND(h as _), &mut v).is_ok() && v == WDA_EXCLUDEFROMCAPTURE.0 } }
}
#[cfg(not(windows))]
mod win {
    pub fn pointer() -> Option<(i32, i32, bool)> { None }
    pub fn held(_: i32) -> bool { false }
    pub fn screen(_: i32, _: i32) -> Option<([i32; 4], [i32; 4])> { None }
    pub fn main_screen() -> Option<([i32; 4], [i32; 4])> { None }
    pub fn front_on_main() -> bool { true }
    pub fn on_main() -> (bool, bool) { (false, false) }
    pub fn front() -> isize { 0 }
    pub fn front_is_ours() -> bool { false }
    pub fn focus(_: isize) {}
    pub fn front_screen() -> Option<([i32; 4], [i32; 4])> { None }
    pub fn put(_: isize, _: (i32, i32, i32, i32), _: bool) {}
    pub fn rect(_: isize) -> Option<(i32, i32, i32, i32)> { None }
    pub fn keep(_: isize, _: bool) -> bool { false }
    pub fn solid(_: isize) -> u8 { 255 }
    pub fn depth(_: isize) -> usize { 0 }
    pub fn drag(_: isize) {}
    #[derive(Clone, Copy)]
    pub struct Placed;
    pub fn placed(_: isize) -> Option<Placed> { None }
    pub fn unplaced(_: isize) {}
    pub fn put_back(_: isize, _: &Placed) -> bool { true }
    pub fn style(_: isize) {}
    pub fn fade(_: isize, _: u8) {}
    pub fn hide_from_capture(_: isize, _: bool) -> bool { false }
    pub fn hidden_from_capture(_: isize) -> bool { false }
}

// ---------- its windows ----------
type Rect = (i32, i32, i32, i32);

/// What's open: nothing (only what's pinned shows), the side panel, the whole app with your keys beside it, or the cards
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum View { #[default] Closed, Panel, Wide, Cards }

/// One of its windows, showing one part
struct Win {
    part: &'static str, w: OverlayWindow, hwnd: isize, shown: bool, rect: Rect, born: Instant,
    /// how solid it is and is going to be, whether it's kept out of recordings, whether clicks go through it
    fade: u8, to: u8, seen: Option<bool>, through: Option<bool>, fresh: bool,
}

#[derive(Default)]
struct State {
    wins: Vec<Win>, view: View,
    /// it has the focus (opened by its key, so a game lets go of the mouse), what was in front before, and kept open
    by_key: bool, before: isize, held: bool, had_focus: bool, since: u64,
    edge: Edge, screen: ([i32; 4], [i32; 4]), full: bool,
    /// the app's own window as it was, while it's the whole app beside the keys
    main: Option<win::Placed>, dragging: Option<&'static str>,
    soft: Value, asked: Option<Instant>, asking: bool, said: Option<(String, bool, Instant)>, lit: Option<(String, Instant)>,
    chat: std::collections::VecDeque<(u64, OvLine, Vec<Piece>, usize)>, chat_n: u64, feed: std::collections::VecDeque<(OvLine, Instant)>, feed_n: Option<u64>,
    filled: Option<Instant>, looked: Option<Instant>, pins_up: bool, data: Data,
    /// the picker's open: parts and buttons added or taken off
    adding: bool,
    /// how see-through the web page is while its slider's held
    web_try: Option<u8>,
}

/// What its windows show, as it was last given to them
#[derive(Default, Clone, PartialEq)]
struct Data { clock: (String, String), up: (String, String), lyric: (String, String), all_parts: Vec<OvPart>, all_keys: Vec<OvKey>, all_acts: Vec<OvKey>, live: String, next: Vec<OvSong>, scenes: Vec<OvKey>, keys: Vec<OvKey>, chat: Vec<OvLine>, feed: Vec<OvLine> }

thread_local! {
    /// the action picked on its page, for the Add button there
    pub static ADD: RefCell<String> = const { RefCell::new(String::new()) };
    static ST: RefCell<State> = RefCell::new(State::default());
    /// chat's emotes, by address: None while it's fetched, then its picture (or none to be had)
    static EMOTES: RefCell<std::collections::HashMap<String, Option<Option<slint::Image>>>> = RefCell::new(Default::default());
    static OPT: RefCell<(Opt, Option<Instant>)> = RefCell::new((Opt::default(), None));
    /// a key being picked on its page: which setting it's for, and since when; and the controller's buttons held
    static PICK: RefCell<Option<(String, Instant)>> = const { RefCell::new(None) };
    static PADS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    static MOUSE: std::cell::Cell<[bool; 2]> = const { std::cell::Cell::new([false; 2]) };
}

fn testing() -> bool { std::env::var_os("OMNIPULSE_SELFTEST").is_some() || std::env::var_os("OMNIPULSE_OFFSCREEN").is_some() }
fn ms() -> u64 { static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new(); T.get_or_init(Instant::now).elapsed().as_millis() as u64 }
pub fn now_opt(shared: &Shared) -> Opt {
    let mut o = opt(shared.borrow().web.prefs["pluginSettings"][botpage::BOT].as_object().unwrap_or(&Map::new()));
    o.suite = testing() || plugrun::get(botpage::BOT).is_some();
    o
}
/// The scenes your streaming software has, for a page that picks one: whose they are ("" with none connected), and their names
pub fn scenes() -> (String, Vec<String>) {
    ST.with(|s| { let s = s.borrow(); (s.soft["app"].as_str().unwrap_or("").to_string(), s.soft["scenes"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()) })
}

/// The keys it needs from Windows (as the chatbot's hotkeys are), and whether a controller or MIDI is waited for
pub fn wants(shared: &Shared) -> (Vec<String>, bool, bool) {
    let o = now_opt(shared);
    let picking = PICK.with(|p| p.borrow().is_some());
    let mut all: Vec<String> = if o.on { vec![o.open_key, o.mic_key, o.wide_key] } else { Vec::new() };
    // (Category Switching's shortcut: with the overlay on or off)
    if o.suite { all.push(o.cat_key); all.extend(o.smart.into_iter().map(|x| x.key)); }
    (all.iter().filter(|k| is_hotkey(k)).cloned().collect(), picking || all.iter().any(|k| k.starts_with("pad:")), picking || all.iter().any(|k| k.starts_with("midi:")))
}

/// One of its keys pressed, wherever it came from: true if it was the overlay's
fn pressed(shared: &Shared, k: &str) -> bool {
    let o = now_opt(shared);
    if k.is_empty() { return false; }
    // (the program in front added to Category Switching: read before OmniPulse comes in front of it)
    if o.suite && k.eq_ignore_ascii_case(&o.cat_key) { category_from_front(shared, procwatch::front()); return true; }
    // (a Smart Scene's: too)
    if o.suite { if let Some(x) = o.smart.iter().find(|x| x.key.eq_ignore_ascii_case(k)) { desktop_action(shared, &format!("smart:{}", x.id)); return true; } }
    if !o.on { return false; }
    if k.eq_ignore_ascii_case(&o.open_key) { toggle_open(shared); return true; }
    if k.eq_ignore_ascii_case(&o.mic_key) { act(shared, "", "key:mic"); return true; }
    if k.eq_ignore_ascii_case(&o.wide_key) { if view() == View::Wide { close(shared, true); } else { open_as(shared, View::Wide, true); } return true; }
    false
}
pub fn hotkey(shared: &Shared, k: &str) -> bool { pressed(shared, k) }

/// What to listen for, with its voice switched on
pub fn phrases(shared: &Shared) -> Vec<String> {
    let o = now_opt(shared);
    let mut l = if o.on && o.voice { vec![o.say_up, o.say_down] } else { Vec::new() };
    // (Smart Scenes' own words: with the overlay on or off)
    if o.suite { l.extend(o.smart.into_iter().map(|x| x.say).filter(|x| !x.is_empty())); }
    l
}

/// A controller's button or a MIDI message (inputs' line): picked as a key, or one of the overlay's
pub fn input(shared: &Shared, line: &str) {
    if let Some(x) = line.strip_prefix("voice:") {
        let o = now_opt(shared);
        if let Some(s) = o.smart.iter().find(|s| o.suite && !s.say.is_empty() && s.say.eq_ignore_ascii_case(x.trim())) { return desktop_action(shared, &format!("smart:{}", s.id)); }
        if !o.on || !o.voice { return; }
        if x.trim().eq_ignore_ascii_case(&o.say_up) { if view() == View::Closed { open(shared, true); } }
        else if x.trim().eq_ignore_ascii_case(&o.say_down) { close(shared, true); }
    } else if let Some(x) = line.strip_prefix("pad:") {
        let p: Vec<&str> = x.splitn(3, ':').collect();
        let (b, down) = (p.get(1).copied().unwrap_or("").to_string(), p.get(2) == Some(&"down"));
        let held = PADS.with(|h| {
            let mut h = h.borrow_mut();
            let was = h.clone();
            h.retain(|x| *x != b);
            if down { h.push(b.clone()); }
            if down { h.clone() } else { was }
        });
        let picking = PICK.with(|p| p.borrow().is_some());
        // (picked as they're let go of, so two held together are one key)
        if picking { if !down && !held.is_empty() { PADS.with(|h| h.borrow_mut().clear()); picked(shared, &format!("pad:{}", held.join("+"))); } return; }
        if !down { return; }
        let o = now_opt(shared);
        for k in [&o.open_key, &o.mic_key, &o.wide_key, &o.cat_key].into_iter().chain(o.smart.iter().map(|x| &x.key)) {
            let Some(want) = k.strip_prefix("pad:") else { continue };
            let want: Vec<&str> = want.split('+').collect();
            if want.contains(&b.as_str()) && want.iter().all(|w| held.iter().any(|h| h == w)) { let k = k.clone(); pressed(shared, &k); return; }
        }
    } else if let Some(x) = line.strip_prefix("midi:") {
        let p: Vec<&str> = x.split('|').collect();
        let (kind, val) = (p.get(1).copied().unwrap_or(""), p.get(4).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0));
        // (a pad pressed, or a knob past half way; what's let go of isn't)
        if kind == "noteoff" || (kind == "control" && val < 64) || p.len() < 4 { return; }
        let k = format!("midi:{}", p[..4].join("|"));
        if PICK.with(|p| p.borrow().is_some()) { return picked(shared, &k); }
        // (a knob sends every step it turns through: once, until it's been still a moment)
        thread_local! { static LAST: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }
        let fresh = LAST.with(|l| { let was = l.replace(ms()); ms() - was > 350 });
        if kind == "note" || fresh { pressed(shared, &k); }
    }
}

// ---------- picking a key ----------
/// Press a Key, on its page: the next key, controller button, MIDI pad or side mouse button is taken for it
pub fn pick(shared: &Shared, setting: &str) {
    if testing() { return; }
    PICK.with(|p| *p.borrow_mut() = Some((setting.to_string(), Instant::now())));
    PADS.with(|h| h.borrow_mut().clear());
    hotkeys_update(shared);
}
pub fn picking(setting: &str) -> bool { PICK.with(|p| p.borrow().as_ref().is_some_and(|x| x.0 == setting)) }
fn picking_any() -> bool { PICK.with(|p| p.borrow().is_some()) }
fn pick_done(shared: &Shared) { PICK.with(|p| *p.borrow_mut() = None); hotkeys_update(shared); bot_paint(shared); }
fn picked(shared: &Shared, k: &str) {
    let Some((setting, _)) = PICK.with(|p| p.borrow().clone()) else { return };
    if alone(k) {
        if let Some(ui) = shared.borrow().ui.upgrade() { ui.set_status(format!("Hold Ctrl, Alt or Shift with {k}. By itself, it would stop working in everything else.").into()); }
        return;
    }
    bot_set(shared, &setting, k);
    pick_done(shared);
}
fn pick_tick(shared: &Shared) {
    let Some((_, at)) = PICK.with(|p| p.borrow().clone()) else { return };
    if at.elapsed() > Duration::from_secs(12) || !win::front_is_ours() { return pick_done(shared); }
    // (the click that asked for it, over)
    if at.elapsed() < Duration::from_millis(250) { return; }
    for (vk, n) in [(0x05, "mouse:4"), (0x06, "mouse:5")] { if win::held(vk) { return picked(shared, n); } }
    let Some(vk) = (0x08..=0xDE).find(|vk| !matches!(*vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) && vk_name(*vk).is_some() && win::held(*vk)) else { return };
    let mods = [(0x11, "Ctrl"), (0x12, "Alt"), (0x10, "Shift"), (0x5B, "Win")].iter().filter(|m| win::held(m.0)).map(|m| m.1).collect::<Vec<_>>();
    // (Escape by itself: never mind)
    if vk == 0x1B && mods.is_empty() { return pick_done(shared); }
    let name = vk_name(vk).unwrap_or_default();
    picked(shared, &mods.into_iter().map(String::from).chain([name]).collect::<Vec<_>>().join("+"));
}

// ---------- where everything goes ----------
/// Each window that's up and where, in pixels: for what's open, how it's set, the screen (all of it, and what the
/// taskbar leaves), and how many keys and scenes there are. "app" is OmniPulse's own window, beside "strip"
pub fn places(v: View, o: &Opt, screen: ([i32; 4], [i32; 4]), full: bool, scale: f32, keys: usize, scenes: usize) -> Vec<(&'static str, Rect)> {
    let r = if full { screen.0 } else { screen.1 };
    let px = |n: f32| (n * scale).round() as i32;
    let (gap, sw, sh) = (px(10.0), r[2] - r[0], r[3] - r[1]);
    let tall = sh - gap * 2;
    let mut out: Vec<(&'static str, Rect)> = Vec::new();
    // (what's behind it, darker: the cards are always over a dark screen, as they cover the game)
    if v == View::Cards || (v != View::Closed && o.dim > 0) { out.push(("dim", (screen.0[0], screen.0[1], screen.0[2] - screen.0[0], screen.0[3] - screen.0[1]))); }
    match v {
        View::Panel => { let w = px(372.0).min(sw - gap * 2); out.push(("all", (if o.left { r[0] + gap } else { r[2] - gap - w }, r[1] + gap, w, tall))); }
        View::Wide => {
            let k = px(112.0);
            let w = px(1080.0).min(sw - k - gap * 3);
            let (a, s) = if o.left { (r[0] + gap, r[0] + gap * 2 + w) } else { (r[2] - gap - w, r[2] - gap * 2 - w - k) };
            out.push(("strip", (s, r[1] + gap, k, tall)));
            out.push(("app", (a, r[1] + gap, w, tall)));
        }
        View::Cards => {
            // (three columns: the music over the queue, the keys, chat; narrower on a small screen)
            let g = px(20.0);
            let k = ((sw - g * 4) as f32 / px(1400.0) as f32).min(1.0);
            let (side, mid) = ((px(390.0) as f32 * k) as i32, (px(620.0) as f32 * k) as i32);
            // (taller with a web page on it, which goes under the buttons)
            let web = o.has("web");
            let (x, high) = (r[0] + (sw - side * 2 - mid - g * 2) / 2, px(if web { 860.0 } else { 590.0 }).min(sh - g * 2 - px(98.0)));
            let y = r[1] + (sh - high) / 2 + px(30.0);
            let m = px(232.0).min(high / 2);
            let rows = keys.div_ceil(5) as f32 * 92.0 + scenes.div_ceil(6) as f32 * 34.0 + 80.0;
            // (a part that's off leaves its room to the one beside it)
            let (mu, ne) = (o.has("music"), o.has("next"));
            if mu { out.push(("music", (x, y, side, m))); }
            if ne { out.push(("next", if mu { (x, y + m + g, side, high - m - g) } else { (x, y, side, high) })); }
            // (what's been added: two to a row under the buttons, which scroll if there's no room for all of them)
            let small: Vec<&'static str> = EXTRAS.into_iter().filter(|p| *p != "web" && o.has(p)).collect();
            let (sg, each) = (px(12.0), px(84.0));
            let under = small.len().div_ceil(2) as i32 * (each + sg);
            let room = if web { high * 2 / 5 } else { 0 };
            let k = if o.has("keys") { px(rows).min(high - under - room) } else { -sg };
            if web { let top = if o.has("keys") { k + sg } else { 0 } + under; out.push(("web", (x + side + g, y + top, mid, high - top))); }
            if o.has("keys") { out.push(("keys", (x + side + g, y, mid, k))); }
            for (i, p) in small.iter().enumerate() {
                let half = (mid - sg) / 2;
                let last = i + 1 == small.len() && i % 2 == 0;
                out.push((p, (x + side + g + (i as i32 % 2) * (half + sg), y + k + sg + (i as i32 / 2) * (each + sg), if last { mid } else { half }, each)));
            }
            if o.has("chat") { out.push(("chat", (x + side + mid + g * 2, y, side, high))); }
            if o.has("alerts") { out.push(("alerts", (x + side + mid + g * 2, y - px(78.0) - g, side, px(78.0)))); }
            // (its own bar: adding to it, its settings, closing it)
            out.push(("bar", (x + side + g, y - px(48.0) - g, mid, px(48.0))));
        }
        View::Closed => {}
    }
    // (pinned: down the side away from the panel, and what's been moved where it was put)
    let spot = |part: &str| -> Option<(f64, f64)> { let a = o.spots.get(part)?; Some((a.get(0)?.as_f64()?, a.get(1)?.as_f64()?)) };
    if v != View::Cards {
        let w = px(350.0).min(sw / 3);
        let mut x = if o.left { r[2] - gap * 2 - w } else { r[0] + gap * 2 };
        let mut y = r[1] + sh * 24 / 100;
        let high = |p: &str| match p { "alerts" => px(78.0), "chat" => px(300.0).min(sh * 30 / 100), "music" => px(96.0), "keys" | "clock" | "live" => px(60.0), "lyrics" => px(76.0), "notes" => px(110.0), _ => px(140.0) };
        // (the web page: beside them, at the foot, clear of the side panel; there while the overlay's open, or pinned)
        let up: Vec<&'static str> = ["alerts", "chat", "music", "keys", "next", "lyrics", "live", "clock", "notes"].into_iter().filter(|p| o.pinned(p)).collect();
        // (higher up, if they wouldn't all fit under there)
        y = y.min(r[3] - gap - up.iter().map(|p| high(p) + gap).sum::<i32>()).max(r[1] + gap);
        let top = y;
        for p in up {
            // (no room left under the last: on in a column beside it)
            if y > top && y + high(p) > r[3] - gap { y = top; x += if o.left { -(w + gap) } else { w + gap }; }
            let h = high(p).min(r[3] - gap - y);
            let at = out.len();
            out.push((p, (x, y, w, h.max(px(60.0)))));
            y += h + gap;
            if p == "chat" && at > 0 && out[at - 1].0 == "alerts" { out.swap(at - 1, at); }
        }
        if o.pinned("web") || (v != View::Closed && o.has("web")) {
            let any = out.iter().any(|x| !matches!(x.0, "all" | "strip" | "app" | "dim"));
            // (from the edge of what's pinned to the edge of the panel, or of the screen)
            let panel = if v == View::Panel { px(372.0) + gap } else { 0 };
            let (from, to) = if o.left { (r[0] + panel + gap, if any { x - gap } else { r[2] - gap * 2 }) } else { (if any { x + w + gap } else { r[0] + gap * 2 }, r[2] - gap - panel) };
            let (ww, wh) = (px(o.web_size.0 as f32), px(o.web_size.1 as f32).min(sh - gap * 2));
            let ww = ww.min((to - from).max(px(300.0)));
            out.push(("web", (if o.left { to - ww } else { from }, r[3] - gap - wh, ww, wh)));
        }
    }
    for (p, a) in out.iter_mut().filter(|x| !matches!(x.0, "all" | "strip" | "app" | "dim" | "bar")) {
        // (one place for each, as a card and as a pin: it stays where you put it when the overlay's closed)
        if let Some((fx, fy)) = spot(p) { a.0 = r[0] + (fx * sw as f64) as i32; a.1 = r[1] + (fy * sh as f64) as i32; }
        a.0 = a.0.clamp(r[0], (r[2] - a.2).max(r[0]));
        a.1 = a.1.clamp(r[1], (r[3] - a.3).max(r[1]));
    }
    out
}

/// The picker's place: beside the side panel, over the app beside the buttons, or in the middle of the cards
pub fn add_place(l: &[(&'static str, Rect)], o: &Opt, screen: ([i32; 4], [i32; 4]), full: bool, scale: f32) -> Rect {
    let r = if full { screen.0 } else { screen.1 };
    let px = |n: f32| (n * scale).round() as i32;
    let gap = px(10.0);
    let (w, h) = (px(420.0).min(r[2] - r[0] - gap * 2), px(700.0).min(r[3] - r[1] - gap * 2));
    let at = |p: &str| l.iter().find(|x| x.0 == p).map(|x| x.1);
    let (x, y) = if let Some(a) = at("all") { (if o.left { a.0 + a.2 + gap } else { a.0 - gap - w }, a.1) }
        else if let Some(a) = at("strip") { (if o.left { a.0 - gap - w } else { a.0 + a.2 + gap }, a.1) }
        else { ((r[0] + r[2] - w) / 2, (r[1] + r[3] - h) / 2) };
    (x.clamp(r[0], r[2] - w), y.clamp(r[1], r[3] - h), w, h)
}

// ---------- opening and closing ----------
pub fn view() -> View { ST.with(|s| s.borrow().view) }
pub fn toggle_open(shared: &Shared) { if view() == View::Closed { open(shared, true); } else { close(shared, true); } }
/// Opened, as it's set to (the cards always have the focus: the game's covered)
pub fn open(shared: &Shared, by_key: bool) { let c = now_opt(shared).cards; open_as(shared, if c { View::Cards } else { View::Panel }, by_key || c); }

fn main_hwnd(shared: &Shared) -> isize { shared.borrow().ui.upgrade().and_then(|ui| window_hwnd(&ui)).unwrap_or(0) }

pub fn open_as(shared: &Shared, v: View, by_key: bool) {
    let was = view();
    if was == v || v == View::Closed { return; }
    // (as it's set now: switched on a moment ago, it'd be taken for off, and closed again)
    OPT.with(|c| c.borrow_mut().0 = now_opt(shared));
    if was == View::Wide { app_back(shared); }
    let screen = if testing() { ([-4000, 0, -2400, 900], [-4000, 0, -2400, 900]) } else {
        // (always the main one, wherever the mouse is)
        let Some(s) = win::main_screen() else { return };
        s
    };
    ST.with(|s| {
        let mut s = s.borrow_mut();
        // (from one to the other, what's in front of them stays what it was)
        if was == View::Closed { s.before = win::front(); s.screen = screen; s.full = testing() || win::on_main().0; s.held = false; s.adding = false; }
        s.view = v; s.by_key = by_key; s.had_focus = false; s.since = ms(); s.edge = Edge::default(); s.said = None; s.asked = None; s.filled = None;
    });
    if v == View::Wide {
        // (the app's own window: brought out of the tray or the taskbar, over the game, and hidden from recordings too)
        let h = main_hwnd(shared);
        let kept = win::placed(h);
        if let Some(ui) = shared.borrow().ui.upgrade() { let _ = ui.window().show(); }
        win::unplaced(h);
        ST.with(|s| s.borrow_mut().main = kept);
        win::hide_from_capture(h, !now_opt(shared).seen);
    }
    tick(shared);
}

/// The app's window put back as it was before it was over the game
fn app_back(shared: &Shared) {
    let Some(p) = ST.with(|s| s.borrow_mut().main.take()) else { return };
    let h = main_hwnd(shared);
    if let Some(r) = win::rect(h) { win::put(h, r, false); }
    win::hide_from_capture(h, false);
    if !win::put_back(h, &p) { if let Some(ui) = shared.borrow().ui.upgrade() { let _ = ui.window().hide(); } }
}

/// Closed (what's pinned stays). `back`: whatever was in front before has the focus again
pub fn close(shared: &Shared, back: bool) {
    if view() == View::Closed { return; }
    let (ours, before) = ST.with(|s| { let s = s.borrow(); (s.had_focus && win::front_is_ours(), s.before) });
    app_back(shared);
    ST.with(|s| { let mut s = s.borrow_mut(); s.view = View::Closed; s.adding = false; s.filled = None; s.looked = None; });
    if back && ours && before != main_hwnd(shared) { win::focus(before); }
    tick(shared);
}

/// Every 40 ms: the edge watched, each window put where it goes, faded in, kept up to date, and all of it closed
/// once the mouse has left it (or something else is in front)
pub fn tick(shared: &Shared) {
    pick_tick(shared);
    // (its settings, read again every second: closed, it costs next to nothing)
    let (o, new_keys) = OPT.with(|c| {
        let mut c = c.borrow_mut();
        let mut new_keys = false;
        if c.1.is_none_or(|t| t.elapsed() > Duration::from_secs(1)) {
            let n = now_opt(shared);
            let k = |o: &Opt| (o.suite.then(|| (o.cat_key.clone(), o.smart.clone())), o.on, o.open_key.clone(), o.mic_key.clone(), o.wide_key.clone(), o.voice, o.say_up.clone(), o.say_down.clone());
            new_keys = k(&n) != k(&c.0);
            *c = (n, Some(Instant::now()));
        }
        (c.0.clone(), new_keys)
    });
    if new_keys { hotkeys_update(shared); }
    page_tick(shared, &o);
    if !testing() {
        // (a side button of the mouse, if that's one of its keys)
        for (i, vk) in [0x05, 0x06].iter().enumerate() {
            let k = format!("mouse:{}", i + 4);
            if k != o.open_key && k != o.mic_key && k != o.wide_key && k != o.cat_key && !o.smart.iter().any(|x| x.key == k) { continue; }
            let down = win::held(*vk);
            let was = MOUSE.with(|m| { let mut v = m.get(); let was = v[i]; v[i] = down; m.set(v); was });
            if down && !was && !picking_any() { pressed(shared, &k); }
        }
    }
    let v = view();
    if !o.on {
        if v != View::Closed { return close(shared, false); }
        WEB.with(|w| w.borrow_mut().take());
        ST.with(|s| for w in s.borrow_mut().wins.iter_mut().filter(|w| w.shown) { let _ = w.w.hide(); w.shown = false; });
        return;
    }
    let now = ms();
    if v == View::Closed && o.edge && !testing() {
        let at = win::pointer().is_some_and(|(x, y, seen)| {
            if !seen || win::held(0x01) || win::held(0x02) { return false; }
            let (Some((s, _)), Some((m, _))) = (win::screen(x, y), win::main_screen()) else { return false };
            if s != m { return false; }
            let there = if o.left { x <= s[0] + 1 } else { x >= s[2] - 2 };
            // (not the corners: a window's X, and Windows' own)
            let clear = (s[3] - s[1]) / 12;
            there && y > s[1] + clear && y < s[3] - clear
        });
        if ST.with(|s| s.borrow_mut().edge.open(now, at, o.hold)) && !win::front_is_ours() && !(!o.not_in.is_empty() && procwatch::front().is_some_and(|f| o.not_in.contains(&f.0))) { return open(shared, false); }
    }
    // (closed: what's pinned is up over a game, or all the time; never over OmniPulse itself)
    if v == View::Closed {
        ST.with(|s| {
            let mut s = s.borrow_mut();
            if s.looked.is_some_and(|t| t.elapsed() < Duration::from_millis(700)) { return; }
            s.looked = Some(Instant::now());
            let (full, ours) = if testing() { (true, false) } else { win::on_main() };
            s.pins_up = o.pins.iter().any(|p| o.pinned(p)) && (full || o.always) && !ours;
            if s.pins_up && !testing() { s.full = full; if let Some(x) = win::main_screen() { s.screen = x; } }
        });
    }
    let shut = ST.with(|s| {
        let mut s = s.borrow_mut();
        let s = &mut *s;
        let due = s.filled.is_none_or(|t| t.elapsed() > Duration::from_millis(200));
        let up = v != View::Closed || s.pins_up;
        if due && up { s.filled = Some(Instant::now()); gather(shared, s, &o); }
        set_out(shared, s, &o, up, due);
        v != View::Closed && !testing() && !s.held && !(s.adding && !s.by_key) && leave(s, now)
    });
    if shut { return close(shared, false); }
    // (closed, only for what's live and whether the mic's muted, if that's pinned)
    let every = if v != View::Closed { 1500 } else if ST.with(|s| s.borrow().pins_up) && (o.pinned("keys") || o.pinned("live")) { 4000 } else { 0 };
    if every > 0 {
        let ask = ST.with(|s| { let mut s = s.borrow_mut(); let a = !s.asking && s.asked.is_none_or(|t| t.elapsed() > Duration::from_millis(every)); if a { s.asking = true; s.asked = Some(Instant::now()); } a });
        if ask { ask_state(shared, &o); }
    }
    web_tick(shared, &o);
    moved(shared, &o);
}

/// Whether it's to be closed by itself: something else is in front, or the mouse has left the panel
fn leave(s: &mut State, now: u64) -> bool {
    if s.by_key {
        // (something clicked on another screen: this one's left as it is)
        if !win::front_is_ours() { return s.had_focus && now - s.since > 400 && win::front_on_main(); }
        s.had_focus = true;
        return false;
    }
    let Some((x, y, _)) = win::pointer() else { return false };
    // (the room between the panel and the edge is its own too, and so are the pinned cards)
    let inside = win::held(0x01) || s.wins.iter().filter(|w| w.shown && w.through != Some(true)).any(|w| { let r = w.rect; x >= r.0 - 28 && x <= r.0 + r.2 + 28 && y >= r.1 - 28 && y <= r.1 + r.3 + 28 });
    s.edge.shut(now, inside)
}

/// Each window made, shown, put in its place and faded in; the ones not wanted now, hidden
fn set_out(shared: &Shared, s: &mut State, o: &Opt, up: bool, due: bool) {
    let Some(ui) = shared.borrow().ui.upgrade() else { return };
    // (the main screen's size of things, from a window that's on it: OmniPulse's own may be on another)
    let scale = if testing() { 1.0 } else { s.wins.iter().find(|w| w.shown && w.hwnd != 0).map_or_else(|| ui.window().scale_factor(), |w| w.w.window().scale_factor()) };
    let v = s.view;
    let mut want = if up { places(v, o, s.screen, s.full, scale, s.data.keys.len(), s.data.scenes.len()) } else { Vec::new() };
    if s.adding && v != View::Closed { let at = add_place(&want, o, s.screen, s.full, scale); want.push(("add", at)); }
    let motion = ui.global::<Theme>().get_motion() && !testing();
    let recent = s.feed.iter().any(|f| f.1.elapsed() < Duration::from_secs(12));
    // (closed: chat once there's some, and an alert for as long as it's news)
    let on = |p: &str| match p { "app" => false, "chat" if v == View::Closed => !s.data.chat.is_empty(), "alerts" if v == View::Closed => recent, "keys" if v == View::Closed => !s.data.live.is_empty(), "live" if v == View::Closed => !s.data.up.0.is_empty(), "web" if v == View::Closed => !o.web.is_empty(), "lyrics" if v == View::Closed => !s.data.lyric.0.is_empty(), "notes" if v == View::Closed => !o.notes.trim().is_empty(), _ => true };
    let want_now: Vec<(&'static str, Rect)> = want.iter().filter(|w| on(w.0)).cloned().collect();
    for w in s.wins.iter_mut().filter(|w| w.shown && !want_now.iter().any(|x| x.0 == w.part)) { let _ = w.w.hide(); w.shown = false; }
    if let Some((_, r)) = want.iter().find(|w| w.0 == "app") { let h = main_hwnd(shared); if h != 0 && win::rect(h) != Some(*r) { win::put(h, *r, true); } }
    let mut restack = false;
    for (part, r) in &want_now {
        if !s.wins.iter().any(|w| w.part == *part) {
            let Ok(w) = OverlayWindow::new() else { continue };
            w.set_part((*part).into());
            let (s2, p2) = (shared.clone(), *part);
            // (after the click's done with: what it does may close or redraw the window)
            w.global::<Ov>().on_act(move |a| { let s = s2.clone(); slint::Timer::single_shot(Duration::ZERO, move || act(&s, p2, &a)); });
            s.wins.push(Win { part, w, hwnd: 0, shown: false, rect: *r, born: Instant::now(), fade: 0, to: 255, seen: None, through: None, fresh: true });
        }
        let Some(w) = s.wins.iter_mut().find(|w| w.part == *part) else { continue };
        // (the dim behind the panel lets clicks through too: a click on the game goes back to it)
        let pinned = v == View::Closed || (*part == "dim" && v != View::Cards);
        let moved = w.rect != *r && s.dragging != Some(*part);
        if !w.shown {
            w.w.window().set_size(slint::PhysicalSize::new(r.2 as u32, r.3 as u32));
            w.w.window().set_position(slint::PhysicalPosition::new(r.0, r.1));
            w.fade = 0; w.fresh = true; w.born = Instant::now();
            // (the picker opens over what was up already)
            restack |= *part == "add" && s.adding;
            if w.hwnd != 0 { win::fade(w.hwnd, 0); }
            let _ = w.w.show();
            w.shown = true;
        }
        // (its handle: there once the window's been made; hidden and shown again with its new style)
        if w.hwnd == 0 {
            w.hwnd = window_hwnd_of(w.w.window()).map_or(0, |h| h.0 as isize);
            if w.hwnd != 0 { win::style(w.hwnd); win::fade(w.hwnd, 0); let _ = w.w.hide(); let _ = w.w.show(); }
        }
        restack |= w.fresh && *part == "dim";
        if w.fresh || moved { w.rect = *r; if w.hwnd != 0 { win::put(w.hwnd, *r, true); } }
        if due || w.fresh { show(&ui, w, s.view, &s.data, o, pinned); }
        if w.hwnd == 0 { continue; }
        w.fresh = false;
        if w.seen != Some(o.seen) {
            let ok = win::hide_from_capture(w.hwnd, !o.seen);
            w.seen = Some(o.seen);
            if !ok && !o.seen && w.part != "dim" { s.said = Some(("Windows couldn't hide this from recordings, so your viewers may see it.".into(), true, Instant::now())); }
        }
        // (pinned: see-through, and clicks go to the game; open: solid, and it can be clicked)
        w.through = Some(pinned);
        if win::keep(w.hwnd, pinned) { win::fade(w.hwnd, w.fade); }
        w.to = if *part == "dim" { if v == View::Cards { 165.max(o.dim) } else { o.dim } } else if *part == "web" { (255 * (100 - s.web_try.unwrap_or(o.web_see) as u32) / 100) as u8 } else if pinned { (255 * (100 - o.see as u32) / 100) as u8 } else { 255 };
        // (in over a seventh of a second; at once with Animations off)
        let k = if motion { (w.born.elapsed().as_millis() as f32 / 140.0).min(1.0) } else { 1.0 };
        let a = (k * w.to as f32) as u8;
        if a != w.fade { w.fade = a; win::fade(w.hwnd, a); }
    }
    // (the dark behind the cards came up after what was pinned: those put over it again)
    if restack {
        if let Some((_, r)) = want.iter().find(|w| w.0 == "app") { let h = main_hwnd(shared); if h != 0 { win::put(h, *r, true); } }
        for last in [false, true] { for w in s.wins.iter().filter(|w| w.shown && w.hwnd != 0 && w.part != "dim" && (w.part == "add") == last) { win::put(w.hwnd, w.rect, true); } }
    }
    // (opened with its key: given the focus, so the game lets go of the mouse)
    if s.by_key && !s.had_focus && !testing() {
        let h = match v { View::Panel => "all", View::Cards => "bar", _ => "" };
        let h = if v == View::Wide { main_hwnd(shared) } else { s.wins.iter().find(|w| w.part == h).map_or(0, |w| w.hwnd) };
        if h != 0 && ms() - s.since < 1500 { win::focus(h); s.had_focus = win::front_is_ours(); }
    }
}

/// The web page on it: the page itself, its address, where it is in its window, and when it was last up
struct Web { view: wry::WebView, url: String, at: Rect, up: bool, seen: Instant }
thread_local! {
    static WEB: RefCell<Option<Web>> = const { RefCell::new(None) };
    /// one's being made (the window's messages are gone through meanwhile), and when the last try was
    static WEB_BUSY: std::cell::Cell<(bool, Option<Instant>)> = const { std::cell::Cell::new((false, None)) };
}
/// A link that wanted a window of its own: opened in the page instead
static WEB_GO: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
/// The room over the page for its name, its address and its slider; and around it
const WEB_HEAD: f32 = 80.0;
const WEB_EDGE: f32 = 8.0;
/// Out of sight this long, it's let go of: a page is a browser of its own, and your game may want the memory
const WEB_KEEP: Duration = Duration::from_secs(300);

/// The web page made, put in its card, kept there, and let go of once it's not wanted
fn web_tick(_shared: &Shared, o: &Opt) {
    if WEB_BUSY.with(|b| b.get().0) { return; }
    // (its window as it is: nothing's held while the page is made, as Windows goes on calling back into this)
    let card = ST.with(|s| {
        let s = s.borrow();
        let w = s.wins.iter().find(|w| w.part == "web" && w.shown && w.hwnd != 0)?;
        let k = w.w.window().scale_factor();
        let (e, top) = if s.view == View::Closed { (0, 0) } else { ((WEB_EDGE * k) as i32, (WEB_HEAD * k) as i32) };
        Some((w.w.as_weak(), w.hwnd, w.rect, (e, top, (w.rect.2 - e * 2).max(1), (w.rect.3 - top - e).max(1)), s.view))
    });
    let Some((win, hwnd, card, at, v)) = card.filter(|_| !o.web.is_empty()) else {
        return WEB.with(|w| {
            let mut w = w.borrow_mut();
            if w.as_ref().is_some_and(|x| o.web.is_empty() || !o.has("web") || x.seen.elapsed() > WEB_KEEP) { *w = None; }
            if let Some(x) = w.as_mut().filter(|x| x.up) { x.up = false; let _ = x.view.set_visible(false); }
        });
    };
    let rect = |r: Rect| wry::Rect { position: wry::dpi::PhysicalPosition::new(r.0, r.1).into(), size: wry::dpi::PhysicalSize::new(r.2 as u32, r.3 as u32).into() };
    let there = WEB.with(|w| {
        let mut w = w.borrow_mut();
        let Some(x) = w.as_mut() else { return false };
        x.seen = Instant::now();
        if x.at != at { x.at = at; let _ = x.view.set_bounds(rect(at)); }
        if !x.up { x.up = true; let _ = x.view.set_visible(true); }
        if x.url != o.web { x.url = o.web.clone(); let _ = x.view.load_url(&x.url); }
        if let Some(u) = WEB_GO.lock().ok().and_then(|mut g| g.take()) { let _ = x.view.load_url(&u); }
        // (clicked: it's given the keyboard, so you can type in it; the overlay stays open till it's closed)
        if v != View::Closed && !testing() && win::held(0x01) && !win::front_is_ours() {
            let hit = win::pointer().is_some_and(|(px, py, _)| { let (a, b) = (px - card.0 - at.0, py - card.1 - at.1); a >= 0 && b >= 0 && a < at.2 && b < at.3 });
            if hit { win::focus(hwnd); let _ = x.view.focus(); ST.with(|s| { let mut s = s.borrow_mut(); s.by_key = true; s.had_focus = true; s.since = ms(); }); }
        }
        true
    });
    if there || WEB_BUSY.with(|b| b.get().1.is_some_and(|t| t.elapsed() < Duration::from_secs(10))) { return; }
    let Some(win) = win.upgrade() else { return };
    WEB_BUSY.with(|b| b.set((true, Some(Instant::now()))));
    if let Ok(d) = omnipulse_core::data_dir() { unsafe { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", d.join("webview")); } }
    use slint::winit_030::WinitWindowAccessor;
    // (a page like any other: nothing of OmniPulse's in it, no downloads, and its pop-ups open in it)
    let view = win.window().with_winit_window(|w| wry::WebViewBuilder::new().with_url(&o.web).with_focused(false).with_bounds(rect(at))
        .with_download_started_handler(|_, _| false)
        .with_new_window_req_handler(|u, _| { if web_url(&u).is_some() { if let Ok(mut g) = WEB_GO.lock() { *g = Some(u); } } wry::NewWindowResponse::Deny })
        .build_as_child(w).ok()).flatten();
    if testing() { println!("selftest: overlay web page made {}, at {at:?} in {hwnd}", view.is_some()); }
    match view {
        Some(view) => WEB.with(|w| *w.borrow_mut() = Some(Web { view, url: o.web.clone(), at, up: true, seen: Instant::now() })),
        None => say("Windows couldn't open the web page. Check that Microsoft Edge WebView2 is installed.".into(), true),
    }
    WEB_BUSY.with(|b| b.set((false, Some(Instant::now()))));
}

/// A card let go of after it was dragged: its new place kept
fn moved(shared: &Shared, o: &Opt) {
    let done = ST.with(|s| {
        let mut s = s.borrow_mut();
        let part = s.dragging?;
        if win::held(0x01) { return None; }
        s.dragging = None;
        let r = if s.full { s.screen.0 } else { s.screen.1 };
        let w = s.wins.iter_mut().find(|w| w.part == part)?;
        let at = win::rect(w.hwnd)?;
        // (Windows' move takes the button's letting go for itself: told here, or the head would stay held)
        w.w.window().dispatch_event(slint::platform::WindowEvent::PointerReleased { position: slint::LogicalPosition::new(4.0, 4.0), button: slint::platform::PointerEventButton::Left });
        if at.0 == w.rect.0 && at.1 == w.rect.1 { return None; }
        w.rect = at;
        let f = |a: i32, from: i32, len: i32| ((a - from) as f64 / len.max(1) as f64 * 10000.0).round() / 10000.0;
        Some((part.to_string(), json!([f(at.0, r[0], r[2] - r[0]), f(at.1, r[1], r[3] - r[1])])))
    });
    let Some((part, at)) = done else { return };
    let mut all = o.spots.as_object().cloned().unwrap_or_default();
    all.insert(part, at);
    keep(shared, "ovSpots", json!(Value::Object(all).to_string()));
}

/// One of its settings changed from the overlay itself: kept, and taken at once
fn keep(shared: &Shared, k: &str, v: Value) { bot_keep(shared, k, v); OPT.with(|c| c.borrow_mut().0 = now_opt(shared)); }

/// The microphones the streaming software has, for the overlay's page: whose they are ("" with none connected), and their names
pub fn mics() -> (String, Vec<String>) {
    ST.with(|s| { let s = s.borrow(); (s.soft["app"].as_str().unwrap_or("").to_string(), s.soft["mics"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()) })
}

/// Its page open: the microphones asked for every few seconds, and the page drawn again when they've changed
fn page_tick(shared: &Shared, o: &Opt) {
    thread_local! { static SHOWN: RefCell<((String, Vec<String>), Vec<String>)> = RefCell::new(Default::default()); }
    if view() != View::Closed { return; }
    let here = shared.borrow().ui.upgrade().is_some_and(|ui| ui.get_page_kind() == "settings" && matches!(ui.get_bot_sheet().as_str(), "overlay" | "games" | "smart"));
    if !here { return; }
    let ask = ST.with(|s| { let mut s = s.borrow_mut(); let a = !s.asking && s.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(4)); if a { s.asking = true; s.asked = Some(Instant::now()); } a });
    if ask { ask_state(shared, o); }
    let now = (mics(), scenes().1);
    if SHOWN.with(|m| { let new = *m.borrow() != now; if new { *m.borrow_mut() = now; } new }) { bot_paint(shared); }
}

/// How the streaming software is now, asked for while it's open
fn ask_state(shared: &Shared, o: &Opt) {
    let done = |v: Value| ST.with(|s| { let mut s = s.borrow_mut(); s.asking = false; s.soft = v; s.filled = None; });
    // (a self-test's picture: a made-up stream, nothing real asked)
    if testing() { return done(json!({ "app": "OBS", "scene": "Gameplay", "scenes": ["Starting", "Gameplay", "BRB", "Ending"], "mic": "Mic/Aux", "mics": ["Mic/Aux", "Guest Mic"], "muted": true, "recording": false, "replay": true, "twitch": true, "raided": true, "watching": 48, "since": std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64 - 5_025_000) })); }
    let Some(p) = plugrun::get(botpage::BOT) else { return done(Value::Null) };
    let (rt, mic, weak) = (shared.borrow().rt.clone(), o.mic.clone(), shared.borrow().ui.clone());
    rt.spawn(async move {
        let v = p.call("overlayState", vec![json!(mic)]).await.unwrap_or(Value::Null);
        let _ = weak.upgrade_in_event_loop(move |_| ST.with(|s| { let mut s = s.borrow_mut(); s.asking = false; s.soft = v; s.filled = None; }));
    });
}

// ---------- what's on it ----------
fn clock(ms: u64) -> String { let s = ms / 1000; if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) } }

/// A name's colour in chat, light enough to read (their own, or their platform's)
/// A chat line's emotes: how many are here (or never will be), the rest fetched
fn settled(shared: &Shared, pieces: &[Piece]) -> usize {
    let mut n = 0;
    for p in pieces {
        let Piece::Pic { url, .. } = p else { continue };
        let seen = EMOTES.with(|e| e.borrow().get(url).map(|x| x.is_some()));
        if seen == Some(true) { n += 1; }
        if seen.is_some() { continue; }
        EMOTES.with(|e| { let mut e = e.borrow_mut(); if e.len() > 400 { e.clear(); } e.insert(url.clone(), None); });
        let (rt, weak, url) = { let a = shared.borrow(); (a.rt.clone(), a.ui.clone(), url.clone()) };
        rt.spawn(async move {
            let px = player::fetch_art(url.clone(), 128).await;
            let _ = weak.upgrade_in_event_loop(move |_| EMOTES.with(|e| { e.borrow_mut().insert(url, Some(px.map(slint::Image::from_rgba8))); }));
        });
    }
    n
}

/// A chat line in pieces to draw: each word, and each emote (its name, until it's here or if it can't be had)
fn bits_of(pieces: &[Piece]) -> Vec<OvBit> {
    let mut out = Vec::new();
    for p in pieces {
        match p {
            Piece::Text(t) => out.extend(t.split_whitespace().map(|w| OvBit { text: w.into(), pic: Default::default(), has: false, big: false })),
            Piece::Pic { url, name, big } => {
                let pic = EMOTES.with(|e| e.borrow().get(url).cloned().flatten().flatten());
                out.push(OvBit { text: name.as_str().into(), has: pic.is_some(), pic: pic.unwrap_or_default(), big: *big });
            }
        }
    }
    out
}

fn ink(m: &Value, light: bool) -> slint::Color {
    let own = m["color"].as_str().and_then(look::Rgb::parse);
    let c = own.unwrap_or(match m["platform"].as_str().unwrap_or("") { "kick" => look::Rgb(0x53, 0xfc, 0x18), "youtube" => look::Rgb(0xff, 0x6b, 0x7f), "tiktok" => look::Rgb(0x25, 0xf4, 0xee), _ => look::Rgb(0xb9, 0x8c, 0xff) });
    look::tune_art(c, light).slint()
}

/// Something that happened on stream, in a few words: (who, what they did). None: not one to show here
pub fn happened(e: &Value) -> Option<(String, String)> {
    let n = e["amount"].as_str().and_then(|a| a.trim().parse::<f64>().ok()).unwrap_or(0.0) as i64;
    let many = |one: &str| format!("{} {one}{}", n.max(1), if n.max(1) == 1 { "" } else { "s" });
    let what = match e["type"].as_str().unwrap_or("") {
        "follow" => "followed".into(), "sub" => "subscribed".into(),
        "resub" => if n > 1 { format!("subscribed for {n} months") } else { "subscribed again".into() },
        "gift" => format!("gifted {}", many("sub")), "bits" => format!("cheered {}", many("bit")), "kicks" => format!("sent {} Kicks", n.max(1)),
        "raid" => format!("raided with {}", many("viewer")), "donation" => format!("donated {}", e["amount"].as_str().unwrap_or("")),
        "reward" => format!("redeemed {}", e["reward"].as_str().or(e["title"].as_str()).unwrap_or("a reward")),
        _ => return None,
    };
    let who = e["user"].as_str().filter(|u| !u.is_empty()).unwrap_or("Someone").to_string();
    Some((who, what))
}

/// What's new since last time: the queue, the keys, chat and what's happened on stream
fn gather(shared: &Shared, s: &mut State, o: &Opt) {
    let Some(ui) = shared.borrow().ui.upgrade() else { return };
    let light = { let b = ui.global::<Theme>().get_plain_panel(); b.red() as u32 + b.green() as u32 + b.blue() as u32 > 384 };
    let a = shared.borrow();
    let mut next: Vec<OvSong> = a.queue.panel().into_iter().skip(1).take(6).map(|(i, q, _)| OvSong {
        title: q.t.title.clone().into(), sub: q.t.artist.clone().into(), by: q.by.clone().into(), at: i as i32,
        art: ROW_ART.with(|c| c.borrow().map.get(&thumb_url(&q.t)).cloned()).unwrap_or_default(),
    }).collect();
    drop(a);
    if testing() && next.is_empty() {
        next = [("Paper Lanterns", "Inkwell", "toast_goblin", 170.0), ("Slow Comet", "Maple & Rust", "", 20.0), ("Fern Theory", "Moss Radio", "BiscuitBandit", 95.0), ("Glass Tides", "Velvet Static", "", 260.0)].iter()
            .map(|(t, s, b, h)| OvSong { title: (*t).into(), sub: (*s).into(), by: (*b).into(), at: 9999, art: sample_art(*h) }).collect();
    }
    if s.data.next.len() != next.len() || !testing() { s.data.next = next; }
    // the stream's keys
    let on = testing() || plugrun::get(botpage::BOT).is_some();
    let st = &s.soft;
    s.data.scenes = if !on || !o.scenes { Vec::new() } else { st["scenes"].as_array().into_iter().flatten().filter_map(|x| x.as_str()).take(8).map(|n| OvKey { id: format!("scene:{n}").into(), label: n.into(), icon: "scene".into(), look: i32::from(st["scene"] == n) }).collect() };
    s.data.live = if on { st["scene"].as_str().unwrap_or("").to_string() } else { String::new() };
    let lit = s.lit.as_ref().filter(|l| l.1.elapsed() < Duration::from_millis(900)).map(|l| l.0.clone());
    s.data.keys = if !on { Vec::new() } else { KEYS.iter().filter(|k| botpage::ticked(&o.keys_off, k.0)).map(|(id, name, icon)| {
        let (l, n) = look(id, st);
        OvKey { id: (*id).into(), label: n.unwrap_or(name).into(), icon: if *id == "mic" && l == 2 { "micoff" } else { icon }.into(), look: if lit.as_deref() == Some(id) && l != 2 { 1 } else { l } }
    }).collect() };
    if on { s.data.keys.extend(o.acts.iter().filter_map(|n| n.strip_prefix("smart:")).filter_map(|i| o.smart.iter().find(|x| x.id == i)).map(|x| { let id = format!("smart:{}", x.id); OvKey { look: i32::from(lit.as_deref() == Some(&id)), id: id.into(), label: x.name.clone().into(), icon: "scene".into() } })); }
    if on { s.data.keys.extend(o.acts.iter().filter(|n| !n.starts_with("smart:")).map(|n| { let id = format!("action:{n}"); OvKey { look: i32::from(lit.as_deref() == Some(&id)), id: id.into(), label: n.rsplit(" > ").next().unwrap_or(n).into(), icon: "action".into() } })); }
    // (one more: the picker, for another)
    if on { s.data.keys.push(OvKey { id: "add-key".into(), label: "Add".into(), icon: "add".into(), look: 0 }); }
    // the parts that are added: the time, how long it's been live, the line being sung
    s.data.clock = time_words();
    let since = st["since"].as_u64().filter(|x| *x > 0);
    let unix = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    s.data.up = match since { Some(t) if on => (format!("Live for {}", clock(unix.saturating_sub(t).max(1000))), st["watching"].as_u64().map(|n| format!("{n} watching")).unwrap_or_default()), _ => Default::default() };
    s.data.lyric = if testing() { ("Neon on the water, we were never far".into(), "Hold the harbour lights until the morning".into()) } else {
        let a = shared.borrow();
        let pos = a.engine.position_ms() + 100;
        let timed = a.lyrics.iter().any(|l| l.ms > 0);
        let i = a.lyrics.iter().rposition(|l| l.ms <= pos);
        let line = |i: usize| a.lyrics.get(i).map(|l| l.text.trim().to_string()).unwrap_or_default();
        if !timed { Default::default() } else { (i.map(line).unwrap_or_default(), line(i.map_or(0, |i| i + 1))) }
    };
    // the picker's lists: every part, every button, and your actions
    if s.adding {
        s.data.all_parts = PINS.iter().map(|(id, name)| OvPart { id: (*id).into(), name: (*name).into(), note: if o.suite || !needs_suite(id) { about(id) } else { "Turn on the Stream Suite to use this." }.into(), on: o.has(id), pinned: o.pinned(id), can: o.suite || !needs_suite(id) }).collect();
        s.data.all_keys = if !on { Vec::new() } else {
            std::iter::once(OvKey { id: "scenes".into(), label: "Your Scenes".into(), icon: "scene".into(), look: i32::from(o.scenes) })
                .chain(KEYS.iter().map(|(id, name, icon)| OvKey { id: (*id).into(), label: (*name).into(), icon: (*icon).into(), look: i32::from(botpage::ticked(&o.keys_off, id)) })).collect()
        };
        let made: Vec<String> = if testing() { ["Hydrate", "Lights > Red", "Lights > Off", "Hype Sound", "Socials"].map(String::from).to_vec() } else {
            shared.borrow().web.prefs["pluginSettings"][botpage::BOT]["actions"].as_array().into_iter().flatten().filter_map(|a| a["name"].as_str()).filter(|n| !n.trim().is_empty() && !n.contains('|')).map(String::from).collect()
        };
        s.data.all_acts = if !on { Vec::new() } else { o.smart.iter().map(|x| { let id = format!("smart:{}", x.id); OvKey { look: i32::from(o.acts.contains(&id)), label: x.name.clone().into(), id: id.into(), icon: "scene".into() } }).chain(made.into_iter().map(|n| OvKey { look: i32::from(o.acts.contains(&n)), label: n.as_str().into(), id: n.into(), icon: "action".into() })).collect() };
    }
    if s.said.as_ref().is_some_and(|x| x.2.elapsed() > Duration::from_secs(if x.1 { 7 } else { 4 })) { s.said = None; }
    // chat: what's new, and what's been taken down
    let j = omnipulse_core::docks::chat_json(s.chat_n, Some(u64::MAX));
    let gone: Vec<u64> = j["gone"].as_array().into_iter().flatten().filter_map(|x| x.as_u64()).collect();
    s.chat.retain(|x| !gone.contains(&x.0));
    for m in j["items"].as_array().into_iter().flatten().filter(|m| m["gone"] != true) {
        let notice = m["notice"].as_str();
        s.chat.push_back((m["n"].as_u64().unwrap_or(0), OvLine { who: m["user"].as_str().unwrap_or("").into(), ink: ink(m, light), text: notice.or(m["text"].as_str()).unwrap_or("").into(), notice: notice.is_some(), bits: Default::default() }, if notice.is_some() { Vec::new() } else { omnipulse_core::emotes::pieces(m) }, usize::MAX));
    }
    while s.chat.len() > 24 { s.chat.pop_front(); }
    s.chat_n = j["last"].as_u64().unwrap_or(0);
    // (its emotes as pictures, once they're here: fetched the first time each is seen)
    for x in s.chat.iter_mut().filter(|x| !x.2.is_empty()) {
        let all = x.2.iter().filter(|p| matches!(p, Piece::Pic { .. })).count();
        let here = if all == 0 { 0 } else { settled(shared, &x.2) };
        // (drawn again only when another one's come)
        if all > 0 && here != x.3 { x.1.bits = ModelRc::new(VecModel::from(bits_of(&x.2))); x.3 = here; }
        if here == all { x.2.clear(); }
    }
    s.data.chat = s.chat.iter().map(|x| x.1.clone()).collect();
    // what's happened on stream since OmniPulse opened (what was there before isn't news)
    let j = omnipulse_core::docks::activity_json(s.feed_n.unwrap_or(u64::MAX));
    if s.feed_n.is_some() { for e in j["items"].as_array().into_iter().flatten() { if let Some((who, what)) = happened(e) { s.feed.push_back((OvLine { who: who.into(), ink: ink(&json!({ "platform": e["platform"] }), light), text: what.into(), notice: false, bits: Default::default() }, Instant::now())); } } }
    s.feed_n = Some(j["last"].as_u64().unwrap_or(0));
    while s.feed.len() > 6 { s.feed.pop_front(); }
    if testing() && s.feed.is_empty() { for (w, t, p) in [("MildPanic", "gifted 5 subs", "twitch"), ("toast_goblin", "followed", "kick")] { s.feed.push_back((OvLine { who: w.into(), ink: ink(&json!({ "platform": p }), light), text: t.into(), notice: false, bits: Default::default() }, Instant::now())); } }
    // (the newest first: two fit)
    s.data.feed = s.feed.iter().rev().take(2).map(|x| x.0.clone()).collect();
    let (said, bad) = s.said.as_ref().map_or((String::new(), false), |x| (x.0.clone(), x.1));
    let why = if !on { "Turn on the Stream Suite for your scenes and stream buttons." } else if st["app"].as_str().unwrap_or("").is_empty() && !st.is_null() { "Connect OBS, Streamlabs Desktop or Meld Studio in the Stream Suite to switch scenes and mute your mic here." } else { "" };
    let watching = st["watching"].as_u64().map(|n| format!("{n} watching")).unwrap_or_default();
    let (held, a) = (s.held, shared.borrow());
    let cur = a.queue.qi.and_then(|i| a.queue.items.get(i));
    let long = a.engine.duration_ms().max(cur.map_or(0, |q| q.t.ms));
    let waiting = if integrations::set(&a.web.prefs, "req") { a.queue.pending_requests().count() as i32 } else { 0 };
    for w in s.wins.iter() {
        let g = w.w.global::<Ov>();
        g.set_said(said.clone().into()); g.set_said_bad(bad); g.set_why(why.into()); g.set_watching(watching.clone().into()); g.set_held(held);
        g.set_has_track(cur.is_some()); g.set_by(cur.map(|q| q.by.clone()).unwrap_or_default().into()); g.set_shuffle(a.shuffle_on); g.set_waiting(waiting);
        g.set_time(clock((long as f32 * ui.get_pos_frac()) as u64).into()); g.set_length(clock(long).into());
    }
}

/// The time as this PC shows it (its own 12 or 24 hours), and the day
#[cfg(windows)]
fn time_words() -> (String, String) {
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_NOSECONDS};
    let (mut a, mut b) = ([0u16; 40], [0u16; 80]);
    let (n, m) = unsafe { (GetTimeFormatEx(None, TIME_NOSECONDS, None, None, Some(&mut a)), GetDateFormatEx(None, ENUM_DATE_FORMATS_FLAGS(0), None, windows::core::w!("dddd d MMMM"), Some(&mut b), None)) };
    let s = |x: &[u16], n: i32| String::from_utf16_lossy(&x[..(n - 1).max(0) as usize]);
    (s(&a, n), s(&b, m))
}
#[cfg(not(windows))]
fn time_words() -> (String, String) { Default::default() }

/// One window given what it shows, in the app's colours
fn show(ui: &AppWindow, w: &Win, v: View, d: &Data, o: &Opt, pinned: bool) {
    let (mt, wt) = (ui.global::<Theme>(), w.w.global::<Theme>());
    let solid = |c: slint::Color| slint::Color::from_rgb_u8(c.red(), c.green(), c.blue());
    wt.set_bg(solid(mt.get_plain_panel())); wt.set_panel(solid(mt.get_plain_panel())); wt.set_elevated(solid(mt.get_menu())); wt.set_menu(solid(mt.get_menu()));
    wt.set_line(mt.get_line()); wt.set_text(mt.get_text()); wt.set_muted(mt.get_muted()); wt.set_on_accent(mt.get_on_accent()); wt.set_motion(mt.get_motion());
    wt.set_accent_own(mt.get_accent()); wt.set_accent_2_own(mt.get_accent_2());
    let g = w.w.global::<Ov>();
    w.w.set_pinned(pinned);
    let is = |k: &str| o.pins.iter().any(|p| p == k);
    g.set_pin_music(is("music")); g.set_pin_next(is("next")); g.set_pin_keys(is("keys")); g.set_pin_chat(is("chat")); g.set_pin_alerts(is("alerts"));
    g.set_live(d.live.clone().into());
    let is = |k: &str| o.pinned(k);
    g.set_pin_clock(is("clock")); g.set_pin_live(is("live")); g.set_pin_lyrics(is("lyrics")); g.set_pin_notes(is("notes")); g.set_pin_web(is("web"));
    g.set_has_music(o.has("music")); g.set_has_next(o.has("next")); g.set_has_keys(o.has("keys")); g.set_has_chat(o.has("chat")); g.set_has_alerts(o.has("alerts"));
    g.set_has_clock(o.has("clock")); g.set_has_live(o.has("live")); g.set_has_lyrics(o.has("lyrics")); g.set_has_notes(o.has("notes")); g.set_has_web(o.has("web"));
    // (its address: not while it's being typed)
    if g.get_web() != o.web.as_str() && !g.get_web_typing() { g.set_web(o.web.as_str().into()); }
    g.set_web_see(o.web_see as i32);
    g.set_clock(d.clock.0.as_str().into()); g.set_day(d.clock.1.as_str().into()); g.set_up_for(d.up.0.as_str().into()); g.set_up_note(d.up.1.as_str().into());
    g.set_lyric(d.lyric.0.as_str().into()); g.set_lyric_next(d.lyric.1.as_str().into()); g.set_suite(o.suite);
    // (your notes: not while they're being typed here)
    if g.get_notes() != o.notes.as_str() && !g.get_noting() { g.set_notes(o.notes.as_str().into()); }
    if w.part == "add" {
        if w.fresh || g.get_all_parts().iter().ne(d.all_parts.iter().cloned()) { fill(&g.get_all_parts(), &d.all_parts, |m| g.set_all_parts(m)); }
        if w.fresh || g.get_all_keys().iter().ne(d.all_keys.iter().cloned()) { fill(&g.get_all_keys(), &d.all_keys, |m| g.set_all_keys(m)); }
        if w.fresh || g.get_all_acts().iter().ne(d.all_acts.iter().cloned()) { fill(&g.get_all_acts(), &d.all_acts, |m| g.set_all_acts(m)); }
    }
    w.w.set_cards(v == View::Cards);
    g.set_song(ui.get_now_title()); g.set_artist(ui.get_now_artist());
    if g.get_art() != ui.get_now_art() { g.set_art(ui.get_now_art()); }
    g.set_playing(ui.get_playing()); g.set_liked(ui.get_now_liked()); g.set_can_like(ui.get_can_like()); g.set_frac(ui.get_pos_frac());
    if testing() && !g.get_has_track() {
        g.set_has_track(true); g.set_song("Neon Harbour".into()); g.set_artist("Velvet Static".into()); g.set_by("MildPanic".into()); g.set_playing(true); g.set_frac(0.42); g.set_time("1:34".into()); g.set_length("3:44".into()); g.set_art(sample_art(330.0));
    }
    // (only what's changed: a list set again is drawn again)
    if w.fresh || g.get_next().iter().ne(d.next.iter().cloned()) { g.set_next(ModelRc::new(VecModel::from(d.next.clone()))); }
    if w.fresh || g.get_scenes().iter().ne(d.scenes.iter().cloned()) { g.set_scenes(ModelRc::new(VecModel::from(d.scenes.clone()))); }
    if w.fresh || g.get_keys().iter().ne(d.keys.iter().cloned()) { g.set_keys(ModelRc::new(VecModel::from(d.keys.clone()))); }
    if w.fresh || g.get_chat().iter().ne(d.chat.iter().cloned()) { g.set_chat(ModelRc::new(VecModel::from(d.chat.clone()))); }
    if w.fresh || g.get_feed().iter().ne(d.feed.iter().cloned()) { g.set_feed(ModelRc::new(VecModel::from(d.feed.clone()))); }
}

/// A list's rows changed where they are when there are as many as before (so what's under the mouse stays), else set anew
fn fill<T: Clone + PartialEq + 'static>(now: &ModelRc<T>, new: &[T], set: impl FnOnce(ModelRc<T>)) {
    if now.row_count() != new.len() || new.is_empty() { return set(ModelRc::new(VecModel::from(new.to_vec()))); }
    for (i, x) in new.iter().enumerate() { if now.row_data(i).as_ref() != Some(x) { now.set_row_data(i, x.clone()); } }
}

/// A self-test's made-up cover
fn sample_art(hue: f32) -> slint::Image {
    let mut b = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(64, 64);
    for (i, p) in b.make_mut_slice().iter_mut().enumerate() { let c = look::hsl((hue + (i % 64 + i / 64) as f32 * 0.7) % 360.0, 0.75, 32.0 + (i / 64) as f32 * 0.5); *p = slint::Rgb8Pixel::new(c.0, c.1, c.2); }
    slint::Image::from_rgb8(b)
}

/// Its settings: Settings > App & Look > Single Monitor
pub fn page_open(shared: &Shared) {
    open_page(shared, "suite");
    bot_act(shared, "sheet:overlay");
}

fn say(text: String, bad: bool) { ST.with(|s| { let mut s = s.borrow_mut(); s.said = (!text.is_empty()).then(|| (text, bad, Instant::now())); s.asked = None; s.filled = None; }) }

/// Something clicked on one of its windows (`part`), or its key pressed
pub fn act(shared: &Shared, part: &str, a: &str) {
    match a {
        "play" | "next" | "prev" | "like" => desktop_action(shared, a),
        "shuffle" => shuffle_toggle(shared),
        "close" => close(shared, true),
        "hold" => ST.with(|s| { let mut s = s.borrow_mut(); s.held = !s.held; }),
        "wide" => open_as(shared, View::Wide, true),
        // (smaller again: the panel, or the cards)
        "less" => { let c = now_opt(shared).cards; open_as(shared, if c { View::Cards } else { View::Panel }, true); }
        "drag" => ST.with(|s| {
            let mut s = s.borrow_mut();
            let Some((p, h)) = s.wins.iter().find(|w| w.part == part).map(|w| (w.part, w.hwnd)) else { return };
            if h != 0 && !testing() { s.dragging = Some(p); win::drag(h); }
        }),
        // (a message to be typed: the keyboard's needed here; it stays open till it's closed or left)
        "focus" => ST.with(|s| {
            let mut s = s.borrow_mut();
            let Some(h) = s.wins.iter().find(|w| w.part == part).map(|w| w.hwnd) else { return };
            if h != 0 && !testing() { win::focus(h); s.by_key = true; s.had_focus = true; s.since = ms(); }
        }),
        "edit" => {
            close(shared, false);
            desktop_action(shared, "show");
            page_open(shared);
            // (what's on it)
            bot_set(shared, "sheetTab", "1");
        }
        // (the picker, on the overlay itself)
        "add" => ST.with(|s| { let mut s = s.borrow_mut(); s.adding = !s.adding; }),
        "suite" => { close(shared, false); desktop_action(shared, "show"); open_page(shared, "suite"); }
        _ => {
            if let Some(p) = a.strip_prefix("part:") {
                // ("part:<how>:<which>": off, on, or pinned)
                if let Some((how, p)) = p.split_once(':') { let o = now_opt(shared); for (k, v) in part_set(&o, p, how) { keep(shared, k, json!(v)); } }
            } else if a == "tick:scenes" { let on = now_opt(shared).scenes; keep(shared, "ovScenes", json!(!on));
            } else if let Some(id) = a.strip_prefix("tick:") {
                let off = now_opt(shared).keys_off;
                let mut l: Vec<&str> = off.split(',').filter(|x| !x.is_empty()).collect();
                if l.contains(&id) { l.retain(|x| *x != id); } else { l.push(id); }
                keep(shared, "ovKeysOff", json!(l.join(",")));
            } else if let Some(n) = a.strip_prefix("action:") {
                let mut l = now_opt(shared).acts;
                if l.iter().any(|x| x == n) { l.retain(|x| x != n); } else { l.push(n.to_string()); }
                keep(shared, "ovActs", json!(l.join("|")));
            } else if let Some(t) = a.strip_prefix("web:") {
                match (t.trim().is_empty(), web_url(t)) {
                    (true, _) => keep(shared, "ovWeb", json!("")),
                    (_, Some(u)) => keep(shared, "ovWeb", json!(u)),
                    _ => say("That isn't a web address. Try one like twitch.tv or https://example.com/page.".into(), true),
                }
            } else if a == "webagain" { WEB.with(|w| if let Some(w) = w.borrow().as_ref() { let _ = w.view.load_url(&w.url); });
            } else if let Some(n) = a.strip_prefix("webtry:").and_then(|n| n.parse::<u8>().ok()) { ST.with(|s| s.borrow_mut().web_try = Some(n.min(90)));
            } else if let Some(n) = a.strip_prefix("websee:").and_then(|n| n.parse::<u8>().ok()) {
                ST.with(|s| s.borrow_mut().web_try = None);
                keep(shared, "ovWebSee", json!(n.min(90).to_string()));
            } else if let Some(t) = a.strip_prefix("notes:") { keep(shared, "ovNotes", json!(t.chars().take(1000).collect::<String>()));
            } else if let Some(f) = a.strip_prefix("seek:").and_then(|f| f.parse::<f32>().ok()) {
                let ui = shared.borrow().ui.upgrade();
                if let Some(ui) = ui { ui.invoke_seek(f); }
            } else if let Some(i) = a.strip_prefix("queue:").and_then(|i| i.parse::<usize>().ok()) {
                if i < shared.borrow().queue.items.len() { shared.borrow_mut().queue.qi = Some(i); start(shared); }
            } else if let Some(t) = a.strip_prefix("say:") {
                ask(shared, "dock", vec![json!({ "do": "say", "text": t, "platform": "all" })]);
            } else if let Some((how, p)) = a.split_once(':').filter(|x| matches!(x.0, "pin" | "unpin")) {
                let o = now_opt(shared);
                keep(shared, "ovPins", json!(pin(&o, p, how == "pin")));
            } else if a == "key:add-key" { act(shared, part, "add");
            } else if let Some(k) = a.strip_prefix("key:") { key(shared, k); }
        }
    }
    ST.with(|s| s.borrow_mut().filled = None);
}

/// The chatbot asked for something, and what it says shown on the overlay (closed: on the app's status line)
fn ask(shared: &Shared, method: &'static str, args: Vec<Value>) {
    if testing() { return; }
    let shut = view() == View::Closed;
    let tell = move |ui: &AppWindow, t: String, bad: bool| if shut { if !t.is_empty() { ui.set_status(t.into()); } } else { say(t, bad); };
    let Some(p) = plugrun::get(botpage::BOT) else {
        let ui = shared.borrow().ui.upgrade();
        if let Some(ui) = ui { tell(&ui, "Turn the Suite on first.".into(), true); }
        return;
    };
    let (rt, weak) = (shared.borrow().rt.clone(), shared.borrow().ui.clone());
    rt.spawn(async move {
        let r = p.call(method, args).await;
        let _ = weak.upgrade_in_event_loop(move |ui| match r { Ok(v) => tell(&ui, v.as_str().unwrap_or("").to_string(), false), Err(e) => tell(&ui, e, true) });
    });
}

fn key(shared: &Shared, k: &str) {
    if k == "add-game" {
        // (the game's in front again first: it's the one that's read)
        close(shared, true);
        let s = shared.clone();
        return slint::Timer::single_shot(Duration::from_millis(200), move || category_from_front(&s, procwatch::front()));
    }
    ST.with(|s| s.borrow_mut().lit = Some((k.to_string(), Instant::now())));
    let mic = now_opt(shared).mic;
    ask(shared, "overlayDo", vec![json!(k), json!(mic)]);
}

/// For the self-test: every window that's up, drawn where it goes over a made-up game, and what's so about each
pub fn shot(shared: &Shared, path: &str) {
    let main = main_hwnd(shared);
    let mut pics: Vec<(usize, Rect, u8, slint::SharedPixelBuffer<slint::Rgba8Pixel>)> = Vec::new();
    let (sw, sh, x0, wide) = ST.with(|s| {
        let s = s.borrow();
        for w in s.wins.iter().filter(|w| w.shown) {
            println!("selftest: overlay {:?} {}: {:?}, at {:?} size {:?}, hidden from capture {}, clicks through {:?}, {} of {}, really {}", s.view, w.part, w.rect, w.w.window().position(), w.w.window().size(), win::hidden_from_capture(w.hwnd), w.through, w.fade, w.to, win::solid(w.hwnd));
            if let Ok(p) = w.w.window().take_snapshot() { pics.push((win::depth(w.hwnd), w.rect, w.to, p)); }
        }
        let r = s.screen.0;
        (r[2] - r[0], r[3] - r[1], r[0], s.view == View::Wide)
    });
    if wide { if let Some(ui) = shared.borrow().ui.upgrade() { if let (Some(r), Ok(p)) = (win::rect(main), ui.window().take_snapshot()) { println!("selftest: overlay the app at {r:?}, hidden from capture {}", win::hidden_from_capture(main)); pics.push((win::depth(main), r, 255, p)); } } }
    // (as they're stacked on the screen: the lowest drawn first)
    pics.sort_by_key(|p| std::cmp::Reverse(p.0));
    if pics.is_empty() { println!("selftest: overlay: nothing up"); }
    let mut img = image::RgbaImage::from_fn(sw as u32, sh as u32, |x, y| {
        let (fx, fy) = (x as f32 / sw as f32, y as f32 / sh as f32);
        let hill = 0.62 + (fx * 9.0).sin() * 0.05 + (fx * 23.0).sin() * 0.02;
        if fy > hill { image::Rgba([34, 30, 48, 255]) } else { image::Rgba([(40.0 + fy * 260.0) as u8, (60.0 + fy * 110.0) as u8, (110.0 - fy * 20.0) as u8, 255]) }
    });
    for (_, r, a, p) in &pics {
        let (w, h) = (p.width() as i32, p.height() as i32);
        for (i, c) in p.as_slice().iter().enumerate() {
            let (x, y) = (i as i32 % w, i as i32 / w);
            // (Windows rounds its corners)
            let (dx, dy) = ((8 - x.min(w - 1 - x)).max(0), (8 - y.min(h - 1 - y)).max(0));
            if w < sw && dx * dx + dy * dy > 64 { continue; }
            let (tx, ty) = (r.0 - x0 + x, r.1 + y);
            if tx < 0 || ty < 0 || tx >= sw || ty >= sh { continue; }
            let q = img.get_pixel_mut(tx as u32, ty as u32);
            for (k, n) in [c.r, c.g, c.b].into_iter().enumerate() { q.0[k] = ((n as u32 * *a as u32 + q.0[k] as u32 * (255 - *a as u32)) / 255) as u8; }
        }
    }
    let _ = img.save(path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_edge_opens_after_a_hold_and_shuts_once_the_mouse_has_left() {
        let mut e = Edge::default();
        assert!(!e.open(0, true, 400) && !e.open(300, true, 400));
        // (brushed past: started again)
        assert!(!e.open(320, false, 400) && !e.open(340, true, 400) && !e.open(700, true, 400));
        assert!(e.open(745, true, 400));
        assert!(!e.shut(800, true) && !e.shut(900, false) && !e.shut(1200, false) && !e.shut(1250, true) && !e.shut(1300, false));
        assert!(e.shut(1760, false));
    }

    #[test]
    fn its_settings_have_defaults_and_its_key_can_be_taken_away() {
        let o = opt(&Map::new());
        assert!(!o.on && o.edge && !o.seen && o.open_key == OPEN_KEY && o.mic_key.is_empty() && o.hold == 400);
        let o = opt(json!({ "ovOn": true, "ovKeyOpen": "none", "ovNotIn": "Destiny2.exe, chess", "ovActs": "Hydrate|Lights > Red" }).as_object().unwrap());
        assert!(o.on && o.open_key.is_empty() && o.not_in == ["destiny2", "chess"] && o.acts == ["Hydrate", "Lights > Red"], "{o:?}");
    }

    #[test]
    fn keys_are_named_and_the_ones_you_type_with_need_another() {
        assert_eq!((vk_name(0x4F).as_deref(), vk_name(0x7C).as_deref(), vk_name(0x65).as_deref(), vk_name(0x91).as_deref()), (Some("O"), Some("F13"), Some("Numpad5"), Some("ScrollLock")));
        assert!(alone("O") && alone("Space") && !alone("Ctrl+O") && !alone("F13") && !alone("Pause") && !alone("Numpad5"));
        assert!(is_hotkey("Ctrl+Alt+O") && !is_hotkey("pad:Back+Start") && !is_hotkey("mouse:4") && !is_hotkey(""));
        assert_eq!((key_words("pad:Back+Start"), key_words("mouse:4"), key_words("midi:Launchpad|note|1|60")), ("Controller: Back + Start".into(), "Mouse Button 4".into(), "Launchpad: Pad or Key 60".into()));
        // (every key that can be picked is one Windows can be asked for)
        for vk in 0..256 { if let Some(n) = vk_name(vk) { assert!(n.parse::<global_hotkey::hotkey::HotKey>().is_ok(), "{n}"); } }
    }

    #[test]
    fn it_goes_down_its_side_and_its_keys_show_how_things_are() {
        let (all, work) = ([0, 0, 1920, 1080], [0, 0, 1920, 1032]);
        let at = |v: View, o: &Opt, full: bool, p: &str| places(v, o, (all, work), full, 1.0, 9, 4).into_iter().find(|x| x.0 == p).map(|x| x.1);
        let (o, left) = (opt(&Map::new()), opt(json!({ "ovSide": "left" }).as_object().unwrap()));
        assert_eq!((at(View::Panel, &o, false, "all"), at(View::Panel, &left, true, "all")), (Some((1538, 10, 372, 1012)), Some((10, 10, 372, 1060))));
        // (the whole app: your keys beside it, on the side away from the edge)
        let (k, m) = (at(View::Wide, &o, true, "strip").unwrap(), at(View::Wide, &o, true, "app").unwrap());
        assert!(k.0 + k.2 <= m.0 && m.0 + m.2 == 1910 && m.2 >= 1000, "{k:?} {m:?}");
        let (k, m) = (at(View::Wide, &left, true, "strip").unwrap(), at(View::Wide, &left, true, "app").unwrap());
        assert!(m.0 == 10 && m.0 + m.2 <= k.0, "{k:?} {m:?}");
        let st = json!({ "app": "OBS", "muted": true, "recording": false, "replay": null, "twitch": true, "raided": false });
        assert_eq!((look("mic", &st), look("record", &st).0, look("clip", &st).0, look("shoutout", &st).0), ((2, Some("Mic Muted")), 0, 0, 3));
        assert_eq!((look("mic", &Value::Null).0, look("clip", &Value::Null).0), (3, 3));
        assert!(KEYS.iter().map(|k| format!("{}={}", k.0, k.1)).collect::<Vec<_>>().join("|") == KEY_TICKS);
    }

    #[test]
    fn the_cards_fit_the_screen_and_dont_overlap_and_pins_stay_where_theyre_put() {
        for (w, h) in [(1280, 720), (1366, 768), (1600, 900), (1920, 1080), (2560, 1440), (3440, 1440)] {
            let s = ([0, 0, w, h], [0, 0, w, h - 48]);
            for o in [opt(&Map::new()), opt(json!({ "ovPins": "music,next,chat,alerts,keys" }).as_object().unwrap()), opt(json!({ "ovExtra": "clock,live,lyrics,notes" }).as_object().unwrap()), opt(json!({ "ovOff": "music,keys", "ovExtra": "lyrics" }).as_object().unwrap()),
                opt(json!({ "ovExtra": "web" }).as_object().unwrap()), opt(json!({ "ovExtra": "clock,live,lyrics,notes,web", "ovPins": "web,chat", "ovWebSize": "large", "ovSide": "left" }).as_object().unwrap()), opt(json!({ "ovOff": "keys", "ovExtra": "web" }).as_object().unwrap())] {
                for v in [View::Closed, View::Panel, View::Wide, View::Cards] {
                    let l = places(v, &o, s, true, 1.0, 12, 8);
                    for (i, (p, a)) in l.iter().enumerate() {
                        assert!(a.0 >= 0 && a.1 >= 0 && a.0 + a.2 <= w && a.1 + a.3 <= h && a.2 > 60 && a.3 > 40, "{v:?} {w}x{h} {p} {a:?}");
                        if v != View::Cards || *p == "dim" { continue; }
                        for (q, b) in &l[i + 1..] { assert!(a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1, "{w}x{h}: {p} {a:?} over {q} {b:?}"); }
                    }
                }
            }
        }
        // (all of them pinned: none over another, on any screen; and see-through as it's set)
        for (w, h) in [(1280, 720), (1920, 1080)] {
            let l = places(View::Closed, &opt(json!({ "ovPins": "music,next,chat,alerts,keys" }).as_object().unwrap()), ([0, 0, w, h], [0, 0, w, h - 48]), false, 1.0, 9, 4);
            assert_eq!(l.len(), 5);
            for (i, (p, a)) in l.iter().enumerate() { for (q, b) in &l[i + 1..] { assert!(a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1, "{w}x{h}: {p} {a:?} over {q} {b:?}"); } }
            // (and with everything added, in a second column if there's no room in one)
            for side in ["right", "left"] {
                let o = opt(json!({ "ovSide": side, "ovExtra": "clock,live,lyrics,notes,web", "ovPins": "music,next,chat,alerts,keys,clock,live,lyrics,notes,web" }).as_object().unwrap());
                let l = places(View::Closed, &o, ([0, 0, w, h], [0, 0, w, h - 48]), false, 1.0, 9, 4);
                assert_eq!(l.len(), PINS.len());
                for (i, (p, a)) in l.iter().enumerate() {
                    assert!(a.0 >= 0 && a.0 + a.2 <= w && a.1 >= 0 && a.1 + a.3 <= h - 48, "{w}x{h}: {p} {a:?}");
                    for (q, b) in &l[i + 1..] { assert!(a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1, "{w}x{h}: {p} {a:?} over {q} {b:?}"); }
                }
            }
        }
        assert_eq!([json!({}), json!({ "ovPinSee": "65" }), json!({ "ovPinSee": 200 })].map(|v| opt(v.as_object().unwrap()).see), [40, 65, 80]);
        // (closed: only what's pinned; moved: where it was put, kept on the screen)
        let s = ([0, 0, 1920, 1080], [0, 0, 1920, 1080]);
        let names = |o: &Opt| places(View::Closed, o, s, true, 1.0, 9, 4).into_iter().map(|x| x.0).collect::<Vec<_>>();
        assert_eq!(names(&opt(&Map::new())), ["chat", "alerts"]);
        assert!(names(&opt(json!({ "ovPins": "none" }).as_object().unwrap())).is_empty());
        let o = opt(json!({ "ovSpots": "{\"chat\":[0.1,0.5],\"alerts\":[2,2]}" }).as_object().unwrap());
        let l = places(View::Closed, &o, s, true, 1.0, 9, 4);
        assert_eq!((l[0].1.0, l[0].1.1), (192, 540));
        assert!(l[1].1.0 + l[1].1.2 <= 1920 && l[1].1.1 + l[1].1.3 <= 1080);
        assert_eq!((pin(&o, "chat", false), pin(&o, "music", true)), ("alerts".into(), "chat,alerts,music".into()));
        // (a part taken off, added, pinned: what's kept; and without the Suite, only what isn't its own)
        let had = |v: Value, p: &str, how: &str| { let mut m = v.as_object().unwrap().clone(); for (k, x) in part_set(&opt(&m.clone()), p, how) { m.insert(k.into(), json!(x)); } let o = opt(&m); (o.has(p), o.pinned(p)) };
        assert_eq!([had(json!({}), "music", "off"), had(json!({}), "chat", "off"), had(json!({}), "clock", "on"), had(json!({}), "clock", "pin"), had(json!({ "ovExtra": "clock", "ovPins": "clock" }), "clock", "on"), had(json!({ "ovOff": "music" }), "music", "pin")],
            [(false, false), (false, false), (true, false), (true, true), (true, false), (true, true)]);
        let mut bare = opt(json!({ "ovExtra": "clock,live" }).as_object().unwrap());
        bare.suite = false;
        assert_eq!(PINS.iter().map(|p| p.0).filter(|p| bare.has(p)).collect::<Vec<_>>(), ["music", "next", "clock"]);
        // (the picker: beside the panel, on the screen, whichever side it's on)
        for side in ["right", "left"] {
            let o = opt(json!({ "ovSide": side }).as_object().unwrap());
            let l = places(View::Panel, &o, s, true, 1.0, 9, 4);
            let (a, b) = (add_place(&l, &o, s, true, 1.0), l.iter().find(|x| x.0 == "all").unwrap().1);
            assert!((a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0) && a.0 >= 0 && a.0 + a.2 <= 1920, "{side} {a:?} {b:?}");
        }
        assert_eq!(pin(&opt(json!({ "ovPins": "chat" }).as_object().unwrap()), "chat", false), "none");
    }

    #[test]
    fn a_web_pages_address_is_only_ever_a_web_page() {
        assert_eq!(["twitch.tv/popout/x/chat", " https://a.b/c?d=e ", "HTTP://a.b", "localhost:8080/x", "127.0.0.1:7979"].map(|a| web_url(a).unwrap_or_default()),
            ["https://twitch.tv/popout/x/chat", "https://a.b/c?d=e", "HTTP://a.b", "http://localhost:8080/x", "http://127.0.0.1:7979"]);
        for a in ["", "hello", "two words.com", "file:///C:/x", "javascript:alert(1)", "C:\\x.html", "a.b:80x", "https://", ".com"] { assert_eq!(web_url(a), None, "{a}"); }
        let o = opt(json!({ "ovExtra": "web", "ovWeb": "twitch.tv", "ovWebSee": "200" }).as_object().unwrap());
        assert_eq!((o.web.as_str(), o.web_see, o.has("web"), o.pinned("web")), ("https://twitch.tv", 90, true, false));
        // (there while it's open, clear of the panel; once it's closed, only if it's pinned)
        let s = ([0, 0, 1920, 1080], [0, 0, 1920, 1080]);
        for side in ["left", "right"] { for size in ["small", "", "large"] {
            let o = opt(json!({ "ovExtra": "web", "ovWeb": "twitch.tv", "ovSide": side, "ovWebSize": size }).as_object().unwrap());
            assert!(places(View::Closed, &o, s, true, 1.0, 9, 4).iter().all(|x| x.0 != "web"));
            let l = places(View::Panel, &o, s, true, 1.0, 9, 4);
            let at = |p: &str| l.iter().find(|x| x.0 == p).unwrap().1;
            for p in ["all", "chat"] { let (a, b) = (at("web"), at(p)); assert!(a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0, "{side} {size}: {a:?} over {p} {b:?}"); }
        } }
    }

    #[test]
    fn what_happens_on_stream_is_said_in_a_line() {
        let l = |v: Value| happened(&v).map(|x| x.1);
        assert_eq!(l(json!({ "type": "follow", "user": "Ann" })).as_deref(), Some("followed"));
        assert_eq!(l(json!({ "type": "gift", "user": "Ann", "amount": "5" })).as_deref(), Some("gifted 5 subs"));
        assert_eq!(l(json!({ "type": "raid", "user": "Ann", "amount": "1" })).as_deref(), Some("raided with 1 viewer"));
        assert_eq!(l(json!({ "type": "command", "user": "Ann" })), None);
    }
}
