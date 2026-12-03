// Blends: one mix made from several people's taste (you and up to nine friends), as Spotify's Blend. Each
// person's taste is a summary their own app makes: their top artists and songs, weighted by how much they
// play, star and like them. Friends on OmniPulse join by a link (the Blend lives on your relay, jam-server/,
// which keeps each member's summary); friends who aren't are added by their public SoundCloud profile or
// Last.fm name, and every member's app reads their taste itself.
//
// The mix: songs more than one of you has first, then songs by artists more than one of you likes, then
// each person's own favourites taking turns (the ones closest to everyone else's taste first). Every song
// says whose taste it's from. It's put together again each day, so it changes as you all listen.

use crate::track::{song_key, Track};
use omnipulse_core as core;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

/// A Blend's people, you included
pub const MAX_PEOPLE: usize = 10;
/// How many of your songs and artists your summary holds
const TOP_TRACKS: usize = 120;
const TOP_ARTISTS: usize = 80;

/// Someone's taste: their top artists and songs, each with a weight (more: liked more)
#[derive(Clone, Debug, Default)]
pub struct Taste {
    pub artists: Vec<(String, f64)>,
    pub tracks: Vec<(Track, f64)>,
}

/// One person in a Blend
#[derive(Clone, Debug)]
pub struct Person {
    pub name: String,
    pub me: bool,
    pub taste: Taste,
}

pub fn artist_of(t: &Track) -> String {
    core::ranking::artist_key(t.artist.split([',', '&']).next().unwrap_or("").trim())
}

/// Your taste from what you've done: plays (the recent ones count more), stars and likes (the newer
/// ones more). `plays`: (the song, when, in ms); `likes`: newest first
pub fn taste_of(plays: &[(Track, u64)], favourites: &[Track], likes: &[Track], now_ms: u64) -> Taste {
    let mut score: HashMap<String, (Track, f64)> = HashMap::new();
    let mut add = |t: &Track, w: f64| {
        let k = song_key(t);
        if k.is_empty() || t.is_mix() { return; }
        score.entry(k).or_insert_with(|| (t.clone(), 0.0)).1 += w;
    };
    const DAY: f64 = 86_400_000.0;
    for (t, ts) in plays {
        let age = now_ms.saturating_sub(*ts) as f64 / DAY;
        if age > 365.0 { continue; }
        // (a play two months ago counts half as much as one today)
        add(t, 0.5f64.powf(age / 60.0));
    }
    for t in favourites { add(t, 3.0); }
    for (i, t) in likes.iter().enumerate() { add(t, if i < 200 { 1.5 } else { 0.4 }); }
    let mut tracks: Vec<(Track, f64)> = score.into_values().collect();
    tracks.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.key.cmp(&b.0.key)));
    let mut artists: HashMap<String, (String, f64)> = HashMap::new();
    for (t, w) in &tracks {
        let k = artist_of(t);
        if k.is_empty() { continue; }
        let name = t.artist.split([',', '&']).next().unwrap_or("").trim().to_string();
        artists.entry(k).or_insert_with(|| (name, 0.0)).1 += w;
    }
    let mut artists: Vec<(String, f64)> = artists.into_values().collect();
    artists.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    artists.truncate(TOP_ARTISTS);
    tracks.truncate(TOP_TRACKS);
    Taste { artists, tracks }
}

/// A taste as the relay keeps it
pub fn taste_json(t: &Taste) -> Value {
    json!({
        "artists": t.artists.iter().map(|(n, w)| json!({ "n": n, "w": (w * 100.0).round() / 100.0 })).collect::<Vec<_>>(),
        "tracks": t.tracks.iter().filter(|(x, _)| !matches!(x.src, crate::track::Src::Local(_))).map(|(x, w)| {
            let links: serde_json::Map<String, Value> = crate::share::links(x).into_iter().map(|(k, v)| (k.to_string(), json!(v))).collect();
            json!({ "title": x.title, "artist": x.artist, "ms": x.ms, "links": links, "snap": x.to_snapshot(), "w": (w * 100.0).round() / 100.0 })
        }).collect::<Vec<_>>(),
    })
}

