// Plugins, run here (as the web app's js/plugins.js runs them in a sandboxed frame): each one in its
// own QuickJS engine on its own thread, with nothing it can reach but what the app gives it: fetch (to
// the sites its manifest lists, checked in core::plugins::http), and, if its manifest asks for them,
// sockets (live connections, to the same sites) and the app (chat's requests, alerts, what's playing).
// It gets a memory limit, and each turn of its script a time limit: one that runs on past it is
// stopped mid-way. Between turns its thread sleeps until something comes for it (a call, an answer, a
// socket's message, a timer): an idle plugin costs nothing.
//
// The API, as the web app's: OmniPulse.register({ search, resolve, library? }), OmniPulse.fetch(url,
// { method, headers, body }) -> { ok, status, headers, text(), json() }, OmniPulse.settings,
// OmniPulse.onSettings(fn), OmniPulse.log(...); and setTimeout/setInterval (and their clears). With
// "sockets": OmniPulse.socket(url) -> { send(text), close(), onopen, onmessage(text), onclose(why) }.
// With "app": OmniPulse.app.request(user, query, platform), .wrongSong(user, isMod), .nowPlaying(),
// .alert({ type, user, amount, message }), .openUrl(url), .say(text), .saveSettings(values), each a
// promise of the app's answer; and register({ start() }) runs once it's up.
// With "server": OmniPulse.serve(port, seconds) -> { address } answers requests from your network (this
// PC's address on it, the port given) till the time's up or OmniPulse.stopServing(); each one goes to
// OmniPulse.onRequest({ method, path, query, body, from }) -> { status, body, type }. With "signins":
// OmniPulse.signIns() -> { files, spotifyLikes } (your sign-ins, to carry them to another device of yours).
// Any plugin: OmniPulse.seal(text, code, salt) (sealed with a code, core::seal) and
// OmniPulse.randomText(length, characters).

use omnipulse_core as core;
use rquickjs::{Context, Function, Runtime};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MEMORY: usize = 64 * 1024 * 1024;
const CALL_SECS: u64 = 25;

/// The plugins' tracks seen (by key: the plugin and the track as it gave it), so one can be resolved again
/// by its key alone (measuring for Seamless Mix); the last few thousand
static SEEN: Mutex<Option<std::collections::VecDeque<(String, String, String)>>> = Mutex::new(None);
const SEEN_MAX: usize = 4000;

pub fn remember(key: &str, plugin: &str, x: &str) {
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let q = g.get_or_insert_with(std::collections::VecDeque::new);
    if let Some(i) = q.iter().position(|(k, _, _)| k == key) { q.remove(i); }
    q.push_back((key.to_string(), plugin.to_string(), x.to_string()));
    while q.len() > SEEN_MAX { q.pop_front(); }
}

fn seen(key: &str) -> Option<(String, String)> {
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).as_ref().and_then(|q| q.iter().rev().find(|(k, _, _)| k == key).map(|(_, p, x)| (p.clone(), x.clone())))
}

/// A plugin track's stream: its address and format, as its plugin resolves it (an addon's from anywhere
/// https; a plugin's from its own sites only)
pub async fn stream_url(plugin: &str, x: &str) -> Result<(String, String), String> {
    let p = get(plugin).ok_or("its plugin isn't running (Settings > Plugins)")?;
    let r = p.call("resolve", vec![serde_json::from_str(x).unwrap_or_default()]).await?;
    let url = r["url"].as_str().unwrap_or("").to_string();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err(format!("{} didn't give a playable address", p.name));
    }
    if !(p.addon && url.starts_with("https://")) && !core::plugins::host_allowed(&p.hosts, &url) {
        return Err(format!("{} may only play from {}", p.name, p.hosts.join(", ")));
    }
    let known = |e: &str| ["mp3", "flac", "m4a", "ogg", "wav", "aac", "opus"].contains(&e);
    let said = r["ext"].as_str().unwrap_or("").trim_start_matches('.').to_lowercase();
    let ext = url.split(['?', '#']).next().unwrap_or("").rsplit('.').next().unwrap_or("mp3").to_lowercase();
    let ext = if known(&said) { said } else if known(&ext) { ext } else { "mp3".to_string() };
    Ok((url, ext))
}

/// The same, by a track's key alone (one seen since the app started)
pub async fn stream_url_by_key(key: &str) -> Result<String, String> {
    let (plugin, x) = seen(key).ok_or("that plugin track isn't known any more")?;
    stream_url(&plugin, &x).await.map(|(url, _)| url)
}

/// A running plugin
pub struct Plugin {
    pub id: String,
    pub name: String,
    pub hosts: Vec<String>,
    /// an addon (core::plugins::Manifest::addon): what it plays may come from any https site
    pub addon: bool,
    /// what it registered (search, resolve, library...)
    pub methods: Vec<String>,
    jobs: std::sync::mpsc::Sender<Msg>,
}

struct Job {
    method: String,
    /// the arguments, as a JSON array
    args: String,
    reply: tokio::sync::oneshot::Sender<Result<Value, String>>,
}

/// What wakes a plugin's thread
enum Msg {
    Call(Job),
    /// a fetch's answer (its number, the answer)
    Fetched(u32, String),
    /// a socket's: (its number, "open" | "message" | "close", its text)
    Socket(u32, &'static str, String),
    /// the app's answer to an app call (its number, the answer)
    App(u32, String),
    /// a request to its server: (its number, the request as JSON)
    Request(u32, String),
    /// stopped: its thread ends and its sockets close, though they still hold its inbox's senders
    Stop,
}

/// The app's side of OmniPulse.app: (the plugin, what's asked as JSON, where its answer goes)
pub type AppHandler = Arc<dyn Fn(&str, Value, Box<dyn FnOnce(Value) + Send>) + Send + Sync>;
static APP: Mutex<Option<AppHandler>> = Mutex::new(None);

/// What answers plugins' OmniPulse.app calls (set by the app at its start)
pub fn set_app_handler(h: AppHandler) {
    *APP.lock().unwrap() = Some(h);
}

static RUNNING: Mutex<Option<HashMap<String, Arc<Plugin>>>> = Mutex::new(None);
/// The plugin giving YouTube Music, while it runs
static YT_PLUGIN: Mutex<Option<String>> = Mutex::new(None);
/// The plugin giving Spotify playback, while it runs
static SP_PLUGIN: Mutex<Option<String>> = Mutex::new(None);

/// The running plugins that can search and play (the platforms they add)
pub fn players() -> Vec<Arc<Plugin>> {
    let r = RUNNING.lock().unwrap();
    let mut v: Vec<Arc<Plugin>> = r.as_ref().map(|m| m.values().filter(|p| p.can("search") && p.can("resolve")).cloned().collect()).unwrap_or_default();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// A call to the Spotify plugin, if it's running
pub async fn spotify_call(method: &str, args: Vec<Value>) -> Result<Value, String> {
    let id = SP_PLUGIN.lock().unwrap().clone().ok_or(core::spotify_engine::MISSING)?;
    let p = get(&id).ok_or(core::spotify_engine::MISSING)?;
    p.call(method, args).await
}

pub fn get(id: &str) -> Option<Arc<Plugin>> {
    RUNNING.lock().unwrap().as_ref().and_then(|m| m.get(id).cloned())
}

pub fn stop(id: &str) {
    // (told to stop, not only forgotten: its sockets and timers hold senders to its inbox, so dropping ours
    // alone left it running, a second chatbot reading and answering chat beside the new one)
    let gone = RUNNING.lock().unwrap().as_mut().and_then(|m| m.remove(id));
    if let Some(p) = gone { let _ = p.jobs.send(Msg::Stop); }
    let mut yt = YT_PLUGIN.lock().unwrap();
    if yt.as_deref() == Some(id) { *yt = None; core::youtube::set_backend(None); }
    let mut sp = SP_PLUGIN.lock().unwrap();
    if sp.as_deref() == Some(id) {
        *sp = None;
        core::spotify_engine::set_backend(None, Value::Null);
        // (its speaker gone with it: anything Spotify was playing here stops, your own queue back)
        if crate::spconnect::active() { crate::connect_event_post(json!({ "event": "connect", "state": "stopped" })); }
    }
}

impl Plugin {
    pub fn can(&self, method: &str) -> bool {
        self.methods.iter().any(|m| m == method)
    }

    /// Calls one of its methods; the answer as JSON
    pub async fn call(&self, method: &str, args: Vec<Value>) -> Result<Value, String> {
        let (reply, got) = tokio::sync::oneshot::channel();
        self.jobs.send(Msg::Call(Job { method: method.to_string(), args: Value::Array(args).to_string(), reply })).map_err(|_| format!("{} has stopped.", self.name))?;
        got.await.map_err(|_| format!("{} has stopped.", self.name))?
    }
}

// What the plugin's script sees: the OmniPulse object, its timers, and how calls and events reach it
const BOOT: &str = r#"
"use strict";
var __impl = null, __settingsFns = [], __waiting = {}, __timers = {}, __timerN = 0, __socks = {};
// an answer from the app (a fetch's, an app call's): its promise settles
var __host_done = (id, r) => { const w = __waiting[id]; if (!w) return; delete __waiting[id]; w(JSON.parse(r)); };
var __ask = (id) => new Promise((done) => { __waiting[id] = done; });
// timers: kept here; the app asks when the next is due, and runs those that are
var setTimeout = (fn, ms) => { const id = ++__timerN; __timers[id] = { at: Date.now() + Math.max(0, Number(ms) || 0), fn, every: 0 }; return id; };
var setInterval = (fn, ms) => { const id = ++__timerN; const every = Math.max(10, Number(ms) || 0); __timers[id] = { at: Date.now() + every, fn, every }; return id; };
var clearTimeout = (id) => { delete __timers[id]; };
var clearInterval = clearTimeout;
var __next_timer = () => { let n = -1; for (const k in __timers) { const d = Math.max(0, __timers[k].at - Date.now()); if (n < 0 || d < n) n = d; } return n; };
var __run_timers = () => {
  const now = Date.now();
  for (const k of Object.keys(__timers)) {
    const t = __timers[k];
    if (!t || t.at > now) continue;
    if (t.every) t.at = now + t.every; else delete __timers[k];
    try { t.fn(); } catch (e) { __host_log("timer: " + ((e && e.message) || e)); }
  }
};
// a socket's events, from the app
var __sock_event = (id, kind, data) => {
  const s = __socks[id]; if (!s) { __host_log("socket " + id + " " + kind + ": nothing listening for it"); return; }
  if (kind === "close") delete __socks[id];
  const f = kind === "open" ? s.onopen : kind === "message" ? s.onmessage : s.onclose;
  if (typeof f === "function") { try { f(data); } catch (e) { __host_log("socket: " + ((e && e.message) || e)); } }
};
// a request to its server, from the app: the script's onRequest answers it
var __serve_event = (n, req) => {
  Promise.resolve()
    .then(() => { const f = OmniPulse.onRequest; if (typeof f !== "function") return { status: 404, body: "{}" }; return f(JSON.parse(req)); })
    .then((r) => { r = r || {}; const b = r.body == null ? "" : typeof r.body === "string" ? r.body : JSON.stringify(r.body); __host_respond(n, Number(r.status) || 200, b, String(r.type || "application/json")); },
      (e) => __host_respond(n, 500, JSON.stringify({ error: String((e && e.message) || e) }), "application/json"));
};
var OmniPulse = {
  settings: {},
  onRequest: null,
  serve(port, seconds) { const r = JSON.parse(__host_serve(Number(port) || 0, Number(seconds) || 0)); if (r.error) throw new Error(r.error); return r; },
  stopServing() { __host_unserve(); },
  signIns() { const r = JSON.parse(__host_signins()); if (r.error) throw new Error(r.error); return r; },
  seal(text, code, salt) { const r = JSON.parse(__host_seal(String(text), String(code), String(salt == null ? "" : salt))); if (r.error) throw new Error(r.error); return r.ok; },
  randomText(len, chars) { return __host_random(Number(len) || 0, String(chars || "")); },
  register(x) { __impl = x || {}; },
  async fetch(url, init) {
    init = init || {};
    const req = { url: String(url), method: init.method || "GET", headers: Object.entries(init.headers || {}).map(([k, v]) => [String(k), String(v)]), body: init.body == null ? null : String(init.body) };
    // (made by the app while this carries on, so several can be on their way at once)
    const r = await __ask(__host_fetch(JSON.stringify(req)));
    if (r.error) throw new Error(r.error);
    return { ok: r.status >= 200 && r.status < 300, status: r.status, headers: r.headers, text: async () => r.body, json: async () => JSON.parse(r.body) };
  },
  socket(url, opts) {
    const id = __host_socket_open(String(url), String((opts && opts.origin) || ""));
    const s = { onopen: null, onmessage: null, onclose: null, send: (t) => __host_socket_send(id, String(t)), close: () => __host_socket_close(id) };
    if (id > 0) __socks[id] = s; else Promise.resolve().then(() => { if (typeof s.onclose === "function") s.onclose("not allowed"); });
    return s;
  },
  app: new Proxy({}, { get: (_, op) => (...args) => __ask(__host_app(JSON.stringify({ op: String(op), args }))).then((r) => { if (r && r.error) throw new Error(r.error); return r; }) }),
  onSettings(fn) { __settingsFns.push(fn); },
  log(...a) { __host_log(a.map(String).join(" ")); },
};
var __methods = () => JSON.stringify(__impl ? Object.keys(__impl).filter((k) => typeof __impl[k] === "function") : []);
var __call = (id, m, args) => {
  Promise.resolve()
    .then(() => { if (!__impl || typeof __impl[m] !== "function") throw new Error("this plugin has no " + m); return __impl[m](...JSON.parse(args)); })
    .then((r) => __host_reply(id, JSON.stringify({ ok: r === undefined ? null : r })), (e) => __host_reply(id, JSON.stringify({ error: String((e && e.message) || e) })));
};
var __settings = (s) => { OmniPulse.settings = JSON.parse(s); __settingsFns.forEach((f) => { try { f(OmniPulse.settings); } catch (e) {} }); };
"#;

/// Starts an installed plugin with its settings; it's running once it has registered (and its start(),
/// if it has one, has been called: a chatbot's connections)
pub fn start(pkg: &core::plugins::Package, settings: &Value, rt: tokio::runtime::Handle) -> Result<Arc<Plugin>, String> {
    if !pkg.manifest.program.is_empty() { return start_program(pkg, settings); }
    let id = pkg.manifest.id.clone();
    stop(&id);
    let (jobs, inbox) = std::sync::mpsc::channel::<Msg>();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<Vec<String>, String>>();
    let hosts = core::plugins::hosts_with(&pkg.manifest, settings);
    let has = |c: &str| pkg.manifest.capabilities.iter().any(|x| x == c);
    let caps = Caps { sockets: has("sockets"), app: has("app"), server: has("server"), signins: has("signins"), hosts: hosts.clone() };
    let (code, settings, pid, tx) = (pkg.code.clone(), settings.to_string(), id.clone(), jobs.clone());
    std::thread::Builder::new()
        .name(format!("plugin {id}"))
        .spawn(move || run(pid, code, settings, caps, rt, tx, inbox, ready_tx))
        .map_err(|e| e.to_string())?;
    let methods = ready_rx.recv_timeout(Duration::from_secs(CALL_SECS)).map_err(|_| "it took too long to start".to_string())??;
    let p = Arc::new(Plugin { id: id.clone(), name: pkg.manifest.name.clone(), hosts, addon: !pkg.manifest.addon.is_empty(), methods, jobs });
    RUNNING.lock().unwrap().get_or_insert_with(HashMap::new).insert(id, p.clone());
    // (a plugin that runs on its own, a chatbot: started once it's in)
    if p.can("start") {
        let p2 = p.clone();
        rt_spawn_start(p2);
    }
    Ok(p)
}

// ---------- a plugin that's a program of its own (core::plugins::Manifest::program) ----------
// Started with no window, in its own folder, OMNIPULSE_PLUGIN_DATA its folder for what it keeps. It's told
// its settings first ({"settings": {...}}), then says what it can do ({"ready": true, "methods": [...]}).
// Each call goes as {"id": n, "method": "search", "args": [...]}, each answer comes back as
// {"id": n, "ok": ...} or {"id": n, "error": "..."}; {"log": "..."} lines go to the app's log. Settings
// changed later: {"settings": {...}} again. Its input closed: it should end; stopping it ends it anyway.

fn start_program(pkg: &core::plugins::Package, settings: &Value) -> Result<Arc<Plugin>, String> {
    use std::io::{BufRead, Write};
    let id = pkg.manifest.id.clone();
    stop(&id);
    let path = core::plugins::program_path(&pkg.manifest).ok_or_else(|| format!("{}'s program is missing: add the plugin again.", pkg.manifest.name))?;
    let data = core::plugins::data_of(&id)?;
    // (Spotify's: the sign-in there already is, kept)
    if pkg.manifest.capabilities.iter().any(|c| c == "spotify") { core::spotify_engine::adopt_sign_in(&data); }
    if pkg.manifest.capabilities.iter().any(|c| c == "youtube-music") { core::youtube::adopt_tools(&data); }
    let mut cmd = std::process::Command::new(&path);
    cmd.current_dir(path.parent().unwrap_or(std::path::Path::new(".")))
        .env("OMNIPULSE_PLUGIN_DATA", &data)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    { use std::os::windows::process::CommandExt; cmd.creation_flags(0x0800_0000); }
    let mut child = cmd.spawn().map_err(|e| format!("{}'s program didn't start: {e}", pkg.manifest.name))?;
    let mut stdin = child.stdin.take().ok_or("its program has no input")?;
    let stdout = child.stdout.take().ok_or("its program has no output")?;
    writeln!(stdin, "{}", json!({ "settings": settings })).map_err(|e| e.to_string())?;
    let _ = stdin.flush();
    let (jobs, inbox) = std::sync::mpsc::channel::<Msg>();
    let waiting: Arc<Mutex<HashMap<u32, tokio::sync::oneshot::Sender<Result<Value, String>>>>> = Arc::new(Mutex::new(HashMap::new()));
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<(Vec<String>, Value), String>>();
    // (its answers, as they come)
    let (w2, name, pid) = (waiting.clone(), pkg.manifest.name.clone(), id.clone());
    std::thread::Builder::new().name(format!("plugin {id} out")).spawn(move || {
        let mut ready = Some(ready_tx);
        for line in std::io::BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
            if v["ready"].as_bool() == Some(true) {
                let methods = v["methods"].as_array().map(|a| a.iter().filter_map(|m| m.as_str().map(String::from)).collect()).unwrap_or_default();
                if let Some(r) = ready.take() { let _ = r.send(Ok((methods, v["state"].clone()))); }
            } else if let Some(t) = v["log"].as_str() {
                eprintln!("plugin {pid}: {t}");
            } else if v["event"].as_str() == Some("connect") {
                // (the Spotify plugin's speaker: what Spotify is doing on it)
                crate::connect_event_post(v);
            } else if let Some(n) = v["id"].as_u64() {
                let Some(reply) = w2.lock().unwrap().remove(&(n as u32)) else { continue };
                let _ = reply.send(match v.get("error").and_then(|e| e.as_str()) { Some(e) => Err(e.to_string()), None => Ok(v.get("ok").cloned().unwrap_or(Value::Null)) });
            }
        }
        // (ended: what's waiting is told so)
        if let Some(r) = ready.take() { let _ = r.send(Err(format!("{name}'s program ended as it started"))); }
        for (_, r) in w2.lock().unwrap().drain() { let _ = r.send(Err(format!("{name} has stopped."))); }
    }).map_err(|e| e.to_string())?;
    // (its calls, written as they're asked)
    let (w3, child) = (waiting.clone(), Arc::new(Mutex::new(child)));
    let ch2 = child.clone();
    std::thread::Builder::new().name(format!("plugin {id} in")).spawn(move || {
        let mut n: u32 = 0;
        while let Ok(m) = inbox.recv() {
            match m {
                Msg::Call(job) => {
                    n = n.wrapping_add(1);
                    w3.lock().unwrap().insert(n, job.reply);
                    let args: Value = serde_json::from_str(&job.args).unwrap_or(Value::Array(Vec::new()));
                    if writeln!(stdin, "{}", json!({ "id": n, "method": job.method, "args": args })).and_then(|_| stdin.flush()).is_err() {
                        if let Some(r) = w3.lock().unwrap().remove(&n) { let _ = r.send(Err("its program has stopped".into())); }
                    }
                }
                Msg::Stop => break,
                _ => {}
            }
        }
        drop(stdin);
        // (a moment to end by itself, then ended)
        let until = Instant::now() + Duration::from_secs(2);
        while Instant::now() < until { if ch2.lock().unwrap().try_wait().ok().flatten().is_some() { return; } std::thread::sleep(Duration::from_millis(50)); }
        let _ = ch2.lock().unwrap().kill();
    }).map_err(|e| e.to_string())?;
    let (methods, state) = match ready_rx.recv_timeout(Duration::from_secs(CALL_SECS)) {
        Ok(Ok(m)) => m,
        Ok(Err(e)) => { let _ = child.lock().unwrap().kill(); return Err(e); }
        Err(_) => { let _ = child.lock().unwrap().kill(); return Err("it took too long to start".into()); }
    };
    // (what it plays may come from this PC too: its own little server)
    let mut hosts = core::plugins::hosts_with(&pkg.manifest, settings);
    for h in ["127.0.0.1", "localhost"] { if !hosts.iter().any(|x| x == h) { hosts.push(h.into()); } }
    let p = Arc::new(Plugin { id: id.clone(), name: pkg.manifest.name.clone(), hosts, addon: false, methods, jobs });
    RUNNING.lock().unwrap().get_or_insert_with(HashMap::new).insert(id.clone(), p.clone());
    // (one that gives YouTube Music: core's YouTube Music calls go to it)
    // (one that gives Spotify playback: core's Spotify engine calls go to it)
    if pkg.manifest.capabilities.iter().any(|c| c == "spotify") {
        *SP_PLUGIN.lock().unwrap() = Some(id.clone());
        let id = id.clone();
        core::spotify_engine::set_backend(Some(Arc::new(move |method: String, args: Value| {
            let id = id.clone();
            Box::pin(async move {
                let p = get(&id).ok_or(core::spotify_engine::MISSING)?;
                p.call(&method, args.as_array().cloned().unwrap_or_default()).await
            })
        })), state);
    }
    if pkg.manifest.capabilities.iter().any(|c| c == "youtube-music") {
        *YT_PLUGIN.lock().unwrap() = Some(id.clone());
        core::youtube::set_backend(Some(Arc::new(move |method: String, args: Value| {
            let id = id.clone();
            Box::pin(async move {
                let p = get(&id).ok_or(core::youtube::MISSING)?;
                p.call(&method, args.as_array().cloned().unwrap_or_default()).await
            })
        })));
    }
    if p.can("start") { rt_spawn_start(p.clone()); }
    Ok(p)
}

fn rt_spawn_start(p: Arc<Plugin>) {
    let (reply, _got) = tokio::sync::oneshot::channel();
    let _ = p.jobs.send(Msg::Call(Job { method: "start".into(), args: "[]".into(), reply }));
}

/// What its manifest lets it have, beyond fetch
struct Caps {
    sockets: bool,
    app: bool,
    /// answers requests from your network
    server: bool,
    /// sees your sign-ins
    signins: bool,
    hosts: Vec<String>,
}

/// A plugin's server: what stops it, and its requests waiting for the script's answers
#[derive(Default)]
struct Serving {
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    waiting: HashMap<u32, tokio::sync::oneshot::Sender<(u16, String, String)>>,
}

/// This PC's address on the local network (the one it would reach the internet from), if any
fn lan_ip() -> Option<String> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_loopback()).then(|| ip.to_string())
}

