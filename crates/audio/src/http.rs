// Sound from a web address, read like a file: fetched in pieces with range requests, so playback starts
// after the first piece and seeking only fetches what's needed. For progressive streams (SoundCloud's
// MP3s, YouTube's M4A from yt-dlp, plugins' files, the app's own local server). Servers that don't
// take ranges are read straight through (and can't be seeked).

use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;
use symphonia::core::io::MediaSource;

/// The first piece, and every piece of an ordinary file
const PIECE: u64 = 256 * 1024;
/// The largest piece: a big file (a 24-bit / 96 kHz FLAC is 120 MB a song) is fetched in fewer, larger pieces,
/// about PIECES_PER_FILE of them. In 256 KB pieces it was some 470 asks a song, and an addon's server turned
/// away more than about 60 at a time (502 Bad Gateway at piece 60, again at 120), the song stuttering, then stopping
const PIECE_MAX: u64 = 4 * 1024 * 1024;
const PIECES_PER_FILE: u64 = 48;
/// What's kept fetched ahead, at most, in bytes (a big file's larger pieces: fewer of them ahead)
const AHEAD_BYTES: u64 = 48 * 1024 * 1024;

/// The piece size for a file this long: PIECE for an ordinary one, larger (a whole number of PIECEs, up to
/// PIECE_MAX) for a big one
fn piece_for(len: Option<u64>) -> u64 {
    let Some(len) = len else { return PIECE };
    (len / PIECES_PER_FILE / PIECE * PIECE).clamp(PIECE, PIECE_MAX)
}

/// Pieces kept ahead for that piece size: AHEAD of ordinary ones, fewer of larger ones (at least 8)
fn ahead_for(piece: u64) -> u64 { (AHEAD_BYTES / piece).clamp(8, AHEAD) }

/// A fresh address for the same sound, for when the one in use is turned down partway (YouTube's
/// addresses can stop being accepted while a song plays)
pub type Refresh = Box<dyn FnMut() -> Result<String, String> + Send + Sync>;

/// Pieces fetched ahead of where it's read (about 8 MB: minutes of most streams), so the sound never
/// waits on the network while there's any: a slow piece, or the next song being fetched alongside
/// (to measure it), is ridden out
const AHEAD: u64 = 32;

/// Pieces fetched at once: a server slow to answer each ask (one that fetches or unlocks the file as it's
/// asked) still keeps well ahead of the sound
const WORKERS: usize = 3;

/// The longest wait between tries of a piece that fails. The fetcher never gives up while the song is open:
/// some servers turn away a piece far ahead of where they've got to (an addon's answered 502 at about 15 MB
/// into every song) and send it gladly once playback nears it, and giving up made every piece after it wait
/// on the network as it played, the sound stopping for each
const WAIT_MAX_MS: u64 = if cfg!(test) { 40 } else { 3000 };

/// What's fetched, by piece (`piece` bytes from k * `piece`), shared with the fetcher that runs ahead
struct Pieces {
    have: std::collections::HashMap<u64, Vec<u8>>,
    /// the ones being fetched ahead right now
    busy: std::collections::HashSet<u64>,
    /// fetches that failed in a row (each tried again after a short wait)
    errs: u32,
    /// the piece being read (the fetcher keeps AHEAD pieces past it)
    want: u64,
    url: String,
    /// the address as it was given, when `url` is where that one redirected to (a download link made for
    /// the asking): gone back to for a new one if `url` stops being accepted
    origin: Option<String>,
    refreshed: u32,
    /// its piece size (piece_for) and how many are kept ahead (ahead_for)
    piece: u64,
    ahead: u64,
    /// the fetcher gave up (it no longer does: kept for a stream with no fetcher)
    failed: bool,
    stop: bool,
}

type Ahead = std::sync::Arc<(std::sync::Mutex<Pieces>, std::sync::Condvar)>;

pub struct HttpStream {
    client: reqwest::blocking::Client,
    len: Option<u64>,
    ranges: bool,
    pos: u64,
    /// a server without ranges: the one response, read in order
    whole: Option<reqwest::blocking::Response>,
    ahead: Ahead,
    refresh: std::sync::Arc<std::sync::Mutex<Option<Refresh>>>,
}

