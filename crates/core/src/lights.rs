// Smart lights on the home network, for the Suite's actions (Set the Lights): Philips Hue through its bridge,
// Govee over its LAN Control, Nanoleaf panels through their own address, Smart Life and Tuya lights with
// their own keys (lights_tuya.rs), and whatever lights a Home Assistant has. Each is linked once (the
// bridge's button, the Govee app's LAN Control switch, the panels' power button held, a sign-in with the
// Smart Life app, a token made in Home Assistant), and what's linked is kept in <data>/lights.json. After
// that nothing goes through anyone's cloud.
//
// A command names its lights, what to do (a colour, a flash, a pulse, on, off), and for how long. Timed ones
// read how each light was first and put it back afterwards; a newer command for the same light takes it over,
// and the light goes back to how it was before the first of them.

use crate::lights_tuya as tuya;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::net::UdpSocket;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct HueLight { pub id: String, pub name: String }

/// A room or a zone of the bridge's: its lights by id
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct HueRoom { pub id: String, pub name: String, pub lights: Vec<String> }

/// The Hue Bridge, linked: where it is (an address, with a port only if it isn't the usual one), whether it
/// answers only over https, the key its button gave, and its lights and rooms as last read
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Hue {
    pub addr: String,
    #[serde(default)]
    pub tls: bool,
    pub key: String,
    #[serde(default)]
    pub lights: Vec<HueLight>,
    #[serde(default)]
    pub rooms: Vec<HueRoom>,
}

/// A Govee light with LAN Control on: where it is, its own id, its model
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Govee { pub addr: String, pub device: String, pub sku: String }

/// A set of Nanoleaf panels, linked: where it is (address:port), the key its power button gave, its name
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Nano { pub addr: String, pub token: String, pub name: String }

/// An Elgato light (Key Light, Key Light Air, Ring Light, Light Strip): its local HTTP API at address:9123, no key
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Elgato { pub addr: String, pub name: String }

