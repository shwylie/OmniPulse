// A track, from any platform, the way the app shows and plays it. Its key matches the web app's ids
// (SoundCloud's number, "sp:<id>", "yt:<id>", a local file's id), so favourites, stats and play
// history from the web app line up.

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum Src {
    SoundCloud(u64),
    Spotify(String),
    YouTube(String),
    Local(String),
    /// a song a catalogue knows, by its key: MusicBrainz's ("mb:<recording id>"), Deezer's ("dz:<id>") or
    /// Apple Music's ("it:<id>"). It plays from YouTube Music, as the web app's do (crate::versions)
    Catalog(String),
    /// a plugin's track: (the plugin's id, the track as the plugin gave it, as JSON)
    Plugin(String, String),
    /// an Audius upload, by its id (Play From's Audius source)
    Audius(String),
}

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub src: Src,
    pub key: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub ms: u64,
    pub art: String,
    pub genre: String,
    /// its page on the platform (SoundCloud's; the others' are made from the id: see web_link)
    pub link: String,
    /// a SoundCloud Go+ track: SoundCloud only gives this app its 30-second preview, so it plays from
    /// YouTube Music instead (crate::versions)
    pub go_plus: bool,
    /// its licence, as SoundCloud gives it ("cc-by", "all-rights-reserved"...; "" from elsewhere)
    pub licence: String,
    /// its record label, where it's given (for Stream-Safe Music)
    pub label: String,
    /// how often it's been played, for search's order: SoundCloud's and YouTube Music's counts, and
    /// Spotify's 0-100 popularity read as plays (as the web app's searchPlays); 0 when unknown
    pub plays: u64,
    /// when it came out or was uploaded (YYYY-MM-DD; "" when unknown), for New releases' order
    pub date: String,
    /// who put it there, where that's someone other than its artist (a SoundCloud upload titled
    /// "Artist - Song"): shown in Now Playing as "uploaded by", as the web app does
    pub uploader: String,
    /// who added it, in a collaborative playlist (shown on its row as you hover over it)
    pub added_by: String,
    /// the artist is the platform's own metadata (SoundCloud's metadata_artist), not an uploader's name or a
    /// title's guess: a copy credited to them
    pub credited: bool,
}

impl Default for Src {
    fn default() -> Src {
        Src::Local(String::new())
    }
}

/// Sets & Podcasts: anything over 15 minutes
pub const MIX_MS: u64 = 15 * 60 * 1000;

/// The tempo SoundCloud has for a song, given by whoever put it up (by the song's key)
pub static SC_BPM: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<String, f32>>> = std::sync::LazyLock::new(Default::default);

