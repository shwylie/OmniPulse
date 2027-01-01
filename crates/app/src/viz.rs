// Now Playing's visualiser: the sound as it's played (an engine tap, only while Now Playing shows one),
// as 32 bands from 40 Hz to 16 kHz, each 0 to 1, risen to at once and fallen from slowly, as a meter's.

use std::sync::Mutex;

/// The last of the sound, in mono, as it was sent out (a ring, written from `at`)
const RING: usize = 1 << 15;
/// (4096: a longer stretch of the sound each time, so the low end steadier)
const FFT: usize = 4096;
/// the Wave's points: the bands, eased into a curve between them
pub const CURVE: usize = 96;
pub const BANDS: usize = 32;

/// (mono for the bands; left and right too, for the GPU scenes)
struct Ring { buf: Vec<f32>, left: Vec<f32>, right: Vec<f32>, at: usize, rate: u32 }

static SOUND: Mutex<Option<Ring>> = Mutex::new(None);
/// each band as it's shown (falling slowly from its peaks), and each one's top (held, then falling)
static SHOWN: Mutex<[f32; BANDS]> = Mutex::new([0.0; BANDS]);
/// (each top, how many frames it's still held, and how fast it's falling)
static PEAKS: Mutex<[(f32, u32, f32); BANDS]> = Mutex::new([(0.0, 0, 0.0); BANDS]);
/// the song's own level, in dB: the loudest band of late, risen to at once and let down slowly (an automatic
/// gain, so a quiet song fills the view as a loud one does)
static LEVEL: Mutex<f32> = Mutex::new(-30.0);

/// (how much gravity pulls a falling top down, a frame at 30 a second)
const GRAVITY: f32 = 0.0018;

/// Each band's recent top (for Peaks): held for half a second, then falling, faster as it goes, as if it had
/// weight
pub fn peaks(b: &[f32; BANDS]) -> [f32; BANDS] {
    let mut p = PEAKS.lock().unwrap();
    let mut out = [0.0; BANDS];
    for (k, v) in b.iter().enumerate() {
        let (top, held, fall) = &mut p[k];
        if *v >= *top { *top = *v; *held = 15; *fall = 0.0; }
        else if *held > 0 { *held -= 1; }
        else { *fall += GRAVITY; *top = (*top - *fall).max(*v); if *top <= *v { *fall = 0.0; } }
        out[k] = *top;
    }
    out
}

/// How hard the beat is landing just now, 0 to 1: at its most on the beat, gone well before the next; a bar's first the
/// hardest, and softer where the song's soft
pub fn on_beat(beat: Option<(f64, f64, f32)>) -> f32 {
    let Some((n, _, loud)) = beat else { return 0.0 };
    // (from a touch before it, so it's seen as it's heard)
    let n = n + 0.04;
    let first = n.floor().rem_euclid(4.0) < 0.5;
    (-(n.fract().rem_euclid(1.0) as f32) * 4.2).exp() * if first { 1.0 } else { 0.72 } * (0.35 + 0.65 * loud)
}
/// The bands with the beat in them: the low end the most lifted, everything a little lower between beats
pub fn lift(mut b: [f32; BANDS], hit: f32, known: bool) -> [f32; BANDS] {
    if !known { return b; }
    for (k, v) in b.iter_mut().enumerate() { *v = (*v * (0.93 + hit * (0.3 - 0.2 * k as f32 / BANDS as f32))).min(1.0); }
    b
}
/// Pulse: a ring out from the cover on every beat, four at a time, each (how far out: 0 at the cover, 1 gone; how strong),
/// and how big the cover is. With no beat known, they go out slowly, as strong as the music is loud
pub fn pulse(beat: Option<(f64, f64, f32)>, level: f32, secs: f64) -> (Vec<(f32, f32)>, f32) {
    let (n, loud) = match beat { Some((n, _, l)) => (n + 0.04, l), None => (secs / 1.6, level * 0.6) };
    let rings = (0..4).map(|k| {
        let of = n.floor() - k as f64;
        let age = ((n - of) / 4.0) as f32;
        let first = beat.is_some() && of.rem_euclid(4.0) < 0.5;
        (age.powf(0.8), (1.0 - age).powf(1.6) * if first { 1.0 } else { 0.55 } * (0.3 + 0.7 * loud))
    }).collect();
    (rings, 1.0 + 0.07 * on_beat(beat) + 0.03 * level)
}

