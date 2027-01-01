//! How loud a microphone is right now and the shape a mouth would make for the sound (open for an "ah", round for an
//! "oo", wide for an "ee"), for the Desk Pet's mouth. It's worked out a few hundredths of a second at a time, never as
//! words: nothing's kept, and nothing's sent anywhere.
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// The microphones (and other inputs) there are, by name
pub fn inputs() -> Vec<String> {
    let mut v: Vec<String> = cpal::default_host().input_devices().map(|d| d.filter_map(|x| x.name().ok()).collect()).unwrap_or_default();
    v.dedup();
    v
}

/// A microphone being heard, till it's dropped
pub struct Mic { stop: Arc<AtomicBool>, level: Arc<AtomicU32>, bright: Arc<AtomicU32>, shape: Arc<[AtomicU32; 2]>, failed: Arc<AtomicBool>, accent: Arc<AtomicBool> }

impl Mic {
    /// The one with this name (`same` says whether a device's name is the one asked for), or Windows' own choice
    pub fn open(name: Option<String>, same: fn(&str, &str) -> bool) -> Mic {
        let m = Mic { stop: Default::default(), level: Default::default(), bright: Default::default(), shape: Default::default(), failed: Default::default(), accent: Default::default() };
        let (stop, level, bright, shape, failed, accent) = (m.stop.clone(), m.level.clone(), m.bright.clone(), m.shape.clone(), m.failed.clone(), m.accent.clone());
        // (a cpal stream stays on the thread that made it)
        std::thread::spawn(move || {
            let host = cpal::default_host();
            let dev = match &name { Some(n) => host.input_devices().ok().and_then(|mut d| d.find(|x| x.name().is_ok_and(|x| same(&x, n)))), None => host.default_input_device() };
            let made = dev.and_then(|d| d.default_input_config().ok().map(|c| (d, c))).and_then(|(d, c)| {
                let fmt = c.sample_format();
                let cfg: cpal::StreamConfig = c.into();
                let mut ear = Ear::new(cfg.sample_rate.0, cfg.channels, level.clone(), bright.clone(), shape.clone());
                ear.accent = accent.clone();
                let f = failed.clone();
                let err = move |_: cpal::StreamError| f.store(true, Ordering::Relaxed);
                match fmt {
                    cpal::SampleFormat::F32 => d.build_input_stream(&cfg, move |b: &[f32], _| ear.hear(b.iter().copied()), err, None),
                    cpal::SampleFormat::I16 => d.build_input_stream(&cfg, move |b: &[i16], _| ear.hear(b.iter().map(|x| *x as f32 / 32768.0)), err, None),
                    cpal::SampleFormat::I32 => d.build_input_stream(&cfg, move |b: &[i32], _| ear.hear(b.iter().map(|x| *x as f32 / 2147483648.0)), err, None),
                    _ => return None,
                }.ok()
            });
            let Some(stream) = made.filter(|s| s.play().is_ok()) else { failed.store(true, Ordering::Relaxed); return };
            while !stop.load(Ordering::Relaxed) && !failed.load(Ordering::Relaxed) { std::thread::sleep(std::time::Duration::from_millis(100)); }
            drop(stream);
            level.store(0, Ordering::Relaxed);
        });
        m
    }
    /// How loud it is (its RMS, 0 to 1) and how bright, 0 (an "oo") to 1 (an "ss")
    pub fn now(&self) -> (f32, f32) { (f32::from_bits(self.level.load(Ordering::Relaxed)), f32::from_bits(self.bright.load(Ordering::Relaxed))) }
    /// The mouth's shape: how open (0 an "ee" or an "oo", 1 an "ah") and how wide (0 an "oo", 1 an "ee")
    pub fn shape(&self) -> (f32, f32) { (f32::from_bits(self.shape[0].load(Ordering::Relaxed)), f32::from_bits(self.shape[1].load(Ordering::Relaxed))) }
    /// Whether "oo" is said as it is in Scotland and Northern Ireland: rounded sooner, for a higher voice's too
    pub fn accent(&self, on: bool) { self.accent.store(on, Ordering::Relaxed); }
    pub fn failed(&self) -> bool { self.failed.load(Ordering::Relaxed) }
}

impl Drop for Mic { fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); } }