pub fn taste_from_json(v: &Value) -> Taste {
    let artists = v["artists"].as_array().into_iter().flatten().filter_map(|a| Some((a["n"].as_str()?.to_string(), a["w"].as_f64().unwrap_or(0.0)))).collect();
    let tracks = v["tracks"].as_array().into_iter().flatten().filter_map(|t| {
        let mut s = t["snap"].clone();
        if s.is_null() { return None; }
        s.as_object_mut()?.remove("addedBy");
        Some((Track::from_snapshot(&s)?, t["w"].as_f64().unwrap_or(0.0)))
    }).collect();
    Taste { artists, tracks }
}

// ---------- how alike your tastes are ----------
fn artist_weights(t: &Taste) -> HashMap<String, f64> {
    let mut m: HashMap<String, f64> = HashMap::new();
    for (n, w) in &t.artists { let k = core::ranking::artist_key(n); if !k.is_empty() { *m.entry(k).or_default() += w.max(0.0); } }
    m
}

fn cosine(a: &HashMap<String, f64>, b: &HashMap<String, f64>) -> f64 {
    let dot: f64 = a.iter().filter_map(|(k, x)| b.get(k).map(|y| x * y)).sum();
    let na = a.values().map(|x| x * x).sum::<f64>().sqrt();
    let nb = b.values().map(|x| x * x).sum::<f64>().sqrt();
    if na == 0.0 || nb == 0.0 { 0.0 } else { dot / (na * nb) }
}

/// The taste match, 0-100: how alike everyone's artists are, on average over each pair (a pair with
/// no artist in common: 0; the same artists liked as much: 100). The square root makes a few big
/// shared favourites count as they feel
pub fn match_percent(people: &[Person]) -> u32 {
    let ws: Vec<HashMap<String, f64>> = people.iter().map(|p| artist_weights(&p.taste)).filter(|m| !m.is_empty()).collect();
    if ws.len() < 2 { return 0; }
    let (mut sum, mut n) = (0.0, 0);
    for i in 0..ws.len() { for j in i + 1..ws.len() { sum += cosine(&ws[i], &ws[j]).sqrt(); n += 1; } }
    ((sum / n as f64) * 100.0).round().clamp(0.0, 100.0) as u32
}

// ---------- the mix ----------
/// Whose taste a song's from, as its row says it: "From Sam's taste", "You and Sam both like it",
/// "Alex, Sam and you all like it"
pub fn from_line(owners: &[&Person]) -> String {
    let me = owners.iter().any(|p| p.me);
    let others: Vec<&str> = owners.iter().filter(|p| !p.me).map(|p| p.name.as_str()).collect();
    match (me, others.len()) {
        (true, 0) => "From your taste".into(),
        (false, 1) => format!("From {}'s taste", others[0]),
        (true, 1) => format!("You and {} both like it", others[0]),
        (false, 2) => format!("{} and {} both like it", others[0], others[1]),
        _ => {
            let mut names: Vec<String> = others.iter().map(|s| s.to_string()).collect();
            if me { names.push("you".into()); }
            let last = names.pop().unwrap_or_default();
            format!("{} and {last} all like it", names.join(", "))
        }
    }
}

/// A little order that stays the same all day (and changes the next): a number for this key on this day
fn day_mix(key: &str, day: u64) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ day.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for b in key.bytes() { h ^= b as u64; h = h.wrapping_mul(0x100_0000_01b3); }
    h
}

