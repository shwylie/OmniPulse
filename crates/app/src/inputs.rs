//! The chatbot's other inputs on this PC (Streamer.bot 1.1.0's): a game controller's buttons (XInput: Xbox and
//! most PC pads), MIDI in and out (Windows' own MIDI), and voice commands (Windows' own speech recognition, on
//! this PC: no download, nothing sent anywhere). Each runs only while an action of the chatbot's waits for it.
//! What happens is queued as "pad:…", "midi:…" and "voice:…" lines, taken by the app's timer (`take`)

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

static QUEUE: Mutex<Vec<String>> = Mutex::new(Vec::new());
static PAD_ON: AtomicBool = AtomicBool::new(false);
static MIDI_ON: AtomicBool = AtomicBool::new(false);
/// the phrases listened for (empty: not listening)
static PHRASES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn push(line: String) {
    if let Ok(mut q) = QUEUE.lock() { if q.len() < 500 { q.push(line); } }
}

/// What's happened since the last time
pub fn take() -> Vec<String> { QUEUE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() }

/// What the chatbot's actions wait for: a controller, MIDI, these phrases. Each started or stopped to match
pub fn want(pad: bool, midi: bool, phrases: Vec<String>) {
    if pad && !PAD_ON.swap(true, Ordering::SeqCst) { std::thread::spawn(pad_watch); }
    if !pad { PAD_ON.store(false, Ordering::SeqCst); }
    if midi != MIDI_ON.load(Ordering::SeqCst) { MIDI_ON.store(midi, Ordering::SeqCst); midi_in(midi); }
    let mut phrases: Vec<String> = phrases.into_iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
    phrases.sort();
    phrases.dedup();
    let changed = PHRASES.lock().map(|mut p| { let c = *p != phrases; *p = phrases.clone(); c }).unwrap_or(false);
    if changed { voice_restart(phrases); }
}

// ---------- game controllers ----------
/// A button's name, as the trigger's picker has it
pub const PAD_BUTTONS: &[(u16, &str)] = &[
    (0x1000, "A"), (0x2000, "B"), (0x4000, "X"), (0x8000, "Y"), (0x0100, "LB"), (0x0200, "RB"),
    (0x0001, "Up"), (0x0002, "Down"), (0x0004, "Left"), (0x0008, "Right"), (0x0010, "Start"), (0x0020, "Back"),
    (0x0040, "Left Stick"), (0x0080, "Right Stick"),
];

/// Each connected controller's buttons, looked at 30 times a second; a change is "pad:<1-4>:<button>:down|up"
#[cfg(windows)]
fn pad_watch() {
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    let mut was = [0u32; 4];
    let mut gone = [0u8; 4];
    while PAD_ON.load(Ordering::SeqCst) {
        for i in 0..4u32 {
            // (one that isn't there: looked for again only now and then, as asking is slow)
            if gone[i as usize] > 0 { gone[i as usize] -= 1; continue; }
            let mut st = XINPUT_STATE::default();
            if unsafe { XInputGetState(i, &mut st) } != 0 { gone[i as usize] = 60; was[i as usize] = 0; continue; }
            let g = st.Gamepad;
            // (the triggers as buttons too: past half way)
            let now = u32::from(g.wButtons.0) | if g.bLeftTrigger > 128 { 1 << 16 } else { 0 } | if g.bRightTrigger > 128 { 1 << 17 } else { 0 };
            let old = was[i as usize];
            if now == old { continue; }
            let names = PAD_BUTTONS.iter().map(|(b, n)| (u32::from(*b), *n)).chain([(1 << 16, "LT"), (1 << 17, "RT")]);
            for (bit, name) in names {
                if now & bit != old & bit { push(format!("pad:{}:{name}:{}", i + 1, if now & bit != 0 { "down" } else { "up" })); }
            }
            was[i as usize] = now;
        }
        std::thread::sleep(std::time::Duration::from_millis(33));
    }
}
#[cfg(not(windows))]
fn pad_watch() {}

// ---------- MIDI ----------
#[cfg(windows)]
mod midi {
    use super::push;
    use std::sync::Mutex;
    use windows::Win32::Media::Audio::*;

