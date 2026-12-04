// Tuya lights (the ones the Smart Life and Tuya Smart apps run) on the home network, for lights.rs.
//
// A Tuya light takes commands straight from this PC, but only from someone who has its own key. Only Tuya
// gives the keys out, to whoever the phone app's owner says yes to. Two ways to them, each used once, with
// nothing kept but the lights' own keys:
//  - signing in with the phone app: you type the app's User Code, a QR code is shown, you scan it with the
//    app and say yes. It's the sign-in Home Assistant's Tuya page uses, on Home Assistant's own registration
//    with Tuya (OmniPulse has none of its own yet). OmniPulse reads the keys and signs out again.
//  - a free Tuya developer account with the phone app linked to it: its Access ID and Access Secret.
// The lights say where they are on the network themselves, every few seconds. After that nothing goes
// through Tuya: commands go to each light over the home network (its version 3.3 way of talking; the newer
// 3.4 and 3.5 aren't done yet).

use aes_gcm::aes::cipher::{generic_array::GenericArray, BlockDecrypt, BlockEncrypt, KeyInit};
use aes_gcm::aes::Aes128;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A light, linked: its id, its name in the phone app, its own key, where it is on the home network, how it
/// talks ("3.3"), and which settings it has ("b": the newer bulbs' 20 to 24; "a": the older ones' 1 to 5)
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
pub struct Light { pub id: String, pub name: String, pub key: String, pub addr: String, pub ver: String, pub layout: String }

/// A device of the phone app's, as Tuya lists it: its id, its name in the app, its own key, what kind of
/// device Tuya says it is ("dj": a light)
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Found { pub id: String, pub name: String, pub key: String, pub category: String }

/// (what every Tuya device's "here I am" is locked with)
const HERE_KEY: [u8; 16] = [0x6c, 0x1e, 0xc8, 0xe2, 0xbb, 0x9b, 0xb5, 0x9a, 0xb5, 0x0b, 0x0d, 0xaf, 0x64, 0x9b, 0x41, 0x0a];
pub const HERE_PORT: u16 = 6667;
const PORT: u16 = 6668;
/// Tuya's data centres: an account's devices are in one of them
pub const HOSTS: &[&str] = &["https://openapi.tuyaus.com", "https://openapi-ueaz.tuyaus.com", "https://openapi.tuyaeu.com", "https://openapi-weaz.tuyaeu.com", "https://openapi.tuyain.com", "https://openapi-sg.iotbing.com", "https://openapi.tuyacn.com"];
const CONTROL: u32 = 7;
const STATUS: u32 = 8;
const QUERY: u32 = 10;
const CONTROL_NEW: u32 = 13;

// ---------- locking and unlocking ----------
/// AES-128, each block by itself, padded as Tuya does: locked, or unlocked (None if it isn't whole, or the
/// key's wrong)
fn ecb(key: &[u8], data: &[u8], lock: bool) -> Option<Vec<u8>> {
    let c = Aes128::new_from_slice(key).ok()?;
    let mut v = data.to_vec();
    if lock {
        let pad = 16 - v.len() % 16;
        v.extend(std::iter::repeat_n(pad as u8, pad));
        for b in v.chunks_mut(16) { c.encrypt_block(GenericArray::from_mut_slice(b)); }
        return Some(v);
    }
    if v.is_empty() || v.len() % 16 != 0 { return None; }
    for b in v.chunks_mut(16) { c.decrypt_block(GenericArray::from_mut_slice(b)); }
    let pad = *v.last()? as usize;
    if pad == 0 || pad > 16 || !v[v.len() - pad..].iter().all(|&x| x as usize == pad) { return None; }
    v.truncate(v.len() - pad);
    Some(v)
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= u32::from(b);
        for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }; }
    }
    !c
}

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 { k[..32].copy_from_slice(&Sha256::digest(key)); } else { k[..key.len()].copy_from_slice(key); }
    let inner = Sha256::new().chain_update(k.map(|b| b ^ 0x36)).chain_update(msg).finalize();
    Sha256::new().chain_update(k.map(|b| b ^ 0x5c)).chain_update(inner).finalize().into()
}

// ---------- a light's messages ----------
/// A message as it goes on the line: its number, what kind it is, what it carries
fn frame(seq: u32, cmd: u32, payload: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(payload.len() + 24);
    v.extend(0x0000_55AAu32.to_be_bytes());
    v.extend(seq.to_be_bytes());
    v.extend(cmd.to_be_bytes());
    v.extend(((payload.len() + 8) as u32).to_be_bytes());
    v.extend(payload);
    let c = crc32(&v);
    v.extend(c.to_be_bytes());
    v.extend(0x0000_AA55u32.to_be_bytes());
    v
}

/// One message off the line: (what kind, what it carries, a light's return code left off)
fn read_frame(s: &mut impl Read) -> std::io::Result<(u32, Vec<u8>)> {
    let bad = |t: &str| std::io::Error::new(std::io::ErrorKind::InvalidData, t.to_string());
    let mut head = [0u8; 16];
    s.read_exact(&mut head)?;
    if head[..4] != [0, 0, 0x55, 0xAA] { return Err(bad("not a Tuya message")); }
    let cmd = u32::from_be_bytes([head[8], head[9], head[10], head[11]]);
    let len = u32::from_be_bytes([head[12], head[13], head[14], head[15]]) as usize;
    if !(8..=8192).contains(&len) { return Err(bad("a message of a wrong length")); }
    let mut body = vec![0u8; len];
    s.read_exact(&mut body)?;
    let mut data = &body[..len - 8];
    // (a light's own messages start with a return code, 0 or 1)
    if data.len() >= 4 && data[..3] == [0, 0, 0] { data = &data[4..]; }
    Ok((cmd, data.to_vec()))
}

/// What a light's message says, unlocked with its key (its "3.3" heading left off)
fn open(key: &[u8], data: &[u8]) -> Option<Value> {
    let d = if data.starts_with(b"3.3") && data.len() >= 15 { &data[15..] } else { data };
    serde_json::from_slice(&ecb(key, d, false)?).ok()
}

fn now() -> String { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()).to_string() }

static SEQ: AtomicU32 = AtomicU32::new(1);
/// (each light's line, kept open a few seconds between commands: a strobe's come quickly)
static LINES: Mutex<Option<HashMap<String, (TcpStream, Instant)>>> = Mutex::new(None);