/// The Blend's songs, each with whose taste it's from (in its `added_by`): `len` of them, about
pub fn mix(people: &[Person], len: usize, day: u64) -> Vec<Track> {
    // who has each song, and how much they like it
    let mut songs: HashMap<String, (Track, Vec<usize>, f64)> = HashMap::new();
    for (i, p) in people.iter().enumerate() {
        let most = p.taste.tracks.iter().map(|x| x.1).fold(0.0, f64::max).max(1e-9);
        for (t, w) in &p.taste.tracks {
            let k = song_key(t);
            if k.is_empty() { continue; }
            let e = songs.entry(k).or_insert_with(|| (t.clone(), Vec::new(), 0.0));
            if !e.1.contains(&i) { e.1.push(i); e.2 += w / most; }
            // (yours, where you have it: it plays from where you liked it)
            if p.me { e.0 = t.clone(); }
        }
    }
    // how much everyone but each person likes each artist (0-1 each), and who likes it at all
    let ws: Vec<HashMap<String, f64>> = people.iter().map(|p| {
        let m = artist_weights(&p.taste);
        let most = m.values().cloned().fold(0.0, f64::max).max(1e-9);
        m.into_iter().map(|(k, v)| (k, v / most)).collect()
    }).collect();
    let likers = |a: &str| ws.iter().enumerate().filter(|(_, m)| m.contains_key(a)).map(|(i, _)| i).collect::<Vec<_>>();
    let others_like = |a: &str, i: usize| ws.iter().enumerate().filter(|(j, _)| *j != i).map(|(_, m)| m.get(a).copied().unwrap_or(0.0)).sum::<f64>();

    let mut out: Vec<Track> = Vec::new();
    let mut taken: HashSet<String> = HashSet::new();
    // (true: it went in; false: it's in already)
    let mut put = |t: &Track, owners: &[usize], out: &mut Vec<Track>| -> bool {
        let k = song_key(t);
        if !taken.insert(k) { return false; }
        let who: Vec<&Person> = owners.iter().map(|&i| &people[i]).collect();
        out.push(Track { added_by: from_line(&who), ..t.clone() });
        true
    };
    let jitter = |t: &Track| (day_mix(&song_key(t), day) % 1000) as f64 / 1000.0;

    // 1. songs more than one of you has (the most liked between you first)
    let mut shared: Vec<&(Track, Vec<usize>, f64)> = songs.values().filter(|s| s.1.len() >= 2).collect();
    shared.sort_by(|a, b| (b.1.len() as f64 + b.2 + jitter(&b.0) * 0.3).total_cmp(&(a.1.len() as f64 + a.2 + jitter(&a.0) * 0.3)));
    for s in shared.iter().take(len / 3) { put(&s.0, &s.1, &mut out); }

    // 2. songs by artists more than one of you likes (a third of it, at most)
    let mut by_shared: Vec<(&Track, usize, f64)> = Vec::new();
    for (i, p) in people.iter().enumerate() {
        for (t, w) in &p.taste.tracks {
            let a = artist_of(t);
            if likers(&a).len() >= 2 { by_shared.push((t, i, others_like(&a, i) + w.min(10.0) / 10.0 + jitter(t) * 0.5)); }
        }
    }
    by_shared.sort_by(|a, b| b.2.total_cmp(&a.2));
    let cap = out.len() + len / 3;
    let mut per_artist: HashMap<String, usize> = HashMap::new();
    let mut picks: Vec<(&Track, usize)> = Vec::new();
    let mut keys: HashSet<String> = out.iter().map(song_key).collect();
    for (t, i, _) in by_shared {
        if out.len() + picks.len() >= cap { break; }
        if per_artist.get(&artist_of(t)).copied().unwrap_or(0) >= 2 || !keys.insert(song_key(t)) { continue; }
        *per_artist.entry(artist_of(t)).or_default() += 1;
        picks.push((t, i));
    }
    // (in turn: never the same artist twice running, and the next person's where there's one)
    let (mut last_a, mut last_p) = (out.last().map(artist_of).unwrap_or_default(), usize::MAX);
    while !picks.is_empty() {
        let at = picks.iter().position(|(t, i)| artist_of(t) != last_a && *i != last_p)
            .or_else(|| picks.iter().position(|(t, _)| artist_of(t) != last_a)).unwrap_or(0);
        let (t, i) = picks.remove(at);
        (last_a, last_p) = (artist_of(t), i);
        put(t, &[i], &mut out);
    }

    // 3. each of you taking turns: your own favourites, the ones nearest everyone else's taste first
    let mut queues: Vec<std::collections::VecDeque<&Track>> = people.iter().enumerate().map(|(i, p)| {
        let mut l: Vec<(&Track, f64)> = p.taste.tracks.iter().map(|(t, w)| (t, w.min(10.0) / 10.0 + others_like(&artist_of(t), i) + jitter(t) * 0.6)).collect();
        l.sort_by(|a, b| b.1.total_cmp(&a.1));
        l.into_iter().map(|x| x.0).collect()
    }).collect();
    while out.len() < len && queues.iter().any(|q| !q.is_empty()) {
        for (i, q) in queues.iter_mut().enumerate() {
            if out.len() >= len { break; }
            while let Some(t) = q.pop_front() {
                if put(t, &[i], &mut out) { break; }
            }
        }
    }
    out
}

/// How long a Blend is: 50 songs, ten more for each person past two, 100 at most
pub fn length_for(people: usize) -> usize {
    (50 + people.saturating_sub(2) * 10).min(100)
}

