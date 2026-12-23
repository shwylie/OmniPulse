// Spotify Connect: when the Spotify plugin is installed, OmniPulse shows up as a speaker in your Spotify app. What you
// play on it there plays here, through OmniPulse's own player: the plugin sends the sound over this PC's own
// socket as it plays, and says when the song changes, pauses, plays, seeks or moves to another device
// (main.rs's connect_event). Play, pause, skip and seek here go back to Spotify (command).
//
// The sound is one stream for the whole session. Each song gets its own source (so it's shown, counted and
// scrobbled as any song), and every one reads from the same buffer, so the sound runs on unbroken across songs.

use omnipulse_audio::Source;
use serde_json::Value;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Duration;

const RATE: u32 = 44_100;
/// how much sound is held here ahead of the player (more would make Spotify's own controls feel late)
const AHEAD: usize = (RATE as usize / 4) * 2;

struct Ring {
    buf: VecDeque<f32>,
    /// a Spotify Connect session is playing here (off: what comes is dropped)
    on: bool,
}

static RING: (Mutex<Ring>, Condvar) = (Mutex::new(Ring { buf: VecDeque::new(), on: false }), Condvar::new());
/// the Spotify song playing here through the speaker (its uri)
static CURRENT: Mutex<Option<String>> = Mutex::new(None);
/// a seek Spotify made (so it isn't sent back to Spotify as one of yours)
static SEEK_FROM_SPOTIFY: AtomicU64 = AtomicU64::new(u64::MAX);
static READER: AtomicBool = AtomicBool::new(false);

/// A Spotify Connect session is playing here
pub fn active() -> bool {
    RING.0.lock().unwrap().on
}

/// This song is the one Spotify Connect is playing here
pub fn is_current(uri: &str) -> bool {
    active() && CURRENT.lock().unwrap().as_deref() == Some(uri)
}

/// Spotify started (or moved to) a song on the speaker
pub fn begin(uri: &str) {
    *CURRENT.lock().unwrap() = Some(uri.to_string());
    let mut r = RING.0.lock().unwrap();
    r.on = true;
    drop(r);
    RING.1.notify_all();
}

/// The session's over here (moved to another device, or something else of yours is playing)
pub fn end() {
    *CURRENT.lock().unwrap() = None;
    let mut r = RING.0.lock().unwrap();
    r.on = false;
    r.buf.clear();
    drop(r);
    RING.1.notify_all();
}

/// Spotify seeked: the engine's seek that follows isn't sent back
pub fn seeked_by_spotify(ms: u64) {
    SEEK_FROM_SPOTIFY.store(ms, Ordering::SeqCst);
}

/// One of OmniPulse's buttons, sent to Spotify: play, pause, next, prev, seek
pub fn command(rt: &tokio::runtime::Handle, cmd: &str, arg: Value) {
    let cmd = cmd.to_string();
    rt.spawn(async move {
        if let Err(e) = crate::plugrun::spotify_call("sp_connect", vec![Value::from(cmd.clone()), arg]).await {
            omnipulse_core::diag::note(&format!("Spotify Connect {cmd}: {e}"));
        }
    });
}

