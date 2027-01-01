// Play From (Settings > Plugins): the sources in your order. A song about to play is looked for in the
// sources above its own, and the first that has it plays it instead: your own files, or a plugin with the
// song in better quality, over a stream of it. The song stays as it is in your Library and the queue (its
// title, art and likes); only what's heard comes from elsewhere. Found once per song while the app runs.
//
// The order (prefs.playFrom: ids) lists the app's own sources, "local", "soundcloud", "spotify" and "youtube", and
// each plugin that plays ("plug:<id>"). Sources missing from it come after, built-ins first. One switched
// off (prefs.playFromOff) keeps its place but is never played from: its own songs come from any source
// that's on, in the order. By default nothing changes: a song plays from where it is.

use crate::track::{Src, Track};
use crate::versions;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;

pub const BUILT_IN: [(&str, &str); 5] = [("local", "Your Files"), ("soundcloud", "SoundCloud"), ("spotify", "Spotify"), ("youtube", "YouTube Music"), ("audius", "Audius")];
/// a match good enough to play instead (versions::score: words, the artist, the length, version tags)
const GOOD: f32 = 0.5;

/// What's been decided (by the song's key): the one that plays for it, or None for "itself"
static AS: Mutex<Option<HashMap<String, Option<Track>>>> = Mutex::new(None);

/// Every source that can play, in your order: (id, name)
pub fn sources(prefs: &Value) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = BUILT_IN.iter().filter(|(id, _)| match *id { "youtube" => omnipulse_core::youtube::available(), "spotify" => omnipulse_core::spotify_engine::available(), _ => true }).map(|(id, n)| (id.to_string(), n.to_string())).collect();
    for p in crate::plugrun::players() {
        all.push((format!("plug:{}", p.id), p.name.clone()));
    }
    let order = order(prefs, &all);
    order.into_iter().filter_map(|id| all.iter().find(|(i, _)| *i == id).cloned()).collect()
}

/// The sources switched off (prefs.playFromOff): never played from; their own songs come from a source
/// that's on and has them (and, for now, from their own when none does, so they still play)
pub fn off(prefs: &Value) -> Vec<String> {
    prefs["playFromOff"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

/// The Play From page's switches: "on:<id>", on unless switched off
pub fn list_values(prefs: &Value) -> serde_json::Map<String, Value> {
    let off = off(prefs);
    let mut m: serde_json::Map<String, Value> = sources(prefs).into_iter().map(|(id, _)| (format!("on:{id}"), Value::Bool(!off.contains(&id)))).collect();
    m.insert("playFromOwn".into(), Value::Bool(own_first(prefs)));
    m
}

/// The page saved: the ids switched off, to keep as prefs.playFromOff
pub fn list_save(prefs: &Value, vals: &serde_json::Map<String, Value>) -> Value {
    let ids: Vec<Value> = sources(prefs).into_iter().filter(|(id, _)| vals.get(&format!("on:{id}")).and_then(|v| v.as_bool()) == Some(false)).map(|(id, _)| Value::String(id)).collect();
    forget_all();
    Value::Array(ids)
}

/// The ids in order: yours first (those still here), then the rest as `all` has them
fn order(prefs: &Value, all: &[(String, String)]) -> Vec<String> {
    let mut out: Vec<String> = prefs["playFrom"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).filter(|id| all.iter().any(|(i, _)| i == id)).collect();
    for (id, _) in all {
        if !out.contains(id) { out.push(id.clone()); }
    }
    out
}

/// One moved up a place: the new order to keep (every source listed, so it stays as you see it)
pub fn moved_up(prefs: &Value, id: &str) -> Vec<String> {
    let mut ids: Vec<String> = sources(prefs).into_iter().map(|(i, _)| i).collect();
    if let Some(i) = ids.iter().position(|x| x == id).filter(|i| *i > 0) {
        ids.swap(i, i - 1);
    }
    forget_all();
    ids
}

/// Where a song plays from of itself: its own source, or YouTube Music for one that plays as its
/// YouTube Music version (the catalogues', and Spotify's where Spotify can't play here)
pub fn source_of(t: &Track) -> String {
    match &t.src {
        Src::Local(_) => "local".into(),
        Src::SoundCloud(_) if !t.go_plus => "soundcloud".into(),
        Src::Plugin(id, _) => format!("plug:{id}"),
        Src::Spotify(_) if crate::sp_plays_here() => "spotify".into(),
        _ => "youtube".into(),
    }
}

/// The one that plays for this song, once decided (itself: the song as it is)
pub fn as_played(t: &Track) -> Track {
    AS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&t.key).cloned().flatten()).unwrap_or_else(|| t.clone())
}