/// Starts a plugin's server (the one it had stops): on `port`, for `secs` at most. Its address on the network.
fn serve(rt: &tokio::runtime::Handle, tx: &std::sync::mpsc::Sender<Msg>, next: Arc<std::sync::atomic::AtomicU32>, srv: &Arc<Mutex<Serving>>, id: &str, port: u32, secs: u32) -> Result<String, String> {
    if !(1024..=65535).contains(&port) {
        return Err("the port must be from 1024 to 65535".into());
    }
    let ip = lan_ip().ok_or("This PC isn't on a network.")?;
    if let Some(old) = srv.lock().unwrap().stop.take() { let _ = old.send(()); }
    // (the one it had lets go of the port as it stops: tried again for a moment)
    let mut bound = Err(String::new());
    for _ in 0..20 {
        bound = std::net::TcpListener::bind(("0.0.0.0", port as u16)).map_err(|e| format!("Port {port} is in use or blocked ({e})."));
        if bound.is_ok() { break; }
        std::thread::sleep(Duration::from_millis(50));
    }
    let listener = bound?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let (stop_tx, mut stop_rx) = tokio::sync::oneshot::channel::<()>();
    srv.lock().unwrap().stop = Some(stop_tx);
    let secs = secs.clamp(1, 3600);
    let (tx, srv, id2) = (tx.clone(), srv.clone(), id.to_string());
    rt.spawn(async move {
        let Ok(l) = tokio::net::TcpListener::from_std(listener) else { return };
        let end = tokio::time::sleep(Duration::from_secs(secs as u64));
        tokio::pin!(end);
        loop {
            tokio::select! {
                _ = &mut end => break,
                // (stopped, another started, or the plugin's gone)
                _ = &mut stop_rx => break,
                a = l.accept() => if let Ok((sock, from)) = a {
                    let (tx, srv, next) = (tx.clone(), srv.clone(), next.clone());
                    tokio::spawn(async move { serve_one(sock, from, tx, srv, next).await; });
                },
            }
        }
        core::diag::note(&format!("[plugin {id2}] stopped answering on port {port}"));
    });
    core::diag::note(&format!("[plugin {id}] answering on {ip}:{port} for {secs} s"));
    Ok(format!("{ip}:{port}"))
}