/// What the engine's tap feeds (its frames, stereo, at `rate`)
pub fn tap(rate: u32) -> omnipulse_audio::Tap {
    *SOUND.lock().unwrap() = Some(Ring { buf: vec![0.0; RING], left: vec![0.0; RING], right: vec![0.0; RING], at: 0, rate: rate.max(1) });
    Box::new(move |frames: &[f32]| {
        let Ok(mut g) = SOUND.lock() else { return };
        let Some(r) = g.as_mut() else { return };
        for f in frames.chunks_exact(2) {
            r.buf[r.at] = (f[0] + f[1]) * 0.5;
            r.left[r.at] = f[0];
            r.right[r.at] = f[1];
            r.at = (r.at + 1) % RING;
        }
    })
}

/// No more of it: its sound let go, its bands down
/// How loud it is now, 0 to 1, for the Glow: its low end counted most, the rest too (so a quiet intro
/// still moves it)
pub fn level(b: &[f32; BANDS]) -> f32 {
    let low = b[..8].iter().sum::<f32>() / 8.0;
    let all = b.iter().sum::<f32>() / BANDS as f32;
    (0.65 * low + 0.6 * all).min(1.0)
}

pub fn stop() {
    *SOUND.lock().unwrap() = None;
    *SHOWN.lock().unwrap() = [0.0; BANDS];
    *PEAKS.lock().unwrap() = [(0.0, 0, 0.0); BANDS];
    *LEVEL.lock().unwrap() = -30.0;
    *RING_TOP.lock().unwrap() = 0.08;
    *RING_EASE.lock().unwrap() = [Vec::new(), Vec::new()];
    *RING_BASS.lock().unwrap() = [0.0, 0.0];
    *HALO.lock().unwrap() = None;
}

/// The self-test's music (OMNIPULSE_SELFTEST: never heard, only drawn): a beat put straight into the tap's
/// sound, `t` seconds in (a kick on each beat, a bass note, hi-hats between), a frame's worth each call
pub fn test_feed(t: f32) {
    let Ok(mut g) = SOUND.lock() else { return };
    let Some(r) = g.as_mut() else { return };
    let rate = r.rate as f32;
    let n = (rate / 30.0) as usize;
    for i in 0..n {
        let x = t + i as f32 / rate;
        let beat = (x * 2.0).fract();
        let kick = (std::f32::consts::TAU * (55.0 + 90.0 * (-beat * 30.0).exp()) * x).sin() * (-beat * 9.0).exp() * 0.8;
        let bass = (std::f32::consts::TAU * 82.0 * x).sin() * 0.25 * (0.6 + 0.4 * (x * 0.5).sin());
        let half = ((x * 4.0).fract() - 0.5).abs();
        let hat = ((x * 9_871.0).sin() * (x * 13_331.0).sin()) * (-half * 40.0).exp() * 0.25;
        let pad = (std::f32::consts::TAU * 440.0 * x).sin() * 0.05 + (std::f32::consts::TAU * 2_200.0 * x).sin() * 0.03;
        r.buf[r.at] = kick + bass + hat + pad;
        r.left[r.at] = kick + bass + hat + pad;
        r.right[r.at] = kick + bass + hat * 0.6 + pad;
        r.at = (r.at + 1) % RING;
    }
}

/// The last `n` frames of the sound, left and right (the GPU scenes'), and its rate
pub fn stereo(n: usize) -> (Vec<f32>, Vec<f32>, u32) {
    let g = SOUND.lock().unwrap();
    let Some(r) = g.as_ref() else { return (vec![0.0; n], vec![0.0; n], 48_000) };
    let n = n.min(RING);
    let at = |v: &Vec<f32>| (0..n).map(|i| v[(r.at + RING - n + i) % RING]).collect::<Vec<f32>>();
    (at(&r.left), at(&r.right), r.rate)
}