/// The plugin's sound, read as it comes (once; it reconnects if the plugin restarts)
pub fn listen(rt: &tokio::runtime::Handle) {
    if READER.swap(true, Ordering::SeqCst) { return; }
    let rt = rt.clone();
    std::thread::Builder::new().name("spotify connect sound".into()).spawn(move || {
        loop {
            match rt.block_on(crate::plugrun::spotify_call("sp_connect_pcm", vec![])) {
                Ok(v) => if let Some(url) = v.as_str() { if let Err(e) = read_from(url) { omnipulse_core::diag::note(&format!("Spotify Connect sound: {e}")); } },
                // (the plugin's gone: no more to read)
                Err(_) => break,
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        READER.store(false, Ordering::SeqCst);
    }).ok();
}

fn read_from(url: &str) -> Result<(), String> {
    let rest = url.strip_prefix("http://").ok_or("not a local address")?;
    let (host, path) = rest.split_once('/').ok_or("no path")?;
    let mut c = std::net::TcpStream::connect(host).map_err(|e| e.to_string())?;
    write!(c, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").map_err(|e| e.to_string())?;
    let mut r = BufReader::new(c);
    let mut line = String::new();
    r.read_line(&mut line).map_err(|e| e.to_string())?;
    if !line.contains(" 200 ") { return Err(line.trim().to_string()); }
    loop {
        line.clear();
        if r.read_line(&mut line).map_err(|e| e.to_string())? == 0 { return Ok(()); }
        if line.trim().is_empty() { break; }
    }
    let mut bytes = vec![0u8; 8 * 1024];
    let mut left: Vec<u8> = Vec::new();
    loop {
        let n = r.read(&mut bytes).map_err(|e| e.to_string())?;
        if n == 0 { return Ok(()); }
        left.extend_from_slice(&bytes[..n]);
        // (whole stereo frames only: 8 bytes each)
        let whole = left.len() / 8 * 8;
        let samples: Vec<f32> = left[..whole].chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        left.drain(..whole);
        let mut g = RING.0.lock().unwrap();
        if !g.on {
            // (nothing playing it here: dropped at the pace it would have played)
            drop(g);
            std::thread::sleep(Duration::from_micros(samples.len() as u64 * 1_000_000 / (RATE as u64 * 2)));
            continue;
        }
        g.buf.extend(samples);
        RING.1.notify_all();
        // (held here only a little ahead: the plugin waits, and so does Spotify's player)
        while g.on && g.buf.len() > AHEAD {
            g = RING.1.wait_timeout(g, Duration::from_millis(20)).unwrap().0;
        }
    }
}

/// A Spotify Connect song, for the engine: the session's sound from where it is
pub struct ConnectSource {
    ms: u64,
    rt: tokio::runtime::Handle,
}

pub fn source(ms: u64, rt: tokio::runtime::Handle) -> Box<dyn Source> {
    Box::new(ConnectSource { ms, rt })
}

impl Source for ConnectSource {
    fn rate(&self) -> u32 { RATE }

    fn duration_ms(&self) -> Option<u64> { Some(self.ms) }

    fn read(&mut self, out: &mut Vec<f32>) -> Result<bool, String> {
        let mut g = RING.0.lock().unwrap();
        let mut waited = 0;
        while g.on && g.buf.is_empty() && waited < 20 {
            g = RING.1.wait_timeout(g, Duration::from_millis(250)).unwrap().0;
            waited += 1;
        }
        if g.buf.is_empty() {
            // (nothing yet, or the session's over: a moment of quiet, never an end, so OmniPulse doesn't move on by itself)
            out.extend(std::iter::repeat_n(0.0, 1024 * 2));
            return Ok(true);
        }
        let n = g.buf.len().min(4096 * 2) & !1;
        out.extend(g.buf.drain(..n));
        drop(g);
        RING.1.notify_all();
        Ok(true)
    }

    fn seek(&mut self, ms: u64) -> Result<u64, String> {
        // (Spotify's own seek, followed here: not sent back)
        if SEEK_FROM_SPOTIFY.swap(u64::MAX, Ordering::SeqCst) == ms { return Ok(ms); }
        RING.0.lock().unwrap().buf.clear();
        command(&self.rt, "seek", Value::from(ms));
        Ok(ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_runs_on_across_songs_and_never_ends_by_itself() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        begin("spotify:track:a");
        assert!(is_current("spotify:track:a") && !is_current("spotify:track:b"));
        RING.0.lock().unwrap().buf.extend([0.5f32; 8]);
        let mut a = source(1000, rt.handle().clone());
        let mut out = Vec::new();
        assert!(a.read(&mut out).unwrap());
        assert_eq!(out, vec![0.5; 8]);
        // (the next song: a new source, the same sound)
        begin("spotify:track:b");
        RING.0.lock().unwrap().buf.extend([0.25f32; 4]);
        let mut b = source(2000, rt.handle().clone());
        out.clear();
        assert!(b.read(&mut out).unwrap());
        assert_eq!(out, vec![0.25; 4]);
        // (over: quiet, not an end)
        end();
        out.clear();
        assert!(b.read(&mut out).unwrap());
        assert!(out.iter().all(|x| *x == 0.0) && !out.is_empty());
        assert!(!active());
        // (Spotify's own seek isn't sent back)
        seeked_by_spotify(5000);
        assert_eq!(b.seek(5000).unwrap(), 5000);
        assert_eq!(SEEK_FROM_SPOTIFY.load(Ordering::SeqCst), u64::MAX);
    }
}