/// One request to a plugin's server: read, given to the script, its answer sent back
async fn serve_one(mut sock: tokio::net::TcpStream, from: std::net::SocketAddr, tx: std::sync::mpsc::Sender<Msg>, srv: Arc<Mutex<Serving>>, next: Arc<std::sync::atomic::AtomicU32>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end = loop {
        let n = match tokio::time::timeout(Duration::from_secs(5), sock.read(&mut chunk)).await { Ok(Ok(n)) if n > 0 => n, _ => return };
        buf.extend_from_slice(&chunk[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") { break i + 4; }
        if buf.len() > 16 * 1024 { return; }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let mut lines = head.split("\r\n");
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("/").to_string());
    let len = lines.filter_map(|l| l.split_once(':')).find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok()).unwrap_or(0).min(64 * 1024);
    let mut body = buf[head_end..].to_vec();
    while body.len() < len {
        let n = match tokio::time::timeout(Duration::from_secs(5), sock.read(&mut chunk)).await { Ok(Ok(n)) if n > 0 => n, _ => break };
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(len);
    let (path, q) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let query: serde_json::Map<String, Value> = q.split('&').filter(|kv| !kv.is_empty()).map(|kv| { let (k, v) = kv.split_once('=').unwrap_or((kv, "")); (pct_decode(k), Value::String(pct_decode(v))) }).collect();
    let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    let (rtx, rrx) = tokio::sync::oneshot::channel();
    srv.lock().unwrap().waiting.insert(n, rtx);
    let req = json!({ "method": method, "path": path, "query": query, "body": String::from_utf8_lossy(&body), "from": from.ip().to_string() });
    let (status, text, kind) = if tx.send(Msg::Request(n, req.to_string())).is_err() {
        (410, "{}".to_string(), "application/json".to_string())
    } else {
        match tokio::time::timeout(Duration::from_secs(CALL_SECS), rrx).await {
            Ok(Ok(r)) => r,
            _ => (500, r#"{"error":"it took too long to answer"}"#.to_string(), "application/json".to_string()),
        }
    };
    srv.lock().unwrap().waiting.remove(&n);
    let reason = match status { 200 => "OK", 201 => "Created", 204 => "No Content", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 410 => "Gone", 429 => "Too Many Requests", 500 => "Internal Server Error", _ => "" };
    let kind: String = kind.chars().filter(|c| !c.is_control()).take(100).collect();
    let resp = format!("HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", text.len());
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.write_all(text.as_bytes()).await;
    let _ = sock.shutdown().await;
}

/// A query's part as it was meant: %XX and + undone
fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => { out.push(b' '); i += 1; }
            b'%' if i + 2 < b.len() => match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or(""), 16) { Ok(x) => { out.push(x); i += 3; } Err(_) => { out.push(b'%'); i += 1; } },
            c => { out.push(c); i += 1; }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Whether a plugin may open this socket: wss:// to one of its sites, or ws:// to this PC (OBS's)
pub fn socket_allowed(hosts: &[String], url: &str) -> bool {
    let as_http = if let Some(r) = url.strip_prefix("wss://") { format!("https://{r}") } else if let Some(r) = url.strip_prefix("ws://") { format!("http://{r}") } else { return false };
    core::plugins::host_allowed(hosts, &as_http)
}

/// The plugin's thread: its engine, then a turn of its script each time something comes for it
#[allow(clippy::too_many_arguments)]
fn run(id: String, code: String, settings: String, caps: Caps, rt: tokio::runtime::Handle, tx: std::sync::mpsc::Sender<Msg>, inbox: std::sync::mpsc::Receiver<Msg>, ready: std::sync::mpsc::Sender<Result<Vec<String>, String>>) {
    let fail = |e: String| { let _ = ready.send(Err(e)); };
    let Ok(engine) = Runtime::new() else { return fail("its engine didn't start".into()) };
    engine.set_memory_limit(MEMORY);
    // a turn that runs on past its time is stopped
    let deadline: Arc<Mutex<Option<Instant>>> = Arc::new(Mutex::new(Some(Instant::now() + Duration::from_secs(CALL_SECS))));
    let d2 = deadline.clone();
    engine.set_interrupt_handler(Some(Box::new(move || d2.lock().unwrap().is_some_and(|d| Instant::now() > d))));
    let Ok(ctx) = Context::full(&engine) else { return fail("its engine didn't start".into()) };
    // its calls' answers as the script gives them (call number, answer), and its sockets' senders
    let replies: Arc<Mutex<Vec<(u32, String)>>> = Arc::new(Mutex::new(Vec::new()));
    let socks: Arc<Mutex<HashMap<u32, tokio::sync::mpsc::UnboundedSender<Option<String>>>>> = Arc::new(Mutex::new(HashMap::new()));
    let next_n = Arc::new(std::sync::atomic::AtomicU32::new(0));
    let serving: Arc<Mutex<Serving>> = Arc::new(Mutex::new(Serving::default()));
    let next = { let n = next_n.clone(); move || n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1 };
    let started: Result<Vec<String>, String> = ctx.with(|ctx| {
        let g = ctx.globals();
        let e = |e: rquickjs::Error| e.to_string();
        // fetch: made by the app, answered as a message
        let (hosts_f, rt2, tx2, nx) = (caps.hosts.clone(), rt.clone(), tx.clone(), next.clone());
        g.set("__host_fetch", Function::new(ctx.clone(), move |req: String| -> u32 {
            let n = nx();
            let (hosts, tx) = (hosts_f.clone(), tx2.clone());
            rt2.spawn(async move {
                let r: Value = serde_json::from_str(&req).unwrap_or_default();
                let headers: Vec<(String, String)> = r["headers"].as_array().into_iter().flatten().take(50)
                    .filter_map(|h| Some((h[0].as_str()?.to_string(), h[1].as_str()?.to_string()))).collect();
                let got = core::plugins::http_for(hosts, r["url"].as_str().unwrap_or(""), r["method"].as_str().unwrap_or("GET"), headers, r["body"].as_str().map(String::from)).await;
                let out = match got { Ok(v) => v.to_string(), Err(e) => json!({ "error": e }).to_string() };
                let _ = tx.send(Msg::Fetched(n, out));
            });
            n
        }).map_err(e)?).map_err(e)?;
        // sockets: only with "sockets", only to its sites (or OBS's, on this PC)
        let (rt3, tx3, nx, sk, allowed, hosts, lid) = (rt.clone(), tx.clone(), next.clone(), socks.clone(), caps.sockets, caps.hosts.clone(), id.clone());
        g.set("__host_socket_open", Function::new(ctx.clone(), move |url: String, origin: rquickjs::prelude::Opt<String>| -> u32 {
            // (an Origin of its own: Wave Link 3 takes only Elgato's Stream Deck plugin's, "streamdeck://")
            let origin = origin.0.filter(|o| !o.is_empty() && !o.contains(['\r', '\n']));
            if !allowed || !socket_allowed(&hosts, &url) { core::diag::note(&format!("[plugin {lid}] socket refused: {url}")); return 0; }
            let n = nx();
            let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<Option<String>>();
            sk.lock().unwrap().insert(n, out_tx);
            let (tx, sk2) = (tx3.clone(), sk.clone());
            // (an address that's failed, OBS closed say, is tried again and again: its tries aren't logged again
            // until it opens)
            let quiet = socket_quiet(&url, None);
            if !quiet { core::diag::note(&format!("[plugin {lid}] socket {n} connecting: {url}")); } else { SOCKET_HUSHED.lock().unwrap().insert(n); }
            let lid2 = lid.clone();
            rt3.spawn(async move {
                use futures_util::{SinkExt, StreamExt};
                use tokio_tungstenite::tungstenite::client::IntoClientRequest;
                let req = match url.as_str().into_client_request() {
                    Ok(mut r) => { if let Some(o) = origin.as_deref().and_then(|o| o.parse().ok()) { r.headers_mut().insert("Origin", o); } r }
                    Err(e) => { sk2.lock().unwrap().remove(&n); let _ = tx.send(Msg::Socket(n, "close", e.to_string())); return; }
                };
                let ws = match tokio_tungstenite::connect_async(req).await {
                    Ok((ws, _)) => ws,
                    Err(e) => {
                        if !socket_quiet(&url, Some(false)) { core::diag::note(&format!("[plugin {lid2}] socket {n} failed: {e} (tries again to {url} aren't logged until it opens)")); }
                        sk2.lock().unwrap().remove(&n);
                        let _ = tx.send(Msg::Socket(n, "close", e.to_string()));
                        return;
                    }
                };
                if socket_quiet(&url, Some(true)) { core::diag::note(&format!("[plugin {lid2}] socket {n} connecting: {url}")); }
                SOCKET_HUSHED.lock().unwrap().remove(&n);
                core::diag::note(&format!("[plugin {lid2}] socket {n} open"));
                let _ = tx.send(Msg::Socket(n, "open", String::new()));
                let (mut w, mut r) = ws.split();
                let why = loop {
                    tokio::select! {
                        m = r.next() => match m {
                            Some(Ok(tokio_tungstenite::tungstenite::Message::Text(t))) => { if tx.send(Msg::Socket(n, "message", t.to_string())).is_err() { break "the plugin stopped".to_string(); } }
                            Some(Ok(tokio_tungstenite::tungstenite::Message::Ping(p))) => { let _ = w.send(tokio_tungstenite::tungstenite::Message::Pong(p)).await; }
                            Some(Ok(tokio_tungstenite::tungstenite::Message::Close(c))) => break c.map(|c| c.reason.to_string()).unwrap_or_else(|| "closed".into()),
                            Some(Ok(_)) => {}
                            Some(Err(e)) => break e.to_string(),
                            None => break "closed".into(),
                        },
                        o = out_rx.recv() => match o {
                            Some(Some(t)) => { if let Err(e) = w.send(tokio_tungstenite::tungstenite::Message::Text(t.into())).await { break e.to_string(); } }
                            // (closed by the plugin, or the plugin's gone)
                            _ => { let _ = w.close().await; break "closed".into(); }
                        },
                    }
                };
                sk2.lock().unwrap().remove(&n);
                let _ = tx.send(Msg::Socket(n, "close", why));
            });
            n
        }).map_err(e)?).map_err(e)?;
        let sk = socks.clone();
        g.set("__host_socket_send", Function::new(ctx.clone(), move |n: u32, text: String| -> bool { sk.lock().unwrap().get(&n).is_some_and(|s| s.send(Some(text)).is_ok()) }).map_err(e)?).map_err(e)?;
        let sk = socks.clone();
        g.set("__host_socket_close", Function::new(ctx.clone(), move |n: u32| { if let Some(s) = sk.lock().unwrap().get(&n) { let _ = s.send(None); } }).map_err(e)?).map_err(e)?;
        // the app: only with "app"
        let (tx4, nx, app_ok, pid) = (tx.clone(), next.clone(), caps.app, id.clone());
        g.set("__host_app", Function::new(ctx.clone(), move |ask: String| -> u32 {
            let n = nx();
            let tx = tx4.clone();
            let answer = move |v: Value| { let _ = tx.send(Msg::App(n, v.to_string())); };
            let h = APP.lock().unwrap().clone();
            match (app_ok, h) {
                (true, Some(h)) => h(&pid, serde_json::from_str(&ask).unwrap_or_default(), Box::new(answer)),
                (false, _) => answer(json!({ "error": "this plugin can't use the app (its manifest doesn't ask to)" })),
                (true, None) => answer(json!({ "error": "the app isn't ready" })),
            }
            n
        }).map_err(e)?).map_err(e)?;
        let rp = replies.clone();
        g.set("__host_reply", Function::new(ctx.clone(), move |n: u32, r: String| { rp.lock().unwrap().push((n, r)); }).map_err(e)?).map_err(e)?;
        let lid = id.clone();
        // (a plugin's log line: into the app's diag log, with the rest of what happened, not only the console)
        g.set("__host_log", Function::new(ctx.clone(), move |s: String| { core::diag::note(&format!("[plugin {lid}] {}", s.chars().take(2000).collect::<String>())); }).map_err(e)?).map_err(e)?;
        // a server on your network: only with "server" (one at a time; its requests answered by the script)
        let (rt5, tx5, nn, srv, lid, server_ok) = (rt.clone(), tx.clone(), next_n.clone(), serving.clone(), id.clone(), caps.server);
        g.set("__host_serve", Function::new(ctx.clone(), move |port: u32, secs: u32| -> String {
            if !server_ok { return json!({ "error": "this plugin can't answer on your network (its manifest doesn't ask to)" }).to_string(); }
            match serve(&rt5, &tx5, nn.clone(), &srv, &lid, port, secs) { Ok(a) => json!({ "address": a }).to_string(), Err(e) => json!({ "error": e }).to_string() }
        }).map_err(e)?).map_err(e)?;
        let srv = serving.clone();
        g.set("__host_unserve", Function::new(ctx.clone(), move || { if let Some(s) = srv.lock().unwrap().stop.take() { let _ = s.send(()); } }).map_err(e)?).map_err(e)?;
        let srv = serving.clone();
        g.set("__host_respond", Function::new(ctx.clone(), move |n: u32, status: u32, body: String, kind: String| {
            if let Some(w) = srv.lock().unwrap().waiting.remove(&n) { let _ = w.send((status.clamp(100, 599) as u16, body, kind)); }
        }).map_err(e)?).map_err(e)?;
        // your sign-ins: only with "signins"
        let (signins_ok, lid) = (caps.signins, id.clone());
        g.set("__host_signins", Function::new(ctx.clone(), move || -> String {
            if !signins_ok { return json!({ "error": "this plugin can't see your sign-ins (its manifest doesn't ask to)" }).to_string(); }
            core::diag::note(&format!("[plugin {lid}] read your sign-ins"));
            match core::plugins::sign_ins() { Ok(v) => v.to_string(), Err(e) => json!({ "error": e }).to_string() }
        }).map_err(e)?).map_err(e)?;
        g.set("__host_seal", Function::new(ctx.clone(), move |text: String, code: String, salt: String| -> String {
            match core::seal::seal(text.as_bytes(), &code, &salt) { Ok(s) => json!({ "ok": s }).to_string(), Err(e) => json!({ "error": e }).to_string() }
        }).map_err(e)?).map_err(e)?;
        g.set("__host_random", Function::new(ctx.clone(), move |len: u32, chars: String| -> String { core::seal::random_text(len as usize, &chars) }).map_err(e)?).map_err(e)?;
        ctx.eval::<(), _>(BOOT).map_err(|e| format!("its setup failed: {e}"))?;
        let set: Function = g.get("__settings").map_err(|e| e.to_string())?;
        set.call::<_, ()>((settings,)).map_err(|e| e.to_string())?;
        ctx.eval::<(), _>(format!("(function (OmniPulse) {{\n{code}\n}})(OmniPulse);")).map_err(|e| format!("it didn't start: {}", caught(&ctx, e)))?;
        let methods: String = ctx.eval("__methods()").map_err(|e| e.to_string())?;
        Ok(serde_json::from_str(&methods).unwrap_or_default())
    });
    *deadline.lock().unwrap() = None;
    let ok = started.is_ok();
    let _ = ready.send(started);
    if !ok {
        return;
    }
    // its calls waiting for their answers: (their reply, when they give up)
    let mut calls: HashMap<u32, (tokio::sync::oneshot::Sender<Result<Value, String>>, Instant)> = HashMap::new();
    let mut heard: std::collections::HashSet<u32> = std::collections::HashSet::new();
    loop {
        // asleep till something comes, its next timer's due, or a call gives up
        let timer: Option<u64> = ctx.with(|ctx| ctx.eval::<f64, _>("__next_timer()").ok()).filter(|ms| *ms >= 0.0).map(|ms| ms as u64);
        let give_up = calls.values().map(|(_, at)| at.saturating_duration_since(Instant::now())).min();
        let wait = [timer.map(Duration::from_millis), give_up].into_iter().flatten().min().unwrap_or(Duration::from_secs(3600));
        let mut msgs = Vec::new();
        match inbox.recv_timeout(wait) {
            Ok(m) => msgs.push(m),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            // (stopped: its sender's gone; its sockets go with their senders)
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
        while let Ok(m) = inbox.try_recv() { msgs.push(m); }
        if msgs.iter().any(|m| matches!(m, Msg::Stop)) { break; }
        // one turn: what came, the timers due, then the promises' work till there's none (in its time)
        *deadline.lock().unwrap() = Some(Instant::now() + Duration::from_secs(CALL_SECS));
        ctx.with(|ctx| {
            let g = ctx.globals();
            for m in msgs {
                let r = match m {
                    Msg::Call(job) => {
                        let n = next();
                        calls.insert(n, (job.reply, Instant::now() + Duration::from_secs(CALL_SECS)));
                        g.get::<_, Function>("__call").and_then(|f| f.call::<_, ()>((n, job.method, job.args)))
                    }
                    Msg::Fetched(n, r) | Msg::App(n, r) => g.get::<_, Function>("__host_done").and_then(|f| f.call::<_, ()>((n, r))),
                    Msg::Request(n, r) => g.get::<_, Function>("__serve_event").and_then(|f| f.call::<_, ()>((n, r))),
                    Msg::Socket(n, kind, data) => {
                        // (each socket's open and close, and its first message, in the log: to see them reach the script)
                        if (kind != "message" || heard.insert(n)) && !SOCKET_HUSHED.lock().unwrap().remove(&n) { core::diag::note(&format!("[plugin {id}] socket {n} {kind}{} -> script", if kind == "message" { format!(" ({} chars)", data.len()) } else { String::new() })); }
                        g.get::<_, Function>("__sock_event").and_then(|f| f.call::<_, ()>((n, kind, data)))
                    }
                    Msg::Stop => Ok(()),
                };
                if let Err(e) = r { core::diag::note(&format!("[plugin {id}] {}", caught(&ctx, e))); }
            }
            let _ = ctx.eval::<(), _>("__run_timers()");
        });
        // (outside the context: the engine runs its promises' work itself)
        let broke = loop {
            match engine.execute_pending_job() {
                Ok(true) => {}
                Ok(false) => break false,
                Err(_) => break true,
            }
        };
        *deadline.lock().unwrap() = None;
        if broke { core::diag::note(&format!("[plugin {id}] a turn of it stopped with an error, or ran out of time")); }
        // its answers to their calls; those it hasn't answered in time, given up
        for (n, out) in std::mem::take(&mut *replies.lock().unwrap()) {
            if let Some((reply, _)) = calls.remove(&n) {
                let v: Value = serde_json::from_str(&out).unwrap_or_default();
                let _ = reply.send(match v.get("error").and_then(|e| e.as_str()) { Some(e) => Err(e.to_string()), None => Ok(v["ok"].clone()) });
            }
        }
        let late: Vec<u32> = calls.iter().filter(|(_, (_, at))| Instant::now() >= *at).map(|(n, _)| *n).collect();
        for n in late { if let Some((reply, _)) = calls.remove(&n) { let _ = reply.send(Err("it took too long to answer".into())); } }
    }
    // (its sockets closed as it goes, and its server)
    for (_, s) in socks.lock().unwrap().drain() { let _ = s.send(None); }
    let stop = serving.lock().unwrap().stop.take();
    if let Some(s) = stop { let _ = s.send(()); }
}

/// The message of what the script threw
fn caught(ctx: &rquickjs::Ctx, e: rquickjs::Error) -> String {
    if matches!(e, rquickjs::Error::Exception) {
        let ex = ctx.catch();
        if let Some(o) = ex.as_object() {
            if let Ok(m) = o.get::<_, String>("message") {
                return m;
            }
        }
        return format!("{ex:?}");
    }
    e.to_string()
}

/// A plugin's settings: its manifest's defaults, with what's been set (the web app's prefs.pluginSettings)
pub fn settings_of(m: &core::plugins::Manifest, prefs: &Value) -> Value {
    let mut out = serde_json::Map::new();
    for f in m.settings.as_array().into_iter().flatten() {
        if let (Some(k), Some(d)) = (f["key"].as_str(), f.get("default")) {
            out.insert(k.to_string(), d.clone());
        }
    }
    if let Some(set) = prefs["pluginSettings"][&m.id].as_object() {
        for (k, v) in set {
            out.insert(k.clone(), v.clone());
        }
    }
    Value::Object(out)
}

#[cfg(test)]
mod tests {
    // (the app's handler is one for the whole process: tests that set it take turns)
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> { TURN.lock().unwrap_or_else(|e| e.into_inner()) }
    use super::*;

    fn pkg(code: &str) -> core::plugins::Package {
        static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        core::plugins::Package {
            // (each its own id: the tests run side by side, and starting or stopping one stops another by its id)
            manifest: core::plugins::Manifest { id: format!("test-plug-{}", NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)), name: "Test".into(), main: "main.js".into(), ..Default::default() },
            code: code.into(),
            digest: String::new(),
            bundled: false,
            program: None,
        }
    }

    #[test]
    fn calls_and_answers() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let p = start(&pkg(r#"OmniPulse.register({ async search(q) { return [{ id: 1, title: q + "!", artist: OmniPulse.settings.who }]; }, resolve(t) { return { url: "https://x/" + t.id }; } });"#), &json!({ "who": "me" }), rt.handle().clone()).unwrap();
        assert!(p.can("search") && p.can("resolve") && !p.can("library"));
        let got = rt.block_on(p.call("search", vec![json!("hi")])).unwrap();
        assert_eq!(got[0]["title"], "hi!");
        assert_eq!(got[0]["artist"], "me");
        let err = rt.block_on(p.call("library", vec![])).unwrap_err();
        assert!(err.contains("no library"), "{err}");
        stop(&p.id);
    }

    #[test]
    fn it_can_reach_nothing_but_its_fetch() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        // no window, no network of its own
        let p = start(&pkg(r#"OmniPulse.register({ search() { return [typeof fetch, typeof XMLHttpRequest, typeof require]; }, resolve() { return null; } });"#), &json!({}), rt.handle().clone()).unwrap();
        assert_eq!(rt.block_on(p.call("search", vec![])).unwrap(), json!(["undefined", "undefined", "undefined"]));
        stop(&p.id);
    }

    #[test]
    fn timers_run_and_calls_wait_for_them() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let p = start(&pkg(r#"let n = 0; const t = setInterval(() => { n++; if (n >= 3) clearInterval(t); }, 20);
            OmniPulse.register({ search() { return new Promise((done) => setTimeout(() => done([n]), 150)); }, resolve() { return null; } });"#), &json!({}), rt.handle().clone()).unwrap();
        assert_eq!(rt.block_on(p.call("search", vec![])).unwrap(), json!([3]));
        stop(&p.id);
    }

    // (live: Twitch's chat joined anonymously through the runtime, to see its welcome reach the script;
    // run by name: cargo test -p omnipulse twitch_chat_welcome_reaches_the_script -- --ignored --nocapture)
    // (live: the real chatbot on Kick's chat without a sign-in, its status asked as the Suite page asks it;
    // run by name: cargo test -p omnipulse chatbot_status_live -- --ignored --nocapture)
    #[test]
    #[ignore]
    fn chatbot_status_live() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pk = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let p = start(&pk, &json!({ "kickOn": true, "kickChannel": "xqc" }), rt.handle().clone()).unwrap();
        let until = Instant::now() + Duration::from_secs(20);
        let mut last = Err("not asked".to_string());
        while Instant::now() < until {
            last = rt.block_on(p.call("status", vec![]));
            if let Ok(st) = &last { if st["kick"]["up"] == json!(true) { break; } }
            std::thread::sleep(Duration::from_millis(500));
        }
        println!("status: {last:#?}");
        assert!(matches!(&last, Ok(st) if st["kick"]["up"] == json!(true)), "{last:?}");
        stop(&p.id);
    }

    #[test]
    #[ignore]
    fn twitch_chat_welcome_reaches_the_script() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let code = r#"let got = []; let up = false;
            OmniPulse.register({ start() {
                const s = OmniPulse.socket("wss://irc-ws.chat.twitch.tv:443");
                s.onopen = () => { got.push("open"); s.send("NICK justinfan12345"); };
                s.onmessage = (d) => { got.push(d.slice(0, 60)); if (/^:\S+ 001 /.test(d)) up = true; };
                s.onclose = (why) => got.push("close: " + why);
                return true;
            }, status() { return { up, got }; }, search() { return []; }, resolve() { return null; } });"#;
        let mut pk = pkg(code);
        pk.manifest.capabilities = vec!["sockets".into()];
        pk.manifest.hosts = vec!["irc-ws.chat.twitch.tv".into()];
        let p = start(&pk, &json!({}), rt.handle().clone()).unwrap();
        rt.block_on(p.call("start", vec![])).unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        let mut st = Value::Null;
        while Instant::now() < until {
            st = rt.block_on(p.call("status", vec![])).unwrap();
            if st["up"] == json!(true) { break; }
            std::thread::sleep(Duration::from_millis(200));
        }
        println!("{st:#?}");
        assert_eq!(st["up"], json!(true), "{st:#?}");
        stop(&p.id);
    }

    /// A plugin's server: requests reach its onRequest, its answer goes back; sign-ins and the server only
    /// with their capabilities; seal opens with core::seal
    #[test]
    fn a_server_and_sign_ins_only_with_their_capabilities() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let code = r#"OmniPulse.register({ async go(port) {
            OmniPulse.onRequest = async (req) => req.query.code === "AB CD" ? { status: 200, body: OmniPulse.seal("hi " + req.path, "AB CD", "s:") } : { status: 403, body: { error: "no" } };
            return OmniPulse.serve(port, 30);
        }, async signins() { try { OmniPulse.signIns(); return "seen"; } catch (e) { return e.message; } },
        code() { return OmniPulse.randomText(8, "XY"); } });"#;
        let mut with = pkg(code);
        with.manifest.capabilities = vec!["server".into()];
        let p = start(&with, &json!({}), rt.handle().clone()).unwrap();
        let addr = rt.block_on(p.call("go", vec![json!(47913)])).unwrap();
        assert!(addr["address"].as_str().unwrap().ends_with(":47913"), "{addr}");
        let client = reqwest::Client::new();
        let (bad, good) = rt.block_on(async {
            let bad = client.get("http://127.0.0.1:47913/link?code=nope").send().await.unwrap().status().as_u16();
            let good = client.get("http://127.0.0.1:47913/link?code=AB+CD").send().await.unwrap().text().await.unwrap();
            (bad, good)
        });
        assert_eq!(bad, 403);
        assert_eq!(core::seal::open(&good, "AB CD", "s:").unwrap(), b"hi /link");
        assert!(rt.block_on(p.call("signins", vec![])).unwrap().as_str().unwrap().contains("manifest"));
        let c = rt.block_on(p.call("code", vec![])).unwrap();
        assert!(c.as_str().unwrap().len() == 8 && c.as_str().unwrap().chars().all(|x| x == 'X' || x == 'Y'));
        stop(&p.id);
        // (stopped: nothing answers there any more)
        std::thread::sleep(Duration::from_millis(300));
        assert!(rt.block_on(async { client.get("http://127.0.0.1:47913/").timeout(Duration::from_secs(3)).send().await }).is_err());
        // (without "server": refused)
        let p = start(&pkg(code), &json!({}), rt.handle().clone()).unwrap();
        assert!(rt.block_on(p.call("go", vec![json!(47914)])).unwrap_err().contains("manifest"));
        stop(&p.id);
        assert_eq!(pct_decode("a%20b+c%2"), "a b c%2");
    }

    #[test]
    fn sockets_and_the_app_only_with_their_capabilities() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let code = r#"OmniPulse.register({ async search() {
            const why = await new Promise((done) => { const s = OmniPulse.socket("wss://irc-ws.chat.twitch.tv:443"); s.onclose = done; });
            let app = ""; try { await OmniPulse.app.say("hi"); } catch (e) { app = e.message; }
            return [why, app];
        }, resolve() { return null; } });"#;
        let p = start(&pkg(code), &json!({}), rt.handle().clone()).unwrap();
        let got = rt.block_on(p.call("search", vec![])).unwrap();
        assert_eq!(got[0], "not allowed");
        assert!(got[1].as_str().unwrap().contains("manifest"), "{got}");
        stop(&p.id);
        // (and a socket to a site it doesn't list, refused even with the capability)
        assert!(!socket_allowed(&["irc-ws.chat.twitch.tv".into()], "wss://example.com/"));
        assert!(socket_allowed(&["irc-ws.chat.twitch.tv".into()], "wss://irc-ws.chat.twitch.tv:443"));
        assert!(socket_allowed(&["127.0.0.1".into()], "ws://127.0.0.1:4455"));
        assert!(!socket_allowed(&["example.com".into()], "ws://example.com/"));
        // (Twitch moving its events to another of its servers: allowed by the chatbot's own list)
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot/manifest.json")).unwrap()).unwrap();
        assert!(socket_allowed(&m.hosts, "wss://cell-a.eventsub.wss.twitch.tv/ws?challenge=x&id=y"));
    }

    /// A going-live post in Discord: the banner layout, its ping, the second platform's link put on the same post, and
    /// what it says once the stream's over everywhere; the older card if Discord turns the layout down
    #[test]
    fn going_live_posts_a_banner_and_says_when_its_over() {
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let refuse = Arc::new(Mutex::new(false));
        let (a2, r2) = (asked.clone(), refuse.clone());
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| {
            if ask["op"] == "postJson" {
                a2.lock().unwrap().push(ask["args"].clone());
                if *r2.lock().unwrap() && ask["args"][1]["components"].is_array() { return answer(json!({ "error": "Discord said 400 Bad Request: Invalid Form Body" })); }
                return answer(json!({ "ok": { "id": "555" } }));
            }
            answer(json!({ "ok": true }));
        }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let mut code = std::fs::read_to_string(root.join("main.js")).unwrap();
        // (no Twitch or Kick asked: their answers as they'd be, and both told to go live and stop from here)
        for (was, now) in [
            ("async function helix(method, path, body, again, token, who) {", r#"async function helix(method, path, body, again, token, who) {
                return { data: [path.startsWith("channels?") ? { title: "day *14* @everyone", game_id: "9", game_name: "Neon Drift" } : path.startsWith("games?") ? { box_art_url: "https://x.test/{width}x{height}.jpg" } : { display_name: "YourName" }] };"#),
            ("async function kickApi(method, path, body, again, who) {", r#"async function kickApi(method, path, body, again, who) { return { data: [{ slug: "yourname", stream_title: "on kick", category: { name: "Neon Drift" } }] };"#),
            ("OmniPulse.register({", r#"OmniPulse.register({ testLive(p, ev) { if (p === "kick") { if (ev === "offline") discordOver("kick"); fire(ev, { platform: "kick", channel: "" }); } else onEvent("stream." + ev, {}); return true; },"#),
            ("if (await validate(token)) return token;", "return token;"),
            ("wss://irc-ws.chat.twitch.tv:443", "ws://127.0.0.1:1/irc"),
            ("wss://eventsub.wss.twitch.tv/ws", "ws://127.0.0.1:1/events"),
        ] { assert_eq!(code.matches(was).count().min(1), 1, "{was}"); code = code.replacen(was, now, 1); }
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let hook = "https://discord.com/api/webhooks/1/x";
        let mut t = crate::flows::defaults(crate::flows::TRIGGERS, "event"); t["event"] = json!("online");
        let mut st = crate::flows::defaults(crate::flows::STEPS, "discord");
        for (k, v) in [("webhook", json!(hook)), ("text", json!("I'm live! Come and say hi.")), ("card", json!(true)), ("after", json!(true)), ("ping", json!("42"))] { st[k] = v; }
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "actions": [{ "name": "We're Live", "on": true, "trigger": t, "steps": [st] }] }), rt.handle().clone()).unwrap();
        let wait = |n: usize| { let until = Instant::now() + Duration::from_secs(8); while asked.lock().unwrap().len() < n && Instant::now() < until { std::thread::sleep(Duration::from_millis(30)); } std::thread::sleep(Duration::from_millis(200)); let a = asked.lock().unwrap().clone(); assert_eq!(a.len(), n, "{a:#?}"); a[n - 1].clone() };
        let live = |plat: &str, ev: &str| { rt.block_on(p.call("testLive", vec![json!(plat), json!(ev)])).unwrap(); };
        // (both at once: one post, and then its second link, with no second ping)
        live("twitch", "online");
        live("kick", "online");
        let second = wait(2);
        let first = asked.lock().unwrap()[0].clone();
        assert_eq!((&first[0], &first[2], &first[1]["flags"]), (&json!(hook), &json!(""), &json!(32768)));
        assert_eq!(first[1]["allowed_mentions"], json!({ "roles": ["42"] }));
        assert!(first[1]["content"].is_null() && first[1]["embeds"].is_null(), "{first:#?}");
        let banner = &first[3];
        assert_eq!((banner["title"].as_str(), banner["who"].as_str(), banner["game"].as_str(), banner["box"].as_str()), (Some("day *14* @everyone"), Some("YourName"), Some("Neon Drift"), Some("https://x.test/570x760.jpg")));
        let inner = first[1]["components"][0]["components"].clone();
        assert_eq!(inner[0]["type"], 12);
        assert!(!inner[0]["instead"].as_str().unwrap().contains("@everyone") && inner[0]["instead"].as_str().unwrap().contains("\\*14\\*"), "{inner:#?}");
        assert_eq!(inner[1], json!({ "type": 10, "content": "I'm live! Come and say hi." }));
        let words = inner[2]["content"].as_str().unwrap();
        assert!(words.starts_with("[Watch on Twitch](https://twitch.tv/me)\n-# <@&42> · Started <t:") && words.ends_with(":R>"), "{words}");
        assert_eq!((&second[2], &second[1]["allowed_mentions"]), (&json!("555"), &json!({ "parse": [] })));
        assert!(second[1]["components"][0]["components"][2]["content"].as_str().unwrap().starts_with("[Watch on Twitch](https://twitch.tv/me)  ·  [Watch on Kick](https://kick.com/yourname)\n"), "{second:#?}");
        // (over on one: still live on the other. Over on both: it says so, its banner gone)
        live("twitch", "offline");
        std::thread::sleep(Duration::from_millis(400));
        wait(2);
        live("kick", "offline");
        let over = wait(3);
        assert_eq!((&over[2], &over[1]["attachments"], &over[1]["allowed_mentions"]), (&json!("555"), &json!([]), &json!({ "parse": [] })));
        assert!(over[3].is_null(), "{over:#?}");
        let inner = &over[1]["components"][0]["components"];
        assert!(inner[0]["content"].as_str().unwrap().starts_with("## That's a wrap!\nday ") && inner[0]["content"].as_str().unwrap().ends_with("\n-# Neon Drift · Live for 1m"), "{inner:#?}");
        assert_eq!(inner[2]["content"], "[Follow on Twitch](https://twitch.tv/me)  ·  [Follow on Kick](https://kick.com/yourname)");
        // (Discord turning the layout down: the older card goes instead, and is what's changed at the end)
        *refuse.lock().unwrap() = true;
        live("twitch", "online");
        let old = wait(5);
        assert_eq!((&old[1]["content"], &old[1]["embeds"][0]["fields"][0]["value"]), (&json!("<@&42> I'm live! Come and say hi."), &json!("Neon Drift")));
        live("twitch", "offline");
        let end = wait(6);
        assert!(end[1]["components"].is_null() && end[1]["embeds"][0]["description"].as_str().unwrap().starts_with("The stream has ended."), "{end:#?}");
        stop(&p.id);
    }

    /// A chatter from a partner's shared chat has the badges they have there, as that channel draws them, never yours;
    /// and a message's words put on Auto-Ban from the dock ban whoever sent it, and take the message down
    #[test]
    fn shared_badges_are_theirs_and_auto_ban_bans_the_sender() {
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        set_app_handler(Arc::new(move |_p: &str, _ask: Value, answer: Box<dyn FnOnce(Value) + Send>| answer(json!({ "ok": true }))));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let mut code = std::fs::read_to_string(root.join("main.js")).unwrap();
        for (was, now) in [
            ("async function helix(method, path, body, again, token, who) {", r#"const asked = [];
                async function helix(method, path, body, again, token, who) {
                const sub = (who) => ({ data: [{ set_id: "subscriber", versions: [{ id: "0", image_url_2x: who + "0" }, { id: "12", image_url_2x: who + "12" }] }] });
                if (path === "chat/badges/global") return { data: [{ set_id: "subscriber", versions: [{ id: "0", image_url_2x: "plain" }] }, { set_id: "vip", versions: [{ id: "1", image_url_2x: "vip" }] }] };
                if (path.startsWith("chat/badges?")) return sub(path.endsWith("=1") ? "mine" : "theirs");
                asked.push([method, path, body || null]); return { data: [] };"#),
            ("OmniPulse.register({", r#"OmniPulse.register({ async testBadges(tags) { await twitchBadgesRead(); badgePics({ tags }); await new Promise((r) => setTimeout(r, 50)); return badgePics({ tags }).map((b) => b.url); },
                async testDock(cmd) { const said = await dockDo(cmd); return { said, asked: asked.splice(0), terms: S().abTerms, on: S().abOn }; },"#),
            ("if (await validate(token)) return token;", "return token;"),
            ("wss://irc-ws.chat.twitch.tv:443", "ws://127.0.0.1:1/irc"),
            ("wss://eventsub.wss.twitch.tv/ws", "ws://127.0.0.1:1/events"),
        ] { assert_eq!(code.matches(was).count().min(1), 1, "{was}"); code = code.replacen(was, now, 1); }
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c" }), rt.handle().clone()).unwrap();
        let badges = |tags: Value| rt.block_on(p.call("testBadges", vec![tags])).unwrap();
        assert_eq!(badges(json!({ "room-id": "1", "badges": "subscriber/12,vip/1" })), json!(["mine12", "vip"]));
        // (a partner's: not what they have with you, and in the partner's own pictures)
        assert_eq!(badges(json!({ "room-id": "1", "source-room-id": "7", "badges": "vip/1", "source-badges": "subscriber/12" })), json!(["theirs12"]));
        assert_eq!(badges(json!({ "room-id": "1", "source-room-id": "7", "badges": "subscriber/12", "source-badges": "" })), json!([]));
        // (its own room named on a shared message: yours)
        assert_eq!(badges(json!({ "room-id": "1", "source-room-id": "1", "badges": "subscriber/0", "source-badges": "subscriber/0" })), json!(["mine0"]));

        let dock = |cmd: Value| rt.block_on(p.call("testDock", vec![cmd])).unwrap();
        let did = dock(json!({ "do": "autoban", "op": "add", "term": "buy followers", "who": { "platform": "twitch", "id": "m1", "user": "Spammer", "login": "spammer", "userId": "99" } }));
        let asked = did["asked"].as_array().unwrap();
        let of = |what: &str| asked.iter().find(|a| a[1].as_str().unwrap().starts_with(what)).unwrap_or_else(|| panic!("no {what}: {did:#?}"));
        assert!(of("moderation/chat?")[1].as_str().unwrap().contains("message_id=m1"), "{did:#?}");
        let ban = of("moderation/bans?");
        assert_eq!((&ban[0], &ban[2]["data"]["user_id"], &ban[2]["data"]["duration"]), (&json!("POST"), &json!("99"), &Value::Null));
        assert!(!ban[2]["data"]["reason"].as_str().unwrap().is_empty());
        assert_eq!((&did["terms"], &did["on"]), (&json!("buy followers"), &json!(true)));
        // (the box unticked: the words alone)
        let did = dock(json!({ "do": "autoban", "op": "add", "term": "cheap viewers" }));
        assert_eq!((&did["asked"], &did["terms"]), (&json!([]), &json!("buy followers | cheap viewers")));
        stop(&p.id);
    }

    /// Stopped (as Save restarts it): it really stops, its socket closed, though the socket held its inbox; not
    /// a second one left reading and answering chat beside the new one
    #[test]
    fn a_stopped_plugin_closes_its_sockets() {
        use futures_util::StreamExt;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let sock = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = sock.local_addr().unwrap().port();
        let closed = Arc::new(Mutex::new(false));
        let c2 = closed.clone();
        rt.spawn(async move {
            let (tcp, _) = sock.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            while let Some(Ok(m)) = ws.next().await { if m.is_close() { break; } }
            *c2.lock().unwrap() = true;
        });
        let code = format!(r#"OmniPulse.register({{ start() {{ OmniPulse.socket("ws://127.0.0.1:{port}/"); setInterval(() => {{}}, 1000); return true; }}, search() {{ return []; }}, resolve() {{ return null; }} }});"#);
        let mut k = pkg(&code);
        k.manifest.id = "test-stop".into();
        k.manifest.capabilities = vec!["sockets".into()];
        k.manifest.hosts = vec!["127.0.0.1".into()];
        start(&k, &json!({}), rt.handle().clone()).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(!*closed.lock().unwrap());
        stop("test-stop");
        let until = Instant::now() + Duration::from_secs(5);
        while !*closed.lock().unwrap() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        assert!(*closed.lock().unwrap(), "its socket stayed open after it was stopped");
    }

    /// The chatbot plugin (plugins/chatbot) against a stand-in Twitch on this PC: its chat (IRC over a
    /// WebSocket) and its events (EventSub's). A request and a command answered in chat, a follow an alert.
    #[test]
    fn the_chatbot_answers_chat_and_turns_events_into_alerts() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        // (the stand-in: one listener; /irc is chat, /events EventSub)
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let said: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let s2 = said.clone();
        rt.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let path = Arc::new(Mutex::new(String::new()));
                let p2 = path.clone();
                let ws = tokio_tungstenite::accept_hdr_async(tcp, move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| { *p2.lock().unwrap() = req.uri().path().to_string(); Ok(res) }).await.unwrap();
                let (mut w, mut r) = ws.split();
                let said = s2.clone();
                if path.lock().unwrap().as_str() == "/irc" {
                    tokio::spawn(async move {
                        while let Some(Ok(Message::Text(t))) = r.next().await {
                            for line in t.split("\r\n").filter(|l| !l.is_empty()) {
                                said.lock().unwrap().push(line.to_string());
                                if line.starts_with("JOIN") {
                                    let _ = w.send(Message::Text("@badges=;display-name=Viewer;id=m1;mod=0 :viewer!viewer@viewer.tmi.twitch.tv PRIVMSG #me :!sr dancing queen\r\n".into())).await;
                                    let _ = w.send(Message::Text("@badges=;display-name=Viewer;id=m2;mod=0 :viewer!viewer@viewer.tmi.twitch.tv PRIVMSG #me :!discord\r\nPING :tmi.twitch.tv\r\n".into())).await;
                                }
                            }
                        }
                    });
                } else {
                    let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"session_welcome"},"payload":{"session":{"id":"s1"}}}"#.into())).await;
                    let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"notification"},"payload":{"subscription":{"type":"channel.follow"},"event":{"user_name":"NewFan"}}}"#.into())).await;
                    tokio::spawn(async move { while r.next().await.is_some() {} });
                }
            }
        });
        // the app: a request answered, an alert noted
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| {
            a2.lock().unwrap().push(ask.clone());
            answer(match ask["op"].as_str() { Some("request") => json!({ "ok": true, "message": "Added \"Dancing Queen\" by ABBA." }), _ => json!({ "ok": true }) });
        }));
        // the plugin as it comes, pointed at the stand-in (its sign-in taken as good)
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("wss://irc-ws.chat.twitch.tv:443", &format!("ws://127.0.0.1:{port}/irc"))
            .replace("wss://eventsub.wss.twitch.tv/ws", &format!("ws://127.0.0.1:{port}/events"))
            .replace("if (await validate(token)) return token;", "return token;");
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "commands": "!discord = Join us: https://discord.gg/x" }), rt.handle().clone()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let done = || {
            let s = said.lock().unwrap();
            s.iter().any(|l| l.contains("PRIVMSG #me :Added \"Dancing Queen\"")) && s.iter().any(|l| l.contains("PRIVMSG #me :Join us")) && s.iter().any(|l| l.starts_with("PONG"))
                && asked.lock().unwrap().iter().any(|a| a["op"] == "alert" && a["args"][0]["user"] == "NewFan")
        };
        while !done() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let (s, a) = (said.lock().unwrap().clone(), asked.lock().unwrap().clone());
        assert!(done(), "chat said {s:#?}, the app was asked {a:#?}");
        // (the reply to the request answers its message; the request as asked)
        assert!(s.iter().any(|l| l.starts_with("@reply-parent-msg-id=m1 PRIVMSG")), "{s:#?}");
        assert!(a.iter().any(|x| x["op"] == "request" && x["args"] == json!(["Viewer", "dancing queen", "twitch"])), "{a:#?}");
        drop(p);
        stop("chatbot");
    }

    /// The chatbot with nobody signed in, only a Co-Stream guest's Twitch and a Kick channel, and `dockPast`'s answer
    fn past_chat(code: String, twitch: &str, kick: &str, want: bool, secs: u64, enough: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| {
            let past = ask["op"] == "dockPast";
            a2.lock().unwrap().push(ask);
            answer(if past { json!({ "ok": true, "want": want }) } else { json!({ "ok": true }) });
        }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "kickOn": !kick.is_empty(), "kickChannel": kick }), rt.handle().clone()).unwrap();
        let _ = rt.block_on(p.call("pastTest", vec![json!(twitch)]));
        let until = Instant::now() + Duration::from_secs(secs);
        while !enough(&asked.lock().unwrap()) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        stop(&p.id);
        drop(p);
        let a = asked.lock().unwrap().clone();
        a
    }
    /// (its code, with a way in to ask for a Twitch channel's without signing in)
    fn past_code() -> String {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        std::fs::read_to_string(root.join("main.js")).unwrap().replace("OmniPulse.register({", "OmniPulse.register({ pastTest: (c) => { twitchPast(c); return true; },")
    }

    /// Chat from before OmniPulse opened: Twitch's and Kick's given to the Chat Dock with their own times, starting
    /// nothing; and nobody asked for it when it's switched off
    #[test]
    fn chat_from_before_goes_to_the_dock_and_starts_nothing() {
        let _one = one_at_a_time();
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let h2 = hits.clone();
        std::thread::spawn(move || for s in l.incoming().flatten() {
            let (mut s, h) = (s, h2.clone());
            std::thread::spawn(move || {
                let mut b = [0u8; 4096];
                let n = s.read(&mut b).unwrap_or(0);
                let line = String::from_utf8_lossy(&b[..n]).lines().next().unwrap_or("").to_string();
                let body = if line.contains("/past/me") {
                    json!({ "messages": [
                        "@id=t2;display-name=Bea;tmi-sent-ts=2000;badges=vip/1;emotes;color=#fff :bea!bea@x PRIVMSG #me :!sr dancing queen",
                        "@id=t1;display-name=Ann;tmi-sent-ts=1000;badges :ann!ann@x PRIVMSG #me :\u{1}ACTION waves\u{1}",
                        "@msg-id=sub;tmi-sent-ts=1500 :tmi.twitch.tv USERNOTICE #me :hi", "@id=;tmi-sent-ts=1 :z!z@x PRIVMSG #me :no id"] })
                } else if line.contains("/channels/7/messages") {
                    json!({ "data": { "messages": [
                        { "id": "k1", "type": "message", "content": "gg [emote:1:KEKW]", "created_at": "2027-01-01T19:54:03Z", "sender": { "id": 5, "slug": "cy", "username": "Cy", "identity": { "color": "#0f0", "badges": [{ "type": "moderator", "text": "Moderator" }] } } },
                        { "id": "k2", "type": "celebration", "content": "subbed", "created_at": "2027-01-01T19:55:03Z", "sender": { "id": 6, "slug": "di", "username": "Di" } }] } })
                } else if line.contains("/channels/mine") { json!({ "id": 7, "user_id": 8, "chatroom": { "id": 9 } }) }
                else if line.contains("/realtime/connection") { json!({ "data": { "connections": [{ "credentials": { "url": format!("ws://127.0.0.1:{port}/none") } }] } }) } else { json!({ "data": { "token": "t" } }) }.to_string();
                h.lock().unwrap().push(line);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        });
        let code = || past_code().replace("https://recent-messages.robotty.de/api/v2/recent-messages/", &format!("http://127.0.0.1:{port}/past/"))
            .replace("https://kick.com/", &format!("http://127.0.0.1:{port}/")).replace("https://web.kick.com/", &format!("http://127.0.0.1:{port}/"));
        let given = |a: &[Value]| a.iter().filter(|x| x["op"] == "dockPast").filter_map(|x| x["args"][0].as_array().cloned()).collect::<Vec<_>>();
        let a = past_chat(code(), "#Me", "mine", true, 10, |a| given(a).len() >= 2);
        let of = |p: &str| given(&a).into_iter().find(|l| l[0]["platform"] == p).unwrap_or_else(|| panic!("{p}: {a:#?} {:#?}", hits.lock().unwrap()));
        let (t, k) = (of("twitch"), of("kick"));
        assert_eq!(t.iter().map(|m| (m["id"].as_str().unwrap(), m["user"].as_str().unwrap(), m["text"].as_str().unwrap(), m["ts"].as_u64().unwrap(), m["me"] == true)).collect::<Vec<_>>(), [("t2", "Bea", "!sr dancing queen", 2000, false), ("t1", "Ann", "waves", 1000, true)]);
        assert_eq!((k.len(), k[0]["id"].as_str(), k[0]["text"].as_str(), k[0]["badges"][0].as_str(), k[0]["ts"].as_u64()), (1, Some("k1"), Some("gg [emote:1:KEKW]"), Some("moderator"), Some(1_798_833_243_000)));
        // (an old "!sr" is only read: nothing's requested, and nothing's said as new chat)
        assert!(!a.iter().any(|x| ["request", "dockChat", "alert"].contains(&x["op"].as_str().unwrap_or(""))), "{a:#?}");
        // (switched off: nobody's asked)
        hits.lock().unwrap().clear();
        let a = past_chat(code(), "#me", "mine", false, 1, |_| false);
        assert!(given(&a).is_empty() && !hits.lock().unwrap().iter().any(|h| h.contains("/past/") || h.contains("/messages")), "{:#?}", hits.lock().unwrap());
    }

    /// The same from the real Twitch and Kick (OMNIPULSE_PAST_LIVE=<a busy public channel on both>, no sign-in)
    #[test]
    #[ignore]
    fn chat_from_before_comes_from_the_real_ones() {
        let Ok(c) = std::env::var("OMNIPULSE_PAST_LIVE") else { return };
        let _one = one_at_a_time();
        let given = |a: &[Value]| a.iter().filter(|x| x["op"] == "dockPast").filter_map(|x| x["args"][0].as_array().cloned()).collect::<Vec<_>>();
        let a = past_chat(past_code(), &c, &c, true, 20, |a| given(a).len() >= 2);
        for l in given(&a) { println!("{}: {} messages, {} without words, from {} to {}", l[0]["platform"], l.len(), l.iter().filter(|m| m["text"] == "").count(), l[0]["ts"], l[l.len() - 1]["ts"]); }
        assert_eq!(given(&a).len(), 2);
    }

    /// Channel points as the currency: Request a Song redeemed with a song is requested and kept; one without a
    /// song is given back; every redemption's cost counts towards the viewer's rank
    #[test]
    fn channel_points_pay_for_requests_and_count_for_ranks() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        rt.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let path = Arc::new(Mutex::new(String::new()));
                let p2 = path.clone();
                let ws = tokio_tungstenite::accept_hdr_async(tcp, move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| { *p2.lock().unwrap() = req.uri().path().to_string(); Ok(res) }).await.unwrap();
                let (mut w, mut r) = ws.split();
                if path.lock().unwrap().as_str() == "/irc" { tokio::spawn(async move { while r.next().await.is_some() {} }); continue; }
                let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"session_welcome"},"payload":{"session":{"id":"s1"}}}"#.into())).await;
                let red = |id: &str, input: &str, reward: &str, title: &str, cost: u32| format!(r#"{{"metadata":{{"message_type":"notification"}},"payload":{{"subscription":{{"type":"channel.channel_points_custom_reward_redemption.add"}},"event":{{"id":"{id}","user_name":"Viewer","user_id":"9","user_input":"{input}","reward":{{"id":"{reward}","title":"{title}","cost":{cost}}}}}}}}}"#);
                for m in [red("X1", "dancing queen", "R1", "Request a Song", 500), red("X2", "", "R1", "Request a Song", 500), red("X3", "", "R2", "Hydrate", 200)] { let _ = w.send(Message::Text(m.into())).await; }
                tokio::spawn(async move { while r.next().await.is_some() {} });
            }
        });
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| {
            a2.lock().unwrap().push(ask.clone());
            answer(match ask["op"].as_str() { Some("request") => json!({ "ok": true, "message": "Added \"Dancing Queen\" by ABBA." }), _ => json!({ "ok": true }) });
        }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("wss://irc-ws.chat.twitch.tv:443", &format!("ws://127.0.0.1:{port}/irc"))
            .replace("wss://eventsub.wss.twitch.tv/ws", &format!("ws://127.0.0.1:{port}/events"))
            .replace("if (await validate(token)) return token;", "return token;")
            .replace(r#"await helix("PATCH", "channel_points/custom_rewards/redemptions?broadcaster_id=" + S().userId + "&reward_id=" + encodeURIComponent(rewardId) + "&id=" + encodeURIComponent(redemptionId), { status: ok ? "FULFILLED" : "CANCELED" });"#,
                r#"await OmniPulse.app.say("settle " + rewardId + " " + redemptionId + " " + (ok ? "FULFILLED" : "CANCELED"));"#);
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "pointsOn": true, "pointsCurrency": "channel", "srRewardTwitch": "R1", "srCost": 500 }), rt.handle().clone()).unwrap();
        let said = |a: &[Value], s: &str| a.iter().any(|x| x["op"] == "say" && x["args"][0] == s);
        let spent = |a: &[Value]| a.iter().rev().find(|x| x["op"] == "saveSettings" && x["args"][0]["spent"].is_object()).map(|x| x["args"][0]["spent"]["viewer"].clone()).unwrap_or(Value::Null);
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            let a = asked.lock().unwrap().clone();
            if (said(&a, "settle R1 X1 FULFILLED") && said(&a, "settle R1 X2 CANCELED") && spent(&a) == json!(700)) || Instant::now() > until { break; }
            std::thread::sleep(Duration::from_millis(50));
        }
        let a = asked.lock().unwrap().clone();
        // (the song asked for once, and kept; the empty one given back; the other reward left alone)
        assert_eq!(a.iter().filter(|x| x["op"] == "request").count(), 1, "{a:#?}");
        assert!(a.iter().any(|x| x["op"] == "request" && x["args"] == json!(["Viewer", "dancing queen", "twitch"])), "{a:#?}");
        assert!(said(&a, "settle R1 X1 FULFILLED") && said(&a, "settle R1 X2 CANCELED") && !a.iter().any(|x| x["op"] == "say" && x["args"][0].as_str().is_some_and(|s| s.contains("X3"))), "{a:#?}");
        // (the kept ones counted for the rank: 500 + 200; the one given back not)
        assert_eq!(spent(&a), json!(700), "{a:#?}");
        drop(p);
        stop("chatbot");
    }

    /// Mod View watching a multi-streamer on Twitch and Kick at once, as one chat: both platforms' messages
    /// come in; you're a moderator on Kick but not on Twitch, so Twitch's moderation is refused, by name, and
    /// Kick's goes through
    #[test]
    fn mod_suite_watches_both_platforms_and_names_where_youre_not_a_mod() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let web = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let sock = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let (wp, sp) = (web.local_addr().unwrap().port(), sock.local_addr().unwrap().port());
        let called: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let c2 = called.clone();
        // (the web side: Twitch's API (bans refused: not a moderator there), Kick's channel, your badges in it, its chat's address)
        rt.spawn(async move {
            while let Ok((mut tcp, _)) = web.accept().await {
                let called = c2.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let n = tcp.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 { break; }
                        buf.extend_from_slice(&chunk[..n]);
                        let text = String::from_utf8_lossy(&buf).to_string();
                        if let Some(at) = text.find("\r\n\r\n") {
                            let len = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            if buf.len() >= at + 4 + len { break; }
                        }
                    }
                    let text = String::from_utf8_lossy(&buf).to_string();
                    let line = text.lines().next().unwrap_or("").to_string();
                    called.lock().unwrap().push(line.split(' ').take(2).collect::<Vec<_>>().join(" "));
                    let (status, answer) = if line.contains("/helix/moderation/bans") { ("403 Forbidden", json!({ "message": "The user is not a moderator" })) }
                        else if line.contains("/helix/users") { ("200 OK", json!({ "data": [{ "id": "55", "display_name": "Chan" }] })) }
                        else if line.contains("/helix/") { ("200 OK", json!({ "data": [] })) }
                        else if line.contains("/v2/channels/chan/users/") { ("200 OK", json!({ "username": "me2", "badges": [{ "type": "moderator", "text": "Moderator" }] })) }
                        else if line.contains("/v2/channels/") { ("200 OK", json!({ "id": 5, "user_id": 7, "chatroom": { "id": 9 }, "user": { "username": "Chan" }, "livestream": { "viewer_count": 12, "session_title": "Live" } })) }
                        else if line.contains("/realtime/connection") { ("200 OK", json!({ "data": { "connections": [{ "credentials": { "url": format!("ws://127.0.0.1:{sp}/kick") }, "provider": "centrifugo" }] } })) }
                        else if line.contains("/realtime/auth/connection") { ("200 OK", json!({ "data": { "token": "guest" } })) }
                        else { ("200 OK", json!({})) };
                    let b = answer.to_string();
                    let _ = tcp.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()).as_bytes()).await;
                });
            }
        });
        // (the sockets: Twitch's chat (you're not a moderator: USERSTATE mod=0), EventSub's welcome, Kick's chat)
        rt.spawn(async move {
            while let Ok((tcp, _)) = sock.accept().await {
                tokio::spawn(async move {
                    let path = Arc::new(Mutex::new(String::new()));
                    let p2 = path.clone();
                    let ws = tokio_tungstenite::accept_hdr_async(tcp, move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| { *p2.lock().unwrap() = req.uri().path().to_string(); Ok(res) }).await.unwrap();
                    let (mut w, mut r) = ws.split();
                    let path = path.lock().unwrap().clone();
                    if path == "/events" { let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"session_welcome"},"payload":{"session":{"id":"s1"}}}"#.into())).await; while r.next().await.is_some() {} return; }
                    while let Some(Ok(Message::Text(t))) = r.next().await {
                        for line in t.split(|c| c == '\n' || c == '\r').filter(|l| !l.is_empty()) {
                            if path == "/irc" && line.starts_with("JOIN #chan") {
                                for l in [":me!me@me.tmi.twitch.tv JOIN #chan", "@badges=;mod=0 :tmi.twitch.tv USERSTATE #chan", "@id=m1;user-id=9;display-name=Viewer;badges= :viewer!viewer@viewer.tmi.twitch.tv PRIVMSG #chan :hello from twitch"] {
                                    let _ = w.send(Message::Text(format!("{l}\r\n").into())).await;
                                }
                            }
                            if path == "/kick" {
                                let m: Value = serde_json::from_str(line).unwrap_or(Value::Null);
                                if m["connect"].is_object() { let _ = w.send(Message::Text(r#"{"id":1,"connect":{"client":"c","ttl":2700,"ping":25}}"#.into())).await; }
                                if m["subscribe"].is_object() {
                                    let d = json!({ "id": "k1", "content": "hello from kick", "sender": { "id": 42, "username": "KickFan", "slug": "kickfan", "identity": { "badges": [] } } });
                                    let msg = json!({ "push": { "channel": "chatrooms.9.v2", "pub": { "data": { "event": "App\\Events\\ChatMessageEvent", "data": d.to_string() } } } });
                                    let _ = w.send(Message::Text(msg.to_string().into())).await;
                                }
                            }
                        }
                    }
                });
            }
        });
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/modsuite");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("wss://irc-ws.chat.twitch.tv:443", &format!("ws://127.0.0.1:{sp}/irc"))
            .replace("wss://eventsub.wss.twitch.tv/ws", &format!("ws://127.0.0.1:{sp}/events"))
            .replace("https://api.twitch.tv/helix/", &format!("http://127.0.0.1:{wp}/helix/"))
            .replace("https://kick.com/api/v2/", &format!("http://127.0.0.1:{wp}/v2/"))
            .replace("https://web.kick.com/api/v1/realtime/", &format!("http://127.0.0.1:{wp}/realtime/"))
            .replace("https://api.kick.com/public/", &format!("http://127.0.0.1:{wp}/"))
            .replace("(await validate(S().token))", "true");
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "kickToken": "kt", "kickLogin": "me2", "kickUserId": "8", "watched": { "twitch": "chan", "kick": "chan" } }), rt.handle().clone()).unwrap();
        let chat = |a: &[Value], plat: &str, text: &str| a.iter().any(|x| x["op"] == "modChat" && x["args"][0]["platform"] == plat && x["args"][0]["text"] == text);
        let can = |a: &[Value]| a.iter().rev().find(|x| x["op"] == "modState").map(|x| x["args"][0]["can"].clone()).unwrap_or(Value::Null);
        let until = Instant::now() + Duration::from_secs(12);
        loop {
            let a = asked.lock().unwrap().clone();
            if (chat(&a, "twitch", "hello from twitch") && chat(&a, "kick", "hello from kick") && can(&a) == json!({ "twitch": false, "kick": true })) || Instant::now() > until { break; }
            std::thread::sleep(Duration::from_millis(50));
        }
        let a = asked.lock().unwrap().clone();
        // (both chats, as one; whose moderator you are, each platform's own)
        assert!(chat(&a, "twitch", "hello from twitch") && chat(&a, "kick", "hello from kick"), "{a:#?}");
        assert_eq!(can(&a), json!({ "twitch": false, "kick": true }), "{a:#?}");
        let w = a.iter().rev().find(|x| x["op"] == "modState").map(|x| x["args"][0]["watching"].clone()).unwrap();
        assert_eq!((w["twitch"]["login"].as_str(), w["kick"]["login"].as_str(), w["kick"]["live"].as_bool()), (Some("chan"), Some("chan"), Some(true)), "{w:#?}");
        // (you were told, naming the platform)
        assert!(a.iter().any(|x| x["op"] == "modChat" && x["args"][0]["notice"].as_str().is_some_and(|n| n.contains("not a moderator") && n.contains("Twitch chat"))), "{a:#?}");
        // (a ban on Twitch: refused here, by name, without asking Twitch; on Kick: done)
        let twitch = rt.block_on(p.call("do", vec![json!({ "do": "ban", "platform": "twitch", "userId": "9", "user": "Viewer" })]));
        let e = twitch.expect_err("not a moderator on Twitch");
        assert!(e.contains("not a moderator") && e.contains("Twitch"), "{e}");
        assert!(!called.lock().unwrap().iter().any(|c| c.contains("/helix/moderation/bans")), "{:?}", called.lock().unwrap());
        let kick = rt.block_on(p.call("do", vec![json!({ "do": "ban", "platform": "kick", "userId": "42", "user": "KickFan" })])).unwrap();
        assert_eq!(kick, json!("Banned KickFan on Kick."));
        assert!(called.lock().unwrap().iter().any(|c| c == "POST /v1/moderation/bans"), "{:?}", called.lock().unwrap());
        drop(p);
        stop("modsuite");
    }

    /// Twitch shows as connected as soon as its chat welcomes the chatbot (001), with no message in chat yet;
    /// and with a bot account too, which has its own connection
    #[test]
    fn the_chatbot_is_connected_before_anyone_chats() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        rt.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let Ok(ws) = tokio_tungstenite::accept_async(tcp).await else { continue };
                let (mut w, mut r) = ws.split();
                tokio::spawn(async move {
                    while let Some(Ok(Message::Text(t))) = r.next().await {
                        for line in t.split("\r\n").filter(|l| !l.is_empty()) {
                            let nick = line.strip_prefix("NICK ").map(String::from);
                            if let Some(n) = nick {
                                let _ = w.send(Message::Text(format!(":tmi.twitch.tv CAP * ACK :twitch.tv/tags twitch.tv/commands\r\n:tmi.twitch.tv 001 {n} :Welcome, GLHF!\r\n:tmi.twitch.tv 002 {n} :Your host is tmi.twitch.tv\r\n").into())).await;
                            }
                            if let Some(ch) = line.strip_prefix("JOIN ") { let _ = w.send(Message::Text(format!(":me!me@me.tmi.twitch.tv JOIN {ch}\r\n@emote-only=0 :tmi.twitch.tv ROOMSTATE {ch}\r\n").into())).await; }
                        }
                    }
                });
            }
        });
        set_app_handler(Arc::new(move |_p: &str, _ask: Value, answer: Box<dyn FnOnce(Value) + Send>| answer(json!({ "ok": true }))));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("wss://irc-ws.chat.twitch.tv:443", &format!("ws://127.0.0.1:{port}/irc"))
            .replace("wss://eventsub.wss.twitch.tv/ws", &format!("ws://127.0.0.1:{port}/events"))
            .replace("if (await validate(token)) return token;", "return token;");
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "botToken": "b", "botLogin": "mybot" }), rt.handle().clone()).unwrap();
        let until = Instant::now() + Duration::from_secs(8);
        let mut st = Value::Null;
        while Instant::now() < until {
            st = rt.block_on(p.call("status", vec![])).unwrap_or(Value::Null);
            if st["twitch"]["up"] == true { break; }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(st["twitch"]["up"], true, "{st:#}");
        // (and it stays connected: a second look, a few seconds on)
        std::thread::sleep(Duration::from_secs(3));
        let st = rt.block_on(p.call("status", vec![])).unwrap_or(Value::Null);
        assert_eq!(st["twitch"]["up"], true, "{st:#}");
        drop(p);
        stop("chatbot");
    }

    /// The chatbot's sign-in to OBS (its script's own SHA-256 and base64), as OBS works it out
    #[test]
    fn the_chatbot_signs_in_to_obs_as_obs_expects() {
        let _one = one_at_a_time();
        use base64::Engine;
        use sha2::Digest;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap();
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({}), rt.handle().clone()).unwrap();
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        for (pw, salt, ch) in [("hunter2", "lM1GncleQOaCu9lT1yeUZhFYnqhsLLP1G5lAGo3ixaI=", "+IxH4CnCiqpX1rM9scsNynZzbOe4KhDeYcTNS3PDaeY="), ("", "a", "b"), ("p\u{e4}ss w\u{f6}rd \u{1f3b5}", "salt", "challenge")] {
            let secret = b64(&sha2::Sha256::digest(format!("{pw}{salt}").as_bytes()));
            let want = b64(&sha2::Sha256::digest(format!("{secret}{ch}").as_bytes()));
            let got = rt.block_on(p.call("obsAuth", vec![json!(pw), json!(salt), json!(ch)])).unwrap();
            assert_eq!(got, json!(want), "{pw:?}");
        }
        drop(p);
        stop("chatbot");
    }

    /// The chatbot and OBS (a stand-in obs-websocket 5 on this PC): signed in with its password, a scene
    /// change in OBS starting an action, whose steps switch the scene and set a text source
    #[test]
    fn the_chatbot_works_obs() {
        let _one = one_at_a_time();
        use base64::Engine;
        use futures_util::{SinkExt, StreamExt};
        use sha2::Digest;
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let b64 = |b: &[u8]| base64::engine::general_purpose::STANDARD.encode(b);
        let secret = b64(&sha2::Sha256::digest(b"pw123salty"));
        let want = b64(&sha2::Sha256::digest(format!("{secret}chally").as_bytes()));
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        let want2 = want.clone();
        rt.spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let (mut w, mut r) = ws.split();
            let _ = w.send(Message::Text(r#"{"op":0,"d":{"obsWebSocketVersion":"5.0.0","rpcVersion":1,"authentication":{"salt":"salty","challenge":"chally"}}}"#.into())).await;
            while let Some(Ok(Message::Text(t))) = r.next().await {
                let m: Value = serde_json::from_str(&t).unwrap();
                a2.lock().unwrap().push(m.clone());
                if m["op"] == 1 {
                    if m["d"]["authentication"] != json!(want2) { let _ = w.close().await; return; }
                    let _ = w.send(Message::Text(r#"{"op":2,"d":{"negotiatedRpcVersion":1}}"#.into())).await;
                    let _ = w.send(Message::Text(r#"{"op":5,"d":{"eventType":"CurrentProgramSceneChanged","eventIntent":4,"eventData":{"sceneName":"Starting Soon"}}}"#.into())).await;
                } else if m["op"] == 6 {
                    let back = json!({ "op": 7, "d": { "requestType": m["d"]["requestType"], "requestId": m["d"]["requestId"], "requestStatus": { "result": true, "code": 100 }, "responseData": {} } });
                    let _ = w.send(Message::Text(back.to_string().into())).await;
                }
            }
        });
        set_app_handler(Arc::new(|_p: &str, _ask: Value, answer: Box<dyn FnOnce(Value) + Send>| answer(json!({ "ok": true }))));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap();
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let t = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::TRIGGERS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let st = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::STEPS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let actions = json!([
            { "name": "Going Live", "on": true, "trigger": t("obs", json!({ "when": "scene", "scene": "starting soon" })), "steps": [
                st("obstext", json!({ "source": "Banner", "text": "Live from %scene%" })),
                st("obsscene", json!({ "scene": "Main" })),
            ] },
            { "name": "Other Scene", "on": true, "trigger": t("obs", json!({ "when": "scene", "scene": "Ending" })), "steps": [st("obsscene", json!({ "scene": "Never" }))] },
            // (a reward by its id, on Twitch or Kick: a filter switched on, and on again a moment later, as Move Value
            // filters are played forwards then back)
            { "name": "Big Brain", "on": true, "trigger": t("event", json!({ "event": "reward", "reward": "Big Brain Time", "rewardid": "KICK1, twitch-2" })), "steps": [
                st("obsfilter", json!({ "source": "Big Cam", "filter": "Fisheye Toggle", "what": "on" })),
                st("wait", json!({ "seconds": 1 })),
                st("obsfilter", json!({ "source": "Big Cam", "filter": "Fisheye Toggle", "what": "on" })),
            ] },
        ]);
        let p = start(&pkg, &json!({ "obsOn": true, "obsAddress": format!("127.0.0.1:{port}"), "obsPassword": "pw123", "actions": actions }), rt.handle().clone()).unwrap();
        let req = |a: &[Value], kind: &str| a.iter().find(|x| x["op"] == 6 && x["d"]["requestType"] == kind).cloned();
        let until = Instant::now() + Duration::from_secs(10);
        while req(&asked.lock().unwrap(), "SetCurrentProgramScene").is_none() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let a = asked.lock().unwrap().clone();
        assert_eq!(a.first().map(|x| x["d"]["authentication"].clone()), Some(json!(want)), "{a:#?}");
        assert_eq!(req(&a, "SetInputSettings").map(|x| x["d"]["requestData"].clone()), Some(json!({ "inputName": "Banner", "inputSettings": { "text": "Live from Starting Soon" } })), "{a:#?}");
        assert_eq!(req(&a, "SetCurrentProgramScene").map(|x| x["d"]["requestData"]["sceneName"].clone()), Some(json!("Main")), "{a:#?}");
        assert!(!a.iter().any(|x| x["d"]["requestData"]["sceneName"] == "Never"), "{a:#?}");
        // (that reward run again from the feed: its action's found by the reward's id; another reward's isn't)
        let again = |id: &str| rt.block_on(p.call("dock", vec![json!({ "do": "rerun", "event": { "type": "reward", "user": "Bree", "reward": "Big Brain Time", "rewardId": id, "platform": "twitch", "chatbot": true } })])).unwrap().to_string();
        assert!(again("someone-elses").contains("No actions are set"));
        assert!(again("twitch-2").contains("Ran 1 action"));
        let filters = || asked.lock().unwrap().iter().filter(|x| x["op"] == 6 && x["d"]["requestType"] == "SetSourceFilterEnabled").map(|x| x["d"]["requestData"].clone()).collect::<Vec<_>>();
        let until = Instant::now() + Duration::from_secs(8);
        while filters().len() < 2 && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        assert_eq!(filters(), vec![json!({ "sourceName": "Big Cam", "filterName": "Fisheye Toggle", "filterEnabled": true }); 2]);
        drop(p);
        stop("chatbot");
    }

    /// Smart Scenes, with a stand-in OBS: which scene a category goes to; then one pressed by an action's step, by the
    /// overlay and by its name, going to the usual scene, or the one used last, when the category has none
    #[test]
    fn the_chatbot_switches_to_the_scene_for_a_game() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let went: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let w2 = went.clone();
        rt.spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let (mut w, mut r) = tokio_tungstenite::accept_async(tcp).await.unwrap().split();
            let _ = w.send(Message::Text(r#"{"op":0,"d":{"obsWebSocketVersion":"5.0.0","rpcVersion":1}}"#.into())).await;
            while let Some(Ok(Message::Text(t))) = r.next().await {
                let m: Value = serde_json::from_str(&t).unwrap();
                let (kind, id) = (m["d"]["requestType"].as_str().unwrap_or("").to_string(), m["d"]["requestId"].clone());
                let back = if m["op"] == 1 { json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } }) } else {
                    let now = w2.lock().unwrap().last().cloned().unwrap_or("Starting".into());
                    let data = match kind.as_str() {
                        "GetSceneList" => json!({ "currentProgramSceneName": now, "scenes": (["BRB", "Apex | Gameplay", "Gameplay", "Starting"].map(|n| json!({ "sceneName": n }))) }),
                        "GetCurrentProgramScene" => json!({ "currentProgramSceneName": now }),
                        _ => json!({}),
                    };
                    if kind == "SetCurrentProgramScene" { w2.lock().unwrap().push(m["d"]["requestData"]["sceneName"].as_str().unwrap_or("").to_string()); }
                    json!({ "op": 7, "d": { "requestType": kind, "requestId": id, "requestStatus": { "result": true, "code": 100 }, "responseData": data } })
                };
                let _ = w.send(Message::Text(back.to_string().into())).await;
            }
        });
        set_app_handler(Arc::new(|_p: &str, _ask: Value, answer: Box<dyn FnOnce(Value) + Send>| answer(json!({ "ok": true }))));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let one = json!({ "id": "s1", "name": "Gameplay", "other": "usual", "scene": "Gameplay", "scenes": [{ "game": "Apex Legends", "scene": "Apex   Gameplay" }] });
        let two = json!({ "id": "s2", "name": "Break", "other": "last", "scene": "", "scenes": [{ "game": "Rust", "scene": "BRB" }] });
        let mut step = crate::flows::defaults(crate::flows::STEPS, "smartscene");
        step["name"] = json!("gameplay");
        let actions = json!([{ "name": "Go", "on": true, "trigger": crate::flows::defaults(crate::flows::TRIGGERS, "command"), "steps": [step] }]);
        let p = start(&pkg, &json!({ "obsOn": true, "obsAddress": format!("127.0.0.1:{port}"), "smartScenes": json!([one, two]).to_string(), "actions": actions }), rt.handle().clone()).unwrap();
        let until = Instant::now() + Duration::from_secs(10);
        let mut state = Value::Null;
        while state["scenes"].as_array().is_none_or(|a| a.is_empty()) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); state = rt.block_on(p.call("status", vec![])).unwrap()["obs"].clone(); }
        assert_eq!(state["state"], "connected", "{state}");

        // where each category goes: its own scene, else the usual one or the last
        let to = |b: &Value, games: Value, last: &str| rt.block_on(p.call("smartWhere", vec![b.clone(), games, json!(last)])).unwrap()["scene"].as_str().unwrap_or("").to_string();
        assert_eq!(to(&one, json!(["apex legends"]), "BRB"), "Apex   Gameplay");
        assert_eq!(to(&one, json!(["Hades II", "Apex Legends"]), ""), "Apex   Gameplay", "Kick's category, when Twitch's has none");
        assert_eq!(to(&one, json!(["Hades II"]), "BRB"), "Gameplay");
        assert_eq!((to(&two, json!([]), "BRB").as_str(), to(&two, json!([]), "").as_str()), ("BRB", ""));

        // (not signed in, so no category: the usual one; from an action's step, then the overlay's button)
        rt.block_on(p.call("runAction", vec![json!("Go")])).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while went.lock().unwrap().is_empty() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        assert_eq!(rt.block_on(p.call("overlayDo", vec![json!("smart:s1"), json!("")])).unwrap(), json!("Switched to Gameplay."));
        assert_eq!(*went.lock().unwrap(), ["Gameplay", "Gameplay"]);
        // nothing usual and none used yet: said, and nothing's switched
        let no = rt.block_on(p.call("smartScene", vec![json!("Break")])).unwrap_err();
        assert!(no.contains("Break has no usual scene"), "{no}");
        assert_eq!(went.lock().unwrap().len(), 2);
        drop(p);
        stop("chatbot");
    }

    /// Wave Link 3 (a made-up one): found on the port the app reads, opened with Stream Deck's Origin, its
    /// channels read, then Connected's action changing a channel in one mix and muting a microphone
    #[test]
    fn the_chatbot_works_wave_link() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let origin: Arc<Mutex<String>> = Arc::new(Mutex::new(String::new()));
        let (a2, o2) = (asked.clone(), origin.clone());
        rt.spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_hdr_async(tcp, move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| {
                *o2.lock().unwrap() = req.headers().get("Origin").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                Ok(res)
            }).await.unwrap();
            let (mut w, mut r) = ws.split();
            while let Some(Ok(Message::Text(t))) = r.next().await {
                let m: Value = serde_json::from_str(&t).unwrap();
                a2.lock().unwrap().push(m.clone());
                let result = match m["method"].as_str().unwrap_or("") {
                    "getApplicationInfo" => json!({ "appID": "EWL", "name": "Wave Link", "interfaceRevision": 1 }),
                    "getChannels" => json!({ "channels": [{ "id": "ch-music", "name": "Music", "isMuted": false, "level": 0.8, "mixes": [{ "mixId": "mx-stream", "isMuted": false, "level": 0.6 }] }] }),
                    "getMixes" => json!({ "mixes": [{ "id": "mx-stream", "name": "Stream Mix", "isMuted": false, "level": 1.0 }, { "id": "mx-me", "name": "Personal Mix", "isMuted": false, "level": 1.0 }] }),
                    "getInputDevices" => json!({ "inputDevices": [{ "id": "dev-wave", "name": "Wave:3", "inputs": [{ "id": "in-1", "name": "Wave:3 Mic", "isMuted": false }] }] }),
                    "getOutputDevices" => json!({ "mainOutput": { "outputDeviceId": "od-1", "outputId": "o-1" }, "outputDevices": [{ "id": "od-1", "name": "Headphones", "outputs": [{ "id": "o-1", "name": "Headphones", "mixId": "mx-me", "level": 1.0, "isMuted": false }] }] }),
                    _ => json!({}),
                };
                let _ = w.send(Message::Text(json!({ "id": m["id"], "jsonrpc": "2.0", "result": result }).to_string().into())).await;
            }
        });
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| answer(if ask["op"] == "waveLinkPort" { json!({ "port": port }) } else { json!({ "ok": true }) })));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let t = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::TRIGGERS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let st = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::STEPS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let actions = json!([
            { "name": "Quieter on Stream", "on": true, "trigger": t("wavelink", json!({ "when": "connected" })), "steps": [
                st("wlchannel", json!({ "channel": "music", "what": "volume", "value": "-10", "mix": "Stream Mix" })),
                st("wlinput", json!({ "input": "Wave:3 Mic", "what": "toggle" })),
                st("wlmonitor", json!({ "what": "toggle", "mix": "personal mix", "mix2": "Stream Mix" })),
            ] },
        ]);
        let p = start(&pkg, &json!({ "wlOn": true, "actions": actions }), rt.handle().clone()).unwrap();
        let sent = |method: &str| asked.lock().unwrap().iter().find(|x| x["method"] == method).cloned();
        let until = Instant::now() + Duration::from_secs(10);
        while sent("setOutputDevice").is_none() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let a = asked.lock().unwrap().clone();
        assert_eq!(*origin.lock().unwrap(), "streamdeck://");
        assert_eq!(a.first().map(|x| x["method"].clone()), Some(json!("getApplicationInfo")), "{a:#?}");
        assert_eq!(sent("setChannel").map(|x| x["params"].clone()), Some(json!({ "id": "ch-music", "mixes": [{ "mixId": "mx-stream", "level": 0.5 }] })), "{a:#?}");
        assert_eq!(sent("setInputDevice").map(|x| x["params"].clone()), Some(json!({ "id": "dev-wave", "inputs": [{ "id": "in-1", "isMuted": true }] })), "{a:#?}");
        // (your headphones swapped from the Personal Mix to the Stream Mix; asked for the app you're in)
        assert_eq!(sent("setOutputDevice").map(|x| x["params"].clone()), Some(json!({ "outputDevice": { "id": "od-1", "outputs": [{ "id": "o-1", "mixId": "mx-stream" }] } })), "{a:#?}");
        assert_eq!(sent("setSubscription").map(|x| x["params"].clone()), Some(json!({ "focusedAppChanged": { "isEnabled": true } })), "{a:#?}");
        assert!(a.iter().all(|x| x["jsonrpc"] == "2.0"), "{a:#?}");
        drop(p);
        stop("chatbot");
    }

    /// The chatbot reading a real Kick channel's chat (OMNIPULSE_KICK_LIVE=<channel>; nothing's sent, no
    /// sign-in): messages taken in as chat, an action run for each
    #[test]
    #[ignore]
    fn the_chatbot_reads_real_kick() {
        let Ok(channel) = std::env::var("OMNIPULSE_KICK_LIVE") else { return };
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let t = crate::flows::defaults(crate::flows::TRIGGERS, "message");
        let mut t = t; t["match"] = json!("regex"); t["text"] = json!("."); t["from"] = json!("kick");
        let mut st = crate::flows::defaults(crate::flows::STEPS, "status"); st["text"] = json!("%user%: %message%");
        let p = start(&pkg, &json!({ "kickOn": true, "kickChannel": channel, "actions": [{ "name": "Seen", "on": true, "trigger": t, "steps": [st] }] }), rt.handle().clone()).unwrap();
        let until = Instant::now() + Duration::from_secs(30);
        let said = || asked.lock().unwrap().iter().filter(|a| a["op"] == "say").map(|a| a["args"][0].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
        while said().len() < 5 && Instant::now() < until { std::thread::sleep(Duration::from_millis(200)); }
        let s = said();
        println!("{} messages: {:#?}", s.len(), s.iter().take(5).collect::<Vec<_>>());
        assert!(s.len() >= 5, "{s:#?}");
        drop(p);
        stop("chatbot");
    }

    /// A program starting (the app tells the chatbot its name): its action runs, the name compared as Task
    /// Manager's (any case, with or without .exe or its folder)
    #[test]
    fn a_program_starting_runs_its_action() {
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let mut t = crate::flows::defaults(crate::flows::TRIGGERS, "process"); t["name"] = json!("destiny2");
        let mut st = crate::flows::defaults(crate::flows::STEPS, "status"); st["text"] = json!("Started %process%");
        let p = start(&pkg, &json!({ "actions": [{ "name": "Game", "on": true, "trigger": t, "steps": [st] }] }), rt.handle().clone()).unwrap();
        rt.block_on(p.call("appEvent", vec![json!("process"), json!({ "name": "Destiny2.exe", "path": "C:/Games/Destiny2.exe" })])).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        let said = || asked.lock().unwrap().iter().any(|a| a["op"] == "say" && a["args"][0].as_str().is_some_and(|s| s.contains("Started")));
        while !said() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let a = asked.lock().unwrap().clone();
        stop(&p.id);
        assert!(said(), "{a:#?}");
    }

    /// The test chat: off, a command's steps only described; Run for Real, they run (an alert shown), its reply
    /// still kept to the test chat, and a ban on the one trying it still only described
    #[test]
    fn chat_games_plays_pinball_as_a_round() {
        // (the Up Next screen, then the round: the app told to start the game; the page's report ends it, won by the
        // top flipper; and the points games' pictures sent with the Suite's state)
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "gamesIntro": 1, "gamesPinball": true, "gamesTalk": "none", "gamesRules_pinball": "Flip it!" }), rt.handle().clone()).unwrap();
        let last_games = |asked: &Arc<Mutex<Vec<Value>>>| asked.lock().unwrap().iter().rev().find(|a| a["op"] == "suiteWidget").map(|a| a["args"][0].clone()).unwrap_or(Value::Null);
        let said = rt.block_on(p.call("suiteTest", vec![json!("gamespinball")])).unwrap();
        assert!(said.as_str().unwrap_or("").contains("Up Next"), "{said}");
        std::thread::sleep(Duration::from_millis(400));
        let st = last_games(&asked);
        assert_eq!(st["games"]["intro"]["kind"], json!("pinball"), "{st:#}");
        assert_eq!(st["games"]["intro"]["rules"], json!("Flip it!"));
        std::thread::sleep(Duration::from_millis(1200));
        assert!(asked.lock().unwrap().iter().any(|a| a["op"] == "gamePoke" && a["args"][0]["game"] == "pinball" && a["args"][0]["what"] == "round"), "{:#?}", asked.lock().unwrap().iter().map(|a| a["op"].clone()).collect::<Vec<_>>());
        assert_eq!(last_games(&asked)["games"]["round"]["big"], json!(true));
        let players = json!([{ "user": "Moth_Lamp", "login": "moth_lamp" }, { "user": "PixelPanda", "login": "pixelpanda" }]);
        rt.block_on(p.call("dock", vec![json!({ "do": "pinball", "ev": "over", "id": "g1", "players": players, "score": 1000, "share": 500, "prize": 0, "top": "Moth_Lamp", "say": true })])).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let st = last_games(&asked);
        assert!(st["games"]["round"].is_null(), "{st:#}");
        assert_eq!(st["games"]["done"]["winner"], json!("Moth_Lamp"));
        assert_eq!(st["games"]["done"]["answer"], json!("2 players shared 1,000: 500 each"));
        let fx = rt.block_on(p.call("suiteTest", vec![json!("fxall")])).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let st = last_games(&asked);
        stop(&p.id);
        assert_eq!(st["fx"]["list"].as_array().map(|l| l.len()), Some(5), "{fx} {st:#}");
        assert_eq!(st["fx"]["list"][0]["kind"], json!("slots"));
    }

    #[test]
    fn chat_games_plays_plunge_and_pancake_as_rounds() {
        // (Plunge It!: poked, its page's report ends it, the top plunger wins; Pancake Tower: the loser named, the rest share)
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "gamesIntro": 0, "gamesPlunge": true, "gamesPancake": true, "gamesTalk": "none", "gamesPlungeClog": "evil", "gamesTitle_pancake": "Stack Attack" }), rt.handle().clone()).unwrap();
        let last_games = |asked: &Arc<Mutex<Vec<Value>>>| asked.lock().unwrap().iter().rev().find(|a| a["op"] == "suiteWidget").map(|a| a["args"][0].clone()).unwrap_or(Value::Null);
        rt.block_on(p.call("suiteTest", vec![json!("gamesplunge")])).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert!(asked.lock().unwrap().iter().any(|a| a["op"] == "gamePoke" && a["args"][0]["game"] == "plunge" && a["args"][0]["what"] == "round"));
        let st = last_games(&asked);
        assert_eq!(st["games"]["play"]["plunge"]["clog"], json!("evil"), "{st:#}");
        assert_eq!(st["games"]["titles"]["pancake"], json!("Stack Attack"));
        let players = json!([{ "user": "Moth_Lamp", "login": "moth_lamp" }, { "user": "PixelPanda", "login": "pixelpanda" }]);
        rt.block_on(p.call("dock", vec![json!({ "do": "plunge", "ev": "over", "id": "p1", "won": true, "winner": "Moth_Lamp", "players": players, "text": "Clog cleared!" })])).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let st = last_games(&asked);
        assert!(st["games"]["round"].is_null(), "{st:#}");
        assert_eq!(st["games"]["done"]["winner"], json!("Moth_Lamp"));
        assert_eq!(st["games"]["done"]["head"], json!("Clog cleared! Moth_Lamp plunged the most!"));
        rt.block_on(p.call("suiteTest", vec![json!("gamespancake")])).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(last_games(&asked)["games"]["round"]["name"], json!("Stack Attack"));
        rt.block_on(p.call("dock", vec![json!({ "do": "pancake", "ev": "over", "id": "k1", "loser": "Moth_Lamp", "text": "Moth_Lamp tumbled the tower!", "players": [{ "user": "PixelPanda", "login": "pixelpanda" }, { "user": "Moth_Lamp", "login": "moth_lamp" }, { "user": "NoodleKing", "login": "noodleking" }] })])).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let st = last_games(&asked);
        stop(&p.id);
        // (the loser gets nothing, the other two share the pot: no winner of the round)
        assert_eq!(st["games"]["done"]["winner"], json!(""), "{st:#}");
        assert_eq!(st["games"]["done"]["head"], json!("Moth_Lamp tumbled the tower!"));
        assert_eq!(st["games"]["done"]["answer"], json!("2 players share it."));
    }

    /// Set the Category on both: with no Kick signed in, Twitch is still set and the steps after still run; with
    /// neither able to, it stops there. And Category Switching's search answers with what Twitch has
    /// The Desk Pet's told of a ban and of a timeout, on your own channel only, and never who it was
    #[test]
    fn the_pet_hears_of_a_ban_but_not_whose() {
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let whole = std::fs::read_to_string(root.join("main.js")).unwrap();
        let head = "function suiteTest(kind) {";
        assert!(whole.contains(head));
        let code = whole.replace(head, &format!(r##"{head}
  if (kind === "t-timeout") {{ onChat({{ command: "CLEARCHAT", channel: "#me", text: "somebodyrude", tags: {{ "ban-duration": "600" }} }}); return ""; }}
  if (kind === "t-ban") {{ onChat({{ command: "CLEARCHAT", channel: "#me", text: "somebodyrude", tags: {{}} }}); return ""; }}
  if (kind === "t-other") {{ onChat({{ command: "CLEARCHAT", channel: "#them", text: "somebodyrude", tags: {{}} }}); onChat({{ command: "CLEARCHAT", channel: "#me", text: "", tags: {{}} }}); suitePush(); return ""; }}
  if (kind === "t-kick") {{ onKick("App\\Events\\UserBannedEvent", {{ user: {{ username: "somebodyrude" }}, permanent: false, expires_at: "2030-01-01T00:00:00Z" }}); return ""; }}"##))
            .replace("wss://irc-ws.chat.twitch.tv:443", "ws://127.0.0.1:1/irc").replace("wss://eventsub.wss.twitch.tv/ws", "ws://127.0.0.1:1/events");
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "login": "Me" }), rt.handle().clone()).unwrap();
        let mut said = Vec::new();
        for (what, want) in [("t-other", None), ("t-timeout", Some("timeout")), ("t-ban", Some("ban")), ("t-kick", Some("timeout"))] {
            asked.lock().unwrap().clear();
            rt.block_on(p.call("suiteTest", vec![json!(what)])).unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            let last = asked.lock().unwrap().iter().rev().find(|a| a["op"] == "suiteWidget").map(|a| a["args"][0].clone()).unwrap_or(Value::Null);
            assert!(!last.is_null() && !last.to_string().contains("somebodyrude"), "{what}: {last}");
            said.push((what, last["modded"]["kind"].as_str().map(String::from), want.map(String::from)));
        }
        assert!(said.iter().all(|x| x.1 == x.2), "{said:?}");
    }

    #[test]
    fn a_category_is_set_where_it_can_be() {
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        // (Twitch stood in for: nothing here reaches it)
        let whole = std::fs::read_to_string(root.join("main.js")).unwrap();
        let head = "async function helix(method, path, body, again, token, who) {";
        assert!(whole.contains(head));
        let code = whole.replace(head, &format!(r#"{head}
  if (path.startsWith("games?name=")) return {{ data: path.endsWith("Destiny%202") ? [{{ id: "5" }}] : [] }};
  if (path.startsWith("search/categories")) return {{ data: [{{ name: "Destiny 2", box_art_url: "" }}, {{ name: "Destiny" , box_art_url: "" }}] }};
  if (method === "PATCH") await OmniPulse.app.say("set " + JSON.stringify(body));
  if (path) return {{ data: [] }};"#))
            .replace("wss://irc-ws.chat.twitch.tv:443", "ws://127.0.0.1:1/irc").replace("wss://eventsub.wss.twitch.tv/ws", "ws://127.0.0.1:1/events")
            .replace("if (await validate(token)) return token;", "return token;").replace("retry = 1000, apiToken = \"\"", "retry = 1000, apiToken = \"t\"");
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let act = |name: &str, category: &str| {
            let mut l = Vec::new();
            crate::category::set(&mut l, name, category, "both", false);
            let mut after = crate::flows::defaults(crate::flows::STEPS, "alert"); after["user"] = json!(format!("after {name}"));
            l[0]["name"] = json!(name); l[0]["steps"].as_array_mut().unwrap().push(after);
            l.remove(0)
        };
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "actions": [act("destiny2", "Destiny 2"), act("other", "Nowhere")] }), rt.handle().clone()).unwrap();
        for n in ["destiny2", "other"] {
            // (it's not in chat for its first moments, and says so: asked again till it is)
            for _ in 0..100 {
                let r = rt.block_on(p.call("runAction", vec![json!(n)]));
                if !matches!(&r, Ok(v) if v.as_str().is_some_and(|s| s.starts_with("Not in your chat yet"))) { break; }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        std::thread::sleep(Duration::from_millis(500));
        let a = asked.lock().unwrap().clone();
        let said = |s: &str| a.iter().any(|x| x["op"] == "say" && x["args"][0] == s);
        let after = |s: &str| a.iter().any(|x| x["op"] == "alert" && x["args"][0]["user"] == s);
        assert!(said(r#"set {"game_id":"5"}"#) && after("after destiny2"), "{a:#?}");
        assert!(!after("after other"), "{a:#?}");
        let got = rt.block_on(p.call("catFind", vec![json!("destiny")])).unwrap();
        assert_eq!((&got["signed"], &got["list"][0]["name"], &got["list"][1]["name"]), (&json!(true), &json!("Destiny 2"), &json!("Destiny")), "{got}");
        drop(p);
        stop("chatbot");
    }

    /// A Twitch reward opened to other platforms: its command there takes the chatbot's points and runs it as the
    /// reward would; not on Twitch, not without enough, and given back when you refund it. Viewers there earn, with
    /// Points off
    #[test]
    fn a_reward_is_redeemed_with_points_where_there_are_no_channel_points() {
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let whole = std::fs::read_to_string(root.join("main.js")).unwrap();
        let code = whole.replace("  tryChat(text, platform, asMod, real) {", "  heard(p, nick, user, text) { return onChat({ command: 'PRIVMSG', platform: p, nick, text, tags: { 'display-name': user, badges: '', id: '' } }).then(() => true); },\n  tryChat(text, platform, asMod, real) {")
            .replace("Math.max(1, num(S().pointsEvery) || 10) * 60000", "num(S().pointsEvery)");
        assert_ne!(code, whole);
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let alert = |u: &str| { let mut a = crate::flows::defaults(crate::flows::STEPS, "alert"); a["user"] = json!(u); a };
        let mut t = crate::flows::defaults(crate::flows::TRIGGERS, "event");
        for (k, v) in [("event", json!("reward")), ("reward", json!("Hydrate")), ("rewardid", json!("R9")), ("from", json!("twitch")), ("alt", json!(true)), ("altcommand", json!("!hydrate")), ("altcost", json!(300))] { t[k] = v; }
        let mut any = crate::flows::defaults(crate::flows::TRIGGERS, "event");
        any["event"] = json!("reward");
        let actions = json!([{ "name": "Hydrate", "on": true, "trigger": t, "steps": [alert("own %user% %points% %reward% %rawInput%")] }, { "name": "Any", "on": true, "trigger": any, "steps": [alert("any %user%")] }]);
        let p = start(&pkg, &json!({ "actions": actions, "pointsEvery": 3600000, "points": { "alex": 350, "tt_dan": 300, "cara": 900, "bob": 10 } }), rt.handle().clone()).unwrap();
        let heard = |pl: &str, nick: &str, user: &str, text: &str| { rt.block_on(p.call("heard", vec![json!(pl), json!(nick), json!(user), json!(text)])).unwrap(); };
        let shown = |a: &Mutex<Vec<Value>>| a.lock().unwrap().iter().filter(|x| x["op"] == "alert").map(|x| x["args"][0]["user"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
        heard("youtube", "alex", "Alex", "!hydrate big glass");
        heard("youtube", "alex", "Alex", "!hydrate big glass");
        heard("tiktok", "tt_dan", "Dan D", "!hydrate");
        heard("youtube", "bob", "Bob", "!hydrate");
        heard("twitch", "cara", "Cara", "!hydrate");
        std::thread::sleep(Duration::from_millis(400));
        let mut got = shown(&asked); got.sort();
        assert_eq!(got, vec!["any Alex", "any Dan D", "own Alex 50 Hydrate big glass", "own Dan D 0 Hydrate "].into_iter().map(|x| x.trim_end_matches('\0').to_string()).collect::<Vec<_>>(), "{got:#?}");
        // (you're told who's short, as their chat can't be written in)
        let a = asked.lock().unwrap().clone();
        assert!(a.iter().any(|x| x["op"] == "dockChat" && x["args"][0]["notice"] == "Bob tried !hydrate but has 10 of the 300 points it costs."), "{a:#?}");
        // (in the feed as a reward, and given back once from there)
        let red = a.iter().find(|x| x["op"] == "dockActivity" && x["args"][0]["type"] == "reward" && x["args"][0]["user"] == "Alex").unwrap()["args"][0].clone();
        assert_eq!((red["reward"].as_str(), red["platform"].as_str()), (Some("Hydrate"), Some("youtube")));
        let back = json!({ "do": "refund", "platform": "youtube", "rewardId": red["rewardId"], "redemptionId": red["redemptionId"], "user": "Alex", "reward": "Hydrate" });
        rt.block_on(p.call("dock", vec![back.clone()])).unwrap();
        let again = rt.block_on(p.call("dock", vec![back]));
        std::thread::sleep(Duration::from_millis(3300));
        let points = |a: &Mutex<Vec<Value>>| a.lock().unwrap().iter().rev().find(|x| x["op"] == "saveSettings" && x["args"][0]["points"].is_object()).map(|x| x["args"][0]["points"].clone()).unwrap_or(Value::Null);
        assert_eq!(points(&asked), json!({ "alex": 350, "tt_dan": 0, "cara": 900, "bob": 10 }), "{again:?}");
        drop(p);
        stop("chatbot");
        // (earning: on YouTube, not on Twitch, with Points off)
        asked.lock().unwrap().clear();
        let p = start(&pkg, &json!({ "actions": actions, "pointsEvery": 1000, "pointsAmount": 7 }), rt.handle().clone()).unwrap();
        // (well inside the time it counts, not on its edge)
        std::thread::sleep(Duration::from_millis(400));
        for (pl, nick) in [("youtube", "erin"), ("twitch", "finn")] { rt.block_on(p.call("heard", vec![json!(pl), json!(nick), json!(nick), json!("hello")])).unwrap(); }
        std::thread::sleep(Duration::from_millis(5500));
        assert_eq!(points(&asked), json!({ "erin": 7 }));
        drop(p);
        stop("chatbot");
    }

    #[test]
    fn the_test_chat_runs_for_real() {
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask.clone()); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let mut t = crate::flows::defaults(crate::flows::TRIGGERS, "command"); t["command"] = json!("!boom"); t["cooldown"] = json!(0); t["usercooldown"] = json!(0);
        let mut alert = crate::flows::defaults(crate::flows::STEPS, "alert"); alert["user"] = json!("Tester");
        let mut say = crate::flows::defaults(crate::flows::STEPS, "say"); say["text"] = json!("Boom!");
        let ban = crate::flows::defaults(crate::flows::STEPS, "ban");
        let p = start(&pkg, &json!({ "actions": [{ "name": "Boom", "on": true, "trigger": t, "steps": [alert, say, ban] }] }), rt.handle().clone()).unwrap();
        let alerts = || asked.lock().unwrap().iter().filter(|a| a["op"] == "alert").count();
        let dry = rt.block_on(p.call("tryChat", vec![json!("!boom"), json!("twitch"), json!(false), json!(false)])).unwrap();
        assert_eq!(alerts(), 0, "{dry:#?}");
        let real = rt.block_on(p.call("tryChat", vec![json!("!boom"), json!("twitch"), json!(false), json!(true)])).unwrap();
        let said: Vec<String> = real.as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        stop(&p.id);
        assert_eq!(alerts(), 1, "{said:#?}");
        assert!(said.iter().any(|s| s == "Boom!") && said.iter().any(|s| s.contains("ban")), "{said:#?}");
    }

    /// The chatbot on the real Twitch chat, signed in as Twitch's anonymous reader (justinfan, no account;
    /// OMNIPULSE_TWITCH_LIVE=1): its status says it's connected, with no chat needed first
    #[test]
    #[ignore]
    fn the_chatbot_connects_to_real_twitch() {
        if std::env::var_os("OMNIPULSE_TWITCH_LIVE").is_none() { return; }
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        set_app_handler(Arc::new(move |_p: &str, _ask: Value, answer: Box<dyn FnOnce(Value) + Send>| answer(json!({ "ok": true }))));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        // (no sign-in to check, and no events: only chat)
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("if (await validate(token)) return token;", "return token;")
            .replace("events = connectEvents(token);", "");
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "token": "anonymous", "login": "justinfan54321", "userId": "", "twitchClientId": "c" }), rt.handle().clone()).unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        let mut st = Value::Null;
        while Instant::now() < until {
            st = rt.block_on(p.call("status", vec![])).unwrap_or(Value::Null);
            if st["twitch"]["up"] == json!(true) { break; }
            std::thread::sleep(Duration::from_millis(300));
        }
        stop(&p.id);
        assert_eq!(st["twitch"]["up"], json!(true), "{st:#?}");
    }

    /// The chatbot on the real Kick, as a guest (OMNIPULSE_KICK_LIVE=<channel>, no sign-in): its status says
    /// it's connected, with no chat needed first
    #[test]
    #[ignore]
    fn the_chatbot_connects_to_real_kick() {
        let Ok(channel) = std::env::var("OMNIPULSE_KICK_LIVE") else { return };
        let _one = one_at_a_time();
        let rt = tokio::runtime::Runtime::new().unwrap();
        set_app_handler(Arc::new(move |_p: &str, _ask: Value, answer: Box<dyn FnOnce(Value) + Send>| answer(json!({ "ok": true }))));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        let pkg = core::plugins::Package { manifest: m, code: std::fs::read_to_string(root.join("main.js")).unwrap(), digest: String::new(), bundled: true, program: None };
        let p = start(&pkg, &json!({ "kickOn": true, "kickChannel": channel }), rt.handle().clone()).unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        let mut st = Value::Null;
        while Instant::now() < until {
            st = rt.block_on(p.call("status", vec![])).unwrap_or(Value::Null);
            if st["kick"]["up"] == json!(true) { break; }
            std::thread::sleep(Duration::from_millis(300));
        }
        stop(&p.id);
        assert_eq!(st["kick"]["up"], json!(true), "{st:#?}");
    }

    /// The chatbot on Kick, against a stand-in Kick on this PC: its channel looked up, its realtime socket
    /// (Centrifugo's protocol: a guest's token, the chatroom subscribed, its keep-alive answered), a request
    /// from its chat answered through its API (as a reply), an action for Kick alone, our own message's
    /// echo left alone, a sub an alert and an action
    #[test]
    fn the_chatbot_works_kick() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let web = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let sock = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let (wp, sp) = (web.local_addr().unwrap().port(), sock.local_addr().unwrap().port());
        // (its web side: the channel, the socket's address and a token, and its chat API, what's posted kept)
        let posted: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let helixed: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let (p2, x2) = (posted.clone(), helixed.clone());
        rt.spawn(async move {
            while let Ok((mut tcp, _)) = web.accept().await {
                let (posted, helixed) = (p2.clone(), x2.clone());
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let n = tcp.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 { break; }
                        buf.extend_from_slice(&chunk[..n]);
                        let text = String::from_utf8_lossy(&buf).to_string();
                        if let Some(at) = text.find("\r\n\r\n") {
                            let len = text.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap_or(0))).unwrap_or(0);
                            if buf.len() >= at + 4 + len { break; }
                        }
                    }
                    let text = String::from_utf8_lossy(&buf).to_string();
                    let line = text.lines().next().unwrap_or("").to_string();
                    let body = text.split_once("\r\n\r\n").map(|x| x.1.to_string()).unwrap_or_default();
                    if line.contains("/v1/moderation") || line.starts_with("DELETE /v1/chat") { helixed.lock().unwrap().push(format!("{} {}", line.split(' ').take(2).collect::<Vec<_>>().join(" "), body)); }
                    let answer = if line.contains("/helix/") {
                        helixed.lock().unwrap().push(format!("{} {}", line.split(' ').take(2).collect::<Vec<_>>().join(" "), body));
                        if line.contains("/helix/users") { json!({ "data": [{ "id": "99", "display_name": "Baddie" }] }) } else { json!({ "data": [] }) }
                    } else if line.starts_with("GET /v1/channels/rewards") { json!({ "data": [{ "id": 31, "title": "Hydrate", "cost": 100 }] }) }
                    else if line.contains("/channels/") { json!({ "id": 5, "user_id": 7, "chatroom": { "id": 9 } }) }
                        else if line.contains("/realtime/connection") { json!({ "data": { "connections": [{ "credentials": { "url": format!("ws://127.0.0.1:{sp}/ws") }, "provider": "centrifugo" }] } }) }
                        else if line.contains("/realtime/auth/connection") { json!({ "data": { "token": "guest" } }) }
                        else if line.contains("/v1/chat") {
                            let mut b: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
                            b["as"] = json!(text.lines().find_map(|l| l.strip_prefix("Authorization: Bearer ").or_else(|| l.strip_prefix("authorization: Bearer "))).unwrap_or("").trim());
                            posted.lock().unwrap().push(b);
                            json!({ "data": {} })
                        }
                        else { json!({}) };
                    let b = answer.to_string();
                    let _ = tcp.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}", b.len()).as_bytes()).await;
                });
            }
        });
        // (its socket: connect and subscribes answered, its keep-alive sent, then chat and a sub)
        let heard: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let h2 = heard.clone();
        rt.spawn(async move {
            let (tcp, _) = sock.accept().await.unwrap();
            let ws = tokio_tungstenite::accept_async(tcp).await.unwrap();
            let (mut w, mut r) = ws.split();
            let push = |ev: &str, data: Value| json!({ "push": { "channel": "chatrooms.9.v2", "pub": { "data": { "event": format!("App\\Events\\{ev}"), "data": data.to_string() } } } }).to_string();
            let chat = |id: &str, who: &str, badge: &str, text: &str| push("ChatMessageEvent", json!({ "id": id, "chatroom_id": 9, "content": text, "type": "message", "sender": { "id": 42, "username": who, "slug": who.to_lowercase(), "identity": { "badges": [{ "type": badge }] } } }));
            let mut subscribed = 0;
            while let Some(Ok(Message::Text(t))) = r.next().await {
                for line in t.split('\n').filter(|l| !l.is_empty()) {
                    let m: Value = serde_json::from_str(line).unwrap_or(Value::Null);
                    h2.lock().unwrap().push(m.clone());
                    if m["connect"].is_object() { let _ = w.send(Message::Text(r#"{"id":1,"connect":{"client":"c","ttl":2700,"ping":25}}"#.into())).await; }
                    if m["subscribe"].is_object() {
                        let _ = w.send(Message::Text(format!(r#"{{"id":{},"subscribe":{{}}}}"#, m["id"]).into())).await;
                        subscribed += 1;
                        if subscribed == 2 {
                            let _ = w.send(Message::Text("{}".into())).await;
                            let lines = [
                                chat("k1", "Viewer", "subscriber", "!sr take on me"),
                                chat("k2", "Viewer", "subscriber", "!hello"),
                                chat("k3", "MeBot", "broadcaster", "Hi Viewer on kick"),
                                chat("k4", "TheBot", "", "!hello"),
                                push("SubscriptionEvent", json!({ "chatroom_id": 9, "username": "NewSub", "months": 1 })),
                            ];
                            for l in lines { let _ = w.send(Message::Text(l.into())).await; }
                        }
                    }
                }
            }
        });
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| {
            a2.lock().unwrap().push(ask.clone());
            answer(match ask["op"].as_str() { Some("request") => json!({ "ok": true, "message": "Added Take On Me." }), _ => json!({ "ok": true }) });
        }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("https://kick.com/api/v2/channels/", &format!("http://127.0.0.1:{wp}/channels/"))
            .replace("https://web.kick.com/api/v1/realtime/", &format!("http://127.0.0.1:{wp}/realtime/"))
            .replace("https://api.kick.com/public/", &format!("http://127.0.0.1:{wp}/"))
            .replace("https://api.twitch.tv/helix/", &format!("http://127.0.0.1:{wp}/helix/"));
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let t = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::TRIGGERS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let st = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::STEPS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let actions = json!([
            { "name": "Hello", "on": true, "trigger": t("command", json!({ "command": "!hello", "cooldown": 0, "usercooldown": 0, "from": "kick" })), "steps": [st("say", json!({ "text": "Hi %user% on %platform%" }))] },
            { "name": "Twitch Only", "on": true, "trigger": t("command", json!({ "command": "!hello", "cooldown": 0, "usercooldown": 0, "from": "twitch" })), "steps": [st("say", json!({ "text": "never" }))] },
            { "name": "Sub", "on": true, "trigger": t("event", json!({ "event": "sub" })), "steps": [st("say", json!({ "text": "Thanks %user%", "reply": false }))] },
            { "name": "Echo", "on": true, "trigger": t("message", json!({ "text": "hi viewer" })), "steps": [st("say", json!({ "text": "looped", "reply": false }))] },
            { "name": "Manage", "on": true, "trigger": t("manual", json!({})), "steps": [
                st("poll", json!({ "title": "Best?", "choices": "Cats | Dogs", "seconds": 30 })),
                st("ban", json!({ "who": "baddie", "reason": "spam" })),
                st("chatmode", json!({ "mode": "slow", "seconds": 20 })),
                st("discord", json!({ "webhook": "https://discord.com/api/webhooks/1/x", "text": "Live!" })),
                st("speak", json!({ "text": "Hello %user%", "voice": "Zira", "rate": 9, "volume": 50 })),
                st("overlay", json!({ "text": "Wow", "image": "\"C:/pics/a.png\"", "place": "bottom", "seconds": 4 })),
            ] },
            { "name": "Hook", "on": true, "trigger": t("web", json!({ "name": "deploy" })), "steps": [st("say", json!({ "text": "Web %user% %rawInput%", "reply": false }))] },
        ]);
        let p = start(&pkg, &json!({ "kickOn": true, "kickChannel": "me", "kickToken": "kt", "kickUserId": "7", "kickLogin": "MeBot", "kickBotToken": "bt", "kickBotLogin": "TheBot", "userId": "1", "twitchClientId": "c", "actions": actions }), rt.handle().clone()).unwrap();
        let said = |text: &str| posted.lock().unwrap().iter().any(|b| b["content"] == text);
        let until = Instant::now() + Duration::from_secs(10);
        let done = || said("Added Take On Me.") && said("Hi Viewer on kick") && said("Thanks NewSub") && asked.lock().unwrap().iter().any(|a| a["op"] == "alert" && a["args"][0]["user"] == "NewSub");
        while !done() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let (b, a, h) = (posted.lock().unwrap().clone(), asked.lock().unwrap().clone(), heard.lock().unwrap().clone());
        assert!(done(), "posted {b:#?}, asked {a:#?}, heard {h:#?}");
        // (its status: Kick connected)
        let st = rt.block_on(p.call("status", vec![])).unwrap();
        assert_eq!(st["kick"]["up"], json!(true), "{st:#?}");
        // (the request as a Kick one, its answer a reply to its message, to the channel)
        assert!(a.iter().any(|x| x["op"] == "request" && x["args"] == json!(["Viewer", "take on me", "kick"])), "{a:#?}");
        assert!(b.iter().any(|x| x["content"] == "Added Take On Me." && x["reply_to_message_id"] == "k1" && x["broadcaster_user_id"] == 7), "{b:#?}");
        // (posted as the bot account, to your channel; the bot's own !hello not answered)
        assert!(b.iter().all(|x| x["as"] == "bt"), "{b:#?}");
        assert_eq!(b.iter().filter(|x| x["content"] == "Hi Viewer on kick").count(), 1, "{b:#?}");
        // (Twitch's action not on Kick; our own echo not taken as chat; the keep-alive answered; the chatroom subscribed)
        assert!(!said("never") && !said("looped"), "{b:#?}");
        assert!(h.iter().any(|x| x == &json!({})), "{h:#?}");
        assert!(h.iter().any(|x| x["subscribe"]["channel"] == "chatrooms.9.v2") && h.iter().any(|x| x["connect"]["token"] == "guest"), "{h:#?}");
        // (Look Again's lists: Kick's rewards read, and what was asked, with nothing gone wrong)
        let picks = rt.block_on(p.call("pickLists", vec![])).unwrap();
        assert_eq!(picks["rewards"], json!([{ "platform": "kick", "id": "31", "title": "Hydrate", "cost": 100 }]), "{picks:#?}");
        assert_eq!((picks["asked"].clone(), picks["errors"].clone()), (json!(["kick"]), json!([])), "{picks:#?}");
        // (Twitch's management steps: as Twitch's API has them; Discord's webhook through the app)
        let ran = rt.block_on(p.call("runAction", vec![json!("Manage")])).unwrap();
        assert_eq!(ran, json!("Ran Manage."));
        let web = rt.block_on(p.call("appEvent", vec![json!("web"), json!({ "name": "Deploy", "user": "Tool", "input": "now please" })])).unwrap();
        assert_eq!(web, json!("Ran Hook."));
        let until = Instant::now() + Duration::from_secs(5);
        while (helixed.lock().unwrap().len() < 4 || !said("Web Tool now please")) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let x = helixed.lock().unwrap().clone();
        let has = |want: &str| x.iter().any(|l| l.contains(want));
        assert!(has("POST /helix/polls") && has("\"title\":\"Best?\"") && has("\"duration\":30"), "{x:#?}");
        assert!(has("POST /helix/moderation/bans?broadcaster_id=1&moderator_id=1") && has("\"user_id\":\"99\""), "{x:#?}");
        assert!(has("PATCH /helix/chat/settings") && has("\"slow_mode_wait_time\":20"), "{x:#?}");
        assert!(asked.lock().unwrap().iter().any(|a| a["op"] == "postJson" && a["args"][1]["content"] == "Live!"));
        // (said out loud, and shown on stream: through the app, as it wants them)
        assert!(asked.lock().unwrap().iter().any(|a| a["op"] == "speak" && a["args"][1] == "Zira" && a["args"][2] == 3), "{:#?}", asked.lock().unwrap());
        assert!(asked.lock().unwrap().iter().any(|a| a["op"] == "overlay" && a["args"][0]["image"] == "C:/pics/a.png" && a["args"][0]["place"] == "bottom" && a["args"][0]["seconds"] == 4));
        assert!(said("Web Tool now please"), "{:#?}", posted.lock().unwrap());
        // (OBS's docks: Kick's chat to the chat dock, its sub to the activity feed with its alert; the
        // dock's buttons as Kick's and Twitch's APIs have them)
        {
            let a = asked.lock().unwrap().clone();
            assert!(a.iter().any(|x| x["op"] == "dockChat" && x["args"][0]["platform"] == "kick" && x["args"][0]["text"] == "!hello" && x["args"][0]["id"] == "k2" && x["args"][0]["userId"] == "42"), "{a:#?}");
            assert!(a.iter().any(|x| x["op"] == "dockActivity" && x["args"][0]["type"] == "sub" && x["args"][0]["user"] == "NewSub" && x["args"][0]["alert"]["type"] == "sub" && x["args"][0]["chatbot"] == true), "{a:#?}");
            assert!(a.iter().any(|x| x["op"] == "alert" && x["args"][0]["user"] == "NewSub" && x["args"][0]["feed"] == false), "{a:#?}");
        }
        for cmd in [
            json!({ "do": "delete", "platform": "kick", "id": "k2", "user": "Viewer", "userId": "42" }),
            json!({ "do": "timeout", "platform": "kick", "id": "k2", "user": "Viewer", "userId": "42", "seconds": 600 }),
            json!({ "do": "ban", "platform": "twitch", "id": "t1", "user": "Baddie", "userId": "77" }),
            json!({ "do": "unban", "platform": "twitch", "user": "Baddie", "login": "baddie" }),
        ] {
            let r = rt.block_on(p.call("dock", vec![cmd.clone()]));
            assert!(r.is_ok(), "{cmd} {r:?}");
        }
        // (Clear Chat: Twitch's only. Kick's public API can't clear chat, so with only Kick signed in it says so,
        // and never posts "/clear" as a message)
        let cleared = rt.block_on(p.call("dock", vec![json!({ "do": "clearchat" })]));
        assert!(cleared.as_ref().is_err_and(|e| e.contains("Kick doesn't let other apps clear its chat")), "{cleared:?}");
        let said_dock = rt.block_on(p.call("dock", vec![json!({ "do": "say", "text": "from the dock", "platform": "kick" })]));
        assert_eq!(said_dock, Ok(json!("")));
        // (what the widgets were last given)
        let widgets = || asked.lock().unwrap().iter().filter(|x| x["op"] == "suiteWidget").last().map(|x| x["args"][0].clone()).unwrap_or_default();
        let until = Instant::now() + Duration::from_secs(5);
        while widgets()["moment"]["kind"] != "sub" && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let before = widgets();
        let ran = rt.block_on(p.call("dock", vec![json!({ "do": "rerun", "event": { "type": "sub", "user": "NewSub", "platform": "kick", "chatbot": true } })])).unwrap();
        assert_eq!(ran, json!("Ran 1 action again for sub (NewSub)."));
        let until = Instant::now() + Duration::from_secs(5);
        while (!said("from the dock") || posted.lock().unwrap().iter().filter(|b| b["content"] == "Thanks NewSub").count() < 2) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let x = helixed.lock().unwrap().clone();
        let has = |want: &str| x.iter().any(|l| l.contains(want));
        assert!(has("DELETE /v1/chat/k2"), "{x:#?}");
        assert!(has("POST /v1/moderation/bans") && has("\"duration\":10") && has("\"user_id\":42"), "{x:#?}");
        assert!(has("POST /helix/moderation/bans?broadcaster_id=1&moderator_id=1") && has("\"user_id\":\"77\"") && has("DELETE /helix/moderation/bans?broadcaster_id=1&moderator_id=1&user_id=99"), "{x:#?}");
        assert!(said("from the dock"), "{:#?}", posted.lock().unwrap());
        assert!(!said("/clear"), "{:#?}", posted.lock().unwrap());
        // (and they react to it again, the same sub not counted twice)
        let until = Instant::now() + Duration::from_secs(5);
        while widgets()["moment"]["at"].as_f64() <= before["moment"]["at"].as_f64() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let after = widgets();
        assert!(after["moment"]["at"].as_f64() > before["moment"]["at"].as_f64() && before["moment"]["kind"] == "sub", "{before:#?} {after:#?}");
        assert_eq!(after["goals"]["counts"], before["goals"]["counts"]);
        // (run again: its thanks said again, and not put in the feed twice)
        assert_eq!(posted.lock().unwrap().iter().filter(|b| b["content"] == "Thanks NewSub").count(), 2);
        assert_eq!(asked.lock().unwrap().iter().filter(|x| x["op"] == "dockActivity" && x["args"][0]["user"] == "NewSub").count(), 1);
        drop(p);
        stop("chatbot");
    }

    /// Donations, from stand-ins for Streamlabs' socket (socket.io: opened, pinged, an event) and StreamElements'
    /// (subscribed to tips with its token, then a tip): each an alert, and A Donation's action run
    #[test]
    fn the_chatbot_hears_donations() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let sl = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let se = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let (slp, sep) = (sl.local_addr().unwrap().port(), se.local_addr().unwrap().port());
        let heard: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let (h1, h2) = (heard.clone(), heard.clone());
        rt.spawn(async move {
            let (tcp, _) = sl.accept().await.unwrap();
            let (mut w, mut r) = tokio_tungstenite::accept_async(tcp).await.unwrap().split();
            let _ = w.send(Message::Text(r#"0{"sid":"x","pingInterval":200,"pingTimeout":5000}"#.into())).await;
            let _ = w.send(Message::Text("40".into())).await;
            let _ = w.send(Message::Text(r#"42["event",{"type":"follow","for":"twitch_account","message":[{"name":"NotATip"}]}]"#.into())).await;
            let _ = w.send(Message::Text(r#"42["event",{"type":"donation","for":"streamlabs","message":[{"name":"Jeff","amount":"13.37","currency":"USD","message":"for the tunes"}]}]"#.into())).await;
            while let Some(Ok(Message::Text(t))) = r.next().await { h1.lock().unwrap().push(format!("sl {t}")); }
        });
        rt.spawn(async move {
            let (tcp, _) = se.accept().await.unwrap();
            let (mut w, mut r) = tokio_tungstenite::accept_async(tcp).await.unwrap().split();
            while let Some(Ok(Message::Text(t))) = r.next().await {
                h2.lock().unwrap().push(format!("se {t}"));
                let m: Value = serde_json::from_str(&t).unwrap_or(Value::Null);
                if m["type"] == "subscribe" && m["data"]["token"] == "jwt1" {
                    let _ = w.send(Message::Text(json!({ "type": "response", "nonce": m["nonce"], "data": { "message": "ok" } }).to_string().into())).await;
                    let _ = w.send(Message::Text(json!({ "type": "message", "topic": "channel.tips", "data": { "donation": { "user": { "username": "Ann" }, "amount": 5, "currency": "EUR", "message": "hi" } } }).to_string().into())).await;
                }
            }
        });
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("wss://sockets.streamlabs.com/socket.io/", &format!("ws://127.0.0.1:{slp}/socket.io/"))
            .replace("wss://astro.streamelements.com", &format!("ws://127.0.0.1:{sep}/"));
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let mut trig = crate::flows::defaults(crate::flows::TRIGGERS, "event");
        trig["event"] = json!("donation");
        let mut show = crate::flows::defaults(crate::flows::STEPS, "overlay");
        show["text"] = json!("%user% %amount% %currency% %message%");
        let p = start(&pkg, &json!({ "streamlabsToken": "sl1", "streamelementsToken": "jwt1", "actions": [{ "name": "Tip", "on": true, "trigger": trig, "steps": [show] }] }), rt.handle().clone()).unwrap();
        let shown = |t: &str| asked.lock().unwrap().iter().any(|a| a["op"] == "overlay" && a["args"][0]["text"] == t);
        let until = Instant::now() + Duration::from_secs(5);
        while !(shown("Jeff 13.37 USD for the tunes") && shown("Ann 5 EUR hi") && heard.lock().unwrap().iter().any(|h| h == "sl 2")) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let (a, h) = (asked.lock().unwrap().clone(), heard.lock().unwrap().clone());
        assert!(shown("Jeff 13.37 USD for the tunes") && shown("Ann 5 EUR hi"), "{a:#?} {h:#?}");
        assert!(h.iter().any(|x| x == "sl 2"), "pinged: {h:#?}");
        assert!(a.iter().any(|x| x["op"] == "alert" && x["args"][0]["type"] == "donation" && x["args"][0]["user"] == "Jeff" && x["args"][0]["amount"] == "USD 13.37"), "{a:#?}");
        assert!(!a.iter().any(|x| x["args"][0]["user"] == "NotATip" || x["args"][0]["text"].as_str().unwrap_or("").contains("NotATip")), "{a:#?}");
        drop(p);
        stop("chatbot");
    }

    /// Mix It Up's extras, against the stand-in Twitch chat: slots and a gamble (made sure to win), a duel
    /// accepted, a heist started, a rank, strikes stepping up, an entrance greeting, a file written, the credits
    #[test]
    fn the_chatbots_games_and_extras() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let said: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let s2 = said.clone();
        rt.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let path = Arc::new(Mutex::new(String::new()));
                let p2 = path.clone();
                let ws = tokio_tungstenite::accept_hdr_async(tcp, move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| { *p2.lock().unwrap() = req.uri().path().to_string(); Ok(res) }).await.unwrap();
                let (mut w, mut r) = ws.split();
                let said = s2.clone();
                if path.lock().unwrap().as_str() != "/irc" { tokio::spawn(async move { while r.next().await.is_some() {} }); continue; }
                tokio::spawn(async move {
                    while let Some(Ok(Message::Text(t))) = r.next().await {
                        for line in t.split("\r\n").filter(|l| !l.is_empty()) {
                            said.lock().unwrap().push(line.to_string());
                            if line.starts_with("NICK") { let _ = w.send(Message::Text(":tmi.twitch.tv 001 me :Welcome, GLHF!\r\n".into())).await; }
                            if !line.starts_with("JOIN") { continue; }
                            let msg = |who: &str, id: &str, text: &str| format!("@badges=;display-name={who};id={id};mod=0;user-id=4{} :{l}!{l}@{l}.tmi.twitch.tv PRIVMSG #me :{text}\r\n", who.len(), l = who.to_lowercase());
                            for (who, id, text) in [("Viewer", "a", "!slots 100"), ("Viewer", "b", "!gamble 50"), ("Viewer", "c", "!duel Other 10"), ("Other", "d", "hello all"), ("Viewer", "e", "!rank"),
                                ("Viewer", "f", "!strike"), ("Viewer", "g", "!strike"), ("Viewer", "h", "!heist 20"), ("Other", "i", "!heist 30"), ("Viewer", "j", "!file")] {
                                let _ = w.send(Message::Text(msg(who, id, text).into())).await;
                            }
                            tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                            let _ = w.send(Message::Text(msg("Other", "k", "!accept").into())).await;
                            let _ = w.send(Message::Text(msg("Viewer", "l", "!credits").into())).await;
                        }
                    }
                });
            }
        });
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| { a2.lock().unwrap().push(ask); answer(json!({ "ok": true })); }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("wss://irc-ws.chat.twitch.tv:443", &format!("ws://127.0.0.1:{port}/irc"))
            .replace("wss://eventsub.wss.twitch.tv/ws", &format!("ws://127.0.0.1:{port}/events"))
            .replace("if (await validate(token)) return token;", "return token;")
            .replace("else await helix(\"POST\", \"moderation/bans?broadcaster_id=\" + S().userId + \"&moderator_id=\" + S().userId, { data: { user_id: await twitchUserId(who), duration", "else await OmniPulse.app.say(\"helix bans\") || ({ data: { user_id: 42, duration");
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        let t = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::TRIGGERS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let st = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::STEPS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let cmd = |c: &str| t("command", json!({ "command": c, "cooldown": 0, "usercooldown": 0 }));
        let actions = json!([
            { "name": "Slots", "on": true, "trigger": cmd("!slots"), "steps": [st("slots", json!({ "symbols": "7" }))] },
            { "name": "Gamble", "on": true, "trigger": cmd("!gamble"), "steps": [st("gamble", json!({ "chance": 100, "payout": 3 })), st("say", json!({ "text": "won %won% %winnings%" }))] },
            { "name": "Duel", "on": true, "trigger": cmd("!duel"), "steps": [st("duel", json!({}))] },
            { "name": "Rank", "on": true, "trigger": cmd("!rank"), "steps": [st("say", json!({ "text": "rank %rank%" }))] },
            { "name": "Strike", "on": true, "trigger": cmd("!strike"), "steps": [st("strike", json!({}))] },
            { "name": "Heist", "on": true, "trigger": cmd("!heist"), "steps": [st("heist", json!({}))] },
            { "name": "File", "on": true, "trigger": cmd("!file"), "steps": [st("writefile", json!({ "file": "C:\\x\\c.txt", "text": "%user% %points%", "how": "append" }))] },
            { "name": "Credits", "on": true, "trigger": cmd("!credits"), "steps": [st("credits", json!({})), st("say", json!({ "text": "credits %credits%" }))] },
            { "name": "Entrance", "on": true, "trigger": t("event", json!({ "event": "firstwords", "users": "@other, someone" })), "steps": [st("say", json!({ "text": "Welcome %user%" }))] },
        ]);
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "points": { "viewer": 1000, "other": 1000 }, "pointsRanks": "0 New, 900 Regular, 5000 Legend", "actions": actions }), rt.handle().clone()).unwrap();
        let has = |want: &str| said.lock().unwrap().iter().any(|l| l.contains(want));
        let until = Instant::now() + Duration::from_secs(8);
        // (rolled on the Credits widget: told to roll, its chatters in it (sent a moment after))
        let rolled = |x: &Value| x["op"] == "suiteWidget" && x["args"][0]["credits"]["rollAt"].as_f64().unwrap_or(0.0) > 0.0
            && x["args"][0]["credits"]["parts"].as_array().is_some_and(|p| p.iter().any(|p| p["name"] == "Chatters" && p["list"] == json!(["Viewer", "Other"])));
        while !(has("credits ") && has("beat") && asked.lock().unwrap().iter().any(rolled)) && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let (l, a) = (said.lock().unwrap().clone(), asked.lock().unwrap().clone());
        let saved = |k: &str| a.iter().rev().find(|x| x["op"] == "saveSettings" && x["args"][0][k].is_object()).map(|x| x["args"][0][k].clone()).unwrap_or(Value::Null);
        // (slots of one symbol: three the same, 10x; the gamble sure to win, 3x)
        assert!(has("[ 7 7 7 ] Viewer won 1000 points!") && has("won yes 150"), "{l:#?}");
        // (the duel asked and accepted: one of them won the other's 10)
        assert!(has("@Other, Viewer challenges you to a duel for 10 points! Type !accept within 30 seconds.") && has("beat"), "{l:#?}");
        // (Viewer's points by now: well over 900, a Regular)
        assert!(has("rank Regular"), "{l:#?}");
        // (strikes: a warning, then a time-out through Twitch's API)
        assert!(has("Viewer, that's strike 1. Please stop.") && a.iter().any(|x| x["op"] == "say" && x["args"][0] == "helix bans"), "{l:#?} {a:#?}");
        assert_eq!(saved("strikes")["viewer"]["n"], 2);
        // (the heist: started once, Other joined, not over yet)
        assert_eq!(l.iter().filter(|x| x.contains("is planning a heist")).count(), 1, "{l:#?}");
        // (an entrance greeting for Other only, the file, the credits rolled and on one line)
        assert!(has("Welcome Other") && !has("Welcome Viewer"), "{l:#?}");
        assert!(a.iter().any(|x| x["op"] == "writeFile" && x["args"][0] == "C:\\x\\c.txt" && x["args"][2] == true), "{a:#?}");
        assert!(a.iter().any(rolled), "{a:#?}");
        assert!(has("credits Chatters: Viewer, Other"), "{l:#?}");
        // (trying it, from the settings page: what it'd say and do, nothing sent or done)
        let said_before = said.lock().unwrap().len();
        let tried = rt.block_on(p.call("tryChat", vec![json!("!slots 5"), json!("twitch"), json!(false)])).unwrap();
        let tried: Vec<String> = tried.as_array().unwrap().iter().filter_map(|x| x.as_str().map(String::from)).collect();
        assert_eq!(tried, vec!["(would spin the slots)".to_string()], "{tried:?}");
        let tried = rt.block_on(p.call("tryChat", vec![json!("!rank"), json!("twitch"), json!(false)])).unwrap();
        assert_eq!(tried, json!(["rank New"]));
        assert_eq!(rt.block_on(p.call("tryChat", vec![json!("hello there"), json!("twitch"), json!(false)])).unwrap(), json!([]));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(said.lock().unwrap().len(), said_before, "nothing sent: {:#?}", &said.lock().unwrap()[said_before..]);
        // (what's going on: running, signed in, its counts and its last doings)
        let st = rt.block_on(p.call("status", vec![])).unwrap();
        assert_eq!((st["running"].as_bool(), st["twitch"]["login"].as_str(), st["twitch"]["up"].as_bool()), (Some(true), Some("me"), Some(true)), "{st:#}");
        assert!(st["counts"]["actions"].as_u64().unwrap_or(0) >= 5 && st["recent"].as_array().map(|r| !r.is_empty()).unwrap_or(false), "{st:#}");
        assert_eq!(st["actions"]["all"], 9);
        drop(p);
        stop("chatbot");
    }

    /// The chatbot's actions (crate::flows' JSON, run by the plugin), against the stand-in Twitch: a command
    /// that answers, a counter kept between uses, a chat message's, "only go on if" stopping one, a raid
    /// (with its least), and a song requested from a step
    /// An addon (a server with a manifest.json), read from its address and run as a plugin: its songs
    /// searched, one played by its streamURL, one by /stream/:id; its fetches to its own site only, what it
    /// plays from anywhere https
    #[test]
    fn an_addon_is_read_searched_and_played() {
        let _one = one_at_a_time();
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let rt = tokio::runtime::Runtime::new().unwrap();
        let web = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let wp = web.local_addr().unwrap().port();
        let asked: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        rt.spawn(async move {
            while let Ok((mut tcp, _)) = web.accept().await {
                let asked = a2.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        let n = tcp.read(&mut chunk).await.unwrap_or(0);
                        if n == 0 { break; }
                        buf.extend_from_slice(&chunk[..n]);
                        if String::from_utf8_lossy(&buf).contains("\r\n\r\n") { break; }
                    }
                    let text = String::from_utf8_lossy(&buf).to_string();
                    let path = text.lines().next().unwrap_or("").split(' ').nth(1).unwrap_or("").to_string();
                    asked.lock().unwrap().push(path.clone());
                    // (a 3-second tone, as a WAV, for one song's stream: measured as a plugin's track)
                    if path == "/tok/one.wav" {
                        let rate = 44100u32;
                        let mut pcm: Vec<u8> = Vec::new();
                        for n in 0..(3 * rate) { let v = ((2.0 * std::f64::consts::PI * 440.0 * n as f64 / rate as f64).sin() * 12000.0) as i16; pcm.extend_from_slice(&v.to_le_bytes()); pcm.extend_from_slice(&v.to_le_bytes()); }
                        let mut w = Vec::new();
                        w.extend_from_slice(b"RIFF"); w.extend_from_slice(&(36 + pcm.len() as u32).to_le_bytes()); w.extend_from_slice(b"WAVEfmt ");
                        w.extend_from_slice(&16u32.to_le_bytes()); w.extend_from_slice(&1u16.to_le_bytes()); w.extend_from_slice(&2u16.to_le_bytes()); w.extend_from_slice(&rate.to_le_bytes()); w.extend_from_slice(&(rate * 4).to_le_bytes()); w.extend_from_slice(&4u16.to_le_bytes()); w.extend_from_slice(&16u16.to_le_bytes());
                        w.extend_from_slice(b"data"); w.extend_from_slice(&(pcm.len() as u32).to_le_bytes()); w.extend_from_slice(&pcm);
                        let _ = tcp.write_all(format!("HTTP/1.1 200 OK
Content-Type: audio/wav
Content-Length: {}
Connection: close

", w.len()).as_bytes()).await;
                        let _ = tcp.write_all(&w).await;
                        return;
                    }
                    let (status, body) = if path == "/tok/manifest.json" { ("200 OK", json!({ "id": "com.example.music", "name": "Example Music", "version": "1.0.0", "description": "Songs.", "types": ["track"], "resources": ["search", "stream"] }).to_string()) }
                        else if path.starts_with("/tok/search?") { ("200 OK", json!({ "tracks": [
                            { "id": "a1", "title": "One", "artist": { "name": "Ann" }, "album": "First", "duration": 200, "artworkURL": "https://img.example.com/a.jpg", "streamURL": "https://cdn.example.com/one.flac", "format": "flac" },
                            { "id": "w3", "title": "Tone", "artist": "Wave", "duration": 3, "streamURL": format!("http://127.0.0.1:{wp}/tok/one.wav"), "format": "wav" },
                            { "id": "b2", "title": "Two", "artist": ["Bob", "Cy"], "duration": 180500 } ], "albums": [], "artists": [] }).to_string()) }
                        else if path == "/tok/stream/b2" { ("200 OK", json!({ "url": "https://cdn.example.com/two.mp3", "format": "mp3", "quality": "320" }).to_string()) }
                        else { ("404 Not Found", String::new()) };
                    let _ = tcp.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await;
                });
            }
        });
        let pkg = rt.block_on(core::plugins::inspect(&format!("http://127.0.0.1:{wp}/tok/manifest.json"))).unwrap();
        assert_eq!((pkg.manifest.id.as_str(), pkg.manifest.name.as_str(), pkg.manifest.addon.as_str()), ("addon-com-example-music", "Example Music", &*format!("http://127.0.0.1:{wp}/tok")));
        let p = start(&pkg, &json!({}), rt.handle().clone()).unwrap();
        assert!(p.addon && p.can("search") && p.can("resolve"));
        let found = rt.block_on(p.call("search", vec![json!("one")])).unwrap();
        let rows: Vec<String> = found.as_array().unwrap().iter().map(|t| format!("{} | {} | {} | {} | {}", t["id"].as_str().unwrap(), t["title"].as_str().unwrap(), t["artist"].as_str().unwrap(), t["album"].as_str().unwrap(), t["duration_ms"])).collect();
        assert_eq!(rows, vec!["a1 | One | Ann | First | 200000".to_string(), "w3 | Tone | Wave |  | 3000".into(), "b2 | Two | Bob, Cy |  | 180500".into()]);
        assert_eq!(found[0]["artwork"], json!("https://img.example.com/a.jpg"));
        assert!(asked.lock().unwrap().iter().any(|p| p.starts_with("/tok/search?q=one&limit=")));
        let r = rt.block_on(p.call("resolve", vec![found[0].clone()])).unwrap();
        assert_eq!((r["url"].as_str(), r["ext"].as_str()), (Some("https://cdn.example.com/one.flac"), Some("flac")));
        let r = rt.block_on(p.call("resolve", vec![found[2].clone()])).unwrap();
        assert_eq!((r["url"].as_str(), r["ext"].as_str()), (Some("https://cdn.example.com/two.mp3"), Some("mp3")));
        // (measured for Seamless Mix, as a track of the app's: its stream found again by its key, through
        // the plugin; the tone's 3 s heard)
        let t = crate::track::Track::plugin(&p.id, &found[1]).unwrap();
        assert_eq!(crate::sound::loud_source(&t, None), Some(("plugin", t.key.clone())));
        core::loudness::set_plugin_resolver(Arc::new(|key: String| Box::pin(async move { stream_url_by_key(&key).await })));
        let a = rt.block_on(core::loudness::analyse("plugin", &t.key)).unwrap();
        assert!(a["lufs"].as_f64().is_some_and(|l| l < 0.0 && l > -40.0), "{a}");
        assert!(a["audible_ms"].as_u64().is_some_and(|ms| (2500..=3100).contains(&ms)), "{a}");
        let (mono, rate) = rt.block_on(core::loudness::mono_start("plugin", &t.key, 2.0)).unwrap();
        assert!(rate > 0 && mono.len() as u32 >= rate * 3 / 2, "{} at {rate}", mono.len());
        assert!(asked.lock().unwrap().iter().any(|p| p == "/tok/stream/b2"));
        // (its fetches: its own site only)
        assert!(core::plugins::host_allowed(&p.hosts, &format!("http://127.0.0.1:{wp}/tok/search")));
        assert!(!core::plugins::host_allowed(&p.hosts, "https://cdn.example.com/one.flac"));
        stop(&p.id);
    }

    #[test]
    fn the_chatbots_actions_run_their_steps() {
        let _one = one_at_a_time();
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let rt = tokio::runtime::Runtime::new().unwrap();
        let listener = rt.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
        let port = listener.local_addr().unwrap().port();
        let said: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let s2 = said.clone();
        rt.spawn(async move {
            while let Ok((tcp, _)) = listener.accept().await {
                let path = Arc::new(Mutex::new(String::new()));
                let p2 = path.clone();
                let ws = tokio_tungstenite::accept_hdr_async(tcp, move |req: &tokio_tungstenite::tungstenite::handshake::server::Request, res| { *p2.lock().unwrap() = req.uri().path().to_string(); Ok(res) }).await.unwrap();
                let (mut w, mut r) = ws.split();
                let said = s2.clone();
                if path.lock().unwrap().as_str() == "/irc" {
                    tokio::spawn(async move {
                        while let Some(Ok(Message::Text(t))) = r.next().await {
                            for line in t.split("\r\n").filter(|l| !l.is_empty()) {
                                said.lock().unwrap().push(line.to_string());
                                if line.starts_with("JOIN") {
                                    let msg = |id: &str, text: &str| format!("@badges=;display-name=Viewer;id={id};mod=0;user-id=42 :viewer!viewer@viewer.tmi.twitch.tv PRIVMSG #me :{text}\r\n");
                                    let _ = w.send(Message::Text("@display-name=Viewer;user-id=42;msg-id=viewermilestone;msg-param-category=watch-streak;msg-param-value=7 :tmi.twitch.tv USERNOTICE #me :yay\r\n".into())).await;
                                    for (id, text) in [("a", "!hello"), ("b", "!deaths"), ("c", "!deaths"), ("d", "good morning all"), ("e", "!check no"), ("f", "!check yes"), ("g", "!play take on me"),
                                        ("h", "look at bad.example.com now"), ("i", "!addquote it works on my machine"), ("j", "!quote 1"), ("k", "!enter"), ("l", "!enter"), ("m", "!winner"), ("n", "!buy"), ("o", "!points"),
                                        ("p", "!grade 85"), ("q", "!grade 20"), ("r", "!count")] {
                                        let _ = w.send(Message::Text(msg(id, text).into())).await;
                                    }
                                }
                            }
                        }
                    });
                } else {
                    let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"session_welcome"},"payload":{"session":{"id":"s1"}}}"#.into())).await;
                    let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"notification"},"payload":{"subscription":{"type":"channel.raid"},"event":{"from_broadcaster_user_name":"Small","viewers":2}}}"#.into())).await;
                    let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"notification"},"payload":{"subscription":{"type":"channel.raid"},"event":{"from_broadcaster_user_name":"Big","viewers":30}}}"#.into())).await;
                    let _ = w.send(Message::Text(r#"{"metadata":{"message_type":"notification"},"payload":{"subscription":{"type":"channel.poll.end"},"event":{"title":"Best?","choices":[{"title":"Cats","votes":3},{"title":"Dogs","votes":9}]}}}"#.into())).await;
                    tokio::spawn(async move { while r.next().await.is_some() {} });
                }
            }
        });
        let asked: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let a2 = asked.clone();
        set_app_handler(Arc::new(move |_p: &str, ask: Value, answer: Box<dyn FnOnce(Value) + Send>| {
            a2.lock().unwrap().push(ask.clone());
            answer(match ask["op"].as_str() { Some("request") => json!({ "ok": true, "message": "Added it." }), _ => json!({ "ok": true }) });
        }));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/chatbot");
        let code = std::fs::read_to_string(root.join("main.js")).unwrap()
            .replace("wss://irc-ws.chat.twitch.tv:443", &format!("ws://127.0.0.1:{port}/irc"))
            .replace("wss://eventsub.wss.twitch.tv/ws", &format!("ws://127.0.0.1:{port}/events"))
            .replace("if (await validate(token)) return token;", "return token;");
        let mut m: core::plugins::Manifest = serde_json::from_str(&std::fs::read_to_string(root.join("manifest.json")).unwrap()).unwrap();
        m.hosts.push("127.0.0.1".into());
        let pkg = core::plugins::Package { manifest: m, code, digest: String::new(), bundled: true, program: None };
        // (the actions as the Actions page keeps them: crate::flows' defaults, with what's changed)
        let t = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::TRIGGERS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let st = |id: &str, set: Value| { let mut d = crate::flows::defaults(crate::flows::STEPS, id); for (k, v) in set.as_object().unwrap() { d[k] = v.clone(); } d };
        let actions = json!([
            { "name": "Hello", "on": true, "trigger": t("command", json!({ "command": "!hello", "cooldown": 0, "usercooldown": 0 })), "steps": [st("say", json!({ "text": "Hi %user%!" }))] },
            { "name": "Deaths", "on": true, "trigger": t("command", json!({ "command": "!deaths", "cooldown": 0, "usercooldown": 0 })), "steps": [st("addvar", json!({ "name": "deaths", "keep": false })), st("say", json!({ "text": "Deaths: %var:deaths%" }))] },
            { "name": "Morning", "on": true, "trigger": t("message", json!({ "text": "morning" })), "steps": [st("say", json!({ "text": "Morning, %user%", "reply": false }))] },
            { "name": "Check", "on": true, "trigger": t("command", json!({ "command": "!check", "cooldown": 0, "usercooldown": 0 })), "steps": [st("if", json!({ "left": "%input0%", "test": "is", "right": "yes" })), st("say", json!({ "text": "Checked: %input0%" }))] },
            { "name": "Raid", "on": true, "trigger": t("event", json!({ "event": "raid", "min": 5 })), "steps": [st("say", json!({ "text": "Raid of %amount% from %user%", "reply": false }))] },
            { "name": "Play", "on": true, "trigger": t("command", json!({ "command": "!play", "cooldown": 0, "usercooldown": 0 })), "steps": [st("request", json!({}))] },
            { "name": "Off", "on": false, "trigger": t("command", json!({ "command": "!hello" })), "steps": [st("say", json!({ "text": "never" }))] },
            { "name": "No Links", "on": true, "trigger": t("filter", json!({ "rule": "links", "exempt": "mods" })), "steps": [st("say", json!({ "text": "No links, %user%", "reply": false }))] },
            { "name": "Add Quote", "on": true, "trigger": t("command", json!({ "command": "!addquote", "cooldown": 0, "usercooldown": 0 })), "steps": [st("quoteadd", json!({})), st("say", json!({ "text": "Quote #%quotenumber% added", "reply": false }))] },
            { "name": "Quote", "on": true, "trigger": t("command", json!({ "command": "!quote", "cooldown": 0, "usercooldown": 0 })), "steps": [st("quote", json!({})), st("say", json!({ "text": "Q %quote%", "reply": false }))] },
            { "name": "Enter", "on": true, "trigger": t("command", json!({ "command": "!enter", "cooldown": 0, "usercooldown": 0 })), "steps": [st("giveenter", json!({}))] },
            { "name": "Winner", "on": true, "trigger": t("command", json!({ "command": "!winner", "cooldown": 0, "usercooldown": 0 })), "steps": [st("givepick", json!({})), st("say", json!({ "text": "Winner %winner% of %entries%", "reply": false }))] },
            { "name": "Buy", "on": true, "trigger": t("command", json!({ "command": "!buy", "cooldown": 0, "usercooldown": 0 })), "steps": [st("points", json!({ "amount": -50 })), st("say", json!({ "text": "Bought", "reply": false }))] },
            { "name": "Points", "on": true, "trigger": t("command", json!({ "command": "!points", "cooldown": 0, "usercooldown": 0 })), "steps": [st("say", json!({ "text": "%user% has %points% %pointsname%", "reply": false }))] },
            { "name": "Grade", "on": true, "trigger": t("command", json!({ "command": "!grade", "cooldown": 0, "usercooldown": 0 })), "steps": [
                st("ifblock", json!({ "left": "%input0%", "test": "more", "right": "50" })), st("say", json!({ "text": "Pass %input0%", "reply": false })),
                st("else", json!({})), st("say", json!({ "text": "Fail %input0%", "reply": false })), st("endif", json!({})),
                st("math", json!({ "expr": "round((%input0% + 0.4) * 2) / 2 + max(1, 2) ^ 2", "into": "sum" })), st("say", json!({ "text": "Sum %sum%", "reply": false })),
            ] },
            { "name": "Count", "on": true, "trigger": t("command", json!({ "command": "!count", "cooldown": 0, "usercooldown": 0 })), "steps": [
                st("repeat", json!({ "times": 3 })), st("say", json!({ "text": "Loop %loop%", "reply": false })), st("endrepeat", json!({})),
                st("text", json!({ "value": "hello big world", "do": "title", "into": "t" })), st("say", json!({ "text": "T %t%", "reply": false })),
                st("stop", json!({})), st("say", json!({ "text": "never stopped", "reply": false })),
            ] },
            { "name": "First", "on": true, "trigger": t("event", json!({ "event": "firstwords" })), "steps": [st("say", json!({ "text": "First words from %user%", "reply": false }))] },
            { "name": "Streak", "on": true, "trigger": t("event", json!({ "event": "watchstreak" })), "steps": [st("say", json!({ "text": "Streak %amount% for %user%", "reply": false }))] },
            { "name": "Poll", "on": true, "trigger": t("event", json!({ "event": "pollend" })), "steps": [st("say", json!({ "text": "Poll %message% won by %winner%", "reply": false }))] },
        ]);
        let p = start(&pkg, &json!({ "token": "t", "login": "me", "userId": "1", "twitchClientId": "c", "actions": actions, "points": { "viewer": 70 }, "pointsName": "coins" }), rt.handle().clone()).unwrap();
        let line = |text: &str| { let s = said.lock().unwrap(); s.iter().any(|l| l.ends_with(&format!(":{text}"))) };
        let until = Instant::now() + Duration::from_secs(10);
        let done = || line("Hi Viewer!") && line("Deaths: 2") && line("Morning, Viewer") && line("Checked: yes") && line("Raid of 30 from Big") && line("Added it.")
            && line("No links, Viewer") && line("Quote #1 added") && line("Winner Viewer of 1") && line("Bought") && line("Viewer has 20 coins")
            && line("Pass 85") && line("Fail 20") && line("Sum 89.5") && line("Loop 3") && line("T Hello Big World") && line("First words from Viewer")
            && line("Streak 7 for Viewer") && line("Poll Best? won by Dogs");
        while !done() && Instant::now() < until { std::thread::sleep(Duration::from_millis(50)); }
        let s = said.lock().unwrap().clone();
        assert!(done(), "chat said {s:#?}");
        // (stopped where it should: no "no", no small raid, nothing from the action that's off)
        assert!(!line("Checked: no") && !line("Raid of 2 from Small") && !line("never"), "{s:#?}");
        assert!(s.iter().any(|l| l.contains(":Q #1: \"it works on my machine\" (")), "{s:#?}");
        assert!(!line("Pass 20") && !line("Fail 85") && !line("never stopped"), "{s:#?}");
        // (first words: once, for the one viewer)
        assert_eq!(s.iter().filter(|l| l.ends_with(":First words from Viewer")).count(), 1, "{s:#?}");
        assert!(asked.lock().unwrap().iter().any(|x| x["op"] == "request" && x["args"] == json!(["Viewer", "take on me", "twitch"])));
        drop(p);
        stop("chatbot");
    }
}

/// The addresses a plugin's sockets have failed to reach (since it last opened one to them)
static SOCKET_FAILED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
/// The sockets whose tries aren't logged (to an address that's failing): their closing isn't either
static SOCKET_HUSHED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<u32>>> = std::sync::LazyLock::new(Default::default);

/// Whether tries to `url` go unlogged (it failed last time). `opened`: Some(false) it failed now (true if it had
/// before, so this one isn't logged either), Some(true) it opened (true if it had failed before)
fn socket_quiet(url: &str, opened: Option<bool>) -> bool {
    let mut f = SOCKET_FAILED.lock().unwrap();
    let was = f.iter().any(|u| u == url);
    match opened {
        None => was,
        Some(false) => { if !was { f.push(url.to_string()); } was }
        Some(true) => { f.retain(|u| u != url); was }
    }
}
