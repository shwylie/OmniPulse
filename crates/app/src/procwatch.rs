//! The Stream Suite's desktop steps and triggers: a program starting (Streamer.bot's Process Started), keys
//! pressed for you (its Keyboard Press), a file, program or web address opened (its Run Executable)

use std::collections::HashSet;
use std::sync::Mutex;

/// The programs the Suite's actions wait for: their names, lower case, without ".exe"
static WANTED: Mutex<Vec<String>> = Mutex::new(Vec::new());
static STARTED: std::sync::Once = std::sync::Once::new();

/// A program's name as it's compared: lower case, no folder, no ".exe"
pub fn plain(name: &str) -> String {
    let n = name.trim().rsplit(['\\', '/']).next().unwrap_or("").to_lowercase();
    n.strip_suffix(".exe").unwrap_or(&n).to_string()
}

/// The programs to watch for (none: the watch idles); its thread started the first time, `heard` told of each
/// one that starts or closes (its name, its whole place, and "start" or "stop")
pub fn want(names: Vec<String>, heard: impl Fn(String, String, &'static str) + Send + 'static) {
    *WANTED.lock().unwrap() = names.iter().map(|n| plain(n)).filter(|n| !n.is_empty()).collect();
    STARTED.call_once(|| { std::thread::spawn(move || watch(heard)); });
}

#[cfg(windows)]
fn running() -> Vec<(u32, String)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..len])));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}
#[cfg(not(windows))]
fn running() -> Vec<(u32, String)> { Vec::new() }

/// A running program's whole place (C:\...\game.exe), or its name if that can't be read
#[cfg(windows)]
fn place(pid: u32, name: &str) -> String {
    use windows::core::PWSTR;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return name.to_string() };
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let got = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut size).is_ok();
        let _ = CloseHandle(h);
        if got { String::from_utf16_lossy(&buf[..size as usize]) } else { name.to_string() }
    }
}
#[cfg(not(windows))]
fn place(_: u32, name: &str) -> String { name.to_string() }

/// A window's title
#[cfg(windows)]
fn title(h: windows::Win32::Foundation::HWND) -> String {
    let mut t = [0u16; 256];
    let n = unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowTextW(h, &mut t) }.max(0) as usize;
    String::from_utf16_lossy(&t[..n.min(256)]).trim().to_string()
}

/// Not a game, whatever's asked: Windows' own shell, the Stream Deck's app, and OmniPulse
fn not_a_game(n: &str) -> bool {
    n.is_empty() || n.starts_with("omnipulse") || matches!(n, "explorer" | "streamdeck" | "searchhost" | "startmenuexperiencehost" | "shellexperiencehost" | "applicationframehost" | "lockapp" | "taskmgr" | "dwm" | "textinputhost" | "idle" | "system")
}

/// The program whose window is in front: its name as actions have it, and its window's title. None if it isn't one
/// you'd add (the desktop, the Stream Deck's app, OmniPulse itself)
#[cfg(windows)]
pub fn front() -> Option<(String, String)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumChildWindows, GetForegroundWindow, GetWindowThreadProcessId};
    unsafe {
        let fg = GetForegroundWindow();
        if fg.0.is_null() { return None; }
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        if pid == 0 || pid == std::process::id() { return None; }
        let all = running();
        let name = |pid: u32| all.iter().find(|x| x.0 == pid).map(|x| plain(&x.1)).unwrap_or_default();
        let mut n = name(pid);
        // (a Microsoft Store game: Windows' frame round it, the game's own window inside)
        if n == "applicationframehost" {
            extern "system" fn inside(h: HWND, at: LPARAM) -> BOOL {
                let mut p = 0u32;
                unsafe {
                    GetWindowThreadProcessId(h, Some(&mut p));
                    let at = &mut *(at.0 as *mut (u32, u32));
                    if p != 0 && p != at.0 { at.1 = p; return BOOL(0); }
                }
                BOOL(1)
            }
            let mut at = (pid, 0u32);
            let _ = EnumChildWindows(Some(fg), Some(inside), LPARAM(&mut at as *mut _ as isize));
            n = name(at.1);
        }
        (!not_a_game(&n)).then(|| (n, title(fg)))
    }
}
#[cfg(not(windows))]
pub fn front() -> Option<(String, String)> { None }