// ---------- on the relay ----------
fn client() -> reqwest::Client {
    reqwest::Client::builder().timeout(std::time::Duration::from_secs(20)).build().unwrap_or_default()
}

async fn answer(r: reqwest::Response) -> Result<Value, String> {
    let ok = r.status().is_success();
    let v: Value = r.json().await.unwrap_or_default();
    if ok { Ok(v) } else { Err(v["error"].as_str().map(String::from).unwrap_or_else(|| "the relay said no".into())) }
}

/// A new Blend, with you in it: what to keep (code, invite, your id and key, the relay, its name)
pub async fn create(relay: &str, name: &str, me: &str, taste: &Taste) -> Result<Value, String> {
    let r = client().post(format!("{relay}/api/blends")).json(&json!({ "name": name, "member": { "name": me, "taste": taste_json(taste) } })).send().await.map_err(|e| e.to_string())?;
    let v = answer(r).await?;
    Ok(json!({ "code": v["code"], "invite": v["invite"], "id": v["id"], "key": v["key"], "relay": relay, "name": name, "people": [me], "tasteAt": crate::now_ms() }))
}

/// Joining one from its link: what to keep
pub async fn join(relay: &str, code: &str, invite: &str, me: &str, taste: &Taste) -> Result<Value, String> {
    let r = client().post(format!("{relay}/api/blends/{code}/join?k={invite}")).json(&json!({ "member": { "name": me, "taste": taste_json(taste) } })).send().await.map_err(|e| e.to_string())?;
    let v = answer(r).await?;
    Ok(json!({ "code": code, "invite": invite, "id": v["id"], "key": v["key"], "relay": relay, "name": v["name"], "people": v["people"], "tasteAt": crate::now_ms() }))
}

/// Who's in it and their tastes, as the relay has them now
pub async fn fetch(b: &Value) -> Result<Value, String> {
    let (relay, code, key) = (b["relay"].as_str().unwrap_or(""), b["code"].as_str().unwrap_or(""), b["key"].as_str().unwrap_or(""));
    answer(client().get(format!("{relay}/api/blends/{code}?k={key}")).send().await.map_err(|e| e.to_string())?).await
}

/// A change of yours: "me" (your taste or name), "leave", "rename", "outside" (a friend added or taken off)
pub async fn change(b: &Value, op: &str, body: Value) -> Result<Value, String> {
    let (relay, code, key) = (b["relay"].as_str().unwrap_or(""), b["code"].as_str().unwrap_or(""), b["key"].as_str().unwrap_or(""));
    answer(client().post(format!("{relay}/api/blends/{code}/{op}?k={key}")).json(&body).send().await.map_err(|e| e.to_string())?).await
}

pub fn link_of(b: &Value) -> String {
    format!("{}/b/{}?k={}", b["relay"].as_str().unwrap_or(""), b["code"].as_str().unwrap_or(""), b["invite"].as_str().unwrap_or(""))
}

// ---------- friends from outside OmniPulse ----------
/// What's typed to add a friend: ("soundcloud", their profile's address) or ("lastfm", their name).
/// A bare name is tried on Last.fm, then SoundCloud (by whoever adds them)
pub fn friend_ref(typed: &str) -> Option<(&'static str, String)> {
    let t = typed.trim().trim_end_matches('/');
    if t.is_empty() { return None; }
    let low = t.to_lowercase();
    if let Some(i) = low.find("soundcloud.com/") {
        let name = t[i + 15..].split(['/', '?', '#']).next().unwrap_or("");
        return (!name.is_empty()).then(|| ("soundcloud", name.to_string()));
    }
    for m in ["last.fm/user/", "lastfm.com/user/"] {
        if let Some(i) = low.find(m) {
            let name = t[i + m.len()..].split(['/', '?', '#']).next().unwrap_or("");
            return (!name.is_empty()).then(|| ("lastfm", name.to_string()));
        }
    }
    if t.contains(' ') || t.contains('/') || t.len() > 60 { return None; }
    Some(("", t.to_string()))
}