/// A Home Assistant, linked: its address (http://homeassistant.local:8123), a long-lived token made in it,
/// and its lights (their entity ids, "light.desk", and names) as last read
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Ha {
    pub addr: String,
    pub token: String,
    #[serde(default)]
    pub lights: Vec<HueLight>,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Store {
    #[serde(default)]
    pub hue: Option<Hue>,
    #[serde(default)]
    pub govee: Vec<Govee>,
    #[serde(default)]
    pub nanoleaf: Vec<Nano>,
    #[serde(default)]
    pub ha: Option<Ha>,
    /// Smart Life and Tuya devices with their keys: lights once they've been heard on the home network
    /// and said what they are
    #[serde(default)]
    pub tuya: Vec<tuya::Light>,
    #[serde(default)]
    pub elgato: Vec<Elgato>,
}

/// What a step asks for: which lights ("" for all; names, commas between), what to do ("colour", "flash",
/// "pulse", "strobe", "on", "off"), the colour, how bright (1 to 100), for how many seconds (0: it stays)
#[derive(Clone, Debug, PartialEq)]
pub struct Cmd { pub lights: String, pub what: String, pub colour: (u8, u8, u8), pub brightness: u8, pub seconds: f64 }

pub const ALL: &str = "All Your Lights";
const GOVEE_PORT: u16 = 4003;
const GOVEE_ANSWERS: u16 = 4002;
const GOVEE_SCAN: &str = "239.255.255.250:4001";
const NANO_PORT: u16 = 16021;
const ELGATO_PORT: u16 = 9123;

// ---------- what's linked ----------
static STORE: Mutex<Option<Store>> = Mutex::new(None);

fn file() -> Option<std::path::PathBuf> { crate::data_dir().ok().map(|d| d.join("lights.json")) }

/// What's linked (read from its file the first time)
pub fn store() -> Store {
    let mut s = STORE.lock().unwrap_or_else(|e| e.into_inner());
    s.get_or_insert_with(|| file().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()).clone()
}

fn keep(change: impl FnOnce(&mut Store)) {
    let mut now = store();
    change(&mut now);
    if let Some(f) = file() { let _ = std::fs::write(f, serde_json::to_vec_pretty(&now).unwrap_or_default()); }
    *STORE.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
}

/// A Govee light's name: its model and the end of its id ("Govee H6159 72:4E"), as its app's name can't be read
pub fn govee_name(g: &Govee) -> String {
    let tail: String = g.device.chars().rev().take(5).collect::<Vec<_>>().into_iter().rev().collect();
    format!("Govee {} {}", g.sku, tail).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The lights a step can name, as its picker lists them: all of them, the bridge's rooms, then each light
pub fn names(s: &Store) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(h) = &s.hue {
        for r in &h.rooms { out.push(format!("{} (Hue Room)", r.name)); }
        for l in &h.lights { out.push(format!("{} (Hue)", l.name)); }
    }
    for g in &s.govee { out.push(govee_name(g)); }
    for n in &s.nanoleaf { out.push(format!("{} (Nanoleaf)", n.name)); }
    for e in &s.elgato { out.push(format!("{} (Elgato)", e.name)); }
    for t in s.tuya.iter().filter(|t| tuya_ready(t)) { out.push(format!("{} (Smart Life)", t.name)); }
    if let Some(a) = &s.ha { for l in &a.lights { out.push(format!("{} (Home Assistant)", l.name)); } }
    if !out.is_empty() { out.insert(0, ALL.into()); }
    out
}

/// (a Smart Life device that's a light and has been heard: one a step can set)
fn tuya_ready(t: &tuya::Light) -> bool { !t.layout.is_empty() && !t.addr.is_empty() }

/// How many lights are linked, by make: (Hue, Govee, Nanoleaf, Home Assistant, Smart Life)
pub fn counts(s: &Store) -> (usize, usize, usize, usize, usize) {
    (s.hue.as_ref().map_or(0, |h| h.lights.len()), s.govee.len(), s.nanoleaf.len(), s.ha.as_ref().map_or(0, |a| a.lights.len()), s.tuya.iter().filter(|t| tuya_ready(t)).count())
}

// ---------- colours ----------
/// A colour as typed: hex (#ff0000, ff0000, #f00) or a plain name
pub fn colour(text: &str) -> Option<(u8, u8, u8)> {
    let t = text.trim().to_ascii_lowercase();
    let named = match t.as_str() {
        "red" => "ff0000", "orange" => "ff7a00", "yellow" => "ffd400", "green" => "00ff00", "cyan" | "aqua" => "00ffff", "blue" => "0000ff",
        "purple" | "violet" => "8a2be2", "pink" => "ff4fb0", "magenta" => "ff00ff", "white" => "ffffff", "warm" | "warm white" => "ffb46b",
        _ => t.trim_start_matches('#'),
    };
    let full: String = if named.len() == 3 { named.chars().flat_map(|c| [c, c]).collect() } else { named.to_string() };
    if full.len() != 6 || !full.chars().all(|c| c.is_ascii_hexdigit()) { return None; }
    let p = |i: usize| u8::from_str_radix(&full[i..i + 2], 16).ok();
    Some((p(0)?, p(2)?, p(4)?))
}

/// A colour as Hue takes it: its place on the colour chart (x, y), from red, green and blue
fn hue_xy((r, g, b): (u8, u8, u8)) -> (f64, f64) {
    let lin = |c: u8| { let c = f64::from(c) / 255.0; if c > 0.04045 { ((c + 0.055) / 1.055).powf(2.4) } else { c / 12.92 } };
    let (r, g, b) = (lin(r), lin(g), lin(b));
    let x = r * 0.664511 + g * 0.154324 + b * 0.162028;
    let y = r * 0.283881 + g * 0.668433 + b * 0.047685;
    let z = r * 0.000088 + g * 0.072310 + b * 0.986039;
    let sum = x + y + z;
    if sum <= 0.0 { return (0.3127, 0.3290); }
    (((x / sum) * 10000.0).round() / 10000.0, ((y / sum) * 10000.0).round() / 10000.0)
}

/// A colour as Nanoleaf takes it: hue (0 to 360) and saturation (0 to 100)
fn hue_sat((r, g, b): (u8, u8, u8)) -> (u32, u32) {
    let (r, g, b) = (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 { 0.0 } else if max == r { 60.0 * (((g - b) / d).rem_euclid(6.0)) } else if max == g { 60.0 * ((b - r) / d + 2.0) } else { 60.0 * ((r - g) / d + 4.0) };
    let s = if max == 0.0 { 0.0 } else { d / max };
    ((h.round() as u32) % 360, (s * 100.0).round() as u32)
}

// ---------- talking to them ----------
fn http(tls: bool) -> Result<reqwest::blocking::Client, String> {
    // (a bridge's own certificate isn't one a PC knows: it's on the home network, taken as it is)
    reqwest::blocking::Client::builder().timeout(Duration::from_secs(4)).danger_accept_invalid_certs(tls).build().map_err(|e| e.to_string())
}

fn hue_url(h: &Hue, path: &str) -> String { format!("{}://{}/api/{}{}", if h.tls { "https" } else { "http" }, h.addr, h.key, path) }

fn hue_get(h: &Hue, path: &str) -> Result<Value, String> {
    http(h.tls)?.get(hue_url(h, path)).send().map_err(|e| e.to_string())?.json::<Value>().map_err(|e| e.to_string())
}

fn hue_put(h: &Hue, path: &str, body: &Value) -> Result<(), String> {
    let v: Value = http(h.tls)?.put(hue_url(h, path)).json(body).send().map_err(|e| e.to_string())?.json().map_err(|e| e.to_string())?;
    // (the bridge answers each thing asked: a refusal of all of them is the error)
    let list = v.as_array().cloned().unwrap_or_default();
    if !list.is_empty() && list.iter().all(|x| !x["error"].is_null()) { return Err(list[0]["error"]["description"].as_str().unwrap_or("the bridge refused").to_string()); }
    Ok(())
}

fn hue_bri(pct: u8) -> u64 { ((f64::from(pct.clamp(1, 100)) / 100.0) * 254.0).round().max(1.0) as u64 }

fn nano_url(addr: &str, token: &str, path: &str) -> String { format!("http://{addr}/api/v1/{token}{path}") }

fn nano_put(addr: &str, token: &str, path: &str, body: &Value) -> Result<(), String> {
    let r = http(false)?.put(nano_url(addr, token, path)).json(body).send().map_err(|e| e.to_string())?;
    if r.status().is_success() { Ok(()) } else { Err(format!("the panels answered {}", r.status().as_u16())) }
}

/// A Home Assistant's address as typed, made whole: http:// and its usual port unless they're given
fn ha_base(addr: &str) -> String {
    let a = addr.trim().trim_end_matches('/');
    if a.starts_with("http://") || a.starts_with("https://") { a.to_string() } else if a.contains(':') { format!("http://{a}") } else { format!("http://{a}:8123") }
}

/// One of Home Assistant's services called ("light/turn_on"), with what it's for
fn ha_call(a: &Ha, service: &str, body: &Value) -> Result<(), String> {
    let r = http(false)?.post(format!("{}/api/services/{service}", a.addr)).bearer_auth(&a.token).json(body).send().map_err(|e| e.to_string())?;
    if r.status().is_success() { Ok(()) } else { Err(format!("Home Assistant answered {}", r.status().as_u16())) }
}

/// (the scene Home Assistant keeps of how a light was: its own way of putting one back, whatever the light)
fn ha_scene(id: &str) -> String { format!("omnipulse_before_{}", id.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect::<String>()) }

/// A Govee light's address for commands: its own port unless one's given (a test's)
fn govee_to(addr: &str) -> String { if addr.contains(':') { addr.to_string() } else { format!("{addr}:{GOVEE_PORT}") } }

fn govee_send(addr: &str, cmd: &str, data: Value) -> Result<(), String> {
    let s = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    s.send_to(json!({ "msg": { "cmd": cmd, "data": data } }).to_string().as_bytes(), govee_to(addr)).map_err(|e| e.to_string())?;
    Ok(())
}

/// (one asker at a time: Govee lights all answer to the same port on this PC)
static GOVEE_ASKING: Mutex<()> = Mutex::new(());

/// How a Govee light is now (on, brightness, colour), if it says: asked, its answer waited for on `answers`
fn govee_status(addr: &str, answers: u16) -> Option<Value> {
    let _one = GOVEE_ASKING.lock().unwrap_or_else(|e| e.into_inner());
    let s = UdpSocket::bind(("0.0.0.0", answers)).ok()?;
    s.set_read_timeout(Some(Duration::from_millis(300))).ok()?;
    let to = govee_to(addr);
    let ip = to.split(':').next().unwrap_or("").to_string();
    let ask = json!({ "msg": { "cmd": "devStatus", "data": {} } }).to_string();
    let end = Instant::now() + Duration::from_millis(1500);
    let mut buf = [0u8; 2048];
    let mut asked = 0;
    while Instant::now() < end {
        // (asked again if the first went missing)
        if asked < 2 { let _ = s.send_to(ask.as_bytes(), &to); asked += 1; }
        let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
        if from.ip().to_string() != ip { continue; }
        let Ok(v) = serde_json::from_slice::<Value>(&buf[..n]) else { continue };
        if v["msg"]["cmd"] == "devStatus" { return Some(v["msg"]["data"].clone()); }
    }
    None
}

// ---------- one light, as a command reaches it ----------
#[derive(Clone, Debug, PartialEq)]
enum Part {
    /// a room (or "0", every light of the bridge's): told as one while all its lights are this command's
    HueGroup { id: String, lights: Vec<String> },
    HueLight(String),
    Govee { addr: String, device: String },
    Nano { addr: String, token: String },
    /// one of Home Assistant's lights, by its entity id
    Ha(String),
    /// a Smart Life or Tuya light, with its key
    Tuya(tuya::Light),
    /// an Elgato light, by its address
    Elgato(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Plan { hue: Option<Hue>, ha: Option<Ha>, parts: Vec<Part> }

fn hue_key(h: &Hue, id: &str) -> String { format!("hue:{}:{id}", h.addr) }

impl Plan {
    /// Every light of the plan, by its own key (a room's: each of its lights)
    fn keys(&self) -> Vec<String> {
        let mut out = Vec::new();
        for p in &self.parts {
            match (p, &self.hue) {
                (Part::HueGroup { lights, .. }, Some(h)) => out.extend(lights.iter().map(|l| hue_key(h, l))),
                (Part::HueLight(id), Some(h)) => out.push(hue_key(h, id)),
                (Part::Govee { device, .. }, _) => out.push(format!("govee:{device}")),
                (Part::Nano { addr, .. }, _) => out.push(format!("nano:{addr}")),
                (Part::Ha(id), _) => out.push(format!("ha:{id}")),
                (Part::Tuya(l), _) => out.push(format!("tuya:{}", l.id)),
                (Part::Elgato(a), _) => out.push(format!("elgato:{a}")),
                _ => {}
            }
        }
        out.sort();
        out.dedup();
        out
    }
}

/// The lights a step names: all of them, or each name (a room, a light), commas between. Names that aren't
/// any light's come back too
fn plan(s: &Store, lights: &str) -> (Plan, Vec<String>) {
    let mut p = Plan { hue: s.hue.clone().map(|mut h| { h.lights.clear(); h.rooms.clear(); h }), ha: s.ha.clone().map(|mut a| { a.lights.clear(); a }), parts: Vec::new() };
    let wanted: Vec<String> = lights.split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).collect();
    let all = wanted.is_empty() || wanted.iter().any(|w| w == "all" || *w == ALL.to_lowercase());
    if all {
        if let Some(h) = s.hue.as_ref().filter(|h| !h.lights.is_empty()) { p.parts.push(Part::HueGroup { id: "0".into(), lights: h.lights.iter().map(|l| l.id.clone()).collect() }); }
        for g in &s.govee { p.parts.push(Part::Govee { addr: g.addr.clone(), device: g.device.clone() }); }
        for n in &s.nanoleaf { p.parts.push(Part::Nano { addr: n.addr.clone(), token: n.token.clone() }); }
        for t in s.tuya.iter().filter(|t| tuya_ready(t)) { p.parts.push(Part::Tuya(t.clone())); }
        for e in &s.elgato { p.parts.push(Part::Elgato(e.addr.clone())); }
        if let Some(a) = &s.ha { for l in &a.lights { p.parts.push(Part::Ha(l.id.clone())); } }
        return (p, Vec::new());
    }
    let mut missing = Vec::new();
    // (a name as the picker has it, "Desk (Hue)", or as its app has it, "Desk")
    let is = |w: &str, shown: &str, bare: &str| w == shown.to_lowercase() || w == bare.to_lowercase();
    for w in &wanted {
        let before = p.parts.len();
        if let Some(h) = &s.hue {
            for r in h.rooms.iter().filter(|r| is(w, &format!("{} (Hue Room)", r.name), &r.name)) { p.parts.push(Part::HueGroup { id: r.id.clone(), lights: r.lights.clone() }); }
            // (a room and a light with one name: the room, as it has the light in it)
            if p.parts.len() == before { for l in h.lights.iter().filter(|l| is(w, &format!("{} (Hue)", l.name), &l.name)) { p.parts.push(Part::HueLight(l.id.clone())); } }
        }
        for g in s.govee.iter().filter(|g| is(w, &govee_name(g), &g.device)) { p.parts.push(Part::Govee { addr: g.addr.clone(), device: g.device.clone() }); }
        for n in s.nanoleaf.iter().filter(|n| is(w, &format!("{} (Nanoleaf)", n.name), &n.name)) { p.parts.push(Part::Nano { addr: n.addr.clone(), token: n.token.clone() }); }
        for e in s.elgato.iter().filter(|e| is(w, &format!("{} (Elgato)", e.name), &e.name)) { p.parts.push(Part::Elgato(e.addr.clone())); }
        for t in s.tuya.iter().filter(|t| tuya_ready(t) && (is(w, &format!("{} (Smart Life)", t.name), &t.name) || *w == t.id.to_lowercase())) { p.parts.push(Part::Tuya(t.clone())); }
        // (Home Assistant's: by its name, or its entity id, "light.desk")
        if let Some(a) = &s.ha { for l in a.lights.iter().filter(|l| is(w, &format!("{} (Home Assistant)", l.name), &l.name) || *w == l.id.to_lowercase()) { p.parts.push(Part::Ha(l.id.clone())); } }
        if p.parts.len() == before { missing.push(w.clone()); }
    }
    p.parts.dedup();
    (p, missing)
}

// ---------- whose turn a light is, and how it was ----------
static TURN: AtomicU64 = AtomicU64::new(1);
/// each light's latest command, and how it was before the first of the timed ones still running
static OWNER: Mutex<Option<HashMap<String, u64>>> = Mutex::new(None);
static BEFORE: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);

fn mine(key: &str, turn: u64) -> bool { OWNER.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(key)).copied() == Some(turn) }

/// How a light is now, to put back later (None if it won't say)
fn read(plan: &Plan, key: &str, answers: u16) -> Option<Value> {
    if let (Some(h), Some(id)) = (&plan.hue, key.strip_prefix("hue:").and_then(|k| k.rsplit(':').next())) {
        if key == hue_key(h, id) { return hue_get(h, &format!("/lights/{id}")).ok().map(|v| v["state"].clone()).filter(|v| v.is_object()); }
    }
    for p in &plan.parts {
        match p {
            // (Home Assistant keeps how it was itself, as a scene)
            Part::Ha(id) if key == format!("ha:{id}") => {
                let a = plan.ha.as_ref()?;
                return ha_call(a, "scene/create", &json!({ "scene_id": ha_scene(id), "snapshot_entities": [id] })).ok().map(|()| json!({ "scene": format!("scene.{}", ha_scene(id)) }));
            }
            Part::Govee { addr, device } if key == format!("govee:{device}") => return govee_status(addr, answers),
            Part::Tuya(l) if key == format!("tuya:{}", l.id) => return tuya::status(l),
            Part::Elgato(a) if key == format!("elgato:{a}") => return elgato_get(a),
            Part::Nano { addr, token } if key == format!("nano:{addr}") => {
                let c = http(false).ok()?;
                let mut st: Value = c.get(nano_url(addr, token, "/state")).send().ok()?.json().ok()?;
                // (a moving effect playing: its name, to start it again)
                if st["colorMode"] == "effect" { st["effect"] = c.get(nano_url(addr, token, "/effects/select")).send().ok().and_then(|r| r.json::<Value>().ok()).unwrap_or(Value::Null); }
                return Some(st);
            }
            _ => {}
        }
    }
    None
}

/// A light put back as it was read
fn put_back(plan: &Plan, key: &str, was: &Value) {
    if let (Some(h), Some(id)) = (&plan.hue, key.strip_prefix("hue:").and_then(|k| k.rsplit(':').next())) {
        if key == hue_key(h, id) {
            let mut body = json!({ "alert": "none", "on": was["on"].as_bool().unwrap_or(true), "transitiontime": 4 });
            if body["on"] == true {
                if let Some(b) = was["bri"].as_u64() { body["bri"] = json!(b.max(1)); }
                match was["colormode"].as_str() {
                    Some("ct") => body["ct"] = was["ct"].clone(),
                    Some("hs") => { body["hue"] = was["hue"].clone(); body["sat"] = was["sat"].clone(); }
                    Some(_) => body["xy"] = was["xy"].clone(),
                    None => {}
                }
            }
            if let Err(e) = hue_put(h, &format!("/lights/{id}/state"), &body) { crate::diag::note(&format!("[lights] a Hue light couldn't be put back: {e}")); }
            return;
        }
    }
    for p in &plan.parts {
        match p {
            Part::Ha(id) if key == format!("ha:{id}") => {
                let Some(a) = &plan.ha else { continue };
                if let Err(e) = ha_call(a, "scene/turn_on", &json!({ "entity_id": was["scene"] })) { crate::diag::note(&format!("[lights] a Home Assistant light couldn't be put back: {e}")); }
            }
            Part::Govee { addr, device } if key == format!("govee:{device}") => {
                if was["onOff"].as_u64() == Some(0) { let _ = govee_send(addr, "turn", json!({ "value": 0 })); return; }
                let _ = govee_send(addr, "colorwc", json!({ "color": was["color"], "colorTemInKelvin": was["colorTemInKelvin"].as_u64().unwrap_or(0) }));
                let _ = govee_send(addr, "brightness", json!({ "value": was["brightness"].as_u64().unwrap_or(100).clamp(1, 100) }));
            }
            Part::Elgato(a) if key == format!("elgato:{a}") => {
                if let Err(e) = elgato_put(a, was.clone()) { crate::diag::note(&format!("[lights] an Elgato light couldn't be put back: {e}")); }
            }
            Part::Tuya(l) if key == format!("tuya:{}", l.id) => {
                if let Err(e) = tuya::set(l, tuya::back_dps(&l.layout, was)) { crate::diag::note(&format!("[lights] a Smart Life light couldn't be put back: {e}")); }
            }
            Part::Nano { addr, token } if key == format!("nano:{addr}") => {
                let on = was["on"]["value"].as_bool().unwrap_or(true);
                let r = if !on { nano_put(addr, token, "/state", &json!({ "on": { "value": false } })) }
                    else if let Some(name) = was["effect"].as_str().filter(|n| !n.is_empty()) {
                        nano_put(addr, token, "/effects", &json!({ "select": name })).and_then(|()| nano_put(addr, token, "/state", &json!({ "brightness": { "value": was["brightness"]["value"] } })))
                    } else if was["colorMode"] == "ct" { nano_put(addr, token, "/state", &json!({ "on": { "value": true }, "ct": { "value": was["ct"]["value"] }, "brightness": { "value": was["brightness"]["value"] } })) }
                    else { nano_put(addr, token, "/state", &json!({ "on": { "value": true }, "hue": { "value": was["hue"]["value"] }, "sat": { "value": was["sat"]["value"] }, "brightness": { "value": was["brightness"]["value"] } })) };
                if let Err(e) = r { crate::diag::note(&format!("[lights] Nanoleaf panels couldn't be put back: {e}")); }
            }
            _ => {}
        }
    }
}

/// What to tell a light: on in a colour, only how bright (fading over `fade` ms where it can), on, off, (Hue's
/// own) to blink till told to stop, or a strobe's dark and lit (at once, no fade)
#[derive(Clone, Copy, Debug, PartialEq)]
enum Tell { Colour((u8, u8, u8), u8), Bright(u8, u64), On, Off, Blink(bool), Dark, Lit(u8) }

fn hue_body(t: Tell) -> Value {
    match t {
        Tell::Colour(c, b) => { let (x, y) = hue_xy(c); json!({ "on": true, "xy": [x, y], "bri": hue_bri(b), "transitiontime": 0 }) }
        Tell::Bright(b, fade) => json!({ "bri": hue_bri(b), "transitiontime": fade / 100 }),
        Tell::On => json!({ "on": true }),
        Tell::Off => json!({ "on": false }),
        Tell::Blink(on) => json!({ "alert": if on { "lselect" } else { "none" } }),
        Tell::Dark => json!({ "on": false, "transitiontime": 0 }),
        Tell::Lit(b) => json!({ "on": true, "bri": hue_bri(b), "transitiontime": 0 }),
    }
}

/// (the colour each Smart Life light was last told: how bright it is and its colour are one setting of its)
static TUYA_COLOUR: Mutex<Option<HashMap<String, (u8, u8, u8)>>> = Mutex::new(None);

/// Every light of the plan that's still this command's, told. How many were
fn tell(plan: &Plan, turn: u64, t: Tell) -> usize {
    let mut told = 0;
    for p in &plan.parts {
        let r = match (p, &plan.hue) {
            (Part::HueGroup { id, lights }, Some(h)) => {
                let own: Vec<&String> = lights.iter().filter(|l| mine(&hue_key(h, l), turn)).collect();
                if own.is_empty() { continue; }
                // (as one, which the bridge does in step; light by light once another command has some of them)
                if own.len() == lights.len() { hue_put(h, &format!("/groups/{id}/action"), &hue_body(t)) }
                else { own.iter().map(|l| hue_put(h, &format!("/lights/{l}/state"), &hue_body(t))).fold(Ok(()), |a, b| a.and(b)) }
            }
            (Part::HueLight(id), Some(h)) => { if !mine(&hue_key(h, id), turn) { continue; } hue_put(h, &format!("/lights/{id}/state"), &hue_body(t)) }
            (Part::Govee { addr, device }, _) => {
                if !mine(&format!("govee:{device}"), turn) { continue; }
                match t {
                    Tell::Colour((r, g, b), bri) => govee_send(addr, "turn", json!({ "value": 1 }))
                        .and_then(|()| govee_send(addr, "colorwc", json!({ "color": { "r": r, "g": g, "b": b }, "colorTemInKelvin": 0 })))
                        .and_then(|()| govee_send(addr, "brightness", json!({ "value": bri.clamp(1, 100) }))),
                    Tell::Bright(bri, _) => govee_send(addr, "brightness", json!({ "value": bri.clamp(1, 100) })),
                    Tell::On => govee_send(addr, "turn", json!({ "value": 1 })),
                    Tell::Off => govee_send(addr, "turn", json!({ "value": 0 })),
                    Tell::Blink(_) => Ok(()),
                    // (dimmed right down, not switched off: a Govee light fades slowly on and off)
                    Tell::Dark => govee_send(addr, "brightness", json!({ "value": 1 })),
                    Tell::Lit(bri) => govee_send(addr, "brightness", json!({ "value": bri.clamp(1, 100) })),
                }
            }
            (Part::Nano { addr, token }, _) => {
                if !mine(&format!("nano:{addr}"), turn) { continue; }
                match t {
                    Tell::Colour(c, bri) => { let (h, s) = hue_sat(c); nano_put(addr, token, "/state", &json!({ "on": { "value": true }, "hue": { "value": h }, "sat": { "value": s }, "brightness": { "value": bri.clamp(1, 100) } })) }
                    Tell::Bright(bri, fade) => nano_put(addr, token, "/state", &json!({ "brightness": { "value": bri.clamp(1, 100), "duration": fade / 1000 } })),
                    Tell::On => nano_put(addr, token, "/state", &json!({ "on": { "value": true } })),
                    Tell::Off => nano_put(addr, token, "/state", &json!({ "on": { "value": false } })),
                    Tell::Blink(_) => Ok(()),
                    Tell::Dark => nano_put(addr, token, "/state", &json!({ "brightness": { "value": 0, "duration": 0 } })),
                    Tell::Lit(bri) => nano_put(addr, token, "/state", &json!({ "brightness": { "value": bri.clamp(1, 100), "duration": 0 } })),
                }
            }
            (Part::Tuya(l), _) => {
                if !mine(&format!("tuya:{}", l.id), turn) { continue; }
                let last = || TUYA_COLOUR.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|m| m.get(&l.id)).copied().unwrap_or((255, 255, 255));
                match t {
                    Tell::Colour(c, bri) => {
                        TUYA_COLOUR.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(l.id.clone(), c);
                        tuya::set(l, tuya::colour_dps(&l.layout, c, bri))
                    }
                    Tell::Bright(bri, _) | Tell::Lit(bri) => tuya::set(l, tuya::colour_dps(&l.layout, last(), bri)),
                    Tell::On => tuya::set(l, tuya::power_dps(&l.layout, true)),
                    Tell::Off => tuya::set(l, tuya::power_dps(&l.layout, false)),
                    Tell::Blink(_) => Ok(()),
                    // (dimmed right down, not switched off: these fade slowly on and off)
                    Tell::Dark => tuya::set(l, tuya::colour_dps(&l.layout, last(), 1)),
                }
            }
            (Part::Elgato(a), _) => {
                if !mine(&format!("elgato:{a}"), turn) { continue; }
                // (white light only: a colour picks how warm it is, red-ish warm, blue-ish cool)
                let bri = |b: u8| u64::from(b.clamp(3, 100));
                match t {
                    Tell::Colour(c, b) => elgato_put(a, json!({ "on": 1, "brightness": bri(b), "temperature": elgato_warmth(c) })),
                    Tell::Bright(b, _) | Tell::Lit(b) => elgato_put(a, json!({ "on": 1, "brightness": bri(b) })),
                    Tell::On => elgato_put(a, json!({ "on": 1 })),
                    Tell::Off | Tell::Dark => elgato_put(a, json!({ "on": 0 })),
                    Tell::Blink(_) => Ok(()),
                }
            }
            (Part::Ha(id), _) => {
                let Some(a) = plan.ha.as_ref().filter(|_| mine(&format!("ha:{id}"), turn)) else { continue };
                match t {
                    Tell::Colour((r, g, b), bri) => ha_call(a, "light/turn_on", &json!({ "entity_id": id, "rgb_color": [r, g, b], "brightness_pct": bri.clamp(1, 100), "transition": 0 })),
                    Tell::Bright(bri, fade) => ha_call(a, "light/turn_on", &json!({ "entity_id": id, "brightness_pct": bri.clamp(1, 100), "transition": fade as f64 / 1000.0 })),
                    Tell::On => ha_call(a, "light/turn_on", &json!({ "entity_id": id })),
                    Tell::Off => ha_call(a, "light/turn_off", &json!({ "entity_id": id })),
                    Tell::Blink(_) => Ok(()),
                    Tell::Dark => ha_call(a, "light/turn_off", &json!({ "entity_id": id, "transition": 0 })),
                    Tell::Lit(bri) => ha_call(a, "light/turn_on", &json!({ "entity_id": id, "brightness_pct": bri.clamp(1, 100), "transition": 0 })),
                }
            }
            _ => continue,
        };
        match r { Ok(()) => told += 1, Err(e) => crate::diag::note(&format!("[lights] a light didn't take it: {e}")) }
    }
    told
}

