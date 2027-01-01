//! The Desk Pet (WIP), a widget at /pet: a cat, a dog or another animal at a desk that taps when you type, moves its paw with your mouse, holds a
//! controller when you do, and talks when you talk. The page asks for how things are now (/pet.json) and draws it.
//!
//! What's typed is never known to the page, nor kept here: only that a key on the left or the right went down, and
//! roughly how far along. The one exception's asked for (Show Game Keys): W A S D, the arrows and a few more, only while
//! a game's full screen. All of it runs only while something has the page open.
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

static BUTTONS: AtomicU32 = AtomicU32::new(0);
static WHEEL: AtomicU32 = AtomicU32::new(0);
/// each side of the keyboard: keys pressed so far, how many are down now, and where the last one was (0 to 3, left to right)
static HITS: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static HELD: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];
static ZONE: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(3)];
/// the game keys down now (GAME_KEYS, a bit each), and whether they may be shown
static KEYS: AtomicU32 = AtomicU32::new(0);
static KEYS_OK: AtomicBool = AtomicBool::new(false);
static LAST: Mutex<Option<Instant>> = Mutex::new(None);
static WATCHING: AtomicBool = AtomicBool::new(false);
static MIC: Mutex<Option<(String, omnipulse_audio::mic::Mic)>> = Mutex::new(None);
/// its settings, saved and (while its page is open in the app) as they are there
static OPTS: Mutex<(String, Option<String>)> = Mutex::new((String::new(), None));

/// The song playing, for dancing to: where it was when last told, and its beats once they've been measured
struct Song { key: String, on: bool, ms: f64, at: Instant, tried: Instant, beats: Option<Beats> }
static SONG: Mutex<Option<Song>> = Mutex::new(None);

/// A song's beats: when each is (ms into the song), how long one is on average, and which of them is a bar's first,
/// and how loud it is at each (0 to 1). `step`: how many of its beats one move takes (a fast song's danced to at half
/// its tempo). `whole`: measured from the whole song, so there's nothing better to come
#[derive(Clone)]
pub struct Beats { at: Vec<f64>, period: f64, one: usize, loud: Vec<f32>, step: f64, whole: bool,
    /// its tempo's the one published for the song (or none is known)
    sure: bool }

impl Beats {
    pub fn of(m: &omnipulse_core::rhythm::Measured) -> Option<Self> {
        let r = &m.rhythm;
        if !(200.0..2000.0).contains(&r.period_ms) { return None; }
        let from = m.from_ms as f64;
        let at: Vec<f64> = if r.beats.is_empty() { vec![from + r.first_beat_ms] } else { r.beats.iter().map(|b| from + b).collect() };
        let step = if r.period_ms < 400.0 { 2.0 } else if r.period_ms > 925.0 { 0.5 } else { 1.0 };
        Some(Beats { at, period: r.period_ms, one: r.downbeat % 4, loud: loudness(&r.beat_db), step, whole: false, sure: true })
    }
    /// Held against the tempo published for the song: the same, or half or double it, is right. Its beats stay our own
    pub fn checked(mut self, bpm: Option<f64>) -> Self { self.check(bpm); self }
    fn check(&mut self, bpm: Option<f64>) { self.sure = bpm.is_none_or(|b| [1.0, 2.0, 0.5].iter().any(|k| (60_000.0 / self.period * k / b - 1.0).abs() <= 0.02)); }
    /// Whether these are to take the place of the ones there are: one at the right tempo first, then of more of the song
    fn over(&self, old: Option<&Beats>) -> bool { old.is_none_or(|a| if a.sure != self.sure { self.sure } else { self.whole || self.at.last() > a.at.last() }) }
    /// Measured from all of the song
    pub fn whole(mut self) -> Self { self.whole = true; self }
    /// Beats heard further on in the same song, put after these: the count goes on through them, so where the bar is
    /// doesn't change. A part read at double these beats' tempo, or half, is the same tempo
    fn then(&mut self, mut more: Beats) {
        if more.at.len() < 4 || self.at.is_empty() { return; }
        // (heard from as early on, and further: the better reading of the two, as it is)
        if more.at[0] - more.period / 2.0 <= self.at[0] { if more.at.last() > self.at.last() { *self = more; } return; }
        let r = more.period / self.period;
        if (0.46..0.54).contains(&r) {
            // (every other one: the ones on these beats)
            let (n, p) = ((more.at[0] - self.at[self.at.len() - 1]) / self.period, more.period);
            let off = usize::from((n - n.round()).abs() > 0.25);
            let two = |i: usize| i % 2 == off;
            more.at = more.at.iter().enumerate().filter(|(i, _)| two(*i)).map(|(_, b)| *b).collect();
            more.loud = more.loud.iter().enumerate().filter(|(i, _)| two(*i)).map(|(_, b)| *b).collect();
            more.period = p * 2.0;
        } else if (1.85..2.15).contains(&r) {
            let at = std::mem::take(&mut more.at);
            for w in at.windows(2) { more.at.extend([w[0], (w[0] + w[1]) / 2.0]); }
            more.at.extend(at.last());
            let n = more.at.len();
            more.loud = (0..n).filter_map(|i| more.loud.get(i / 2).copied()).collect();
            more.period /= 2.0;
        }
        let keep = self.at.partition_point(|b| *b < more.at[0] - more.period / 2.0);
        if keep == 0 { return; }
        // (one a beat's loudness is known for has its place in both)
        self.at.truncate(keep);
        self.loud.resize(keep, 0.6);
        // (a gap between them: beats carried on through it)
        let (last, first) = (self.at[keep - 1], more.at[0]);
        let gap = ((first - last) / more.period).round().max(1.0) as usize;
        for i in 1..gap { self.at.push(last + (first - last) * i as f64 / gap as f64); self.loud.push(*self.loud.last().unwrap_or(&0.6)); }
        more.loud.resize(more.at.len(), 0.6);
        self.at.append(&mut more.at);
        self.loud.append(&mut more.loud);
        self.period = more.period;
    }
    /// How loud the song is at a moment, 0 to 1 (None: not measured)
    pub fn level(&self, ms: f64) -> Option<f32> { self.loud.get(self.at.partition_point(|b| *b <= ms).saturating_sub(1).min(self.loud.len().saturating_sub(1))).copied() }
    /// How many beats in a moment is, counted from a bar's first beat (so 0, 4, 8... are each a bar's), and a beat's
    /// length there. Before the first measured one and after the last, the tempo carries on. A fast song (over 150)
    /// is danced to at half its tempo, and a very slow one at double
    pub fn count(&self, ms: f64) -> (f64, f64) {
        let n = self.at.len();
        let i = self.at.partition_point(|b| *b <= ms);
        let (b, p) = if i == 0 { ((ms - self.at[0]) / self.period, self.period) }
            else if i == n { ((n - 1) as f64 + (ms - self.at[n - 1]) / self.period, self.period) }
            else { let p = (self.at[i] - self.at[i - 1]).max(1.0); ((i - 1) as f64 + (ms - self.at[i - 1]) / p, p) };
        let b = b - self.one as f64;
        (b / self.step, p * self.step)
    }
}

