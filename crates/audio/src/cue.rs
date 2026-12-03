// A short sound cue (the Chat Dock's sound for a highlighted message), made here rather than read from a
// file, and played once on an output device of its own choosing. It has a stream of its own, so it can go to
// your headphones while the music goes wherever the music goes.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::f32::consts::TAU;
use std::sync::mpsc;
use std::time::Duration;

/// The cues there are: (what it's kept as, its name)
pub const TONES: [(&str, &str); 3] = [("chime", "Chime"), ("pop", "Pop"), ("beeps", "Two Beeps")];

/// A cue's sound: one channel, -1 to 1, at a rate. One that isn't known is the chime
pub fn samples(tone: &str, rate: u32) -> Vec<f32> {
    let r = rate.max(8000) as f32;
    let n = |secs: f32| (secs * r) as usize;
    // (a note that rings out: a quick start so it doesn't click, then dying away)
    let ring = |freq: f32, secs: f32, decay: f32| -> Vec<f32> {
        (0..n(secs)).map(|i| { let t = i as f32 / r; (t * freq * TAU).sin() * (-t * decay).exp() * (t / 0.004).min(1.0) }).collect()
    };
    let mut out: Vec<f32> = match tone {
        // (a blip that falls in pitch)
        "pop" => {
            let mut phase = 0.0f32;
            (0..n(0.14)).map(|i| {
                let t = i as f32 / r;
                phase += (320.0 + 520.0 * (-t * 28.0).exp()) / r;
                (phase * TAU).sin() * (-t * 26.0).exp() * (t / 0.002).min(1.0) * 0.9
            }).collect()
        }
        // (the same short note twice)
        "beeps" => {
            let beep: Vec<f32> = (0..n(0.085)).map(|i| { let t = i as f32 / r; (t * 988.0 * TAU).sin() * (t / 0.005).min(1.0) * ((0.085 - t) / 0.012).clamp(0.0, 1.0) * 0.55 }).collect();
            let mut v = beep.clone();
            v.extend(std::iter::repeat(0.0).take(n(0.07)));
            v.extend(beep);
            v
        }
        // (two notes, the second a fifth above and a moment after)
        _ => {
            let (a, b) = (ring(880.0, 0.7, 6.5), ring(1318.51, 0.58, 6.5));
            let late = n(0.12);
            (0..a.len()).map(|i| (a[i] + if i >= late { b.get(i - late).copied().unwrap_or(0.0) } else { 0.0 }) * 0.45).collect()
        }
    };
    // (its last few milliseconds brought down to nothing, so it never ends on a click)
    let tail = n(0.006).min(out.len());
    let len = out.len();
    for (k, s) in out[len - tail..].iter_mut().enumerate() { *s *= 1.0 - (k + 1) as f32 / tail as f32; }
    out
}

/// Plays a cue once on an output device by its name ("": Windows' default; one that isn't connected: the
/// default too, so the cue is still heard), at a volume from 0 to 1. It returns at once: the sound is opened
/// and played on a thread of its own. `failed` is told why, if it couldn't be played
pub fn play(device: &str, tone: &str, volume: f32, failed: impl FnOnce(String) + Send + 'static) {
    let (device, tone) = (device.to_string(), tone.to_string());
    let spawned = std::thread::Builder::new().name("cue".into()).spawn(move || {
        let open = || -> Result<(cpal::Stream, mpsc::Receiver<()>), String> {
            let host = cpal::default_host();
            let named = if device.is_empty() { None } else { host.output_devices().ok().and_then(|mut d| d.find(|x| x.name().map(|n| n == device).unwrap_or(false))) };
            let dev = match named { Some(d) => d, None => host.default_output_device().ok_or("There's no output device.")? };
            let sup = dev.default_output_config().map_err(|e| e.to_string())?;
            let fmt = sup.sample_format();
            let cfg: cpal::StreamConfig = sup.into();
            let ch = (cfg.channels as usize).max(1);
            let data = samples(&tone, cfg.sample_rate.0);
            let vol = volume.clamp(0.0, 1.0);
            let (done_tx, done_rx) = mpsc::channel();
            let mut at = 0usize;
            // (the cue on the first two channels, silence after it and on any others)
            let mut fill = move |out: &mut [f32]| {
                for fr in out.chunks_mut(ch) {
                    let s = data.get(at).copied().unwrap_or(0.0) * vol;
                    at += 1;
                    for (i, x) in fr.iter_mut().enumerate() { *x = if i < 2 { s } else { 0.0 }; }
                }
                if at >= data.len() { let _ = done_tx.send(()); }
            };
            let err = |_e: cpal::StreamError| {};
            let stream = match fmt {
                cpal::SampleFormat::F32 => dev.build_output_stream(&cfg, move |d: &mut [f32], _| fill(d), err, None),
                cpal::SampleFormat::I16 => {
                    let mut tmp = Vec::new();
                    dev.build_output_stream(&cfg, move |d: &mut [i16], _| { tmp.resize(d.len(), 0.0); fill(&mut tmp); for (o, s) in d.iter_mut().zip(&tmp) { *o = (s.clamp(-1.0, 1.0) * 32767.0) as i16; } }, err, None)
                }
                cpal::SampleFormat::U16 => {
                    let mut tmp = Vec::new();
                    dev.build_output_stream(&cfg, move |d: &mut [u16], _| { tmp.resize(d.len(), 0.0); fill(&mut tmp); for (o, s) in d.iter_mut().zip(&tmp) { *o = ((s.clamp(-1.0, 1.0) * 0.5 + 0.5) * 65535.0) as u16; } }, err, None)
                }
                other => return Err(format!("This device's sound format ({other:?}) isn't one the cue can play.")),
            }.map_err(|e| e.to_string())?;
            stream.play().map_err(|e| e.to_string())?;
            Ok((stream, done_rx))
        };
        match open() {
            // (kept open till it's played, and a moment more for the device to let the end out)
            Ok((stream, done)) => { let _ = done.recv_timeout(Duration::from_secs(4)); std::thread::sleep(Duration::from_millis(180)); drop(stream); }
            Err(e) => failed(e),
        }
    });
    // (no thread to be had: nothing more to do than not play it)
    let _ = spawned;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_is_short_in_range_and_ends_in_silence() {
        for (id, _) in TONES {
            for rate in [44100u32, 48000, 96000] {
                let s = samples(id, rate);
                let secs = s.len() as f32 / rate as f32;
                assert!(secs > 0.1 && secs < 1.0, "{id} at {rate}: {secs} s");
                let peak = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!(peak > 0.2 && peak <= 1.0, "{id} at {rate}: peak {peak}");
                assert!(s.last().unwrap().abs() < 0.001 && s[0].abs() < 0.01, "{id} at {rate}: starts {} ends {}", s[0], s.last().unwrap());
            }
        }
        // (one that isn't known: the chime)
        assert_eq!(samples("nope", 48000), samples("chime", 48000));
    }
}