impl Track {
    pub fn plat(&self) -> &'static str {
        match &self.src {
            Src::SoundCloud(_) => "soundcloud",
            Src::Spotify(_) => "spotify",
            Src::YouTube(_) => "youtube",
            Src::Local(_) => "local",
            Src::Catalog(k) if k.starts_with("dz:") => "deezer",
            Src::Catalog(k) if k.starts_with("it:") => "itunes",
            Src::Catalog(_) => "musicbrainz",
            Src::Plugin(..) => "plugin",
            Src::Audius(_) => "audius",
        }
    }

    /// Where the track is on the web, for Discord's button and the like ("" for your files)
    pub fn web_link(&self) -> String {
        if !self.link.is_empty() {
            return self.link.clone();
        }
        match &self.src {
            Src::Spotify(uri) => format!("https://open.spotify.com/track/{}", uri.rsplit(':').next().unwrap_or("")),
            // (a plain YouTube link: it opens for anyone)
            Src::YouTube(id) => format!("https://www.youtube.com/watch?v={id}"),
            Src::Catalog(k) if k.starts_with("dz:") => format!("https://www.deezer.com/track/{}", &k[3..]),
            Src::Catalog(k) => format!("https://musicbrainz.org/recording/{}", k.trim_start_matches("mb:")),
            _ => String::new(),
        }
    }

    pub fn is_mix(&self) -> bool {
        self.ms > MIX_MS
    }

    pub fn row(&self, playing: bool) -> crate::Row {
        crate::Row {
            title: self.title.clone().into(),
            artist: self.artist.clone().into(),
            album: crate::titles::album_shown(&self.album, &self.title, &self.artist).into(),
            dur: fmt_ms(self.ms).into(),
            plat: self.plat().into(),
            playing,
            head: Default::default(),
            auto: false,
            art: Default::default(),
            liked: false,
            added_by: self.added_by.clone().into(),
            genres: slint::ModelRc::from(std::rc::Rc::new(slint::VecModel::from(genre_tags(self).into_iter().map(slint::SharedString::from).collect::<Vec<_>>()))),
            ..crate::share_flags(self)
        }
    }

    /// Its title tidied as the web app does (crate::titles): promo tags out, "Artist - Song" split
    /// (SoundCloud), and featured artists out of the title and into the artists
    pub fn tidied(mut self) -> Self {
        self.title = crate::titles::clean_title(&lookalikes(&self.title));
        self.artist = lookalikes(&self.artist);
        let mut t = self.split_artist();
        let (title, artist) = crate::titles::tidy_feat(&t.title, &t.artist);
        t.title = title;
        t.artist = artist;
        t
    }

    /// A SoundCloud upload titled "Artist - Song": the artist from the title, as the web app shows it
    pub fn split_artist(mut self) -> Self {
        if let Src::SoundCloud(_) = self.src {
            if let Some((a, t)) = self.title.split_once(" - ") {
                let (a, t) = (a.trim(), t.trim());
                let version_only = t.split_whitespace().count() <= 3 && ["mix", "edit", "remix", "version", "vip", "bootleg"].iter().any(|w| t.to_lowercase().ends_with(w));
                if !a.is_empty() && !t.is_empty() && a.len() <= 80 && !a.contains('(') && !version_only {
                    self.artist = a.to_string();
                    self.title = t.to_string();
                }
            }
        }
        self
    }

    pub fn soundcloud(t: &Value) -> Option<Track> {
        let t = if t.get("track").is_some() { &t["track"] } else { t };
        let id = t["id"].as_u64()?;
        // (its tempo, where its maker gave one)
        if let Some(b) = t["bpm"].as_f64().filter(|b| (50.0..220.0).contains(b)) { if let Ok(mut m) = SC_BPM.lock() { m.insert(id.to_string(), b as f32); } }
        if t["kind"].as_str().is_some_and(|k| k != "track") {
            return None;
        }
        // (the artists as SoundCloud's metadata names them, "DJ Fresh, Fox Stevenson", over the uploader's
        // username, "DJFreshUK", where it has them)
        let meta_artist = t["metadata_artist"].as_str().map(str::trim).filter(|a| !a.is_empty()).map(String::from);
        let mut made = Track {
            src: Src::SoundCloud(id),
            key: id.to_string(),
            title: t["title"].as_str().unwrap_or("Untitled").to_string(),
            artist: meta_artist.clone().unwrap_or_else(|| t["user"]["username"].as_str().unwrap_or("").to_string()),
            album: String::new(),
            ms: t["full_duration"].as_u64().or(t["duration"].as_u64()).unwrap_or(0),
            art: t["artwork_url"].as_str().or(t["user"]["avatar_url"].as_str()).unwrap_or("").replace("-large", "-t200x200"),
            genre: t["genre"].as_str().unwrap_or("").to_string(),
            link: if t["sharing"].as_str() == Some("private") { String::new() } else { t["permalink_url"].as_str().unwrap_or("").to_string() },
            go_plus: t["access"].as_str() == Some("preview") || t["policy"].as_str() == Some("SNIP"),
            licence: t["license"].as_str().unwrap_or("").to_string(),
            label: t["label_name"].as_str().unwrap_or("").to_string(),
            plays: t["playback_count"].as_u64().unwrap_or(0),
            date: t["created_at"].as_str().unwrap_or("").chars().take(10).collect::<String>().replace('/', "-"),
            uploader: t["user"]["username"].as_str().unwrap_or("").to_string(),
            added_by: String::new(),
            credited: meta_artist.is_some(),
        }
        .tidied();
        // (the metadata's artists stay as they are: not an "Artist - Song" title's guess)
        if let Some(a) = meta_artist { made.artist = lookalikes(&a); }
        Some(made)
    }

    /// A plugin's track: { id, title, artist, album?, duration_ms?, artwork?, link?, license? }
    pub fn plugin(plugin: &str, x: &Value) -> Option<Track> {
        let id = x["id"].as_str().map(String::from).or_else(|| x["id"].as_i64().map(|n| n.to_string()))?;
        let link = x["link"].as_str().filter(|l| l.starts_with("https://")).unwrap_or("").to_string();
        let key = format!("plug:{plugin}:{id}");
        crate::plugrun::remember(&key, plugin, &x.to_string());
        Some(Track {
            src: Src::Plugin(plugin.to_string(), x.to_string()),
            key,
            title: x["title"].as_str().unwrap_or("Untitled").to_string(),
            artist: x["artist"].as_str().unwrap_or("Unknown artist").to_string(),
            album: x["album"].as_str().unwrap_or("").to_string(),
            ms: x["duration_ms"].as_u64().unwrap_or(0),
            art: x["artwork"].as_str().unwrap_or("").to_string(),
            link,
            licence: x["license"].as_str().unwrap_or("").to_string(),
            ..Default::default()
        }
        .tidied())
    }

    /// A song MusicBrainz knows (as crates/core/src/musicbrainz.rs gives it), to play from YouTube Music
    pub fn musicbrainz(t: &Value) -> Option<Track> {
        let id = t["mbId"].as_str()?;
        Some(Track {
            src: Src::Catalog(format!("mb:{id}")),
            key: format!("mb:{id}"),
            title: t["title"].as_str().unwrap_or("Untitled").to_string(),
            artist: t["user"]["username"].as_str().unwrap_or("").to_string(),
            album: t["album"].as_str().unwrap_or("").to_string(),
            ms: t["duration"].as_u64().unwrap_or(0),
            art: t["artwork_url"].as_str().unwrap_or("").to_string(),
            ..Default::default()
        }
        .tidied())
    }