fn connect(l: &Light) -> Result<TcpStream, String> {
    let to = if l.addr.contains(':') { l.addr.clone() } else { format!("{}:{PORT}", l.addr) };
    let addr = to.to_socket_addrs().ok().and_then(|mut a| a.next()).ok_or_else(|| format!("{} isn't an address", l.addr))?;
    let s = TcpStream::connect_timeout(&addr, Duration::from_millis(1500)).map_err(|_| format!("{} didn't answer on the home network", l.name))?;
    let _ = s.set_nodelay(true);
    let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
    Ok(s)
}

/// A message sent to a light. With `reply`, the first message of one of those kinds that carries something
/// is waited for (on a line of its own, so nothing older is taken for it); without, the light's nod is
/// read if it comes at once, and the line's kept for the next command
fn exchange(l: &Light, cmd: u32, payload: &[u8], reply: Option<&[u32]>) -> Result<Option<Vec<u8>>, String> {
    let msg = frame(SEQ.fetch_add(1, Ordering::SeqCst), cmd, payload);
    let kept = if reply.is_some() { None } else {
        LINES.lock().unwrap_or_else(|e| e.into_inner()).as_mut().and_then(|m| m.remove(&l.id)).filter(|x| x.1.elapsed() < Duration::from_secs(8)).map(|x| x.0)
    };
    let mut line = kept;
    for attempt in 0..2 {
        let mut s = match line.take() { Some(s) => s, None => connect(l)? };
        if s.write_all(&msg).is_err() { continue; }
        let Some(kinds) = reply else {
            let _ = s.set_read_timeout(Some(Duration::from_millis(120)));
            match read_frame(&mut s) {
                // (a kept line the light had hung up on: said again on a new one)
                Err(e) if attempt == 0 && matches!(e.kind(), std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted) => continue,
                _ => {}
            }
            LINES.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(l.id.clone(), (s, Instant::now()));
            return Ok(None);
        };
        let _ = s.set_read_timeout(Some(Duration::from_millis(300)));
        let end = Instant::now() + Duration::from_millis(1800);
        while Instant::now() < end {
            match read_frame(&mut s) {
                Ok((c, d)) if kinds.contains(&c) && !d.is_empty() => return Ok(Some(d)),
                Ok(_) => {}
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
        }
        return Ok(None);
    }
    Err(format!("{} didn't take it", l.name))
}

/// A light's settings changed ({"20": true, "24": "..."})
pub fn set(l: &Light, dps: Value) -> Result<(), String> {
    let say = json!({ "devId": l.id, "uid": l.id, "t": now(), "dps": dps }).to_string();
    let mut payload = b"3.3".to_vec();
    payload.extend([0u8; 12]);
    payload.extend(ecb(l.key.as_bytes(), say.as_bytes(), true).ok_or("that light's key isn't one")?);
    exchange(l, CONTROL, &payload, None).map(|_| ())
}

/// How a light is now: its settings by number, if it says (None too if its key's wrong)
pub fn status(l: &Light) -> Option<Value> {
    let key = l.key.as_bytes();
    let ask = json!({ "gwId": l.id, "devId": l.id, "uid": l.id, "t": now() }).to_string();
    let raw = exchange(l, QUERY, &ecb(key, ask.as_bytes(), true)?, Some(&[QUERY])).ok()??;
    if let Some(v) = open(key, &raw) { return Some(v["dps"].clone()).filter(|d| d.is_object()); }
    // (some lights only say when each setting's asked for by number, and answer as a change)
    if !String::from_utf8_lossy(&raw).contains("unvalid") { return None; }
    let all: serde_json::Map<String, Value> = ["1", "2", "3", "4", "5", "20", "21", "22", "23", "24", "25"].iter().map(|k| (k.to_string(), Value::Null)).collect();
    let ask = json!({ "devId": l.id, "uid": l.id, "t": now(), "dps": all }).to_string();
    let mut payload = b"3.3".to_vec();
    payload.extend([0u8; 12]);
    payload.extend(ecb(key, ask.as_bytes(), true)?);
    let raw = exchange(l, CONTROL_NEW, &payload, Some(&[STATUS, CONTROL_NEW])).ok().flatten()?;
    open(key, &raw).map(|v| v["dps"].clone()).filter(|d| d.is_object())
}

// ---------- what a light's settings mean ----------
/// Which settings a device has, from how it says it is: "b" (a newer bulb's), "a" (an older one's), or ""
/// (not a light: a plug, a switch)
pub fn layout_of(dps: &Value) -> &'static str {
    if dps["20"].is_boolean() && (dps["21"].is_string() || dps["22"].is_number() || dps["24"].is_string()) { "b" }
    else if dps["1"].is_boolean() && dps["2"].is_string() && (dps["3"].is_number() || dps["5"].is_string()) { "a" }
    else { "" }
}