/// How loud a song is around each beat, 0 to 1: against its own loud parts, or against a song that's loud at all if it
/// never is, so a soft song stays soft. Over the two bars around a beat, so a drum on its own doesn't jolt it
fn loudness(db: &[f32]) -> Vec<f32> {
    if db.is_empty() { return Vec::new(); }
    let near: Vec<f32> = (0..db.len()).map(|i| { let w = &db[i.saturating_sub(3)..(i + 5).min(db.len())]; w.iter().sum::<f32>() / w.len() as f32 }).collect();
    let mut by = near.clone();
    by.sort_by(f32::total_cmp);
    let top = by[(by.len() - 1) * 9 / 10].max(-17.0);
    near.iter().map(|v| ((v - top) / 13.0 + 1.0).clamp(0.0, 1.0)).collect()
}

/// What's playing and where it is, told often. `beats`: looked up for a new song, then every 2 seconds until all of it's
/// been measured: what's known of more of the song takes the place of what was known of less
pub fn song(key: &str, on: bool, ms: u64, beats: impl FnOnce() -> Option<Beats>) {
    let Ok(mut s) = SONG.lock() else { return };
    let now = Instant::now();
    if s.as_ref().is_none_or(|s| s.key != key) { *s = Some(Song { key: key.into(), on, ms: 0.0, at: now, tried: now, beats: beats() }); }
    else if let Some(s) = s.as_mut() { if s.beats.as_ref().is_none_or(|b| !b.whole || !b.sure) && s.tried.elapsed() > Duration::from_secs(2) {
        s.tried = now;
        if let Some(b) = beats() { if b.over(s.beats.as_ref()) { s.beats = Some(b); } }
    } }
    if let Some(s) = s.as_mut() { s.on = on; s.ms = ms as f64; s.at = now; }
}

/// The song's beat now, while it plays: how many in, counted from a bar's first, how long one is, and how loud it is there
/// (None: nothing's playing, or its beat isn't known)
pub fn beat() -> Option<(f64, f64, f32)> {
    let s = SONG.lock().ok()?;
    let s = s.as_ref().filter(|s| s.on)?;
    let b = s.beats.as_ref()?;
    let ms = s.ms + s.at.elapsed().as_secs_f64() * 1000.0;
    let (n, p) = b.count(ms);
    Some((n, p, b.level(ms).unwrap_or(0.6)))
}
/// The song's beat now, in words (a self-test)
pub fn say() -> String {
    let s = SONG.lock().ok();
    let Some(s) = s.as_ref().and_then(|s| s.as_ref()) else { return "no song".into() };
    let ms = s.ms + if s.on { s.at.elapsed().as_secs_f64() * 1000.0 } else { 0.0 };
    match &s.beats { Some(b) => format!("song {ms:.0} ms, beat {:.3}, {:.2} BPM, {} beats known, whole {}", b.count(ms).0 * b.step, 60_000.0 / b.period, b.at.len(), b.whole), None => format!("song {ms:.0} ms, not known yet") }
}
/// Whether the app's visualisers are moving, so the beat's kept for them too
static SEEN: AtomicBool = AtomicBool::new(false);
pub fn watch_beat(on: bool) { SEEN.store(on, Relaxed); }
pub fn beat_wanted() -> bool { SEEN.load(Relaxed) || omnipulse_core::widget::cat_wanted() }
/// Its settings, as saved
pub fn saved() -> String { OPTS.lock().map(|o| o.0.clone()).unwrap_or_default() }

