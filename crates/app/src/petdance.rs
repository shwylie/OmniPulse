//! The Desk Pet as a visualiser, in the app: its own page (cat.html with ?dance) run in the script engine with just
//! enough of a browser for it (petdance.js), so it's always the pet you've set up. Its dance is drawn once, away from the
//! app's window: a bar of four beats, a few pictures of it listening, and one of it still. Then it's only which to show

use crate::cat;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Its pictures: how big, and how many to a beat (a bar's four)
const W: u32 = 560;
const H: u32 = 460;
const PER_BEAT: usize = 10;
const BIG: f32 = 1.6;
/// Listening, before a song's beat is known: its head from one side over to the other
const LISTEN: usize = 12;
type Pic = SharedPixelBuffer<Rgba8Pixel>;
#[derive(Default)]
struct Drawn { dance: Vec<Pic>, listen: Vec<Pic>, still: Option<Pic> }

struct Pet { opts: (String, bool), coming: Arc<Mutex<Option<Drawn>>>, dance: Vec<Image>, listen: Vec<Image>, still: Option<Image>, unsure: Option<Instant> }
thread_local! { static PET: RefCell<Option<Pet>> = const { RefCell::new(None) }; }

/// Its desk, drawn by itself as big as it's shown: right across, however wide that is
struct Desk { key: (String, u32, u32), coming: Arc<Mutex<Option<Pic>>>, pic: Option<Image> }
thread_local! { static DESK: RefCell<Option<Desk>> = const { RefCell::new(None) }; }

/// Let go of, when another style's picked or nothing's shown
pub fn stop() { PET.with(|p| *p.borrow_mut() = None); DESK.with(|d| *d.borrow_mut() = None); ADRIFT.with(|a| *a.borrow_mut() = None); }

/// Other pets, drifting past behind yours in the galaxy, in their beds: asleep, looking about, or up to something; and
/// some going slowly around in a chair. Drawn once, the first time they're wanted: each its pictures, one after another
static BEDS: std::sync::OnceLock<Vec<Vec<String>>> = std::sync::OnceLock::new();
static MAKING: std::sync::Once = std::sync::Once::new();
struct Drifting { coming: Arc<Mutex<Option<Vec<Vec<Pic>>>>>, pics: Vec<Vec<Image>>, asked: bool }
thread_local! { static ADRIFT: RefCell<Option<Drifting>> = const { RefCell::new(None) }; }
/// Who's out there: an animal, its coat or breed, and what it's doing (the ones in chairs last: they come by more often)
const CROWD: [(&str, &str, &str); 38] = [
    ("cat", "ginger", "asleep"), ("bunny", "", "awake"), ("dog", "corgi", "asleep"), ("fox", "", "book"), ("cat", "calico", "asleep"), ("frog", "", "awake"), ("panda", "", "asleep"), ("dog", "shiba", "awake"),
    ("penguin", "", "asleep"), ("cat", "white", "book"), ("sheep", "", "asleep"), ("raccoon", "", "snack"), ("dog", "husky", "asleep"), ("duck", "", "awake"), ("cat", "grey", "phone"), ("horse", "", "awake"),
    ("axolotl", "", "asleep"), ("dog", "dalmatian", "phone"), ("redpanda", "", "asleep"), ("cat", "siamese", "awake"), ("dolphin", "", "asleep"), ("bear", "", "snack"), ("dog", "pug", "asleep"), ("hamster", "", "snack"),
    ("capybara", "", "asleep"), ("cat", "tuxedo", "smoke"), ("frog", "", "book"), ("raccoon", "", "smoke"), ("bunny", "", "phone"), ("dog", "beagle", "book"), ("panda", "", "snack"), ("cat", "cream", "asleep"),
    ("tiger", "", "asleep"), ("crab", "", "awake"), ("tiger", "", "book"), ("crab", "gold", "asleep"),
    ("cat", "ginger", "chair"), ("duck", "", "chair"),
];
const CHAIRS: usize = 2;
/// Once around in its chair: how many pictures, and how long each is up (ms)
const TURN: usize = 30;
const TURN_MS: f64 = 100.0;

/// One of them, as its pictures
fn in_bed(n: usize) -> Result<Vec<String>, String> {
    let (animal, coat, doing) = CROWD[n];
    let set = serde_json::json!({ "catAnimal": animal, "catFur": if animal == "cat" { coat } else { "" }, "catDog": if animal == "dog" { coat } else { "" }, "catCrab": if animal == "crab" { coat } else { "" }, "catPlace": "bed", "catBed": if n % 3 == 1 { "grey" } else { "cosy" } });
    let mut o = crate::botpage::cat_config(set.as_object().ok_or("no settings")?, ("#8e9bff".into(), "#ff7ac8".into()));
    o["adrift"] = doing.into();
    let p = Page::open(&o.to_string(), true, 800, 600)?;
    if doing != "chair" { p.to(5100.0)?; return Ok(vec![p.text("petAdrift()")?]); }
    p.to(2400.0)?;
    (0..TURN).map(|_| { let s = p.text("petAdrift()")?; p.to(TURN_MS)?; Ok(s) }).collect()
}

/// All of them, once they're drawn (that's begun the first time this is asked)
fn beds() -> Option<&'static Vec<Vec<String>>> {
    MAKING.call_once(|| {
        std::thread::Builder::new().name("pets adrift".into()).spawn(|| {
            // (one that couldn't be drawn has the first one's place taken, so the ones in chairs stay last)
            let mut all: Vec<Vec<String>> = (0..CROWD.len()).map(|n| in_bed(n).unwrap_or_else(|e| { eprintln!("a pet adrift couldn't be drawn: {e}"); Vec::new() })).collect();
            all.retain(|x| !x.is_empty());
            let _ = BEDS.set(all);
        }).ok();
    });
    BEDS.get()
}

