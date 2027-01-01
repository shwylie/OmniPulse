//! The banner on a going-live post in Discord: your stream's title and category over the game's cover, in your
//! widgets' colours and font, drawn here and sent with the post

use resvg::usvg::{self, fontdb};
use serde_json::{json, Value};
use std::sync::Arc;

/// What the banner says
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Words { pub title: String, pub who: String, pub game: String, pub pill: String }

/// How it looks: your two colours (#rrggbb) and a Google Font's name ("": Windows' own)
#[derive(Clone, Debug)]
pub struct Look { pub c1: String, pub c2: String, pub font: String }

const W: u32 = 1100;
const H: u32 = 480;
/// Discord's layout pieces, by its numbers
const TEXT: u64 = 10;
const GALLERY: u64 = 12;
const FILE: &str = "live.png";

fn rgb(hex: &str) -> [u8; 3] {
    let n = u32::from_str_radix(hex.trim_start_matches('#'), 16).unwrap_or(0x8e9bff);
    [(n >> 16) as u8, (n >> 8) as u8, n as u8]
}

/// A font to write in: its family inside its file, and its weight
#[derive(Clone)]
struct Face { family: String, weight: u16 }

fn esc(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).collect::<String>().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The font for what most fonts don't have: emoji, and Chinese, Japanese and Korean. In its own, as one letter a font
/// lacks has the whole line written in another, and not in bold
fn other_font(c: char) -> Option<(&'static str, u16)> {
    match c as u32 {
        0x200d | 0x20e3 | 0xfe0f | 0x2600..=0x27bf | 0x2b00..=0x2bff | 0x1f000..=0x1faff | 0xe0020..=0xe007f => Some(("Segoe UI Emoji", 400)),
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => Some(("Malgun Gothic", 700)),
        0x2e80..=0x9fff | 0xf900..=0xfaff | 0xff00..=0xffef => Some(("Yu Gothic UI", 700)),
        _ => None,
    }
}

/// A line in its parts, each in the font it's written in
fn parts(f: &Face, s: &str) -> Vec<(Face, String)> {
    let mut runs: Vec<(Option<(&str, u16)>, String)> = Vec::new();
    for c in s.chars() {
        let o = other_font(c);
        match runs.last_mut() { Some((was, t)) if *was == o => t.push(c), _ => runs.push((o, c.to_string())) }
    }
    runs.into_iter().map(|(o, t)| (o.map(|(fam, w)| Face { family: fam.into(), weight: if f.weight < 600 { 400 } else { w } }).unwrap_or_else(|| f.clone()), t)).collect()
}