pub fn played_as(key: &str) -> Option<Track> {
    AS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(key).cloned().flatten())
}

pub fn forget_all() {
    *AS.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn decided(key: &str) -> Option<Option<Track>> {
    AS.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(key).cloned())
}

fn decide(key: &str, what: Option<Track>) {
    AS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(key.to_string(), what);
}

/// A candidate as the matcher reads one
fn as_yt(c: &Track) -> omnipulse_core::youtube::YtTrack {
    omnipulse_core::youtube::YtTrack { id: c.key.clone(), title: c.title.clone(), artists: c.artist.clone(), album: c.album.clone(), duration_ms: c.ms, ..Default::default() }
}

/// The best of these for the song, if one's close enough: the same version, by them (a remix of it
/// isn't it, however well the rest matches). A Go+ track's length isn't judged: SoundCloud's figure for one
/// is its preview's, or an edit's, not the song's
pub fn best(t: &Track, found: Vec<Track>) -> Option<Track> {
    let want = if t.go_plus { Track { ms: 0, ..t.clone() } } else { t.clone() };
    let t = &want;
    let mut ranked: Vec<(f32, Track)> = found.into_iter().filter(|c| c.key != t.key).map(|c| (versions::score(t, &as_yt(&c)), c)).collect();
    ranked.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    // (or a remix titled exactly as the song is, whoever's credited: the remixer's name in the title is the
    // identification, when its length agrees)
    let titled = |c: &Track| { let y = as_yt(c); versions::same_titled_version(t, &y) && versions::same_version(t, &y) && versions::length_ok(t, &y) };
    // (its length agrees too: "Joris Voorn x Tom Walker - Burn" (3:05) isn't Tom Walker's "Burn" (2:23))
    ranked.into_iter().find(|(s, c)| (*s >= GOOD && versions::artist_hit(t, &as_yt(c)) && versions::same_version(t, &as_yt(c)) && versions::length_ok(t, &as_yt(c))) || titled(c)).map(|(_, c)| c)
}

/// The names credited on a song, one by one ("Joris Voorn x Tom Walker", "A feat. B", "A, B & C")
fn names(artist: &str) -> Vec<String> {
    let mut a = format!(" {} ", artist.to_lowercase());
    for sep in [" x ", " feat. ", " feat ", " ft. ", " ft ", " featuring ", " vs. ", " vs ", " with ", " and ", ",", "&", "+", ";", "/"] { a = a.replace(sep, "|"); }
    a.split('|').map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect()
}

/// What plays for a song is that record: by the same artists (nobody new credited), the same version, and
/// as long, give or take. One that isn't is shown as what it is
pub fn same_record(t: &Track, c: &Track) -> bool {
    let y = as_yt(c);
    let theirs = names(&t.artist);
    let nobody_new = names(&c.artist).iter().all(|n| theirs.iter().any(|m| versions::name_fits(n, m) || versions::name_fits(m, n)));
    nobody_new && versions::same_version(t, &y) && (t.go_plus || versions::length_ok(t, &y))
}

/// The song as it's shown: itself, or, when another record plays for it, that record's title and artist
/// (the song's own key, so its likes and marks stay its own)
pub fn shown(t: &Track) -> Track {
    match played_as(&t.key) {
        Some(c) if !same_record(t, &c) => Track { title: c.title.clone(), artist: c.artist.clone(), album: c.album.clone(), uploader: c.uploader.clone(), ..t.clone() },
        _ => t.clone(),
    }
}

/// Where You Liked It (prefs.playFromOwn, on unless switched off): a song plays from its own source when
/// it can; the order only steps in for one that plays from elsewhere anyway (`elsewhere`: a Go+ preview,
/// a Spotify song without Premium...)
pub fn own_first(prefs: &Value) -> bool {
    prefs["playFromOwn"].as_bool().unwrap_or(true)
}