/// A song from Deezer's or Apple's catalogue (as crates/core/src/catalog.rs gives it: dz_track, it_track),
    /// to play from YouTube Music
    pub fn catalog(t: &Value) -> Option<Track> {
        let id = t["id"].as_str().filter(|k| k.starts_with("dz:") || k.starts_with("it:"))?;
        Some(Track {
            src: Src::Catalog(id.to_string()),
            key: id.to_string(),
            title: t["title"].as_str().unwrap_or("Untitled").to_string(),
            artist: t["user"]["username"].as_str().unwrap_or("").to_string(),
            album: t["album"].as_str().unwrap_or("").to_string(),
            ms: t["duration"].as_u64().unwrap_or(0),
            art: t["artwork_url"].as_str().unwrap_or("").to_string(),
            genre: t["genre"].as_str().unwrap_or("").to_string(),
            link: t["permalink_url"].as_str().unwrap_or("").to_string(),
            // (Deezer's rank, up to about a million, read as plays like the others)
            plays: t["dzRank"].as_u64().map(|r| r * 100).unwrap_or(0),
            date: t["release_date"].as_str().unwrap_or("").to_string(),
            ..Default::default()
        }
        .tidied())
    }

    pub fn spotify(t: &Value) -> Option<Track> {
        let uri = t["uri"].as_str()?;
        if t["is_playable"].as_bool() == Some(false) {
            return None;
        }
        Some(Track {
            src: Src::Spotify(uri.to_string()),
            key: format!("sp:{}", t["id"].as_str().unwrap_or("")),
            title: t["name"].as_str().unwrap_or("Untitled").to_string(),
            artist: t["artists"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default(),
            album: t["album"]["name"].as_str().unwrap_or("").to_string(),
            ms: t["duration_ms"].as_u64().unwrap_or(0),
            art: t["album"]["images"].as_array().and_then(|i| i.get(1).or(i.first())).and_then(|i| i["url"].as_str()).unwrap_or("").to_string(),
            genre: String::new(),
            link: String::new(),
            // 0-100, read as plays on a log scale (50 about 300 thousand, 80 about 40 million)
            plays: t["popularity"].as_f64().map(|p| 10f64.powf(2.0 + p * 0.07) as u64).unwrap_or(0),
            go_plus: false, ..Default::default()
        }.tidied())
    }

    /// An Audius upload ("Artist - Title" titles taken apart; whoever uploaded it kept as the uploader, so a
    /// stranger's copy is told from the artist's own)
    pub fn audius(a: &omnipulse_core::audius::AudiusTrack) -> Track {
        let c = crate::versions::audius_candidate(a);
        Track {
            src: Src::Audius(a.id.clone()),
            key: format!("au:{}", a.id),
            title: c.title,
            artist: c.artists,
            ms: a.duration_ms,
            art: a.art.clone(),
            link: a.link.clone(),
            uploader: a.artist.clone(),
            ..Default::default()
        }
    }

    pub fn youtube(t: &omnipulse_core::youtube::YtTrack) -> Track {
        Track {
            src: Src::YouTube(t.id.clone()),
            key: format!("yt:{}", t.id),
            title: t.title.clone(),
            artist: t.artists.clone(),
            album: t.album.clone(),
            ms: t.duration_ms,
            art: t.thumb.clone(),
            genre: String::new(),
            link: String::new(),
            plays: t.plays,
            go_plus: false, ..Default::default()
        }
        .tidied()
    }

    /// The same saved form, for the session (read back with from_snapshot)
    pub fn to_snapshot(&self) -> Value {
        let mut s = serde_json::json!({
            "id": self.key, "source": self.plat(), "title": self.title, "displayArtist": self.artist, "credited": self.credited,
            "album": self.album, "duration": self.ms, "artwork_url": self.art, "genre": self.genre,
            "permalink_url": self.link,
        });
        if !self.licence.is_empty() {
            s["license"] = serde_json::json!(self.licence);
        }
        if !self.label.is_empty() {
            s["label_name"] = serde_json::json!(self.label);
        }
        if !self.added_by.is_empty() {
            s["addedBy"] = serde_json::json!(self.added_by);
        }
        if let Src::Spotify(uri) = &self.src {
            s["uri"] = serde_json::json!(uri);
        }
        if let Src::Catalog(k) = &self.src {
            if let Some(id) = k.strip_prefix("mb:") { s["mbId"] = serde_json::json!(id); }
        }
        // a plugin's: its own source name, and the track as it gave it (the web app's pTrack)
        if let Src::Plugin(p, x) = &self.src {
            s["source"] = serde_json::json!(format!("plug:{p}"));
            s["pTrack"] = serde_json::from_str(x).unwrap_or_default();
        }
        s
    }

    /// The web app's saved form of a track (favourites, its own playlists, YouTube Music likes)
    pub fn from_snapshot(s: &Value) -> Option<Track> {
        let id = s["id"].as_str().map(String::from).or_else(|| s["id"].as_u64().map(|n| n.to_string()))?;
        let source = s["source"].as_str().unwrap_or("soundcloud");
        let src = match source {
            "spotify" => Src::Spotify(s["uri"].as_str().map(String::from).unwrap_or_else(|| format!("spotify:track:{}", id.trim_start_matches("sp:")))),
            "youtube" => Src::YouTube(id.trim_start_matches("yt:").to_string()),
            p if p.starts_with("plug:") => Src::Plugin(p[5..].to_string(), s["pTrack"].to_string()),
            "musicbrainz" => Src::Catalog(format!("mb:{}", s["mbId"].as_str().map(String::from).unwrap_or_else(|| id.trim_start_matches("mb:").to_string()))),
            "deezer" | "itunes" => Src::Catalog(id.clone()),
            "local" => {
                let path = omnipulse_core::local::local_path_for(&id)?;
                Src::Local(path.to_string_lossy().into_owned())
            }
            _ => Src::SoundCloud(id.parse().ok()?),
        };
        Some(Track {
            src,
            key: id,
            title: s["title"].as_str().unwrap_or("Untitled").to_string(),
            artist: s["displayArtist"].as_str().or(s["user"]["username"].as_str()).unwrap_or("").to_string(),
            album: s["album"].as_str().or(s["spAlbum"]["name"].as_str()).filter(|a| !made_up(a)).unwrap_or("").to_string(),
            ms: s["duration"].as_u64().unwrap_or(0),
            art: s["artwork_url"].as_str().unwrap_or("").to_string(),
            genre: s["genre"].as_str().unwrap_or("").to_string(),
            link: s["permalink_url"].as_str().unwrap_or("").to_string(),
            go_plus: s["access"].as_str() == Some("preview") || s["policy"].as_str() == Some("SNIP"),
            licence: s["license"].as_str().unwrap_or("").to_string(),
            label: s["label_name"].as_str().unwrap_or("").to_string(),
            plays: s["playback_count"].as_u64().unwrap_or(0),
            date: String::new(),
            uploader: String::new(),
            added_by: s["addedBy"].as_str().unwrap_or("").to_string(),
            credited: s["credited"].as_bool().unwrap_or(false),
        })
    }
}