/// Whether the song playing still needs its beats (so a first quick reading is worth taking)
pub fn needs_beats(key: &str) -> bool { SONG.lock().is_ok_and(|s| s.as_ref().is_some_and(|s| s.key == key && s.beats.is_none())) }
/// (never over ones already there: what's saved of a song is of more of it)
pub fn set_beats(key: &str, b: Beats) { if let Ok(mut s) = SONG.lock() { if let Some(s) = s.as_mut().filter(|s| s.key == key && s.beats.is_none()) { s.beats = Some(b); } } }
/// Whether the song playing isn't measured whole, so it's worth listening on
pub fn listens_on(key: &str) -> bool { SONG.lock().is_ok_and(|s| s.as_ref().is_some_and(|s| s.key == key && s.beats.as_ref().is_none_or(|b| !b.whole || !b.sure))) }
/// The tempo published for the song playing, once it's known: the beats there are held against it
/// (kept for the first quick reading too, `bpm_of`)
static BPM: Mutex<(String, f64)> = Mutex::new((String::new(), 0.0));
pub fn bpm_of(key: &str) -> Option<f64> { BPM.lock().ok().filter(|b| b.0 == key && b.1 > 0.0).map(|b| b.1) }
pub fn published(key: &str, bpm: f64) { if let Ok(mut b) = BPM.lock() { *b = (key.into(), bpm); } if let Ok(mut s) = SONG.lock() { if let Some(b) = s.as_mut().filter(|s| s.key == key).and_then(|s| s.beats.as_mut()) { b.check(Some(bpm)); } } }
/// More of the song playing, as it was just heard
pub fn more_beats(key: &str, b: Beats) {
    let Ok(mut s) = SONG.lock() else { return };
    let Some(s) = s.as_mut().filter(|s| s.key == key) else { return };
    match &mut s.beats { Some(a) if a.sure == b.sure => if !a.whole { a.then(b) }, Some(a) => if b.sure { *a = b }, None => s.beats = Some(b) }
}

/// The keys a game's played with: (scan code, 1 for the extended ones), and its name for the page
const GAME_KEYS: [((u16, u16), &str); 24] = [((0x02, 0), "1"), ((0x03, 0), "2"), ((0x04, 0), "3"), ((0x05, 0), "4"), ((0x06, 0), "5"), ((0x07, 0), "6"), ((0x08, 0), "7"),
    ((0x10, 0), "q"), ((0x11, 0), "w"), ((0x12, 0), "e"), ((0x13, 0), "r"), ((0x1e, 0), "a"), ((0x1f, 0), "s"), ((0x20, 0), "d"), ((0x21, 0), "f"),
    ((0x2a, 0), "shift"), ((0x1d, 0), "ctrl"), ((0x39, 0), "space"), ((0x0f, 0), "tab"), ((0x2e, 0), "c"), ((0x48, 1), "up"), ((0x50, 1), "down"), ((0x4b, 1), "left"), ((0x4d, 1), "right")];

/// How far along the keyboard a key is, 0 (left) to 1 (right), by its scan code
fn along(code: u16, ext: bool) -> f32 {
    if ext { return if matches!(code, 0x38 | 0x1d) { 0.75 } else { 1.0 }; }
    let of = |from: u16, start: f32| (start + (code - from) as f32) / 13.0;
    match code {
        0x01 | 0x0f | 0x3a | 0x2a | 0x1d | 0x29 => 0.0,
        0x02..=0x0e => of(0x02, 0.5),
        0x10..=0x1c => of(0x10, 1.0),
        0x1e..=0x28 => of(0x1e, 1.3),
        0x2c..=0x36 => of(0x2c, 1.8),
        0x38 => 0.2,
        0x39 => 0.4,
        0x3b..=0x44 => of(0x3b, 1.0),
        _ => 1.0,
    }
    .clamp(0.0, 1.0)
}

fn touched() { if let Ok(mut l) = LAST.lock() { *l = Some(Instant::now()); } }

/// The keys down now: which they are is known only here, to tell a key held down from one pressed again
#[derive(Default)]
struct Down { keys: Vec<(u16, bool, u16)> }

impl Down {
    fn key(&mut self, code: u16, ext: bool, vk: u16, up: bool) {
        let have = self.keys.iter().position(|k| k.0 == code && k.1 == ext);
        match (up, have) {
            (true, Some(i)) => { self.keys.swap_remove(i); }
            (false, None) if self.keys.len() < 32 => {
                self.keys.push((code, ext, vk));
                let x = along(code, ext);
                let side = usize::from(x >= 0.5);
                HITS[side].fetch_add(1, Relaxed);
                ZONE[side].store((x * 3.99) as u32, Relaxed);
                touched();
            }
            _ => return,
        }
        self.tell();
    }
    fn tell(&self) {
        for side in 0..2 { HELD[side].store(self.keys.iter().filter(|k| usize::from(along(k.0, k.1) >= 0.5) == side).count() as u32, Relaxed); }
        KEYS.store(GAME_KEYS.iter().enumerate().filter(|(_, g)| self.keys.iter().any(|k| k.0 == g.0.0 && u16::from(k.1) == g.0.1)).fold(0, |a, (i, _)| a | 1 << i), Relaxed);
    }
}

/// Where the paw is on its pad, one way (across, or up and down), -1 to 1. It goes by where the pointer is over all
/// your screens together, so going from one to the next is one smooth move, never a jump back across the pad. On more
/// than one, that alone would hardly move it, so what you do on a screen counts nearly in full (`extra`), and settles as
/// the mouse travels. Nothing here moves it while the mouse is still
#[derive(Clone, Copy, Default)]
struct Along { at: f32, extra: f32 }

impl Along {
    fn place(&self) -> f32 { (self.at + self.extra).clamp(-1.0, 1.0) }
    /// The pointer moved: to `to` of all the screens (-1 to 1), which is `step` of the one it's on (2: right across it)
    fn go(&mut self, to: f32, step: f32) {
        let span = ((to - self.at).abs() / step.abs().max(1e-6)).clamp(0.05, 1.0);
        // (never more taken back than it's moved by: it doesn't go the wrong way)
        let back = (self.extra.abs() / 0.8).min((1.0 - span).max(0.7)) * step.abs();
        self.extra = (self.extra + step - (to - self.at) - self.extra.signum() * back.min(self.extra.abs())).clamp(-2.0, 2.0);
        self.at = to;
        // (held at the pad's edge: it comes away from it at once)
        self.extra = self.place() - self.at;
    }
    /// The pointer's been put somewhere else by a program: the paw stays where it is
    fn put(&mut self, to: f32) { let was = self.place(); self.at = to; self.extra = was - to; }
    /// A game that hides the pointer to look around with it: by the mouse's own movements, drawn in a little as it goes
    /// so there's always room for the next one
    fn look(&mut self, by: f32) {
        let x = self.place();
        let on = if x * by > 0.0 { by * (1.0 - x.abs() * 0.5) } else { by };
        self.extra = (x + on - x * (by.abs() * 0.6).min(1.0)).clamp(-1.0, 1.0) - self.at;
    }
}