/// The song looked for in the sources above its own (`locals`: your files, for "local"); the first that
/// has it is kept for the song and given back. Itself: None. Decided once. `elsewhere`: it can't play in
/// full from its own source here, so another's looked for even with Where You Liked It on.
pub async fn find(t: &Track, prefs: &Value, locals: &[Track], elsewhere: bool) -> Option<Track> {
    if let Some(d) = decided(&t.key) { return d; }
    // (one lookup of a song at a time: getting it ready and playing it can ask at once; the other waits, then
    // takes what was decided)
    let turn = FINDING.lock().unwrap_or_else(|e| e.into_inner()).entry(t.key.clone()).or_default().clone();
    let r = { let _turn = turn.lock().await; find_now(t, prefs, locals, elsewhere).await };
    let mut g = FINDING.lock().unwrap_or_else(|e| e.into_inner());
    if std::sync::Arc::strong_count(&turn) <= 2 { g.remove(&t.key); }
    r
}

/// Songs being looked for, each with its turn
static FINDING: std::sync::LazyLock<Mutex<HashMap<String, std::sync::Arc<tokio::sync::Mutex<()>>>>> = std::sync::LazyLock::new(Default::default);

async fn find_now(t: &Track, prefs: &Value, locals: &[Track], elsewhere: bool) -> Option<Track> {
    if let Some(d) = decided(&t.key) { return d; }
    let own = source_of(t);
    let off = off(prefs);
    // (its own source switched off: never played from; the song from any source that's on, in your order)
    let own_off = off.contains(&own);
    if own_first(prefs) && !elsewhere && !own_off {
        decide(&t.key, None);
        return None;
    }
    let ids: Vec<String> = sources(prefs).into_iter().map(|(i, _)| i).take_while(|i| own_off || *i != own).filter(|i| !off.contains(i) && *i != own).collect();
    if ids.is_empty() || t.is_mix() {
        decide(&t.key, None);
        return None;
    }
    // (a stranger's re-upload isn't taken here: the song's own source, below these, plays it as it is, a
    // catalogue song's YouTube Music version (a "Car Music Mix" re-upload was played over the right one))
    let got = look_in(&ids, t, locals, &[], false).await;
    decide(&t.key, got.clone());
    got
}

/// What one source has for the song (the query: its artist and title, as guessed)
async fn search(id: &str, t: &Track, q: &str, locals: &[Track]) -> Vec<Track> {
    match id {
        "local" => locals.to_vec(),
        "soundcloud" if omnipulse_core::soundcloud::signed_in() => crate::sources::sc_search(q, 8).await,
        "soundcloud" => Vec::new(),
        "spotify" if crate::sp_plays_here() => crate::sources::sp_search(q).await,
        "spotify" => Vec::new(),
        "youtube" => match versions::find(t).await { Some(v) if v.exact => vec![Track::youtube(&v.yt)], _ => Vec::new() },
        // (Audius: free, no account; artists' own uploads, remixes above all)
        "audius" => omnipulse_core::audius::search(q).await.map(|l| l.iter().map(Track::audius).collect()).unwrap_or_default(),
        p => match p.strip_prefix("plug:").and_then(crate::plugrun::get) {
            Some(plug) => plug.call("search", vec![serde_json::json!(q)]).await.map(|v| v.as_array().cloned().unwrap_or_default().iter().take(30).filter_map(|x| Track::plugin(&plug.id, x)).collect()).unwrap_or_default(),
            None => Vec::new(),
        },
    }
}

/// What to ask a source for the song, in order: its artist and bare title; its title with its version
/// alone ("Gold Dust Fox Stevenson Remix": an uploader's name as the artist, "DJFreshUK", finds nothing);
/// then both in full
pub fn queries(t: &Track) -> Vec<String> {
    let (artist, title) = versions::guess_names(t);
    let full = versions::match_title(t);
    let mut out: Vec<String> = Vec::new();
    for q in [format!("{artist} {title}"), full.clone(), format!("{artist} {full}")] {
        let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
        if !q.is_empty() && !out.iter().any(|x| x.eq_ignore_ascii_case(&q)) { out.push(q); }
    }
    out
}

/// A stand-in worth taking at once: anything but a SoundCloud upload by someone other than the artist (a fan's
/// re-upload, "Boston - More Than A Feeling" from a stranger's account: taken only when no source has better)
pub fn strong(t: &Track, c: &Track) -> bool {
    let (ga, _) = versions::guess_names(t);
    let artist = if ga.is_empty() { t.artist.clone() } else { ga };
    // (a plugin's songs carry their artist: one credited to somebody else, with the real names only in its
    // title ("Flo Rida feat. Sia - Wild Ones" by a workout act), is a stand-in too. A remix titled exactly as
    // the song is stays firm, whoever's credited: the title is its identification)
    if matches!(c.src, Src::Plugin(..)) {
        let first = artist.split(',').next().unwrap_or("").trim().to_string();
        let y = as_yt(c);
        return versions::name_fits(&first, &c.artist) || (versions::same_titled_version(t, &y) && versions::same_version(t, &y));
    }
    if !matches!(c.src, Src::SoundCloud(_) | Src::Audius(_)) || c.credited { return true; }
    versions::name_fits(&artist, &c.uploader)
}