/// Waits `ms`, in short naps; false as soon as none of the plan's lights are this command's any more
fn nap(keys: &[String], turn: u64, ms: u64) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        if !keys.iter().any(|k| mine(k, turn)) { return false; }
        let now = Instant::now();
        if now >= end { return true; }
        std::thread::sleep((end - now).min(Duration::from_millis(50)));
    }
}

/// A command done, start to finish (its own thread's work): how each light was read first if it's timed, the
/// effect, then each light still this command's put back
fn perform(plan: &Plan, cmd: &Cmd, turn: u64, answers: u16) {
    let keys = plan.keys();
    let secs = if cmd.seconds.is_finite() { cmd.seconds.clamp(0.0, 3600.0) } else { 0.0 };
    let timed = secs > 0.0;
    for k in &keys {
        let had = BEFORE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|m| m.contains_key(k));
        if timed && !had {
            match read(plan, k, answers) {
                Some(v) => { BEFORE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).entry(k.clone()).or_insert(v); }
                None => crate::diag::note("[lights] a light didn't say how it was, so it stays as it's set"),
            }
        }
        // (set to stay: there's nothing to go back to)
        if !timed { if let Some(m) = BEFORE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() { m.remove(k); } }
    }
    let bri = cmd.brightness.clamp(1, 100);
    let low = (bri / 8).max(1);
    // (a flash or a pulse set to stay: three seconds of it, then the colour stays)
    let len = (if timed { secs } else { 3.0 } * 1000.0) as u64;
    let end = Instant::now() + Duration::from_millis(len);
    let left = |end: Instant| end.saturating_duration_since(Instant::now()).as_millis() as u64;
    match cmd.what.as_str() {
        "on" => { tell(plan, turn, Tell::On); if timed { nap(&keys, turn, len); } }
        "off" => { tell(plan, turn, Tell::Off); if timed { nap(&keys, turn, len); } }
        "flash" => {
            tell(plan, turn, Tell::Colour(cmd.colour, bri));
            // (Hue blinks by itself, 15 seconds a time; the others are dimmed and lit again from here)
            tell(plan, turn, Tell::Blink(true));
            let (mut dim, mut blinked) = (true, Instant::now());
            while left(end) > 0 {
                tell_others(plan, turn, Tell::Bright(if dim { low } else { bri }, 0));
                dim = !dim;
                if !nap(&keys, turn, left(end).min(350)) { break; }
                if blinked.elapsed() > Duration::from_secs(14) { tell(plan, turn, Tell::Blink(true)); blinked = Instant::now(); }
            }
            tell(plan, turn, Tell::Blink(false));
            tell_others(plan, turn, Tell::Bright(bri, 0));
        }
        "strobe" => {
            tell(plan, turn, Tell::Colour(cmd.colour, bri));
            // (each light told by itself, a room's too: a bridge takes a room's changes only about once a second)
            let each = Plan { hue: plan.hue.clone(), ha: plan.ha.clone(), parts: plan.parts.iter().flat_map(|p| match p { Part::HueGroup { lights, .. } => lights.iter().map(|l| Part::HueLight(l.clone())).collect(), x => vec![x.clone()] }).collect() };
            let hue = each.parts.iter().filter(|p| matches!(p, Part::HueLight(_))).count() as u64;
            let step = strobe_step(hue);
            let mut lit = true;
            while left(end) > 0 {
                if !nap(&keys, turn, left(end).min(step)) { break; }
                lit = !lit;
                tell(&each, turn, if lit { Tell::Lit(bri) } else { Tell::Dark });
            }
            tell(&each, turn, Tell::Lit(bri));
        }
        "pulse" => {
            tell(plan, turn, Tell::Colour(cmd.colour, bri));
            let mut dim = true;
            while left(end) > 0 {
                tell(plan, turn, Tell::Bright(if dim { low } else { bri }, 900));
                dim = !dim;
                if !nap(&keys, turn, left(end).min(1000)) { break; }
            }
            tell(plan, turn, Tell::Bright(bri, 300));
        }
        _ => { tell(plan, turn, Tell::Colour(cmd.colour, bri)); if timed { nap(&keys, turn, len); } }
    }
    if !timed { return; }
    for k in keys.iter().filter(|k| mine(k, turn)) {
        let was = BEFORE.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(k));
        if let Some(was) = was { put_back(plan, k, &was); }
    }
}