/// An open program's window title (its longest, of the ones on screen), for its game's name
#[cfg(windows)]
pub fn title_of(program: &str) -> String {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible};
    let p = plain(program);
    let mut at: (Vec<u32>, String) = (running().into_iter().filter(|x| plain(&x.1) == p).map(|x| x.0).collect(), String::new());
    if at.0.is_empty() { return String::new(); }
    extern "system" fn each(h: HWND, at: LPARAM) -> BOOL {
        unsafe {
            let at = &mut *(at.0 as *mut (Vec<u32>, String));
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if at.0.contains(&pid) && IsWindowVisible(h).as_bool() { let t = title(h); if t.len() > at.1.len() { at.1 = t; } }
        }
        BOOL(1)
    }
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut at as *mut _ as isize)) };
    at.1
}
#[cfg(not(windows))]
pub fn title_of(_: &str) -> String { String::new() }

/// The windows open now that you could look at (the one in front last first): which it is, its program and its title
#[cfg(windows)]
pub fn windows() -> Vec<(isize, String, String)> {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW};
    extern "system" fn each(h: HWND, at: LPARAM) -> BOOL {
        unsafe {
            let at = &mut *(at.0 as *mut Vec<(isize, u32, String)>);
            // (not the ones Windows keeps out of sight, a program's own pop-ups, or OmniPulse's)
            if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) || GetWindowLongPtrW(h, GWL_EXSTYLE) & WS_EX_TOOLWINDOW.0 as isize != 0 { return true.into(); }
            let mut hid = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut hid as *mut u32 as _, 4);
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            let t = title(h);
            if hid == 0 && pid != std::process::id() && !t.is_empty() && t != "Program Manager" { at.push((h.0 as isize, pid, t)); }
        }
        true.into()
    }
    let mut at: Vec<(isize, u32, String)> = Vec::new();
    unsafe { let _ = EnumWindows(Some(each), LPARAM(&mut at as *mut _ as isize)); }
    let all = running();
    at.into_iter().take(40).map(|(h, pid, t)| (h, all.iter().find(|x| x.0 == pid).map(|x| plain(&x.1)).unwrap_or_default(), t)).collect()
}
#[cfg(not(windows))]
pub fn windows() -> Vec<(isize, String, String)> { Vec::new() }

static LISTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// The programs open now, by name (A to Z, once each), for picking one: Windows' own left out (what's in
/// its folder, and the processes every PC has)
pub fn programs() -> Vec<String> {
    const SKIP: [&str; 18] = ["system", "idle", "registry", "smss", "csrss", "wininit", "winlogon", "services", "lsass", "svchost", "fontdrvhost", "dwm", "conhost", "sihost", "taskhostw", "runtimebroker", "dllhost", "omnipulse-native"];
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let mut seen = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    for (pid, name) in running() {
        let n = plain(&name);
        if n.is_empty() || SKIP.contains(&n.as_str()) || !seen.insert(n.clone()) { continue; }
        let at = place(pid, &name).to_lowercase();
        // (Windows' own, and the ones it won't say where they are: not a program you opened)
        if at.starts_with(&win) || !at.contains('\\') { continue; }
        out.push(n);
    }
    out.sort();
    *LISTED.lock().unwrap() = out.clone();
    out
}

/// The list as it was last shown, for the one picked from it
pub fn programs_listed() -> Vec<String> { LISTED.lock().unwrap().clone() }