/// The song looked for in these sources, in order: the first with it (each asked up to three ways). A
/// stranger's re-upload on SoundCloud is noted and passed over; it plays only if nothing better turns up
/// `take_weak`: a re-upload's taken when nothing better is found, then one of another length (only when the song's own way has failed)
async fn look_in(ids: &[String], t: &Track, locals: &[Track], skip: &[String], take_weak: bool) -> Option<Track> {
    let qs = queries(t);
    let mut weak: Option<(String, Track)> = None;
    let mut loose: Option<(String, Track)> = None;
    for id in ids {
        for q in &qs {
            // (`skip`: ones tried already that wouldn't play)
            // (a source that sent another song for it is passed over for this song altogether: "<source>:*")
            if skip.iter().any(|k| k.strip_suffix(":*") == Some(id.as_str())) { break; }
            let found: Vec<Track> = search(id, t, q, locals).await.into_iter().filter(|c| !skip.contains(&c.key)).collect();
            let firm: Vec<Track> = found.iter().filter(|c| strong(t, c)).cloned().collect();
            // (as long as the song: an artist's other recording of it has the same title too, "Dragon Slayer" at 198 s
            // for the 214 s one. One further off is only for when nothing else turns up)
            let (near, far): (Vec<Track>, Vec<Track>) = firm.into_iter().partition(|c| t.go_plus || close_length(t, c));
            if loose.is_none() && take_weak { loose = best(t, far).map(|c| (id.clone(), c)); }
            if let Some(c) = best(t, near) {
                // (a cover the source sends the original's sound for: passed over, the next source asked)
                if let Some(o) = sound_of_another(&c, &found).await {
                    omnipulse_core::diag::note(&format!("Play From: {} - {} on {} sends the same sound as {} - {}: passed over", t.artist, t.title, id, o.artist, o.title));
                    break;
                }
                omnipulse_core::diag::note(&format!("Play From: {} - {} plays from {} ({}), asked \"{q}\"", t.artist, t.title, id, c.key));
                return Some(c);
            }
            // (a re-upload as long as the song, give or take: a shorter "mix" or edit of it isn't the song)
            if weak.is_none() && take_weak { if let Some(c) = best(t, found).filter(|c| t.go_plus || close_length(t, c)) { weak = Some((id.clone(), c)); } }
            // (your files and YouTube Music: one look is every look)
            if matches!(id.as_str(), "local" | "youtube") { break; }
        }
    }
    if let Some((id, c)) = weak {
        omnipulse_core::diag::note(&format!("Play From: {} - {} plays from {} ({}): a re-upload by {}, as no source had better", t.artist, t.title, id, c.key, c.uploader));
        return Some(c);
    }
    if let Some((id, c)) = loose {
        omnipulse_core::diag::note(&format!("Play From: {} - {} plays from {} ({}): {} s to its {} s, as no source had one as long", t.artist, t.title, id, c.key, c.ms / 1000, t.ms / 1000));
        return Some(c);
    }
    None
}

/// Another song in the same search with the same title, someone else's, as long to within 3 seconds (the
/// original of a cover, say): the words and length can't tell them apart, so for a plugin's songs their sound
/// is compared. Some sources send the original's sound for a cover (an addon played Justin Bieber's "Beauty
/// And A Beat" for Rain Paris's, the files byte for byte the same). That other song, if it's so
async fn sound_of_another(c: &Track, found: &[Track]) -> Option<Track> {
    let Src::Plugin(pid, _) = &c.src else { return None };
    let words = versions::match_words(&versions::match_title(c));
    let first = c.artist.split(',').next().unwrap_or("").trim().to_string();
    let twins: Vec<&Track> = found.iter().filter(|o| {
        o.key != c.key && matches!(&o.src, Src::Plugin(p, _) if p == pid)
            && versions::match_words(&versions::match_title(o)) == words
            && !versions::name_fits(&first, &o.artist)
            && (c.ms == 0 || o.ms == 0 || c.ms.abs_diff(o.ms) <= 3_000)
    }).take(2).collect();
    if twins.is_empty() { return None; }
    let mine = sound_sample(c).await?;
    for o in twins {
        if sound_sample(o).await.as_deref() == Some(mine.as_slice()) { return Some(o.clone()); }
    }
    None
}