/// Works the level out, about 50 times a second
struct Ear { every: u32, ch: usize, at: usize, n: u32, sum: f64, crossings: u32, last: f32, level: Arc<AtomicU32>, bright: Arc<AtomicU32>, rate: u32, shape: Arc<[AtomicU32; 2]>, thin: usize, pile: (f32, usize), heard: std::collections::VecDeque<f32>, was: [(f32, f32); 2], accent: Arc<AtomicBool> }

/// The mouth's shape for a moment of sound at `rate` a second, from how its throat and mouth colour it (linear
/// prediction: the voice's own pitch left out), or None when there's nothing to go by. An "ah" is strong around 750 Hz
/// where an "oo" and an "ee" are around 300; an "ee" is strong again above 2000 Hz, where an "oo" has next to nothing
fn shape_of(x: &[f32], rate: f32, accent: bool) -> Option<(f32, f32)> {
    use std::f32::consts::PI;
    let n = x.len();
    if n < 64 { return None; }
    // (the top lifted a little, and the ends faded)
    let w: Vec<f32> = (0..n).map(|i| (x[i] - if i > 0 { 0.94 * x[i - 1] } else { 0.0 }) * (0.54 - 0.46 * (2.0 * PI * i as f32 / (n - 1) as f32).cos())).collect();
    let order = 2 + (rate / 1000.0) as usize;
    let c: Vec<f32> = (0..=order).map(|l| (l..n).map(|i| w[i] * w[i - l]).sum()).collect();
    if c[0] < 1e-7 { return None; }
    let mut a = vec![0f32; order + 1];
    a[0] = 1.0;
    let mut e = c[0] * 1.0001;
    for i in 1..=order {
        let k = -(0..i).map(|j| a[j] * c[i - j]).sum::<f32>() / e;
        let b = a.clone();
        for j in 1..=i { a[j] = b[j] + k * b[i - j]; }
        e *= 1.0 - k * k;
        if e <= 0.0 { return None; }
    }
    // (how strong it is between two pitches)
    let band = |from: f32, to: f32| -> f32 {
        let steps = ((to - from) / 50.0) as usize;
        (0..=steps).map(|s| {
            let t = 2.0 * PI * (from + 50.0 * s as f32) / rate;
            let (re, im) = a.iter().enumerate().fold((0f32, 0f32), |(re, im), (j, a)| (re + a * (t * j as f32).cos(), im - a * (t * j as f32).sin()));
            1.0 / (re * re + im * im).max(1e-9)
        }).sum::<f32>() / (steps + 1) as f32
    };
    let db = |a: f32, b: f32| 10.0 * (a / b).log10();
    let (low, high) = (db(band(600.0, 1000.0), band(200.0, 450.0)), db(band(1700.0, 3000.0), band(600.0, 1300.0)));
    // (a Scottish or Northern Irish "oo" is said further forward, so it's strong where an "ee" nearly is. Round lips
    // still give it away: it falls off sooner above that than an "ee" or an "ih" does)
    let front = db(band(1300.0, 2000.0), band(2150.0, 3300.0));
    let round = if accent { ((front + 1.0) / 2.0).clamp(0.0, 1.0) * ((-6.5 - low) / 3.0).clamp(0.0, 1.0) }
        else { ((front + db(band(2100.0, 2450.0), band(2550.0, 3300.0)) - 20.0) / 6.0).clamp(0.0, 1.0) * ((-7.0 - low) / 2.0).clamp(0.0, 1.0) };
    Some((((low + OPEN.0) / OPEN.1).clamp(0.0, 1.0), ((high + WIDE.0) / WIDE.1).clamp(0.0, 1.0) * (1.0 - round)))
}
const OPEN: (f32, f32) = (8.0, 36.0);
const WIDE: (f32, f32) = (10.0, 20.0);