/// Every three seconds, while there's something to wait for: what's started since (not what was running
/// when it began looking, as Streamer.bot's), and what's closed (each wanted one's place kept while it runs,
/// as a closed one can't be asked)
fn watch(heard: impl Fn(String, String, &'static str)) {
    let mut seen: Option<HashSet<u32>> = None;
    let mut places: std::collections::HashMap<u32, (String, String)> = std::collections::HashMap::new();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3));
        let wanted = WANTED.lock().unwrap().clone();
        if wanted.is_empty() { seen = None; places.clear(); continue; }
        let now = running();
        for (pid, name) in &now {
            if wanted.contains(&plain(name)) && !places.contains_key(pid) { places.insert(*pid, (plain(name), place(*pid, name))); }
        }
        if let Some(before) = &seen {
            for (pid, name) in &now {
                if before.contains(pid) { continue; }
                if let Some((n, at)) = places.get(pid).filter(|_| wanted.contains(&plain(name))) { heard(n.clone(), at.clone(), "start"); }
            }
        }
        let open: HashSet<u32> = now.iter().map(|x| x.0).collect();
        let gone: Vec<u32> = places.keys().filter(|p| !open.contains(p)).copied().collect();
        for pid in gone {
            if let Some((n, at)) = places.remove(&pid) { if seen.is_some() && wanted.contains(&n) { heard(n, at, "stop"); } }
        }
        seen = Some(open);
    }
}

/// A key's Windows code, by its name (A, 5, F1, Space, PageUp...)
fn vk(name: &str) -> Option<u16> {
    let n = name.trim().to_lowercase();
    let b = n.as_bytes();
    if b.len() == 1 && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit()) { return Some(b[0].to_ascii_uppercase() as u16); }
    if let Some(f) = n.strip_prefix('f').and_then(|x| x.parse::<u16>().ok()).filter(|x| (1..=24).contains(x)) { return Some(0x6F + f); }
    if let Some(d) = n.strip_prefix("numpad").and_then(|x| x.parse::<u16>().ok()).filter(|x| *x <= 9) { return Some(0x60 + d); }
    Some(match n.as_str() {
        "space" => 0x20, "enter" | "return" => 0x0D, "tab" => 0x09, "esc" | "escape" => 0x1B, "backspace" => 0x08,
        "home" => 0x24, "end" => 0x23, "pageup" => 0x21, "pagedown" => 0x22, "insert" => 0x2D, "delete" | "del" => 0x2E,
        "up" => 0x26, "down" => 0x28, "left" => 0x25, "right" => 0x27, "printscreen" => 0x2C, "pause" => 0x13,
        "playpause" | "mediaplaypause" => 0xB3, "nexttrack" | "medianext" => 0xB0, "prevtrack" | "mediaprevious" => 0xB1,
        "volumeup" => 0xAF, "volumedown" => 0xAE, "volumemute" | "mute" => 0xAD,
        ";" => 0xBA, "=" => 0xBB, "," => 0xBC, "-" => 0xBD, "." => 0xBE, "/" => 0xBF, "`" => 0xC0, "[" => 0xDB, "\\" => 0xDC, "]" => 0xDD, "'" => 0xDE,
        _ => return None,
    })
}