/// A friend's taste from their public SoundCloud likes: (their name, the taste)
pub async fn soundcloud_taste(name: &str) -> Result<(String, Taste), String> {
    let u = core::soundcloud::api_get(format!("/resolve?url={}", crate::sources::urlencode(&format!("https://soundcloud.com/{name}")))).await.map_err(|_| format!("SoundCloud doesn't know {name}."))?;
    let id = u["id"].as_u64().filter(|_| u["kind"].as_str() == Some("user")).ok_or_else(|| format!("{name} isn't a SoundCloud profile."))?;
    let shown = u["username"].as_str().unwrap_or(name).to_string();
    let v = core::soundcloud::api_get(format!("/users/{id}/likes/tracks?limit=100&access=playable&linked_partitioning=true")).await.unwrap_or_default();
    let list: Vec<Track> = v["collection"].as_array().cloned().unwrap_or_default().iter().filter_map(Track::soundcloud).filter(|t| !t.is_mix()).collect();
    if list.is_empty() { return Err(format!("{shown}'s likes on SoundCloud are private or empty.")); }
    // (their likes, newest first, as a little less each)
    let plays: Vec<(Track, u64)> = Vec::new();
    let mut taste = taste_of(&plays, &[], &list, crate::now_ms());
    for (i, x) in taste.tracks.iter_mut().enumerate() { x.1 += 1.0 / (1.0 + i as f64 / 20.0); }
    Ok((shown, taste))
}

/// A friend's taste from Last.fm: their top artists and songs of the last six months, each song found in
/// the catalogue so it plays
pub async fn lastfm_taste(name: &str) -> Result<(String, Taste), String> {
    let call = |m: &str, n: &str| core::lastfm::lastfm_call(m.into(), vec![("user".into(), name.into()), ("period".into(), "6month".into()), ("limit".into(), n.into())]);
    let (arts, songs) = tokio::join!(call("user.getTopArtists", "60"), call("user.getTopTracks", "60"));
    let arts = arts.map_err(|e| if e.contains("lastfm_api_key") { "Adding a Last.fm friend needs Last.fm connected. Connect it in Settings first.".to_string() } else { format!("Last.fm doesn't know {name}.") })?;
    let artists: Vec<(String, f64)> = arts["topartists"]["artist"].as_array().into_iter().flatten().filter_map(|a| Some((a["name"].as_str()?.to_string(), a["playcount"].as_str().and_then(|p| p.parse::<f64>().ok()).unwrap_or(1.0)))).collect();
    if artists.is_empty() { return Err(format!("{name} hasn't listened to anything on Last.fm lately, or keeps it private.")); }
    let shown = arts["topartists"]["@attr"]["user"].as_str().unwrap_or(name).to_string();
    let wanted: Vec<(String, String, f64)> = songs.unwrap_or_default()["toptracks"]["track"].as_array().into_iter().flatten().filter_map(|t| {
        Some((t["artist"]["name"].as_str()?.to_string(), t["name"].as_str()?.to_string(), t["playcount"].as_str().and_then(|p| p.parse::<f64>().ok()).unwrap_or(1.0)))
    }).take(40).collect();
    let mut tracks = Vec::new();
    for chunk in wanted.chunks(8) {
        let found = futures_util::future::join_all(chunk.iter().map(|(a, t, _)| crate::discover::dz_find(a, t))).await;
        for (f, (_, _, w)) in found.into_iter().zip(chunk) { if let Some(t) = f { tracks.push((t, *w)); } }
    }
    Ok((shown, Taste { artists, tracks }))
}