/// Characters the app's font hasn't got, as ones it has that look the same: "Ginsu \u{2a2f} Ghosts" (a
/// maths cross) shows as "Ginsu \u{d7} Ghosts". (The web view borrows another font for them; this can't.)
pub fn lookalikes(s: &str) -> String {
    s.chars().map(|c| match c { '\u{2a2f}' | '\u{2715}' | '\u{2716}' => '\u{d7}', _ => c }).collect()
}

/// Its genres as tags (the web app's trackGenres): up to two, split at slashes and commas, tidied, and
/// not "Other" or the artist's own name
pub fn genre_tags(t: &Track) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for g in t.genre.split(['/', ',', '|']) {
        let g = g.trim().trim_start_matches('#').split_whitespace().collect::<Vec<_>>().join(" ");
        let k = g.to_lowercase();
        if g.is_empty() || g.chars().count() > 24 || ["other", "none", "unknown", "music", "misc", "n/a", "-"].contains(&k.as_str()) { continue; }
        if omnipulse_core::ranking::artist_key(&g) == omnipulse_core::ranking::artist_key(&t.artist) { continue; }
        if out.iter().any(|x| x.to_lowercase() == k) { continue; }
        let shown = if g == k { g.split(' ').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default() }).collect::<Vec<_>>().join(" ") } else { g };
        out.push(shown);
        if out.len() == 2 { break; }
    }
    out
}