/// For the stream's page: their pictures, as a list of lists (empty till they're drawn)
pub fn beds_json() -> String { beds().and_then(|b| serde_json::to_string(b).ok()).unwrap_or_else(|| "[]".into()) }

/// Where each of them is by now, in screens' heights from the middle: across, down, how wide, how far turned, how clear;
/// and which of them it is. Each goes slowly across, one way and then, as another, the next; the near ones a little
/// faster. (vis.html's `adrift` does the same)
const FAR: [f32; 18] = [0.30, 0.19, 0.18, 0.16, 0.14, 0.13, 0.12, 0.11, 0.10, 0.095, 0.09, 0.085, 0.08, 0.075, 0.07, 0.065, 0.06, 0.055];
fn place(i: usize, secs: f64, wide: f32, count: usize) -> (f32, f32, f32, f32, f32, usize) {
    let h = |a: f64| (a * 127.1 + 311.7).sin().mul_add(43758.5453, 0.0).rem_euclid(1.0);
    let w = FAR[i % FAR.len()] as f64;
    let at = secs / (230.0 - 330.0 * w) + h(i as f64 + 0.5);
    let (n, u) = (at.floor(), at.fract());
    let k = i as f64 * 17.0 + n * 3.7;
    let way = (h(k + 1.0) - 0.5) * 1.1 + if h(k + 2.0) > 0.5 { std::f64::consts::PI } else { 0.0 };
    let (cx, cy) = ((h(k + 3.0) - 0.5) * wide as f64 * 0.3, (h(k + 4.0) - 0.5) * 0.7 - 0.14);
    // (far enough that it starts and ends out of view, whichever way it goes)
    let on = (u - 0.5) * (wide as f64 * 1.55 + w * 2.2);
    let turn = (h(k + 5.0) - 0.5) * 80.0 + (u - 0.5) * (h(k + 6.0) - 0.5) * 140.0;
    let bob = (secs * 0.45 + i as f64 * 2.1).sin() * 0.008;
    ((cx + way.cos() * on) as f32, (cy + way.sin() * on + bob) as f32, w as f32, turn as f32, (0.5 + 1.4 * w).min(0.92) as f32, pick(h(k + 7.0), count))
}