/// A friend's taste from outside OmniPulse ("soundcloud" or "lastfm"), read again after six hours
pub async fn outside_taste(kind: &str, r: &str) -> Result<(String, Taste), String> {
    static SEEN: std::sync::Mutex<Option<HashMap<String, (u64, String, Taste)>>> = std::sync::Mutex::new(None);
    let key = format!("{kind}:{}", r.to_lowercase());
    let now = crate::now_ms();
    if let Some((at, n, t)) = SEEN.lock().unwrap().as_ref().and_then(|m| m.get(&key).cloned()) {
        if now.saturating_sub(at) < 6 * 3_600_000 { return Ok((n, t)); }
    }
    let got = match kind {
        "soundcloud" => soundcloud_taste(r).await?,
        "lastfm" => lastfm_taste(r).await?,
        _ => return Err("unknown kind of friend".into()),
    };
    SEEN.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, (now, got.0.clone(), got.1.clone()));
    Ok(got)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::Src;

    fn t(artist: &str, title: &str) -> Track {
        let id = format!("{artist}{title}").replace(' ', "");
        Track { src: Src::Spotify(format!("spotify:track:{id}")), key: format!("sp:{id}"), title: title.into(), artist: artist.into(), ms: 200_000, ..Default::default() }
    }
    fn person(name: &str, me: bool, songs: &[(&str, &str)]) -> Person {
        let list: Vec<Track> = songs.iter().map(|(a, s)| t(a, s)).collect();
        Person { name: name.into(), me, taste: taste_of(&[], &[], &list, 0) }
    }

    #[test]
    fn songs_you_share_come_first_and_say_whose() {
        let me = person("Me", true, &[("Netsky", "Rio"), ("Sub Focus", "Endorphins"), ("Mine", "A"), ("Mine", "B")]);
        let alex = person("Alex", false, &[("Netsky", "Rio"), ("Sub Focus", "Solar System"), ("Theirs", "C"), ("Theirs", "D")]);
        let out = mix(&[me, alex], 50, 1);
        assert_eq!(out[0].title, "Rio");
        assert_eq!(out[0].added_by, "You and Alex both like it");
        // (then the artist you both like, then each of you)
        assert!(out[1..3].iter().all(|x| x.artist == "Sub Focus"));
        assert!(out.iter().any(|x| x.added_by == "From Alex's taste"));
        assert!(out.iter().any(|x| x.added_by == "From your taste"));
        // (each song once)
        let keys: HashSet<String> = out.iter().map(song_key).collect();
        assert_eq!(keys.len(), out.len());
    }

    #[test]
    fn three_people_take_turns_and_the_match_is_fair() {
        let me = person("Me", true, &[("A", "1"), ("A", "2"), ("B", "1")]);
        let sam = person("Sam", false, &[("A", "3"), ("C", "1"), ("C", "2")]);
        let kim = person("Kim", false, &[("D", "1"), ("D", "2"), ("D", "3")]);
        let out = mix(&[me.clone(), sam.clone(), kim.clone()], 9, 3);
        assert_eq!(out.len(), 9);
        assert_eq!(out.iter().filter(|x| x.added_by == "From Kim's taste").count(), 3);
        // (Kim shares nothing: less of a match than you and Sam alone)
        assert!(match_percent(&[me.clone(), sam.clone()]) > match_percent(&[me.clone(), sam, kim]));
        assert_eq!(match_percent(&[me.clone(), me]), 100);
    }

    #[test]
    fn artists_you_share_are_spaced_out() {
        let me = person("Me", true, &[("Oasis", "Mine"), ("Linkin Park", "Mine"), ("X", "1")]);
        let rj = person("RJ", false, &[("Linkin Park", "In the End"), ("Oasis", "Wonderwall"), ("Linkin Park", "Bleed It Out"), ("Oasis", "Anger")]);
        let out = mix(&[me, rj], 12, 5);
        for w in out.windows(2) { assert_ne!(artist_of(&w[0]), artist_of(&w[1]), "{} twice running", w[0].artist); }
    }

    #[test]
    fn whose_lines() {
        let p = |n: &str, me: bool| Person { name: n.into(), me, taste: Taste::default() };
        let (me, a, b) = (p("Me", true), p("Alex", false), p("Sam", false));
        assert_eq!(from_line(&[&a, &b]), "Alex and Sam both like it");
        assert_eq!(from_line(&[&a, &b, &me]), "Alex, Sam and you all like it");
        assert_eq!(from_line(&[&me]), "From your taste");
    }

    #[test]
    fn friends_by_what_you_type() {
        assert_eq!(friend_ref("https://soundcloud.com/someone/likes"), Some(("soundcloud", "someone".into())));
        assert_eq!(friend_ref("https://www.last.fm/user/RJ"), Some(("lastfm", "RJ".into())));
        assert_eq!(friend_ref("rj"), Some(("", "rj".into())));
        assert_eq!(friend_ref("two words"), None);
    }

    #[test]
    fn a_taste_goes_to_the_relay_and_back() {
        let list = vec![t("Netsky", "Rio"), t("Sub Focus", "Endorphins")];
        let taste = taste_of(&[], &[t("Netsky", "Rio")], &list, 0);
        let back = taste_from_json(&taste_json(&taste));
        assert_eq!(back.tracks.len(), 2);
        assert_eq!(back.tracks[0].0.title, "Rio");
        assert_eq!(back.artists[0].0, "Netsky");
    }
}