pub fn fmt_ms(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_featured_artist_is_the_same_song() {
        let a = Track { title: "More To Life".into(), artist: "Jason Ross feat. RUNN".into(), ..Default::default() };
        let b = Track { title: "More To Life".into(), artist: "Jason Ross, RUNN".into(), ..Default::default() };
        let c = Track { title: "More To Life".into(), artist: "Jason Ross ft RUNN".into(), ..Default::default() };
        assert_eq!(song_key(&a), song_key(&b));
        assert_eq!(song_key(&c), song_key(&b));
        // (a name with "ft" inside it isn't cut)
        let d = Track { title: "X".into(), artist: "Daft Punk".into(), ..Default::default() };
        assert_eq!(song_key(&d), "daftpunk|x");
    }

    #[test]
    fn soundcloud_titles_name_their_artist() {
        let t = Track::soundcloud(&serde_json::json!({ "id": 5, "kind": "track", "title": "Krewella - Alive (Sumant Remix)", "user": { "username": "sumant" }, "duration": 180000 })).unwrap();
        assert_eq!((t.artist.as_str(), t.title.as_str()), ("Krewella", "Alive (Sumant Remix)"));
        let t = Track::soundcloud(&serde_json::json!({ "id": 6, "title": "Song - Extended Mix", "user": { "username": "x" } })).unwrap();
        assert_eq!(t.title, "Song - Extended Mix");
        assert_eq!(t.key, "6");
    }

    #[test]
    fn web_snapshots_become_tracks() {
        let s = serde_json::json!({ "source": "spotify", "id": "sp:abc", "uri": "spotify:track:abc", "title": "X", "user": { "username": "A, B" }, "duration": 200000 });
        let t = Track::from_snapshot(&s).unwrap();
        assert_eq!(t.src, Src::Spotify("spotify:track:abc".into()));
        assert_eq!((t.key.as_str(), t.artist.as_str()), ("sp:abc", "A, B"));
        let y = Track::from_snapshot(&serde_json::json!({ "source": "youtube", "id": "yt:dQw4w9WgXcQ", "title": "Y" })).unwrap();
        assert_eq!(y.src, Src::YouTube("dQw4w9WgXcQ".into()));
        let sc = Track::from_snapshot(&serde_json::json!({ "id": 123, "title": "Z" })).unwrap();
        assert_eq!(sc.src, Src::SoundCloud(123));
    }
}