fn piece(x: f32, y: f32, size: f32, f: &Face, fill: &str, s: &str) -> String {
    format!(r#"<text x="{x}" y="{y}" xml:space="preserve" font-family="{}" font-weight="{}" font-size="{size}" fill="{fill}">{}</text>"#, esc(&f.family), f.weight, esc(s))
}

/// A part's width, the spaces at its ends counted (a mark each side, and then those taken off)
fn step(opt: &usvg::Options, f: &Face, size: f32, s: &str) -> f32 {
    let of = |s: &str| {
        let svg = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">{}</svg>"##, piece(0.0, 0.0, size, f, "#fff", s));
        usvg::Tree::from_str(&svg, opt).map(|t| t.root().abs_bounding_box().width()).unwrap_or(0.0)
    };
    // (an emoji font has no marks to put round it, and its parts no spaces)
    if s.starts_with(' ') || s.ends_with(' ') { of(&format!("|{s}|")) - of("||") } else { of(s) }
}

fn width(opt: &usvg::Options, f: &Face, size: f32, s: &str) -> f32 { parts(f, s).iter().map(|(f, t)| step(opt, f, size, t)).sum() }

/// A line of words (a part at a time: written as one, an emoji took the bold from the rest of its line)
fn text(opt: &usvg::Options, mut x: f32, y: f32, size: f32, f: &Face, fill: &str, s: &str) -> String {
    let all = parts(f, s);
    let many = all.len() > 1;
    all.iter().map(|(f, t)| { let d = piece(x, y, size, f, fill, t); if many { x += step(opt, f, size, t); } d }).collect()
}

/// Words in lines no wider than this (a word too long for one is split)
fn wrap(s: &str, max: f32, wide: &dyn Fn(&str) -> f32) -> Vec<String> {
    let (mut out, mut line) = (Vec::new(), String::new());
    for word in s.split_whitespace() {
        let joined = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
        if wide(&joined) <= max { line = joined; continue; }
        if !line.is_empty() { out.push(std::mem::take(&mut line)); }
        if wide(word) <= max { line = word.into(); continue; }
        for c in word.chars() {
            line.push(c);
            if wide(&line) > max && line.chars().count() > 1 { line.pop(); out.push(std::mem::replace(&mut line, c.to_string())); }
        }
    }
    if !line.is_empty() { out.push(line); }
    out
}

/// The title as big as it fits: in two lines, or three smaller ones, then cut short
fn fit(s: &str, max: f32, wide: &dyn Fn(&str, f32) -> f32) -> (Vec<String>, f32) {
    for (size, lines) in [(58.0, 2), (48.0, 3), (40.0, 4)] {
        let got = wrap(s, max, &|t| wide(t, size));
        if got.len() <= lines { return (got, size); }
    }
    let mut got = wrap(s, max, &|t| wide(t, 40.0));
    got.truncate(4);
    if let Some(l) = got.last_mut() {
        l.push('…');
        while wide(l, 40.0) > max && l.chars().count() > 2 { l.pop(); l.pop(); l.push('…'); }
    }
    (got, 40.0)
}

fn png(img: &image::RgbaImage) -> Option<Vec<u8>> {
    let mut b = std::io::Cursor::new(Vec::new());
    img.write_to(&mut b, image::ImageFormat::Png).ok()?;
    Some(b.into_inner())
}

/// The banner, as a PNG. `cover`: the game's picture, if there's one; `fonts`: your font's files, its regular first
pub fn draw(words: &Words, look: &Look, cover: Option<&[u8]>, fonts: Vec<Vec<u8>>) -> Result<Vec<u8>, String> {
    use base64::Engine;
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    let added: Vec<fontdb::ID> = fonts.into_iter().flat_map(|b| db.load_font_source(fontdb::Source::Binary(Arc::new(b))).to_vec()).collect();
    let mine: Vec<Face> = added.into_iter().filter_map(|id| db.face(id).and_then(|f| Some(Face { family: f.families.first()?.0.clone(), weight: f.weight.0 }))).collect();
    let own = |w: u16| Face { family: "Segoe UI".into(), weight: w };
    let light = mine.iter().min_by_key(|f| f.weight).cloned().unwrap_or_else(|| own(400));
    let bold = mine.iter().max_by_key(|f| f.weight).cloned().unwrap_or_else(|| own(700));
    let opt = usvg::Options { fontdb: Arc::new(db), font_family: "Segoe UI".into(), ..Default::default() };

    let data = |b: Vec<u8>| format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(b));
    // (the cover twice: blurred and dimmed behind it all, and as it is at the side)
    let art = cover.and_then(|b| image::load_from_memory(b).ok()).and_then(|img| {
        let mut back = image::imageops::blur(&img.resize_to_fill(138, 60, image::imageops::FilterType::Triangle).to_rgba8(), 3.0);
        for p in back.pixels_mut() { for c in &mut p.0[..3] { *c = (*c as f32 * 0.4) as u8; } }
        Some((data(png(&back)?), data(png(&img.resize_to_fill(405, 540, image::imageops::FilterType::CatmullRom).to_rgba8())?)))
    });
    let (c1, c2) = (esc(&look.c1), esc(&look.c2));
    let mut s = format!(r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="{W}" height="{H}"><defs><linearGradient id="g"><stop offset="0" stop-color="{c1}"/><stop offset="1" stop-color="{c2}"/></linearGradient><filter id="s" x="-30%" y="-30%" width="160%" height="160%"><feGaussianBlur stdDeviation="16"/></filter><clipPath id="c"><rect x="48" y="54" width="270" height="360" rx="18"/></clipPath></defs><rect width="{W}" height="{H}" fill="#0f1116"/>"##);
    let x = match &art {
        Some((back, side)) => {
            s += &format!(r##"<image xlink:href="{back}" width="{W}" height="{H}" preserveAspectRatio="none"/><rect x="48" y="62" width="270" height="360" rx="18" fill="#000" opacity="0.6" filter="url(#s)"/><image xlink:href="{side}" x="48" y="54" width="270" height="360" clip-path="url(#c)"/>"##);
            362.0
        }
        None => { s += &format!(r##"<rect width="{W}" height="{H}" fill="url(#g)" opacity="0.28"/>"##); 64.0 }
    };
    let room = W as f32 - x - 48.0;
    let (title, under) = match (words.title.trim(), words.who.trim(), words.game.trim()) {
        ("", who, game) => (who, game.to_string()),
        (t, who, "") => (t, who.to_string()),
        (t, "", game) => (t, game.to_string()),
        (t, who, game) => (t, format!("{who} · {game}")),
    };
    let (lines, size) = fit(title, room, &|t, z| width(&opt, &bold, z, t));
    // (who and what, in one line: smaller if it has to be)
    let small = { let w = width(&opt, &light, 34.0, &under); if w > room { (34.0 * room / w).max(18.0) } else { 34.0 } };
    let tall = 46.0 + 20.0 + lines.len() as f32 * size * 1.16 + if under.is_empty() { 0.0 } else { 14.0 + small };
    let mut y = ((H as f32 - 12.0 - tall) / 2.0).max(16.0);
    let pill = width(&opt, &bold, 26.0, &words.pill);
    // (dark words on light colours, white on dark ones)
    let (a, b) = (rgb(&look.c1), rgb(&look.c2));
    let light_of = |c: [u8; 3]| 0.299 * c[0] as f32 + 0.587 * c[1] as f32 + 0.114 * c[2] as f32;
    let ink = if (light_of(a) + light_of(b)) / 2.0 > 125.0 { "#08090c" } else { "#ffffff" };
    s += &format!(r#"<rect x="{x}" y="{y}" width="{}" height="46" rx="23" fill="url(#g)"/>"#, pill + 48.0);
    s += &text(&opt, x + 24.0, y + 32.5, 26.0, &bold, ink, &words.pill);
    y += 66.0;
    for l in &lines { s += &text(&opt, x, y + size * 0.9, size, &bold, "#ffffff", l); y += size * 1.16; }
    if !under.is_empty() { s += &text(&opt, x, y + 14.0 + small * 0.8, small, &light, "#d5d9ea", &under); }
    s += &format!(r#"<rect y="{}" width="{W}" height="12" fill="url(#g)"/></svg>"#, H - 12);

    let tree = usvg::Tree::from_str(&s, &opt).map_err(|e| e.to_string())?;
    let mut p = resvg::tiny_skia::Pixmap::new(W, H).ok_or("no room")?;
    resvg::render(&tree, Default::default(), &mut p.as_mut());
    // (solid all over: nothing to un-premultiply)
    png(&image::RgbaImage::from_raw(W, H, p.data().to_vec()).ok_or("no picture")?).ok_or_else(|| "it couldn't be saved".into())
}

/// A post made ready: its edge in your colour, and its banner's place filled, or, with none drawn, its words there instead
pub fn dress(body: &mut Value, words: &Words, look: &Look, drawn: bool) {
    let c = rgb(&look.c1);
    let Some(inner) = body["components"].as_array_mut().and_then(|l| l.first_mut()) else { return };
    if inner["accent_color"].is_null() { inner["accent_color"] = json!((c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32); }
    let alt: String = [&words.title, &words.who, &words.game].iter().filter(|x| !x.trim().is_empty()).map(|x| x.as_str()).collect::<Vec<_>>().join(", ").chars().take(900).collect();
    for p in inner["components"].as_array_mut().into_iter().flatten().filter(|p| p["type"] == GALLERY) {
        *p = if drawn { json!({ "type": GALLERY, "items": [{ "media": { "url": format!("attachment://{FILE}") }, "description": alt }] }) }
            else { json!({ "type": TEXT, "content": p["instead"].as_str().filter(|t| !t.is_empty()).unwrap_or("## Live Now") }) };
    }
    body["attachments"] = if drawn { json!([{ "id": 0, "filename": FILE }]) } else { json!([]) };
}

/// The post and its picture as one form, as Discord takes files: its content type, and itself
pub fn form(body: &Value, png: &[u8]) -> (String, Vec<u8>) {
    let edge = "OmniPulseLivePost5c1e7a90b3d2";
    let mut b = format!("--{edge}\r\nContent-Disposition: form-data; name=\"payload_json\"\r\nContent-Type: application/json\r\n\r\n{body}\r\n--{edge}\r\nContent-Disposition: form-data; name=\"files[0]\"; filename=\"{FILE}\"\r\nContent-Type: image/png\r\n\r\n").into_bytes();
    b.extend_from_slice(png);
    b.extend_from_slice(format!("\r\n--{edge}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={edge}"), b)
}

/// Where a post goes: a new one, or (by its number) the one that's there
pub fn address(hook: &str, id: &str, laid_out: bool) -> Result<reqwest::Url, String> {
    let mut to = reqwest::Url::parse(hook).map_err(|e| e.to_string())?;
    if id.is_empty() { to.query_pairs_mut().append_pair("wait", "true"); } else { let p = format!("{}/messages/{id}", to.path().trim_end_matches('/')); to.set_path(&p); }
    if laid_out { to.query_pairs_mut().append_pair("with_components", "true"); }
    Ok(to)
}

/// The game's picture, if it can be had
async fn cover(c: &reqwest::Client, url: &str) -> Option<Vec<u8>> {
    if !url.starts_with("https://") { return None; }
    let r = c.get(url).timeout(std::time::Duration::from_secs(5)).send().await.ok()?.error_for_status().ok()?;
    if r.content_length().is_some_and(|n| n > 12_000_000) { return None; }
    r.bytes().await.ok().map(|b| b.to_vec())
}

/// Sends it: with `banner` (its words, and the cover's address), the banner drawn and sent too. What comes back: its number
pub async fn send(hook: &str, mut body: Value, id: &str, banner: &Value, look: Look) -> Result<String, String> {
    let c = reqwest::Client::builder().timeout(std::time::Duration::from_secs(12)).build().map_err(|e| e.to_string())?;
    let to = address(hook, id, body["components"].is_array())?;
    let mut picture = None;
    if banner.is_object() {
        let w = |k: &str| banner[k].as_str().unwrap_or("").to_string();
        let words = Words { title: w("title"), who: w("who"), game: w("game"), pill: w("pill") };
        let pic = cover(&c, &w("box")).await;
        let fonts = crate::webfonts::files(&look.font).await;
        let (w2, l2) = (words.clone(), look.clone());
        picture = match tokio::task::spawn_blocking(move || draw(&w2, &l2, pic.as_deref(), fonts)).await.map_err(|e| e.to_string()).and_then(|r| r) {
            Ok(p) => Some(p),
            Err(e) => { omnipulse_core::diag::note(&format!("live post: no banner drawn: {e}")); None }
        };
        dress(&mut body, &words, &look, picture.is_some());
    }
    let r = if id.is_empty() { c.post(to) } else { c.patch(to) };
    let r = match &picture {
        Some(p) => { let (kind, b) = form(&body, p); r.header("Content-Type", kind).body(b) }
        None => r.header("Content-Type", "application/json").body(body.to_string()),
    };
    // (what went wrong, without the address: it's private)
    let r = r.send().await.map_err(|e| e.without_url().to_string())?;
    let ok = r.status();
    let said: Value = r.text().await.ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or(Value::Null);
    if !ok.is_success() {
        let why: String = said["message"].as_str().unwrap_or("").chars().take(160).collect();
        return Err(format!("Discord said {ok}{}{why}", if why.is_empty() { "" } else { ": " }));
    }
    Ok(said["id"].as_str().unwrap_or("").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look() -> Look { Look { c1: "#8e9bff".into(), c2: "#b48eff".into(), font: String::new() } }
    fn words(t: &str) -> Words { Words { title: t.into(), who: "YourName".into(), game: "Neon Drift".into(), pill: "LIVE NOW".into() } }

    #[test]
    fn a_title_fits_however_long_it_is() {
        // (every letter as wide as half its size)
        let wide = |t: &str, z: f32| t.chars().count() as f32 * z * 0.5;
        assert_eq!(fit("ranked until I cry", 690.0, &wide), (vec!["ranked until I cry".to_string()], 58.0));
        for t in ["word ".repeat(40), "x".repeat(400), "長い題名".repeat(60)] {
            let (l, z) = fit(&t, 690.0, &wide);
            assert!(l.len() <= 4 && l.iter().all(|x| wide(x, z) <= 690.0) && l.last().unwrap().ends_with('…'), "{l:?}");
        }
        assert!(fit("", 690.0, &wide).0.is_empty());
    }

    #[test]
    fn the_banner_is_drawn_with_its_words_and_cover() {
        let mut cover = image::RgbaImage::new(285, 380);
        for (x, y, p) in cover.enumerate_pixels_mut() { *p = image::Rgba([255 - (y / 2) as u8, 90 + (x / 4) as u8, 120, 255]); }
        let cover = png(&cover).unwrap();
        let out = std::env::var("OMNIPULSE_LIVECARD_OUT").ok();
        let mut seen = Vec::new();
        for (i, (w, c)) in [(words("ranked until I cry"), Some(&cover[..])), (words("DROPS ON | trying to finish the whole <hardcore> run & not lose my mind 😂 | day 14 | !discord !merch"), Some(&cover[..])), (words("初見さん歓迎！のんびりゲーム配信"), None), (words(""), Some(b"not a picture"))].into_iter().enumerate() {
            let b = draw(&w, &look(), c, vec![]).unwrap();
            let img = image::load_from_memory(&b).unwrap().to_rgba8();
            assert_eq!(img.dimensions(), (W, H));
            // (white words on it, the bar in your colour along the bottom, and light enough to send)
            assert!(img.pixels().filter(|p| p.0[..3].iter().all(|c| *c > 240)).count() > 1500, "{i}");
            assert_eq!(img.get_pixel(0, H - 4).0[..3], [0x8e, 0x9b, 0xff]);
            assert!(b.len() < 4_000_000, "{}", b.len());
            if let Some(d) = &out { std::fs::write(format!("{d}/live{i}.png"), &b).unwrap(); }
            seen.push(b);
        }
        assert!(seen.windows(2).all(|p| p[0] != p[1]));
    }

    #[test]
    fn a_post_has_its_picture_or_its_words() {
        let body = json!({ "flags": 32768, "components": [{ "type": 17, "components": [{ "type": 12, "instead": "## Hi" }, { "type": 10, "content": "I'm live!" }] }] });
        let (mut a, mut b) = (body.clone(), body);
        dress(&mut a, &words("Hi"), &look(), true);
        assert_eq!(a["components"][0]["accent_color"], 0x8e9bff);
        assert_eq!(a["components"][0]["components"][0], json!({ "type": 12, "items": [{ "media": { "url": "attachment://live.png" }, "description": "Hi, YourName, Neon Drift" }] }));
        assert_eq!(a["attachments"], json!([{ "id": 0, "filename": "live.png" }]));
        dress(&mut b, &words("Hi"), &look(), false);
        assert_eq!((&b["components"][0]["components"][0], &b["attachments"]), (&json!({ "type": 10, "content": "## Hi" }), &json!([])));
        let (kind, f) = form(&a, b"PNGDATA");
        let t = String::from_utf8(f).unwrap();
        let edge = kind.split("boundary=").nth(1).unwrap();
        assert_eq!(t.matches(edge).count(), 3);
        assert!(t.contains("name=\"files[0]\"; filename=\"live.png\"") && t.contains("\r\n\r\nPNGDATA\r\n--") && t.ends_with("--\r\n"));
    }

    #[test]
    fn a_post_goes_to_its_own_address() {
        let h = "https://discord.com/api/webhooks/1/x";
        assert_eq!(address(h, "", false).unwrap().as_str(), "https://discord.com/api/webhooks/1/x?wait=true");
        assert_eq!(address(h, "", true).unwrap().as_str(), "https://discord.com/api/webhooks/1/x?wait=true&with_components=true");
        assert_eq!(address(&format!("{h}?thread_id=5"), "77", true).unwrap().as_str(), "https://discord.com/api/webhooks/1/x/messages/77?thread_id=5&with_components=true");
    }
}