/// Which of them comes by, by chance (0 to 1): any, the ones in chairs twice as often
fn pick(by: f64, count: usize) -> usize {
    let n = (by * (count + CHAIRS) as f64) as usize;
    if n < count { n } else { count.saturating_sub(1 + (n - count) % CHAIRS) }
}

/// The pets drifting past, for a view this many times as wide as it's high (none till they're drawn)
pub fn adrift(secs: f64, wide: f32) -> Vec<crate::Adrift> {
    let Some(beds) = beds() else { return Vec::new() };
    ADRIFT.with(|a| {
        let mut a = a.borrow_mut();
        let a = a.get_or_insert_with(|| Drifting { coming: Arc::new(Mutex::new(None)), pics: Vec::new(), asked: false });
        if !a.asked {
            a.asked = true;
            let to = a.coming.clone();
            std::thread::Builder::new().name("pets adrift".into()).spawn(move || {
                let svg = pictures();
                let all = beds.iter().map(|l| l.iter().filter_map(|s| {
                    // (the ones of many pictures smaller: there's a lot of them to keep)
                    let k = if l.len() > 1 { 0.75 } else { 1.0 };
                    raster(s, &svg, (385.0 * k) as u32, (295.0 * k) as u32, resvg::tiny_skia::Transform::from_scale(k, k)).ok()
                }).map(|mut p| {
                    // (dimmed, and a little blue: it's dark out there)
                    for x in p.make_mut_bytes().chunks_exact_mut(4) { x[0] = (x[0] as u32 * 66 / 100) as u8; x[1] = (x[1] as u32 * 69 / 100) as u8; x[2] = (x[2] as u32 * 80 / 100) as u8; }
                    p
                }).collect()).collect();
                if let Ok(mut t) = to.lock() { *t = Some(all); }
            }).ok();
        }
        if let Some(p) = a.coming.lock().ok().and_then(|mut c| c.take()) { a.pics = p.into_iter().map(|l: Vec<Pic>| l.into_iter().map(Image::from_rgba8_premultiplied).collect()).filter(|l: &Vec<Image>| !l.is_empty()).collect(); }
        if a.pics.is_empty() { return Vec::new(); }
        // (the far ones first, the near ones over them)
        (0..FAR.len()).rev().map(|i| { let (x, y, w, turn, clear, n) = place(i, secs, wide, a.pics.len()); let l = &a.pics[n];
            // (a chair's taller than a bed: as big a pet needs more room)
            let w = if l.len() > 1 { w * 1.4 } else { w };
            crate::Adrift { pic: l[(secs * 1000.0 / TURN_MS + i as f64 * 7.0) as usize % l.len()].clone(), x, y, w, turn, clear } }).collect()
    })
}

/// The desk you've set up for it, as a picture this big (none yet while it's first drawn; the last one while it's drawn
/// again)
pub fn desk(w: u32, h: u32) -> Option<Image> {
    let key = (cat::saved(), w.clamp(64, 3840), h.clamp(64, 2160));
    DESK.with(|d| {
        let mut d = d.borrow_mut();
        if d.as_ref().is_none_or(|x| x.key != key) {
            let pic = d.take().and_then(|x| x.pic);
            let coming = Arc::new(Mutex::new(None));
            let (to, k) = (coming.clone(), key.clone());
            std::thread::Builder::new().name("pet desk".into()).spawn(move || match draw_desk(&k.0, k.1, k.2) {
                Ok(p) => { if let Ok(mut t) = to.lock() { *t = Some(p); } }
                Err(e) => eprintln!("the visualiser's desk couldn't be drawn: {e}"),
            }).ok();
            *d = Some(Desk { key, coming, pic });
        }
        let x = d.as_mut()?;
        if let Some(p) = x.coming.lock().ok().and_then(|mut c| c.take()) { x.pic = Some(Image::from_rgba8_premultiplied(p)); }
        x.pic.clone()
    })
}