fn hsv((r, g, b): (u8, u8, u8)) -> (f64, f64, f64) {
    let (r, g, b) = (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 { 0.0 } else if max == r { 60.0 * ((g - b) / d).rem_euclid(6.0) } else if max == g { 60.0 * ((b - r) / d + 2.0) } else { 60.0 * ((r - g) / d + 4.0) };
    (h, if max == 0.0 { 0.0 } else { d / max }, max)
}

/// On, in a colour, this bright (1 to 100)
pub fn colour_dps(layout: &str, rgb: (u8, u8, u8), bri: u8) -> Value {
    let (h, s, v) = hsv(rgb);
    let bri = f64::from(bri.clamp(1, 100)) / 100.0;
    if layout == "a" {
        let dim = |c: u8| (f64::from(c) * bri).round() as u8;
        let hex = format!("{:02x}{:02x}{:02x}{:04x}{:02x}{:02x}", dim(rgb.0), dim(rgb.1), dim(rgb.2), h.round() as u32 % 360, (s * 255.0).round() as u32, ((v * bri * 255.0).round() as u32).max(1));
        return json!({ "1": true, "2": "colour", "5": hex });
    }
    json!({ "20": true, "21": "colour", "24": format!("{:04x}{:04x}{:04x}", h.round() as u32 % 360, (s * 1000.0).round() as u32, ((bri * 1000.0).round() as u32).max(10)) })
}

pub fn power_dps(layout: &str, on: bool) -> Value { if layout == "a" { json!({ "1": on }) } else { json!({ "20": on }) } }

/// A light put back as it said it was: off, or on in the mode it was in with that mode's own settings
pub fn back_dps(layout: &str, was: &Value) -> Value {
    let (power, mode, white, colour, scene): (&str, &str, &[&str], &str, &str) = if layout == "a" { ("1", "2", &["3", "4"], "5", "6") } else { ("20", "21", &["22", "23"], "24", "25") };
    if was[power] == false { return json!({ power: false }); }
    let mut out = serde_json::Map::new();
    out.insert(power.into(), json!(true));
    let m = was[mode].as_str().unwrap_or("");
    if !m.is_empty() { out.insert(mode.into(), json!(m)); }
    let keep: Vec<&str> = match m { "colour" => vec![colour], "scene" => vec![scene], "white" => white.to_vec(), _ => Vec::new() };
    for k in keep { if !was[k].is_null() { out.insert(k.into(), was[k].clone()); } }
    Value::Object(out)
}

// ---------- finding them ----------
/// A 3.5 device's "here I am", unlocked: its 18 bytes of heading, 12 to start the lock, what it says (AES-GCM,
/// the heading after its first 4 bytes signed with it), a 16-byte seal, 4 bytes to end
fn here_newer(msg: &[u8]) -> Option<Vec<u8>> {
    use aes_gcm::aead::Aead;
    if msg.len() < 18 + 12 + 16 + 4 { return None; }
    let len = u32::from_be_bytes([msg[14], msg[15], msg[16], msg[17]]) as usize;
    if len < 28 || 18 + len > msg.len() { return None; }
    let c = aes_gcm::Aes128Gcm::new_from_slice(&HERE_KEY).ok()?;
    let plain = c.decrypt(aes_gcm::Nonce::from_slice(&msg[18..30]), aes_gcm::aead::Payload { msg: &msg[30..18 + len], aad: &msg[4..18] }).ok()?;
    // (what it says may come after a 4-byte return code)
    let (from, to) = (plain.iter().position(|&b| b == b'{')?, plain.iter().rposition(|&b| b == b'}')?);
    (from < to).then(|| plain[from..=to].to_vec())
}

/// The Tuya devices saying "here I am" on the home network within `wait`: (id, address, how it talks)
pub fn hear(port: u16, wait: Duration) -> Result<Vec<(String, String, String)>, String> {
    let s = UdpSocket::bind(("0.0.0.0", port)).map_err(|_| "Another program is using Tuya's port on this PC (another lights app?). Close it, then look again.".to_string())?;
    s.set_read_timeout(Some(Duration::from_millis(300))).map_err(|e| e.to_string())?;
    let end = Instant::now() + wait;
    let mut out: Vec<(String, String, String)> = Vec::new();
    let mut buf = [0u8; 4096];
    while Instant::now() < end {
        let Ok((n, from)) = s.recv_from(&mut buf) else { continue };
        if n < 28 { continue; }
        // (the newest devices, 3.5, say it in a wrapping of their own)
        let plain = if buf[..4] == [0, 0, 0x66, 0x99] { here_newer(&buf[..n]) } else if buf[..4] == [0, 0, 0x55, 0xAA] { ecb(&HERE_KEY, &buf[20..n - 8], false) } else { None };
        let Some(plain) = plain else { continue };
        let Ok(v) = serde_json::from_slice::<Value>(&plain) else { continue };
        let Some(id) = v["gwId"].as_str().filter(|x| !x.is_empty()) else { continue };
        let ip = v["ip"].as_str().map(String::from).unwrap_or_else(|| from.ip().to_string());
        let ver = v["version"].as_str().unwrap_or("").to_string();
        match out.iter_mut().find(|x| x.0 == id) { Some(x) => { x.1 = ip; x.2 = ver; } None => out.push((id.to_string(), ip, ver)) }
    }
    Ok(out)
}

/// A request to Tuya's developer site signed as it asks: the Access ID, the token (once there is one), the
/// time, and what's asked for, with the Access Secret
pub fn sign(id: &str, secret: &str, token: &str, t: &str, path: &str) -> String {
    const NOTHING: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    let text = format!("{id}{token}{t}GET\n{NOTHING}\n\n{path}");
    hmac_sha256(secret.as_bytes(), text.as_bytes()).iter().map(|b| format!("{b:02X}")).collect()
}

fn cloud_get(host: &str, id: &str, secret: &str, token: &str, path: &str) -> Result<Value, String> {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()).to_string();
    let c = reqwest::blocking::Client::builder().timeout(Duration::from_secs(8)).build().map_err(|e| e.to_string())?;
    let mut rq = c.get(format!("{host}{path}")).header("client_id", id).header("sign", sign(id, secret, token, &t, path)).header("t", &t).header("sign_method", "HMAC-SHA256");
    if !token.is_empty() { rq = rq.header("access_token", token); }
    let v: Value = rq.send().map_err(|_| "Tuya's site couldn't be reached.".to_string())?.json().map_err(|_| "Tuya's answer couldn't be read.".to_string())?;
    if v["success"] == true { Ok(v["result"].clone()) } else { Err(format!("{} ({})", v["msg"].as_str().unwrap_or("no"), v["code"])) }
}