/// One piece, fetched (a fresh address for it, if the one in use is turned down: a few times at most)
fn fetch_piece(client: &reqwest::blocking::Client, ahead: &Ahead, refresh: &std::sync::Mutex<Option<Refresh>>, k: u64, len: Option<u64>) -> std::io::Result<Vec<u8>> {
    let piece = ahead.0.lock().unwrap().piece;
    let at = k * piece;
    let end = (at + piece - 1).min(len.unwrap_or(u64::MAX).saturating_sub(1));
    let url = ahead.0.lock().unwrap().url.clone();
    let mut res = client.get(&url).header("Range", format!("bytes={at}-{end}")).send().map_err(std::io::Error::other)?;
    // (the address it redirected to has run out: the one it was given asked again, for a new one)
    if !res.status().is_success() {
        let origin = ahead.0.lock().unwrap().origin.clone();
        if let Some(o) = origin {
            let again = client.get(&o).header("Range", format!("bytes={at}-{end}")).send().map_err(std::io::Error::other)?;
            if again.status().is_success() {
                let to = again.url().to_string();
                if to != o { ahead.0.lock().unwrap().url = to; }
                res = again;
            }
        }
    }
    // turned down partway: a fresh address for the same sound, and on from where it was
    if matches!(res.status().as_u16(), 401 | 403 | 404 | 410) {
        let can = ahead.0.lock().unwrap().refreshed < 3;
        if can {
            let mut g = refresh.lock().unwrap();
            // (another fetcher got a fresh one while this was asking: that one used)
            let now = ahead.0.lock().unwrap().url.clone();
            let fresh = if now != url { Some(now) } else if let Some(f) = g.as_mut() {
                let fresh = f().map_err(std::io::Error::other)?;
                { let mut p = ahead.0.lock().unwrap(); p.url = fresh.clone(); p.refreshed += 1; }
                Some(fresh)
            } else { None };
            drop(g);
            if let Some(fresh) = fresh {
                res = client.get(&fresh).header("Range", format!("bytes={at}-{end}")).send().map_err(std::io::Error::other)?;
            }
        }
    }
    if !res.status().is_success() {
        return Err(std::io::Error::other(format!("the stream answered {}", res.status())));
    }
    let whole = res.status().as_u16() == 200;
    let b = res.bytes().map_err(std::io::Error::other)?;
    // (a server that sent the whole file, not the range: the range taken from it)
    let b = if whole && b.len() as u64 > end { b.slice(at as usize..=end as usize) } else { b };
    // (cut short: not the end of the song, a failure, so it's fetched again; before, the song ended there)
    let want = end + 1 - at;
    if (b.len() as u64) < want && len.is_some() {
        return Err(std::io::Error::other(format!("piece {k} came short ({} of {want} bytes)", b.len())));
    }
    Ok(b.to_vec())
}

impl HttpStream {
    pub fn open(url: &str) -> Result<Self, String> {
        Self::open_with(url, None)
    }