    /// the devices listened to (their handles, as numbers)
    static OPEN: Mutex<Vec<isize>> = Mutex::new(Vec::new());
    static NAMES: Mutex<Vec<String>> = Mutex::new(Vec::new());

    fn name_in(i: u32) -> String {
        let mut caps = MIDIINCAPSW::default();
        if unsafe { midiInGetDevCapsW(i as usize, &mut caps, std::mem::size_of::<MIDIINCAPSW>() as u32) } != 0 { return format!("MIDI {}", i + 1); }
        let name = caps.szPname;
        String::from_utf16_lossy(&name).trim_end_matches('\0').to_string()
    }

    /// Windows' call for each message: note on / off and controls, as "midi:<device>|note|<channel>|<note>|<velocity>"
    /// or "midi:<device>|control|<channel>|<number>|<value>"
    unsafe extern "system" fn heard(_h: HMIDIIN, msg: u32, inst: usize, p1: usize, _p2: usize) {
        // (MIM_DATA: a short message)
        if msg != 0x3C3 { return; }
        let d = p1 as u32;
        let (status, a, b) = (d & 0xff, (d >> 8) & 0x7f, (d >> 16) & 0x7f);
        let ch = (status & 0x0f) + 1;
        let dev = NAMES.lock().ok().and_then(|n| n.get(inst).cloned()).unwrap_or_default();
        let line = match status & 0xf0 {
            0x90 if b > 0 => format!("{dev}|note|{ch}|{a}|{b}"),
            0x80 | 0x90 => format!("{dev}|noteoff|{ch}|{a}|{b}"),
            0xb0 => format!("{dev}|control|{ch}|{a}|{b}"),
            _ => return,
        };
        push(format!("midi:{line}"));
    }

    pub fn listen(on: bool) {
        let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
        for h in open.drain(..) { unsafe { let h = HMIDIIN(h as _); let _ = midiInStop(h); let _ = midiInClose(h); } }
        if !on { return; }
        let n = unsafe { midiInGetNumDevs() };
        let names: Vec<String> = (0..n).map(name_in).collect();
        *NAMES.lock().unwrap_or_else(|e| e.into_inner()) = names;
        for i in 0..n {
            let mut h = HMIDIIN::default();
            let r = unsafe { midiInOpen(&mut h, i, Some(heard as *const () as usize), Some(i as usize), CALLBACK_FUNCTION) };
            if r != 0 { omnipulse_core::diag::note(&format!("[midi] device {} wouldn't open ({r})", i + 1)); continue; }
            unsafe { let _ = midiInStart(h); }
            open.push(h.0 as isize);
        }
    }

    /// A message sent to a MIDI out device (its name, or part of it; empty: the first): note on / off or a control
    pub fn send(device: &str, kind: &str, channel: u8, number: u8, value: u8) -> Result<(), String> {
        let n = unsafe { midiOutGetNumDevs() };
        let want = device.trim().to_lowercase();
        let mut pick = None;
        for i in 0..n {
            let mut caps = MIDIOUTCAPSW::default();
            if unsafe { midiOutGetDevCapsW(i as usize, &mut caps, std::mem::size_of::<MIDIOUTCAPSW>() as u32) } != 0 { continue; }
            let pname = caps.szPname;
            let name = String::from_utf16_lossy(&pname).trim_end_matches('\0').to_lowercase();
            if want.is_empty() || name.contains(&want) { pick = Some(i); break; }
        }
        let i = pick.ok_or_else(|| if want.is_empty() { "there's no MIDI out device on this PC".to_string() } else { format!("there's no MIDI out device called {device}") })?;
        let mut h = HMIDIOUT::default();
        let r = unsafe { midiOutOpen(&mut h, i, None, None, CALLBACK_NULL) };
        if r != 0 { return Err(format!("the MIDI device wouldn't open ({r}): another program may have it")); }
        let ch = u32::from(channel.clamp(1, 16) - 1);
        let status = match kind { "noteoff" => 0x80, "control" => 0xb0, _ => 0x90 } | ch;
        let msg = status | (u32::from(number & 0x7f) << 8) | (u32::from(value & 0x7f) << 16);
        let r = unsafe { midiOutShortMsg(h, msg) };
        unsafe { let _ = midiOutClose(h); }
        if r != 0 { Err(format!("the MIDI device didn't take it ({r})")) } else { Ok(()) }
    }
}

