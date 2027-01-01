// Discover, as the web app's (dist/js/feed.js and js/catalog.js): shelves of mixes, stations and
// tracks, in its order. New releases first (Deezer's albums from your artists, new tracks from who you
// follow), then the app's own Made for you mixes and artist stations, New for you, your subgenres,
// Trending by genre, and Deezer's top songs and popular artists last. Before there's anything to go
// on (no likes, favourites, plays or genres picked), the genres come first.
//
// The mixes are seeded by your SoundCloud likes, or (with none) by what you star and play here. Songs
// from Deezer's catalogue play from YouTube Music (Src::Catalog, crate::versions).

use crate::track::{Liked, Track};
use omnipulse_core as core;
use serde_json::Value;
use std::collections::HashMap;

/// Genres for Trending by genre (the web app's GENRES), with Deezer's chart for each
pub const GENRES: [(&str, u64); 12] = [("Electronic", 106), ("House", 113), ("Techno", 106), ("Dubstep", 106), ("Drum & Bass", 106), ("Hip-hop & Rap", 116),
    ("Pop", 132), ("Indie", 85), ("R&B", 165), ("Ambient", 106), ("Lo-fi", 106), ("Rock", 152)];

/// Genres you can pick (the web app's TASTE_GENRES), by Deezer's ids
pub const TASTE_GENRES: [(&str, u64); 21] = [("Pop", 132), ("Hip-hop & Rap", 116), ("Rock", 152), ("Dance", 113), ("Electronic", 106), ("R&B", 165),
    ("Alternative & Indie", 85), ("Soul & Funk", 169), ("Jazz", 129), ("Country", 84), ("Folk", 466), ("Metal", 464),
    ("Latin", 197), ("Reggae", 144), ("Blues", 153), ("Classical", 98), ("K-pop & Asian", 16), ("African", 2),
    ("Brazilian", 75), ("Indian", 81), ("Film & Game", 173)];

/// Each pickable genre's subgenres (the web app's SUBGENRES): made from Deezer's playlists of that name
pub fn subgenres(genre: &str) -> &'static [&'static str] {
    match genre {
        "Pop" => &["Synth-pop", "Dance Pop", "Indie Pop", "Hyperpop", "80s Pop", "Teen Pop", "Electropop"],
        "Hip-hop & Rap" => &["Trap", "Boom Bap", "Drill", "Conscious Hip-hop", "Lo-fi Hip-hop", "Old School Hip-hop", "UK Rap", "Cloud Rap"],
        "Rock" => &["Classic Rock", "Indie Rock", "Punk", "Pop Punk", "Grunge", "Hard Rock", "Prog Rock", "Emo", "Post-rock"],
        "Dance" => &["House", "Deep House", "Tech House", "Nu-disco", "EDM", "Eurodance", "Big Room", "UK Garage"],
        "Electronic" => &["Dubstep", "Electro House", "Drum & Bass", "Techno", "Trance", "Future Bass", "Melodic Bass", "Riddim",
            "Synthwave", "Hardstyle", "Glitch Hop", "Liquid DnB", "Chillstep", "Ambient", "Lo-fi", "IDM", "Breakbeat"],
        "R&B" => &["Neo-soul", "Contemporary R&B", "90s R&B", "Alternative R&B", "Slow Jams"],
        "Alternative & Indie" => &["Shoegaze", "Dream Pop", "Post-punk", "Indie Folk", "Bedroom Pop", "Math Rock", "Garage Rock"],
        "Soul & Funk" => &["Motown", "Funk", "Northern Soul", "Disco", "Neo-soul"],
        "Jazz" => &["Smooth Jazz", "Bebop", "Jazz Fusion", "Vocal Jazz", "Nu Jazz", "Swing", "Acid Jazz"],
        "Country" => &["Classic Country", "Country Pop", "Americana", "Bluegrass", "Outlaw Country"],
        "Folk" => &["Indie Folk", "Celtic", "Singer-songwriter", "Folk Rock"],
        "Metal" => &["Metalcore", "Death Metal", "Black Metal", "Thrash Metal", "Nu Metal", "Power Metal", "Djent", "Doom Metal"],
        "Latin" => &["Reggaeton", "Salsa", "Bachata", "Latin Trap", "Regional Mexican", "Cumbia", "Latin Pop"],
        "Reggae" => &["Dancehall", "Dub", "Roots Reggae", "Lovers Rock"],
        "Blues" => &["Delta Blues", "Chicago Blues", "Blues Rock", "Electric Blues"],
        "Classical" => &["Baroque", "Romantic", "Solo Piano", "Opera", "Contemporary Classical", "Minimalism"],
        "K-pop & Asian" => &["K-pop", "J-pop", "City Pop", "C-pop", "J-rock", "Anime Songs"],
        "African" => &["Afrobeats", "Amapiano", "Highlife", "Afro House"],
        "Brazilian" => &["Bossa Nova", "Samba", "MPB", "Funk Carioca", "Sertanejo"],
        "Indian" => &["Bollywood", "Punjabi", "Carnatic", "Indie Hindi"],
        "Film & Game" => &["Film Scores", "Video Game Music", "Epic Orchestral", "Anime Soundtracks"],
        _ => &[],
    }
}

fn taste_id(g: &str) -> Option<u64> {
    TASTE_GENRES.iter().find(|(n, _)| *n == g).map(|(_, id)| *id)
}

/// The genres you picked (prefs.tasteGenres), of those there are
pub fn taste_genres(prefs: &Value) -> Vec<String> {
    prefs["tasteGenres"].as_array().into_iter().flatten().filter_map(|g| g.as_str()).filter(|g| taste_id(g).is_some()).map(String::from).collect()
}

/// The subgenres you picked (prefs.tasteSubgenres), of the genres still picked
pub fn taste_subgenres(prefs: &Value) -> Vec<String> {
    let ok: Vec<&str> = taste_genres(prefs).iter().flat_map(|g| subgenres(g).iter().copied()).collect();
    prefs["tasteSubgenres"].as_array().into_iter().flatten().filter_map(|g| g.as_str()).filter(|g| ok.contains(g)).map(String::from).collect()
}

// ---------- what a tile is ----------
/// Someone a mix or station is made from: their name, what of theirs you like (on SoundCloud, to find
/// its related tracks) and what of theirs you know otherwise (starred, liked elsewhere, your files)
#[derive(Clone, Debug, Default)]
pub struct Seed {
    pub key: String,
    pub name: String,
    pub sc_likes: Vec<Track>,
    pub known: Vec<Track>,
    pub art: String,
    pub score: f64,
    /// a genre's artist (Artists from the genres you like): that genre
    pub genre: String,
}