/// The picture for now: on the song's beat, or listening for it (none yet while it's first drawn). Drawn bigger for the
/// full screen, so its lines are sharp there
pub fn now(beat: Option<(f64, f64, f32)>, big: bool) -> Option<Image> {
    let opts = (cat::saved(), big);
    PET.with(|p| {
        let mut p = p.borrow_mut();
        // (another pet, or its hat changed: drawn again, the last one staying up till it's done)
        if p.as_ref().is_none_or(|x| x.opts != opts) {
            let old = p.take();
            let coming = Arc::new(Mutex::new(None));
            let (to, o) = (coming.clone(), opts.clone());
            std::thread::Builder::new().name("pet".into()).spawn(move || match draw(&o.0, if o.1 { BIG } else { 1.0 }) {
                Ok(d) => { if let Ok(mut t) = to.lock() { *t = Some(d); } }
                Err(e) => eprintln!("the visualiser's pet couldn't be drawn: {e}"),
            }).ok();
            let (dance, listen, still) = old.map(|x| (x.dance, x.listen, x.still)).unwrap_or_default();
            *p = Some(Pet { opts, coming, dance, listen, still, unsure: None });
        }
        let x = p.as_mut()?;
        let new = x.coming.lock().ok().and_then(|mut c| c.take());
        if let Some(d) = new {
            let pics = |l: Vec<Pic>| l.into_iter().map(Image::from_rgba8_premultiplied).collect();
            (x.dance, x.listen, x.still) = (pics(d.dance), pics(d.listen), d.still.map(Image::from_rgba8_premultiplied));
        }
        match beat {
            Some((b, _, _)) => { x.unsure = None; x.dance.get(frame_of(b).min(x.dance.len().saturating_sub(1))).cloned() }
            None => {
                let s = x.unsure.get_or_insert_with(Instant::now).elapsed().as_secs_f32();
                if s < 1.0 { return x.still.clone(); }
                x.listen.get(listen_of(s - 1.0).min(x.listen.len().saturating_sub(1))).cloned()
            }
        }
    })
}

/// Which picture of the bar a moment in the song is (its beats, from a bar's first)
fn frame_of(beat: f64) -> usize { ((beat.rem_euclid(4.0) * PER_BEAT as f64) as usize).min(4 * PER_BEAT - 1) }
/// Listening: over to one side, held there a while, then back to the other
fn listen_of(secs: f32) -> usize {
    let (n, t) = ((secs / 3.4) as u32, (secs / 3.4).fract());
    let k = ((t * 4.0).min(1.0) * (LISTEN - 1) as f32).round() as usize;
    if n % 2 == 0 { k } else { LISTEN - 1 - k }
}

/// Its page, run with its settings (`see`: its desk see-through), in a view this big
struct Page { rt: rquickjs::Runtime, ctx: rquickjs::Context }
impl Page {
    fn open(opts: &str, see: bool, w: u32, h: u32) -> Result<Page, String> {
        let html = omnipulse_core::widget::pet_page();
        let (a, b) = (html.find("<script>").ok_or("no script")? + 8, html.rfind("</script>").ok_or("no script")?);
        let mut o: serde_json::Value = serde_json::from_str(opts).map_err(|e| e.to_string())?;
        if see { o["see"] = true.into(); }
        let rt = rquickjs::Runtime::new().map_err(|e| e.to_string())?;
        // (its picture's a big drawing, built up part by part)
        rt.set_max_stack_size(1 << 20);
        let ctx = rquickjs::Context::full(&rt).map_err(|e| e.to_string())?;
        let p = Page { rt, ctx };
        p.run(include_str!("petdance.js"))?;
        p.run(&format!("petView({w}, {h}); petSet({o});"))?;
        p.run(&html[a..b])?;
        Ok(p)
    }
    fn run(&self, code: &str) -> Result<(), String> {
        self.ctx.with(|c| c.eval::<(), _>(code).map_err(|e| match e { rquickjs::Error::Exception => format!("{:?}", c.catch()), e => e.to_string() }))?;
        while self.rt.is_job_pending() { let _ = self.rt.execute_pending_job(); }
        Ok(())
    }
    fn to(&self, ms: f64) -> Result<(), String> { let n = (ms / 16.0).round().max(1.0) as usize; for _ in 0..n { self.run(&format!("petStep({})", ms / n as f64))?; } Ok(()) }
    fn text(&self, code: &str) -> Result<String, String> { self.ctx.with(|c| c.eval(code).map_err(|e| e.to_string())) }
}