impl Ear {
    fn new(rate: u32, channels: u16, level: Arc<AtomicU32>, bright: Arc<AtomicU32>, shape: Arc<[AtomicU32; 2]>) -> Ear {
        Ear { every: (rate / 50).max(1), ch: channels.max(1) as usize, at: 0, n: 0, sum: 0.0, crossings: 0, last: 0.0, level, bright, rate, shape, thin: (rate as usize / 11000).max(1), pile: (0.0, 0), heard: Default::default(), was: [(0.5, 0.5); 2], accent: Default::default() }
    }
    fn hear(&mut self, b: impl Iterator<Item = f32>) {
        for x in b {
            // (the first channel: a microphone's others are the same)
            let mine = self.at == 0;
            self.at = (self.at + 1) % self.ch;
            if !mine { continue; }
            self.sum += (x as f64) * (x as f64);
            if (x >= 0.0) != (self.last >= 0.0) { self.crossings += 1; }
            self.last = x;
            self.n += 1;
            // (the shape: from the last 32 thousandths of a second, at around 12,000 a second)
            self.pile = (self.pile.0 + x, self.pile.1 + 1);
            if self.pile.1 >= self.thin {
                self.heard.push_back(self.pile.0 / self.thin as f32);
                self.pile = (0.0, 0);
                if self.heard.len() > self.rate as usize / self.thin * 32 / 1000 { self.heard.pop_front(); }
            }
            if self.n >= self.every {
                let hz = self.crossings as f32 / 2.0 * self.rate as f32 / self.n as f32;
                self.level.store(((self.sum / self.n as f64).sqrt() as f32).min(1.0).to_bits(), Ordering::Relaxed);
                self.bright.store((hz / 4000.0).clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                if let Some(now) = (self.sum / self.n as f64 > 4e-7).then(|| shape_of(self.heard.make_contiguous(), self.rate as f32 / self.thin as f32, self.accent.load(Ordering::Relaxed))).flatten() {
                    // (the middle one of the last three: a stray one doesn't show)
                    let mid = |a: f32, b: f32, c: f32| a.max(b).min(a.min(b).max(c));
                    let [a, b] = self.was;
                    self.shape[0].store(mid(a.0, b.0, now.0).to_bits(), Ordering::Relaxed);
                    self.shape[1].store(mid(a.1, b.1, now.1).to_bits(), Ordering::Relaxed);
                    self.was = [b, now];
                }
                self.n = 0;
                self.sum = 0.0;
                self.crossings = 0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_louder_brighter_sound_reads_as_one() {
        let hear = |amp: f32, hz: f32| {
            let (l, b) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
            let mut e = Ear::new(48000, 2, l.clone(), b.clone(), Default::default());
            e.hear((0..9600).flat_map(|i| { let x = amp * (i as f32 / 48000.0 * hz * std::f32::consts::TAU).sin(); [x, 0.9] }));
            (f32::from_bits(l.load(Ordering::Relaxed)), f32::from_bits(b.load(Ordering::Relaxed)))
        };
        let (quiet, loud) = (hear(0.05, 200.0), hear(0.5, 2000.0));
        assert!((quiet.0 - 0.0354).abs() < 0.002 && (loud.0 - 0.3535).abs() < 0.01, "{quiet:?} {loud:?}");
        assert!(quiet.1 < 0.1 && (loud.1 - 0.5).abs() < 0.05, "{quiet:?} {loud:?}");
    }

    /// A sung vowel: a buzz at `pitch`, through three resonances
    fn vowel(rate: u32, pitch: f32, tones: [(f32, f32); 3]) -> Vec<f32> {
        let mut x: Vec<f32> = vec![0.0; rate as usize / 2];
        let every = rate as f32 / pitch;
        let mut at = 0.0;
        while (at as usize) < x.len() { x[at as usize] = 1.0; at += every; }
        // (a throat's own softening, and lips letting the top out)
        let mut y = [0f32; 2];
        for v in x.iter_mut() { y[0] = 0.97 * y[0] + *v; let was = y[1]; y[1] = 0.9 * y[1] + y[0]; *v = y[1] - was; }
        for (hz, wide) in tones {
            let (r, t) = ((-std::f32::consts::PI * wide / rate as f32).exp(), std::f32::consts::TAU * hz / rate as f32);
            let (a, b, mut p, mut q) = (2.0 * r * t.cos(), -r * r, 0.0, 0.0);
            for v in x.iter_mut() { let n = (1.0 - a - b) * *v + a * p + b * q; q = p; p = n; *v = n; }
        }
        let most = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        x.iter().map(|v| v / most * 0.3).collect()
    }

    #[test]
    fn a_vowel_shapes_the_mouth() {
        let hear = |rate: u32, pitch: f32, tones| {
            let s: Arc<[AtomicU32; 2]> = Default::default();
            let mut e = Ear::new(rate, 1, Default::default(), Default::default(), s.clone());
            e.hear(vowel(rate, pitch, tones).into_iter());
            (f32::from_bits(s[0].load(Ordering::Relaxed)), f32::from_bits(s[1].load(Ordering::Relaxed)))
        };
        // (a low voice and a high one, on three kinds of microphone)
        for rate in [48000, 44100, 16000] { for (pitch, k) in [(110.0, 1.0), (150.0, 1.0), (215.0, 1.15)] {
            let v = |a: f32, b: f32, c: f32| hear(rate, pitch, [(a * k, 80.0), (b * k, 100.0), (c * k, 140.0)]);
            let (ah, oo, ee, oh) = (v(740.0, 1180.0, 2500.0), v(310.0, 850.0, 2250.0), v(280.0, 2250.0, 2900.0), v(480.0, 850.0, 2450.0));
            println!("{rate} {pitch}: ah {ah:.2?} oo {oo:.2?} ee {ee:.2?} oh {oh:.2?}");
            assert!(ah.0 > 0.6 && ah.1 < 0.6, "ah {ah:?} at {rate}, {pitch}");
            assert!(oo.0 < 0.2 && oo.1 < 0.35, "oo {oo:?} at {rate}, {pitch}");
            assert!(ee.0 < 0.2 && ee.1 > 0.6, "ee {ee:?} at {rate}, {pitch}");
            assert!(oh.0 > oo.0 && oh.0 < ah.0 && oh.1 < 0.4, "oh {oh:?} at {rate}, {pitch}");
        } }
    }

    /// "Oo" as it's said in Scotland and Northern Ireland: round, and an "ee" still wide
    #[test]
    fn an_oo_said_further_forward_is_still_round() {
        let hear = |accent: bool, pitch: f32, k: f32, t: [f32; 3]| {
            let s: Arc<[AtomicU32; 2]> = Default::default();
            let mut e = Ear::new(48000, 1, Default::default(), Default::default(), s.clone());
            e.accent.store(accent, Ordering::Relaxed);
            e.hear(vowel(48000, pitch, [(t[0] * k, 80.0), (t[1] * k, 100.0), (t[2] * k, 140.0)]).into_iter());
            (f32::from_bits(s[0].load(Ordering::Relaxed)), f32::from_bits(s[1].load(Ordering::Relaxed)))
        };
        for (pitch, k) in [(110.0, 1.0), (150.0, 1.0), (215.0, 1.15)] {
            for oo in [[330.0, 1600.0, 2250.0], [320.0, 1780.0, 2250.0], [345.0, 1500.0, 2300.0], [350.0, 1720.0, 2280.0]] {
                let (by_itself, told) = (hear(false, pitch, k, oo), hear(true, pitch, k, oo));
                assert!(told.0 < 0.13 && told.1 < 0.36, "{oo:?} at {pitch}: {told:?}");
                assert!(pitch > 200.0 || (by_itself.0 < 0.13 && by_itself.1 < 0.36), "{oo:?} at {pitch}, not told: {by_itself:?}");
            }
            for ee in [[280.0, 2250.0, 2900.0], [300.0, 2100.0, 2750.0]] { for accent in [false, true] { let x = hear(accent, pitch, k, ee); assert!(x.1 > 0.62, "ee {ee:?} at {pitch}: {x:?}"); } }
        }
    }

    /// What a recording reads as, every 40 thousandths of a second: OMNIPULSE_HEAR=<a 16-bit mono .wav>
    #[test]
    #[ignore]
    fn hears_a_recording() {
        let b = std::fs::read(std::env::var("OMNIPULSE_HEAR").unwrap()).unwrap();
        let rate = u32::from_le_bytes(b[24..28].try_into().unwrap());
        let x: Vec<f32> = b[44..].chunks_exact(2).map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0).collect();
        let (l, z, s): (Arc<AtomicU32>, Arc<AtomicU32>, Arc<[AtomicU32; 2]>) = Default::default();
        let mut e = Ear::new(rate, 1, l.clone(), z.clone(), s.clone());
        let f = |a: &AtomicU32| f32::from_bits(a.load(Ordering::Relaxed));
        for (i, c) in x.chunks(rate as usize / 25).enumerate() { e.hear(c.iter().copied()); println!("V {} {:.4} {:.2} {:.2} {:.2}", i * 40, f(&l), f(&z), f(&s[0]), f(&s[1])); }
    }
}