/// Every device of the phone app linked to a developer project, with its key. Each of Tuya's data centres is
/// asked until one has them
pub fn cloud_devices(id: &str, secret: &str, hosts: &[&str]) -> Result<Vec<Found>, String> {
    let (id, secret) = (id.trim(), secret.trim());
    if id.is_empty() || secret.is_empty() { return Err("Paste your Access ID and Access Secret from Tuya's developer site first.".into()); }
    let (mut refused, mut taken) = (String::new(), false);
    for host in hosts {
        let token = match cloud_get(host, id, secret, "", "/v1.0/token?grant_type=1") {
            Ok(v) => v["access_token"].as_str().unwrap_or("").to_string(),
            Err(e) => { if refused.is_empty() { refused = e; } continue; }
        };
        if token.is_empty() { continue; }
        taken = true;
        let mut out = Vec::new();
        let mut next = String::new();
        for _ in 0..20 {
            // (what's asked for is signed in ABC order: the place to go on from comes before the size)
            let path = if next.is_empty() { "/v1.0/iot-01/associated-users/devices?size=50".to_string() } else { format!("/v1.0/iot-01/associated-users/devices?last_row_key={next}&size=50") };
            let page = match cloud_get(host, id, secret, &token, &path) { Ok(p) => p, Err(e) => { refused = e; break; } };
            for d in page["devices"].as_array().into_iter().flatten() {
                if let (Some(i), Some(k)) = (d["id"].as_str(), d["local_key"].as_str()) { out.push(Found { id: i.to_string(), name: d["name"].as_str().unwrap_or(i).to_string(), key: k.to_string(), category: d["category"].as_str().unwrap_or("").to_string() }); }
            }
            next = page["last_row_key"].as_str().unwrap_or("").to_string();
            if page["has_more"] != true || next.is_empty() { break; }
        }
        if !out.is_empty() { return Ok(out); }
    }
    if refused.contains("permission") { return Err(format!("Tuya said: {refused}. In your project on Tuya's site, open Service API and check that IoT Core is listed. If it isn't, add it.")); }
    if taken { return Err("Tuya took the Access ID, but no devices are linked to it. In your project on Tuya's site, open Devices, then link your Smart Life app (Link Tuya App Account).".into()); }
    Err(format!("Tuya didn't take that Access ID and Access Secret: {}. Copy them again from your project's Overview.", if refused.is_empty() { "no answer" } else { &refused }))
}

// ---------- signing in with the phone app ----------
/// The registration with Tuya this sign-in runs on: Home Assistant's own, as its public code has it (its Tuya
/// page signs in the same way). OmniPulse has none of its own yet: if Tuya gives it one, it goes here
const APP_ID: &str = "HA_3y9q4ak7g4ephrvke";
const APP_SCHEMA: &str = "haauthorize";
const SIGN_IN: &str = "https://apigw.iotbing.com";
/// (a QR code is good for about three minutes: a new one's fetched once it's this old)
const QR_LASTS: Duration = Duration::from_secs(150);

/// A sign-in the phone app has said yes to: where the account's devices are asked for, and its keys for
/// asking (never kept: signed out again as soon as the devices are read)
pub struct Session { endpoint: String, access: String, refresh: String, terminal: String }

fn web() -> Result<reqwest::blocking::Client, String> { reqwest::blocking::Client::builder().timeout(Duration::from_secs(10)).build().map_err(|e| e.to_string()) }

fn answer(rq: reqwest::blocking::RequestBuilder) -> Result<Value, String> {
    rq.send().map_err(|_| "Tuya couldn't be reached. Check your internet, then try again.".to_string())?.json().map_err(|_| "Tuya's answer couldn't be read.".to_string())
}

/// A sign-in started for a User Code (the phone app's own, under Me, the gear, Account and Security): the
/// code a QR code carries to the app
pub fn qr_start_at(host: &str, user_code: &str) -> Result<String, String> {
    let code = user_code.trim();
    if code.is_empty() { return Err("Type your User Code first. It's in the Smart Life app: Me, the gear, Account and Security.".into()); }
    let v = answer(web()?.post(format!("{host}/v1.0/m/life/home-assistant/qrcode/tokens?clientid={APP_ID}&usercode={}&schema={APP_SCHEMA}", urlencoding::encode(code))))?;
    match v["result"]["qrcode"].as_str().filter(|t| v["success"] == true && !t.is_empty()) {
        Some(t) => Ok(t.to_string()),
        None => Err(format!("Tuya didn't take that User Code ({}). Check it in the Smart Life app: capital and small letters matter.", v["msg"].as_str().unwrap_or("no reason given"))),
    }
}

/// What the QR code says, for the phone app to scan
pub fn qr_text(token: &str) -> String { format!("tuyaSmart--qrLogin?token={token}") }

/// The sign-in, once the QR code's been scanned and the app has said yes
pub fn qr_done_at(host: &str, user_code: &str, token: &str) -> Result<Session, String> {
    let v = answer(web()?.get(format!("{host}/v1.0/m/life/home-assistant/qrcode/tokens/{}?clientid={APP_ID}&usercode={}", urlencoding::encode(token), urlencoding::encode(user_code.trim()))))?;
    let r = &v["result"];
    let s = |k: &str| r[k].as_str().unwrap_or("").to_string();
    let (mut endpoint, access) = (s("endpoint"), s("access_token"));
    if v["success"] != true || endpoint.is_empty() || access.is_empty() {
        return Err("Not signed in yet. Scan the code with the Smart Life app, tap Confirm on your phone, then click I've Scanned It again.".into());
    }
    if !endpoint.starts_with("http") { endpoint = format!("https://{endpoint}"); }
    Ok(Session { endpoint, access, refresh: s("refresh_token"), terminal: s("terminal_id") })
}

fn request_id() -> String {
    let mut b: [u8; 16] = rand::random();
    b[6] = b[6] & 0x0f | 0x40;
    b[8] = b[8] & 0x3f | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[..8], &h[8..12], &h[12..16], &h[16..20], &h[20..])
}

fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }

/// A request's two keys: one from its own id and the sign-in's, to sign it with; one from that, to lock
/// what it carries
fn request_keys(rid: &str, refresh: &str) -> (String, String) {
    let hash = format!("{:x}", md5::compute(format!("{rid}{refresh}")));
    let secret = hex(&hmac_sha256(rid.as_bytes(), hash.as_bytes()))[..16].to_string();
    (hash, secret)
}

fn request_sign(hash: &str, app: &str, rid: &str, t: &str, token: &str, query: &str, body: &str) -> String {
    hex(&hmac_sha256(hash.as_bytes(), format!("X-appKey={app}||X-requestId={rid}||X-time={t}||X-token={token}{query}{body}").as_bytes()))
}