    pub fn open_with(url: &str, mut refresh: Option<Refresh>) -> Result<Self, String> {
        let mut url = url.to_string();
        let mut refreshed = 0;
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| e.to_string())?;
        // the first piece tells us the length and whether ranges work
        let mut res = client
            .get(&url)
            .header("Range", format!("bytes=0-{}", PIECE - 1))
            .send()
            .map_err(|e| format!("Couldn't reach the stream: {e}"))?;
        // (turned down: a fresh address, once)
        if matches!(res.status().as_u16(), 401 | 403 | 404 | 410) {
            if let Some(f) = refresh.as_mut() {
                url = f()?;
                refreshed += 1;
                res = client.get(&url).header("Range", format!("bytes=0-{}", PIECE - 1)).send().map_err(|e| format!("Couldn't reach the stream: {e}"))?;
            }
        }
        let status = res.status();
        if !status.is_success() {
            return Err(format!("The stream answered {status}."));
        }
        let ranges = status.as_u16() == 206;
        // (an address that redirects to the sound itself, a download link made each time it's asked: the pieces
        // after this come from where it led, not by asking for a new link for every one, which such a service
        // soon refuses; the address as given kept, for when that link runs out)
        let landed = res.url().to_string();
        let origin = (landed != url).then(|| std::mem::replace(&mut url, landed));
        let mut len: Option<u64> = if ranges {
            res.headers()
                .get("content-range")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit('/').next())
                .and_then(|v| v.parse().ok())
        } else {
            res.content_length()
        };
        // (a server that takes ranges but doesn't say the whole length with them: asked for everything from
        // the start, its length read from that answer, and the answer dropped unread)
        if ranges && len.is_none() {
            len = client.get(&url).header("Range", "bytes=0-").send().ok().filter(|r| r.status().as_u16() == 206).and_then(|r| r.content_length()).filter(|l| *l > 0);
        }
        let piece = if ranges { piece_for(len) } else { PIECE };
        let ahead: Ahead = std::sync::Arc::new((std::sync::Mutex::new(Pieces { have: Default::default(), busy: Default::default(), errs: 0, want: 0, url, origin, refreshed, piece, ahead: ahead_for(piece), failed: false, stop: false }), std::sync::Condvar::new()));
        let refresh = std::sync::Arc::new(std::sync::Mutex::new(refresh));
        let mut s = Self { client, len, ranges, pos: 0, whole: None, ahead, refresh };
        if ranges {
            let first = res.bytes().map_err(|e| e.to_string())?.to_vec();
            // (a big file's larger pieces: the first answer isn't a whole one, so its first piece is fetched as the rest are)
            if piece == PIECE { s.ahead.0.lock().unwrap().have.insert(0, first); }
            // the fetchers: the pieces after the one being read, in order, kept AHEAD in front, a few at once. A
            // piece that fails is tried again after a short wait; only many failures in a row stop them (before,
            // one failure stopped them for the rest of the song, and every piece after it was fetched as it was
            // needed, the sound stopping for each)
            if let Some(len) = len {
                let last = len.saturating_sub(1) / piece;
                for _ in 0..WORKERS {
                    let (client, ahead, refresh) = (s.client.clone(), s.ahead.clone(), s.refresh.clone());
                    std::thread::Builder::new().name("stream ahead".into()).spawn(move || loop {
                        let k = {
                            let (m, cv) = &*ahead;
                            let mut p = m.lock().unwrap();
                            loop {
                                if p.stop || p.failed { return; }
                                let to = (p.want + p.ahead).min(last);
                                if let Some(k) = (p.want..=to).find(|k| !p.have.contains_key(k) && !p.busy.contains(k)) { p.busy.insert(k); break k; }
                                p = cv.wait_timeout(p, Duration::from_millis(500)).unwrap().0;
                            }
                        };
                        let got = fetch_piece(&client, &ahead, &refresh, k, Some(len));
                        let (m, cv) = &*ahead;
                        let mut p = m.lock().unwrap();
                        p.busy.remove(&k);
                        let wait = match got {
                            Ok(b) => {
                                p.have.insert(k, b);
                                if p.errs > 0 { eprintln!("stream ahead: piece {k} of {last} came after {} failed tries", p.errs); }
                                p.errs = 0;
                                // (only what's near: a piece or two behind, and what's ahead)
                                let want = p.want;
                                let ahead = p.ahead;
                                p.have.retain(|&i, _| i + 2 >= want && i <= want + ahead + 2);
                                None
                            }
                            Err(e) => {
                                p.errs += 1;
                                if p.errs == 1 { eprintln!("stream ahead: piece {k} of {last} failed ({e}); trying again until it comes"); }
                                Some(Duration::from_millis((250u64 << p.errs.min(4)).min(WAIT_MAX_MS)))
                            }
                        };
                        drop(p);
                        cv.notify_all();
                        if let Some(w) = wait { std::thread::sleep(w); }
                    }).map_err(|e| e.to_string())?;
                }
            }
        } else {
            s.whole = Some(res);
        }
        Ok(s)
    }

    /// The piece `k`: fetched ahead already, coming (waited for), or fetched now
    fn piece(&self, k: u64) -> std::io::Result<Vec<u8>> {
        {
            let (m, cv) = &*self.ahead;
            let mut p = m.lock().unwrap();
            p.want = k;
            cv.notify_all();
            loop {
                if let Some(b) = p.have.get(&k) { return Ok(b.clone()); }
                if !p.busy.contains(&k) { break; }
                let (q, t) = cv.wait_timeout(p, Duration::from_secs(30)).unwrap();
                p = q;
                if t.timed_out() { break; }
            }
        }
        let mut tries = 0;
        let b = loop {
            match fetch_piece(&self.client, &self.ahead, &self.refresh, k, self.len) {
                Ok(b) => break b,
                // (a server turning asks away for a while (502 for a few seconds): waited out, up to about half a
                // minute, a pause rather than the song stopping there)
                Err(e) if tries < 12 => {
                    tries += 1;
                    eprintln!("stream: piece {k} failed as it was needed ({e}); trying again ({tries})");
                    std::thread::sleep(Duration::from_millis((300 * tries).min(WAIT_MAX_MS)));
                }
                Err(e) => {
                    eprintln!("stream: piece {k} failed {} times as it was needed ({e}); the song stops here", tries + 1);
                    return Err(e);
                }
            }
        };
        self.ahead.0.lock().unwrap().have.insert(k, b.clone());
        Ok(b)
    }
}