/// The bands now: from the sound just sent to the speakers (the tap is fed as it's played), each 0 to 1
pub fn bands() -> [f32; BANDS] {
    let (window, rate) = {
        let g = SOUND.lock().unwrap();
        let Some(r) = g.as_ref() else { return [0.0; BANDS] };
        let end = r.at;
        let w: Vec<f32> = (0..FFT).map(|i| r.buf[(end + RING - FFT + i) % RING]).collect();
        (w, r.rate)
    };
    use realfft::RealFftPlanner;
    thread_local! { static PLAN: std::cell::RefCell<RealFftPlanner<f32>> = std::cell::RefCell::new(RealFftPlanner::new()); }
    let fft = PLAN.with(|p| p.borrow_mut().plan_fft_forward(FFT));
    // (a Hann window: no edge of the stretch heard as a click across every band)
    let mut input: Vec<f32> = window.iter().enumerate().map(|(i, v)| v * (0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / FFT as f32).cos())).collect();
    let mut spec = fft.make_output_vec();
    if fft.process(&mut input, &mut spec).is_err() { return [0.0; BANDS]; }
    let hz_per = rate as f32 / FFT as f32;
    let mut db = [0.0f32; BANDS];
    let (lo, hi) = (40.0f32, 16_000.0f32);
    for (b, o) in db.iter_mut().enumerate() {
        let f0 = lo * (hi / lo).powf(b as f32 / BANDS as f32);
        let f1 = lo * (hi / lo).powf((b + 1) as f32 / BANDS as f32);
        let (k0, k1) = ((f0 / hz_per) as usize, ((f1 / hz_per) as usize).max((f0 / hz_per) as usize + 1));
        let peak = spec[k0.min(spec.len() - 1)..k1.min(spec.len())].iter().map(|c| c.norm()).fold(0.0f32, f32::max);
        *o = 20.0 * (peak / (FFT as f32 / 4.0)).max(1e-6).log10() + tilt(f0 * (f1 / f0).sqrt());
    }
    // (read against the song's own level: its loudest band near the top, 48 dB under it at the foot)
    let loudest = db.iter().cloned().fold(-120.0f32, f32::max);
    let level = {
        let mut l = LEVEL.lock().unwrap();
        *l = if loudest > *l { loudest } else { (*l - 0.12).max(loudest).max(-42.0) };
        *l
    };
    let mut out = [0.0f32; BANDS];
    for (o, d) in out.iter_mut().zip(db) { *o = ((d - level + 48.0) / 48.0 * 0.94).clamp(0.0, 1.0); }
    // smoothed: each band a little of its neighbours (no one bar flickering alone), then eased towards
    // where it is now, rising faster than it falls (a meter's ballistics, not a jump each frame)
    let spread: Vec<f32> = (0..BANDS).map(|k| {
        let (l, r) = (out[k.saturating_sub(1)], out[(k + 1).min(BANDS - 1)]);
        0.25 * l + 0.5 * out[k] + 0.25 * r
    }).collect();
    let mut shown = SHOWN.lock().unwrap();
    for (s, v) in shown.iter_mut().zip(spread) { *s += (v - *s) * if v > *s { 0.38 } else { 0.14 }; }
    *shown
}

/// How much a band at `hz` is lifted (dB): music is quieter the higher it goes, so the highs are lifted
/// (1.5 dB an octave above 250 Hz, as the widest bands' loudest bins already lift them some), to match the lows
fn tilt(hz: f32) -> f32 { (1.5 * (hz / 250.0).log2()).clamp(-2.0, 9.0) }

/// The Wave's curve: the bands as CURVE points, eased between them (a smooth line, not steps)
/// The Wave as paths, in a 1000 × 1000 box stretched over the visualiser: its line (a Catmull-Rom curve through
/// the curve's points) and the area under it, to the foot
pub fn wave_paths(c: &[f32; CURVE]) -> (String, String) {
    let n = CURVE;
    let pt = |i: usize| (i as f32 * 1000.0 / (n - 1) as f32, 1000.0 * ((1.0 - c[i].clamp(0.0, 1.0)) * 0.86 + 0.07));
    let p = |i: isize| pt(i.clamp(0, n as isize - 1) as usize);
    let mut line = format!("M {:.1} {:.1}", p(0).0, p(0).1);
    for i in 0..n as isize - 1 {
        let (p0, p1, p2, p3) = (p(i - 1), p(i), p(i + 1), p(i + 2));
        let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
        let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
        line += &format!(" C {:.1} {:.1} {:.1} {:.1} {:.1} {:.1}", c1.0, c1.1, c2.0, c2.1, p2.0, p2.1);
    }
    let area = format!("{line} L 1000 1000 L 0 1000 Z");
    (line, area)
}

pub fn curve(b: &[f32; BANDS]) -> [f32; CURVE] {
    let mut out = [0.0; CURVE];
    for (i, o) in out.iter_mut().enumerate() {
        let x = i as f32 * (BANDS - 1) as f32 / (CURVE - 1) as f32;
        let k = x.floor() as usize;
        let t = x - k as f32;
        let (a, c) = (b[k], b[(k + 1).min(BANDS - 1)]);
        // (eased, not straight: a curve through them)
        let e = t * t * (3.0 - 2.0 * t);
        *o = a + (c - a) * e;
    }
    out
}