/// A strobe's time between dark and lit, in ms. Never under 167: three flashes a second is the most that's
/// safe to show (more can set off a seizure in someone with photosensitive epilepsy, a viewer's or yours).
/// Slower with several Hue lights, as a bridge takes about ten changes a second in all
pub fn strobe_step(hue_lights: u64) -> u64 { (hue_lights * 100).max(167) }

/// (a flash's dimming, for the lights that don't blink by themselves: not the bridge's)
fn tell_others(plan: &Plan, turn: u64, t: Tell) -> usize {
    let rest = Plan { hue: None, ha: plan.ha.clone(), parts: plan.parts.iter().filter(|p| matches!(p, Part::Govee { .. } | Part::Nano { .. } | Part::Ha(_) | Part::Tuya(_))).cloned().collect() };
    if rest.parts.is_empty() { 0 } else { tell(&rest, turn, t) }
}

fn claim(plan: &Plan) -> u64 {
    let turn = TURN.fetch_add(1, Ordering::SeqCst);
    let mut o = OWNER.lock().unwrap_or_else(|e| e.into_inner());
    let m = o.get_or_insert_with(HashMap::new);
    for k in plan.keys() { m.insert(k, turn); }
    turn
}

/// A step's command, started (it carries on by itself): how many lights it's for. An error if nothing's
/// linked, or a name isn't any light's
pub fn run(cmd: Cmd) -> Result<usize, String> {
    let s = store();
    if names(&s).is_empty() { return Err("no lights are linked yet (Settings > Streaming > Suite > Lights)".into()); }
    let (plan, missing) = plan(&s, &cmd.lights);
    if let Some(m) = missing.first() { return Err(format!("there's no light called \"{m}\" (pick one from the step's list)")); }
    let n = plan.keys().len();
    if n == 0 { return Err("no lights to set".into()); }
    let turn = claim(&plan);
    std::thread::spawn(move || perform(&plan, &cmd, turn, GOVEE_ANSWERS));
    Ok(n)
}

// ---------- finding and linking ----------
/// What answers to a service's name on the home network, within `wait`: (address, port, its name)
fn mdns(service: &str, wait: Duration) -> Vec<(String, u16, String)> {
    let Ok(d) = mdns_sd::ServiceDaemon::new() else { return Vec::new() };
    let Ok(rx) = d.browse(service) else { return Vec::new() };
    let end = Instant::now() + wait;
    let mut out: Vec<(String, u16, String)> = Vec::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        match rx.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) => {
                let Some(a) = info.get_addresses().iter().find(|a| a.is_ipv4()).copied() else { continue };
                let name = info.get_fullname().strip_suffix(service).unwrap_or(info.get_fullname()).trim_end_matches('.').to_string();
                if !out.iter().any(|x| x.0 == a.to_string()) { out.push((a.to_string(), info.get_port(), name)); }
            }
            Ok(_) => {}
            Err(_) => break,
        }
    }
    let _ = d.shutdown();
    out
}

/// The Hue Bridges on the home network: their addresses (asked of the network, then of Hue's own finder)
pub fn hue_find() -> Vec<String> {
    let mut found: Vec<String> = mdns("_hue._tcp.local.", Duration::from_secs(3)).into_iter().map(|x| x.0).collect();
    if found.is_empty() {
        let list: Option<Value> = http(false).ok().and_then(|c| c.get("https://discovery.meethue.com/").send().ok()).and_then(|r| r.json().ok());
        found = list.as_ref().and_then(|v| v.as_array()).into_iter().flatten().filter_map(|b| b["internalipaddress"].as_str().map(String::from)).collect();
    }
    found
}