#[derive(Clone, Debug)]
pub enum How {
    /// a Your Mix (crew of up to three) or a station (one); from one platform only, when Discover's
    /// platform is picked ("" for all of them)
    Crew(Vec<Seed>, bool, &'static str),
    /// songs like this one, from this platform (Because You Liked)
    Like(Track, &'static str),
    /// a playlist on a platform, by its id (a YouTube Music one's "VL...")
    Playlist(&'static str, String),
    /// one of your Blends (its code), or the tile that starts one (""): opened by the app (crate::blend)
    Blend(String),
    /// a subgenre: what Deezer's playlists of it agree on
    Sub(String),
    /// a genre of Trending by genre: the same
    Genre(String),
    /// one of Deezer's albums
    Album(u64),
    /// one of Spotify's own mixes (a Daily Mix, Discover Weekly, ...): its playlist's address
    Spotify(String),
    /// Remix My Library: remixes and covers of songs from your library; the songs it may pick from (those
    /// in the genres you like first) and those genres
    Remix(Vec<Track>, Vec<String>),
}

#[derive(Clone, Debug)]
pub struct Mix {
    pub title: String,
    pub sub: String,
    pub art: String,
    pub plat: &'static str,
    pub desc: String,
    pub how: How,
}

#[derive(Clone, Debug)]
pub enum Item {
    Track(Track),
    Mix(Mix),
}

impl Item {
    /// (title, the line under it, its picture, the platform's icon)
    pub fn tile(&self) -> (String, String, String, &'static str) {
        match self {
            Item::Track(t) => (t.title.clone(), t.artist.clone(), t.art.clone(), t.plat()),
            Item::Mix(m) => (m.title.clone(), m.sub.clone(), m.art.clone(), m.plat),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Shelf {
    pub key: &'static str,
    pub title: String,
    pub items: Vec<Item>,
}

/// What Discover is made from
pub struct Input {
    /// your likes on every platform (and your files)
    pub library: Vec<Track>,
    pub favourites: Vec<Track>,
    /// what you've played: (artist, its cover, genre)
    pub plays: Vec<(String, String, String)>,
    pub prefs: Value,
    pub catalog: bool,
    pub soundcloud: bool,
    /// the platform picked at the top of Discover ("" for all of them)
    pub only: &'static str,
}

impl Input {
    fn has_likes(&self) -> bool {
        !self.favourites.is_empty() || self.library.iter().any(|t| t.plat() != "local")
    }
    /// Nothing to go on yet: no likes, no favourites, nothing played, no genres picked
    pub fn cold(&self) -> bool {
        !self.has_likes() && self.plays.is_empty() && taste_genres(&self.prefs).is_empty()
    }
}

const FEED_ORDER: [&str; 13] = ["releases", "mixes", "blends", "spmixes", "stations", "taste", "foryou", "subgenres", "genres", "top", "popular", "spotlight", ""];
const COLD_ORDER: [&str; 5] = ["genres", "popular", "spotlight", "top", "foryou"];

fn order(shelves: &mut [Shelf], cold: bool) {
    let rank = |s: &Shelf| {
        let list: &[&str] = if cold { &COLD_ORDER } else { &FEED_ORDER };
        list.iter().position(|k| *k == s.key).unwrap_or(list.len())
    };
    shelves.sort_by_key(rank);   // (stable: those of one kind keep their order)
}

// ---------- Deezer ----------
async fn dz(path: &str) -> Value {
    core::catalog::deezer(path).await.unwrap_or_default()
}

/// For a page you opened: ahead of Discover's own loading
async fn dz_now(path: &str) -> Value {
    core::catalog::deezer_now(path).await.unwrap_or_default()
}

// (a subgenre's songs kept a day on this PC, so opening it again is at once; its refresh fetches new ones)
const GENRE_KEEP_SECS: u64 = 86_400;

fn genre_file() -> Option<std::path::PathBuf> { core::data_dir().ok().map(|d| d.join("state").join("genre-pages.json")) }

fn genre_kept(name: &str) -> Option<Vec<Track>> {
    let v: Value = serde_json::from_str(&std::fs::read_to_string(genre_file()?).ok()?).ok()?;
    let e = &v[name.to_lowercase()];
    let at = e["at"].as_u64()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(at) > GENRE_KEEP_SECS { return None; }
    let list: Vec<Track> = e["list"].as_array()?.iter().filter_map(Track::from_snapshot).collect();
    (!list.is_empty()).then_some(list)
}

fn genre_keep(name: &str, list: &[Track]) {
    let Some(f) = genre_file() else { return };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let mut v: Value = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_else(|| serde_json::json!({}));
    let Some(o) = v.as_object_mut() else { return };
    // (a day old gone; the 40 newest kept)
    o.retain(|_, e| now.saturating_sub(e["at"].as_u64().unwrap_or(0)) <= GENRE_KEEP_SECS);
    o.insert(name.to_lowercase(), serde_json::json!({ "at": now, "list": list.iter().map(Track::to_snapshot).collect::<Vec<_>>() }));
    while o.len() > 40 {
        let Some(oldest) = o.iter().min_by_key(|(_, e)| e["at"].as_u64().unwrap_or(0)).map(|(k, _)| k.clone()) else { break };
        o.remove(&oldest);
    }
    let _ = std::fs::write(f, v.to_string());
}

fn dz_tracks(v: &Value, album: Option<&Value>) -> Vec<Track> {
    v["data"].as_array().into_iter().flatten().filter_map(|t| core::catalog::dz_track(t, album)).filter_map(|t| Track::catalog(&t)).collect()
}

pub async fn chart(genre: u64) -> Vec<Track> {
    dz_tracks(&dz(&format!("/chart/{genre}/tracks?limit=50")).await, None)
}

/// Deezer's artist of this name: of several so named, the one whose top songs include songs you have
/// by that name (none of them: left unmatched rather than guessed); with nothing to go on, the best
/// known (a common name's best known can be someone else entirely)
static DZ_ARTISTS: std::sync::Mutex<Option<HashMap<String, Option<(u64, String)>>>> = std::sync::Mutex::new(None);

/// The titles of the songs you have, by artist (artist_key -> title keys): what tells namesakes apart
static YOUR_TITLES: std::sync::Mutex<Option<HashMap<String, std::collections::HashSet<String>>>> = std::sync::Mutex::new(None);

/// A title as compared across platforms: no brackets, no " - Remastered"-style tail
fn title_key(s: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in s.chars() {
        match c { '(' | '[' => depth += 1, ')' | ']' => depth = (depth - 1).max(0), _ if depth == 0 => out.push(c), _ => {} }
    }
    let cut = out.find(" - ").map(|i| out[..i].to_string()).unwrap_or(out);
    core::ranking::artist_key(&cut)
}

fn your_titles_set(library: &[Track]) {
    let mut m: HashMap<String, std::collections::HashSet<String>> = HashMap::new();
    for t in library {
        let a = core::ranking::artist_key(t.artist.split(',').next().unwrap_or(""));
        let k = title_key(&t.title);
        if !a.is_empty() && !k.is_empty() { m.entry(a).or_default().insert(k); }
    }
    *YOUR_TITLES.lock().unwrap() = Some(m);
}

/// A song found in Deezer's catalogue by its artist and title (a Last.fm friend's top song, to play)
pub async fn dz_find(artist: &str, title: &str) -> Option<Track> {
    let q = format!("artist:\"{}\" track:\"{}\"", artist.replace('"', ""), title.replace('"', ""));
    let found = dz(&format!("/search?limit=5&q={}", crate::sources::urlencode(&q))).await;
    let want = core::ranking::artist_key(artist);
    dz_tracks(&found, None).into_iter().find(|t| core::ranking::artist_key(t.artist.split([',', '&']).next().unwrap_or("")) == want)
}

pub async fn dz_artist(name: &str) -> Option<(u64, String)> {
    let k = core::ranking::artist_key(name);
    if k.is_empty() { return None; }
    if let Some(hit) = DZ_ARTISTS.lock().unwrap().as_ref().and_then(|m| m.get(&k).cloned()) {
        return hit;
    }
    let found = dz(&format!("/search/artist?limit=10&q={}", crate::sources::urlencode(name))).await;
    let mut same: Vec<Value> = found["data"].as_array().into_iter().flatten()
        .filter(|x| x["name"].as_str().is_some_and(|n| core::ranking::artist_key(n) == k))
        .cloned().collect();
    same.sort_by_key(|x| std::cmp::Reverse(x["nb_fan"].as_u64().unwrap_or(0)));
    let pick = |x: &Value| Some((x["id"].as_u64()?, x["picture_big"].as_str().unwrap_or("").to_string()));
    let yours = YOUR_TITLES.lock().unwrap().as_ref().and_then(|m| m.get(&k).cloned()).unwrap_or_default();
    let best = if same.len() > 1 && !yours.is_empty() {
        let mut top = (0usize, None);
        for x in same.iter().take(6) {
            let Some(id) = x["id"].as_u64() else { continue };
            let hits = dz(&format!("/artist/{id}/top?limit=50")).await["data"].as_array().into_iter().flatten()
                .filter(|t| yours.contains(&title_key(t["title_short"].as_str().or(t["title"].as_str()).unwrap_or("")))).count();
            if hits > top.0 { top = (hits, pick(x)); }
        }
        top.1
    } else {
        same.first().and_then(pick)
    };
    DZ_ARTISTS.lock().unwrap().get_or_insert_with(HashMap::new).insert(k, best.clone());
    best
}

/// The best-known songs of artists like this one (Deezer's related artists), taking turns
pub async fn similar_tracks(name: &str) -> Vec<Track> {
    let Some((id, _)) = dz_artist(name).await else { return Vec::new() };
    let mut rel: Vec<u64> = dz(&format!("/artist/{id}/related?limit=8")).await["data"].as_array().into_iter().flatten().filter_map(|x| x["id"].as_u64()).collect();
    crate::queue::shuffle_in_place(&mut rel);
    let mut lists = Vec::new();
    for r in rel.into_iter().take(5) {
        lists.push(dz_tracks(&dz(&format!("/artist/{r}/top?limit=6")).await, None));
    }
    crate::sources::interleave(lists)
}

/// Artists like this one, as Deezer has them: each one's name and picture
pub async fn dz_related(id: u64) -> Vec<(String, String)> {
    dz(&format!("/artist/{id}/related?limit=24")).await["data"].as_array().into_iter().flatten()
        .filter_map(|x| Some((x["name"].as_str().filter(|n| !n.trim().is_empty())?.to_string(), x["picture_medium"].as_str().unwrap_or("").to_string()))).collect()
}

/// The best known songs of artists like this one, taking turns
pub async fn dz_like(id: u64) -> Vec<Track> {
    let rel: Vec<u64> = dz(&format!("/artist/{id}/related?limit=24")).await["data"].as_array().into_iter().flatten().filter_map(|x| x["id"].as_u64()).take(15).collect();
    let lists = crate::sources::futures_join_all(rel.into_iter().map(|r| async move { dz_tracks(&dz(&format!("/artist/{r}/top?limit=8")).await, None) })).await;
    crate::sources::once_each(crate::sources::interleave(lists))
}

/// All of an artist's songs on Deezer: their hundred best known, then every album, EP and single's (up to 200 of
/// them), a few at a time as they come
pub async fn dz_catalogue(id: u64, name: &str, add: impl Fn(Vec<Track>)) {
    let k = core::ranking::artist_key(name);
    add(dz_tracks(&dz(&format!("/artist/{id}/top?limit=100")).await, None));
    let mut albums: Vec<Value> = Vec::new();
    for at in [0, 100] {
        let page = dz(&format!("/artist/{id}/albums?limit=100&index={at}")).await["data"].as_array().cloned().unwrap_or_default();
        let last = page.len() < 100;
        albums.extend(page);
        if last { break; }
    }
    // (theirs only: a compilation has other artists' too)
    let theirs = |t: &Track| t.artist.split([',', '&']).any(|a| core::ranking::artist_key(a.trim()) == k) || core::ranking::artist_key(&t.artist) == k;
    for some in albums.chunks(25) {
        let mut got = Vec::new();
        for few in some.chunks(5) {
            let lists = crate::sources::futures_join_all(few.iter().cloned().map(|a| async move {
                let Some(n) = a["id"].as_u64() else { return Vec::new() };
                dz_tracks(&dz(&format!("/album/{n}/tracks?limit=100")).await, Some(&a))
            })).await;
            got.extend(lists.into_iter().flatten().filter(|t| theirs(t)));
        }
        add(got);
    }
}

async fn artist_top(name: &str, n: usize) -> Vec<Track> {
    let Some((id, _)) = dz_artist(name).await else { return Vec::new() };
    dz_tracks(&dz(&format!("/artist/{id}/top?limit={n}")).await, None)
}

// ---------- a genre's music: what Deezer's playlists of it agree on ----------
// As the web app's (dzGenreMix): a playlist named after a genre can hold anything, but the genre's
// artists turn up in playlist after playlist of it. Up to eight playlists named for it (plainly named
// first: "House Essentials" before "Latin House"), the songs of artists in two or more of them (too
// few: the closest-named playlists' own), the best known first, at most two by one artist till the
// rest have had a turn. (Deezer's charts are a few broad genres: Techno, Dubstep and Drum & Bass were
// all its "Electro" chart.)
const GENRE_FILLER: [&str; 27] = ["essentials", "essential", "best", "of", "the", "hits", "top", "mix", "playlist", "classics", "songs", "music", "anthems", "bangers", "new", "latest", "greatest", "ultimate", "hot", "all", "time", "tracks", "selection", "selected", "official", "100", "50"];

fn genre_words(s: &str) -> Vec<String> {
    s.to_lowercase().replace('&', " and ").split(|c: char| !c.is_ascii_alphanumeric()).map(|w| if w == "n" { "and" } else { w })
        .filter(|w| !w.is_empty() && *w != "and").map(String::from).collect()
}

/// Of Deezer's playlists (title, id), the ones named for this genre, plainly named first (eight at most)
fn genre_playlists(name: &str, found: &[(String, u64)]) -> Vec<u64> {
    let want = genre_words(name);
    let year = |w: &str| w.len() == 4 && (w.starts_with("19") || w.starts_with("20")) && w.chars().all(|c| c.is_ascii_digit());
    let mut named: Vec<(usize, u64)> = found.iter().filter_map(|(title, id)| {
        let w = genre_words(title);
        if !want.iter().all(|v| w.contains(v)) { return None; }
        Some((w.iter().filter(|v| !want.contains(v) && !GENRE_FILLER.contains(&v.as_str()) && !year(v)).count(), *id))
    }).collect();
    named.sort_by_key(|(extra, _)| *extra);   // (stable: Deezer's order among the equally plain)
    named.into_iter().take(8).map(|(_, id)| id).collect()
}

/// The songs the playlists agree on, with how many have their artist; best known and most agreed first
fn genre_pick(lists: Vec<Vec<Track>>) -> Vec<Track> {
    let key = |t: &Track| core::ranking::artist_key(&first_artist(t));
    let mut votes: HashMap<String, usize> = HashMap::new();
    for l in &lists {
        let seen: std::collections::HashSet<String> = l.iter().map(key).collect();
        for a in seen { *votes.entry(a).or_default() += 1; }
    }
    let mut seen = std::collections::HashSet::new();
    let mut pool: Vec<Track> = lists.iter().flatten().filter(|t| votes.get(&key(t)).copied().unwrap_or(0) >= 2).filter(|t| seen.insert(t.key.clone())).cloned().collect();
    if pool.len() < 25 {
        pool.extend(lists.iter().take(2).flatten().filter(|t| seen.insert(t.key.clone())).cloned());
    }
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1;
    let mut chance = move || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % 10_000) as f64 / 10_000.0 };
    let mut scored: Vec<(f64, Track)> = pool.into_iter().map(|t| {
        let v = votes.get(&key(&t)).copied().unwrap_or(1) as f64;
        ((1.0 + 0.5 * v) * (10.0 + t.plays as f64 / 100.0).log10() * (0.8 + chance() * 0.4), t)
    }).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut per: HashMap<String, usize> = HashMap::new();
    let (mut first, mut later) = (Vec::new(), Vec::new());
    for (_, t) in scored {
        let n = per.entry(key(&t)).or_default();
        *n += 1;
        if *n <= 2 { first.push(t) } else { later.push(t) }
    }
    first.extend(later);
    first.truncate(80);
    first
}

/// A genre's (or subgenre's) music, as above
pub async fn subgenre_tracks(name: &str) -> Vec<Track> {
    if let Some(list) = genre_kept(name) { return list; }
    subgenre_fetch(name).await
}

/// A subgenre's songs fetched afresh (and kept a day): its playlists all asked for at once
async fn subgenre_fetch(name: &str) -> Vec<Track> {
    let found = dz_now(&format!("/search/playlist?limit=25&q={}", crate::sources::urlencode(name))).await;
    let found: Vec<(String, u64)> = found["data"].as_array().into_iter().flatten()
        .filter(|p| p["nb_tracks"].as_u64().unwrap_or(0) >= 15)
        .filter_map(|p| Some((p["title"].as_str()?.to_string(), p["id"].as_u64()?))).collect();
    let asks = genre_playlists(name, &found).into_iter().map(|id| async move { dz_tracks(&dz_now(&format!("/playlist/{id}/tracks?limit=100")).await, None) });
    let lists: Vec<Vec<Track>> = futures_util::future::join_all(asks).await;
    let list = genre_pick(lists);
    if !list.is_empty() { genre_keep(name, &list); }
    list
}

/// A mix made again (its page's refresh): a subgenre's or a genre's for its title (new music for it),
/// any other made afresh
pub async fn mix_again(m: &Mix, flags: (bool, bool, bool), liked: &Liked, avoid: &std::collections::HashSet<String>) -> Vec<Track> {
    lang_keep(match &m.how {
        // (drawn again from what the playlists agree on: none of what was showing, if there's enough)
        How::Sub(name) | How::Genre(name) => {
            let all = subgenre_fetch(name).await;
            let fresh: Vec<Track> = all.iter().filter(|t| !avoid.contains(&t.key)).cloned().collect();
            if fresh.len() >= 20 { fresh } else { all }
        }
        // (a new batch: none of what was showing, from songs not used lately)
        How::Remix(pool, genres) => remix_tracks(pool, genres, liked, avoid).await,
        _ => mix_tracks_any(m, flags, liked).await,
    })
}

async fn album_tracks(id: u64) -> Vec<Track> {
    let al = dz_now(&format!("/album/{id}")).await;
    dz_tracks(&al["tracks"], Some(&al))
}

// ---------- your artists ----------
fn first_artist(t: &Track) -> String {
    t.artist.split([',', '&']).next().unwrap_or("").trim().to_string()
}

/// The artists you like on SoundCloud (they seed the app's mixes, as the web app's feedArtists), most
/// first; with none, the ones you star and play (a star counts as three plays; one play is enough)
pub fn your_artists(input: &Input) -> (Vec<Seed>, bool) {
    let mut by: HashMap<String, Seed> = HashMap::new();
    let mut add = |name: &str, w: f64, t: Option<&Track>, sc: bool, art: &str| {
        let k = core::ranking::artist_key(name);
        if k.is_empty() { return; }
        let s = by.entry(k.clone()).or_insert_with(|| Seed { key: k, name: name.to_string(), ..Default::default() });
        s.score += w;
        if let Some(t) = t {
            if sc { s.sc_likes.push(t.clone()); } else { s.known.push(t.clone()); }
            if s.art.is_empty() { s.art = t.art.clone(); }
        }
        if s.art.is_empty() { s.art = art.to_string(); }
    };
    let sc_seeded = input.library.iter().any(|t| t.plat() == "soundcloud" && !t.is_mix());
    if sc_seeded {
        for t in input.library.iter().filter(|t| !t.is_mix()) {
            add(&first_artist(t), 2.0, Some(t), t.plat() == "soundcloud", "");
        }
        for (a, art, _) in &input.plays { add(a.split(',').next().unwrap_or("").trim(), 1.0, None, false, art); }
        let mut list: Vec<Seed> = by.into_values().filter(|s| !s.sc_likes.is_empty()).collect();
        list.sort_by(|a, b| b.score.total_cmp(&a.score));
        return (list, true);
    }
    for t in &input.favourites { add(&first_artist(t), 3.0, Some(t), false, ""); }
    for t in input.library.iter().filter(|t| t.plat() == "youtube" || t.plat() == "spotify") { add(&first_artist(t), 2.0, Some(t), false, ""); }
    for (a, art, _) in &input.plays { add(a.split(',').next().unwrap_or("").trim(), 1.0, None, false, art); }
    let mut list: Vec<Seed> = by.into_values().collect();
    list.sort_by(|a, b| b.score.total_cmp(&a.score));
    (list, false)
}

/// New songs in the vein of these artists: SoundCloud's related tracks for what you like there,
/// Deezer's related artists (for mixes not seeded by SoundCloud), and YouTube Music's radio
// ---------- your taste: what Discover picks by ----------
// As the web app's (js/taste.js): the platforms only put songs forward; which make a mix, and in what
// order, is decided from what you like and listen to. An artist you like or play: up; one put forward
// by more than one platform: up; a genre you listen to: up; one you keep skipping: down; a little
// chance, so a mix made again differs; at most two by one artist near the top.
struct Taste { artists: HashMap<String, f64>, genres: HashMap<String, f64>, top_genre: f64, skips: HashMap<String, f64> }

static TASTE: std::sync::Mutex<Option<Taste>> = std::sync::Mutex::new(None);
const SKIPS_KEEP: u64 = 90 * 86_400;

fn skips_file() -> Option<std::path::PathBuf> {
    core::data_dir().ok().map(|d| d.join("state").join("native-skips.json"))
}

fn skips_load() -> Vec<(String, u64)> {
    let now = core::now_secs();
    let v: Value = skips_file().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    v.as_array().into_iter().flatten()
        .filter_map(|x| Some((x["a"].as_str()?.to_string(), x["ts"].as_u64()?)))
        .filter(|(_, ts)| now.saturating_sub(*ts) < SKIPS_KEEP)
        .collect()
}

/// A song skipped past (Next, a media key) after a few seconds but before it counts as a play (30 s,
/// or half of it): its artist noted, for Discover (kept 90 days)
pub fn note_skip(t: &Track, pos_ms: u64, dur_ms: u64) {
    let counted = if dur_ms > 0 { (dur_ms / 2).min(30_000) } else { 30_000 };
    if t.is_mix() || pos_ms < 3000 || pos_ms >= counted { return; }
    let a = core::ranking::artist_key(&first_artist(t));
    if a.is_empty() { return; }
    let mut list = skips_load();
    list.push((a, core::now_secs()));
    let start = list.len().saturating_sub(2000);
    let v: Vec<Value> = list[start..].iter().map(|(a, ts)| serde_json::json!({ "a": a, "ts": ts })).collect();
    if let Some(p) = skips_file() {
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        let _ = std::fs::write(p, Value::Array(v).to_string());
    }
}

fn taste_set(input: &Input) {
    let mut artists: HashMap<String, f64> = HashMap::new();
    let mut genres: HashMap<String, f64> = HashMap::new();
    let add = |m: &mut HashMap<String, f64>, k: String, w: f64| { if !k.is_empty() { *m.entry(k).or_default() += w; } };
    for t in input.library.iter().chain(&input.favourites).filter(|t| !t.is_mix()) {
        add(&mut artists, core::ranking::artist_key(&first_artist(t)), 2.0);
        add(&mut genres, core::ranking::artist_key(&t.genre), 2.0);
    }
    for (artist, _, genre) in &input.plays {
        add(&mut artists, core::ranking::artist_key(artist.split(',').next().unwrap_or("")), 1.0);
        add(&mut genres, core::ranking::artist_key(genre), 1.0);
    }
    let mut skips: HashMap<String, f64> = HashMap::new();
    for (a, _) in skips_load() { add(&mut skips, a, 1.0); }
    let top_genre = genres.values().cloned().fold(1.0, f64::max);
    *TASTE.lock().unwrap() = Some(Taste { artists, genres, top_genre, skips });
}

/// The platforms' lists (one each) made into one: best for you first, at most two by one artist until
/// the rest have had their turn
fn taste_pick(lists: Vec<Vec<Track>>) -> Vec<Track> {
    let key = |t: &Track| core::ranking::artist_key(&first_artist(t));
    let mut votes: HashMap<String, f64> = HashMap::new();
    for l in &lists {
        let seen: std::collections::HashSet<String> = l.iter().map(key).collect();
        for a in seen { *votes.entry(a).or_default() += 1.0; }
    }
    let mut x = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(7) | 1;
    let mut chance = move || { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x % 10_000) as f64 / 10_000.0 };
    let guard = TASTE.lock().unwrap();
    let mut scored: Vec<(f64, Track)> = lists.into_iter().flatten().map(|t| {
        let a = key(&t);
        let mut s = 1.0 + 0.6 * (votes.get(&a).copied().unwrap_or(1.0) - 1.0).max(0.0);
        if let Some(p) = guard.as_ref() {
            let w = p.artists.get(&a).copied().unwrap_or(0.0);
            if w > 0.0 { s += 1.2 * (1.0 + w).log2(); }
            let g = p.genres.get(&core::ranking::artist_key(&t.genre)).copied().unwrap_or(0.0);
            if g > 0.0 { s += 0.8 * g / p.top_genre; }
            s /= 1.0 + 0.5 * p.skips.get(&a).copied().unwrap_or(0.0);
        }
        (s * (0.85 + chance() * 0.3), t)
    }).collect();
    drop(guard);
    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
    let mut per: HashMap<String, usize> = HashMap::new();
    let (mut first, mut later) = (Vec::new(), Vec::new());
    for (_, t) in scored {
        let n = per.entry(key(&t)).or_default();
        *n += 1;
        if *n <= 2 { first.push(t) } else { later.push(t) }
    }
    first.extend(later);
    first
}

pub async fn fresh_for(crew: &[Seed], sc_seeded: bool, input_flags: (bool, bool, bool), liked: &Liked, only: &str) -> Vec<Track> {
    let on = |p: &str| only.is_empty() || only == p;
    let (catalog, youtube, soundcloud) = input_flags;
    let (catalog, youtube, soundcloud) = (catalog && on("deezer"), youtube && on("youtube"), soundcloud && on("soundcloud"));
    let sc = async {
        if !soundcloud { return Vec::new(); }
        let mut seeds: Vec<Track> = crew.iter().flat_map(|a| a.sc_likes.iter().cloned()).collect();
        crate::queue::shuffle_in_place(&mut seeds);
        let mut out = Vec::new();
        // (SoundCloud only, and nothing of theirs liked there: the crew found on SoundCloud first)
        if seeds.is_empty() && only == "soundcloud" {
            for a in crew.iter().take(2) { seeds.extend(crate::sources::sc_search(&a.name, 3).await); }
        }
        for t in seeds.into_iter().take(4) { out.extend(crate::sources::related(&t).await); }
        out
    };
    // (Spotify picked: its songs whether or not you have Premium; they're what you asked for)
    let sp_on = if only == "spotify" { core::spotify::spotify_signed_in() } else { only.is_empty() && spotify_fresh() };
    let sp = async {
        if !sp_on { return Vec::new(); }
        let Some(first) = crew.first() else { return Vec::new() };
        let mut names = crate::sources::similar_artists(&first.name, 10).await;
        crate::queue::shuffle_in_place(&mut names);
        names.truncate(3);
        names.extend(crew.iter().map(|a| a.name.clone()));
        let mut out = Vec::new();
        for n in names { out.extend(crate::sources::sp_search(&format!("artist:\"{}\"", n.replace('"', ""))).await); }
        out
    };
    let cat = async {
        // (Deezer's: for mixes not seeded by SoundCloud, or with Spotify on but not searched)
        if !catalog || (only.is_empty() && sc_seeded && (sp_on || !SPOTIFY_ON.load(std::sync::atomic::Ordering::Relaxed))) { return Vec::new(); }
        let mut lists = Vec::new();
        for a in crew.iter().take(3) { lists.push(similar_tracks(&a.name).await); }
        crate::sources::interleave(lists)
    };
    let yt = async {
        if !youtube { return Vec::new(); }
        match crew.first() {
            Some(a) => match core::youtube::search(&a.name).await.ok().and_then(|l| l.into_iter().next()) {
                Some(first) => core::youtube::radio(&first.id).await.map(|l| l.iter().map(Track::youtube).collect()).unwrap_or_default(),
                None => Vec::new(),
            },
            None => Vec::new(),
        }
    };
    let (a, b, c, d) = tokio::join!(sc, cat, yt, sp);
    let crew_keys: Vec<&str> = crew.iter().map(|s| s.key.as_str()).collect();
    let keep = |t: &Track| !t.is_mix() && !liked.has(t)
        // (the crew's own songs come in as the familiar ones, not as new)
        && (sc_seeded || !crew_keys.contains(&core::ranking::artist_key(&first_artist(t)).as_str()));
    // (the platforms put songs forward; which make it, and in what order, is yours)
    taste_pick([a, d, c, b].into_iter().map(|l| l.into_iter().filter(|t| keep(t)).collect()).collect())
}

/// A mix's or a station's tracks: mostly new music, with what you know of theirs woven in (two new
/// for each one known); a station with nothing of theirs known starts with a few of their best known
pub async fn crew_tracks(crew: &[Seed], station: bool, sc_seeded: bool, flags: (bool, bool, bool), liked: &Liked, only: &str) -> Vec<Track> {
    let mut familiar: Vec<Track> = crew.iter().flat_map(|a| a.sc_likes.iter().chain(&a.known).cloned()).collect();
    // (one platform picked: only what you know of theirs on it)
    if !only.is_empty() { familiar.retain(|t| t.plat() == only); }
    crate::queue::shuffle_in_place(&mut familiar);
    familiar.truncate(if station { 4 } else { 12 });
    if station && familiar.is_empty() && flags.0 && (only.is_empty() || only == "deezer") {
        if let Some(a) = crew.first() { familiar = artist_top(&a.name, 4).await; }
    }
    let fresh = fresh_for(crew, sc_seeded, flags, liked, only).await;
    let mut out = Vec::new();
    if station { out.extend(familiar.iter().cloned()); }
    let (mut i, mut k) = (0, 0);
    while i < fresh.len() || (!station && k < familiar.len()) {
        if i < fresh.len() { out.push(fresh[i].clone()); i += 1; }
        if i < fresh.len() { out.push(fresh[i].clone()); i += 1; }
        if !station && k < familiar.len() { out.push(familiar[k].clone()); k += 1; }
    }
    let mut seen = std::collections::HashSet::new();
    out.retain(|t| seen.insert(t.key.clone()));
    out.truncate(60);
    out
}

/// Discover's language (the web app's recLang, English unless picked): its shelves and its mixes
static LANG: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Spotify on (Settings: its switch) for Discover's mixes, as they were when Discover was made
static SPOTIFY_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Spotify's part of a mix (the web app's spSimilarTracks and spArtistTracks): its songs by the first
/// artist's like (from Last.fm) and by the crew, searched, with Premium only (a free account's play from
/// YouTube Music anyway, and the search's allowance is shared: Deezer's stand in then)
fn spotify_fresh() -> bool {
    SPOTIFY_ON.load(std::sync::atomic::Ordering::Relaxed) && core::spotify::spotify_signed_in() && core::spotify_engine::spe_premium() == Some(true) && !core::spotify_engine::spe_refused()
}

pub fn lang_of(prefs: &Value) -> String {
    prefs["recLang"].as_str().unwrap_or("en").to_string()
}

/// (the prefs Hidden & Not Recommended reads, as they were when Discover was made)
static HIDE: std::sync::Mutex<Value> = std::sync::Mutex::new(Value::Null);

fn lang_keep(list: Vec<Track>) -> Vec<Track> {
    let want = LANG.lock().unwrap().clone();
    let hide = HIDE.lock().unwrap().clone();
    let list: Vec<Track> = list.into_iter().filter(|t| crate::hide::rec_ok(&hide, t) && !crate::hide::no_version(&hide, t)).collect();
    crate::lang::filter(list, if want.is_empty() { "en" } else { &want })
}

/// Hidden & Not Recommended changed: what's made from now on leaves it out
pub fn hide_set(prefs: &Value) { *HIDE.lock().unwrap() = prefs.clone(); }

/// What a tile opens or plays
pub async fn mix_tracks(m: &Mix, flags: (bool, bool, bool), liked: &Liked) -> Vec<Track> {
    lang_keep(mix_tracks_any(m, flags, liked).await)
}

async fn mix_tracks_any(m: &Mix, flags: (bool, bool, bool), liked: &Liked) -> Vec<Track> {
    match &m.how {
        How::Crew(crew, station, only) => {
            let sc_seeded = crew.iter().any(|a| !a.sc_likes.is_empty());
            crew_tracks(crew, *station, sc_seeded, flags, liked, only).await
        }
        How::Like(t, plat) => {
            let list = match *plat {
                "soundcloud" => crate::sources::autoplay_soundcloud(t, None).await,
                "spotify" => crate::sources::autoplay_spotify(t).await,
                "youtube" => crate::sources::autoplay_youtube(t).await,
                _ => similar_tracks(&first_artist(t)).await,
            };
            let mut seen = std::collections::HashSet::new();
            list.into_iter().filter(|x| !x.is_mix() && !liked.has(x) && x.key != t.key && seen.insert(x.key.clone())).take(60).collect()
        }
        How::Blend(_) => Vec::new(),
        How::Playlist(plat, id) => match *plat {
            "youtube" => core::youtube::playlist(id).await.map(|l| l.iter().map(Track::youtube).collect()).unwrap_or_default(),
            _ => crate::sources::playlist_tracks(&crate::sources::Playlist { plat, id: id.clone(), title: String::new(), tracks: None, own: false }).await.into_iter().take(200).collect(),
        },
        How::Genre(name) => subgenre_tracks(name).await,
        How::Sub(name) => subgenre_tracks(name).await,
        How::Album(id) => album_tracks(*id).await,
        How::Spotify(uri) => core::spotify_engine::spe_playlist(uri.clone()).await.ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().filter_map(Track::spotify).take(200).collect(),
        How::Remix(pool, genres) => remix_tracks(pool, genres, liked, &Default::default()).await,
    }
}

// ---------- Remix My Library ----------
/// Words that say a track is a remix or a cover of a song (not a radio edit or the song itself)
const REMIX_WORDS: [&str; 8] = ["remix", "cover", "bootleg", "flip", "rework", "vip", "covered by", "mashup"];

/// Lowercase, letters and digits only, one space between words
fn plain(s: &str) -> String {
    s.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a title says it's a remix or cover ("Song (Someone Remix)", "Song - Acoustic Cover")
pub fn says_remix(title: &str) -> bool {
    let t = format!(" {} ", plain(title));
    REMIX_WORDS.iter().any(|w| [format!(" {w} "), format!(" {w}s "), format!(" {w}es ")].iter().any(|x| t.contains(x.as_str())))
}

/// A song's own name, without what's in brackets or after " - " ("Song (feat. X) - Radio Edit" as "song")
fn song_name(title: &str) -> String {
    let mut t = title.to_string();
    for (a, b) in [('(', ')'), ('[', ']')] {
        while let (Some(i), Some(j)) = (t.find(a), t.find(b)) { if j > i { t.replace_range(i..=j, " "); } else { break; } }
    }
    let t = t.split(" - ").next().unwrap_or(&t).to_string();
    plain(&t)
}

/// A found track is a remix or cover of this song: it's named for it, says it's a remix or cover, and
/// isn't the song itself
pub fn remix_of(song: &Track, found: &Track) -> bool {
    let name = song_name(&song.title);
    if name.chars().count() < 2 || found.key == song.key || found.is_mix() || !says_remix(&found.title) { return false; }
    // (its own title only, never the credit in its brackets: "London Song (Genesis Owusu Remix)" isn't a remix of
    // "Genesis"; one side of " - " is often the artist, so either side can be the song's name, with only remix or
    // featuring words after it)
    let mut t = found.title.clone();
    for (a, b) in [('(', ')'), ('[', ']')] {
        while let (Some(i), Some(j)) = (t.find(a), t.find(b)) { if j > i { t.replace_range(i..=j, " - "); } else { break; } }
    }
    t.split(" - ").map(plain).any(|part| {
        if part == name { return true; }
        let Some(rest) = part.strip_prefix(&format!("{name} ")) else { return false };
        says_remix(rest) || ["feat ", "ft ", "featuring ", "with "].iter().any(|w| rest.starts_with(w))
    })
}

/// What a found track says about itself, as its platform gives it (before its title is tidied)
#[derive(Default)]
struct Says { title: String, by: Vec<String>, album: String, about: String, /// who it's by is its artists (a song's entry), not whoever put it up
    artists: bool }

impl Says {
    fn soundcloud(v: &Value) -> Says {
        let s = |v: &Value| v.as_str().unwrap_or("").to_string();
        Says { title: s(&v["title"]), by: vec![s(&v["metadata_artist"]), s(&v["user"]["username"])], album: String::new(), about: s(&v["description"]), artists: false }
    }
    fn youtube(t: &core::youtube::YtTrack, artists: bool) -> Says { Says { title: t.title.clone(), by: vec![t.artists.clone()], album: t.album.clone(), about: String::new(), artists } }
}

/// Words alone, however they're written ("Tiësto & X" as "tiesto and x"), a space at each end
fn folded(s: &str) -> String {
    let words: Vec<String> = s.replace('&', " and ").replace(['\'', '\u{2019}'], "").split(|c: char| !c.is_alphanumeric()).map(core::ranking::artist_key).filter(|w| !w.is_empty()).collect();
    format!(" {} ", words.join(" "))
}

/// A song's artists ("A, B feat. C" as A, B and C; "Above & Beyond" stays one name)
fn artists_of(song: &Track) -> Vec<String> {
    static BETWEEN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| regex::Regex::new(r"(?i)\s*[,;/]\s*|\s+(?:x|vs\.?|feat\.?|ft\.?|featuring)\s+").unwrap());
    BETWEEN.split(&song.artist).map(str::trim).filter(|a| core::ranking::artist_key(a).chars().count() >= 2).map(String::from).collect()
}

/// Whether these words name one of them: the whole name, or both of an "A & B" wherever they are
fn names(text: &str, who: &[String]) -> bool {
    who.iter().any(|a| {
        let whole = folded(a);
        let whole = whole.strip_prefix(" the ").map(|r| format!(" {r}")).unwrap_or(whole);
        text.contains(&whole) || (a.contains('&') && a.split('&').map(folded).all(|p| p.trim().chars().count() >= 3 && text.contains(&p)))
    })
}

/// A title with its brackets and dashes all as " - "
fn parted(title: &str) -> String { title.replace([')', ']', '(', '['], " - ").replace(" \u{2013} ", " - ").replace(" \u{2014} ", " - ") }

/// Words with a remixer's name
const MADE: [&str; 6] = [" remix ", " flip ", " bootleg ", " rework ", " edit ", " vip "];

/// Whether what a found track says about itself names the song's artist as whose song it is: in its title,
/// in who it's by, in its album, or in a line of its description about the song ("Original by X"). A remix by that artist of
/// somebody else's song of the same name isn't it, and nor is a thank-you or a list of who plays it
fn by_them(song: &Track, says: &Says) -> bool {
    let who = artists_of(song);
    let name = folded(&song_name(&song.title));
    if who.is_empty() { return false; }
    // (the title in parts: what's in brackets, and either side of " - "; "(X Remix)" says who remixed it, not whose song it is)
    let title = parted(&says.title);
    let (mut theirs, mut remixed) = (false, false);
    for part in title.split(" - ").map(folded) {
        if !names(&part, &who) { continue; }
        if MADE.iter().any(|w| part.contains(w)) && !part.contains(&name) { remixed = true; } else { theirs = true; }
    }
    if theirs { return true; }
    // (a username with no spaces in it, "alanwalker" or "AlanWalkerVEVO", too)
    let credited = says.by.iter().chain([&says.album]).any(|b| names(&folded(b), &who)) || says.by.iter().any(|b| {
        let b = core::ranking::artist_key(b);
        who.iter().any(|a| { let a = core::ranking::artist_key(a); a.chars().count() >= 5 && ["", "official", "music", "vevo", "topic", "tv"].iter().any(|end| b == format!("{a}{end}")) })
    });
    if credited && !remixed { return true; }
    // (its description, a line or sentence at a time)
    const ABOUT: [&str; 14] = [" original ", " originally ", " by ", " cover ", " covering ", " covered ", " credit ", " credits ", " artist ", " vocals ", " rights ", " composer ", " written ", " song "];
    const MAKERS: [&str; 14] = ["remix", "remixed", "flip", "flipped", "bootleg", "edit", "edited", "prod", "produced", "mixed", "mastered", "artwork", "art", "video"];
    says.about.split(['\n', '\r']).flat_map(|l| l.split(". ")).take(80).any(|line| {
        let mut l = folded(line);
        for w in MAKERS { l = l.replace(&format!(" {w} by "), &format!(" {w}by ")); }
        if !names(&l, &who) { return false; }
        // ("remix by X", "X remix": who made this one)
        let made = who.iter().any(|a| { let a = folded(a); let a = a.trim(); MAKERS.iter().any(|w| l.contains(&format!(" {w}by {a} "))) || MADE.iter().any(|w| l.contains(&format!(" {a}{w}"))) });
        !made && (l.contains(&name) || ABOUT.iter().any(|w| l.contains(w)))
    })
}

/// A video that isn't one to listen to: someone playing along, a lesson, or a clip a minute long
fn not_a_listen(title: &str, ms: u64) -> bool {
    const NOT: [&str; 17] = ["drum cover", "drums cover", "drumcam", "bass cover", "guitar cover", "keyboard cover", "karaoke", "tutorial", "lesson", "how to play", "play along", "reaction", "shorts", "fyp", "tiktok", "viral", "slowed"];
    let t = folded(title);
    NOT.iter().any(|w| t.contains(&format!(" {w} "))) || title.matches('#').count() >= 2 || (ms > 0 && ms < 90_000)
}

/// A light show on a launchpad (or the like) as the song plays: one to watch, hardly different to hear
fn light_show(title: &str, song: &str) -> bool {
    let (t, s) = (folded(title), folded(song));
    [" launchpad ", " unipad ", " midi fighter ", " light show ", " lightshow "].iter().any(|w| t.contains(w) && !s.contains(w))
}

/// Who else has a well-known song of this name, if this one's clearly the song people mean by it (None: it isn't). From
/// how much each is played on Deezer, every artist's own: a remix of Eminem's "Without Me" often doesn't name him
fn well_known(song: &Track, list: &[(String, String, u64)]) -> Option<Vec<String>> {
    let name = folded(&song_name(&song.title));
    let who = artists_of(song);
    let (mut theirs, mut rest) = (0, HashMap::<String, u64>::new());
    for (title, artist, rank) in list {
        if folded(&song_name(title)) != name || says_remix(title) { continue; }
        if names(&folded(artist), &who) { theirs = theirs.max(*rank); } else { let r = rest.entry(artist.clone()).or_default(); *r = (*r).max(*rank); }
    }
    let next = rest.values().copied().max().unwrap_or(0);
    (theirs >= 600_000 && next * 10 <= theirs * 9).then(|| rest.into_iter().filter(|x| x.1 >= 200_000).map(|x| x.0).collect())
}

/// The same, asked of Deezer (once for each song, while OmniPulse is open)
async fn well_known_song(song: &Track) -> Option<Vec<String>> {
    static KNOWN: std::sync::LazyLock<std::sync::Mutex<HashMap<String, Option<Vec<String>>>>> = std::sync::LazyLock::new(Default::default);
    if let Some(k) = KNOWN.lock().ok().and_then(|m| m.get(&song.key).cloned()) { return k; }
    let v = dz_now(&format!("/search?limit=100&q={}", crate::sources::urlencode(&song_name(&song.title)))).await;
    // (not reached: not known for now, and asked again next time)
    let list: Vec<(String, String, u64)> = v["data"].as_array()?.iter().map(|t| (t["title"].as_str().unwrap_or("").to_string(), t["artist"]["name"].as_str().unwrap_or("").to_string(), t["rank"].as_u64().unwrap_or(0))).collect();
    let k = well_known(song, &list);
    if let Ok(mut m) = KNOWN.lock() { m.insert(song.key.clone(), k.clone()); }
    k
}

/// Whether a found track points to somebody else's song of the same name: one of `others` named as whose it is, another
/// artist in front of the title, or (a song's entry) artists who aren't the remixer
fn someone_elses(song: &Track, says: &Says, others: &[String]) -> bool {
    if others.iter().any(|o| by_them(&Track { artist: o.clone(), ..song.clone() }, says)) { return true; }
    let key = core::ranking::artist_key;
    let name = folded(&song_name(&song.title));
    let title = parted(&says.title);
    let parts: Vec<&str> = title.split(" - ").map(str::trim).filter(|p| !p.is_empty()).collect();
    let made: String = parts.iter().filter(|p| { let f = folded(p); MADE.iter().any(|w| f.contains(w)) && !f.contains(&name) }).map(|p| key(p)).collect();
    let by: Vec<String> = says.by.iter().flat_map(|b| b.split([',', '&'])).map(key).filter(|b| !b.is_empty()).collect();
    let (lead, next) = (parts.first().copied().unwrap_or(""), parts.get(1).copied().unwrap_or(""));
    // ("Someone - Home (X Remix)": Someone's, unless they're who remixed it or put it up)
    if !folded(lead).contains(&name) && folded(next).starts_with(&name) {
        let l = key(lead);
        if !made.contains(&l) && !by.iter().any(|b| b.contains(&l) || l.contains(b.as_str())) { return true; }
    }
    // ("Home (X Remix)" by Someone)
    let credit: String = MADE.iter().fold(made.clone(), |m, w| m.replace(w.trim(), ""));
    says.artists && !credit.is_empty() && !by.iter().any(|b| made.contains(b.as_str()))
}

/// The songs the last few batches of Remix My Library were made from: a new batch starts from others
static REMIX_USED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// The songs Remix My Library picks from: your liked originals (not remixes or covers themselves), those in
/// the genres you like first, each group shuffled; and those genres (picked for Discover, then your likes' own)
pub fn remix_pool(library: &[Track], prefs: &Value) -> (Vec<Track>, Vec<String>) {
    let mut genres: Vec<String> = taste_genres(prefs).iter().chain(taste_subgenres(prefs).iter()).map(|g| plain(g)).collect();
    let mut counts: HashMap<String, usize> = HashMap::new();
    for t in library { let g = plain(&t.genre); if !g.is_empty() { *counts.entry(g).or_default() += 1; } }
    let mut by: Vec<(String, usize)> = counts.into_iter().collect();
    by.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    // (a genre you like: one a real share of your likes are in, not one song's)
    let tagged: usize = by.iter().map(|x| x.1).sum();
    let least = (tagged / 20).max(2);
    for (g, _) in by.into_iter().filter(|x| x.1 >= least).take(6) { if !genres.contains(&g) { genres.push(g); } }
    let originals = library.iter().filter(|t| t.plat() != "local" && !t.is_mix() && !says_remix(&t.title) && song_name(&t.title).chars().count() >= 2);
    let (mut fits, mut rest): (Vec<Track>, Vec<Track>) = originals.cloned().partition(|t| genre_fits(&t.genre, &genres));
    crate::queue::shuffle_in_place(&mut fits);
    crate::queue::shuffle_in_place(&mut rest);
    fits.extend(rest);
    fits.truncate(400);
    (fits, genres)
}

/// A track's genre is among these ("Melodic Dubstep" fits "dubstep")
fn genre_fits(genre: &str, genres: &[String]) -> bool {
    let g = plain(genre);
    !g.is_empty() && genres.iter().any(|x| g == *x || g.contains(x.as_str()) || x.contains(g.as_str()))
}

/// Remix My Library's tracks: songs taken from the pool (mostly from its front, the genres you like, with
/// some from further on), each looked up on SoundCloud and YouTube Music; one or two remixes or covers of
/// each, those in the genres you like first, none you've liked already
async fn remix_tracks(pool: &[Track], genres: &[String], liked: &Liked, avoid: &std::collections::HashSet<String>) -> Vec<Track> {
    if pool.is_empty() { return Vec::new(); }
    // (songs not used in the last few batches first; only when they run out, the ones used longest ago)
    let used: Vec<String> = REMIX_USED.lock().map(|u| u.clone()).unwrap_or_default();
    let (mut fresh, mut stale): (Vec<Track>, Vec<Track>) = pool.iter().cloned().partition(|t| !used.contains(&t.key));
    fresh.truncate(60);
    crate::queue::shuffle_in_place(&mut fresh);
    stale.sort_by_key(|t| used.iter().position(|k| *k == t.key).unwrap_or(0));
    let mut seeds: Vec<Track> = fresh.into_iter().chain(stale).collect();
    // (each song once, though you have it from two places: one remix of a song in a batch)
    let mut once: Vec<(String, Vec<String>)> = Vec::new();
    seeds.retain(|t| {
        let (n, by) = (folded(&song_name(&t.title)), artists_of(t));
        if once.iter().any(|(o, b)| *o == n && (by.is_empty() || b.is_empty() || b.iter().any(|x| by.contains(x)))) { return false; }
        once.push((n, by));
        true
    });
    seeds.truncate(48);
    let mut done = 0;
    let sc = core::soundcloud::signed_in();
    let mut found: Vec<Vec<Track>> = Vec::new();
    for chunk in seeds.chunks(8) {
        done += chunk.len();
        let got = futures_util::future::join_all(chunk.iter().map(|song| async move {
            // (whose song it is, in both searches, and then checked of each one found: plenty of songs share a name)
            let artist = artists_of(song).into_iter().next().unwrap_or_default();
            let name = song_name(&song.title);
            let q = format!("{artist} {name} remix");
            let qc = format!("{artist} {name} cover");
            let yt = |l: Result<Vec<core::youtube::YtTrack>, String>, songs: bool| l.unwrap_or_default().iter().map(|y| (Track::youtube(y), Says::youtube(y, songs))).collect::<Vec<_>>();
            let (a, b, c) = tokio::join!(
                async { if sc { crate::sources::sc_search_raw(&q, 40).await.into_iter().map(|(t, v)| { let s = Says::soundcloud(&v); (t, s) }).collect() } else { Vec::new() } },
                async { yt(core::youtube::search(&q).await, true) },
                // (videos: a cover's title there says whose song it is, where its entry as a song often doesn't)
                async { yt(core::youtube::search_videos(&qc).await, false).into_iter().filter(|(t, s)| !not_a_listen(&s.title, t.ms)).collect::<Vec<_>>() },
            );
            let (mut hits, mut asked): (Vec<Track>, Option<Option<Vec<String>>>) = (Vec::new(), None);
            for (f, says) in a.into_iter().chain(b).chain(c) {
                if !remix_of(song, &f) || light_show(&says.title, &song.title) || light_show(&f.title, &song.title) || liked.has(&f) || avoid.contains(&f.key) { continue; }
                // (it says it's theirs; or it names nobody else, and theirs is the song people mean by that name)
                let sure = by_them(song, &says) || {
                    if asked.is_none() { asked = Some(well_known_song(song).await); }
                    asked.as_ref().and_then(|k| k.as_ref()).is_some_and(|others| !someone_elses(song, &says, others))
                };
                if std::env::var_os("OMNIPULSE_SELFTEST").is_some() { println!("remix: {} | {} - {} <= {} | {} | {}", if sure { "KEEP" } else { "drop" }, song.artist, song.title, says.title, says.by.join(" / "), f.plat()); }
                if sure { hits.push(f); }
            }
            // (the genres you like first, then the most played)
            hits.sort_by(|x, y| genre_fits(&y.genre, genres).cmp(&genre_fits(&x.genre, genres)).then(y.plays.cmp(&x.plays)));
            // (one for each song; a cover only when nobody has remixed it)
            hits.sort_by_key(|h| { let t = folded(&h.title); t.contains(" cover") && !MADE.iter().any(|w| t.contains(w)) });
            hits.truncate(1);
            hits
        })).await;
        found.extend(got);
        if found.iter().map(|l| l.len()).sum::<usize>() >= 30 { break; }
    }
    // (only the songs looked at are used up)
    seeds.truncate(done);
    if let Ok(mut u) = REMIX_USED.lock() {
        u.retain(|k| !seeds.iter().any(|t| t.key == *k));
        u.extend(seeds.iter().map(|t| t.key.clone()));
        let over = u.len().saturating_sub(pool.len().saturating_sub(12).max(24).min(96));
        u.drain(..over);
    }
    let mut out = crate::sources::interleave(found);
    let mut seen = std::collections::HashSet::new();
    out.retain(|t| seen.insert(t.key.clone()));
    out.truncate(50);
    out
}

// ---------- the shelves ----------
const RELEASE_DAYS: u64 = 45;

fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    civil(secs / 86_400)
}

/// A day number (since 1970) as YYYY-MM-DD
fn civil(days: u64) -> String {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

fn days_ago(n: u64) -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    civil((secs / 86_400).saturating_sub(n))
}

/// Albums and singles from the last few weeks by the artists you listen to most (Deezer's), newest first
async fn new_releases(names: Vec<String>) -> Vec<(String, Mix)> {
    let since = days_ago(RELEASE_DAYS);
    let today = today();
    let mut out: Vec<(String, Mix)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for name in names.into_iter().take(30) {
        let Some((id, _)) = dz_artist(&name).await else { continue };
        let v = dz(&format!("/artist/{id}/albums?limit=10")).await;
        for a in v["data"].as_array().into_iter().flatten() {
            let date = a["release_date"].as_str().unwrap_or("");
            let Some(aid) = a["id"].as_u64() else { continue };
            if date < since.as_str() || date > today.as_str() || !seen.insert(aid) { continue; }
            let kind = match a["record_type"].as_str().unwrap_or("album") { "single" => "Single", "ep" => "EP", _ => "Album" };
            out.push((date.to_string(), Mix {
                title: a["title"].as_str().unwrap_or("").to_string(),
                sub: format!("{name} · {}{date}", if kind == "Album" { String::new() } else { format!("{kind} · ") }),
                art: a["cover_big"].as_str().unwrap_or("").to_string(),
                plat: "deezer",
                desc: format!("{kind} by {name}, out {date}."),
                how: How::Album(aid),
            }));
        }
    }
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

/// The artists most often in each picked genre's chart, the genres taking turns (Deezer's own genre
/// artist lists are the overall chart for every genre)
async fn taste_artists(genres: &[String]) -> Vec<Seed> {
    let mut lists = Vec::new();
    for g in genres {
        let Some(id) = taste_id(g) else { continue };
        let v = dz(&format!("/chart/{id}/tracks?limit=50")).await;
        let mut by: Vec<(usize, Seed)> = Vec::new();
        for t in v["data"].as_array().into_iter().flatten() {
            let Some(name) = t["artist"]["name"].as_str() else { continue };
            let k = core::ranking::artist_key(name);
            match by.iter_mut().find(|(_, s)| s.key == k) {
                Some(e) => e.0 += 1,
                None => by.push((1, Seed { key: k, name: name.to_string(), art: t["artist"]["picture_big"].as_str().unwrap_or("").to_string(), genre: g.clone(), ..Default::default() })),
            }
        }
        by.sort_by_key(|(n, _)| std::cmp::Reverse(*n));
        lists.push(by.into_iter().take(8).map(|(_, s)| s).collect::<Vec<_>>());
    }
    let mut out: Vec<Seed> = Vec::new();
    for i in 0..8 {
        for l in &lists {
            if let Some(s) = l.get(i) {
                if !out.iter().any(|o| o.key == s.key) { out.push(s.clone()); }
            }
        }
    }
    out
}

async fn popular_artists() -> Vec<Seed> {
    dz("/chart/0/artists?limit=20").await["data"].as_array().into_iter().flatten().filter_map(|x| {
        let name = x["name"].as_str()?;
        Some(Seed { key: core::ranking::artist_key(name), name: name.to_string(), art: x["picture_big"].as_str().unwrap_or("").to_string(), ..Default::default() })
    }).collect()
}

fn station(s: &Seed, flags_cat: bool, sc_seeded: bool) -> Item {
    let plat = if !s.sc_likes.is_empty() { "soundcloud" } else if flags_cat && !sc_seeded { "deezer" } else { "youtube" };
    Item::Mix(Mix {
        title: s.name.clone(),
        sub: if !s.genre.is_empty() { format!("{} station", s.genre) } else if s.score == 0.0 { "Popular right now".into() } else { "Artist station".into() },
        art: s.art.clone(),
        plat,
        desc: format!("Music like {}.", s.name),
        how: How::Crew(vec![s.clone()], true, ""),
    })
}

/// Spotify's own mixes (the web app's spotifyMadeForYou): its "Made For You" category, else a search for
/// your Daily Mixes; read with the playback sign-in's token (a developer app's can't see them). The
/// Daily Mixes in order, then the rest (Discover Weekly, Release Radar, ...)
async fn spotify_made_for_you() -> (Vec<Item>, Vec<Item>) {
    if !SPOTIFY_ON.load(std::sync::atomic::Ordering::Relaxed) || !core::spotify_engine::spe_signed_in() { return (Vec::new(), Vec::new()); }
    let spotify_owned = |v: &Value| -> Vec<Value> { v["playlists"]["items"].as_array().cloned().unwrap_or_default().into_iter().filter(|p| p["id"].is_string() && p["owner"]["id"] == "spotify").collect() };
    let daily_re = regex::Regex::new(r"(?i)^daily mix \d+$").unwrap();
    let mut found = core::spotify_engine::spe_web_get("/browse/categories/0JQ5DAt0tbjZptfcdMSKl3/playlists?limit=50".into()).await.map(|v| spotify_owned(&v)).unwrap_or_default();
    if !found.iter().any(|p| daily_re.is_match(p["name"].as_str().unwrap_or(""))) {
        if let Ok(v) = core::spotify_engine::spe_web_get("/search?type=playlist&limit=50&q=Daily%20Mix".into()).await {
            let seen: std::collections::HashSet<String> = found.iter().filter_map(|p| p["id"].as_str().map(String::from)).collect();
            found.extend(spotify_owned(&v).into_iter().filter(|p| daily_re.is_match(p["name"].as_str().unwrap_or("")) && !seen.contains(p["id"].as_str().unwrap_or(""))));
        }
    }
    let tile = |p: &Value| {
        let tidy = regex::Regex::new(r"<[^>]+>").unwrap();
        let desc = tidy.replace_all(p["description"].as_str().unwrap_or(""), "").to_string();
        Item::Mix(Mix {
            title: p["name"].as_str().unwrap_or("").to_string(),
            sub: if desc.is_empty() { "Made by Spotify".into() } else { desc.clone() },
            art: p["images"][0]["url"].as_str().unwrap_or("").to_string(),
            plat: "spotify",
            desc: if desc.is_empty() { "Made for you by Spotify.".into() } else { desc },
            how: How::Spotify(format!("spotify:playlist:{}", p["id"].as_str().unwrap_or(""))),
        })
    };
    let num = |p: &Value| p["name"].as_str().and_then(|n| n.split_whitespace().last()).and_then(|x| x.parse::<u32>().ok()).unwrap_or(99);
    let (mut daily, other): (Vec<Value>, Vec<Value>) = found.into_iter().partition(|p| daily_re.is_match(p["name"].as_str().unwrap_or("")));
    daily.sort_by_key(num);
    (daily.iter().map(tile).collect(), other.iter().map(tile).collect())
}

/// Discover's shelves, in their order
pub async fn build(input: Input) -> Vec<Shelf> {
    your_titles_set(&input.library);
    taste_set(&input);
    *LANG.lock().unwrap() = lang_of(&input.prefs);
    SPOTIFY_ON.store(input.prefs["spOn"].as_bool() != Some(false), std::sync::atomic::Ordering::Relaxed);
    hide_set(&input.prefs);
    let mut shelves = if input.only.is_empty() { build_any(input).await } else { let p = input.only; build_on(input, p).await };
    // (the shelves of songs in Discover's language; one left empty goes)
    for sh in shelves.iter_mut() {
        if !sh.items.iter().any(|i| matches!(i, Item::Track(_))) { continue; }
        let tracks: Vec<Track> = sh.items.iter().filter_map(|i| if let Item::Track(t) = i { Some(t.clone()) } else { None }).collect();
        let kept: std::collections::HashSet<String> = lang_keep(tracks).into_iter().map(|t| t.key).collect();
        sh.items.retain(|i| if let Item::Track(t) = i { kept.contains(&t.key) } else { true });
    }
    shelves.retain(|sh| !sh.items.is_empty());
    shelves
}

/// Remix My Library (its own page, from the Library's REMIX button), if your library has songs enough for it
/// (5 or more)
pub fn remix_mix(library: &[Track], prefs: &Value, plat: &'static str) -> Option<Mix> {
    let (pool, genres) = remix_pool(library, prefs);
    (pool.len() >= 5).then(|| Mix {
        title: "Remix My Library".into(),
        sub: "Remixes and covers".into(),
        art: pool[0].art.clone(),
        plat,
        desc: "Remixes and covers of songs from your library, in the genres you like where it can. A new selection each time you open it.".into(),
        how: How::Remix(pool, genres),
    })
}

async fn build_any(input: Input) -> Vec<Shelf> {
    let liked = Liked::of(&input.library);
    let cold = input.cold();
    let (artists, sc_seeded) = your_artists(&input);
    let mut shelves: Vec<Shelf> = Vec::new();

    // Made for you: Spotify's Daily Mixes, then Your Mix 01-06 (one of your top artists plus two more)
    let (sp_daily, sp_other) = spotify_made_for_you().await;
    crate::loading::done("spotify");
    let mains: Vec<Seed> = artists.iter().take(6).cloned().collect();
    let rest: Vec<Seed> = artists.iter().skip(6).cloned().collect();
    let mixes: Vec<Item> = mains.iter().enumerate().map(|(i, a)| {
        let mut crew = vec![a.clone()];
        crew.extend(rest.iter().skip(i * 2).take(2).cloned());
        let who = format!("{} and more", crew.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "));
        Item::Mix(Mix {
            title: format!("Your Mix {:02}", i + 1),
            sub: who.clone(),
            art: a.art.clone(),
            plat: if sc_seeded { "soundcloud" } else if input.catalog { "deezer" } else { "youtube" },
            desc: format!("{who}: {}, mixed with new ones.", if sc_seeded { "tracks you like" } else { "songs you play" }),
            how: How::Crew(crew, false, ""),
        })
    }).collect();
    let mixes: Vec<Item> = sp_daily.into_iter().chain(mixes).collect();
    // (Remix My Library: its own page now, from the Library's REMIX button)
    if !mixes.is_empty() { shelves.push(Shelf { key: "mixes", title: "Made for you".into(), items: mixes }); }
    // Spotify's other mixes: Discover Weekly, Release Radar, your top mixes...
    if !sp_other.is_empty() { shelves.push(Shelf { key: "spmixes", title: "More mixes from Spotify".into(), items: sp_other }); }

    // Blends: yours, and one to start (with one friend or several)
    shelves.push(Shelf { key: "blends", title: "Mixtapes".into(), items: blend_tiles(&input.prefs) });

    // Artist stations: the next artists you like, a little shuffled each time
    let mut next: Vec<Seed> = artists.iter().skip(6).take(24).cloned().collect();
    crate::queue::shuffle_in_place(&mut next);
    let st: Vec<Item> = next.iter().take(8).map(|s| station(s, input.catalog, sc_seeded)).collect();
    if !st.is_empty() { shelves.push(Shelf { key: "stations", title: "Artist stations".into(), items: st }); }

    let names: Vec<String> = artists.iter().map(|s| s.name.clone()).collect();
    let yours: std::collections::HashSet<String> = artists.iter().map(|s| s.key.clone()).collect();
    let picked = taste_genres(&input.prefs);
    let subs = taste_subgenres(&input.prefs);

    // the rest needs asking: all at once
    let releases = async { if input.catalog && !names.is_empty() { new_releases(names.clone()).await } else { Vec::new() } };
    let followed = async { if input.soundcloud { crate::sources::following_tracks(60).await } else { Vec::new() } };
    let for_you = async {
        if !input.catalog || names.is_empty() { return Vec::new(); }
        let mut seeds = names.iter().take(12).cloned().collect::<Vec<_>>();
        crate::queue::shuffle_in_place(&mut seeds);
        let mut lists = Vec::new();
        for s in seeds.into_iter().take(2) { lists.push(similar_tracks(&s).await); }
        crate::sources::interleave(lists)
    };
    let side = async {
        if !input.catalog || sc_seeded { return (Vec::new(), Vec::new()); }
        if !picked.is_empty() { (taste_artists(&picked).await, Vec::new()) } else { (Vec::new(), popular_artists().await) }
    };
    let top = async { if input.catalog { chart(0).await } else { Vec::new() } };
    let spotlight = async { if input.catalog && cold { chart(132).await } else { Vec::new() } };
    let followed = async { let x = followed.await; crate::loading::done("soundcloud"); x };
    let deezer = async { let x = tokio::join!(releases, for_you, side, top, spotlight); crate::loading::done("deezer"); x };
    let ((releases, for_you, (taste, popular), top, spotlight), followed) = tokio::join!(deezer, followed);

    // New releases: Deezer's albums and singles, and new tracks from who you follow, newest first
    let mut dated: Vec<(String, Item)> = releases.into_iter().map(|(d, m)| (d, Item::Mix(m))).collect();
    for t in followed.into_iter().filter(|t| !t.is_mix() && !liked.has(t)).take(30) { dated.push((t.date.clone(), Item::Track(t))); }
    dated.sort_by(|a, b| b.0.cmp(&a.0));
    if !dated.is_empty() { shelves.push(Shelf { key: "releases", title: "New releases".into(), items: dated.into_iter().map(|(_, i)| i).collect() }); }

    let more: Vec<Item> = for_you.into_iter().filter(|t| !t.is_mix() && !liked.has(t)).take(30).map(Item::Track).collect();
    if !more.is_empty() { shelves.push(Shelf { key: "foryou", title: "New for you".into(), items: more }); }

    let taste: Vec<Item> = taste.into_iter().filter(|s| !yours.contains(&s.key)).take(16).map(|s| station(&s, true, false)).collect();
    if !taste.is_empty() { shelves.push(Shelf { key: "taste", title: "Artists from the genres you like".into(), items: taste }); }
    let popular: Vec<Item> = popular.into_iter().filter(|s| !yours.contains(&s.key)).take(12).map(|s| station(&s, true, false)).collect();
    if !popular.is_empty() { shelves.push(Shelf { key: "popular", title: if cold { "Popular artists to start with".into() } else { "Popular artists".into() }, items: popular }); }

    // Your subgenres, then Trending by genre (the ones you picked first)
    if input.catalog && !subs.is_empty() {
        shelves.push(Shelf { key: "subgenres", title: "Your subgenres".into(), items: subs.iter().map(|g| Item::Mix(Mix {
            title: g.clone(), sub: "Mix".into(), art: String::new(), plat: "deezer", desc: format!("{g}, from what Deezer's playlists of it agree on."), how: How::Sub(g.clone()),
        })).collect() });
    }
    if input.catalog {
        let mut genres: Vec<(String, u64)> = picked.iter().filter(|g| !GENRES.iter().any(|(n, _)| n == g)).filter_map(|g| Some((g.clone(), taste_id(g)?))).collect();
        genres.extend(GENRES.iter().filter(|(n, _)| picked.iter().any(|p| p == n)).map(|(n, id)| (n.to_string(), *id)));
        genres.extend(GENRES.iter().filter(|(n, _)| !picked.iter().any(|p| p == n)).map(|(n, id)| (n.to_string(), *id)));
        shelves.push(Shelf { key: "genres", title: "Trending by genre".into(), items: genres.into_iter().map(|(g, _)| Item::Mix(Mix {
            title: g.clone(), sub: "Trending".into(), art: String::new(), plat: "deezer", desc: format!("Trending {g}, from what Deezer's playlists of it agree on."), how: How::Genre(g.clone()),
        })).collect() });
    }
    let top: Vec<Item> = top.into_iter().filter(|t| !liked.has(t)).take(30).map(Item::Track).collect();
    if !top.is_empty() { shelves.push(Shelf { key: "top", title: "Top songs".into(), items: top }); }
    let spot: Vec<Item> = spotlight.into_iter().filter(|t| !liked.has(t)).take(20).map(Item::Track).collect();
    if !spot.is_empty() { shelves.push(Shelf { key: "spotlight", title: "Pop spotlight".into(), items: spot }); }

    order(&mut shelves, cold);
    shelves
}

/// Your Blends as tiles (who's in each), then Start a Blend
pub fn blend_tiles(prefs: &Value) -> Vec<Item> {
    let mut out: Vec<Item> = prefs["blends"].as_array().into_iter().flatten().filter_map(|b| {
        let code = b["code"].as_str()?.to_string();
        let people: Vec<String> = b["people"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(String::from)).collect();
        Some(Item::Mix(Mix {
            title: b["name"].as_str().unwrap_or("Mixtape").to_string(),
            sub: match people.len() { 0 | 1 => "Just you so far".into(), n => format!("{n} people") },
            art: String::new(), plat: "blend", desc: String::new(), how: How::Blend(code),
        }))
    }).collect();
    out.push(Item::Mix(Mix { title: "Start a Mixtape".into(), sub: "With one friend or several".into(), art: String::new(), plat: "blend", desc: String::new(), how: How::Blend(String::new()) }));
    out
}

// ---------- one platform's Discover (its card picked at the top) ----------
/// The platforms Discover can be made from alone, as (id, name, what you find there)
pub const PLATS: [(&str, &str, &str); 4] = [
    ("soundcloud", "SoundCloud", "New uploads and tracks like yours."),
    ("spotify", "Spotify", "Daily Mixes, Discover Weekly, songs like yours."),
    ("youtube", "YouTube Music", "Radios from your songs and genre playlists."),
    ("deezer", "Deezer", "New releases, charts and trending genres."),
];

/// A platform's own name
pub fn plat_name(p: &str) -> &'static str {
    PLATS.iter().find(|x| x.0 == p).map(|x| x.1).unwrap_or("")
}

/// The genres to look for playlists of: the ones you picked, else the ones your likes there have most
fn genres_for(input: &Input, plat: &str) -> Vec<String> {
    let picked = taste_genres(&input.prefs);
    if !picked.is_empty() { return picked.into_iter().take(4).collect(); }
    let mut n: HashMap<String, usize> = HashMap::new();
    for t in input.library.iter().filter(|t| t.plat() == plat || plat == "youtube" || plat == "spotify") {
        let g = t.genre.trim().to_lowercase();
        if g.len() >= 3 && g.len() <= 24 { *n.entry(g).or_default() += 1; }
    }
    let mut list: Vec<(String, usize)> = n.into_iter().filter(|x| x.1 >= 3).collect();
    list.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    list.into_iter().take(4).map(|x| crate::sources::title_case(&x.0)).collect()
}

/// Playlists for these genres on a platform, a few of each taking turns, as tiles
async fn genre_playlists_on(plat: &'static str, genres: Vec<String>) -> Vec<Item> {
    let mut lists: Vec<Vec<Item>> = Vec::new();
    for g in &genres {
        let found: Vec<Item> = match plat {
            "soundcloud" => crate::sources::sc_playlists(g, 6).await.into_iter().map(|(id, title, by, art)| playlist_tile(plat, id, title, by, art, g)).collect(),
            "youtube" => core::youtube::search_playlists(g).await.unwrap_or_default().into_iter().take(6).map(|p| playlist_tile(plat, p.id, p.title, p.author, p.thumb, g)).collect(),
            "spotify" if core::spotify_engine::spe_signed_in() => {
                let v = core::spotify_engine::spe_web_get(format!("/search?type=playlist&limit=8&q={}", crate::sources::urlencode(g))).await.unwrap_or_default();
                v["playlists"]["items"].as_array().cloned().unwrap_or_default().into_iter().filter(|p| p["id"].is_string()).take(6).map(|p| {
                    playlist_tile(plat, p["id"].as_str().unwrap_or("").into(), p["name"].as_str().unwrap_or("").into(), p["owner"]["display_name"].as_str().unwrap_or("").into(), p["images"][0]["url"].as_str().unwrap_or("").into(), g)
                }).collect()
            }
            _ => Vec::new(),
        };
        lists.push(found);
    }
    // (in Discover's language, and the ones named for their genre first)
    let want = LANG.lock().unwrap().clone();
    for (l, g) in lists.iter_mut().zip(&genres) {
        l.retain(|i| matches!(i, Item::Mix(m) if crate::lang::name_ok(&m.title, if want.is_empty() { "en" } else { &want })));
        let g = g.to_lowercase();
        l.sort_by_key(|i| !matches!(i, Item::Mix(m) if m.title.to_lowercase().contains(&g)));
    }
    let mut out = Vec::new();
    let most = lists.iter().map(|l| l.len()).max().unwrap_or(0);
    for i in 0..most { for l in &lists { if let Some(x) = l.get(i) { out.push(x.clone()); } } }
    out.truncate(16);
    out
}

fn playlist_tile(plat: &'static str, id: String, title: String, by: String, art: String, genre: &str) -> Item {
    Item::Mix(Mix {
        sub: if by.is_empty() { genre.to_string() } else { format!("{genre} \u{b7} {by}") },
        desc: if by.is_empty() { format!("A {genre} playlist on {}.", plat_name(plat)) } else { format!("A {genre} playlist on {}, made by {by}.", plat_name(plat)) },
        title, art, plat, how: How::Playlist(plat, id),
    })
}

/// Discover from one platform: Because You Liked (from your likes there), Your Mixes and stations
/// (their new songs from it alone), what only it has, and playlists for your genres there
async fn build_on(input: Input, plat: &'static str) -> Vec<Shelf> {
    let liked = Liked::of(&input.library);
    let name = plat_name(plat);
    let (artists, sc_seeded) = your_artists(&input);
    let mut shelves: Vec<Shelf> = Vec::new();

    // Because You Liked: ten of your likes there (else anywhere), one each artist
    let mut seeds: Vec<Track> = input.library.iter().filter(|t| t.plat() == plat && !t.is_mix()).take(60).cloned().collect();
    if seeds.len() < 5 { seeds.extend(input.library.iter().filter(|t| t.plat() != plat && t.plat() != "local" && !t.is_mix()).take(60).cloned()); }
    crate::queue::shuffle_in_place(&mut seeds);
    let mut who = std::collections::HashSet::new();
    seeds.retain(|t| who.insert(first_artist(t).to_lowercase()));
    let because: Vec<Item> = seeds.iter().take(10).map(|t| Item::Mix(Mix {
        title: t.title.clone(), sub: t.artist.clone(), art: t.art.clone(), plat,
        desc: format!("Songs like {} by {}, from {name}.", t.title, first_artist(t)),
        how: How::Like(t.clone(), plat),
    })).collect();

    // Your Mixes and stations, from this platform alone
    let mains: Vec<Seed> = artists.iter().take(6).cloned().collect();
    let rest: Vec<Seed> = artists.iter().skip(6).cloned().collect();
    let mixes: Vec<Item> = mains.iter().enumerate().map(|(i, a)| {
        let mut crew = vec![a.clone()];
        crew.extend(rest.iter().skip(i * 2).take(2).cloned());
        let who = format!("{} and more", crew.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", "));
        Item::Mix(Mix { title: format!("Your {name} Mix {:02}", i + 1), sub: who.clone(), art: a.art.clone(), plat, desc: format!("{who}: new songs from {name}, with ones you know."), how: How::Crew(crew, false, plat) })
    }).collect();
    let mut next: Vec<Seed> = artists.iter().skip(6).take(24).cloned().collect();
    crate::queue::shuffle_in_place(&mut next);
    let stations: Vec<Item> = next.iter().take(10).map(|s| Item::Mix(Mix {
        title: s.name.clone(), sub: "Artist station".into(), art: s.art.clone(), plat,
        desc: format!("Music like {}, from {name}.", s.name), how: How::Crew(vec![s.clone()], true, plat),
    })).collect();

    let playlists = genre_playlists_on(plat, genres_for(&input, plat));
    let fresh = |list: Vec<Track>, n: usize| -> Vec<Item> {
        let mut seen = std::collections::HashSet::new();
        list.into_iter().filter(|t| !t.is_mix() && !liked.has(t) && seen.insert(t.key.clone())).take(n).map(Item::Track).collect()
    };
    let mut add = |key: &'static str, title: &str, items: Vec<Item>| if !items.is_empty() { shelves.push(Shelf { key, title: title.into(), items }); };
    match plat {
        "soundcloud" => {
            let (followed, theirs, playlists) = tokio::join!(crate::sources::following_tracks(80), crate::sources::followings_likes(40), playlists);
            crate::loading::done("soundcloud");
            add("releases", "New From Who You Follow", fresh(followed, 30));
            add("because", "Because You Liked", because);
            add("theirs", "Liked by Who You Follow", fresh(theirs, 30));
            if sc_seeded { add("mixes", "Your SoundCloud Mixes", mixes); }
            add("stations", "Artist Stations", stations);
            add("playlists", "Playlists for Your Genres", playlists);
        }
        "spotify" => {
            let ((daily, other), playlists) = tokio::join!(spotify_made_for_you(), playlists);
            crate::loading::done("spotify");
            add("mixes", "Made for You", daily);
            add("spmixes", "More Mixes From Spotify", other);
            add("because", "Because You Liked", because);
            add("yourmixes", "Your Spotify Mixes", mixes);
            add("stations", "Artist Stations", stations);
            add("playlists", "Playlists for Your Genres", playlists);
        }
        "youtube" => {
            let playlists = playlists.await;
            crate::loading::done("youtube");
            add("because", "Radios From Songs You Like", because);
            add("mixes", "Your YouTube Music Mixes", mixes);
            add("stations", "Artist Stations", stations);
            add("playlists", "Playlists for Your Genres", playlists);
        }
        _ => {
            // (Deezer: the feed's own Deezer shelves, without the other platforms')
            drop(playlists);
            SPOTIFY_ON.store(false, std::sync::atomic::Ordering::Relaxed);
            let any = build_any(Input { soundcloud: false, ..input }).await;
            let mut any: Vec<Shelf> = any.into_iter().filter(|s| !matches!(s.key, "mixes" | "spmixes" | "stations")).collect();
            for sh in any.iter_mut() {
                sh.items.retain(|i| match i { Item::Track(t) => t.plat() == "deezer", Item::Mix(m) => m.plat == "deezer" });
            }
            any.retain(|s| !s.items.is_empty());
            // (New releases first, then yours, then the rest)
            let first = any.iter().position(|s| s.key == "releases").map(|i| any.remove(i));
            if let Some(s) = first { add(s.key, &s.title, s.items); }
            add("because", "Because You Liked", because);
            add("yourmixes", "Your Deezer Mixes", mixes);
            add("stations", "Artist Stations", stations);
            for s in any { add(s.key, &s.title, s.items); }
        }
    }
    shelves
}

#[cfg(test)]
mod genre_tests {
    use super::*;
    #[test]
    fn plainly_named_playlists_first_and_only_ones_named_for_it() {
        let found: Vec<(String, u64)> = [("Latin House", 1), ("House Essentials", 2), ("Chill House 2026", 3), ("Party Hits", 4), ("House", 5)].iter().map(|(t, i)| (t.to_string(), *i)).collect();
        assert_eq!(genre_playlists("House", &found), [2, 5, 1, 3]);
        assert_eq!(genre_playlists("Drum & Bass", &[("Drum and Bass Workout".into(), 7), ("Drum n Bass".into(), 8), ("Bass".into(), 9)]), [8, 7]);
    }
    #[test]
    fn songs_the_playlists_agree_on() {
        let t = |a: &str, n: usize| Track { title: format!("{a}{n}"), artist: a.into(), key: format!("{a}{n}"), ..Default::default() };
        let lists = vec![vec![t("A", 1), t("B", 1), t("Odd", 1)], vec![t("A", 2), t("B", 2)], vec![t("A", 3), t("C", 1)]];
        let mut many: Vec<Vec<Track>> = lists.clone();
        many.extend((0..10).map(|i| vec![t("A", 10 + i), t("B", 10 + i)]));
        let out = genre_pick(many);
        assert!(out.iter().all(|x| x.artist != "Odd" && x.artist != "C"));
    }
}

#[cfg(test)]
mod taste_tests {
    use super::*;
    fn t(artist: &str, n: usize, genre: &str) -> Vec<Track> {
        (0..n).map(|i| Track { title: format!("{artist}{i}"), artist: artist.into(), genre: genre.into(), key: format!("{artist}{i}"), ..Default::default() }).collect()
    }
    #[test]
    fn your_artists_and_genres_first_skipped_last_two_each_at_most() {
        let mut artists = HashMap::new();
        artists.insert("fav".to_string(), 4.0);
        let mut genres = HashMap::new();
        genres.insert("dnb".to_string(), 3.0);
        let mut skips = HashMap::new();
        skips.insert("skipped".to_string(), 4.0);
        *TASTE.lock().unwrap() = Some(Taste { artists, genres, top_genre: 3.0, skips });
        let out = taste_pick(vec![[t("Random", 3, ""), t("Fav", 4, ""), t("Skipped", 2, "")].concat(), [t("Genre", 2, "dnb"), t("Random2", 2, "")].concat()]);
        let names: Vec<&str> = out.iter().map(|x| x.artist.as_str()).collect();
        assert_eq!(&names[..2], ["Fav", "Fav"]);
        assert_eq!(&names[2..4], ["Genre", "Genre"]);
        assert_eq!(names[..10].iter().filter(|a| **a == "Fav").count(), 2);
        assert_eq!(names.iter().position(|a| *a == "Skipped").unwrap(), 8);
        *TASTE.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod title_key_tests {
    #[test]
    fn titles_compare_without_their_brackets_and_tails() {
        assert_eq!(super::title_key("Rain Falling Slowly (feat. X) - Remastered 2011"), super::title_key("Rain Falling Slowly [Live]"));
        assert_ne!(super::title_key("Rain"), super::title_key("Rain Falling Slowly"));
    }
}

#[cfg(test)]
mod remix_tests {
    use super::*;

    fn t(title: &str, artist: &str) -> Track { Track { key: format!("k:{title}:{artist}"), title: title.into(), artist: artist.into(), ms: 200_000, ..Default::default() } }

    /// Remixes and covers named for the song are found; the song itself, a radio edit, another song that
    /// only shares a word, and a remix of something else aren't
    #[test]
    fn remixes_and_covers_of_a_song_are_told_apart() {
        let song = t("Faded (feat. Iselin)", "Alan Walker");
        assert!(remix_of(&song, &t("Faded (Tiësto's Northern Lights Remix)", "Alan Walker")));
        assert!(remix_of(&song, &t("Faded - Acoustic Cover", "Someone")));
        assert!(remix_of(&song, &t("Faded [VIP]", "Alan Walker")));
        assert!(!remix_of(&song, &t("Faded", "Alan Walker")));
        assert!(!remix_of(&song, &t("Faded - Radio Edit", "Alan Walker")));
        assert!(!remix_of(&song, &t("Fadeaway (Remix)", "Other")));
        assert!(!remix_of(&song, &t("Sing Me to Sleep (Remix)", "Alan Walker")));
        assert!(remix_of(&song, &t("Alan Walker - Faded (Remix)", "Someone")));
        assert!(remix_of(&song, &t("Faded ft. Iselin (Remix)", "Someone")));
        let genesis = t("Genesis", "Quintino & Mercer");
        assert!(!remix_of(&genesis, &t("London Song (Genesis Owusu Remix with Darcy Baylis)", "Ninajirachi")));
        assert!(says_remix("Song (Someone Remix)") && says_remix("Song - Bootleg") && says_remix("Song (Remixes)"));
        assert!(!says_remix("Song - Radio Edit") && !says_remix("Remixed Feelings"));
    }

    /// A remix or cover only counts when it says whose song it is: another song of the same name doesn't
    #[test]
    fn a_remix_says_whose_song_it_is() {
        let song = t("Home", "Above & Beyond");
        let says = |title: &str, by: &str, about: &str| Says { title: title.into(), by: vec![by.into()], about: about.into(), ..Default::default() };
        let ok = |title: &str, by: &str, about: &str| by_them(&song, &says(title, by, about));
        // (named in the title, in who it's by, or as the original in its description)
        assert!(ok("Above & Beyond - Home (Someone Remix)", "someone", ""));
        assert!(ok("Home (Above and Beyond cover)", "Jo", ""));
        assert!(ok("Home [Someone Flip]", "Above & Beyond, Someone", ""));
        assert!(ok("Home (Someone Remix)", "someone", "My take on this one!\nOriginal by Above & Beyond."));
        assert!(ok("Home (Someone Remix)", "someone", "Above & Beyond - Home"));
        // (the same name alone, another artist's, a shout-out, or that artist's remix of somebody else's)
        assert!(!ok("Home (Someone Remix)", "someone", ""));
        assert!(!ok("Edward Sharpe - Home (Someone Remix)", "someone", "Original by Edward Sharpe"));
        assert!(!ok("Home (Someone Remix)", "someone", "Supported by: lots of people\nPlayed out: Above & Beyond, Tiesto"));
        assert!(!ok("Edward Sharpe - Home (Above & Beyond Remix)", "Above & Beyond", "Remix by Above & Beyond"));
        // (accents, "The", names run together, and one of several artists)
        assert!(by_them(&t("Red Lights", "Tiësto"), &says("Tiesto - Red Lights (X Remix)", "x", "")));
        assert!(by_them(&t("Faded", "Alan Walker, Iselin Solheim"), &says("Faded (X Remix)", "AlanWalkerVEVO", "")));
        assert!(by_them(&t("Sad Song", "The Weeknd"), &says("Sad Song (X Bootleg)", "x", "all rights belong to Weeknd")));
        assert!(!by_them(&t("Faded", "Alan Walker"), &says("ZHU - Faded (X Remix)", "x", "")));
        assert!(!by_them(&t("Faded", ""), &says("Faded (X Remix)", "x", "")));
    }

    /// The song everybody means by a name needs no naming (GRiZ's flip of Eminem's "Without Me" doesn't), unless it's
    /// somebody else's of that name
    #[test]
    fn a_well_known_song_needs_no_naming() {
        let l = |x: &[(&str, u64)], title: &str| x.iter().map(|(a, r)| (title.to_string(), a.to_string(), *r)).collect::<Vec<_>>();
        let em = t("Without Me", "Eminem");
        let others = well_known(&em, &l(&[("Eminem", 961_431), ("Halsey", 809_716), ("Ben Dunnill", 455_273)], "Without Me")).expect("well known");
        let halsey = t("Without Me", "Halsey");
        assert!(well_known(&halsey, &l(&[("Eminem", 961_431), ("Halsey", 809_716)], "Without Me")).is_none());
        // (no one song of the name, or a little-known one)
        assert!(well_known(&t("Home", "Edward Sharpe"), &l(&[("Edward Sharpe", 839_767), ("Good Neighbours", 832_265)], "Home")).is_none());
        assert!(well_known(&t("Faded", "Someone"), &l(&[("Someone", 90_000)], "Faded")).is_none());
        let says = |title: &str, by: &str, about: &str, artists: bool| Says { title: title.into(), by: vec![by.into()], about: about.into(), artists, ..Default::default() };
        let other = |title: &str, by: &str, about: &str, artists: bool| someone_elses(&em, &says(title, by, about, artists), &others);
        assert!(!other("Without Me (GRiZ Flip)", "GRiZ", "", false));
        assert!(not_a_listen("Misery Business - Paramore Drum Cover HD", 200_000) && not_a_listen("stay by @rihanna cover #rihanna #stay", 0) && not_a_listen("Hello (Adele Cover)", 45_000));
        assert!(light_show("Alan Walker - Faded (Launchpad Cover)", "Faded") && light_show("Skrillex - Bangarang // Launchpad Pro Remix", "Bangarang") && !light_show("Faded (Tiësto Remix)", "Faded") && !light_show("Launchpad (VIP Remix)", "Launchpad"));
        assert!(!not_a_listen("HomeTown - Hello (Adele Studio Cover)", 240_000) && !not_a_listen("Home (Piano Cover)", 0));
        assert!(!other("GRiZ - Without Me (Flip)", "GRiZ", "", false));
        assert!(!other("Without Me (GRiZ Flip)", "GRiZ", "", true));
        assert!(!other("Without Me (Acoustic Cover)", "Jo", "", false));
        assert!(other("Halsey - Without Me (X Remix)", "x", "", false));
        assert!(other("Without Me (X Remix)", "Halsey", "", true));
        assert!(other("Without Me (X Remix)", "x", "Original by Halsey", false));
        assert!(other("Somebody - Without Me (X Remix)", "x", "", false));
        assert!(other("Without Me (X Remix)", "Somebody", "", true));
    }

    /// The pool is your originals (not remixes), the genres you like first
    #[test]
    fn the_pool_is_originals_in_your_genres_first() {
        let mut a = t("Song A", "X"); a.genre = "Drum & Bass".into(); a.src = crate::track::Src::YouTube("a".into());
        let mut b = t("Song B", "Y"); b.genre = "Country".into(); b.src = crate::track::Src::YouTube("b".into());
        let mut c = t("Song C (Z Remix)", "Y"); c.genre = "Drum & Bass".into(); c.src = crate::track::Src::YouTube("c".into());
        let prefs = serde_json::json!({});
        let lib = vec![b.clone(), a.clone(), a.clone(), c];
        let (pool, genres) = remix_pool(&lib, &prefs);
        assert!(pool.iter().all(|p| !says_remix(&p.title)));
        assert_eq!(genres.first().map(String::as_str), Some("drum bass"));
        assert_eq!(pool[0].title, "Song A");
        assert!(pool.iter().any(|p| p.title == "Song B"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A subgenre page, step by step, against the real Deezer (OMNIPULSE_GENRE=<name>, default 80s Pop)
    #[test]
    #[ignore]
    fn a_subgenre_page_has_songs() {
        let name = std::env::var("OMNIPULSE_GENRE").unwrap_or_else(|_| "80s Pop".into());
        tokio::runtime::Runtime::new().unwrap().block_on(async {
            let found = dz(&format!("/search/playlist?limit=25&q={}", crate::sources::urlencode(&name))).await;
            let found: Vec<(String, u64)> = found["data"].as_array().into_iter().flatten().filter(|p| p["nb_tracks"].as_u64().unwrap_or(0) >= 15).filter_map(|p| Some((p["title"].as_str()?.to_string(), p["id"].as_u64()?))).collect();
            println!("playlists found: {}", found.len());
            let ids = genre_playlists(&name, &found);
            println!("named for it: {ids:?}");
            let all = subgenre_tracks(&name).await;
            println!("picked: {}", all.len());
            let kept = lang_keep(all);
            println!("after language and Hidden: {}", kept.len());
            assert!(!kept.is_empty());
        });
    }


    #[test]
    fn dates_and_order() {
        assert_eq!(civil(0), "1970-01-01");
        assert_eq!(civil(20_371), "2025-10-10");
        let s = |key: &'static str| Shelf { key, title: key.into(), items: Vec::new() };
        let mut v = vec![s("top"), s("genres"), s("mixes"), s("releases"), s("foryou"), s("stations")];
        order(&mut v, false);
        assert_eq!(v.iter().map(|x| x.key).collect::<Vec<_>>(), ["releases", "mixes", "stations", "foryou", "genres", "top"]);
        order(&mut v, true);
        assert_eq!(v[0].key, "genres");
    }

    #[test]
    fn picked_genres_and_subgenres() {
        let p = serde_json::json!({ "tasteGenres": ["Rock", "Nope"], "tasteSubgenres": ["Grunge", "Dubstep"] });
        assert_eq!(taste_genres(&p), ["Rock"]);
        assert_eq!(taste_subgenres(&p), ["Grunge"]);   // (Dubstep's genre isn't picked)
    }
}

#[cfg(test)]
mod genre_live {
    /// cargo test -p omnipulse --bin OmniPulse-native genre_live -- --ignored --nocapture (the internet)
    #[test]
    #[ignore]
    fn genre_live() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        for g in ["Drum & Bass", "Future Bass", "House"] {
            let l = rt.block_on(super::subgenre_tracks(g));
            let mut who: Vec<String> = Vec::new();
            for t in &l { if !who.contains(&t.artist) { who.push(t.artist.clone()); } }
            println!("{g}: {} songs; {}", l.len(), who.iter().take(14).cloned().collect::<Vec<_>>().join(", "));
            assert!(l.len() >= 20);
        }
    }
}