/// The Ring: a smooth halo round the cover (as Proximity's round its logo), swelling with the music: the bass
/// at the foot, the highs at the top, the left half and the right mirrored. Its edge one smooth curve through
/// a point for each slice (each point its band and the bands beside it, eased frame to frame), so it breathes
/// rather than spikes; how far it swells, measured against the song's own recent loudest, so a quiet song
/// moves it as much as a loud one. As path commands in a 1000-unit square (the box it's drawn in), in
/// slices, each its own step of the accent's gradient (the software renderer fills a path with one colour),
/// each running a little into the next so no seam shows. `inner`: the circle it swells from, in those units
fn ring_shape(b: &[f32; BANDS], inner: f32, slot: usize) -> Vec<(String, f32)> {
    const OUT: f32 = 494.0;
    let depth = OUT - inner;
    let n = RING_POINTS;
    let step = std::f32::consts::TAU / n as f32;
    // (a band's level at an angle from straight down, round to straight up: 0 the bass, 1 the highs; between
    // bands, the two either side blended, and a little of their neighbours)
    let level = |th: f32| -> (f32, f32) {
        let th = th.rem_euclid(std::f32::consts::TAU);
        let away = if th <= std::f32::consts::PI { th } else { std::f32::consts::TAU - th } / std::f32::consts::PI;
        let x = away * (BANDS - 1) as f32;
        let k = x.floor() as usize;
        let t = x - k as f32;
        let at = |i: isize| b[(i.clamp(0, BANDS as isize - 1)) as usize];
        let (k, ki) = (k as isize, k as isize);
        let here = at(k) * (1.0 - t) + at(k + 1) * t;
        let around = (at(ki - 1) + at(ki + 2)) * 0.5;
        (0.75 * here + 0.25 * around, away)
    };
    // (how far it swells: against the loudest it's been lately, slowly forgotten, so every song moves it)
    let now_top = b.iter().cloned().fold(0.0f32, f32::max);
    // (forgotten within a couple of seconds: a quiet part after a loud one still moves it)
    let top = {
        let mut m = RING_TOP.lock().unwrap();
        *m = (*m * 0.985).max(now_top).max(0.08);
        *m
    };
    let raw: Vec<(f32, f32)> = (0..n).map(|k| { let (v, away) = level((k as f32 + 0.5) * step); ((v / top).clamp(0.0, 1.0).powf(1.15), away) }).collect();
    // (a kick: the bass over its own recent level, pushing the whole ring out for a moment)
    let bass = b[..3.min(BANDS)].iter().sum::<f32>() / 3.0;
    let punch = {
        let mut slow = RING_BASS.lock().unwrap();
        let p = ((bass - slow[slot]) / top).clamp(0.0, 1.0);
        slow[slot] += (bass - slow[slot]) * 0.08;
        p
    };
    // (eased, frame to frame: up at once, down quickly but not in a jump)
    let reach: Vec<f32> = {
        let mut all = RING_EASE.lock().unwrap();
        let e = &mut all[slot];
        if e.len() != n { *e = vec![0.0; n]; }
        for (k, (v, _)) in raw.iter().enumerate() {
            let v = (v + punch * 0.45).min(1.0);
            e[k] += (v - e[k]) * if v > e[k] { 0.75 } else { 0.3 };
        }
        e.clone()
    };
    let pt = |th: f32, r: f32| (500.0 - th.sin() * r, 500.0 + th.cos() * r);
    // (each point's reach, a little of its neighbours' in it: no lone spike, so the edge stays smooth)
    let soft: Vec<f32> = (0..n).map(|k| { let at = |d: isize| reach[(k as isize + d).rem_euclid(n as isize) as usize]; 0.6 * at(0) + 0.2 * (at(-1) + at(1)) }).collect();
    let pts: Vec<(f32, f32)> = (0..n).map(|k| pt((k as f32 + 0.5) * step, inner + depth * soft[k])).collect();
    let p = |k: isize| pts[k.rem_euclid(n as isize) as usize];
    // (one outline all the way round, each point to the next as a Catmull-Rom curve (as Bézier), so there are no
    // seams or notches between slices to step the edge; its colour is the page's gradient, the bass's at the foot)
    let mut d = format!("M {:.2} {:.2}", p(0).0, p(0).1);
    for k in 0..n as isize {
        let (p0, p1, p2, p3) = (p(k - 1), p(k), p(k + 1), p(k + 2));
        let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
        let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
        d += &format!(" C {:.2} {:.2} {:.2} {:.2} {:.2} {:.2}", c1.0, c1.1, c2.0, c2.1, p2.0, p2.1);
    }
    // (and the circle the cover sits in, cut out of it: hollow, so it's a halo with no cover too)
    let r = inner - 2.0;
    d += &format!(" Z M {:.2} 500 A {r:.2} {r:.2} 0 1 0 {:.2} 500 A {r:.2} {r:.2} 0 1 0 {:.2} 500 Z", 500.0 - r, 500.0 + r, 500.0 - r);
    let _ = raw;
    vec![(d, 0.5)]
}