/// A key's name, by its Windows code: Streamer.bot keeps its Keyboard Press as the code
pub fn key_name(code: u64) -> String {
    let c = code as u16;
    match c {
        0x30..=0x39 | 0x41..=0x5A => (c as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", c - 0x6F),
        0x60..=0x69 => format!("Numpad{}", c - 0x60),
        _ => ["Space", "Enter", "Tab", "Esc", "Backspace", "Home", "End", "PageUp", "PageDown", "Insert", "Delete", "Up", "Down", "Left", "Right", "PrintScreen", "Pause", "PlayPause", "NextTrack", "PrevTrack", "VolumeUp", "VolumeDown", "Mute"]
            .into_iter().find(|n| vk(n) == Some(c)).map(String::from).unwrap_or_else(|| format!("Key{c}")),
    }
}

/// Keys pressed for you, as "Ctrl+Shift+V": the held ones down, the key pressed, then all let go
#[cfg(windows)]
pub fn press(keys: &str) -> Result<(), String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY};
    let parts: Vec<&str> = keys.split('+').map(|x| x.trim()).filter(|x| !x.is_empty()).collect();
    let Some((last, held)) = parts.split_last() else { return Err("no keys to press".into()) };
    let mut codes = Vec::new();
    for h in held {
        codes.push(match h.to_lowercase().as_str() { "ctrl" | "control" => 0x11, "shift" => 0x10, "alt" => 0x12, "win" | "windows" | "super" => 0x5B, other => vk(other).ok_or_else(|| format!("there's no key called {h}"))? });
    }
    codes.push(vk(last).ok_or_else(|| format!("there's no key called {last}"))?);
    let key = |c: u16, up: bool| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(c), wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } } };
    let mut all: Vec<INPUT> = codes.iter().map(|c| key(*c, false)).collect();
    all.extend(codes.iter().rev().map(|c| key(*c, true)));
    let sent = unsafe { SendInput(&all, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == all.len() { Ok(()) } else { Err("Windows didn't take the key presses".into()) }
}
#[cfg(not(windows))]
pub fn press(_: &str) -> Result<(), String> { Err("only on Windows".into()) }

/// A web address, a file or a program opened, as double-clicking it would; a program's own words after it
pub fn open(target: &str, args: &str) -> Result<(), String> {
    let t = target.trim().trim_matches('"');
    if t.is_empty() { return Err("nothing to open".into()); }
    let web = t.starts_with("http://") || t.starts_with("https://");
    if !web && !std::path::Path::new(t).exists() { return Err(format!("there's no {t} on this PC")); }
    let program = !web && t.to_lowercase().ends_with(".exe");
    // (a web address: by the browser's own way in, never Explorer, which opens a folder for a long one)
    if web { return omnipulse_core::open_browser(t); }
    let r = if program {
        let mut c = std::process::Command::new(t);
        c.args(args.split_whitespace());
        if let Some(dir) = std::path::Path::new(t).parent() { c.current_dir(dir); }
        c.spawn().map(|_| ())
    } else {
        std::process::Command::new("explorer").arg(t).spawn().map(|_| ())
    };
    r.map_err(|e| format!("couldn't open {t}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A program started after it began watching: heard, by name and place (ping, with no console window, so
    /// nothing pops up on screen while the tests run)
    #[test]
    #[cfg(windows)]
    fn hears_a_program_start_and_close() {
        use std::os::windows::process::CommandExt;
        let heard = std::sync::Arc::new(Mutex::new(Vec::<(String, String, &'static str)>::new()));
        let h2 = heard.clone();
        want(vec!["PING.EXE".into()], move |n, p, w| h2.lock().unwrap().push((n, p, w)));
        std::thread::sleep(std::time::Duration::from_millis(3500));
        // (CREATE_NO_WINDOW)
        let mut c = std::process::Command::new("ping").args(["-n", "8", "127.0.0.1"]).stdout(std::process::Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(9);
        while heard.lock().unwrap().is_empty() && std::time::Instant::now() < until { std::thread::sleep(std::time::Duration::from_millis(100)); }
        let _ = c.kill();
        let _ = c.wait();
        let got = heard.lock().unwrap().clone();
        assert!(got.iter().any(|(n, p, w)| n == "ping" && *w == "start" && p.to_lowercase().ends_with("ping.exe")), "{got:?}");
        // (and its closing, its place kept from when it ran)
        let until = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while !heard.lock().unwrap().iter().any(|x| x.2 == "stop") && std::time::Instant::now() < until { std::thread::sleep(std::time::Duration::from_millis(100)); }
        let got = heard.lock().unwrap().clone();
        assert!(got.iter().any(|(n, p, w)| n == "ping" && *w == "stop" && p.to_lowercase().ends_with("ping.exe")), "{got:?}");
    }

    /// What's in front can be asked for whatever it is, and a program that isn't open has no title
    #[test]
    fn the_program_in_front_is_never_the_shell_or_omnipulse() {
        if let Some((n, _)) = front() { assert!(!not_a_game(&n) && n == plain(&n), "{n}"); }
        for n in ["explorer", "streamdeck", "omnipulse-native", ""] { assert!(not_a_game(n), "{n}"); }
        assert!(!not_a_game("destiny2"));
        assert_eq!(title_of("no-such-program-is-open"), "");
    }

    #[test]
    fn keys_and_names() {
        assert_eq!(plain("C:\\Games\\DestinyLauncher.EXE"), "destinylauncher");
        assert_eq!(key_name(86), "V");
        assert_eq!(key_name(0x70), "F1");
        assert_eq!(key_name(0x21), "PageUp");
        assert_eq!(vk("f13"), Some(0x7C));
        assert_eq!(vk("Numpad5"), Some(0x65));
    }
}