/// A little of a plugin song's sound, from a way in (past any tags at its start): 64 KB from 512 KB, or
/// None if it can't be had
async fn sound_sample(t: &Track) -> Option<Vec<u8>> {
    let Src::Plugin(id, x) = &t.src else { return None };
    let (url, _) = crate::plugrun::stream_url(id, x).await.ok()?;
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(15)).build().ok()?;
    let res = client.get(&url).header("Range", "bytes=524288-589823").send().await.ok()?;
    if !res.status().is_success() { return None; }
    let b = res.bytes().await.ok()?;
    (b.len() >= 4096).then(|| b[..b.len().min(65536)].to_vec())
}

/// A stand-in's length against the song's: within 5 seconds, or 3% of a long one (164 s for 177 s isn't it)
fn close_length(t: &Track, c: &Track) -> bool {
    if t.ms == 0 || c.ms == 0 { return true; }
    let diff = (t.ms as i64 - c.ms as i64).unsigned_abs();
    diff <= 5_000.max(t.ms / 33)
}

/// The song's own way failed (a preview, YouTube paused, no version of it): every source that's on asked,
/// in your order, below its own too, before it's given up on. What's found is kept for the song. `failed`:
/// ones found before that wouldn't play (SoundCloud says an upload's playable and then gives only its
/// preview), passed over for the next. `own_tried`: the song's own way was tried and failed, so its own source
/// is left out; when only a stand-in failed (one Play From found above it), its own is asked too, in its
/// place in your order (a Spotify song's own is YouTube Music: left out, a SoundCloud stand-in that gave no
/// stream meant nothing else was asked, and "Juke Box Hero" didn't play though YouTube Music has it)
pub async fn find_anywhere(t: &Track, prefs: &Value, locals: &[Track], failed: &[String], own_tried: bool) -> Option<Track> {
    if t.is_mix() { return None; }
    let own = source_of(t);
    let off = off(prefs);
    let ids: Vec<String> = sources(prefs).into_iter().map(|(i, _)| i).filter(|i| (!own_tried || *i != own) && !off.contains(i)).collect();
    if ids.is_empty() { return None; }
    omnipulse_core::diag::note(&format!("Play From: {} - {} couldn't play its own way: every source that's on asked", t.artist, t.title));
    let got = look_in(&ids, t, locals, failed, true).await;
    if got.is_some() { decide(&t.key, got.clone()); }
    got
}