/// (the Ring's: its loudest lately, and each slice's reach as it's eased)
static RING_TOP: Mutex<f32> = Mutex::new(0.2);
/// (each Ring's bass, as it's been lately: a kick is the bass over it)
static RING_BASS: Mutex<[f32; 2]> = Mutex::new([0.0, 0.0]);
/// (the cover's Ring, and the player's, each eased on its own)
static RING_EASE: Mutex<[Vec<f32>; 2]> = Mutex::new([Vec::new(), Vec::new()]);

/// The Ring round Now Playing's cover (and full screen's): from a circle just clear of the cover's corners
pub fn ring_pieces(b: &[f32; BANDS]) -> Vec<(String, f32)> {
    ring_shape(b, RING_COVER * 500.0 * std::f32::consts::SQRT_2 + 10.0, 0)
}

/// The Ring round the player's cover (smaller for it, 0.7 of its place): its box the place and 10 px each
/// side, from a circle just clear of the cover's corners
pub fn ring_small(b: &[f32; BANDS]) -> Vec<(String, f32)> {
    ring_shape(b, 345.0, 1)
}

/// The Ring's cover: this much of the box's width, in its middle (the spikes round it the rest)
pub const RING_COVER: f32 = 0.46;

/// The Ring's points round it (half each way round: the bands spread over them)
pub const RING_POINTS: usize = 96;
/// The Ring's paths: one outline, the cover's circle cut out of it
pub const RING_PIECES: usize = 1;

/// Halo's state: its particles (each an angle, how far out it is, 0 to 1, and its own speed), its shake (where
/// the cover's pushed to, in the box's 1000 units), the bass as it's been lately, and its dice
struct Halo { dots: Vec<(f32, f32, f32)>, shake: (f32, f32), slow: f32, seed: u32 }

static HALO: Mutex<Option<Halo>> = Mutex::new(None);

/// Halo's cover: this much of its box's width, in its middle
pub const HALO_COVER: f32 = 0.5;
/// (its particles, and its bars: a band each, both ways round)
const HALO_DOTS: usize = 72;

/// One frame of Halo, in a 1000-unit square: its bars and its particles as path commands, how much the cover's
/// grown (1 at rest) and where a hit's pushed it
pub struct HaloFrame { pub bars: String, pub dots: String, pub scale: f32, pub dx: f32, pub dy: f32 }