/// What a request carries, locked (AES-GCM) as Tuya's sign-in wants it: a 12-letter start, then the rest
fn seal(plain: &str, secret: &str) -> Option<String> {
    use aes_gcm::aead::Aead;
    use base64::Engine as _;
    const LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTWXYZabcdefhijkmnprstwxyz2345678";
    let nonce: [u8; 12] = std::array::from_fn(|_| LETTERS[rand::random::<usize>() % LETTERS.len()]);
    let c = aes_gcm::Aes128Gcm::new_from_slice(secret.as_bytes()).ok()?;
    let locked = c.encrypt(aes_gcm::Nonce::from_slice(&nonce), plain.as_bytes()).ok()?;
    let b64 = base64::engine::general_purpose::STANDARD;
    Some(format!("{}{}", b64.encode(nonce), b64.encode(locked)))
}

fn unseal(data: &str, secret: &str) -> Option<String> {
    use aes_gcm::aead::Aead;
    use base64::Engine as _;
    let raw = base64::engine::general_purpose::STANDARD.decode(data).ok()?;
    if raw.len() < 28 { return None; }
    let c = aes_gcm::Aes128Gcm::new_from_slice(secret.as_bytes()).ok()?;
    String::from_utf8(c.decrypt(aes_gcm::Nonce::from_slice(&raw[..12]), &raw[12..]).ok()?).ok()
}

/// Something asked of the account a sign-in is for: signed, and what's sent and what comes back locked
fn ask(s: &Session, post: bool, path: &str, carries: Option<Value>) -> Result<Value, String> {
    let rid = request_id();
    let (hash, secret) = request_keys(&rid, &s.refresh);
    let locked = match &carries { Some(c) => seal(&c.to_string(), &secret).ok_or("That couldn't be locked for sending.")?, None => String::new() };
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis()).to_string();
    let mut url = format!("{}{path}", s.endpoint);
    if !post && !locked.is_empty() { url = format!("{url}?encdata={}", urlencoding::encode(&locked)); }
    let c = web()?;
    let mut rq = if post { c.post(url) } else { c.get(url) };
    rq = rq.header("X-appKey", APP_ID).header("X-requestId", &rid).header("X-sid", "").header("X-time", &t).header("X-token", &s.access)
        .header("X-sign", request_sign(&hash, APP_ID, &rid, &t, &s.access, if post { "" } else { &locked }, if post { &locked } else { "" }));
    if post && !locked.is_empty() { rq = rq.json(&json!({ "encdata": locked })); }
    let v = answer(rq)?;
    if v["success"] != true { return Err(format!("Tuya said no: {} ({})", v["msg"].as_str().unwrap_or("no reason given"), v["code"])); }
    let Some(r) = v["result"].as_str() else { return Ok(v["result"].clone()) };
    let plain = unseal(r, &secret).ok_or("Tuya's answer couldn't be read.")?;
    Ok(serde_json::from_str(&plain).unwrap_or(Value::String(plain)))
}

/// Every device of the account's homes, with its key
pub fn shared_devices(s: &Session) -> Result<Vec<Found>, String> {
    let homes = ask(s, false, "/v1.0/m/life/users/homes", None)?;
    let mut out: Vec<Found> = Vec::new();
    for h in homes.as_array().into_iter().flatten() {
        let home = match &h["ownerId"] { Value::String(x) => x.clone(), Value::Number(n) => n.to_string(), _ => continue };
        let list = ask(s, false, "/v1.0/m/life/ha/home/devices", Some(json!({ "homeId": home })))?;
        for d in list.as_array().into_iter().flatten() {
            let (Some(id), Some(key)) = (d["id"].as_str(), d["local_key"].as_str().filter(|k| !k.is_empty())) else { continue };
            if out.iter().any(|x| x.id == id) { continue; }
            out.push(Found { id: id.to_string(), name: d["name"].as_str().unwrap_or(id).to_string(), key: key.to_string(), category: d["category"].as_str().unwrap_or("").to_string() });
        }
    }
    Ok(out)
}

/// The sign-in ended: its keys are no good to anyone after this
pub fn sign_out(s: &Session) {
    if let Err(e) = ask(s, true, "/v1.0/m/token/terminal/expire", Some(json!({ "accessToken": s.access, "terminalId": s.terminal }))) { crate::diag::note(&format!("[lights] the Smart Life sign-in couldn't be ended: {e}")); }
}

/// (the sign-in under way: its User Code, the QR code's own code, when that was fetched)
static PENDING: Mutex<Option<(String, String, Instant)>> = Mutex::new(None);

/// (Tuya's own; a made-up one on this PC, for a test, by OMNIPULSE_TUYA_SIGNIN)
fn sign_in_host() -> String { std::env::var("OMNIPULSE_TUYA_SIGNIN").ok().filter(|h| h.starts_with("http://127.0.0.1:")).unwrap_or_else(|| SIGN_IN.to_string()) }

/// A sign-in started for a User Code: its QR code is `qr_waiting`'s from now
pub fn qr_start(user_code: &str) -> Result<(), String> {
    let token = qr_start_at(&sign_in_host(), user_code)?;
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((user_code.trim().to_string(), token, Instant::now()));
    Ok(())
}

/// What the QR code of the sign-in under way says (None: there's none)
pub fn qr_waiting() -> Option<String> { PENDING.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|p| qr_text(&p.1)) }

pub fn qr_cancel() { *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = None; }

