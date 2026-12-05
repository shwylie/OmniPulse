// The queue: what's playing, Next Up (yours) and then Autoplay's picks, which are kept apart so
// anything you add goes before them. Shuffling that doesn't keep serving the same songs, autoplay
// taking turns between platforms, and the saved session (as in js/queue, shuffle, autoplay, session).

use crate::track::Track;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug)]
pub struct QItem {
    pub t: Track,
    /// added by autoplay (not by you)
    pub auto: bool,
    /// who asked for it in chat ("" for you)
    pub by: String,
    /// put there by you (Add to Queue, Play Next), not the list it's playing from: what you add next
    /// goes after these, ahead of the rest of the list (the web app's queuedByYou)
    pub queued: bool,
}

impl QItem {
    pub fn mine(t: Track) -> QItem {
        QItem { t, auto: false, by: String::new(), queued: false }
    }
    /// added by you (Add to Queue, Play Next)
    pub fn queued(t: Track) -> QItem {
        QItem { t, auto: false, by: String::new(), queued: true }
    }
    pub fn auto(t: Track) -> QItem {
        QItem { t, auto: true, by: String::new(), queued: false }
    }
}

thread_local! {
    /// the song a mix has lined up to come in next (Seamless Mix: got ready, its blend set in the player): it
    /// stays next, whatever's queued meanwhile (a request just before a blend went in ahead of it, and the
    /// queue and what was heard parted ways: the request was lost)
    static HELD: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

/// A mix has lined `key` up to come in next
pub fn hold(key: &str) { HELD.with(|h| *h.borrow_mut() = key.to_string()); }
/// It's in, or it won't be
pub fn release() { HELD.with(|h| h.borrow_mut().clear()); }

#[derive(Default)]
pub struct Queue {
    pub items: Vec<QItem>,
    pub qi: Option<usize>,
    /// the list it was started from (a playlist's, a page's name), for its heading in the queue
    pub name: String,
}

impl Queue {
    /// The first place something can go in after what's playing: past the song a mix has lined up, if
    /// that's the next one
    fn first_free(&self) -> usize {
        let next = self.qi.map_or(0, |i| i + 1).min(self.items.len());
        let held = HELD.with(|h| { let h = h.borrow(); !h.is_empty() && self.items.get(next).is_some_and(|q| q.t.key == *h) });
        next + held as usize
    }

    pub fn current(&self) -> Option<&Track> {
        self.qi.and_then(|i| self.items.get(i)).map(|q| &q.t)
    }

    /// Where "Add to Queue" goes: after everything you queued, before autoplay's picks
    pub fn autoplay_start(&self) -> usize {
        let from = self.qi.map_or(0, |i| i + 1);
        (from..self.items.len()).find(|&i| self.items[i].auto).unwrap_or(self.items.len())
    }

    /// A list to play from `start` (a playlist, the Library...): the queue becomes it
    pub fn set_list(&mut self, list: Vec<Track>, start: usize) {
        self.items = list.into_iter().skip(start).take(1000).map(QItem::mine).collect();
        self.qi = if self.items.is_empty() { None } else { Some(0) };
    }

    /// One track (from search, or a shelf): it takes the current one's place, the rest stays
    pub fn replace_current(&mut self, t: Track) {
        match self.qi {
            Some(i) if i < self.items.len() => self.items[i] = QItem::mine(t),
            _ => {
                self.items.push(QItem::mine(t));
                self.qi = Some(self.items.len() - 1);
            }
        }
    }

    /// The same song further on in the list that's playing (or among autoplay's picks): taken out, as
    /// it's queued now (what you queued, and chat requests, stay where they are)
    fn take_from_list(&mut self, key: &str) {
        let from = self.first_free();
        let mut i = from;
        while i < self.items.len() {
            let q = &self.items[i];
            if q.t.key == key && !q.queued && q.by.is_empty() { self.items.remove(i); } else { i += 1; }
        }
    }

    pub fn play_next(&mut self, t: Track) {
        self.take_from_list(&t.key);
        let at = self.first_free();
        self.items.insert(at, QItem::queued(t));
        if self.qi.is_none() {
            self.qi = Some(0);
        }
    }

    /// Where Add to Queue puts a track (as the web app's queuedEnd): after what's playing and anything
    /// else you've queued, ahead of the rest of the list that's playing (and of autoplay's picks)
    pub fn queued_end(&self) -> usize {
        let mut i = self.first_free();
        while i < self.items.len() && (self.items[i].queued || !self.items[i].by.is_empty()) { i += 1; }
        i
    }

    pub fn add(&mut self, t: Track) {
        self.take_from_list(&t.key);
        let at = self.queued_end();
        self.items.insert(at, QItem::queued(t));
        if self.qi.is_none() {
            self.qi = Some(0);
        }
    }

    /// A chat request: queued like Add to Queue (after what you've queued and the other requests, ahead of
    /// the rest of the list; coming up further on in it: moved up), with who asked; its place in the queue
    /// (0: playing)
    pub fn add_request(&mut self, t: Track, by: &str) -> usize {
        self.take_from_list(&t.key);
        let at = self.queued_end();
        self.items.insert(at, QItem { t, auto: false, by: by.to_string(), queued: false });
        if self.qi.is_none() {
            self.qi = Some(0);
        }
        at - self.qi.unwrap_or(0)
    }

    /// The queue's Clear: only what's playing kept
    pub fn clear(&mut self) {
        match self.qi.and_then(|i| (i < self.items.len()).then(|| self.items.remove(i))) {
            Some(q) => { self.items = vec![q]; self.qi = Some(0); }
            None => { self.items.clear(); self.qi = None; }
        }
    }

    /// Clear requests: the chat requests still to play taken out
    pub fn clear_requests(&mut self) -> usize {
        let from = self.qi.map_or(0, |i| i + 1);
        let before = self.items.len();
        let mut k = 0;
        self.items.retain(|q| { let keep = k < from || q.by.is_empty(); k += 1; keep });
        before - self.items.len()
    }

    /// Chat requests still to play
    pub fn pending_requests(&self) -> impl Iterator<Item = &QItem> {
        self.items.iter().skip(self.qi.map_or(0, |i| i + 1)).filter(|q| !q.by.is_empty())
    }

    /// Moves a queued track to play next
    pub fn move_next(&mut self, i: usize) {
        let Some(cur) = self.qi else { return };
        let at = self.first_free();
        if i <= cur || i < at || i >= self.items.len() {
            return;
        }
        let mut q = self.items.remove(i);
        q.auto = false;
        self.items.insert(at, q);
    }

    pub fn remove(&mut self, i: usize) {
        if i >= self.items.len() || Some(i) == self.qi {
            return;
        }
        self.items.remove(i);
        if let Some(cur) = self.qi {
            if i < cur {
                self.qi = Some(cur - 1);
            }
        }
    }

    /// Autoplay switched off: its unplayed picks go
    pub fn drop_autoplay(&mut self) {
        let cur = self.qi.unwrap_or(0);
        let mut k = 0;
        self.items.retain(|q| {
            let keep = k <= cur || !q.auto;
            k += 1;
            keep
        });
    }

    /// What's still to come, shuffled fairly (the current track stays where it is)
    /// recent: (the Avoid Recent Plays time frame, now), for a queue from your Library or a playlist,
    /// whose recent plays are spaced out (space_recent)
    pub fn shuffle_rest(&mut self, last_played: &HashMap<String, u64>, recent: Option<(u64, u64)>) {
        let from = self.qi.map_or(0, |i| i + 1);
        let start = self.autoplay_start();
        if start <= from + 1 {
            return;
        }
        // (only the rest of the list: what you queued and chat requests stay where they are, ahead of it)
        let at: Vec<usize> = (from..start).filter(|&i| !self.items[i].queued && self.items[i].by.is_empty()).collect();
        if at.len() < 2 { return; }
        let mine: Vec<Track> = at.iter().map(|&i| self.items[i].t.clone()).collect();
        let mut shuffled = fair_shuffle(mine, last_played);
        if let Some((window, now)) = recent {
            shuffled = space_recent(shuffled, last_played, window, now);
        }
        // (the platforms taking turns, as far as they can)
        let shuffled = spread_platforms(shuffled);
        for (&i, t) in at.iter().zip(shuffled) {
            self.items[i] = QItem::mine(t);
        }
    }

    /// Up next, for the queue panel: (index in the queue, the track, the heading above it if any). As
    /// the web app's: what you queued ("Next in Queue"), the rest of the list ("Next From <its name>"),
    /// then autoplay's picks, each run with its own heading
    pub fn panel(&self) -> Vec<(usize, &QItem, String)> {
        let Some(cur) = self.qi else { return Vec::new() };
        let mut out = Vec::new();
        let mut last = String::new();
        let from = format!("Next From {}", if self.name.is_empty() { "Your List" } else { &self.name });
        for (i, q) in self.items.iter().enumerate().skip(cur) {
            let head = if i == cur { "Now Playing".to_string() } else if q.auto { "Autoplay".to_string() } else if q.queued || !q.by.is_empty() { "Next in Queue".to_string() } else { from.clone() };
            out.push((i, q, if head != last { head.clone() } else { String::new() }));
            last = head;
        }
        out
    }

    // ---------- the session: saved as you listen, restored (paused) at start ----------
    pub fn to_session(&self, pos_ms: u64) -> Value {
        // (1,000 kept: the ones around what's playing, a hundred behind it, so it's always among them;
        // the first 1,000 of a big list left it out once you were past them, and nothing came back)
        let from = self.qi.unwrap_or(0).saturating_sub(100);
        json!({
            "qi": self.qi.map(|q| q - from),
            "posMs": pos_ms,
            "savedAt": omnipulse_core::now_secs() * 1000,
            "listName": self.name,
            "queue": self.items.iter().skip(from).take(1000).map(|q| {
                let mut s = q.t.to_snapshot();
                if q.auto { s["autoplay"] = json!(true); }
                if !q.by.is_empty() { s["requestedBy"] = json!(q.by); }
                if q.queued { s["queuedByYou"] = json!(true); }
                s
            }).collect::<Vec<_>>(),
        })
    }

    pub fn from_session(v: &Value) -> Option<(Queue, u64)> {
        let saved_qi = v["qi"].as_u64()? as usize;
        // (one that can't be read back is left out, and what was playing kept in its place: those
        // before it no longer shift it onto another song, or past the end)
        let mut qi = saved_qi;
        let mut items = Vec::new();
        for (i, s) in v["queue"].as_array()?.iter().enumerate() {
            match Track::from_snapshot(s) {
                Some(t) => items.push(QItem { t, auto: s["autoplay"].as_bool().unwrap_or(false), by: s["requestedBy"].as_str().unwrap_or("").to_string(), queued: s["queuedByYou"].as_bool().unwrap_or(false) }),
                None if i < saved_qi => qi -= 1,
                None if i == saved_qi => return None,
                None => {}
            }
        }
        if qi >= items.len() {
            return None;
        }
        Some((Queue { items, qi: Some(qi), name: v["listName"].as_str().unwrap_or("").to_string() }, v["posMs"].as_u64().unwrap_or(0)))
    }
}

fn session_file() -> Option<std::path::PathBuf> {
    let d = omnipulse_core::data_dir().ok()?.join("state");
    std::fs::create_dir_all(&d).ok()?;
    Some(d.join("native-session.json"))
}

// (the session as last written, and the latest waiting to be: written at most every SESSION_EVERY, as it's
// asked for often (each track, each change to the queue, while playing) and it's the whole queue each time)
static SESSION_WRITTEN: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
static SESSION_WAITING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static SESSION_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
const SESSION_EVERY: std::time::Duration = std::time::Duration::from_secs(15);

fn session_write(text: &str) {
    if let Some(p) = session_file() {
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }
    *SESSION_WRITTEN.lock().unwrap() = text.to_string();
    *SESSION_AT.lock().unwrap() = Some(std::time::Instant::now());
}

/// The session kept: unchanged, nothing written; changed, written now if it's been a while, else once the
/// while is up (the latest by then: several changes, one write)
pub fn save_session(v: &Value) {
    let text = v.to_string();
    if *SESSION_WRITTEN.lock().unwrap() == text { *SESSION_WAITING.lock().unwrap() = None; return; }
    let due = SESSION_AT.lock().unwrap().is_none_or(|at| at.elapsed() >= SESSION_EVERY);
    if due { *SESSION_WAITING.lock().unwrap() = None; return session_write(&text); }
    // (one waits already: it'll take this one instead, when it's written)
    let was = SESSION_WAITING.lock().unwrap().replace(text);
    if was.is_some() { return; }
    let wait = SESSION_EVERY.saturating_sub(SESSION_AT.lock().unwrap().map(|at| at.elapsed()).unwrap_or_default());
    std::thread::spawn(move || {
        std::thread::sleep(wait);
        if let Some(t) = SESSION_WAITING.lock().unwrap().take() { session_write(&t); }
    });
}

/// Anything still waiting, written now (the app ending)
pub fn flush_session() {
    let waiting = SESSION_WAITING.lock().unwrap().take();
    if let Some(t) = waiting { session_write(&t); }
}

/// The session written at once (the app closing, restarting, going to the tray): nothing left waiting
pub fn save_session_now(v: &Value) {
    *SESSION_WAITING.lock().unwrap() = None;
    let text = v.to_string();
    if *SESSION_WRITTEN.lock().unwrap() != text { session_write(&text); }
}

pub fn load_session() -> Option<(Queue, u64)> {
    let text = std::fs::read_to_string(session_file()?).ok()?;
    Queue::from_session(&serde_json::from_str(&text).ok()?)
}

// ---------- shuffling ----------
pub fn shuffle_in_place<T>(v: &mut [T]) {
    // a small xorshift, seeded by the clock: no dependency for something this simple
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1;
    for i in (1..v.len()).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
}

/// Tracks never heard come first, then the rest from longest ago to most recent, in four groups
/// shuffled within themselves, so a song just heard goes to the back
pub fn fair_shuffle(list: Vec<Track>, last_played: &HashMap<String, u64>) -> Vec<Track> {
    let (mut never, mut heard): (Vec<Track>, Vec<Track>) = list.into_iter().partition(|t| !last_played.contains_key(&t.key));
    heard.sort_by_key(|t| last_played.get(&t.key).copied().unwrap_or(0));
    shuffle_in_place(&mut never);
    let size = heard.len().div_ceil(4).max(1);
    for g in heard.chunks_mut(size) {
        shuffle_in_place(g);
    }
    never.extend(heard);
    never
}

/// Every track kept, the platforms taking turns as far as they can (SoundCloud, Spotify, YouTube,
/// SoundCloud...), each spread evenly through the list by its share of it (one with half the tracks,
/// every other one): each next from the platform furthest behind its share that isn't the one just
/// played (each one's own order kept); once only one has any left, the rest of it
pub fn spread_platforms(list: Vec<Track>) -> Vec<Track> {
    let mut by: Vec<(&'static str, std::collections::VecDeque<Track>, f64, f64)> = Vec::new();
    for t in list {
        let p = t.plat();
        match by.iter_mut().find(|x| x.0 == p) { Some(x) => x.1.push_back(t), None => by.push((p, std::collections::VecDeque::from([t]), 0.0, 0.0)) }
    }
    let n: usize = by.iter().map(|x| x.1.len()).sum();
    for x in by.iter_mut() { x.2 = x.1.len() as f64 / n.max(1) as f64; }
    let mut out = Vec::with_capacity(n);
    let mut last = "";
    while out.len() < n {
        let step = (out.len() + 1) as f64;
        let others = by.iter().any(|x| x.0 != last && !x.1.is_empty());
        // (how far behind its share it is; ties: the first in the list's own order)
        let pick = (0..by.len()).filter(|&i| !by[i].1.is_empty() && (by[i].0 != last || !others))
            .max_by(|&a, &b| (by[a].2 * step - by[a].3).total_cmp(&(by[b].2 * step - by[b].3)).then(b.cmp(&a)));
        let Some(i) = pick else { break };
        out.push(by[i].1.pop_front().unwrap());
        by[i].3 += 1.0;
        last = by[i].0;
    }
    out
}

/// As spread_platforms, a group at a time (the list in its groups' order already): each group's
/// platforms take turns, and a group starts only when the one before it is used up
pub fn spread_platforms_in_groups(list: Vec<Track>, group: impl Fn(&Track) -> u8) -> Vec<Track> {
    let mut out = Vec::with_capacity(list.len());
    let mut run: Vec<Track> = Vec::new();
    let mut at = None;
    for t in list {
        let g = group(&t);
        if at.is_some_and(|a| a != g) { out.extend(spread_platforms(std::mem::take(&mut run))); }
        at = Some(g);
        run.push(t);
    }
    out.extend(spread_platforms(run));
    out
}

/// A list's Refresh (Rediscover's): what was at the top (`top` of them) joins those moved on from, and
/// those go to the back, the rest in their order; all of them moved on from, it starts over. Opened
/// afresh (`refreshed` false), nothing is moved on from. `seen`: those moved on from, and the top now.
pub fn move_on(list: Vec<Track>, seen: &mut (std::collections::HashSet<String>, Vec<String>), refreshed: bool, top: usize) -> Vec<Track> {
    if refreshed { let was = std::mem::take(&mut seen.1); seen.0.extend(was); } else { seen.0.clear(); seen.1.clear(); }
    if list.iter().all(|t| seen.0.contains(&t.key)) { seen.0.clear(); }
    let (old, new): (Vec<Track>, Vec<Track>) = list.into_iter().partition(|t| seen.0.contains(&t.key));
    let out: Vec<Track> = new.into_iter().chain(old).collect();
    seen.1 = out.iter().take(top).map(|t| t.key.clone()).collect();
    out
}

/// No tune twice close together (its remixes and other versions count as it): each next is the first in the
/// list's order whose tune hasn't come up in the last `gap`; tunes heard lately (`recent`) go after the rest.
/// When nothing else is left, a tune comes up again sooner.
pub fn space_tunes(list: Vec<Track>, gap: usize, tune: impl Fn(&Track) -> String, recent: &HashSet<String>) -> Vec<Track> {
    let (late, now): (Vec<(String, Track)>, Vec<(String, Track)>) = list.into_iter().map(|t| (tune(&t), t)).partition(|(k, _)| !k.is_empty() && recent.contains(k));
    let mut out = Vec::with_capacity(late.len() + now.len());
    let mut at: HashMap<String, usize> = HashMap::new();
    for part in [now, late] {
        let mut rest: std::collections::VecDeque<(String, Track)> = part.into();
        while !rest.is_empty() {
            let n = out.len();
            let ok = |k: &String| k.is_empty() || at.get(k).map_or(true, |&p| n - p > gap);
            let i = rest.iter().position(|(k, _)| ok(k)).unwrap_or(0);
            let (k, t) = rest.remove(i).unwrap();
            if !k.is_empty() { at.insert(k, n); }
            out.push(t);
        }
    }
    out
}

/// Shuffling your Library or a playlist (as the web app's spaceRecent): what you've heard within the
/// time frame comes up by how much of the list it is: 10% of it, once every 10 songs; 50%, once every
/// 2. The rest play in between, in the order given.
pub fn space_recent(list: Vec<Track>, last_played: &HashMap<String, u64>, window_ms: u64, now_ms: u64) -> Vec<Track> {
    let len = list.len();
    let (mut recent, mut fresh): (std::collections::VecDeque<Track>, std::collections::VecDeque<Track>) =
        list.into_iter().partition(|t| last_played.get(&t.key).is_some_and(|&ts| now_ms.saturating_sub(ts) < window_ms));
    if recent.is_empty() || fresh.is_empty() {
        return recent.into_iter().chain(fresh).collect();
    }
    let every = ((len as f64 / recent.len() as f64).round() as usize).max(1);
    let mut out = Vec::with_capacity(len);
    let mut k = 1;
    while !recent.is_empty() || !fresh.is_empty() {
        let take_recent = (k % every == 0 && !recent.is_empty()) || fresh.is_empty();
        out.extend(if take_recent { recent.pop_front() } else { fresh.pop_front() });
        k += 1;
    }
    out
}

// ---------- autoplay ----------
pub const AUTOPLAY_BATCH: usize = 10;

/// Takes turns between the platforms' lists (each list's own order kept), starting with one other
/// than `last_plat`. A platform isn't used twice in a row unless it's the only one with anything to
/// add; at most two per artist; nothing already `taken` (a key, or "tune:" and a tune_key: no other version of
/// that tune either), one version of a tune at most; only what `ok` allows.
pub fn take_turns(mut lists: Vec<(&'static str, Vec<Track>)>, last_plat: &str, taken: &HashSet<String>, ok: impl Fn(&Track) -> bool) -> Vec<Track> {
    lists.retain(|(_, l)| !l.is_empty());
    let several = lists.len() > 1;
    if several && lists[0].0 == last_plat {
        let first = lists.remove(0);
        lists.push(first);
    }
    let mut taken = taken.clone();
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    let mut lists: Vec<(&str, std::collections::VecDeque<Track>)> = lists.into_iter().map(|(p, l)| (p, l.into())).collect();
    let mut out = Vec::new();
    while out.len() < AUTOPLAY_BATCH && !lists.is_empty() {
        let mut k = 0;
        while k < lists.len() && out.len() < AUTOPLAY_BATCH {
            let pick = loop {
                match lists[k].1.pop_front() {
                    None => break None,
                    Some(t) => {
                        let a = t.artist.to_lowercase();
                        // (nor a version of a tune that's in it, or just was: "tune:" and its tune_key)
                        let tune = crate::track::tune_key(&t);
                        if !taken.contains(&t.key) && (tune.is_empty() || !taken.contains(&format!("tune:{tune}"))) && per_artist.get(&a).copied().unwrap_or(0) < 2 && ok(&t) {
                            break Some(t);
                        }
                    }
                }
            };
            match pick {
                None => {
                    lists.remove(k);
                    // one platform left: it would play twice in a row
                    if several && lists.len() == 1 {
                        return out;
                    }
                }
                Some(t) => {
                    taken.insert(t.key.clone());
                    let tune = crate::track::tune_key(&t);
                    if !tune.is_empty() { taken.insert(format!("tune:{tune}")); }
                    *per_artist.entry(t.artist.to_lowercase()).or_insert(0) += 1;
                    out.push(t);
                    k += 1;
                }
            }
        }
        // once only one platform has tracks left, stop rather than play it twice in a row
        if several && lists.len() == 1 {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::Src;

    #[test]
    fn platforms_spread_every_track_kept() {
        let t = |k: &str, p: &str| { let src = match p { "sp" => Src::Spotify(format!("spotify:track:{k}")), "yt" => Src::YouTube(k.into()), _ => Src::SoundCloud(k.len() as u64) }; Track { key: k.into(), src, ..Default::default() } };
        let list = vec![t("s1", "sc"), t("s2", "sc"), t("s3", "sc"), t("s4", "sc"), t("p1", "sp"), t("p2", "sp"), t("y1", "yt"), t("y2", "yt")];
        let out: Vec<String> = spread_platforms(list).into_iter().map(|x| x.key).collect();
        assert_eq!(out.len(), 8);
        assert_eq!(out[..3], ["s1", "p1", "y1"]);
        // (never the same twice running while another's left)
        let plat = |k: &str| k.chars().next().unwrap();
        assert!(out.windows(2).all(|w| plat(&w[0]) != plat(&w[1])), "{out:?}");
        // (each one's own order kept)
        let scs: Vec<&String> = out.iter().filter(|k| k.starts_with('s')).collect();
        assert_eq!(scs, ["s1", "s2", "s3", "s4"]);
    }

    #[test]
    fn a_song_a_mix_has_lined_up_stays_next() {
        let t = |k: &str| Track { key: k.into(), title: k.into(), ..Default::default() };
        let mut q = Queue::default();
        q.set_list((0..5).map(|i| t(&format!("l{i}"))).collect(), 0);
        super::hold("l1");
        q.add_request(t("req"), "viewer");
        q.play_next(t("now"));
        q.add(t("mine"));
        let last = q.items.len() - 1;
        q.move_next(last);
        super::release();
        let keys: Vec<&str> = q.items.iter().map(|x| x.t.key.as_str()).collect();
        assert_eq!(&keys[..2], &["l0", "l1"], "{keys:?}");
        for k in ["req", "now", "mine", "l4"] { assert!(keys.iter().position(|x| *x == k).unwrap() > 1, "{keys:?}"); }
        // (released: next again, as before)
        q.play_next(t("after"));
        assert_eq!(q.items[1].t.key, "after");
    }

    #[test]
    fn a_request_goes_ahead_of_the_list() {
        let t = |k: &str| Track { key: k.into(), title: k.into(), ..Default::default() };
        let mut q = Queue::default();
        q.set_list((0..10).map(|i| t(&format!("l{i}"))).collect(), 0);
        q.add(t("mine"));
        assert_eq!(q.add_request(t("req1"), "viewer"), 2);
        assert_eq!(q.add_request(t("l7"), "other"), 3);
        let keys: Vec<&str> = q.items.iter().map(|x| x.t.key.as_str()).collect();
        assert_eq!(&keys[..5], &["l0", "mine", "req1", "l7", "l1"]);
        assert_eq!(keys.iter().filter(|k| **k == "l7").count(), 1);
        // (and what you queue after goes after the requests)
        q.add(t("mine2"));
        assert_eq!(q.items[4].t.key, "mine2");
    }

    #[test]
    fn a_shuffle_leaves_what_you_queued_ahead_of_the_list() {
        let t = |k: &str| Track { key: k.into(), title: k.into(), ..Default::default() };
        let mut q = Queue::default();
        q.set_list((0..20).map(|i| t(&format!("l{i}"))).collect(), 0);
        q.add(t("mine1"));
        q.add(t("mine2"));
        q.shuffle_rest(&HashMap::new(), None);
        let keys: Vec<&str> = q.items.iter().map(|x| x.t.key.as_str()).collect();
        assert_eq!(&keys[..3], &["l0", "mine1", "mine2"]);
        assert!(q.items[1].queued && q.items[2].queued && !q.items[3].queued);
        assert_eq!(keys.len(), 22);
    }

    #[test]
    fn queuing_a_song_takes_it_out_of_the_list() {
        let mut q = Queue::default();
        q.set_list(vec![t("a", "x", true), t("b", "x", true), t("c", "x", true), t("d", "x", true)], 0);
        q.add(t("c", "x", true));
        let keys: Vec<&str> = q.items.iter().map(|i| i.t.key.as_str()).collect();
        assert_eq!(keys, ["a", "c", "b", "d"]);
        q.play_next(t("d", "x", true));
        let keys: Vec<&str> = q.items.iter().map(|i| i.t.key.as_str()).collect();
        assert_eq!(keys, ["a", "d", "c", "b"]);
    }

    #[test]
    fn rediscover_keeps_every_track_when_one_platform_has_few() {
        // (a long list from one platform, two from another: all of them kept, the two taking turns early on)
        let mut list: Vec<Track> = (0..10).map(|k| t(&format!("a{k}"), "x", true)).collect();
        list.extend([t("b1", "y", false), t("b2", "y", false)]);
        let out = spread_platforms(list);
        assert_eq!(out.len(), 12);
        assert_eq!(out.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["a0", "b1", "a1", "b2", "a2", "a3", "a4", "a5", "a6", "a7", "a8", "a9"]);
    }

    #[test]
    fn rediscover_plays_never_heard_songs_before_heard_ones() {
        // (SoundCloud: one never heard, two heard; YouTube: three never heard. All four never heard first)
        let list = vec![t("a0", "x", true), t("b0", "y", false), t("b1", "y", false), t("b2", "y", false), t("a1", "x", true), t("a2", "x", true)];
        let out = spread_platforms_in_groups(list, |x| if x.key == "a1" || x.key == "a2" { 1 } else { 0 });
        assert_eq!(out.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["b0", "a0", "b1", "b2", "a1", "a2"]);
    }

    #[test]
    fn remixes_of_one_tune_are_spaced_out() {
        let mk = |key: &str, title: &str, artist: &str| { let mut x = t(key, artist, true); x.title = title.into(); x };
        let k = |x: &Track| crate::track::tune_key(x);
        // (versions of one tune, whoever put them up, share its key; another tune doesn't)
        let a = k(&mk("1", "Pendulum - The Island (Dirtyphonics Remix)", "Dirtyphonics"));
        assert_eq!(a, "the island");
        assert_eq!(k(&mk("2", "The Island (Wilkinson Remix)", "Pendulum")), a);
        assert_eq!(k(&mk("3", "The Island - Pt. 1 [VIP]", "Pendulum")), "pt 1");
        assert_eq!(k(&mk("4", "The Island Feat. Someone", "Pendulum")), a);
        assert_eq!(k(&mk("5", "Pendulum - The Island Dirtyphonics Remix", "x")), a);
        assert_ne!(k(&mk("6", "Intro", "A")), k(&mk("7", "Intro", "B")));
        // (seven of them in a row: each at least `gap` apart while there's other music to put between)
        let mut list: Vec<Track> = (0..7).map(|i| mk(&format!("r{i}"), &format!("The Island (Remix {i})"), "x")).collect();
        list.extend((0..30).map(|i| mk(&format!("o{i}"), &format!("Other Song {i}"), "y")));
        let out = space_tunes(list, 5, k, &HashSet::new());
        assert_eq!(out.len(), 37);
        let at: Vec<usize> = out.iter().enumerate().filter(|(_, x)| x.key.starts_with('r')).map(|(i, _)| i).collect();
        assert!(at.windows(2).all(|w| w[1] - w[0] > 5), "{at:?}");
        assert_eq!(out[0].key, "r0");
        // (one heard lately: after the rest)
        let list = vec![mk("a", "The Island (A Remix)", "x"), mk("b", "Other", "y"), mk("c", "Another Song", "y")];
        let out = space_tunes(list, 5, k, &HashSet::from(["the island".to_string()]));
        assert_eq!(out.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["b", "c", "a"]);
    }

    #[test]
    fn autoplay_takes_one_version_of_a_tune() {
        let mk = |key: &str, title: &str, artist: &str| { let mut x = t(key, artist, true); x.title = title.into(); x };
        let sc = vec![mk("a", "The Island (A Remix)", "A"), mk("b", "The Island (B Remix)", "B"), mk("c", "Watercolour", "P")];
        let out = take_turns(vec![("soundcloud", sc.clone())], "", &HashSet::new(), |_| true);
        assert_eq!(out.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        // (one in the queue already, or heard just now: none of its versions)
        let out = take_turns(vec![("soundcloud", sc)], "", &HashSet::from(["tune:the island".to_string()]), |_| true);
        assert_eq!(out.iter().map(|x| x.key.as_str()).collect::<Vec<_>>(), ["c"]);
    }

    #[test]
    fn refresh_offers_songs_not_offered_yet() {
        let list = || (0..5).map(|k| t(&format!("s{k}"), "x", true)).collect::<Vec<_>>();
        let keys = |v: &[Track]| v.iter().map(|x| x.key.clone()).collect::<Vec<_>>();
        let mut seen = Default::default();
        assert_eq!(keys(&move_on(list(), &mut seen, false, 2)), ["s0", "s1", "s2", "s3", "s4"]);
        // (Refresh: the top two go to the back)
        assert_eq!(keys(&move_on(list(), &mut seen, true, 2)), ["s2", "s3", "s4", "s0", "s1"]);
        assert_eq!(keys(&move_on(list(), &mut seen, true, 2))[..1], ["s4"]);
        // (all offered: it starts over)
        assert_eq!(keys(&move_on(list(), &mut seen, true, 2))[..2], ["s0", "s1"]);
        // (opened afresh: nothing moved on from)
        move_on(list(), &mut seen, true, 2);
        assert_eq!(keys(&move_on(list(), &mut seen, false, 2))[..2], ["s0", "s1"]);
    }

    fn t(key: &str, artist: &str, sc: bool) -> Track {
        Track { src: if sc { Src::SoundCloud(1) } else { Src::YouTube(key.into()) }, key: key.into(), title: key.into(), artist: artist.into(), album: String::new(), ms: 200_000, art: String::new(), genre: String::new(), link: String::new(), go_plus: false, ..Default::default() }
    }

    #[test]
    fn a_long_queue_comes_back_where_it_was() {
        // 1,500 tracks, playing the 1,201st: it's kept (it was cut off before, past the first 1,000)
        let mut q = Queue::default();
        q.items = (0..1500).map(|i| QItem::mine(t(&format!("{}", 1000 + i), "x", true))).collect();
        q.qi = Some(1200);
        let (back, _) = Queue::from_session(&q.to_session(5000)).expect("restored");
        assert_eq!(back.current().map(|t| t.key.as_str()), Some("2200"));
        assert_eq!(back.items.len(), 400);
    }

    #[test]
    fn your_tracks_go_before_autoplay() {
        let mut q = Queue::default();
        q.set_list(vec![t("a", "x", true), t("b", "x", true)], 0);
        q.items.push(QItem::auto(t("auto1", "y", true)));
        // (as the web app's: after what's playing and what you've queued, ahead of the rest of the list)
        q.add(t("mine", "z", true));
        let keys: Vec<&str> = q.items.iter().map(|i| i.t.key.as_str()).collect();
        assert_eq!(keys, ["a", "mine", "b", "auto1"]);
        q.play_next(t("next", "z", true));
        assert_eq!(q.items[1].t.key, "next");
        q.add(t("mine2", "z", true));
        let keys: Vec<&str> = q.items.iter().map(|i| i.t.key.as_str()).collect();
        assert_eq!(keys, ["a", "next", "mine", "mine2", "b", "auto1"]);
        q.items.remove(3);
        let heads: Vec<String> = q.panel().into_iter().map(|p| p.2).collect();
        assert_eq!(heads, ["Now Playing", "Next in Queue", "", "Next From Your List", "Autoplay"]);
        q.drop_autoplay();
        assert!(q.items.iter().all(|i| !i.auto));
        q.remove(1);
        assert_eq!(q.items[1].t.key, "mine");
    }

    #[test]
    fn never_heard_comes_first_and_the_latest_last() {
        let lp: HashMap<String, u64> = [("old".to_string(), 1), ("new".to_string(), 100), ("mid".into(), 50), ("mid2".into(), 60)].into();
        let out = fair_shuffle(vec![t("new", "a", true), t("never", "a", true), t("old", "a", true), t("mid", "a", true), t("mid2", "a", true)], &lp);
        assert_eq!(out[0].key, "never");
        assert_eq!(out.last().unwrap().key, "new");
    }

    #[test]
    fn autoplay_takes_turns_and_limits_artists() {
        let sc = vec![t("s1", "a", true), t("s2", "a", true), t("s3", "a", true), t("s4", "b", true)];
        let yt = vec![t("y1", "c", false), t("y2", "d", false)];
        let out = take_turns(vec![("soundcloud", sc), ("youtube", yt)], "soundcloud", &HashSet::new(), |_| true);
        let keys: Vec<&str> = out.iter().map(|x| x.key.as_str()).collect();
        // youtube first (the last track was SoundCloud), turns after, and only one platform left stops it
        assert_eq!(keys, ["y1", "s1", "y2", "s2"]);
        let taken: HashSet<String> = ["s1".to_string()].into();
        let out = take_turns(vec![("soundcloud", vec![t("s1", "a", true), t("s2", "a", true), t("s3", "a", true)])], "", &taken, |_| true);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn the_session_comes_back() {
        let mut q = Queue::default();
        q.set_list(vec![t("1", "a", true), t("2", "b", true)], 0);
        q.items[1].auto = true;
        q.qi = Some(1);
        let v = q.to_session(42_000);
        let (back, pos) = Queue::from_session(&v).unwrap();
        assert_eq!((back.qi, pos, back.items.len(), back.items[1].auto), (Some(1), 42_000, 2, true));
    }

    #[test]
    fn recent_plays_are_spaced_by_their_share() {
        let now = 100 * 86_400_000u64;
        let list: Vec<Track> = (0..100).map(|i| t(&format!("k{i}"), "A", true)).collect();
        for (share, every) in [(10, 10), (50, 2)] {
            let lp: HashMap<String, u64> = (0..share).map(|i| (format!("k{i}"), now - 1000)).collect();
            let out = space_recent(list.clone(), &lp, 7 * 86_400_000, now);
            let at: Vec<usize> = out.iter().enumerate().filter(|(_, x)| lp.contains_key(&x.key)).map(|(k, _)| k + 1).collect();
            assert_eq!(out.len(), 100);
            assert!(at.iter().take(5).enumerate().all(|(n, &p)| p == (n + 1) * every), "{share}%: {at:?}");
        }
    }

}