/// What was found for the song wouldn't play, and nothing else was: forgotten, so it's looked for afresh next time
pub fn undecide(key: &str) {
    AS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).remove(key);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_order_is_yours_then_the_rest_and_moves() {
        let all = vec![("local".to_string(), "Your Files".to_string()), ("soundcloud".into(), "SoundCloud".into()), ("youtube".into(), "YouTube Music".into())];
        assert_eq!(order(&json!({}), &all), vec!["local", "soundcloud", "youtube"]);
        assert_eq!(order(&json!({ "playFrom": ["youtube", "plug:gone", "local"] }), &all), vec!["youtube", "local", "soundcloud"]);
        // (YouTube Music only while it's set up: these tests run without it)
        let p = json!({ "playFrom": ["local", "audius", "soundcloud"] });
        assert_eq!(moved_up(&p, "soundcloud"), vec!["local", "soundcloud", "audius"]);
        assert_eq!(moved_up(&p, "local"), vec!["local", "audius", "soundcloud"]);
        assert!(sources(&json!({})).iter().all(|(id, _)| id != "youtube"));
        // (switched off: still listed, and saved as off from the page's switches)
        let p = json!({ "playFromOff": ["soundcloud"] });
        assert_eq!(off(&p), vec!["soundcloud"]);
        assert_eq!(list_values(&p).get("on:soundcloud"), Some(&json!(false)));
        assert_eq!(list_values(&p).get("on:local"), Some(&json!(true)));
        assert_eq!(list_values(&p).get("playFromOwn"), Some(&json!(true)));
        assert!(own_first(&p) && !own_first(&json!({ "playFromOwn": false })));
        let mut vals = list_values(&p);
        vals.insert("on:audius".into(), json!(false));
        vals.insert("on:soundcloud".into(), json!(true));
        assert_eq!(list_save(&p, &vals), json!(["audius"]));
        // (a source off: its own songs looked for in the others, with Where You Liked It on too)
        let yt = Track { key: "yt:1".into(), src: Src::YouTube("1".into()), title: "Strobe".into(), artist: "deadmau5".into(), ms: 636_000, ..Default::default() };
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        forget_all();
        assert!(rt.block_on(find(&yt, &json!({}), &[], false)).is_none());
        let strobe = Track { key: "l:1".into(), src: Src::Local("C:/m/strobe.flac".into()), title: "Strobe".into(), artist: "deadmau5".into(), ms: 636_000, ..Default::default() };
        forget_all();
        assert_eq!(rt.block_on(find(&yt, &json!({ "playFromOff": ["youtube"] }), &[strobe.clone()], false)).map(|c| c.key), Some("l:1".to_string()));
        forget_all();
        assert!(rt.block_on(find(&yt, &json!({ "playFromOff": ["youtube", "local", "soundcloud", "audius"] }), &[strobe], false)).is_none());
        forget_all();
    }

    /// A re-upload as a stand-in: only one as long as the song ("Body Talks", 177 s: a 164 s "Car Music Mix" isn't it)
    #[test]
    fn another_record_with_the_same_title_isnt_the_song() {
        let burn = Track { key: "sp:7x".into(), src: Src::Spotify("spotify:track:7x".into()), title: "Burn".into(), artist: "Tom Walker".into(), ms: 143_407, ..Default::default() };
        let joris = Track::soundcloud(&json!({ "id": 2031737780u64, "title": "Joris Voorn x Tom Walker - Burn", "user": { "username": "Joris Voorn" }, "duration": 184_638 })).unwrap();
        assert!(best(&burn, vec![joris.clone()]).is_none());
        assert!(!same_record(&burn, &joris));
        let own = Track::soundcloud(&json!({ "id": 5, "title": "Tom Walker - Burn", "user": { "username": "Tom Walker" }, "duration": 143_000 })).unwrap();
        assert!(same_record(&burn, &own));
        // (a song with a featured artist: the same names, however they're joined)
        let a = Track { key: "sp:1".into(), title: "Wild Ones".into(), artist: "Flo Rida, Sia".into(), ms: 232_000, ..Default::default() };
        let b = Track { key: "2".into(), title: "Wild Ones".into(), artist: "Flo Rida feat. Sia".into(), ms: 233_000, ..Default::default() };
        assert!(same_record(&a, &b));
    }

    #[test]
    fn a_stand_in_is_as_long_as_the_song() {
        let t = Track { key: "mb:1".into(), title: "Body Talks".into(), artist: "The Struts feat. Kesha".into(), ms: 177_000, ..Default::default() };
        let mix = Track { key: "514086462".into(), ms: 164_090, ..Default::default() };
        let same = Track { key: "2".into(), ms: 178_500, ..Default::default() };
        assert!(!close_length(&t, &mix));
        assert!(close_length(&t, &same));
    }

    /// The artist's other recording of the song, titled the same, isn't played for it while its own source can
    /// play it; it is when nothing else can
    #[test]
    fn another_recording_by_the_artist_is_the_last_resort() {
        let t = Track { key: "sp:4V".into(), src: Src::Spotify("spotify:track:4V".into()), title: "Dragon Slayer".into(), artist: "Ninja Sex Party".into(), album: "Level Up".into(), ms: 213_725, ..Default::default() };
        let older = Track { key: "l:old".into(), src: Src::Local("C:/m/old.flac".into()), title: "Dragon Slayer".into(), artist: "Ninja Sex Party".into(), ms: 197_930, ..Default::default() };
        let right = Track { key: "l:right".into(), src: Src::Local("C:/m/right.flac".into()), ms: 214_000, ..older.clone() };
        let ids = vec!["local".to_string()];
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let look = |l: Vec<Track>, last: bool| rt.block_on(look_in(&ids, &t, &l, &[], last)).map(|c| c.key);
        assert_eq!(look(vec![older.clone()], false), None);
        assert_eq!(look(vec![older.clone(), right.clone()], false), Some("l:right".to_string()));
        assert_eq!(look(vec![older.clone(), right], true), Some("l:right".to_string()));
        assert_eq!(look(vec![older], true), Some("l:old".to_string()));
    }

    #[test]
    fn the_best_is_the_same_song_close_enough() {
        let want = Track { key: "sp:1".into(), src: Src::Spotify("1".into()), title: "Strobe".into(), artist: "deadmau5".into(), ms: 636_000, ..Default::default() };
        let strobe = Track::plugin("p", &json!({ "id": "a", "title": "Strobe", "artist": "deadmau5", "album": "For Lack of a Better Name", "duration_ms": 635_000 })).unwrap();
        let edit = Track::plugin("p", &json!({ "id": "b", "title": "Strobe (Radio Edit)", "artist": "deadmau5", "duration_ms": 220_000 })).unwrap();
        let other = Track::plugin("p", &json!({ "id": "c", "title": "Ghosts n Stuff", "artist": "deadmau5", "duration_ms": 200_000 })).unwrap();
        assert_eq!(best(&want, vec![other.clone(), edit.clone(), strobe.clone()]).map(|c| c.key), Some("plug:p:a".to_string()));
        assert!(best(&want, vec![other, edit]).is_none());
        // (a remix on SoundCloud, titled "Artist - Song [X Remix]": the artist's name and the length match,
        // the version doesn't: not it)
        let starship = Track { key: "sp:2".into(), src: Src::Spotify("2".into()), title: "Nothing's Gonna Stop Us Now".into(), artist: "Starship".into(), ms: 270_000, ..Default::default() };
        let remix = Track::soundcloud(&json!({ "id": 534827904, "title": "Starship - Nothing's Gonna Stop Us Now [Cole Remix]", "user": { "username": "ColeOfficial" }, "duration": 268_000 })).unwrap();
        assert_eq!((remix.artist.as_str(), remix.title.as_str()), ("Starship", "Nothing's Gonna Stop Us Now [Cole Remix]"));
        assert!(best(&starship, vec![remix]).is_none());
        let original = Track::soundcloud(&json!({ "id": 1, "title": "Starship - Nothing's Gonna Stop Us Now", "user": { "username": "Starship" }, "duration": 270_000 })).unwrap();
        assert_eq!(best(&starship, vec![original]).map(|c| c.key), Some("1".to_string()));
        // (a Go+ track's length is its preview's or an edit's: not judged. 185 s against the song's 241 s)
        let goplus = Track { key: "9".into(), src: Src::SoundCloud(9), title: "Mountain Song".into(), artist: "Jane's Addiction".into(), ms: 185_129, go_plus: true, ..Default::default() };
        let full = Track::plugin("p", &json!({ "id": "m", "title": "Mountain Song", "artist": "Jane's Addiction", "album": "Nothing's Shocking", "duration_ms": 241_000 })).unwrap();
        assert_eq!(best(&goplus, vec![full]).map(|c| c.key), Some("plug:p:m".to_string()));
        // (a SoundCloud upload with the uploader as its artist: asked by title and version too, and the
        // uploader's name taken for the artist's when it's the same squashed together)
        let gold = Track { key: "7".into(), src: Src::SoundCloud(7), title: "Gold Dust (Fox Stevenson Remix)".into(), artist: "DJFreshUK".into(), ms: 233_000, ..Default::default() };
        assert_eq!(queries(&gold), vec!["DJFreshUK Gold Dust", "Gold Dust (Fox Stevenson Remix)", "DJFreshUK Gold Dust (Fox Stevenson Remix)"]);
        let fox = Track::plugin("p", &json!({ "id": "g", "title": "Gold Dust (Fox Stevenson Remix)", "artist": "DJ Fresh", "duration_ms": 233_000 })).unwrap();
        let shy = Track::plugin("p", &json!({ "id": "s", "title": "Gold Dust (SHY FX Re-Edit)", "artist": "DJ Fresh", "duration_ms": 183_000 })).unwrap();
        assert_eq!(best(&gold, vec![shy.clone(), fox]).map(|c| c.key), Some("plug:p:g".to_string()));
        // (the same remix title exactly, from someone else entirely: still it; the wrong remix never)
        let other = Track::plugin("p", &json!({ "id": "o", "title": "Gold Dust (Fox Stevenson Remix)", "artist": "Some Uploader", "duration_ms": 234_000 })).unwrap();
        assert_eq!(best(&gold, vec![shy, other.clone()]).map(|c| c.key), Some("plug:p:o".to_string()));
        // (a stranger's re-upload on SoundCloud: a weak stand-in; the artist's own upload, or one SoundCloud's
        // metadata credits to them, or any other source's copy: a firm one)
        let boston = Track { key: "sp:b".into(), src: Src::Spotify("b".into()), title: "More Than a Feeling".into(), artist: "Boston".into(), ms: 285_000, ..Default::default() };
        let reup = Track::soundcloud(&json!({ "id": 210867179, "title": "Boston - More Than A Feeling", "user": { "username": "Gembong Martin" }, "duration": 284_000 })).unwrap();
        let own = Track::soundcloud(&json!({ "id": 2, "title": "More Than A Feeling", "user": { "username": "BostonBand" }, "duration": 284_000 })).unwrap();
        let meta = Track::soundcloud(&json!({ "id": 3, "title": "Boston - More Than A Feeling", "user": { "username": "Classic Rock Vault" }, "metadata_artist": "Boston", "duration": 284_000 })).unwrap();
        assert!(!strong(&boston, &reup) && strong(&boston, &own) && strong(&boston, &meta));
        assert_eq!((meta.artist.as_str(), meta.credited), ("Boston", true));
        // (a sound-alike "remake" is never the song; a workout act's take, the real names only in its title, is a
        // stand-in; the artist's own is firm, credited to the first of them alone or not)
        let wild = Track { key: "sp:w".into(), src: Src::Spotify("w".into()), title: "Wild Ones".into(), artist: "Flo Rida, Sia".into(), ms: 232_946, ..Default::default() };
        let remake = Track::plugin("p", &json!({ "id": "r", "title": "Wild Ones (Flo Rida feat. Sia Remake)", "artist": "Wild Flo", "duration_ms": 233_000 })).unwrap();
        let gym = Track::plugin("p", &json!({ "id": "g", "title": "Flo Rida feat. Sia - Wild Ones", "artist": "DJ Top Gun", "duration_ms": 233_000 })).unwrap();
        let real = Track::plugin("p", &json!({ "id": "f", "title": "Wild Ones (feat. Sia)", "artist": "Flo Rida", "duration_ms": 233_000 })).unwrap();
        let kids = Track::plugin("p", &json!({ "id": "k", "title": "Wild Ones (Original By: Flo Rida Ft. Sia)", "artist": "Pop Kidz", "duration_ms": 232_000 })).unwrap();
        assert_eq!(best(&wild, vec![remake.clone()]).map(|c| c.key), None);
        assert_eq!(best(&wild, vec![kids]).map(|c| c.key), None);
        assert_eq!(best(&wild, vec![remake, gym.clone(), real.clone()]).map(|c| c.key), Some("plug:p:f".to_string()));
        assert!(strong(&wild, &real) && !strong(&wild, &gym));
        assert!(strong(&gold, &other));
        let dj = Track::soundcloud(&json!({ "id": 4, "title": "Gold Dust (Fox Stevenson Remix)", "user": { "username": "DJFreshUK" }, "duration": 233_000 })).unwrap();
        assert!(strong(&Track { artist: "DJ Fresh".into(), ..gold.clone() }, &dj));
        assert_eq!(source_of(&want), "youtube");
        assert_eq!(source_of(&strobe), "plug:p");
        // (decided once, and itself till then)
        assert_eq!(as_played(&want).key, "sp:1");
        decide(&want.key, Some(strobe.clone()));
        assert_eq!(as_played(&want).key, "plug:p:a");
        forget_all();
        assert_eq!(as_played(&want).key, "sp:1");
    }

    /// An Audius upload: "Artist - Title" taken apart, played from Audius, and a stranger's copy (uploaded by
    /// someone other than the artist) only a stand-in when nothing better's found, as on SoundCloud
    #[test]
    fn an_audius_upload_is_split_and_a_strangers_copy_is_weak() {
        use omnipulse_core::audius::AudiusTrack;
        let own = Track::audius(&AudiusTrack { id: "x1".into(), title: "Holding On".into(), artist: "Dabin".into(), duration_ms: 181_000, link: String::new(), art: String::new() });
        assert_eq!((own.key.as_str(), own.plat(), own.title.as_str(), own.artist.as_str()), ("au:x1", "audius", "Holding On", "Dabin"));
        let copy = Track::audius(&AudiusTrack { id: "x2".into(), title: "Dabin - Holding On".into(), artist: "somefan".into(), duration_ms: 181_000, link: String::new(), art: String::new() });
        assert_eq!(copy.title, "Holding On");
        let t = Track { key: "sp:1".into(), src: Src::Spotify("spotify:track:1".into()), title: "Holding On".into(), artist: "Dabin".into(), ms: 181_000, ..Default::default() };
        assert!(strong(&t, &own));
        assert!(!strong(&t, &copy));
    }
}