/// The paw, and what's known of the pointer: where it last was, whether it was showing, and when the mouse last moved
struct Paw { x: Along, y: Along, seen: Option<(i32, i32)>, shown: Option<Instant>, felt: Option<Instant>, fresh: bool }
static PAW: Mutex<Paw> = Mutex::new(Paw { x: Along { at: 0.0, extra: 0.0 }, y: Along { at: 0.0, extra: 0.0 }, seen: None, shown: None, felt: None, fresh: true });

impl Paw {
    fn place(&self) -> (f32, f32) { (self.x.place(), self.y.place()) }
    /// The pointer's at `p`, on the screen `one`, of `all` of them (each left, top, right, bottom)
    fn see(&mut self, p: (i32, i32), one: [i32; 4], all: [i32; 4], now: Instant) {
        let of = |v: i32, a: i32, b: i32| ((v - a) as f32 / (b - a).max(1) as f32 * 2.0 - 1.0).clamp(-1.0, 1.0);
        let to = (of(p.0, all[0], all[2]), of(p.1, all[1], all[3]));
        self.shown = Some(now);
        let Some(was) = self.seen.replace(p) else { (self.x, self.y) = (Along { at: to.0, extra: 0.0 }, Along { at: to.1, extra: 0.0 }); self.fresh = false; return };
        let step = ((p.0 - was.0) as f32 * 2.0 / (one[2] - one[0]).max(1) as f32, (p.1 - was.1) as f32 * 2.0 / (one[3] - one[1]).max(1) as f32);
        // (a long way at once with the mouse still, or showing again after a game hid it: a program put it there)
        let still = self.felt.is_none_or(|t| now.saturating_duration_since(t) > Duration::from_millis(150));
        if self.fresh || (still && step.0.hypot(step.1) > 0.3) { self.x.put(to.0); self.y.put(to.1); }
        else { self.x.go(to.0, step.0); self.y.go(to.1, step.1); }
        self.fresh = false;
    }
    /// A pen or a remote desktop, which says where it is: only gone by while the pointer's hidden
    fn held(&mut self, x: f32, y: f32, now: Instant) {
        self.felt = Some(now);
        if self.shown.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(150)) { return; }
        self.fresh = true;
        self.x.extra = x - self.x.at;
        self.y.extra = y - self.y.at;
    }
    /// The mouse moved, in its own counts. Only counted while the pointer's been hidden a moment (typing can hide it too)
    fn feel(&mut self, dx: f32, dy: f32, now: Instant) {
        self.felt = Some(now);
        if self.shown.is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(150)) { return; }
        self.fresh = true;
        self.x.look(dx / 700.0);
        self.y.look(dy / 500.0);
    }
}

/// The paw moved by the mouse: (dx, dy) in its own counts
fn moved(dx: f32, dy: f32) { if let Ok(mut p) = PAW.lock() { p.feel(dx, dy, Instant::now()); } }

/// Where the paw is on its pad (-1 to 1 each way), from where the pointer is. Asked of Windows, not added up from the
/// mouse's movements: it's never behind, and it's told even while a program run as administrator is in front
#[cfg(windows)]
fn pointer() -> (f32, f32) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::UI::WindowsAndMessaging::{GetCursorInfo, GetSystemMetrics, CURSORINFO, CURSOR_SHOWING, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN};
    if testing() { return (0.0, 0.0); }
    let Ok(mut paw) = PAW.lock() else { return (0.0, 0.0) };
    let mut c = CURSORINFO { cbSize: std::mem::size_of::<CURSORINFO>() as u32, ..Default::default() };
    if unsafe { GetCursorInfo(&mut c) }.is_ok() && c.flags.0 & CURSOR_SHOWING.0 != 0 {
        let p = c.ptScreenPos;
        let mut m = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if unsafe { GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut m) }.as_bool() {
            let r = m.rcMonitor;
            let (x, y, w, h) = unsafe { (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
            if paw.seen.is_some_and(|s| s != (p.x, p.y)) { touched(); }
            paw.see((p.x, p.y), [r.left, r.top, r.right, r.bottom], [x, y, x + w, y + h], Instant::now());
        }
    }
    paw.place()
}
#[cfg(not(windows))]
fn pointer() -> (f32, f32) { (0.0, 0.0) }