impl Drop for HttpStream {
    fn drop(&mut self) {
        let (m, cv) = &*self.ahead;
        m.lock().unwrap().stop = true;
        cv.notify_all();
    }
}

impl Read for HttpStream {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if let Some(r) = self.whole.as_mut() {
            let n = r.read(out)?;
            self.pos += n as u64;
            return Ok(n);
        }
        if self.len.is_some_and(|l| self.pos >= l) {
            return Ok(0);
        }
        let piece = self.ahead.0.lock().unwrap().piece;
        let k = self.pos / piece;
        let b = self.piece(k)?;
        let from = (self.pos - k * piece) as usize;
        if from >= b.len() {
            return Ok(0);
        }
        let n = out.len().min(b.len() - from);
        out[..n].copy_from_slice(&b[from..from + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for HttpStream {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let target = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(d) => self.pos as i64 + d,
            SeekFrom::End(d) => self.len.ok_or_else(|| std::io::Error::other("length unknown"))? as i64 + d,
        };
        if target < 0 {
            return Err(std::io::Error::other("before the start"));
        }
        if self.whole.is_some() && target as u64 != self.pos {
            return Err(std::io::Error::other("this stream can't be seeked"));
        }
        self.pos = target as u64;
        Ok(self.pos)
    }
}

impl MediaSource for HttpStream {
    fn is_seekable(&self) -> bool {
        self.ranges && self.len.is_some()
    }
    fn byte_len(&self) -> Option<u64> {
        self.len
    }
}

/// A web address's sound, ready to play; `ext` (like "mp3" or "m4a") helps find its format
pub fn open_url(url: &str, ext: &str) -> Result<crate::Decoded, String> {
    crate::Decoded::open(Box::new(HttpStream::open(url)?), ext)
}

/// The same, with a way to a fresh address if this one's turned down partway
pub fn open_url_refreshing(url: &str, ext: &str, refresh: Refresh) -> Result<crate::Decoded, String> {
    crate::Decoded::open(Box::new(HttpStream::open_with(url, Some(refresh))?), ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A real address's length, as the player sees it (OMNIPULSE_LEN_URL=<address>, OMNIPULSE_LEN_EXT=flac)
    /// (for real: a stream given in OMNIPULSE_TEST_STREAM read through as fast as it comes)
    #[test]
    #[ignore]
    fn a_real_stream_reads_through() {
        let Ok(url) = std::env::var("OMNIPULSE_TEST_STREAM") else { return };
        let t = std::time::Instant::now();
        let mut s = HttpStream::open(&url).expect("opens");
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0u64;
        loop { let n = s.read(&mut buf).expect("reads"); if n == 0 { break; } total += n as u64; }
        eprintln!("read {total} bytes in {:.1} s, pieces of {} bytes", t.elapsed().as_secs_f32(), s.ahead.0.lock().unwrap().piece);
        assert_eq!(Some(total), s.len);
    }

    #[test]
    fn a_big_file_comes_in_fewer_bigger_pieces() {
        assert_eq!(piece_for(Some(5_000_000)), PIECE);
        assert_eq!(piece_for(None), PIECE);
        let hi_res = piece_for(Some(119_748_649));
        assert!(hi_res > PIECE && hi_res <= PIECE_MAX && hi_res % PIECE == 0);
        assert!(119_748_649 / hi_res <= 60);
        assert_eq!(ahead_for(PIECE), AHEAD);
        assert!(ahead_for(hi_res) * hi_res <= AHEAD_BYTES && ahead_for(hi_res) >= 8);
    }

    #[test]
    #[ignore]
    fn a_real_address_length() {
        let Ok(url) = std::env::var("OMNIPULSE_LEN_URL") else { return };
        let ext = std::env::var("OMNIPULSE_LEN_EXT").unwrap_or_else(|_| "mp3".into());
        let d = open_url(&url, &ext).unwrap();
        println!("length: {:?}, tags: {:?}", crate::Source::duration_ms(&d), crate::Source::tags(&d));
    }
    use std::io::{BufRead, BufReader, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// A download link made for the asking (it redirects to the file each time), whose file takes ranges
    /// but doesn't say its whole length with them: asked for a link once, not for every piece; its length
    /// known all the same, so it can be seeked and its end is its end
    #[test]
    fn a_redirecting_link_is_followed_once_and_its_length_found() {
        let data: Arc<Vec<u8>> = Arc::new((0..700_000u32).map(|i| (i % 251) as u8).collect());
        let links = Arc::new(AtomicUsize::new(0));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (d, l) = (data.clone(), links.clone());
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let (d, l) = (d.clone(), l.clone());
                std::thread::spawn(move || {
                    let mut r = BufReader::new(s.try_clone().unwrap());
                    let mut s = s;
                    loop {
                        let mut first = String::new();
                        if r.read_line(&mut first).unwrap_or(0) == 0 { return; }
                        let (mut from, mut to) = (None, None);
                        loop {
                            let mut h = String::new();
                            if r.read_line(&mut h).unwrap_or(0) == 0 || h.trim().is_empty() { break; }
                            if let Some(v) = h.to_lowercase().strip_prefix("range: bytes=") {
                                let mut p = v.trim().split('-');
                                from = p.next().and_then(|x| x.parse::<usize>().ok());
                                to = p.next().and_then(|x| x.parse::<usize>().ok());
                            }
                        }
                        let path = first.split_whitespace().nth(1).unwrap_or("").to_string();
                        if path.starts_with("/link") {
                            // (more than a few asks for a link: refused, as the service does)
                            if l.fetch_add(1, Ordering::SeqCst) >= 3 { let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n"); continue; }
                            let _ = s.write_all(format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{port}/file\r\nContent-Length: 0\r\n\r\n").as_bytes());
                            continue;
                        }
                        let a = from.unwrap_or(0);
                        if a >= d.len() { let _ = s.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n"); continue; }
                        let b = to.map(|t| t + 1).unwrap_or(d.len()).min(d.len());
                        // (206, and no Content-Range)
                        let _ = s.write_all(format!("HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\n\r\n", b - a).as_bytes());
                        let _ = s.write_all(&d[a..b]);
                    }
                });
            }
        });
        let mut st = HttpStream::open(&format!("http://127.0.0.1:{port}/link")).unwrap();
        assert_eq!(st.byte_len(), Some(700_000));
        assert!(st.is_seekable());
        let mut all = Vec::new();
        st.read_to_end(&mut all).unwrap();
        assert!(all == *data, "read {} bytes", all.len());
        st.seek(SeekFrom::Start(600_000)).unwrap();
        let mut tail = Vec::new();
        st.read_to_end(&mut tail).unwrap();
        assert!(tail == data[600_000..]);
        assert!(links.load(Ordering::SeqCst) <= 2, "asked for a link {} times", links.load(Ordering::SeqCst));
    }

    /// A piece the server fails once (as a busy one can): fetched again after a short wait, and the pieces
    /// after it still fetched ahead, so the sound doesn't wait on every one for the rest of the song
    #[test]
    fn one_failed_piece_doesnt_stop_the_fetching_ahead() {
        let data: Arc<Vec<u8>> = Arc::new((0..(PIECE as u32 * 12)).map(|i| (i % 251) as u8).collect());
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let (failed, cut) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (d, f, c) = (data.clone(), failed.clone(), cut.clone());
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                let r = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string()).unwrap_or_default();
                let (a, b) = r.trim_start_matches("bytes=").split_once('-').unwrap();
                let a: usize = a.parse().unwrap();
                let b: usize = b.parse::<usize>().unwrap_or(d.len() - 1).min(d.len() - 1);
                // (the third piece: turned away the first time it's asked for; the fifth: cut short the first time)
                if a == 2 * PIECE as usize && f.fetch_add(1, Ordering::SeqCst) == 0 { let _ = req.respond(tiny_http::Response::empty(503)); continue; }
                let b = if a == 4 * PIECE as usize && c.fetch_add(1, Ordering::SeqCst) == 0 { a + 1000 } else { b };
                let res = tiny_http::Response::from_data(d[a..=b].to_vec()).with_status_code(206)
                    .with_header(tiny_http::Header::from_bytes("Content-Range", format!("bytes {a}-{b}/{}", d.len())).unwrap());
                let _ = req.respond(res);
            }
        });
        let mut st = HttpStream::open(&format!("http://127.0.0.1:{port}/a")).unwrap();
        // (every piece there before it's read)
        let t0 = std::time::Instant::now();
        while st.ahead.0.lock().unwrap().have.len() < 12 && t0.elapsed() < Duration::from_secs(10) { std::thread::sleep(Duration::from_millis(20)); }
        { let p = st.ahead.0.lock().unwrap(); assert_eq!(p.have.len(), 12); assert!(!p.failed); }
        assert_eq!((failed.load(Ordering::SeqCst), cut.load(Ordering::SeqCst)), (2, 2));
        let mut all = Vec::new();
        st.read_to_end(&mut all).unwrap();
        assert!(all == *data);
    }

    /// A server that turns a piece away many times (as an addon's does far ahead of where it's got to): the
    /// fetcher keeps trying until it comes, then fetches the rest ahead as before, never giving up
    #[test]
    fn a_piece_turned_away_many_times_is_waited_for_not_given_up_on() {
        let data: Arc<Vec<u8>> = Arc::new((0..(PIECE as u32 * 10)).map(|i| (i % 251) as u8).collect());
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let refused = Arc::new(AtomicUsize::new(0));
        let (d, f) = (data.clone(), refused.clone());
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                let r = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string()).unwrap_or_default();
                let (a, b) = r.trim_start_matches("bytes=").split_once('-').unwrap();
                let a: usize = a.parse().unwrap();
                let b: usize = b.parse::<usize>().unwrap_or(d.len() - 1).min(d.len() - 1);
                if a == 5 * PIECE as usize && f.fetch_add(1, Ordering::SeqCst) < 20 { let _ = req.respond(tiny_http::Response::empty(502)); continue; }
                let res = tiny_http::Response::from_data(d[a..=b].to_vec()).with_status_code(206)
                    .with_header(tiny_http::Header::from_bytes("Content-Range", format!("bytes {a}-{b}/{}", d.len())).unwrap());
                let _ = req.respond(res);
            }
        });
        let st = HttpStream::open(&format!("http://127.0.0.1:{port}/a")).unwrap();
        let t0 = std::time::Instant::now();
        while st.ahead.0.lock().unwrap().have.len() < 10 && t0.elapsed() < Duration::from_secs(15) { std::thread::sleep(Duration::from_millis(20)); }
        let p = st.ahead.0.lock().unwrap();
        assert_eq!(p.have.len(), 10);
        assert!(!p.failed);
        assert!(refused.load(Ordering::SeqCst) > 20);
    }

    /// A big file (a hi-res FLAC's size) from a server that turns away a 61st ask: read through whole, in
    /// fewer than 60 asks, nothing turned away
    #[test]
    fn a_big_file_reads_through_a_server_that_limits_asks() {
        let data: Arc<Vec<u8>> = Arc::new((0..(100u32 * 1024 * 1024)).map(|i| (i % 251) as u8).collect());
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let port = server.server_addr().to_ip().unwrap().port();
        let (asks, refused) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (d, n, f) = (data.clone(), asks.clone(), refused.clone());
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                if n.fetch_add(1, Ordering::SeqCst) >= 60 { f.fetch_add(1, Ordering::SeqCst); let _ = req.respond(tiny_http::Response::empty(502)); continue; }
                let r = req.headers().iter().find(|h| h.field.equiv("Range")).map(|h| h.value.as_str().to_string()).unwrap_or_default();
                let (a, b) = r.trim_start_matches("bytes=").split_once('-').unwrap();
                let a: usize = a.parse().unwrap();
                let b: usize = b.parse::<usize>().unwrap_or(d.len() - 1).min(d.len() - 1);
                let res = tiny_http::Response::from_data(d[a..=b].to_vec()).with_status_code(206)
                    .with_header(tiny_http::Header::from_bytes("Content-Range", format!("bytes {a}-{b}/{}", d.len())).unwrap());
                let _ = req.respond(res);
            }
        });
        let mut st = HttpStream::open(&format!("http://127.0.0.1:{port}/a")).unwrap();
        let mut all = Vec::new();
        st.read_to_end(&mut all).unwrap();
        assert!(all == *data);
        assert_eq!(refused.load(Ordering::SeqCst), 0);
        assert!(asks.load(Ordering::SeqCst) <= 60);
    }
}