/// An album that isn't one: Remix My Library used to put the song it was a remix of there ("Remix of X by Y"), and
/// it stayed with the songs added from it
fn made_up(album: &str) -> bool { (album.starts_with("Remix of ") || album.starts_with("Cover of ")) && album.contains(" by ") }

/// Your own title and artist for tracks (the web app's Track preferences: prefs.trackFixes, by the
/// track's id, which is its key here too). An empty artist there means its own. And a cover picked: its
/// address ("art"; the picture's fetched from there, never kept), its own kept beside it ("artOwn").
pub fn apply_fixes(prefs: &Value, list: &mut [Track]) {
    list.iter_mut().filter(|t| made_up(&t.album)).for_each(|t| t.album.clear());
    let Some(fixes) = prefs["trackFixes"].as_object() else { return };
    if fixes.is_empty() {
        return;
    }
    for t in list.iter_mut() {
        if let Some(fx) = fixes.get(&t.key) {
            if let Some(title) = fx["title"].as_str().filter(|s| !s.trim().is_empty()) {
                t.title = title.to_string();
            }
            if let Some(artist) = fx["artist"].as_str().filter(|s| !s.trim().is_empty()) {
                t.artist = artist.to_string();
            }
            // (an album of your own, or none at all)
            if let Some(album) = fx["album"].as_str() { t.album = album.trim().to_string(); }
            if let Some(art) = fx["art"].as_str().filter(|s| !s.trim().is_empty()) {
                t.art = art.to_string();
            }
        }
    }
}

#[cfg(test)]
mod fix_tests {
    use super::*;

    #[test]
    fn your_titles_and_artists_win() {
        let mut list = vec![Track::youtube(&omnipulse_core::youtube::YtTrack { id: "abc".into(), title: "Song (feat. X) feat. X".into(), artists: "Label".into(), ..Default::default() })];
        let prefs = serde_json::json!({ "trackFixes": { "yt:abc": { "title": "Song (feat. X)", "artist": "Marc Benjamin" } } });
        apply_fixes(&prefs, &mut list);
        assert_eq!(list[0].title, "Song (feat. X)");
        assert_eq!(list[0].artist, "Marc Benjamin");
        // a title-only edit keeps the artist
        let prefs = serde_json::json!({ "trackFixes": { "yt:abc": { "title": "Other", "artist": null, "art": "https://x/cover.jpg", "artOwn": "https://y/own.jpg" } } });
        apply_fixes(&prefs, &mut list);
        assert_eq!((list[0].title.as_str(), list[0].artist.as_str()), ("Other", "Marc Benjamin"));
        // (an album of yours, and none at all; and one Remix My Library made up, gone)
        list[0].album = "Remix of Faded by Alan Walker".into();
        apply_fixes(&serde_json::json!({}), &mut list);
        assert_eq!(list[0].album, "");
        for a in ["Night Drives", ""] { apply_fixes(&serde_json::json!({ "trackFixes": { "yt:abc": { "album": a } } }), &mut list); assert_eq!(list[0].album, a); }
        // (a cover picked: its address, used in place of its own)
        assert_eq!(list[0].art, "https://x/cover.jpg");
    }
}

/// The same song on any platform: its first artist and its title's words (no tags in brackets)
pub fn song_key(t: &Track) -> String {
    let words = |s: &str| s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect::<Vec<_>>();
    let mut title = String::new();
    let mut depth = 0;
    for c in t.title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            _ if depth == 0 => title.push(c),
            _ => {}
        }
    }
    // (the first artist: "A, B", "A & B" and "A feat. B" all A)
    let artist = t.artist.split([',', '&']).next().unwrap_or("");
    let low = artist.to_ascii_lowercase();
    let artist = [" feat.", " feat ", " ft.", " ft ", " featuring "].iter().filter_map(|w| low.find(w)).min().map_or(artist, |i| &artist[..i]);
    let title = words(&title).join(" ");
    if title.is_empty() { String::new() } else { format!("{}|{title}", words(artist).join("")) }
}