/// Every picture, for a pet's settings, this much bigger than its page
fn draw(opts: &str, k: f32) -> Result<Drawn, String> {
    let p = Page::open(opts, true, 800, 600)?;
    let svg = pictures();
    let mut last: Vec<Pic> = Vec::new();
    // (one it's drawn before is that one again, not another as big)
    let mut pic = || -> Result<Pic, String> {
        let new = raster(&p.text("petSvg()")?, &svg, (W as f32 * k) as u32, (H as f32 * k) as u32, resvg::tiny_skia::Transform::from_translate(-120.0, -120.0).post_scale(k, k))?;
        if let Some(same) = last.iter().find(|x| x.as_bytes() == new.as_bytes()) { return Ok(same.clone()); }
        last.push(new.clone());
        Ok(new)
    };
    let mut d = Drawn::default();
    // still, then a song whose beat isn't known: listening, from the first side over to the second
    p.to(1500.0)?;
    d.still = Some(pic()?);
    p.run("petSong(0)")?;
    p.to(1300.0 + 3400.0 * 2.0)?;
    for _ in 0..LISTEN { d.listen.push(pic()?); p.to(850.0 / (LISTEN - 1) as f64)?; }
    // dancing: once it's into it, a bar of it (500 ms a beat, from a bar's first)
    p.run("petSong(500)")?;
    p.to(6000.0)?;
    p.run("petBar()")?;
    for _ in 0..4 * PER_BEAT { d.dance.push(pic()?); p.to(500.0 / PER_BEAT as f64)?; }
    Ok(d)
}

/// The desk alone, right across a view this big. (Laid out as VizPetView lays the pet: 600 of its page's units to the
/// view's shorter side, the page's middle in the view's middle, its foot at the view's)
fn draw_desk(opts: &str, w: u32, h: u32) -> Result<Pic, String> {
    let p = Page::open(opts, false, w, h)?;
    p.to(100.0)?;
    let u = w.min(h) as f32 / 600.0;
    let (bw, bh) = (w as f32 / u, h as f32 / u);
    let svg = p.text(&format!("petDesk('{} {} {bw} {bh}', {w}, {h})", 400.0 - bw / 2.0, 600.0 - bh))?;
    raster(&svg, &pictures(), w, h, Default::default())
}