pub fn halo(b: &[f32; BANDS]) -> HaloFrame {
    let mut g = HALO.lock().unwrap();
    let h = g.get_or_insert_with(|| Halo { dots: Vec::new(), shake: (0.0, 0.0), slow: 0.0, seed: 0x9e37_79b9 });
    let dice = |h: &mut Halo| { h.seed ^= h.seed << 13; h.seed ^= h.seed >> 17; h.seed ^= h.seed << 5; (h.seed % 10_000) as f32 / 10_000.0 };
    // (a hit: the bass over its own recent level)
    let bass = b[..4].iter().sum::<f32>() / 4.0;
    let punch = ((bass - h.slow) * 2.2).clamp(0.0, 1.0);
    h.slow += (bass - h.slow) * 0.12;
    let energy = b.iter().sum::<f32>() / BANDS as f32;
    // (the cover: grown with the bass; a hard hit pushes it a little one way, and it settles back)
    let scale = 1.0 + 0.035 * bass + 0.05 * punch;
    if punch > 0.45 {
        let a = dice(h) * std::f32::consts::TAU;
        h.shake = (a.cos() * 9.0 * punch, a.sin() * 9.0 * punch);
    } else {
        h.shake = (h.shake.0 * 0.72, h.shake.1 * 0.72);
    }
    let r_cover = HALO_COVER * 500.0 * scale;
    // (the bars: from just clear of the cover, each as long as its band is loud)
    let n = BANDS * 2;
    let step = std::f32::consts::TAU / n as f32;
    let mut bars = String::new();
    for k in 0..n {
        // (straight down is the bass, round both sides to the highs at the top)
        let band = if k < BANDS { k } else { n - 1 - k };
        let v = b[band];
        let th = (k as f32 + 0.5) * step;
        let (r0, r1) = (r_cover + 14.0, r_cover + 18.0 + 205.0 * v);
        let half = step * 0.28;
        let pt = |a: f32, r: f32| (500.0 - a.sin() * r + h.shake.0, 500.0 + a.cos() * r + h.shake.1);
        let (p0, p1, p2, p3) = (pt(th - half, r0), pt(th + half, r0), pt(th + half * 0.8, r1), pt(th - half * 0.8, r1));
        bars += &format!("M {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} L {:.1} {:.1} Z ", p0.0, p0.1, p1.0, p1.1, p2.0, p2.1, p3.0, p3.1);
    }
    // (the particles: out from the cover's edge to past the box's corners, faster as it's louder and on a hit;
    // each a little bigger as it comes out, as if towards you)
    while h.dots.len() < HALO_DOTS { let (a, d, s) = (dice(h) * std::f32::consts::TAU, dice(h), 0.4 + dice(h)); h.dots.push((a, d, s)); }
    let push = 0.0025 + 0.012 * energy + 0.03 * punch;
    let mut dots = String::new();
    for i in 0..h.dots.len() {
        let (a, d, s) = h.dots[i];
        let d = d + push * s;
        if d > 1.0 { let (na, ns) = (dice(h) * std::f32::consts::TAU, 0.4 + dice(h)); h.dots[i] = (na, 0.0, ns); continue; }
        h.dots[i].1 = d;
        let r = r_cover + 20.0 + (720.0 - r_cover) * d;
        let (x, y) = (500.0 + a.cos() * r, 500.0 + a.sin() * r);
        let size = 1.5 + 4.5 * d * s;
        dots += &format!("M {:.1} {:.1} A {size:.1} {size:.1} 0 1 0 {:.1} {:.1} A {size:.1} {size:.1} 0 1 0 {:.1} {:.1} Z ", x - size, y, x + size, y, x - size, y);
    }
    HaloFrame { bars, dots, scale, dx: h.shake.0, dy: h.shake.1 }
}

#[cfg(test)]
mod tests {

    #[test]
    fn a_bars_first_beat_lands_the_hardest() {
        use super::*;
        let at = |n: f64| on_beat(Some((n, 500.0, 1.0)));
        assert!(at(4.0) > at(5.0) && at(5.0) > at(5.5) && at(5.9) < 0.05, "{} {} {} {}", at(4.0), at(5.0), at(5.5), at(5.9));
        assert_eq!(on_beat(None), 0.0);
        let b = [0.5; BANDS];
        assert_eq!(lift(b, 1.0, false), b);
        let l = lift(b, 1.0, true);
        assert!(l[0] > l[BANDS - 1] && l[0] <= 1.0 && lift(b, 0.0, true)[0] < 0.5);
        // a ring a beat, each further out and fainter; a bar's first the strongest
        let (r, _) = pulse(Some((4.5, 500.0, 1.0)), 0.5, 0.0);
        assert!(r.windows(2).all(|w| w[0].0 < w[1].0) && r[0].1 > r[1].1 * 1.5, "{r:?}");
    }
    #[test]
    fn a_tone_lights_its_own_band() {
        for hz in [60.0f32, 1000.0, 8000.0] {
            let mut t = super::tap(48_000);
            let frames: Vec<f32> = (0..48_000).flat_map(|i| { let v = 0.3 * (std::f32::consts::TAU * hz * i as f32 / 48_000.0).sin(); [v, v] }).collect();
            t(&frames);
            *super::SHOWN.lock().unwrap() = [0.0; super::BANDS];
            let b = super::bands();
            let top = b.iter().enumerate().max_by(|x, y| x.1.total_cmp(y.1)).unwrap();
            println!("{hz} Hz: loudest band {} at {:.2}; bands {:?}", top.0, top.1, b.iter().map(|v| (v * 10.0).round() / 10.0).collect::<Vec<_>>());
        }
    }
}