/// The tune under any version of it (its remixes, edits, VIPs, bootlegs and covers, whoever put them up):
/// its title's words, with no tags in brackets, no "Artist - " before it and no "... Remix" after it.
/// "Pendulum - The Island (Dirtyphonics Remix)" by Dirtyphonics and "The Island, Pt. 1 (Dawn)" by Pendulum
/// are both "the island pt 1"... and "the island". A title of one short word keeps its artist with it, so
/// every "Intro" isn't one tune.
pub fn tune_key(t: &Track) -> String {
    let mut title = String::new();
    let mut depth = 0;
    for c in t.title.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = (depth - 1).max(0),
            _ if depth == 0 => title.push(c),
            _ => {}
        }
    }
    // (the artist before " - ", " – " or " — ": the title is after it)
    let title = [" - ", " \u{2013} ", " \u{2014} "].iter().filter_map(|s| title.find(s).map(|i| (i, s.len()))).min().map_or(title.as_str(), |(i, n)| &title[i + n..]).to_string();
    let low = title.to_lowercase();
    let cut = [" feat.", " feat ", " ft.", " ft ", " featuring "].iter().filter_map(|w| low.find(w)).min().unwrap_or(low.len());
    let mut words: Vec<String> = low[..cut].split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    // ("The Island Dirtyphonics Remix": the remix's name goes with it, as far as it can be told; "VIP", "Edit"
    // at the end go)
    const TAGS: [&str; 12] = ["remix", "rmx", "edit", "vip", "bootleg", "flip", "rework", "remake", "mix", "cover", "remaster", "remastered"];
    if words.len() > 2 && words.last().is_some_and(|w| TAGS.contains(&w.as_str())) {
        words.pop();
        // (the remixer's name before "Remix": one word of it, when the title's long enough to spare one)
        if words.len() > 2 { words.pop(); }
    }
    while words.len() > 1 && words.last().is_some_and(|w| TAGS.contains(&w.as_str()) || w == "original" || w == "extended" || w == "radio" || w == "club") { words.pop(); }
    let key = words.join(" ");
    if key.is_empty() { return String::new(); }
    if words.len() == 1 && key.len() < 6 { format!("{}|{key}", t.artist.to_lowercase().split(|c: char| !c.is_alphanumeric()).collect::<String>()) } else { key }
}

/// What's in your likes, as keys and as songs, to leave out of new music
pub struct Liked {
    keys: std::collections::HashSet<String>,
    songs: std::collections::HashSet<String>,
}

impl Liked {
    pub fn of(list: &[Track]) -> Liked {
        Liked { keys: list.iter().map(|t| t.key.clone()).collect(), songs: list.iter().map(song_key).filter(|k| !k.is_empty()).collect() }
    }
    pub fn has(&self, t: &Track) -> bool {
        self.keys.contains(&t.key) || self.songs.contains(&song_key(t))
    }
}

#[cfg(test)]
mod liked_tests {
    use super::*;

    fn t(src: Src, key: &str, title: &str, artist: &str) -> Track {
        Track { src, key: key.into(), title: title.into(), artist: artist.into(), album: String::new(), ms: 0, art: String::new(), genre: String::new(), link: String::new(), go_plus: false, ..Default::default() }
    }

    #[test]
    fn a_song_liked_anywhere_counts() {
        let liked = Liked::of(&[t(Src::Spotify("spotify:track:a".into()), "sp:a", "Strobe", "deadmau5")]);
        // the same song on YouTube Music, with its tags
        assert!(liked.has(&t(Src::YouTube("v".into()), "yt:v", "Strobe (Club Edit)", "deadmau5, Someone")));
        assert!(!liked.has(&t(Src::YouTube("w".into()), "yt:w", "Ghosts 'n' Stuff", "deadmau5")));
    }
}