#[cfg(windows)]
fn midi_in(on: bool) { midi::listen(on); }
#[cfg(not(windows))]
fn midi_in(_on: bool) {}

/// A MIDI Out step's message
pub fn midi_send(device: &str, kind: &str, channel: u8, number: u8, value: u8) -> Result<(), String> {
    #[cfg(windows)] { midi::send(device, kind, channel, number, value) }
    #[cfg(not(windows))] { let _ = (device, kind, channel, number, value); Err("only on Windows".into()) }
}

// ---------- voice commands ----------
/// Listening (again) for the phrases, on a thread of its own; none: stopped. A phrase heard is "voice:<phrase>"
fn voice_restart(phrases: Vec<String>) {
    static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let me = GEN.fetch_add(1, Ordering::SeqCst) + 1;
    if phrases.is_empty() { return; }
    std::thread::spawn(move || {
        #[cfg(windows)]
        if let Err(e) = voice_listen(&phrases, me, &GEN) { push(format!("voiceerror:{e}")); }
        #[cfg(not(windows))]
        let _ = (phrases, me, &GEN);
    });
}

#[cfg(windows)]
fn voice_listen(phrases: &[String], me: u64, gen: &std::sync::atomic::AtomicU64) -> Result<(), String> {
    use windows::core::{Interface, HSTRING};
    use windows::Foundation::TypedEventHandler;
    use windows::Media::SpeechRecognition::*;
    let e = |x: windows::core::Error| x.message().to_string();
    unsafe { let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED); }
    let rec = SpeechRecognizer::new().map_err(|x| format!("Windows' speech recognition isn't available: {}", e(x)))?;
    let list: Vec<HSTRING> = phrases.iter().map(HSTRING::from).collect();
    let c = SpeechRecognitionListConstraint::Create(&windows_collections::IIterable::<HSTRING>::from(list)).map_err(e)?;
    rec.Constraints().map_err(e)?.Append(&c.cast::<ISpeechRecognitionConstraint>().map_err(e)?).map_err(e)?;
    let compiled = rec.CompileConstraintsAsync().map_err(e)?.join().map_err(e)?;
    if compiled.Status().map_err(e)? != SpeechRecognitionResultStatus::Success { return Err("Windows couldn't set up those phrases. Check a speech language is installed (Windows Settings > Time & language > Speech).".into()); }
    let session = rec.ContinuousRecognitionSession().map_err(e)?;
    session.ResultGenerated(&TypedEventHandler::<SpeechContinuousRecognitionSession, SpeechContinuousRecognitionResultGeneratedEventArgs>::new(|_, args| {
        if let Some(a) = args.as_ref() {
            let r = a.Result()?;
            // (only what it's fairly sure of)
            let sure = matches!(r.Confidence()?, SpeechRecognitionConfidence::High | SpeechRecognitionConfidence::Medium);
            let text = r.Text()?.to_string();
            if sure && !text.is_empty() { push(format!("voice:{text}")); }
        }
        Ok(())
    })).map_err(e)?;
    session.StartAsync().map_err(e)?.join().map_err(|x| {
        let m = e(x);
        if m.to_lowercase().contains("privacy") || m.contains("0x80045509") { "Windows didn't let OmniPulse use the microphone: turn on Let desktop apps access your microphone (Windows Settings > Privacy & security > Microphone).".to_string() } else { m }
    })?;
    // (listening until the phrases change or none are wanted)
    while gen.load(Ordering::SeqCst) == me { std::thread::sleep(std::time::Duration::from_millis(300)); }
    let _ = session.StopAsync().and_then(|a| a.join());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_happens_is_queued_and_taken_once() {
        push("pad:1:A:down".into());
        push("midi:Pad|note|1|60|100".into());
        let got = take();
        assert!(got.contains(&"pad:1:A:down".to_string()) && got.contains(&"midi:Pad|note|1|60|100".to_string()));
        assert!(!take().iter().any(|x| x == "pad:1:A:down"));
        assert!(PAD_BUTTONS.iter().any(|b| b.1 == "Start"));
    }
}