/// The sign-in under way finished, once its QR code's been scanned: the account's devices with their keys,
/// and the sign-in ended again. Not scanned yet: said, and the code stays up (a new one, if it's run out)
pub fn qr_finish() -> Result<Vec<Found>, String> {
    let Some((code, token, since)) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return Err("Click Show My QR Code first.".into()) };
    let host = sign_in_host();
    let s = match qr_done_at(&host, &code, &token) {
        Ok(s) => s,
        Err(e) => {
            if since.elapsed() < QR_LASTS { return Err(e); }
            return match qr_start(&code) { Ok(()) => Err("That QR code ran out. Here's a new one: scan it, tap Confirm on your phone, then click I've Scanned It.".into()), Err(e) => Err(e) };
        }
    };
    let found = shared_devices(&s);
    sign_out(&s);
    qr_cancel();
    found
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::Arc;

    #[test]
    fn the_sums_are_the_known_ones() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let h: String = hmac_sha256(b"Jefe", b"what do ya want for nothing?").iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(h, "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        // (worked out apart from this code)
        assert_eq!(sign("abc123", "s3cr3t", "", "1700000000000", "/v1.0/token?grant_type=1"), "FE0035154634C25E59D44C315441C3FB3987DE2EAC9B22D33D9B4616AF4C9FFC");
        assert_eq!(sign("abc123", "s3cr3t", "tok", "1700000000000", "/v1.0/iot-01/associated-users/devices?size=50"), "5D628D11DA9E2BB185F4EAD338ACEF263C9AA589EF0EBD1750281BE069E54F0D");
        // locked and unlocked again; the wrong key opens nothing
        let locked = ecb(b"0123456789abcdef", b"{\"dps\":{\"20\":true}}", true).unwrap();
        assert_eq!(locked.len(), 32);
        assert_eq!(ecb(b"0123456789abcdef", &locked, false).unwrap(), b"{\"dps\":{\"20\":true}}");
        assert!(open(b"fedcba9876543210", &locked).is_none());
    }

    #[test]
    fn colours_and_settings_are_as_each_kind_of_bulb_takes_them() {
        assert_eq!(colour_dps("b", (255, 0, 0), 100), json!({ "20": true, "21": "colour", "24": "000003e803e8" }));
        assert_eq!(colour_dps("b", (0, 0, 255), 1), json!({ "20": true, "21": "colour", "24": "00f003e8000a" }));
        assert_eq!(colour_dps("a", (255, 0, 0), 100), json!({ "1": true, "2": "colour", "5": "ff00000000ffff" }));
        assert_eq!(colour_dps("a", (0, 255, 0), 50), json!({ "1": true, "2": "colour", "5": "0080000078ff80" }));
        assert_eq!((power_dps("b", false), power_dps("a", true)), (json!({ "20": false }), json!({ "1": true })));
        // which kind a device is, from how it says it is
        assert_eq!(layout_of(&json!({ "20": true, "21": "white", "22": 1000, "23": 500, "24": "000003e803e8" })), "b");
        assert_eq!(layout_of(&json!({ "1": true, "2": "colour", "3": 255, "5": "ff00000000ffff" })), "a");
        assert_eq!(layout_of(&json!({ "1": true, "9": 0, "18": 120 })), "");
        // put back: off stays off; white, colour and a scene each with their own settings
        assert_eq!(back_dps("b", &json!({ "20": false, "21": "white", "22": 500 })), json!({ "20": false }));
        assert_eq!(back_dps("b", &json!({ "20": true, "21": "white", "22": 500, "23": 200, "24": "00f003e803e8" })), json!({ "20": true, "21": "white", "22": 500, "23": 200 }));
        assert_eq!(back_dps("b", &json!({ "20": true, "21": "scene", "22": 500, "25": "abc" })), json!({ "20": true, "21": "scene", "25": "abc" }));
        assert_eq!(back_dps("a", &json!({ "1": true, "2": "colour", "3": 200, "5": "ff00000000ffff" })), json!({ "1": true, "2": "colour", "5": "ff00000000ffff" }));
    }

    /// A made-up Tuya bulb on this PC, with a key: says how it is when asked, takes changes, keeps what it
    /// was told (each change's settings, as JSON). `picky` ones only answer when asked setting by setting
    pub(crate) fn bulb(key: &'static str, first: Value, picky: bool) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let seen2 = seen.clone();
        let state = Arc::new(Mutex::new(first));
        std::thread::spawn(move || for s in listener.incoming() {
            let Ok(mut s) = s else { continue };
            let (seen, state) = (seen2.clone(), state.clone());
            std::thread::spawn(move || while let Ok((cmd, data)) = read_frame(&mut s) {
                let said = open(key.as_bytes(), &data).unwrap_or(Value::Null);
                let answer = |cmd: u32, body: &[u8]| { let mut p = vec![0u8; 4]; p.extend(body); frame(0, cmd, &p) };
                let now = |state: &Arc<Mutex<Value>>| ecb(key.as_bytes(), json!({ "devId": "x", "dps": *state.lock().unwrap() }).to_string().as_bytes(), true).unwrap();
                match cmd {
                    QUERY if picky => { let _ = s.write_all(&answer(QUERY, b"json obj data unvalid")); }
                    QUERY => { let _ = s.write_all(&answer(QUERY, &now(&state))); }
                    CONTROL_NEW => { let _ = s.write_all(&answer(CONTROL_NEW, b"")); let _ = s.write_all(&answer(STATUS, &now(&state))); }
                    CONTROL => {
                        seen.lock().unwrap().push(said["dps"].to_string());
                        if let (Some(st), Some(new)) = (state.lock().unwrap().as_object_mut(), said["dps"].as_object()) { for (k, v) in new { st.insert(k.clone(), v.clone()); } }
                        let _ = s.write_all(&answer(CONTROL, b""));
                    }
                    _ => {}
                }
            });
        });
        (addr, seen)
    }

    #[test]
    fn a_bulb_says_how_it_is_and_takes_changes() {
        let (addr, seen) = bulb("0123456789abcdef", json!({ "20": true, "21": "white", "22": 400, "23": 0 }), false);
        let l = Light { id: "dev1".into(), name: "Lamp".into(), key: "0123456789abcdef".into(), addr: addr.clone(), ver: "3.3".into(), layout: "b".into() };
        assert_eq!(status(&l), Some(json!({ "20": true, "21": "white", "22": 400, "23": 0 })));
        set(&l, colour_dps("b", (255, 0, 0), 100)).unwrap();
        set(&l, power_dps("b", false)).unwrap();
        assert_eq!(*seen.lock().unwrap(), ["{\"20\":true,\"21\":\"colour\",\"24\":\"000003e803e8\"}", "{\"20\":false}"]);
        assert_eq!(status(&l).unwrap()["24"], "000003e803e8");
        // the wrong key: it says nothing that can be read
        assert_eq!(status(&Light { key: "fedcba9876543210".into(), id: "dev1x".into(), ..l.clone() }), None);
        // one that only answers setting by setting
        let (addr, _) = bulb("0123456789abcdef", json!({ "1": true, "2": "colour", "5": "ff00000000ffff" }), true);
        assert_eq!(status(&Light { id: "dev2".into(), addr, ..l }).unwrap().get("2"), Some(&json!("colour")));
    }

    /// A device's "here I am", as it's sent on the home network
    pub(crate) fn here(id: &str, ip: &str, ver: &str) -> Vec<u8> {
        let mut p = vec![0u8; 4];
        p.extend(ecb(&HERE_KEY, json!({ "ip": ip, "gwId": id, "active": 2, "encrypt": true, "productKey": "k", "version": ver }).to_string().as_bytes(), true).unwrap());
        frame(0, 19, &p)
    }

    #[test]
    fn devices_are_heard_saying_where_they_are() {
        let port = { let s = UdpSocket::bind("127.0.0.1:0").unwrap(); s.local_addr().unwrap().port() };
        let t = std::thread::spawn(move || hear(port, Duration::from_millis(900)).unwrap());
        std::thread::sleep(Duration::from_millis(250));
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        for (id, ip, ver) in [("dev1", "10.0.0.5", "3.3"), ("dev2", "10.0.0.6", "3.4"), ("dev1", "10.0.0.7", "3.3")] { s.send_to(&here(id, ip, ver), ("127.0.0.1", port)).unwrap(); }
        s.send_to(b"something else, long enough to be looked at", ("127.0.0.1", port)).unwrap();
        // (one of the newest, in its own wrapping, with a return code before what it says)
        let newest = {
            use aes_gcm::aead::Aead;
            let mut said = vec![0u8; 4];
            said.extend(json!({ "ip": "10.0.0.8", "gwId": "dev3", "version": "3.5" }).to_string().bytes());
            let mut head = vec![0, 0, 0x66, 0x99, 0, 0, 0, 0, 0, 1, 0, 0, 0, 19];
            head.extend(((12 + said.len() + 16) as u32).to_be_bytes());
            let c = aes_gcm::Aes128Gcm::new_from_slice(&HERE_KEY).unwrap();
            let locked = c.encrypt(aes_gcm::Nonce::from_slice(b"abcdefghijkl"), aes_gcm::aead::Payload { msg: &said, aad: &head[4..] }).unwrap();
            [head, b"abcdefghijkl".to_vec(), locked, vec![0, 0, 0x99, 0x66]].concat()
        };
        s.send_to(&newest, ("127.0.0.1", port)).unwrap();
        let h = |id: &str, ip: &str, ver: &str| (id.to_string(), ip.to_string(), ver.to_string());
        assert_eq!(t.join().unwrap(), vec![h("dev1", "10.0.0.7", "3.3"), h("dev2", "10.0.0.6", "3.4"), h("dev3", "10.0.0.8", "3.5")]);
    }

    /// A made-up Tuya sign-in on this PC: gives a QR code for the User Code "Code1", is signed in to once
    /// `scanned` is set, lists two homes' devices, and keeps what it was asked. Every request after the
    /// sign-in must be signed and locked as Tuya's are
    pub(crate) fn sign_in_fake(scanned: Arc<std::sync::atomic::AtomicBool>) -> (String, Arc<Mutex<Vec<String>>>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let host = format!("http://127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
        let (seen2, host2) = (Arc::new(Mutex::new(Vec::<String>::new())), host.clone());
        let seen3 = seen2.clone();
        std::thread::spawn(move || for mut rq in server.incoming_requests() {
            let (method, url) = (rq.method().to_string(), rq.url().to_string());
            let mut body = String::new();
            let _ = rq.as_reader().read_to_string(&mut body);
            let head = |k: &str| rq.headers().iter().find(|h| h.field.to_string().eq_ignore_ascii_case(k)).map(|h| h.value.to_string()).unwrap_or_default();
            let (path, query) = url.split_once('?').unwrap_or((&url, ""));
            seen2.lock().unwrap().push(format!("{method} {path}"));
            let out = if path == "/v1.0/m/life/home-assistant/qrcode/tokens" {
                if method == "POST" && query == format!("clientid={APP_ID}&usercode=Code1&schema={APP_SCHEMA}") { json!({ "success": true, "result": { "qrcode": "qr123" } }) } else { json!({ "success": false, "code": 60502, "msg": "user code wrong" }) }
            } else if path == "/v1.0/m/life/home-assistant/qrcode/tokens/qr123" {
                if scanned.load(Ordering::SeqCst) { json!({ "success": true, "t": 1, "result": { "uid": "u", "expire_time": 7200, "access_token": "acc", "refresh_token": "ref", "terminal_id": "term", "endpoint": host2, "username": "you" } }) } else { json!({ "success": false, "code": 60504, "msg": "not scanned" }) }
            } else {
                // (signed with the sign-in's keys, and what it carries unlocked with them)
                let rid = head("X-requestId");
                let (hash, secret) = request_keys(&rid, "ref");
                let carried = if method == "POST" { serde_json::from_str::<Value>(&body).ok().and_then(|b| b["encdata"].as_str().map(String::from)).unwrap_or_default() } else { query.strip_prefix("encdata=").map(|q| urlencoding::decode(q).unwrap().into_owned()).unwrap_or_default() };
                let signed = head("X-sign") == request_sign(&hash, APP_ID, &rid, &head("X-time"), "acc", if method == "POST" { "" } else { &carried }, if method == "POST" { &carried } else { "" }) && head("X-token") == "acc";
                let said: Value = if carried.is_empty() { Value::Null } else { unseal(&carried, &secret).and_then(|p| serde_json::from_str(&p).ok()).unwrap_or(json!("unreadable")) };
                let result = match path {
                    "/v1.0/m/life/users/homes" => json!([{ "ownerId": 11, "name": "Home" }, { "ownerId": "12", "name": "Studio" }]),
                    "/v1.0/m/life/ha/home/devices" if said["homeId"] == "11" => json!([{ "id": "dev1", "name": "Lamp", "local_key": "0123456789abcdef", "category": "dj" }, { "id": "plug1", "name": "Heater", "local_key": "aaaaaaaaaaaaaaaa", "category": "cz" }]),
                    "/v1.0/m/life/ha/home/devices" if said["homeId"] == "12" => json!([{ "id": "dev2", "name": "Strip", "local_key": "fedcba9876543210", "category": "dd" }, { "id": "sub1", "name": "No Key", "local_key": "" }]),
                    "/v1.0/m/token/terminal/expire" if said == json!({ "accessToken": "acc", "terminalId": "term" }) => { seen2.lock().unwrap().push("signed out".into()); json!(true) }
                    _ => Value::Null,
                };
                if !signed { json!({ "success": false, "code": 1004, "msg": "sign invalid" }) } else if result.is_null() { json!({ "success": false, "code": 1100, "msg": "not found" }) } else { json!({ "success": true, "result": seal(&result.to_string(), &secret).unwrap() }) }
            };
            let _ = rq.respond(tiny_http::Response::from_string(out.to_string()));
        });
        (host, seen3)
    }

    #[test]
    fn the_phone_apps_sign_in_gives_the_devices_and_is_ended() {
        // (a request's keys and signature: worked out apart from this code, with Tuya's own published way)
        let rid = "11111111-2222-4333-8444-555555555555";
        assert_eq!(request_keys(rid, "refresh123"), ("f66784359f63c5a3d199bc89f54d1a67".to_string(), "6658139af6a7635f".to_string()));
        assert_eq!(request_sign("f66784359f63c5a3d199bc89f54d1a67", "HA_x", rid, "1700000000000", "acc", "QUERYENC", ""), "fae95ca222027351086696d1b2304ace017c15119863b1be79f1b191f7fc418b");
        assert_eq!(request_sign("f66784359f63c5a3d199bc89f54d1a67", "HA_x", rid, "1700000000000", "acc", "", ""), "5b6dd24fe34cd8f2e656c35df18dbc6d58c678dc8a04962220cc4fe7e4b79a75");
        let id = request_id();
        assert!(id.len() == 36 && id.as_bytes()[14] == b'4' && id != request_id());
        // locked and unlocked again; not with another key
        let locked = seal("{\"homeId\":\"11\"}", "6658139af6a7635f").unwrap();
        assert_eq!(unseal(&locked, "6658139af6a7635f").as_deref(), Some("{\"homeId\":\"11\"}"));
        assert_eq!(unseal(&locked, "0000000000000000"), None);

        let scanned = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (host, seen) = sign_in_fake(scanned.clone());
        assert!(qr_start_at(&host, " ").unwrap_err().contains("Type your User Code"));
        assert!(qr_start_at(&host, "Wrong").unwrap_err().contains("user code wrong"));
        let token = qr_start_at(&host, " Code1 ").unwrap();
        assert_eq!(qr_text(&token), "tuyaSmart--qrLogin?token=qr123");
        assert!(qr_done_at(&host, "Code1", &token).err().unwrap().contains("Not signed in yet"));
        scanned.store(true, Ordering::SeqCst);
        let s = qr_done_at(&host, "Code1", &token).ok().unwrap();
        let found = shared_devices(&s).unwrap();
        assert_eq!(found.iter().map(|f| format!("{} {} {} {}", f.id, f.name, f.key, f.category)).collect::<Vec<_>>(), ["dev1 Lamp 0123456789abcdef dj", "plug1 Heater aaaaaaaaaaaaaaaa cz", "dev2 Strip fedcba9876543210 dd"]);
        sign_out(&s);
        assert_eq!(seen.lock().unwrap().last().map(String::as_str), Some("signed out"));
        // (with keys that aren't the sign-in's: refused)
        assert!(shared_devices(&Session { endpoint: host, access: "acc".into(), refresh: "other".into(), terminal: "term".into() }).unwrap_err().contains("sign invalid"));
    }

    /// Run by hand (`cargo test -p omnipulse-core --lib here_on_this_network -- --ignored --nocapture`): the
    /// Tuya devices on this PC's own network, heard for ten seconds. Nothing is sent to them
    #[test]
    #[ignore]
    fn here_on_this_network() {
        let found = hear(HERE_PORT, Duration::from_secs(10)).unwrap();
        println!("heard {} device(s): {:?}", found.len(), found.iter().map(|x| format!("id of {} letters, at x.{}, talks {}", x.0.len(), x.1.rsplit('.').next().unwrap_or(""), x.2)).collect::<Vec<_>>());
    }

    #[test]
    fn the_developer_sites_answers_are_read() {
        // (no Access ID: nothing's asked)
        assert!(cloud_devices(" ", "x", HOSTS).unwrap_err().contains("Access ID"));
        // a made-up data centre: the first knows the ID but has no devices, the second has them, on two pages
        let serve = |devices: Vec<Value>| {
            let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
            let host = format!("http://127.0.0.1:{}", server.server_addr().to_ip().unwrap().port());
            std::thread::spawn(move || for rq in server.incoming_requests() {
                let url = rq.url().to_string();
                let head = |k: &str| rq.headers().iter().find(|h| h.field.to_string().eq_ignore_ascii_case(k)).map(|h| h.value.to_string()).unwrap_or_default();
                let signed = head("sign") == sign(&head("client_id"), "s3cr3t", &head("access_token"), &head("t"), &url) && head("sign_method") == "HMAC-SHA256";
                let out = if !signed { json!({ "success": false, "code": 1004, "msg": "sign invalid" }) }
                    else if url.starts_with("/v1.0/token") { json!({ "success": true, "result": { "access_token": "tok" } }) }
                    else if url.contains("last_row_key=more") { json!({ "success": true, "result": { "devices": devices.iter().skip(1).collect::<Vec<_>>(), "has_more": false } }) }
                    else { json!({ "success": true, "result": { "devices": devices.iter().take(1).collect::<Vec<_>>(), "has_more": devices.len() > 1, "last_row_key": "more" } }) };
                let _ = rq.respond(tiny_http::Response::from_string(out.to_string()));
            });
            host
        };
        let (empty, full) = (serve(Vec::new()), serve(vec![json!({ "id": "dev1", "name": "Lamp", "local_key": "0123456789abcdef", "category": "dj" }), json!({ "id": "dev2", "name": "Strip", "local_key": "fedcba9876543210" })]));
        let got = cloud_devices("abc123", "s3cr3t", &[&empty, &full]).unwrap();
        let found = |id: &str, name: &str, key: &str, category: &str| Found { id: id.into(), name: name.into(), key: key.into(), category: category.into() };
        assert_eq!(got, vec![found("dev1", "Lamp", "0123456789abcdef", "dj"), found("dev2", "Strip", "fedcba9876543210", "")]);
        assert!(cloud_devices("abc123", "s3cr3t", &[&empty]).unwrap_err().contains("no devices are linked"));
        assert!(cloud_devices("abc123", "wrong", &[&empty, &full]).unwrap_err().contains("didn't take that Access ID"));
    }
}