/// Windows' raw input, on a thread of its own: heard whatever program's in front, and nothing's held up (a hook would
/// make every key wait for it). Stopped when nothing's asked for a while
#[cfg(windows)]
fn watch() {
    use windows::core::w;
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::Input::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None) else { WATCHING.store(false, Relaxed); return };
        let dev = |usage: u16, flags, to| RAWINPUTDEVICE { usUsagePage: 1, usUsage: usage, dwFlags: flags, hwndTarget: to };
        let size = std::mem::size_of::<RAWINPUTDEVICE>() as u32;
        let _ = RegisterRawInputDevices(&[dev(2, RIDEV_INPUTSINK, hwnd), dev(6, RIDEV_INPUTSINK, hwnd)], size);
        SetTimer(Some(hwnd), 1, 250, None);
        let mut down = Down::default();
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            match msg.message {
                WM_TIMER => {
                    if !WATCHING.load(Relaxed) { break; }
                    // (one let go where it couldn't be heard, like in a program run as administrator)
                    let had = down.keys.len();
                    down.keys.retain(|k| GetAsyncKeyState(k.2 as i32) as u16 & 0x8000 != 0);
                    if had != down.keys.len() { down.tell(); }
                    let b = BUTTONS.load(Relaxed);
                    let still = [(1, 0x01), (2, 0x02), (4, 0x04), (8, 0x05), (16, 0x06)].iter().filter(|(_, vk)| GetAsyncKeyState(*vk) as u16 & 0x8000 != 0).fold(0, |a, (bit, _)| a | bit);
                    // (a left-handed mouse has its two the other way round: either counts)
                    if b != 0 && still == 0 { BUTTONS.store(0, Relaxed); }
                }
                WM_INPUT => {
                    let mut raw = RAWINPUT::default();
                    let mut n = std::mem::size_of::<RAWINPUT>() as u32;
                    let got = GetRawInputData(HRAWINPUT(msg.lParam.0 as *mut _), RID_INPUT, Some(&mut raw as *mut _ as *mut _), &mut n, std::mem::size_of::<RAWINPUTHEADER>() as u32);
                    if got != u32::MAX && got > 0 {
                        if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                            let k = raw.data.keyboard;
                            // (255: half of a longer code, not a key)
                            if k.VKey != 255 { down.key(k.MakeCode, k.Flags & 2 != 0, k.VKey, k.Flags & 1 != 0); }
                        } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
                            let m = raw.data.mouse;
                            if m.usFlags.0 & 1 != 0 {
                                // (a pen or a remote desktop: a place, 0 to 65535, not a movement)
                                if let Ok(mut p) = PAW.lock() { p.held(m.lLastX as f32 / 32767.5 - 1.0, m.lLastY as f32 / 32767.5 - 1.0, Instant::now()); }
                                touched();
                            } else if m.lLastX != 0 || m.lLastY != 0 { moved(m.lLastX as f32, m.lLastY as f32); touched(); }
                            let b = m.Anonymous.Anonymous.usButtonFlags as u32;
                            for (bit, on, off) in [(1u32, 0x1, 0x2), (2, 0x4, 0x8), (4, 0x10, 0x20), (8, 0x40, 0x80), (16, 0x100, 0x200)] {
                                if b & on != 0 { BUTTONS.fetch_or(bit, Relaxed); touched(); }
                                if b & off != 0 { BUTTONS.fetch_and(!bit, Relaxed); }
                            }
                            if b & 0x400 != 0 { WHEEL.fetch_add(1, Relaxed); touched(); }
                        }
                    }
                    // (raw input's own clearing up is DefWindowProc's)
                    DispatchMessageW(&msg);
                }
                _ => { DispatchMessageW(&msg); }
            }
        }
        let _ = RegisterRawInputDevices(&[dev(2, RIDEV_REMOVE, Default::default()), dev(6, RIDEV_REMOVE, Default::default())], size);
        let _ = DestroyWindow(hwnd);
        Down::default().tell();
        BUTTONS.store(0, Relaxed);
    }
}
#[cfg(not(windows))]
fn watch() {}

/// The first controller connected: its sticks, its triggers and its buttons
#[cfg(windows)]
fn pad() -> Option<Value> {
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    // (one that isn't there is slow to ask for: looked for again every 2 s)
    static WHICH: Mutex<(Option<u32>, Option<Instant>, u32)> = Mutex::new((None, None, 0));
    let mut w = WHICH.lock().ok()?;
    let read = |i: u32| { let mut st = XINPUT_STATE::default(); (unsafe { XInputGetState(i, &mut st) } == 0).then_some(st) };
    if w.0.is_none() {
        if w.1.is_some_and(|t| t.elapsed() < Duration::from_secs(2)) { return None; }
        w.1 = Some(Instant::now());
        w.0 = (0..4).find(|i| read(*i).is_some());
    }
    let Some(st) = w.0.and_then(read) else { w.0 = None; return None };
    let g = st.Gamepad;
    let stick = |v: i16| { let v = v as f32 / 32767.0; if v.abs() < 0.2 { 0.0 } else { (v * 100.0).round() / 100.0 } };
    let trig = |v: u8| (v as f32 / 2.55).round() / 100.0;
    let sticks = [stick(g.sThumbLX), -stick(g.sThumbLY), stick(g.sThumbRX), -stick(g.sThumbRY)];
    if g.wButtons.0 != 0 || g.bLeftTrigger > 30 || g.bRightTrigger > 30 || sticks.iter().any(|v| *v != 0.0) { w.2 = 1; touched(); PAD_AT.lock().map(|mut p| *p = Some(Instant::now())).ok(); }
    Some(json!({ "s": sticks, "t": [trig(g.bLeftTrigger), trig(g.bRightTrigger)], "b": g.wButtons.0 }))
}
#[cfg(not(windows))]
fn pad() -> Option<Value> { None }
static PAD_AT: Mutex<Option<Instant>> = Mutex::new(None);