/// (a picture of yours on the desk: read from where the app keeps it, as its page asks for it; nothing else is)
fn pictures() -> resvg::usvg::Options<'static> {
    let mut o = resvg::usvg::Options::default();
    o.image_href_resolver.resolve_string = Box::new(|href, _| {
        use resvg::usvg::ImageKind;
        let name = href.strip_prefix("/overlay/").filter(|n| !n.starts_with('.') && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'))?;
        let b = Arc::new(std::fs::read(omnipulse_core::data_dir().ok()?.join("overlay-media").join(name)).ok()?);
        Some(match b.get(..12)? {
            [0x89, b'P', b'N', b'G', ..] => ImageKind::PNG(b),
            [0xff, 0xd8, ..] => ImageKind::JPEG(b),
            [b'G', b'I', b'F', ..] => ImageKind::GIF(b),
            [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P'] => ImageKind::WEBP(b),
            _ => return None,
        })
    });
    o
}

/// A drawing of its page's, as a picture this big
fn raster(svg: &str, opt: &resvg::usvg::Options, w: u32, h: u32, at: resvg::tiny_skia::Transform) -> Result<Pic, String> {
    let tree = resvg::usvg::Tree::from_str(svg, opt).map_err(|e| e.to_string())?;
    let mut p = resvg::tiny_skia::Pixmap::new(w, h).ok_or("no room")?;
    resvg::render(&tree, at, &mut p.as_mut());
    Ok(SharedPixelBuffer::clone_from_slice(p.data(), w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pet_on_your_stream_dances_in_the_app() {
        let set = serde_json::json!({ "catFur": "ginger", "catHat": "crown" });
        let o = crate::botpage::cat_config(set.as_object().unwrap(), ("#8e9bff".into(), "#ff7ac8".into()));
        let d = draw(&o.to_string(), 1.0).unwrap();
        assert_eq!((d.dance.len(), d.listen.len(), d.still.is_some()), (4 * PER_BEAT, LISTEN, true));
        let differ = |a: &Pic, b: &Pic| a.as_bytes().chunks(4).zip(b.as_bytes().chunks(4)).filter(|(a, b)| a != b).count();
        // each beat its own: one paw down, then the other; and between them neither
        assert!(differ(&d.dance[0], &d.dance[PER_BEAT]) > 4000);
        assert!(differ(&d.dance[0], &d.dance[PER_BEAT / 2]) > 4000);
        // the bar goes around without a jump
        assert!(differ(&d.dance[0], &d.dance[4 * PER_BEAT - 1]) < differ(&d.dance[0], &d.dance[PER_BEAT]));
        // its fur's there, and around it nothing is
        assert!(d.still.as_ref().unwrap().as_bytes().chunks(4).filter(|p| p[0] == 0xf7 && p[1] == 0xae && p[2] == 0x5e).count() > 20_000);
        assert_eq!(d.still.as_ref().unwrap().as_bytes()[3], 0);
        if let Some(dir) = std::env::var_os("PET_SHOTS") {
            for (n, p) in [("still", d.still.as_ref().unwrap()), ("listen", &d.listen[0]), ("listen2", &d.listen[LISTEN - 1]), ("one", &d.dance[0]), ("between", &d.dance[5]), ("two", &d.dance[PER_BEAT])] {
                let mut m = resvg::tiny_skia::Pixmap::new(W, H).unwrap();
                m.data_mut().copy_from_slice(p.as_bytes());
                std::fs::write(std::path::Path::new(&dir).join(format!("pet-{n}.png")), m.encode_png().unwrap()).unwrap();
            }
        }
    }

    /// The pets drifting by: each drawn, in its bed; never still, never jumping, and always a few in view
    #[test]
    fn pets_drift_past() {
        for n in 0..CROWD.len() {
            let s = in_bed(n).unwrap();
            assert_eq!(s.len(), if CROWD[n].2 == "chair" { TURN } else { 1 });
            assert_eq!(CROWD[n].2 == "chair", n >= CROWD.len() - CHAIRS);
            let p = raster(&s[0], &pictures(), 385, 295, Default::default()).unwrap();
            let full = p.as_bytes().chunks(4).filter(|p| p[3] == 255).count();
            assert!(full > 15_000, "{:?}: {full}", CROWD[n]);
            // (its chair does go around)
            if s.len() > 1 { assert!(s[0] != s[TURN / 2]); }
            if let Some(dir) = std::env::var_os("PET_SHOTS") { std::fs::write(std::path::Path::new(&dir).join(format!("bed-{n:02}.svg")), &s[0]).unwrap(); }
        }
        assert_eq!((pick(0.0, 34), pick(0.9999, 34), pick(0.95, 34)), (0, 32, 33));
        for s in 0..2000 {
            let t = s as f64 * 3.0;
            let mut seen = 0;
            for i in 0..FAR.len() {
                let (a, b) = (place(i, t, 1.78, 34), place(i, t + 0.033, 1.78, 34));
                let inside = |p: &(f32, f32, f32, f32, f32, usize)| p.0.abs() < 0.89 + p.2 * 0.5 && p.1.abs() < 0.5 + p.2 * 0.5;
                if inside(&a) && inside(&b) { assert!((a.0 - b.0).hypot(a.1 - b.1) < 0.003 && a.5 == b.5, "{i} at {t}: {a:?} {b:?}"); }
                seen += inside(&a) as usize;
            }
            assert!(seen >= 3, "{seen} at {t}");
        }
        // (it's only ever another one, somewhere else, out of view)
        for wide in [0.56, 1.0, 1.78, 3.5] {
            for i in 0..FAR.len() {
                let mut was = place(i, 0.0, wide, 34);
                for s in 1..60_000 {
                    let now = place(i, s as f64 * 0.5, wide, 34);
                    if (now.0 - was.0).hypot(now.1 - was.1) > 0.1 {
                        for p in [was, now] { assert!(p.0.abs() > wide / 2.0 + p.2 * 0.8 || p.1.abs() > 0.5 + p.2 * 0.8, "{i} on a view of {wide}: {p:?}"); }
                    }
                    was = now;
                }
            }
        }
    }

    /// The full screen's desk: yours, right across it, and the pet not on it
    #[test]
    fn the_desk_goes_right_across() {
        let set = serde_json::json!({ "catFur": "ginger", "catTable": "wood" });
        let o = crate::botpage::cat_config(set.as_object().unwrap(), ("#8e9bff".into(), "#ff7ac8".into()));
        let d = draw_desk(&o.to_string(), 960, 540).unwrap();
        let at = |x: usize, y: usize| { let i = (y * 960 + x) * 4; let b = d.as_bytes(); [b[i], b[i + 1], b[i + 2], b[i + 3]] };
        assert_eq!((at(3, 530)[3], at(956, 530)[3], at(3, 5)[3], at(956, 5)[3]), (255, 255, 0, 0));
        assert!(!d.as_bytes().chunks(4).any(|p| p[..3] == [0xf7, 0xae, 0x5e]), "the pet's on it");
        if let Some(dir) = std::env::var_os("PET_SHOTS") {
            let mut m = resvg::tiny_skia::Pixmap::new(960, 540).unwrap();
            m.data_mut().copy_from_slice(d.as_bytes());
            std::fs::write(std::path::Path::new(&dir).join("desk.png"), m.encode_png().unwrap()).unwrap();
        }
    }

    /// Every animal can be drawn for it
    #[test]
    fn every_animal_dances() {
        for a in ["dog", "bunny", "fox", "bear", "panda", "redpanda", "raccoon", "hamster", "frog", "duck", "penguin", "capybara", "axolotl", "sheep", "horse", "dolphin", "tiger", "crab"] {
            let set = serde_json::json!({ "catAnimal": a });
            let o = crate::botpage::cat_config(set.as_object().unwrap(), ("#8e9bff".into(), "#ff7ac8".into()));
            let p = Page::open(&o.to_string(), true, 800, 600).unwrap();
            p.run("petSong(500)").unwrap(); p.to(1000.0).unwrap();
            let n = raster(&p.text("petSvg()").unwrap(), &pictures(), W, H, resvg::tiny_skia::Transform::from_translate(-120.0, -120.0)).unwrap();
            assert!(n.as_bytes().chunks(4).filter(|p| p[3] == 255).count() > 40_000, "{a}");
        }
    }

    /// Every one of a crab's shells too
    #[test]
    fn every_shell_dances() {
        for c in ["red", "silver", "gold", "sapphire", "emerald", "ruby", "diamond", "jet", "glimmer", "chrome", "vampire", "heat", "butter", "nebula", "kaleidoscope", "prismatic", "own"] {
            let set = serde_json::json!({ "catAnimal": "crab", "catCrab": c });
            let o = crate::botpage::cat_config(set.as_object().unwrap(), ("#8e9bff".into(), "#ff7ac8".into()));
            let p = Page::open(&o.to_string(), true, 800, 600).unwrap();
            p.run("petSong(500)").unwrap(); p.to(1000.0).unwrap();
            let n = raster(&p.text("petSvg()").unwrap(), &pictures(), W, H, resvg::tiny_skia::Transform::from_translate(-120.0, -120.0)).unwrap();
            assert!(n.as_bytes().chunks(4).filter(|p| p[3] == 255).count() > 40_000, "{c}");
        }
    }

    #[test]
    fn a_moment_is_its_own_picture() {
        assert_eq!((frame_of(0.0), frame_of(4.0), frame_of(-0.05), frame_of(1.0)), (0, 0, 4 * PER_BEAT - 1, PER_BEAT));
        assert_eq!((listen_of(0.0), listen_of(3.0), listen_of(3.5) > LISTEN / 2, listen_of(6.7)), (0, LISTEN - 1, true, 0));
    }
}