/// A bridge's lights and rooms, read again
fn hue_read(h: &mut Hue) -> Result<(), String> {
    let lights = hue_get(h, "/lights")?;
    let Some(map) = lights.as_object() else { return Err(lights[0]["error"]["description"].as_str().unwrap_or("the bridge didn't list its lights").to_string()) };
    let num = |id: &str| id.parse::<u32>().unwrap_or(u32::MAX);
    h.lights = map.iter().map(|(id, l)| HueLight { id: id.clone(), name: l["name"].as_str().unwrap_or(id).to_string() }).collect();
    h.lights.sort_by_key(|l| num(&l.id));
    let groups = hue_get(h, "/groups")?;
    h.rooms = groups.as_object().into_iter().flatten()
        .filter(|(_, g)| matches!(g["type"].as_str(), Some("Room" | "Zone" | "LightGroup")))
        .map(|(id, g)| HueRoom { id: id.clone(), name: g["name"].as_str().unwrap_or(id).to_string(), lights: g["lights"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect() })
        .filter(|r| !r.lights.is_empty()).collect();
    h.rooms.sort_by_key(|r| num(&r.id));
    Ok(())
}

/// The bridge at `addr`, linked and kept
pub fn hue_link(addr: &str, wait: Duration) -> Result<Hue, String> {
    let h = hue_link_at(addr, wait)?;
    let kept = h.clone();
    keep(|s| s.hue = Some(kept));
    Ok(h)
}

/// The bridge at `addr`, linked: asked for a key every two seconds until its button's been pressed (or `wait`
/// is up), then its lights and rooms read
fn hue_link_at(addr: &str, wait: Duration) -> Result<Hue, String> {
    let addr = addr.trim().trim_start_matches("http://").trim_start_matches("https://").trim_end_matches('/').to_string();
    if addr.is_empty() { return Err("Type the bridge's address first, or click Find My Bridge.".into()); }
    // (an older bridge answers plainly; a newer one only over https)
    let plain = http(false)?.get(format!("http://{addr}/api/0/config")).send().ok().and_then(|r| r.json::<Value>().ok()).is_some_and(|v| v.is_object());
    let mut h = Hue { addr: addr.clone(), tls: !plain, ..Hue::default() };
    let end = Instant::now() + wait;
    loop {
        let url = format!("{}://{}/api", if h.tls { "https" } else { "http" }, h.addr);
        let v: Value = http(h.tls)?.post(url).json(&json!({ "devicetype": "OmniPulse#desktop" })).send()
            .map_err(|_| format!("Nothing at {addr} answered as a Hue Bridge. Check the address."))?
            .json().map_err(|_| format!("What's at {addr} didn't answer as a Hue Bridge does."))?;
        if let Some(key) = v[0]["success"]["username"].as_str() { h.key = key.to_string(); break; }
        // (101: its button hasn't been pressed yet)
        if v[0]["error"]["type"].as_u64() != Some(101) { return Err(format!("The bridge said: {}", v[0]["error"]["description"].as_str().unwrap_or("no"))); }
        if Instant::now() + Duration::from_secs(2) > end { return Err("The bridge's button wasn't pressed in time. Press the round button on top of it, then click Link again.".into()); }
        std::thread::sleep(Duration::from_secs(2));
    }
    hue_read(&mut h)?;
    Ok(h)
}

/// The linked bridge's lights and rooms read again (new ones, renamed ones): how many lights
pub fn hue_refresh() -> Result<usize, String> {
    let Some(mut h) = store().hue else { return Ok(0) };
    hue_read(&mut h)?;
    let n = h.lights.len();
    keep(|s| s.hue = Some(h));
    Ok(n)
}

/// The Govee lights that answer on the home network within `wait` (LAN Control on in their app), asked on
/// `scan`, their answers heard on `answers`
fn govee_scan(scan: &str, answers: u16, wait: Duration) -> Result<Vec<Govee>, String> {
    let _one = GOVEE_ASKING.lock().unwrap_or_else(|e| e.into_inner());
    let s = UdpSocket::bind(("0.0.0.0", answers)).map_err(|_| "Another program is using Govee's port on this PC (another lights app?). Close it, then look again.".to_string())?;
    s.set_read_timeout(Some(Duration::from_millis(300))).map_err(|e| e.to_string())?;
    let ask = json!({ "msg": { "cmd": "scan", "data": { "account_topic": "reserve" } } }).to_string();
    let end = Instant::now() + wait;
    let mut out: Vec<Govee> = Vec::new();
    let mut buf = [0u8; 2048];
    let mut asked = Instant::now() - Duration::from_secs(10);
    while Instant::now() < end {
        if asked.elapsed() > Duration::from_millis(1200) { let _ = s.send_to(ask.as_bytes(), scan); asked = Instant::now(); }
        let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
        let Ok(v) = serde_json::from_slice::<Value>(&buf[..n]) else { continue };
        if v["msg"]["cmd"] != "scan" { continue; }
        let d = &v["msg"]["data"];
        let g = Govee { addr: d["ip"].as_str().map(String::from).unwrap_or_else(|| from.ip().to_string()), device: d["device"].as_str().unwrap_or("").to_string(), sku: d["sku"].as_str().unwrap_or("").to_string() };
        if !g.device.is_empty() && !out.iter().any(|x| x.device == g.device) { out.push(g); }
    }
    Ok(out)
}

/// Govee lights looked for, and kept (ones found before stay, at their new address if it's changed): how
/// many are known now
pub fn govee_find() -> Result<usize, String> {
    let found = govee_scan(GOVEE_SCAN, GOVEE_ANSWERS, Duration::from_secs(4))?;
    keep(|s| for g in found {
        match s.govee.iter_mut().find(|x| x.device == g.device) { Some(x) => *x = g, None => s.govee.push(g) }
    });
    Ok(store().govee.len())
}

// ---------- Elgato lights ----------
fn elgato_url(addr: &str, path: &str) -> String { if addr.contains(':') { format!("http://{addr}{path}") } else { format!("http://{addr}:{ELGATO_PORT}{path}") } }

/// How it is: { on, brightness, temperature }
fn elgato_get(addr: &str) -> Option<Value> {
    let v: Value = http(false).ok()?.get(elgato_url(addr, "/elgato/lights")).timeout(Duration::from_secs(3)).send().ok()?.json().ok()?;
    Some(v["lights"][0].clone()).filter(|x| x.is_object())
}

/// Told: any of on (0 or 1), brightness (3 to 100), temperature (143 to 344: 7000 K to 2900 K)
fn elgato_put(addr: &str, light: Value) -> Result<(), String> {
    let mut l = json!({});
    for k in ["on", "brightness", "temperature"] { if !light[k].is_null() { l[k] = light[k].clone(); } }
    let r = http(false)?.put(elgato_url(addr, "/elgato/lights")).json(&json!({ "numberOfLights": 1, "lights": [l] })).timeout(Duration::from_secs(3)).send().map_err(|e| e.to_string())?;
    if r.status().is_success() { Ok(()) } else { Err(format!("an Elgato light said {}", r.status())) }
}

/// A colour as an Elgato light's warmth: red over blue warmer (up to 344), blue over red cooler (down to 143)
fn elgato_warmth((r, _, b): (u8, u8, u8)) -> u64 {
    let lean = (f64::from(r) - f64::from(b) + 255.0) / 510.0;
    (143.0 + lean * 201.0).round().clamp(143.0, 344.0) as u64
}

/// The Elgato lights on the home network, found (by their own name for themselves on it, then each one's name
/// as Control Center has it) and kept. How many there are
pub fn elgato_find() -> usize {
    let found = mdns("_elg._tcp.local.", Duration::from_secs(3));
    let lights: Vec<Elgato> = found.into_iter().map(|(ip, port, name)| {
        let addr = if port == ELGATO_PORT || port == 0 { ip } else { format!("{ip}:{port}") };
        let info: Value = http(false).ok().and_then(|c| c.get(elgato_url(&addr, "/elgato/accessory-info")).timeout(Duration::from_secs(3)).send().ok()).and_then(|r| r.json().ok()).unwrap_or(Value::Null);
        let shown = info["displayName"].as_str().filter(|x| !x.trim().is_empty()).or(info["productName"].as_str()).map(String::from).unwrap_or(name);
        Elgato { addr, name: shown }
    }).collect();
    let n = lights.len();
    if n > 0 { keep(|s| { for l in lights { s.elgato.retain(|x| x.addr != l.addr); s.elgato.push(l); } }); }
    store().elgato.len().max(n)
}

/// An Elgato light by its address, typed (when the network doesn't say where it is): kept, if it answers
pub fn elgato_add(addr: &str) -> Result<Elgato, String> {
    let addr = addr.trim().trim_start_matches("http://").trim_end_matches('/').to_string();
    if addr.is_empty() { return Err("Type the light's address first, or click Find My Elgato Lights.".into()); }
    if elgato_get(&addr).is_none() { return Err(format!("Nothing at {addr} answered as an Elgato light. Check the address in Control Center (the light's settings).")); }
    let info: Value = http(false)?.get(elgato_url(&addr, "/elgato/accessory-info")).send().ok().and_then(|r| r.json().ok()).unwrap_or(Value::Null);
    let e = Elgato { addr: addr.clone(), name: info["displayName"].as_str().filter(|x| !x.trim().is_empty()).or(info["productName"].as_str()).unwrap_or("Elgato Light").to_string() };
    let kept = e.clone();
    keep(|s| { s.elgato.retain(|x| x.addr != kept.addr); s.elgato.push(kept); });
    Ok(e)
}

/// The Nanoleaf panels on the home network: (address:port, name)
pub fn nano_find() -> Vec<(String, String)> {
    mdns("_nanoleafapi._tcp.local.", Duration::from_secs(3)).into_iter().map(|(ip, port, name)| (format!("{ip}:{port}"), name)).collect()
}

/// The panels at `addr`, linked and kept
pub fn nano_link(addr: &str, wait: Duration) -> Result<Nano, String> {
    let n = nano_link_at(addr, wait)?;
    let kept = n.clone();
    keep(|s| { s.nanoleaf.retain(|x| x.addr != kept.addr); s.nanoleaf.push(kept); });
    Ok(n)
}

/// The panels at `addr`, linked: asked for a key every two seconds until their power button's been held (or
/// `wait` is up)
fn nano_link_at(addr: &str, wait: Duration) -> Result<Nano, String> {
    let mut addr = addr.trim().trim_start_matches("http://").trim_end_matches('/').to_string();
    if addr.is_empty() { return Err("Type the panels' address first, or click Find My Nanoleaf.".into()); }
    if !addr.contains(':') { addr = format!("{addr}:{NANO_PORT}"); }
    let end = Instant::now() + wait;
    let token = loop {
        let r = http(false)?.post(format!("http://{addr}/api/v1/new")).send().map_err(|_| format!("Nothing at {addr} answered as Nanoleaf panels. Check the address."))?;
        if r.status().is_success() {
            let v: Value = r.json().map_err(|_| "The panels' answer couldn't be read.".to_string())?;
            match v["auth_token"].as_str() { Some(t) => break t.to_string(), None => return Err("The panels didn't give a key.".into()) }
        }
        if Instant::now() + Duration::from_secs(2) > end { return Err("The panels weren't ready in time. Hold their power button for 5 to 7 seconds, until its light flashes, then click Link again.".into()); }
        std::thread::sleep(Duration::from_secs(2));
    };
    let info: Value = http(false)?.get(nano_url(&addr, &token, "/")).send().ok().and_then(|r| r.json().ok()).unwrap_or(Value::Null);
    Ok(Nano { addr: addr.clone(), token, name: info["name"].as_str().filter(|x| !x.is_empty()).unwrap_or("Nanoleaf").to_string() })
}

/// A Home Assistant's lights, read: every "light." it has, by name
fn ha_read(a: &mut Ha) -> Result<(), String> {
    let r = http(false)?.get(format!("{}/api/states", a.addr)).bearer_auth(&a.token).send().map_err(|_| format!("Nothing at {} answered as Home Assistant. Check the address.", a.addr))?;
    if r.status().as_u16() == 401 { return Err("Home Assistant didn't take that token. Make a new Long-Lived Access Token and paste it again.".into()); }
    if !r.status().is_success() { return Err(format!("Home Assistant answered {}.", r.status().as_u16())); }
    let v: Value = r.json().map_err(|_| format!("What's at {} didn't answer as Home Assistant does.", a.addr))?;
    a.lights = v.as_array().into_iter().flatten().filter_map(|e| {
        let id = e["entity_id"].as_str().filter(|id| id.starts_with("light."))?;
        // (one that's gone from the home isn't one to set)
        if e["state"] == "unavailable" { return None; }
        Some(HueLight { id: id.to_string(), name: e["attributes"]["friendly_name"].as_str().filter(|n| !n.is_empty()).unwrap_or(id).to_string() })
    }).collect();
    a.lights.sort_by_key(|l| l.name.to_lowercase());
    Ok(())
}

/// The Home Assistant at `addr`, with a token made in it: its lights read (no keeping)
fn ha_link_at(addr: &str, token: &str) -> Result<Ha, String> {
    if addr.trim().is_empty() { return Err("Type Home Assistant's address first, like homeassistant.local:8123.".into()); }
    if token.trim().is_empty() { return Err("Paste a Long-Lived Access Token from Home Assistant first.".into()); }
    let mut a = Ha { addr: ha_base(addr), token: token.trim().to_string(), lights: Vec::new() };
    ha_read(&mut a)?;
    Ok(a)
}

/// The Home Assistant at `addr`, linked and kept
pub fn ha_link(addr: &str, token: &str) -> Result<Ha, String> {
    let a = ha_link_at(addr, token)?;
    let kept = a.clone();
    keep(|s| s.ha = Some(kept));
    Ok(a)
}

/// The linked Home Assistant's lights read again: how many
pub fn ha_refresh() -> Result<usize, String> {
    let Some(mut a) = store().ha else { return Ok(0) };
    ha_read(&mut a)?;
    let n = a.lights.len();
    keep(|s| s.ha = Some(a));
    Ok(n)
}

/// What a look for Smart Life lights came to: lights ready to set, devices that aren't lights, ones not
/// heard on the home network (switched off, or on another network), ones that talk a newer way that isn't
/// done here yet, and ones that were heard but didn't answer
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct TuyaLook { pub lights: usize, pub others: usize, pub away: usize, pub newer: usize, pub silent: usize }

/// The kinds of device Tuya calls lights (bulbs, strips, strings, ceiling and mood lights, dimmers)
const TUYA_LIGHTS: &[&str] = &["dj", "dd", "dc", "fwd", "xdd", "fsd", "tyndj", "gyd", "tgq", "tgkg"];

/// An account's devices sorted, with those heard on the home network (id, address, how it talks) and what
/// was kept before. A device that's heard is asked how it is: its settings say whether it's a light. Ones
/// that could be lights but can't be asked yet are kept, with their keys, to ask again later
fn tuya_sort(found: &[tuya::Found], heard: &[(String, String, String)], known: &[tuya::Light]) -> (Vec<tuya::Light>, TuyaLook) {
    let (mut out, mut look) = (Vec::new(), TuyaLook::default());
    for f in found {
        // (what was known of it, if its key's still the same: a light set up again in its app has a new one)
        let was = known.iter().find(|k| k.id == f.id && k.key == f.key);
        let mut l = tuya::Light { id: f.id.clone(), name: f.name.clone(), key: f.key.clone(), ..was.cloned().unwrap_or_default() };
        let maybe = f.category.is_empty() || TUYA_LIGHTS.contains(&f.category.as_str());
        match heard.iter().find(|h| h.0 == f.id) {
            Some(h) => { l.addr = h.1.clone(); l.ver = h.2.clone(); }
            // (not heard: one that was a light before stays one, where it was; one that talks the newer way
            // is still that)
            None if !l.ver.is_empty() && l.ver != "3.3" => {}
            None if !tuya_ready(&l) => { if maybe { look.away += 1; out.push(l); } else { look.others += 1; } continue; }
            None => {}
        }
        if l.ver != "3.3" {
            l.layout.clear();
            if maybe { look.newer += 1; out.push(l); } else { look.others += 1; }
            continue;
        }
        if l.layout.is_empty() {
            match tuya::status(&l) {
                Some(dps) => { l.layout = tuya::layout_of(&dps).to_string(); if l.layout.is_empty() { look.others += 1; continue; } }
                None => { if maybe { look.silent += 1; out.push(l); } else { look.others += 1; } continue; }
            }
        }
        look.lights += 1;
        out.push(l);
    }
    (out, look)
}

/// An account's devices (from a sign-in), matched with what's on the home network, and the lights kept
pub fn tuya_keep(found: Vec<tuya::Found>) -> Result<TuyaLook, String> {
    if found.is_empty() { return Err("Signed in, but your Smart Life account has no devices in it.".into()); }
    // (the keys are kept even if the home network can't be listened to now: no need to sign in again)
    let heard = tuya::hear(tuya::HERE_PORT, Duration::from_secs(8));
    let (lights, look) = tuya_sort(&found, heard.as_deref().unwrap_or(&[]), &store().tuya);
    keep(|s| s.tuya = lights);
    match heard { Ok(_) => Ok(look), Err(e) => Err(format!("You're signed in and your lights are saved, but they couldn't be looked for on your home network. {e}")) }
}

/// The kept Smart Life devices looked for on the home network again: ones that have moved, been switched
/// on since, or didn't answer before
pub fn tuya_refresh() -> Result<TuyaLook, String> {
    let known = store().tuya;
    if known.is_empty() { return Ok(TuyaLook::default()); }
    let heard = tuya::hear(tuya::HERE_PORT, Duration::from_secs(8))?;
    let found: Vec<tuya::Found> = known.iter().map(|k| tuya::Found { id: k.id.clone(), name: k.name.clone(), key: k.key.clone(), category: String::new() }).collect();
    let (lights, look) = tuya_sort(&found, &heard, &known);
    keep(|s| s.tuya = lights);
    Ok(look)
}

/// A make's lights unlinked ("hue", "govee", "nanoleaf", "ha", "tuya")
pub fn forget(make: &str) {
    keep(|s| match make { "hue" => s.hue = None, "govee" => s.govee.clear(), "nanoleaf" => s.nanoleaf.clear(), "ha" => s.ha = None, "tuya" => s.tuya.clear(), "elgato" => s.elgato.clear(), _ => {} });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn an_elgato_lights_warmth_follows_the_colour() {
        assert_eq!(elgato_warmth((255, 120, 0)), 344);
        assert_eq!(elgato_warmth((0, 120, 255)), 143);
        let mid = elgato_warmth((255, 255, 255));
        assert!(mid > 200 && mid < 290, "{mid}");
        let s = Store { elgato: vec![Elgato { addr: "10.0.0.9".into(), name: "Key Light".into() }], ..Default::default() };
        assert!(names(&s).contains(&"Key Light (Elgato)".to_string()));
        let (p, missing) = plan(&s, "key light");
        assert!(missing.is_empty() && p.keys() == vec!["elgato:10.0.0.9".to_string()]);
        assert_eq!(elgato_url("10.0.0.9", "/elgato/lights"), "http://10.0.0.9:9123/elgato/lights");
    }

    /// A made-up bridge or set of panels on this PC: answers as `answer` says, and keeps what it was asked
    /// ("PUT /api/k/lights/1/state {...}")
    fn fake(answer: impl Fn(&str, &str, &str) -> String + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let addr = format!("127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        std::thread::spawn(move || for mut rq in server.incoming_requests() {
            let mut body = String::new();
            let _ = rq.as_reader().read_to_string(&mut body);
            let (method, url) = (rq.method().to_string(), rq.url().to_string());
            seen2.lock().unwrap().push(format!("{method} {url} {body}").trim().to_string());
            let out = answer(&method, &url, &body);
            let code = if out == "403" { 403 } else { 200 };
            let _ = rq.respond(tiny_http::Response::from_string(if out == "403" { String::new() } else { out }).with_status_code(code));
        });
        (addr, seen)
    }

    fn bridge() -> (Hue, Arc<Mutex<Vec<String>>>) {
        let (addr, seen) = fake(|method, url, _| match (method, url) {
            ("GET", "/api/k/lights") => json!({ "1": { "name": "Desk" }, "2": { "name": "Shelf" }, "10": { "name": "Lamp" } }).to_string(),
            ("GET", "/api/k/groups") => json!({ "1": { "name": "Office", "type": "Room", "lights": ["1", "2"] }, "2": { "name": "TV", "type": "Entertainment", "lights": ["10"] } }).to_string(),
            ("GET", "/api/k/lights/1") => json!({ "state": { "on": true, "bri": 120, "colormode": "ct", "ct": 366, "xy": [0.4, 0.4] } }).to_string(),
            ("GET", "/api/k/lights/2") => json!({ "state": { "on": false, "bri": 254, "colormode": "xy", "xy": [0.2, 0.3] } }).to_string(),
            ("GET", "/api/k/lights/10") => json!({ "state": { "on": true, "bri": 9, "colormode": "xy", "xy": [0.1, 0.2] } }).to_string(),
            _ => json!([{ "success": {} }]).to_string(),
        });
        let mut h = Hue { addr, tls: false, key: "k".into(), ..Hue::default() };
        hue_read(&mut h).unwrap();
        (h, seen)
    }

    fn cmd(lights: &str, what: &str, seconds: f64) -> Cmd { Cmd { lights: lights.into(), what: what.into(), colour: (255, 0, 0), brightness: 100, seconds } }

    fn puts(seen: &Arc<Mutex<Vec<String>>>) -> Vec<String> { seen.lock().unwrap().iter().filter(|x| x.starts_with("PUT")).cloned().collect() }

    #[test]
    fn colours_are_read_as_typed() {
        assert_eq!(colour("#FF8000"), Some((255, 128, 0)));
        assert_eq!(colour(" f00 "), Some((255, 0, 0)));
        assert_eq!(colour("Purple"), Some((138, 43, 226)));
        assert_eq!(colour("#12345"), None);
        assert_eq!(colour("%colour%"), None);
        // (red, as Hue and as Nanoleaf take it)
        let (x, y) = hue_xy((255, 0, 0));
        assert!((x - 0.7006).abs() < 0.001 && (y - 0.2993).abs() < 0.001, "{x} {y}");
        assert_eq!(hue_sat((255, 0, 0)), (0, 100));
        assert_eq!(hue_sat((0, 0, 255)), (240, 100));
        assert_eq!(hue_sat((255, 255, 255)), (0, 0));
        assert_eq!((hue_bri(100), hue_bri(1), hue_bri(50)), (254, 3, 127));
    }

    #[test]
    fn a_bridges_lights_and_rooms_are_listed_and_named() {
        let (h, _) = bridge();
        // (in the bridge's own order; a room for the TV's sync isn't one to set)
        assert_eq!(h.lights.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Desk", "Shelf", "Lamp"]);
        assert_eq!(h.rooms, vec![HueRoom { id: "1".into(), name: "Office".into(), lights: vec!["1".into(), "2".into()] }]);
        let ha = Ha { addr: "http://10.0.0.7:8123".into(), token: "x".into(), lights: vec![HueLight { id: "light.bed".into(), name: "Bed".into() }] };
        let s = Store { hue: Some(h), govee: vec![Govee { addr: "10.0.0.9".into(), device: "1F:80:C5:32:32:36:72:4E".into(), sku: "H6159".into() }], nanoleaf: vec![Nano { addr: "10.0.0.8:16021".into(), token: "t".into(), name: "Shapes".into() }], ha: Some(ha), tuya: Vec::new(), elgato: vec![] };
        assert_eq!(names(&s), ["All Your Lights", "Office (Hue Room)", "Desk (Hue)", "Shelf (Hue)", "Lamp (Hue)", "Govee H6159 72:4E", "Shapes (Nanoleaf)", "Bed (Home Assistant)"]);
        assert_eq!(counts(&s), (3, 1, 1, 1, 0));
        assert!(names(&Store::default()).is_empty());
        // all of them: the bridge's as one, and each of the others
        let (p, missing) = plan(&s, "");
        assert!(missing.is_empty());
        assert_eq!(p.parts.len(), 4);
        assert_eq!(p.keys().len(), 6);
        assert_eq!(plan(&s, "LIGHT.BED").0.parts, vec![Part::Ha("light.bed".into())]);
        // by name, as picked or as its app has it; a name that's no light's is said
        let (p, missing) = plan(&s, "office, lamp (hue), Shapes, Kitchen");
        assert_eq!(p.parts, vec![Part::HueGroup { id: "1".into(), lights: vec!["1".into(), "2".into()] }, Part::HueLight("10".into()), Part::Nano { addr: "10.0.0.8:16021".into(), token: "t".into() }]);
        assert_eq!(missing, ["kitchen"]);
    }

    #[test]
    fn a_timed_colour_goes_back_to_how_each_light_was() {
        let (h, seen) = bridge();
        let s = Store { hue: Some(h), ..Store::default() };
        let (p, _) = plan(&s, "Office");
        let turn = claim(&p);
        perform(&p, &cmd("Office", "colour", 0.3), turn, 0);
        let got = puts(&seen);
        // (the room told as one; then each light put back: one to its warm white, one off again)
        assert_eq!(got.len(), 3, "{got:?}");
        assert!(got[0].starts_with("PUT /api/k/groups/1/action ") && got[0].contains("\"xy\":[0.7006,0.2993]") && got[0].contains("\"bri\":254"), "{}", got[0]);
        let back1: Value = serde_json::from_str(got.iter().find(|x| x.starts_with("PUT /api/k/lights/1/state ")).unwrap().splitn(3, ' ').nth(2).unwrap()).unwrap();
        assert_eq!(back1, json!({ "alert": "none", "on": true, "transitiontime": 4, "bri": 120, "ct": 366 }));
        let back2: Value = serde_json::from_str(got.iter().find(|x| x.starts_with("PUT /api/k/lights/2/state ")).unwrap().splitn(3, ' ').nth(2).unwrap()).unwrap();
        assert_eq!(back2, json!({ "alert": "none", "on": false, "transitiontime": 4 }));
    }

    #[test]
    fn a_colour_set_to_stay_isnt_put_back() {
        let (h, seen) = bridge();
        let s = Store { hue: Some(h), ..Store::default() };
        let (p, _) = plan(&s, "Lamp");
        let turn = claim(&p);
        perform(&p, &cmd("Lamp", "colour", 0.0), turn, 0);
        let got = puts(&seen);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].starts_with("PUT /api/k/lights/10/state "));
        // (nor asked how it was)
        assert!(!seen.lock().unwrap().iter().any(|x| x.starts_with("GET /api/k/lights/10")));
    }

    #[test]
    fn a_newer_command_takes_a_light_over_and_it_goes_back_to_how_it_first_was() {
        let (h, seen) = bridge();
        let s = Store { hue: Some(h), ..Store::default() };
        let (p, _) = plan(&s, "Office");
        let first = claim(&p);
        let (p1, t1) = (p.clone(), std::thread::spawn({ let p = p.clone(); move || perform(&p, &cmd("Office", "pulse", 5.0), first, 0) }));
        std::thread::sleep(Duration::from_millis(400));
        // a second one for one of the room's two lights, while the first runs
        let (p2, _) = plan(&s, "Desk");
        let second = claim(&p2);
        perform(&p2, &cmd("Desk", "colour", 0.3), second, 0);
        // (the Desk went back to how it was before the first; the first carries on with the Shelf alone)
        let back: Vec<String> = puts(&seen).into_iter().filter(|x| x.contains("\"alert\":\"none\"")).collect();
        assert_eq!(back.len(), 1, "{back:?}");
        assert!(back[0].starts_with("PUT /api/k/lights/1/state ") && back[0].contains("\"ct\":366"));
        std::thread::sleep(Duration::from_millis(1300));
        let after: Vec<String> = puts(&seen).into_iter().skip_while(|x| !x.contains("\"alert\":\"none\"")).skip(1).collect();
        assert!(!after.is_empty() && after.iter().all(|x| x.starts_with("PUT /api/k/lights/2/state ")), "{after:?}");
        // the first ended by a newer command for the whole room: it stops, and puts nothing back itself
        let third = claim(&p1);
        t1.join().unwrap();
        let n = puts(&seen).len();
        assert!(mine(&p1.keys()[0], third));
        assert_eq!(puts(&seen).len(), n);
        // (how the Shelf was is still kept, for the command that has it now)
        assert!(BEFORE.lock().unwrap().as_ref().unwrap().contains_key(&p1.keys()[1]));
    }

    #[test]
    fn a_flash_has_the_bridge_blink_and_stops_it() {
        let (h, seen) = bridge();
        let s = Store { hue: Some(h), ..Store::default() };
        let (p, _) = plan(&s, "Lamp");
        let turn = claim(&p);
        perform(&p, &cmd("Lamp", "flash", 0.5), turn, 0);
        let got = puts(&seen);
        assert!(got[0].contains("\"xy\""));
        assert!(got[1].contains("\"alert\":\"lselect\""), "{got:?}");
        assert!(got[2].contains("\"alert\":\"none\""));
        // (and back as it was: dim, its own colour)
        assert!(got.last().unwrap().contains("\"bri\":9") && got.last().unwrap().contains("\"xy\":[0.1,0.2]"));
        assert_eq!(got.len(), 4, "{got:?}");
    }

    #[test]
    fn a_bridge_is_linked_once_its_button_is_pressed() {
        let asked = Arc::new(AtomicU64::new(0));
        let a2 = asked.clone();
        let (addr, seen) = fake(move |method, url, _| match (method, url) {
            ("GET", "/api/0/config") => json!({ "name": "Hue Bridge", "bridgeid": "X" }).to_string(),
            // (not pressed the first time it's asked)
            ("POST", "/api") => if a2.fetch_add(1, Ordering::SeqCst) == 0 { json!([{ "error": { "type": 101, "description": "link button not pressed" } }]).to_string() } else { json!([{ "success": { "username": "newkey" } }]).to_string() },
            ("GET", "/api/newkey/lights") => json!({ "1": { "name": "Desk" } }).to_string(),
            ("GET", "/api/newkey/groups") => json!({}).to_string(),
            _ => "403".into(),
        });
        let h = hue_link_at(&format!("http://{addr}/"), Duration::from_secs(6)).unwrap();
        assert_eq!((h.key.as_str(), h.tls, h.lights.len()), ("newkey", false, 1));
        assert!(seen.lock().unwrap().iter().any(|x| x.starts_with("POST /api {\"devicetype\":\"OmniPulse#desktop\"}")));
        // (as its file keeps it, and reads it back)
        let kept: Store = serde_json::from_slice(&serde_json::to_vec(&Store { hue: Some(h.clone()), ..Store::default() }).unwrap()).unwrap();
        assert_eq!(kept.hue, Some(h));
        // not pressed in time: said plainly
        let (addr, _) = fake(|method, url, _| if (method, url) == ("POST", "/api") { json!([{ "error": { "type": 101, "description": "link button not pressed" } }]).to_string() } else { "{}".into() });
        assert!(hue_link_at(&addr, Duration::from_secs(1)).unwrap_err().contains("wasn't pressed in time"));
        assert!(hue_link_at(" ", Duration::from_secs(1)).unwrap_err().contains("Find My Bridge"));
    }

    #[test]
    fn nanoleaf_panels_take_a_colour_and_go_back_to_their_effect() {
        let (addr, seen) = fake(|method, url, _| match (method, url) {
            ("GET", "/api/v1/t/state") => json!({ "on": { "value": true }, "brightness": { "value": 40 }, "hue": { "value": 10 }, "sat": { "value": 20 }, "ct": { "value": 4000 }, "colorMode": "effect" }).to_string(),
            ("GET", "/api/v1/t/effects/select") => "\"Northern Lights\"".into(),
            _ => String::new(),
        });
        let s = Store { nanoleaf: vec![Nano { addr, token: "t".into(), name: "Shapes".into() }], ..Store::default() };
        let (p, _) = plan(&s, "Shapes");
        let turn = claim(&p);
        perform(&p, &cmd("Shapes", "colour", 0.2), turn, 0);
        let got = puts(&seen);
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(serde_json::from_str::<Value>(got[0].splitn(3, ' ').nth(2).unwrap()).unwrap(), json!({ "on": { "value": true }, "hue": { "value": 0 }, "sat": { "value": 100 }, "brightness": { "value": 100 } }));
        assert!(got[1].starts_with("PUT /api/v1/t/effects ") && got[1].contains("Northern Lights"));
        assert!(got[2].starts_with("PUT /api/v1/t/state ") && got[2].contains("\"value\":40"));
    }

    #[test]
    fn nanoleaf_panels_are_linked_once_their_button_is_held() {
        let asked = Arc::new(AtomicU64::new(0));
        let a2 = asked.clone();
        let (addr, _) = fake(move |method, url, _| match (method, url) {
            ("POST", "/api/v1/new") => if a2.fetch_add(1, Ordering::SeqCst) == 0 { "403".into() } else { json!({ "auth_token": "tok" }).to_string() },
            ("GET", "/api/v1/tok/") => json!({ "name": "Shapes 1A2B" }).to_string(),
            _ => "403".into(),
        });
        // (the address as typed, with or without its port)
        let n = nano_link_at(&format!("http://{addr}/"), Duration::from_secs(6)).unwrap();
        assert_eq!((n.token.as_str(), n.name.as_str(), n.addr == addr), ("tok", "Shapes 1A2B", true));
    }

    #[test]
    fn a_strobe_is_never_faster_than_three_flashes_a_second() {
        assert_eq!((strobe_step(0), strobe_step(1), strobe_step(2), strobe_step(6)), (167, 167, 200, 600));
        let (h, seen) = bridge();
        let s = Store { hue: Some(h), ..Store::default() };
        let (p, _) = plan(&s, "Lamp");
        let turn = claim(&p);
        let began = Instant::now();
        perform(&p, &cmd("Lamp", "strobe", 1.0), turn, 0);
        assert!(began.elapsed() >= Duration::from_millis(1000));
        let got = puts(&seen);
        // (dark and lit by turns, at once, no fade; no more than six changes in its second; then as it was)
        let dark = got.iter().filter(|x| x.contains("\"on\":false,\"transitiontime\":0")).count();
        let lit = got.iter().filter(|x| x.contains("\"on\":true,\"transitiontime\":0") && !x.contains("xy")).count();
        assert!((2..=3).contains(&dark) && (3..=4).contains(&lit), "{got:?}");
        assert!(got.last().unwrap().contains("\"alert\":\"none\"") && got.last().unwrap().contains("\"bri\":9"));
    }

    #[test]
    fn home_assistants_lights_are_listed_set_and_put_back_by_its_own_scene() {
        let (addr, seen) = fake(|method, url, _| match (method, url) {
            ("GET", "/api/states") => json!([
                { "entity_id": "light.desk_lamp", "state": "on", "attributes": { "friendly_name": "Desk Lamp" } },
                { "entity_id": "switch.fan", "state": "off", "attributes": { "friendly_name": "Fan" } },
                { "entity_id": "light.gone", "state": "unavailable", "attributes": { "friendly_name": "Gone" } },
                { "entity_id": "light.bed", "state": "off", "attributes": {} },
            ]).to_string(),
            _ => "[]".into(),
        });
        // (the address as typed: no http://, its port given)
        let a = ha_link_at(&addr, " tok ").unwrap();
        assert_eq!(a.addr, format!("http://{addr}"));
        assert_eq!(a.lights, vec![HueLight { id: "light.desk_lamp".into(), name: "Desk Lamp".into() }, HueLight { id: "light.bed".into(), name: "light.bed".into() }]);
        assert_eq!((ha_base("homeassistant.local"), ha_base("https://x.ui.nabu.casa/")), ("http://homeassistant.local:8123".to_string(), "https://x.ui.nabu.casa".to_string()));
        assert!(ha_link_at(&addr, "").unwrap_err().contains("Long-Lived Access Token"));
        let s = Store { ha: Some(a), ..Store::default() };
        let (p, missing) = plan(&s, "Desk Lamp (Home Assistant)");
        assert!(missing.is_empty());
        let turn = claim(&p);
        perform(&p, &cmd("", "colour", 0.2), turn, 0);
        let posts: Vec<String> = seen.lock().unwrap().iter().filter(|x| x.starts_with("POST")).cloned().collect();
        assert_eq!(posts.len(), 3, "{posts:?}");
        assert_eq!(posts[0], "POST /api/services/scene/create {\"scene_id\":\"omnipulse_before_light_desk_lamp\",\"snapshot_entities\":[\"light.desk_lamp\"]}");
        assert_eq!(posts[1], "POST /api/services/light/turn_on {\"brightness_pct\":100,\"entity_id\":\"light.desk_lamp\",\"rgb_color\":[255,0,0],\"transition\":0}");
        assert_eq!(posts[2], "POST /api/services/scene/turn_on {\"entity_id\":\"scene.omnipulse_before_light_desk_lamp\"}");
    }

    /// A made-up Govee light on this PC: answers a scan and "how are you" to `answers`, keeps what it was told
    #[test]
    fn smart_life_devices_are_sorted_into_lights_and_the_rest() {
        let key = "0123456789abcdef";
        let (lamp, _) = tuya::tests::bulb(key, json!({ "20": true, "21": "white", "22": 400, "23": 0 }), false);
        let (old, _) = tuya::tests::bulb(key, json!({ "1": true, "2": "colour", "3": 255, "5": "ff00000000ffff" }), true);
        let (plug, _) = tuya::tests::bulb(key, json!({ "1": true, "9": 0, "18": 120 }), false);
        let found = |id: &str, name: &str, category: &str| tuya::Found { id: id.into(), name: name.into(), key: key.into(), category: category.into() };
        let all = [found("lamp", "Lamp", "dj"), found("old", "Old Bulb", ""), found("plug", "Heater", "cz"), found("off", "Shelf", "dd"), found("fan", "Fan", "fs"), found("new", "New Strip", "dd"), found("deaf", "Deaf", "dj")];
        let heard = |id: &str, addr: &str, ver: &str| (id.to_string(), addr.to_string(), ver.to_string());
        let here = [heard("lamp", &lamp, "3.3"), heard("old", &old, "3.3"), heard("plug", &plug, "3.3"), heard("new", "127.0.0.1:9", "3.5"), heard("deaf", "127.0.0.1:9", "3.3")];
        let (lights, look) = tuya_sort(&all, &here, &[]);
        assert_eq!(look, TuyaLook { lights: 2, others: 2, away: 1, newer: 1, silent: 1 });
        assert_eq!(lights.iter().map(|l| format!("{} {} {}", l.id, l.ver, l.layout)).collect::<Vec<_>>(), ["lamp 3.3 b", "old 3.3 a", "off  ", "new 3.5 ", "deaf 3.3 "]);
        let s = Store { tuya: lights.clone(), ..Store::default() };
        assert_eq!(names(&s), [ALL, "Lamp (Smart Life)", "Old Bulb (Smart Life)"]);
        assert_eq!(counts(&s).4, 2);
        // looked for again later, with nothing heard: the lights stay where they were; the one that was off
        // is on now, and is a light
        let (shelf, _) = tuya::tests::bulb(key, json!({ "20": false, "21": "colour", "24": "000003e803e8" }), false);
        let again: Vec<tuya::Found> = lights.iter().map(|l| found(&l.id, &l.name, "")).collect();
        let (lights2, look2) = tuya_sort(&again, &[heard("off", &shelf, "3.3")], &lights);
        assert_eq!(look2, TuyaLook { lights: 3, others: 0, away: 1, newer: 1, silent: 0 });
        assert_eq!(lights2[0], lights[0]);
        assert_eq!((lights2[2].addr.as_str(), lights2[2].layout.as_str()), (shelf.as_str(), "b"));
        // (set up again in its app: a new key, so what it was isn't taken on trust)
        let (lights3, _) = tuya_sort(&[tuya::Found { key: "ffffffffffffffff".into(), ..found("lamp", "Lamp", "dj") }], &[], &lights);
        assert_eq!((lights3[0].layout.as_str(), lights3[0].addr.as_str()), ("", ""));
    }

    #[test]
    fn a_smart_life_light_takes_a_colour_and_goes_back_to_how_it_was() {
        let key = "0123456789abcdef";
        let (addr, seen) = tuya::tests::bulb(key, json!({ "20": true, "21": "white", "22": 400, "23": 100, "24": "00f003e803e8" }), false);
        let s = Store { tuya: vec![tuya::Light { id: "tl1".into(), name: "Lamp".into(), key: key.into(), addr, ver: "3.3".into(), layout: "b".into() }, tuya::Light { id: "tl2".into(), name: "Unseen".into(), key: key.into(), ..Default::default() }], ..Store::default() };
        // (by its name as the picker has it, as its app has it, or its id; one not heard yet isn't any light)
        for name in ["Lamp (Smart Life)", "lamp", "TL1", ""] { let (p, missing) = plan(&s, name); assert_eq!((p.keys(), missing), (vec!["tuya:tl1".to_string()], Vec::<String>::new()), "{name}"); }
        assert_eq!(plan(&s, "Unseen").1, ["unseen"]);
        let (p, _) = plan(&s, "Lamp");
        let turn = claim(&p);
        perform(&p, &cmd("Lamp", "colour", 0.3), turn, 0);
        assert_eq!(*seen.lock().unwrap(), ["{\"20\":true,\"21\":\"colour\",\"24\":\"000003e803e8\"}", "{\"20\":true,\"21\":\"white\",\"22\":400,\"23\":100}"]);
        // a strobe: dimmed right down and lit again, in the colour, never faster than three flashes a second
        seen.lock().unwrap().clear();
        let turn = claim(&p);
        let began = Instant::now();
        perform(&p, &cmd("Lamp", "strobe", 0.6), turn, 0);
        let got = seen.lock().unwrap().clone();
        assert_eq!(got.first().map(String::as_str), Some("{\"20\":true,\"21\":\"colour\",\"24\":\"000003e803e8\"}"));
        assert!(got.iter().any(|g| g.contains("000003e8000a")), "{got:?}");
        assert!(got.len() <= 2 + 2 + (began.elapsed().as_millis() / 167) as usize, "{got:?}");
        assert_eq!(got.last().map(String::as_str), Some("{\"20\":true,\"21\":\"white\",\"22\":400,\"23\":100}"));
    }

    fn govee_fake(answers: u16) -> (String, Arc<Mutex<Vec<String>>>) {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = format!("127.0.0.1:{}", s.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (seen2, me) = (seen.clone(), addr.clone());
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while let Ok((n, _)) = s.recv_from(&mut buf) {
                let v: Value = serde_json::from_slice(&buf[..n]).unwrap_or(Value::Null);
                let cmd = v["msg"]["cmd"].as_str().unwrap_or("").to_string();
                seen2.lock().unwrap().push(format!("{cmd} {}", v["msg"]["data"]));
                let answer = match cmd.as_str() {
                    "scan" => json!({ "msg": { "cmd": "scan", "data": { "ip": me, "device": "AA:BB:CC:DD:EE:FF:11:22", "sku": "H6159" } } }),
                    "devStatus" => json!({ "msg": { "cmd": "devStatus", "data": { "onOff": 1, "brightness": 35, "color": { "r": 1, "g": 2, "b": 3 }, "colorTemInKelvin": 0 } } }),
                    _ => continue,
                };
                let _ = s.send_to(answer.to_string().as_bytes(), ("127.0.0.1", answers));
            }
        });
        (addr, seen)
    }

    #[test]
    fn govee_lights_are_found_flashed_and_put_back() {
        let answers = { let s = UdpSocket::bind("127.0.0.1:0").unwrap(); s.local_addr().unwrap().port() };
        let (addr, seen) = govee_fake(answers);
        // (the scan sent straight to the made-up light, in place of the whole network)
        let found = govee_scan(&addr, answers, Duration::from_millis(900)).unwrap();
        assert_eq!(found, vec![Govee { addr: addr.clone(), device: "AA:BB:CC:DD:EE:FF:11:22".into(), sku: "H6159".into() }]);
        assert_eq!(govee_name(&found[0]), "Govee H6159 11:22");
        let s = Store { govee: found, ..Store::default() };
        let (p, missing) = plan(&s, "govee h6159 11:22");
        assert!(missing.is_empty());
        let turn = claim(&p);
        perform(&p, &cmd("", "flash", 0.8), turn, answers);
        std::thread::sleep(Duration::from_millis(200));
        let got: Vec<String> = seen.lock().unwrap().iter().filter(|x| !x.starts_with("scan")).cloned().collect();
        // asked how it was; on, red, full; dimmed and lit; then back to how it was
        assert!(got[0].starts_with("devStatus"), "{got:?}");
        let at = |what: &str| got.iter().position(|x| x == what).unwrap_or_else(|| panic!("no {what} in {got:?}"));
        assert!(at("turn {\"value\":1}") < at("colorwc {\"color\":{\"b\":0,\"g\":0,\"r\":255},\"colorTemInKelvin\":0}"));
        assert!(at("brightness {\"value\":12}") < at("colorwc {\"color\":{\"b\":3,\"g\":2,\"r\":1},\"colorTemInKelvin\":0}"));
        assert_eq!(got.last().unwrap(), "brightness {\"value\":35}");
    }
}