/// How things are now, for the page (`live`: the app's own preview, with its settings as they are there)
pub fn read(live: bool) -> String {
    let o = OPTS.lock().map(|o| if live { o.1.clone().unwrap_or_else(|| o.0.clone()) } else { o.0.clone() }).unwrap_or_default();
    let opts: Value = serde_json::from_str(&o).unwrap_or(json!({}));
    let two = |a: &[AtomicU32; 2]| [a[0].load(Relaxed), a[1].load(Relaxed)];
    let (x, y) = pointer();
    static BEGAN: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    let t = BEGAN.get_or_init(Instant::now).elapsed().as_millis() as u64;
    let ago = |t: &Mutex<Option<Instant>>| t.lock().ok().and_then(|t| *t).map(|t| t.elapsed().as_millis() as u64);
    let mut v = json!({ "t": t, "k": { "n": two(&HITS), "h": two(&HELD), "z": two(&ZONE) }, "m": { "x": (x * 1000.0).round() / 1000.0, "y": (y * 1000.0).round() / 1000.0, "b": BUTTONS.load(Relaxed), "w": WHEEL.load(Relaxed) }, "idle": ago(&LAST) });
    // (the song: whether it's playing, and its beat now)
    if opts["music"] != "off" || opts["phones"] == true {
        if let Ok(s) = SONG.lock() { if let Some(s) = s.as_ref() {
            let mut o = json!({ "on": s.on });
            if let Some(b) = &s.beats {
                let ms = s.ms + if s.on { s.at.elapsed().as_secs_f64() * 1000.0 } else { 0.0 };
                let (n, p) = b.count(ms);
                if let Some(l) = b.level(ms) { o["l"] = json!((l * 100.0).round() / 100.0); }
                o["b"] = json!((n * 1000.0).round() / 1000.0);
                o["p"] = json!(p.round());
            }
            v["s"] = o;
        } }
    }
    if opts["place"] != "bed" && matches!(opts["mode"].as_str(), Some("auto" | "pad")) && !testing() { v["p"] = pad().unwrap_or(Value::Null); v["pago"] = json!(ago(&PAD_AT)); }
    if opts["keys"] == true && KEYS_OK.load(Relaxed) {
        let on = KEYS.load(Relaxed);
        v["keys"] = json!(GAME_KEYS.iter().enumerate().filter(|(i, _)| on >> i & 1 == 1).map(|(_, k)| k.1).collect::<Vec<_>>());
    }
    if opts["mic"] == true { v["v"] = MIC.lock().ok().and_then(|m| m.as_ref().map(|m| { let ((l, b), (o, w)) = (m.1.now(), m.1.shape()); let two = |x: f32| (x * 100.0).round() / 100.0; json!([(l * 10000.0).round() / 10000.0, two(b), two(o), two(w)]) })).unwrap_or(Value::Null); }
    v["o"] = opts;
    v.to_string()
}

/// (a self-test never listens to this PC's microphone, nor its keys)
fn testing() -> bool { std::env::var_os("OMNIPULSE_SELFTEST").is_some() }

/// A microphone's name as its dropdown keeps it
pub fn mic_id(name: &str) -> String { name.replace(['|', '='], " ") }

/// The microphones there are, looked for again every few seconds at most
pub fn mics() -> Vec<String> {
    static SEEN: Mutex<(Vec<String>, Option<Instant>)> = Mutex::new((Vec::new(), None));
    if testing() { return vec!["Your Microphone".into(), "Headset Microphone".into()]; }
    let Ok(mut s) = SEEN.lock() else { return Vec::new() };
    if s.1.is_none_or(|t| t.elapsed() > Duration::from_secs(8)) { *s = (omnipulse_audio::mic::inputs(), Some(Instant::now())); }
    s.0.clone()
}

/// The page's settings while it's open in the app (None: left)
pub fn preview(o: Option<Value>) { if let Ok(mut p) = OPTS.lock() { p.1 = o.map(|o| o.to_string()); } }

/// Every so often: its settings as saved, and the keys, the mouse and the microphone listened to only while the page is
/// open somewhere. `game`: whether a game's full screen now
pub fn tick(saved: Value, game: bool) {
    omnipulse_core::widget::cat_reader(read);
    let wanted = omnipulse_core::widget::cat_wanted() && saved["off"] != true;
    let now = { let Ok(mut o) = OPTS.lock() else { return }; o.0 = saved.to_string(); o.1.clone().and_then(|p| serde_json::from_str(&p).ok()).unwrap_or(saved) };
    KEYS_OK.store(game && now["keys"] == true, Relaxed);
    if testing() { return; }
    // (in its bed it doesn't play along with your keys, so they aren't listened to at all)
    let hears = wanted && now["place"] != "bed";
    if hears && !WATCHING.swap(true, Relaxed) { std::thread::spawn(watch); }
    if !hears { WATCHING.store(false, Relaxed); }
    let Ok(mut m) = MIC.lock() else { return };
    let want = (wanted && now["mic"] == true).then(|| now["micName"].as_str().unwrap_or("").to_string());
    // (another one picked, or the one there was unplugged: opened again, a moment later if it isn't back)
    static TRIED: Mutex<Option<Instant>> = Mutex::new(None);
    if m.as_ref().map(|m| &m.0) != want.as_ref() || m.as_ref().is_some_and(|m| m.1.failed() && TRIED.lock().is_ok_and(|t| t.is_none_or(|t| t.elapsed() > Duration::from_secs(5)))) {
        *m = want.map(|n| { let mic = omnipulse_audio::mic::Mic::open(Some(n.clone()).filter(|n| !n.is_empty()), |a, b| mic_id(a) == b); (n, mic) });
        if let Ok(mut t) = TRIED.lock() { *t = Some(Instant::now()); }
    }
    if let Some(m) = m.as_ref() { m.1.accent(now["accent"] == "scots"); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_dances_on_the_songs_own_beats() {
        let m = |beats: Vec<f64>, period: f64, one: usize| {
            let rhythm = omnipulse_core::rhythm::Rhythm { period_ms: period, first_beat_ms: beats[0], downbeat: one, beats, ..Default::default() };
            Beats::of(&omnipulse_core::rhythm::Measured { from_ms: 10_000, to_ms: 20_000, rhythm, v: 0 }).unwrap()
        };
        // 120 BPM, its second beat a bar's first
        let b = m(vec![100.0, 600.0, 1100.0, 1600.0], 500.0, 1);
        assert_eq!(b.count(10_600.0), (0.0, 500.0));
        assert_eq!(b.count(10_850.0), (0.5, 500.0));
        // before what was measured, and after it
        assert_eq!(b.count(8_600.0).0, -4.0);
        assert_eq!(b.count(12_600.0).0, 4.0);
        // 200 BPM, at half
        assert_eq!(m(vec![0.0, 300.0, 600.0], 300.0, 0).count(10_600.0), (1.0, 600.0));
    }

    /// A song at 108 BPM heard a part at a time: still on the beat at its end, where counting on from its first part isn't
    #[test]
    fn the_published_tempo_settles_which_reading_is_kept() {
        let at = |bpm: f64, n: usize, whole: bool| Beats { at: (0..n).map(|i| i as f64 * 60_000.0 / bpm).collect(), period: 60_000.0 / bpm, one: 0, loud: vec![0.6; n], step: 1.0, whole, sure: true };
        // (the same, half and double are right; three to its two isn't; nothing published, nothing's doubted)
        assert_eq!([108.0, 54.0, 216.0, 110.0, 117.0, 162.0].map(|b| at(b, 8, false).checked(Some(108.0)).sure), [true, true, true, true, false, false]);
        assert!(at(117.0, 8, false).checked(None).sure);
        let (right, wrong) = (at(108.0, 40, false).checked(Some(108.0)), at(117.0, 90, true).checked(Some(108.0)));
        assert!(right.over(Some(&wrong)) && !wrong.over(Some(&right)) && wrong.over(None));
        // (both right: the one of more of the song)
        assert!(at(108.0, 90, false).over(Some(&right)) && !at(108.0, 20, false).over(Some(&right)));
    }

    #[test]
    fn it_stays_on_the_beat_as_it_hears_more() {
        let part = |from: f64, n: usize, period: f64| Beats { at: (0..n).map(|i| from + i as f64 * period).collect(), period, one: 0, loud: vec![0.5; n], step: 1.0, whole: false, sure: true };
        let real = 60_000.0 / 108.0;
        let off = |b: &Beats, ms: f64| { let n = b.count(ms).0; (n - n.round()).abs() };
        let first = part(0.0, 100, 554.8);
        let end = 350.0 * real;
        assert!(off(&first, end) > 0.25);
        // (a shaky guess gives way to a longer reading from the same start; a shorter one changes nothing)
        let mut g = part(0.0, 30, 553.4);
        g.then(part(0.0, 50, real));
        assert!(off(&g, end) < 0.02 && g.at.len() == 50);
        g.then(part(0.0, 20, 553.4));
        assert_eq!(g.at.len(), 50);
        let mut b = first.clone();
        // (the next parts: the same, read at double, read at half, and one after a gap)
        b.then(part(90.0 * real, 60, real));
        b.then(part(140.0 * real, 120, real / 2.0));
        b.then(part(190.0 * real, 30, real * 2.0));
        b.then(part(300.0 * real, 40, real));
        assert!(off(&b, end) < 0.02, "{}", off(&b, end));
        assert!((b.count(end).0 - 350.0).abs() < 0.02);
        assert!((b.period - real).abs() < 0.01 && b.at.len() == b.loud.len());
        assert!(b.at.windows(2).all(|w| (w[1] - w[0] - real).abs() < real * 0.2), "{:?}", b.at.windows(2).map(|w| w[1] - w[0]).collect::<Vec<_>>());
    }

    /// OMNIPULSE_WAV=<16-bit stereo wav, 44-byte header>: a real song heard in parts, against all of it read at once, over its last 20 s
    #[test]
    #[ignore]
    fn a_real_song_in_parts() {
        let w = std::fs::read(std::env::var("OMNIPULSE_WAV").unwrap()).unwrap();
        let rate = u32::from_le_bytes([w[24], w[25], w[26], w[27]]);
        let x: Vec<f32> = w[44..].chunks_exact(4).map(|f| (i16::from_le_bytes([f[0], f[1]]) as f32 + i16::from_le_bytes([f[2], f[3]]) as f32) / 65536.0).collect();
        let read = |a: usize, b: usize| {
            let (s, e) = (a * rate as usize, (b * rate as usize).min(x.len()));
            let r = omnipulse_core::rhythm::analyse(&x[s..e], rate).unwrap();
            println!("{a}-{b} s: {:.2} BPM, sure {:.2}", r.bpm, r.tempo_confidence);
            Beats::of(&omnipulse_core::rhythm::Measured { from_ms: a as u64 * 1000, to_ms: b as u64 * 1000, rhythm: r, v: 0 }).unwrap()
        };
        let len = x.len() / rate as usize;
        let first = read(0, 20);
        let mut b = first.clone();
        let mut a = 0;
        while a + 30 <= len { b.then(read(a, a + 30)); a += 20; }
        let end: Vec<f64> = read(0, len).at.into_iter().filter(|t| *t > (len as f64 - 20.0) * 1000.0).collect();
        let off = |b: &Beats| { let mut d: Vec<f64> = end.iter().map(|t| { let n = b.count(*t).0 * b.step; (n - n.round()).abs() }).collect(); d.sort_by(f64::total_cmp); d[d.len() / 2] };
        println!("out at the end, in beats: the first guess {:.3}, heard in parts {:.3}", off(&first), off(&b));
        assert!(off(&b) < 0.15);
    }

    #[test]
    fn it_moves_less_in_the_quiet_parts() {
        // (a quiet verse, then a loud chorus)
        let l = loudness(&[vec![-24.0; 32], vec![-10.0; 32]].concat());
        assert!(l[8] < 0.05 && l[50] > 0.95, "{l:?}");
        // (soft all the way through: never as if it were loud)
        assert!(loudness(&[-26.0; 40]).iter().all(|v| *v < 0.4));
        assert!(loudness(&[]).is_empty());
    }

    #[test]
    fn keys_are_told_only_by_side_and_game_keys_only_when_allowed() {
        // (Q and Z are on the left, P and Enter on the right, whatever the layout)
        assert!(along(0x10, false) < 0.5 && along(0x2c, false) < 0.5 && along(0x19, false) >= 0.5 && along(0x1c, false) >= 0.5 && along(0x48, true) >= 0.5);
        let was = HITS[0].load(Relaxed);
        let mut d = Down::default();
        d.key(0x11, false, 0x57, false);
        // (held down, a key repeats: one press)
        d.key(0x11, false, 0x57, false);
        assert_eq!((HITS[0].load(Relaxed), HELD[0].load(Relaxed)), (was + 1, 1));
        OPTS.lock().unwrap().0 = json!({ "keys": true }).to_string();
        KEYS_OK.store(false, Relaxed);
        let v: Value = serde_json::from_str(&read(false)).unwrap();
        assert!(v["keys"].is_null(), "{v}");
        KEYS_OK.store(true, Relaxed);
        let v: Value = serde_json::from_str(&read(false)).unwrap();
        assert_eq!(v["keys"], json!(["w"]));
        // (a letter that isn't a game key never leaves)
        d.key(0x19, false, 0x50, false);
        let v: Value = serde_json::from_str(&read(false)).unwrap();
        assert_eq!((v["keys"].clone(), v["k"]["h"][1].as_u64()), (json!(["w"]), Some(1)));
        d.key(0x11, false, 0x57, true);
        assert_eq!(HELD[0].load(Relaxed), 0);
        KEYS_OK.store(false, Relaxed);
    }

    /// By hand: Windows' raw input is heard, with the mouse nudged one pixel and back
    #[test]
    #[ignore]
    #[cfg(windows)]
    fn the_mouse_is_heard() {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        WATCHING.store(true, Relaxed);
        std::thread::spawn(watch);
        std::thread::sleep(Duration::from_millis(600));
        for dx in [1, -1] {
            let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy: 0, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } } };
            unsafe { SendInput(&[i], std::mem::size_of::<INPUT>() as i32) };
        }
        std::thread::sleep(Duration::from_millis(300));
        let heard = PAW.lock().unwrap().felt.is_some();
        WATCHING.store(false, Relaxed);
        std::thread::sleep(Duration::from_millis(500));
        assert!(heard);
    }

    const LEFT: [i32; 4] = [0, 0, 1920, 1080];
    const RIGHT: [i32; 4] = [1920, 0, 3840, 1080];
    const BOTH: [i32; 4] = [0, 0, 3840, 1080];
    fn paw() -> Paw { Paw { x: Along::default(), y: Along::default(), seen: None, shown: None, felt: None, fresh: true } }

    #[test]
    fn the_paw_never_jumps_between_screens() {
        let (mut p, start) = (paw(), Instant::now());
        let mut was = None;
        // (right across both and back again, 30 looks a second, a fast one and a slow one)
        for speed in [16, 160] {
            let there: Vec<i32> = (0..3840).step_by(speed).collect();
            for (i, x) in there.iter().chain(there.iter().rev()).enumerate() {
                let now = start + Duration::from_millis(33 * i as u64);
                p.felt = Some(now);
                p.see((*x, 500), if *x < 1920 { LEFT } else { RIGHT }, BOTH, now);
                let at = p.place().0;
                if let Some((w, from)) = was {
                    let (d, by): (f32, f32) = (at - w, (*x - from) as f32 / 960.0);
                    // (a little quicker than the mouse as it settles, just after turning back)
                    assert!(d.abs() <= by.abs() * 1.75 + 0.001, "it jumped {d} for {by} at {x}");
                    assert!(d * by >= -0.0001, "it went the wrong way at {x}: {d} for {by}");
                }
                was = Some((at, *x));
            }
        }
    }

    #[test]
    fn the_paw_moves_well_on_either_screen_and_stays_put_when_the_mouse_does() {
        // (one screen: just where the pointer is, corner to corner)
        let (mut p, now) = (paw(), Instant::now());
        for x in [0, 480, 1919, 960, 0] { p.felt = Some(now); p.see((x, 270), LEFT, LEFT, now); assert!((p.place().0 - (x as f32 / 960.0 - 1.0)).abs() < 0.002 && (p.place().1 + 0.5).abs() < 0.002, "{x}: {:?}", p.place()); }
        // (two: a small move on one shows nearly as much as it does on one alone)
        let mut p = paw();
        p.see((2880, 500), RIGHT, BOTH, now);
        let from = p.place().0;
        for x in (2880..=3072).step_by(16) { p.felt = Some(now); p.see((x, 500), RIGHT, BOTH, now); }
        assert!((0.15..=0.2).contains(&(p.place().0 - from)), "{}", p.place().0 - from);
        // (another window's program puts the pointer in the middle of the other screen: the paw doesn't move)
        let at = p.place();
        let later = now + Duration::from_secs(2);
        p.see((960, 540), LEFT, BOTH, later);
        assert!((p.place().0 - at.0).abs() < 0.001 && (p.place().1 - at.1).abs() < 0.001, "{at:?} {:?}", p.place());
        // (then it goes the way the mouse does, at once)
        p.felt = Some(later);
        p.see((900, 540), LEFT, BOTH, later);
        assert!(p.place().0 < at.0 - 0.01);
        // (a game hides it and looks around: it follows, stays when the mouse stops, and stays as the pointer's back)
        let game = later + Duration::from_secs(1);
        for _ in 0..200 { p.feel(40.0, 0.0, game); }
        let at = p.place();
        assert!((0.6..1.0).contains(&at.0), "{at:?}");
        p.feel(-60.0, 0.0, game);
        assert!(p.place().0 < at.0 - 0.05);
        let at = p.place();
        p.see((300, 300), LEFT, BOTH, game + Duration::from_secs(5));
        assert!((p.place().0 - at.0).abs() < 0.001, "{at:?} {:?}", p.place());
    }
}
