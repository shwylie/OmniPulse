// OmniPulse's relay for Listen Along and Jams (a Cloudflare Worker with a Durable Object per room).
//
// The host's OmniPulse opens a room and sends what it's playing: the track, where it's at, the queue
// coming up and its own touches (start/end times, title fixes). Listeners' OmniPulse apps receive
// that and play the same songs themselves, through their own accounts and their own EQ and loudness.
// No audio passes through here, only those small updates.
//
//   POST /api/rooms                 open a room: { kind: "listen" | "jam", host }  ->  { code, hostKey, inviteKey?, joinUrl }
//   GET  /join/<code>               the page a Listen Along button opens (open in OmniPulse, or download it)
//   GET  /jam/<code>?k=<invite>     the same for a Jam invite
//   GET  /ask/<code>                the page the Discord "Ask to Jam" button opens (it asks the host)
//   GET  /api/rooms/<code>          who's hosting and what's playing (for that page)
//   GET  /ws/<code>?role=host&key=<hostKey>              the host's connection
//   GET  /ws/<code>?role=listener&name=<n>[&k=<invite>]  a listener's (a Jam needs its invite)
//   GET  /ws/<code>?role=asker&name=<n>&cid=<app id>     someone asking: in a Listen Along room, for a Jam
//        (the host is told { type: "ask", id, name, cid }, answers { type: "askReply", id, ok, url, busy },
//        the asker is told { type: "askReply", ok, url }); in a Jam, to join it (the host is told
//        { type: "joinAsk", ... }, answers { type: "admit", id, ok, url }, the asker is told
//        { type: "admitted", url } or { type: "declined" })
//   A Jam's invite lets you straight in (unless the host turned you away before). A Jam member can
//   send { type: "add", track, next }, { type: "skip", d } and { type: "move", id, to }, passed to the host to do.
//
// Shared playlists (a playlist on someone's PC, with each song's links on every platform it's on):
//   POST /api/shares                { title, by, tracks }  ->  { code, key, url }
//   PUT  /api/shares/<code>?key=<k> the same, updated
//   GET  /api/shares/<code>         the playlist (for OmniPulse to add it), with its rev (each change counts)
//   POST /api/shares/<code>/collab?key=<k>[&stop=1]   collaborative: an edit key for its invite -> { editKey }
//        (stop: no longer; a collaborative one is never let go for being idle)
//   POST /api/shares/<code>/edit?k=<key or editKey>   { op: "add", track } | { op: "remove", id } (a
//        track's snap.id), from its owner or a collaborator -> { rev }
//   GET  /p/<code>                  its page: the songs, their links, and Open in OmniPulse
//
// Settings (wrangler.toml [vars], or the Cloudflare dashboard): DOWNLOAD_URL, where "Download OmniPulse"
// points; APP_SCHEME, the app's link scheme ("omnipulse").

const ROOM_IDLE_MS = 12 * 3600 * 1000;   // a room nobody has used for this long goes away
const HOST_GRACE_MS = 90 * 1000;          // the host gone (their app closed: an update, say) this long: it's over for everyone
const MAX_LISTENERS = 50;
// (a Jam moderator's copy of the streamer's chatbot actions can be big)
const MAX_MESSAGE = 512 * 1024;
// asking to join: each app (by its id) has one request waiting at a time, a network at most two,
// a room at most ten; someone declined can't ask again in that room
const MAX_WAITING = 10;
const MAX_WAITING_PER_IP = 2;
const SHARE_IDLE_MS = 180 * 86400 * 1000;   // a shared playlist nobody has updated or opened for this long goes away
const MAX_SHARE = 1024 * 1024;
const MAX_SHARE_TRACKS = 2000;

const json = (v, status = 200) => new Response(JSON.stringify(v), {
  status,
  headers: { "content-type": "application/json", "access-control-allow-origin": "*", "cache-control": "no-store" },
});

function randomCode(n, alphabet = "abcdefghjkmnpqrstuvwxyz23456789") {
  const bytes = crypto.getRandomValues(new Uint8Array(n));
  return [...bytes].map((b) => alphabet[b % alphabet.length]).join("");
}

const esc = (s) => String(s || "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

function joinPage(env, info, appLink, ask) {
  const title = info ? (ask ? (info.kind === "jam" ? "Ask to join " + info.host + "'s Jam" : "Ask " + info.host + " to start a Jam") : info.kind === "jam" ? "Join " + info.host + "'s Jam" : "Listen along with " + info.host) : "This session has ended";
  const now = info && info.track ? `<p class="now">Now playing <b>${esc(info.track.title)}</b>${info.track.artist ? " by " + esc(info.track.artist) : ""}</p>` : "";
  const download = env.DOWNLOAD_URL || "";
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)} · OmniPulse</title>
<meta property="og:title" content="${esc(title)}"><meta property="og:description" content="Listen together on OmniPulse">
<style>
  :root { color-scheme: dark; }
  body { margin: 0; min-height: 100vh; display: grid; place-items: center; font-family: system-ui, "Segoe UI", sans-serif;
    background: radial-gradient(circle at 20% 15%, #4b4fb8, #12131c 60%); color: #fff; }
  main { width: min(420px, calc(100% - 32px)); padding: 32px; border-radius: 20px; background: rgba(15, 16, 24, 0.75); box-shadow: 0 20px 60px rgba(0,0,0,.45); text-align: center; }
  h1 { margin: 0 0 8px; font-size: 26px; }
  .now { color: #c8cbe0; margin: 0 0 22px; }
  a.btn { display: block; margin: 10px 0; padding: 13px; border-radius: 999px; font-weight: 700; text-decoration: none; }
  .open { background: #8e9bff; color: #111318; }
  .get { background: rgba(255,255,255,.1); color: #fff; }
  .small { color: #9aa0bd; font-size: 13px; margin-top: 18px; }
</style></head><body><main>
  <h1>${esc(title)}</h1>${now}
  ${info ? `<a class="btn open" id="open" href="${esc(appLink)}">Open in OmniPulse</a>` : ""}
  ${download ? `<a class="btn get" href="${esc(download)}">Download OmniPulse</a>` : ""}
  <p class="small">${info ? (download ? "Have OmniPulse? It opens by itself. If nothing happens, download it, install it, then open this link again." : "It opens in OmniPulse by itself. If nothing happens, click Open in OmniPulse.") : "Ask them to send a new link."}</p>
</main>
${info ? `<script>setTimeout(function () { location.href = ${JSON.stringify(appLink)}; }, 400);</script>` : ""}
</body></html>`;
}

const fmtLen = (ms) => { const s = Math.round((Number(ms) || 0) / 1000); return s ? Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0") : ""; };
const LINK_NAMES = { soundcloud: "SoundCloud", spotify: "Spotify", youtube: "YouTube Music", amazon: "Amazon Music" };
const httpsLink = (u) => typeof u === "string" && /^https:\/\//.test(u);

// (invite: a collaborator's link, which joins it rather than copies it)
function sharePage(env, share, appLink, invite) {
  const title = share ? share.title : "This playlist isn't shared any more";
  const download = env.DOWNLOAD_URL || "";
  const rows = share ? share.tracks.map((t, i) => {
    const links = Object.keys(LINK_NAMES).filter((k) => t.links && httpsLink(t.links[k])).map((k) => '<a href="' + esc(t.links[k]) + '" target="_blank" rel="noopener">' + LINK_NAMES[k] + "</a>").join(" · ");
    return '<li><span class="n">' + (i + 1) + '</span><span class="t"><b>' + esc(t.title) + '</b><br><span class="a">' + esc(t.artist) + '</span></span><span class="l">' + links + '</span><span class="d">' + fmtLen(t.ms) + "</span></li>";
  }).join("") : "";
  const sub = share ? (share.by ? "Shared by " + esc(share.by) + " · " : "") + share.tracks.length + (share.tracks.length === 1 ? " song" : " songs") : "Ask them to send a new link.";
  const acts = share ? '<div class="acts"><a class="btn open" href="' + esc(appLink) + '">' + (invite ? "Join in OmniPulse" : "Open in OmniPulse") + '</a>' + (download ? '<a class="btn get" href="' + esc(download) + '">Download OmniPulse</a>' : "") + "</div><ol>" + rows + "</ol>" : "";
  return '<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">' +
    "<title>" + esc(title) + " · OmniPulse</title>" +
    '<meta property="og:title" content="' + esc(title) + '"><meta property="og:description" content="A playlist from OmniPulse, with every song on SoundCloud, Spotify and YouTube Music">' +
    "<style>" +
    ":root { color-scheme: dark; }" +
    'body { margin: 0; min-height: 100vh; font-family: system-ui, "Segoe UI", sans-serif; background: radial-gradient(circle at 20% 0%, #4b4fb8, #12131c 55%) fixed; color: #fff; }' +
    "main { width: min(760px, calc(100% - 32px)); margin: 40px auto; padding: 28px; border-radius: 20px; background: rgba(15, 16, 24, 0.78); box-shadow: 0 20px 60px rgba(0,0,0,.45); box-sizing: border-box; }" +
    "h1 { margin: 0 0 6px; font-size: 28px; overflow-wrap: anywhere; }" +
    ".sub { color: #c8cbe0; margin: 0 0 18px; }" +
    ".acts { display: flex; gap: 10px; flex-wrap: wrap; margin-bottom: 18px; }" +
    "a.btn { padding: 11px 18px; border-radius: 999px; font-weight: 700; text-decoration: none; }" +
    ".open { background: #8e9bff; color: #111318; } .get { background: rgba(255,255,255,.1); color: #fff; }" +
    "ol { list-style: none; margin: 0; padding: 0; }" +
    "li { display: grid; grid-template-columns: 28px 1fr auto 44px; gap: 12px; align-items: center; padding: 9px 4px; border-top: 1px solid rgba(255,255,255,.08); }" +
    ".n, .d, .a { color: #9aa0bd; font-size: 13px; } .d { text-align: right; } .t { min-width: 0; overflow-wrap: anywhere; }" +
    ".l { font-size: 13px; text-align: right; } .l a { color: #b9c0ff; }" +
    "@media (max-width: 560px) { li { grid-template-columns: 22px 1fr 40px; } .l { grid-column: 2 / 4; text-align: left; } }" +
    "</style></head><body><main><h1>" + esc(title) + '</h1><p class="sub">' + sub + "</p>" + acts + "</main></body></html>";
}

// What a shared playlist keeps (and nothing else from what was sent)
function shareClean(body) {
  const s = (v, n) => String(v == null ? "" : v).slice(0, n);
  const tracks = (Array.isArray(body.tracks) ? body.tracks : []).slice(0, MAX_SHARE_TRACKS).map((t) => {
    const links = {};
    Object.keys(LINK_NAMES).forEach((k) => { const u = t && t.links && t.links[k]; if (httpsLink(u)) links[k] = u.slice(0, 500); });
    // (by: who added it, in a collaborative playlist)
    return { title: s(t && t.title, 300), artist: s(t && t.artist, 300), ms: Number(t && t.ms) || 0, links, snap: t && t.snap && typeof t.snap === "object" ? t.snap : null, by: s(t && t.by, 60) };
  });
  return { title: s(body.title, 200) || "Playlist", by: s(body.by, 60), tracks };
}

async function readJson(req) {
  const text = await req.text();
  if (text.length > MAX_SHARE) return { error: json({ error: "too big" }, 413) };
  try { return { body: JSON.parse(text) }; } catch (e) { return { error: json({ error: "not JSON" }, 400) }; }
}

const KICK_REDIRECT = "http://localhost:8476/kick";
const TWITCH_REDIRECT = "http://localhost:8476/twitch";

export default {
  async fetch(req, env, ctx) {
    const url = new URL(req.url);
    const parts = url.pathname.split("/").filter(Boolean);
    if (req.method === "OPTIONS") return new Response(null, { headers: { "access-control-allow-origin": "*", "access-control-allow-methods": "GET, POST, PUT", "access-control-allow-headers": "content-type" } });

    // Kick sign-ins for OmniPulse's own Kick app: Kick wants the app's secret to finish one, and a secret
    // in the app could be read out of it, so it's kept here (KICK_CLIENT_SECRET, set with wrangler secret put)
    if (req.method === "POST" && (url.pathname === "/api/kick/token" || url.pathname === "/api/kick/refresh")) {
      if (!env.KICK_CLIENT_ID || !env.KICK_CLIENT_SECRET) return json({ error: "OmniPulse's Kick app isn't set up on this relay" }, 503);
      const r = await readJson(req);
      if (r.error) return r.error;
      const b = r.body || {};
      const form = { client_id: env.KICK_CLIENT_ID, client_secret: env.KICK_CLIENT_SECRET };
      if (url.pathname === "/api/kick/token") {
        // (only the app's own address: a sign-in finished here goes back to the PC that started it)
        if (b.redirect_uri !== KICK_REDIRECT) return json({ error: "not that redirect address" }, 400);
        Object.assign(form, { grant_type: "authorization_code", code: String(b.code || ""), code_verifier: String(b.code_verifier || ""), redirect_uri: KICK_REDIRECT });
      } else {
        Object.assign(form, { grant_type: "refresh_token", refresh_token: String(b.refresh_token || "") });
      }
      const got = await fetch("https://id.kick.com/oauth/token", { method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams(form).toString() });
      return new Response(await got.text(), { status: got.status, headers: { "content-type": "application/json", "cache-control": "no-store" } });
    }

    // Twitch sign-ins for OmniPulse's own Twitch app (a Confidential one, so Twitch's own Authorize page, no
    // code to type), the same way: TWITCH_CLIENT_SECRET, set in the dashboard
    if (req.method === "POST" && (url.pathname === "/api/twitch/token" || url.pathname === "/api/twitch/refresh")) {
      if (!env.TWITCH_CLIENT_ID || !env.TWITCH_CLIENT_SECRET) return json({ error: "OmniPulse's Twitch app isn't set up on this relay" }, 503);
      const r = await readJson(req);
      if (r.error) return r.error;
      const b = r.body || {};
      const form = { client_id: env.TWITCH_CLIENT_ID, client_secret: env.TWITCH_CLIENT_SECRET };
      if (url.pathname === "/api/twitch/token") {
        if (b.redirect_uri !== TWITCH_REDIRECT) return json({ error: "not that redirect address" }, 400);
        Object.assign(form, { grant_type: "authorization_code", code: String(b.code || ""), redirect_uri: TWITCH_REDIRECT });
      } else {
        Object.assign(form, { grant_type: "refresh_token", refresh_token: String(b.refresh_token || "") });
      }
      const got = await fetch("https://id.twitch.tv/oauth2/token", { method: "POST", headers: { "content-type": "application/x-www-form-urlencoded" }, body: new URLSearchParams(form).toString() });
      return new Response(await got.text(), { status: got.status, headers: { "content-type": "application/json", "cache-control": "no-store" } });
    }

    // SoundCloud sign-ins for OmniPulse's own SoundCloud app, the same way (SC_CLIENT_SECRET, set with
    // wrangler secret put): the app sends the code (or the refresh token), this adds the app's keys
    if (req.method === "POST" && (url.pathname === "/api/soundcloud/token" || url.pathname === "/api/soundcloud/refresh")) {
      if (!env.SC_CLIENT_ID || !env.SC_CLIENT_SECRET) return json({ error: "OmniPulse's SoundCloud app isn't set up on this relay" }, 503);
      const r = await readJson(req);
      if (r.error) return r.error;
      const b = r.body || {};
      const form = { client_id: env.SC_CLIENT_ID, client_secret: env.SC_CLIENT_SECRET };
      if (url.pathname === "/api/soundcloud/token") {
        if (b.redirect_uri !== (env.SC_REDIRECT || "http://localhost:8080/callback")) return json({ error: "not that redirect address" }, 400);
        Object.assign(form, { grant_type: "authorization_code", code: String(b.code || ""), code_verifier: String(b.code_verifier || ""), redirect_uri: b.redirect_uri });
      } else {
        Object.assign(form, { grant_type: "refresh_token", refresh_token: String(b.refresh_token || "") });
      }
      const got = await fetch("https://secure.soundcloud.com/oauth/token", { method: "POST", headers: { "content-type": "application/x-www-form-urlencoded", accept: "application/json; charset=utf-8" }, body: new URLSearchParams(form).toString() });
      return new Response(await got.text(), { status: got.status, headers: { "content-type": "application/json", "cache-control": "no-store" } });
    }

    // OmniPulse's web installer: the one file to download, the same for every version (so SmartScreen comes to
    // know it); it fetches the latest installer itself. /get is the address to share
    if ((req.method === "GET" || req.method === "HEAD") && (url.pathname === "/get" || url.pathname === "/updates/setup/OmniPulse-Setup.exe") && env.UPDATES) {
      const obj = await env.UPDATES.get("setup/OmniPulse-Setup.exe");
      if (!obj) return json({ error: "not there yet" }, 404);
      return new Response(obj.body, { headers: {
        "content-type": "application/vnd.microsoft.portable-executable",
        "content-length": String(obj.size),
        "content-disposition": 'attachment; filename="OmniPulse-Setup.exe"',
        "cache-control": "public, max-age=3600",
      } });
    }

    // the native app's stable updates, from R2 (put there by scripts/release-native.mjs): latest.json (and a
    // line's own, stay-0.6/latest.json, for those who stayed on it when a big update came), and
    // the installers (betas are on GitHub). Only what's signed with OmniPulse's key is ever run by the app
    if (req.method === "GET" && parts[0] === "updates" && env.UPDATES) {
      const key = parts.slice(1).join("/");
      const ok = /^(stable|stay-\d+\.\d+)\/latest\.json$/.test(key) || /^download\/\d+\.\d+\.\d+\/OmniPulse_[\w.-]+\.exe$/.test(key) || /^x\/[0-9a-f]{32}\.omniplugin$/.test(key);
      if (!ok) return json({ error: "not found" }, 404);
      const obj = await env.UPDATES.get(key);
      if (!obj) return json({ error: "not found" }, 404);
      const latest = key.endsWith(".json");
      return new Response(obj.body, { headers: {
        "content-type": latest ? "application/json" : "application/octet-stream",
        "content-length": String(obj.size),
        // (the list: checked fresh; an installer: never changes)
        // (a file replaced in place, as these lists and the .omniplugin ones are, is checked fresh too)
        "cache-control": latest || key.endsWith(".omniplugin") ? "no-cache" : "public, max-age=31536000, immutable",
      } });
    }

    // Seamless Mix ratings from testers' apps, kept for the developer (read with RATINGS_KEY, a secret)
    if (url.pathname === "/api/mix-ratings") {
      const stub = env.RATINGS.get(env.RATINGS.idFromName("all"));
      if (req.method === "POST") {
        const text = await req.text();
        if (text.length > 512 * 1024) return json({ error: "too big" }, 413);
        let b = null;
        try { b = JSON.parse(text); } catch (e) {}
        if (!b || typeof b.install !== "string" || !/^[a-z0-9]{8,40}$/.test(b.install) || !Array.isArray(b.lines) || b.lines.length > 200) return json({ error: "not ratings" }, 400);
        return stub.fetch("https://ratings/add", { method: "POST", body: JSON.stringify({ install: b.install, lines: b.lines.filter((l) => l && typeof l === "object") }) });
      }
      if (req.method === "GET") {
        if (!env.RATINGS_KEY || req.headers.get("x-ratings-key") !== env.RATINGS_KEY) return json({ error: "not yours to read" }, 403);
        return stub.fetch("https://ratings/all?after=" + encodeURIComponent(url.searchParams.get("after") || "0"));
      }
    }

    // bug reports and feature requests from the app, kept for the developer (read with REPORTS_KEY, a secret);
    // posted to a Discord channel too, if its webhook (REPORTS_WEBHOOK, a secret) is set
    if (url.pathname === "/api/reports") {
      const stub = env.REPORTS.get(env.REPORTS.idFromName("all"));
      if (req.method === "POST") {
        const text = await req.text();
        if (text.length > 64 * 1024) return json({ error: "too long" }, 413);
        let b = null;
        try { b = JSON.parse(text); } catch (e) {}
        const s = (v, n) => String(v == null ? "" : v).slice(0, n);
        if (!b || typeof b.install !== "string" || !/^[a-z0-9]{8,40}$/.test(b.install) || !["bug", "feature"].includes(b.kind) || !s(b.text, 8000).trim()) return json({ error: "not a report" }, 400);
        const r = { install: b.install, kind: b.kind, title: s(b.title, 200), text: s(b.text, 8000), contact: s(b.contact, 100), version: s(b.version, 40), os: s(b.os, 120), extra: s(b.extra, 2000) };
        const res = await stub.fetch("https://reports/add", { method: "POST", body: JSON.stringify(r) });
        if (res.ok && env.REPORTS_WEBHOOK) {
          const head = (r.kind === "bug" ? "🐞 Bug" : "💡 Feature") + (r.title ? ": " + r.title : "");
          const body = [head, r.text, "", "Version " + (r.version || "?") + (r.os ? " · " + r.os : "") + (r.contact ? " · contact: " + r.contact : "")].join("\n").slice(0, 1900);
          ctx.waitUntil(fetch(env.REPORTS_WEBHOOK, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({ content: body, allowed_mentions: { parse: [] } }) }).catch(() => {}));
        }
        return res;
      }
      if (req.method === "GET") {
        const key = env.REPORTS_KEY || env.RATINGS_KEY;
        if (!key || req.headers.get("x-reports-key") !== key) return json({ error: "not yours to read" }, 403);
        return stub.fetch("https://reports/all?after=" + encodeURIComponent(url.searchParams.get("after") || "0"));
      }
    }

    // Ko-fi's webhooks (a tip, a membership, a shop order): kept for the app whose hook it is, which listens on
    // the hook's socket. The hook's id is its secret; the app checks Ko-fi's own Verification Token itself.
    if (parts[0] === "api" && parts[1] === "hook" && parts[2] === "kofi" && (parts.length === 4 || (parts.length === 5 && parts[4] === "ws"))) {
      const id = parts[3];
      if (!/^[a-z0-9]{20,40}$/.test(id)) return json({ error: "not found" }, 404);
      const stub = env.HOOKS.get(env.HOOKS.idFromName("kofi:" + id));
      if (parts[4] === "ws") return stub.fetch(new Request("https://hook/ws", req));
      if (req.method !== "POST") return json({ error: "Ko-fi posts here" }, 405);
      const text = await req.text();
      if (text.length > 32 * 1024) return json({ error: "too long" }, 413);
      // (Ko-fi sends a form, its data field the JSON)
      let data = "";
      try { data = new URLSearchParams(text).get("data") || ""; } catch (e) {}
      if (!data) { try { JSON.parse(text); data = text; } catch (e) {} }
      if (!data) return json({ error: "not a Ko-fi webhook" }, 400);
      return stub.fetch("https://hook/add", { method: "POST", body: data });
    }

    // Throne's and Fourthwall's webhooks, kept for the app whose hook it is (it listens on the hook's socket).
    // Throne's are checked here, against Throne's own public key; Fourthwall's are kept with their signature,
    // which the app checks against your shop's secret (never sent here).
    if (parts[0] === "api" && parts[1] === "hook" && (parts[2] === "throne" || parts[2] === "fourthwall") && (parts.length === 4 || (parts.length === 5 && parts[4] === "ws"))) {
      const kind = parts[2], id = parts[3];
      if (!/^[a-z0-9]{20,40}$/.test(id)) return json({ error: "not found" }, 404);
      const stub = env.HOOKS.get(env.HOOKS.idFromName(kind + ":" + id));
      if (parts[4] === "ws") return stub.fetch(new Request("https://hook/ws", req));
      if (req.method !== "POST") return json({ error: "webhooks post here" }, 405);
      const text = await req.text();
      if (text.length > 64 * 1024) return json({ error: "too long" }, 413);
      if (kind === "throne") {
        const ts = req.headers.get("x-signature-timestamp") || "", sig = req.headers.get("x-signature-ed25519") || "";
        if (!/^\d+$/.test(ts) || !/^[0-9a-fA-F]{128}$/.test(sig)) return json({ error: "not signed" }, 401);
        // (a delivery from long ago: not taken, so an old one can't be sent again)
        if (Math.abs(Date.now() / 1000 - Number(ts)) > 600) return json({ error: "too old" }, 401);
        if (!(await throneSigned(ts + "." + text, sig))) return json({ error: "not Throne's" }, 401);
        return stub.fetch("https://hook/add", { method: "POST", body: text });
      }
      return stub.fetch("https://hook/add", { method: "POST", body: JSON.stringify({ body: text, sig: req.headers.get("x-fourthwall-hmac-sha256") || "" }) });
    }

    // Kick's webhooks for OmniPulse's own Kick app (its Webhook URL in Kick's developer settings is this one,
    // /api/hook/kick): checked against Kick's own public key, then kept for the channel they're about, whose app
    // listens on that channel's hook's socket. A hook's address is its channel's user id and a code only the relay
    // can make, given to an app that shows Kick it's signed in as that channel.
    if (parts[0] === "api" && parts[1] === "hook" && parts[2] === "kick") {
      if (parts.length === 3 && req.method === "POST") {
        const text = await req.text();
        if (text.length > 64 * 1024) return json({ error: "too long" }, 413);
        const mid = req.headers.get("kick-event-message-id") || "", ts = req.headers.get("kick-event-message-timestamp") || "", sig = req.headers.get("kick-event-signature") || "";
        if (!mid || !ts || !sig) return json({ error: "not signed" }, 401);
        // (a delivery from long ago: not taken, so an old one can't be sent again)
        const at = Date.parse(ts);
        if (!isFinite(at) || Math.abs(Date.now() - at) > 600000) return json({ error: "too old" }, 401);
        if (!(await kickSigned(mid + "." + ts + "." + text, sig))) return json({ error: "not Kick's" }, 401);
        let body = {};
        try { body = JSON.parse(text); } catch (e) { return json({ error: "not JSON" }, 400); }
        const who = body && body.broadcaster && body.broadcaster.user_id;
        if (!who || !/^\d{1,15}$/.test(String(who))) return json({ ok: true });
        const stub = env.HOOKS.get(env.HOOKS.idFromName("kick:" + who));
        return stub.fetch("https://hook/add", { method: "POST", body: JSON.stringify({ type: req.headers.get("kick-event-type") || "", id: mid, body: text }) });
      }
      if (parts.length === 4 && parts[3] === "key" && req.method === "POST") {
        if (!env.KICK_CLIENT_SECRET) return json({ error: "OmniPulse's Kick app isn't set up on this relay" }, 503);
        const r = await readJson(req);
        if (r.error) return r.error;
        // (whose sign-in it is, as Kick says: only that channel's hook is given)
        const token = String((r.body || {}).token || "");
        if (!token || token.length > 4096) return json({ error: "no sign-in" }, 400);
        const u = await fetch("https://api.kick.com/public/v1/users", { headers: { authorization: "Bearer " + token, accept: "application/json" } });
        if (!u.ok) return json({ error: "Kick didn't know that sign-in" }, 401);
        let uid = "";
        try { uid = String((((await u.json()).data || [])[0] || {}).user_id || ""); } catch (e) {}
        if (!/^\d{1,15}$/.test(uid)) return json({ error: "Kick didn't say whose sign-in it is" }, 401);
        return json({ url: url.origin + "/api/hook/kick/" + uid + "-" + (await kickHookCode(env, uid)) });
      }
      if (parts.length === 5 && parts[4] === "ws") {
        const m = /^(\d{1,15})-([a-f0-9]{32})$/.exec(parts[3]);
        if (!m || !env.KICK_CLIENT_SECRET || m[2] !== (await kickHookCode(env, m[1]))) return json({ error: "not found" }, 404);
        return env.HOOKS.get(env.HOOKS.idFromName("kick:" + m[1])).fetch(new Request("https://hook/ws", req));
      }
      return json({ error: "not found" }, 404);
    }

    // Blends: a mix made from several people's taste (each member's top artists and songs, sent by their
    // app). A Blend's link carries its invite key; each member has their own key to change their part.
    if (url.pathname === "/api/blends" && req.method === "POST") {
      const r = await readJson(req);
      if (r.error) return r.error;
      const code = randomCode(8);
      const stub = env.BLENDS.get(env.BLENDS.idFromName(code));
      const made = await stub.fetch("https://blend/make", { method: "POST", body: JSON.stringify({ name: (r.body || {}).name, member: (r.body || {}).member }) });
      if (!made.ok) return made;
      const m = await made.json();
      return json(Object.assign(m, { code, url: url.origin + "/b/" + code + "?k=" + m.invite }));
    }
    if (parts[0] === "api" && parts[1] === "blends" && parts.length >= 3) {
      const code = parts[2];
      if (!/^[a-z0-9]{8}$/.test(code)) return json({ error: "not found" }, 404);
      const stub = env.BLENDS.get(env.BLENDS.idFromName(code));
      const k = url.searchParams.get("k") || url.searchParams.get("key") || "";
      if (parts.length === 3 && req.method === "GET") return stub.fetch("https://blend/get?k=" + encodeURIComponent(k));
      const op = parts[3] || "";
      if (parts.length === 4 && req.method === "POST" && ["join", "me", "leave", "outside", "rename"].includes(op)) {
        const r = await readJson(req);
        if (r.error) return r.error;
        return stub.fetch("https://blend/" + op + "?k=" + encodeURIComponent(k), { method: "POST", body: JSON.stringify(r.body || {}) });
      }
      return json({ error: "not found" }, 404);
    }
    if (parts[0] === "b" && parts.length === 2) {
      const code = parts[1];
      if (!/^[a-z0-9]{8}$/.test(code)) return json({ error: "not found" }, 404);
      const k = (url.searchParams.get("k") || "").replace(/[^a-z0-9]/g, "").slice(0, 40);
      const got = await env.BLENDS.get(env.BLENDS.idFromName(code)).fetch("https://blend/get?k=" + encodeURIComponent(k));
      const info = got.ok ? await got.json().catch(() => null) : null;
      const appLink = (env.APP_SCHEME || "omnipulse") + "://blend/" + code + "?k=" + k + "&relay=" + encodeURIComponent(url.origin);
      return new Response(blendPage(env, info, appLink), { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });
    }

    // shared playlists
    if (url.pathname === "/api/shares" && req.method === "POST") {
      const r = await readJson(req);
      if (r.error) return r.error;
      const code = randomCode(8), key = randomCode(32);
      const stub = env.SHARES.get(env.SHARES.idFromName(code));
      const put = await stub.fetch("https://share/put", { method: "POST", body: JSON.stringify({ key, share: shareClean(r.body), fresh: true }) });
      if (!put.ok) return put;
      return json({ code, key, url: url.origin + "/p/" + code });
    }
    // collaborative playlists: the edit key, and the edits
    if (parts[0] === "api" && parts[1] === "shares" && parts.length === 4 && req.method === "POST" && (parts[3] === "collab" || parts[3] === "edit")) {
      const code = parts[2];
      if (!/^[a-z0-9]{8}$/.test(code)) return json({ error: "not found" }, 404);
      const stub = env.SHARES.get(env.SHARES.idFromName(code));
      if (parts[3] === "collab") return stub.fetch("https://share/collab", { method: "POST", body: JSON.stringify({ key: url.searchParams.get("key") || "", stop: url.searchParams.get("stop") === "1" }) });
      const r = await readJson(req);
      if (r.error) return r.error;
      const op = r.body || {};
      const track = op.op === "add" ? shareClean({ tracks: [op.track || {}] }).tracks[0] : null;
      return stub.fetch("https://share/edit", { method: "POST", body: JSON.stringify({ k: url.searchParams.get("k") || "", op: op.op, id: String(op.id || "").slice(0, 200), track }) });
    }
    if ((parts[0] === "p" && parts.length === 2) || (parts[0] === "api" && parts[1] === "shares" && parts.length === 3)) {
      const code = parts[parts.length - 1];
      if (!/^[a-z0-9]{8}$/.test(code)) return json({ error: "not found" }, 404);
      const stub = env.SHARES.get(env.SHARES.idFromName(code));
      if (parts[0] === "api" && req.method === "PUT") {
        const r = await readJson(req);
        if (r.error) return r.error;
        return stub.fetch("https://share/put", { method: "POST", body: JSON.stringify({ key: url.searchParams.get("key") || "", share: shareClean(r.body) }) });
      }
      const got = await stub.fetch("https://share/get");
      if (parts[0] === "api") return got;
      const share = got.ok ? await got.json().catch(() => null) : null;
      // (a collaborator's invite carries its edit key on to the app)
      const e = (url.searchParams.get("e") || "").replace(/[^a-z0-9]/g, "").slice(0, 40);
      const appLink = (env.APP_SCHEME || "omnipulse") + "://playlist/" + code + "?relay=" + encodeURIComponent(url.origin) + (e ? "&e=" + e : "");
      return new Response(sharePage(env, share, appLink, !!e), { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });
    }

    // a new room
    if (req.method === "POST" && url.pathname === "/api/rooms") {
      let body = {};
      try { body = await req.json(); } catch (e) {}
      const kind = body.kind === "jam" ? "jam" : "listen";
      const code = randomCode(8);
      const hostKey = randomCode(32);
      const inviteKey = kind === "jam" ? randomCode(16) : "";
      const stub = env.ROOMS.get(env.ROOMS.idFromName(code));
      const admitted = (Array.isArray(body.admit) ? body.admit : []).filter((c) => typeof c === "string" && /^[a-z0-9]{8,40}$/.test(c)).slice(0, 5);
      await stub.fetch("https://room/init", { method: "POST", body: JSON.stringify({ kind, host: String(body.host || "Someone").slice(0, 40), hostKey, inviteKey, admitted, declined: [] }) });
      const base = url.origin;
      return json({ code, hostKey, inviteKey, joinUrl: kind === "jam" ? `${base}/jam/${code}?k=${inviteKey}` : `${base}/join/${code}` });
    }

    if (!parts.length) return Response.redirect(env.DOWNLOAD_URL || "https://github.com", 302);
    const code = (parts[0] === "api" ? parts[2] : parts[1]) || "";
    if (!/^[a-z0-9]{8}$/.test(code)) return json({ error: "not found" }, 404);
    const stub = env.ROOMS.get(env.ROOMS.idFromName(code));

    if (parts[0] === "api" && parts[1] === "rooms" && req.method === "GET") return stub.fetch("https://room/info");
    if (parts[0] === "join" || parts[0] === "jam" || parts[0] === "ask") {
      const info = await (await stub.fetch("https://room/info")).json().catch(() => null);
      const ok = info && !info.error && (parts[0] === "jam" ? info.kind === "jam" : parts[0] === "ask" || info.kind === "listen");
      const scheme = env.APP_SCHEME || "omnipulse";
      const appLink = `${scheme}://${parts[0]}/${code}` + (parts[0] === "jam" ? "?k=" + encodeURIComponent(url.searchParams.get("k") || "") + "&relay=" + encodeURIComponent(url.origin) : "?relay=" + encodeURIComponent(url.origin));
      return new Response(joinPage(env, ok ? info : null, appLink, parts[0] === "ask"), { headers: { "content-type": "text/html; charset=utf-8", "cache-control": "no-store" } });
    }
    if (parts[0] === "ws") {
      if (req.headers.get("Upgrade") !== "websocket") return json({ error: "expected a websocket" }, 426);
      return stub.fetch(req);
    }
    return json({ error: "not found" }, 404);
  },
};

// One room: who's hosting, the latest state, and everyone connected
export class Room {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
  }

  async meta() {
    return (await this.ctx.storage.get("meta")) || null;
  }

  async fetch(req) {
    const url = new URL(req.url);
    if (url.pathname === "/init") {
      const m = await req.json();
      await this.ctx.storage.put("meta", Object.assign(m, { created: Date.now(), used: Date.now() }));
      await this.ctx.storage.setAlarm(Date.now() + ROOM_IDLE_MS);
      return json({ ok: true });
    }
    const meta = await this.meta();
    if (!meta) return json({ error: "this session has ended" }, 404);
    if (url.pathname === "/info") {
      const state = (await this.ctx.storage.get("state")) || {};
      return json({ kind: meta.kind, host: meta.host, track: state.track ? { title: state.track.title, artist: state.track.artist } : null, listeners: this.listeners().length });
    }
    // a connection
    const role = url.searchParams.get("role");
    const name = String(url.searchParams.get("name") || (role === "asker" ? "Someone" : "A listener")).slice(0, 40);
    const cid = String(url.searchParams.get("cid") || "");
    const ip = req.headers.get("CF-Connecting-IP") || "";
    const hosted = this.ctx.getWebSockets("host").length > 0;
    // someone wanting in (asking, or a Jam listener not let in yet): told to wait, the host asked
    const wait = (kind) => {
      if (!/^[a-z0-9]{8,40}$/.test(cid)) return json({ error: "this needs an up-to-date OmniPulse" }, 400);
      if ((meta.declined || []).includes(cid)) return json({ error: "declined" }, 403);
      const waiting = this.ctx.getWebSockets("asker").concat(this.ctx.getWebSockets("pending")).map((w) => w.deserializeAttachment() || {});
      if (waiting.some((w) => w.cid === cid)) return json({ error: "a request is already waiting" }, 409);
      if (ip && waiting.filter((w) => w.ip === ip).length >= MAX_WAITING_PER_IP) return json({ error: "too many requests from here" }, 429);
      if (waiting.length >= MAX_WAITING) return json({ error: "they have too many requests waiting" }, 429);
      const pair = new WebSocketPair();
      const id = randomCode(10);
      this.ctx.acceptWebSocket(pair[1], [kind]);
      pair[1].serializeAttachment({ role: kind, name, id, cid, ip });
      const msg = JSON.stringify({ type: meta.kind === "jam" ? "joinAsk" : "ask", id, name, cid });
      this.ctx.getWebSockets("host").forEach((w) => { try { w.send(msg); } catch (e) {} });
      if (kind === "pending") pair[1].send(JSON.stringify({ type: "waiting", host: meta.host }));
      return new Response(null, { status: 101, webSocket: pair[0] });
    };
    if (role === "asker") {
      if (!hosted) return json({ error: "they're not here right now" }, 409);
      return wait("asker");
    }
    if (role === "host") {
      if (url.searchParams.get("key") !== meta.hostKey) return json({ error: "not the host" }, 403);
      this.ctx.getWebSockets("host").forEach((w) => { try { w.close(4000, "the host connected again"); } catch (e) {} });
      // (back after being away: everyone's told)
      if (await this.ctx.storage.get("hostGone")) {
        await this.ctx.storage.delete("hostGone");
        const back = JSON.stringify({ type: "hostBack" });
        this.listeners().forEach((w) => { try { w.send(back); } catch (e) {} });
      }
    } else {
      if (meta.kind === "jam" && url.searchParams.get("k") !== meta.inviteKey) return json({ error: "this Jam needs an invite" }, 403);
      if (this.listeners().length >= MAX_LISTENERS) return json({ error: "this session is full" }, 429);
      // a Jam: the invite is the host's say-so (only someone they've turned away is kept out)
      if (meta.kind === "jam" && (meta.declined || []).includes(cid)) return json({ error: "declined" }, 403);
    }
    const pair = new WebSocketPair();
    const id = randomCode(10);
    this.ctx.acceptWebSocket(pair[1], [role === "host" ? "host" : "listener"]);
    pair[1].serializeAttachment({ role: role === "host" ? "host" : "listener", name, id, cid });
    if (role !== "host") {
      const state = await this.ctx.storage.get("state");
      pair[1].send(JSON.stringify({ type: "hello", kind: meta.kind, host: meta.host, canAdd: meta.kind === "jam", you: id }));
      if (state) pair[1].send(JSON.stringify({ type: "state", state }));
    }
    // (the host back: anyone still waiting is asked about again)
    if (role === "host") {
      this.ctx.getWebSockets("asker").concat(this.ctx.getWebSockets("pending")).forEach((w) => {
        const x = w.deserializeAttachment() || {};
        try { pair[1].send(JSON.stringify({ type: meta.kind === "jam" ? "joinAsk" : "ask", id: x.id, name: x.name, cid: x.cid })); } catch (e) {}
      });
    }
    await this.touch();
    this.sendMembers();
    return new Response(null, { status: 101, webSocket: pair[0] });
  }

  listeners() {
    return this.ctx.getWebSockets("listener");
  }

  // (gone: a socket that's closing is still listed while its close is handled, so it's left out)
  sendMembers(gone) {
    const here = this.listeners().filter((w) => w !== gone).map((w) => w.deserializeAttachment() || {});
    const list = here.map((x) => x.name || "A listener");
    const msg = JSON.stringify({ type: "members", list });
    // (the host also gets each one's app id, to tell them apart (their Jam moderators): never the listeners)
    const forHost = JSON.stringify({ type: "members", list, people: here.map((x) => ({ name: x.name || "A listener", cid: x.cid || "" })) });
    this.ctx.getWebSockets().forEach((w) => {
      if (w === gone) return;
      const role = (w.deserializeAttachment() || {}).role;
      try { w.send(role === "host" ? forHost : msg); } catch (e) {}
    });
  }

  async touch() {
    const meta = await this.meta();
    if (!meta) return;
    meta.used = Date.now();
    await this.ctx.storage.put("meta", meta);
    await this.ctx.storage.setAlarm(Date.now() + ROOM_IDLE_MS);
  }

  async webSocketMessage(ws, raw) {
    if (typeof raw !== "string" || raw.length > MAX_MESSAGE) return;
    let m;
    try { m = JSON.parse(raw); } catch (e) { return; }
    const who = ws.deserializeAttachment() || {};
    if (who.role === "host") {
      if (m.type === "state" && m.state && typeof m.state === "object") {
        await this.ctx.storage.put("state", m.state);
        const msg = JSON.stringify({ type: "state", state: m.state });
        this.listeners().forEach((w) => { try { w.send(msg); } catch (e) {} });
        await this.touch();
      } else if ((m.type === "askReply" || m.type === "admit") && typeof m.id === "string") {
        // the host's answer, to whoever asked (a decline is kept: they can't ask again here; "busy"
        // isn't a decline, only a "not right now")
        const meta = await this.meta();
        if (!meta) return;
        const url = typeof m.url === "string" ? m.url.slice(0, 300) : "";
        this.ctx.getWebSockets("asker").concat(this.ctx.getWebSockets("pending")).forEach((w) => {
          const x = w.deserializeAttachment() || {};
          if (x.id !== m.id) return;
          if (m.ok && x.cid && !(meta.admitted || []).includes(x.cid)) meta.admitted = (meta.admitted || []).concat(x.cid).slice(-200);
          if (!m.ok && !m.busy && x.cid && !(meta.declined || []).includes(x.cid)) meta.declined = (meta.declined || []).concat(x.cid).slice(-500);
          const msg = m.type === "askReply" && x.role === "asker" && meta.kind === "listen"
            ? { type: "askReply", ok: !!m.ok, url, host: meta.host || "", busy: !!m.busy }
            : m.ok ? { type: "admitted", url, host: meta.host || "" } : { type: "declined", host: meta.host || "" };
          try { w.send(JSON.stringify(msg)); w.close(1000, "answered"); } catch (e) {}
        });
        await this.ctx.storage.put("meta", meta);
      } else if (m.type === "to" && typeof m.cid === "string" && m.msg && typeof m.msg === "object" && ["role", "actions", "said"].includes(m.msg.type)) {
        // (the host to one member: whether they're a Jam moderator, the chatbot's actions they asked for, or a word)
        const msg = JSON.stringify(m.msg);
        this.listeners().forEach((w) => { if ((w.deserializeAttachment() || {}).cid === m.cid) { try { w.send(msg); } catch (e) {} } });
      } else if (m.type === "end") {
        const msg = JSON.stringify({ type: "ended" });
        this.listeners().forEach((w) => { try { w.send(msg); w.close(1000, "ended"); } catch (e) {} });
        await this.ctx.storage.deleteAll();
      }
      return;
    }
    // a Jam member adding a song: passed to the host, who adds it
    const meta = await this.meta();
    if (m.type === "add" && meta && meta.kind === "jam" && m.track && typeof m.track === "object") {
      const msg = JSON.stringify({ type: "add", track: m.track, next: !!m.next, by: who.name || "A listener", cid: who.cid || "" });
      this.ctx.getWebSockets("host").forEach((w) => { try { w.send(msg); } catch (e) {} });
    }
    // ...or moving one in the queue (its id, to its new place after what's playing)
    if (m.type === "move" && meta && meta.kind === "jam" && typeof m.id === "string") {
      const msg = JSON.stringify({ type: "move", id: m.id.slice(0, 200), to: Math.max(1, Math.min(200, Number(m.to) || 1)), by: who.name || "A listener", cid: who.cid || "" });
      this.ctx.getWebSockets("host").forEach((w) => { try { w.send(msg); } catch (e) {} });
    }
    // ...or skipping (back or on): the host's player does it, for everyone
    if (m.type === "skip" && meta && meta.kind === "jam") {
      const msg = JSON.stringify({ type: "skip", d: m.d === -1 ? -1 : 1, by: who.name || "A listener", cid: who.cid || "" });
      this.ctx.getWebSockets("host").forEach((w) => { try { w.send(msg); } catch (e) {} });
    }
    // ...or, a Jam moderator's: a song taken out, the chatbot's actions asked for, or changed (the host's app checks
    // they're one of its Jam moderators, by their app id)
    if (meta && meta.kind === "jam" && (m.type === "remove" || m.type === "actionsGet" || m.type === "actionsSet")) {
      const out = { type: m.type, by: who.name || "A listener", cid: who.cid || "" };
      if (m.type === "remove" && typeof m.id === "string") out.id = m.id.slice(0, 200);
      if (m.type === "actionsSet" && Array.isArray(m.actions)) out.actions = m.actions;
      const msg = JSON.stringify(out);
      this.ctx.getWebSockets("host").forEach((w) => { try { w.send(msg); } catch (e) {} });
    }
  }

  async webSocketClose(ws) {
    try { ws.close(); } catch (e) {}
    const who = ws.deserializeAttachment() || {};
    // the host gone, and not back on another connection: everyone's told, and if they're not back
    // within a minute and a half, it's over (their app closed for an update comes back sooner)
    if (who.role === "host" && !this.ctx.getWebSockets("host").some((w) => w !== ws)) {
      const meta = await this.meta();
      if (meta) {
        await this.ctx.storage.put("hostGone", Date.now());
        const away = JSON.stringify({ type: "hostAway" });
        this.listeners().forEach((w) => { try { w.send(away); } catch (e) {} });
        await this.ctx.storage.setAlarm(Date.now() + HOST_GRACE_MS);
      }
    }
    // someone who asked (or was waiting to be let in), gone before an answer: the host's prompt goes too
    if (who.role === "asker" || who.role === "pending") {
      const msg = JSON.stringify({ type: "askGone", id: who.id });
      this.ctx.getWebSockets("host").forEach((w) => { try { w.send(msg); } catch (e) {} });
      return;
    }
    this.sendMembers(ws);
  }

  async webSocketError(ws) {
    this.sendMembers(ws);
  }

  // nobody's used it in a while: it goes (or its host has been gone too long)
  async alarm() {
    const gone = await this.ctx.storage.get("hostGone");
    if (gone && !this.ctx.getWebSockets("host").length) {
      if (Date.now() - gone >= HOST_GRACE_MS) {
        const msg = JSON.stringify({ type: "ended", why: "hostGone" });
        this.ctx.getWebSockets().forEach((w) => { try { w.send(msg); w.close(1000, "ended"); } catch (e) {} });
        await this.ctx.storage.deleteAll();
        return;
      }
      await this.ctx.storage.setAlarm(gone + HOST_GRACE_MS);
      return;
    }
    const meta = await this.meta();
    if (meta && Date.now() - (meta.used || 0) < ROOM_IDLE_MS) {
      await this.ctx.storage.setAlarm((meta.used || Date.now()) + ROOM_IDLE_MS);
      return;
    }
    this.ctx.getWebSockets().forEach((w) => { try { w.close(1000, "ended"); } catch (e) {} });
    await this.ctx.storage.deleteAll();
  }
}

// A Blend's join page: who's in it, and Open in OmniPulse
function blendPage(env, info, appLink) {
  const names = info && Array.isArray(info.people) ? info.people : [];
  const who = names.length ? (names.length === 1 ? names[0] : names.slice(0, -1).join(", ") + " and " + names[names.length - 1]) : "";
  const title = info ? "Join the Mixtape " + (info.name || "") : "This Mixtape isn't there any more";
  const download = env.DOWNLOAD_URL || "";
  return `<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>${esc(title)} · OmniPulse</title>
<meta property="og:title" content="${esc(title)}"><meta property="og:description" content="One mix made from all your music tastes, on OmniPulse">
<style>
  :root { color-scheme: dark; }
  body { margin: 0; min-height: 100vh; display: grid; place-items: center; font-family: system-ui, "Segoe UI", sans-serif;
    background: radial-gradient(circle at 15% 10%, #ff5a7a, transparent 45%), radial-gradient(circle at 85% 90%, #5a7bff, transparent 50%), #12131c; color: #fff; }
  main { width: min(420px, calc(100% - 32px)); padding: 32px; border-radius: 20px; background: rgba(15, 16, 24, 0.78); box-shadow: 0 20px 60px rgba(0,0,0,.45); text-align: center; }
  h1 { margin: 0 0 8px; font-size: 26px; overflow-wrap: anywhere; }
  .who { color: #c8cbe0; margin: 0 0 22px; }
  a.btn { display: block; margin: 10px 0; padding: 13px; border-radius: 999px; font-weight: 700; text-decoration: none; }
  .open { background: #ff8aa2; color: #111318; } .get { background: rgba(255,255,255,.1); color: #fff; }
  .small { color: #9aa0bd; font-size: 13px; margin-top: 18px; }
</style></head><body><main>
  <h1>${esc(title)}</h1>
  ${who ? `<p class="who">With ${esc(who)}</p>` : ""}
  ${info ? `<a class="btn open" href="${esc(appLink)}">Open in OmniPulse</a>` : ""}
  ${download ? `<a class="btn get" href="${esc(download)}">Download OmniPulse</a>` : ""}
  <p class="small">${info ? "Joining shares your top artists and songs with the people in it." : "Ask them to send a new link."}</p>
</main>
${info ? `<script>setTimeout(function () { location.href = ${JSON.stringify(appLink)}; }, 400);</script>` : ""}
</body></html>`;
}

const BLEND_IDLE_MS = 180 * 86400 * 1000;   // a Blend nobody has opened or changed for this long goes away
const BLEND_MEMBERS = 10, BLEND_OUTSIDE = 10;

// A member's taste, as kept: their top artists (name, weight) and songs (as a shared playlist's tracks)
function tasteClean(t) {
  const s = (v, n) => String(v == null ? "" : v).slice(0, n);
  const artists = (Array.isArray(t && t.artists) ? t.artists : []).slice(0, 100).map((a) => ({ n: s(a && a.n, 120), w: Math.max(0, Math.min(1e6, Number(a && a.w) || 0)) })).filter((a) => a.n);
  const tracks = shareClean({ tracks: (Array.isArray(t && t.tracks) ? t.tracks : []).slice(0, 150) }).tracks
    .map((x, i) => Object.assign(x, { w: Math.max(0, Math.min(1e6, Number(((t.tracks[i] || {}).w)) || 0)) }));
  return { artists, tracks };
}

// One Blend: its name, its invite key, its members (with their keys and tastes) and the friends added by a
// public profile (SoundCloud or Last.fm), whose taste each member's app reads itself
export class Blend {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
  }

  async fetch(req) {
    const url = new URL(req.url);
    const k = url.searchParams.get("k") || "";
    const body = req.method === "POST" ? await req.json().catch(() => ({})) : {};
    const name = (v) => String(v == null ? "" : v).trim().slice(0, 40);
    let b = await this.ctx.storage.get("blend");
    const save = async () => {
      b.used = Date.now();
      b.rev = (b.rev || 0) + 1;
      await this.ctx.storage.put("blend", b);
      await this.ctx.storage.setAlarm(Date.now() + BLEND_IDLE_MS);
    };
    const add = (m) => {
      const one = { id: randomCode(10), key: randomCode(32), name: name(m && m.name) || "Someone", taste: tasteClean((m && m.taste) || {}), at: Date.now() };
      b.members.push(one);
      return one;
    };
    if (url.pathname === "/make") {
      if (b) return json({ error: "taken" }, 409);
      b = { name: name(body.name) || "Mixtape", invite: randomCode(16), members: [], outside: [] };
      const me = add(body.member);
      await save();
      return json({ invite: b.invite, id: me.id, key: me.key });
    }
    if (!b) return json({ error: "this Mixtape isn't there any more" }, 404);
    const me = b.members.find((m) => m.key === k);
    const view = (full) => ({
      name: b.name, rev: b.rev || 0,
      people: b.members.map((m) => m.name).concat(b.outside.map((o) => o.name)),
      members: full ? b.members.map((m) => ({ id: m.id, name: m.name, taste: m.taste, at: m.at })) : undefined,
      outside: full ? b.outside : undefined,
      invite: full ? b.invite : undefined,
    });
    if (url.pathname === "/get") {
      if (!me && k !== b.invite) return json({ error: "not found" }, 404);
      b.used = Date.now();
      await this.ctx.storage.put("blend", b);
      return json(view(!!me));
    }
    if (url.pathname === "/join") {
      if (k !== b.invite) return json({ error: "That invite has changed: ask for a new link." }, 403);
      if (b.members.length >= BLEND_MEMBERS) return json({ error: "This Mixtape is full: it has " + BLEND_MEMBERS + " people already." }, 409);
      const one = add(body.member);
      await save();
      return json(Object.assign(view(true), { id: one.id, key: one.key }));
    }
    if (!me) return json({ error: "not yours to change" }, 403);
    if (url.pathname === "/me") {
      if (body.name != null) me.name = name(body.name) || me.name;
      if (body.taste) me.taste = tasteClean(body.taste);
      me.at = Date.now();
    } else if (url.pathname === "/leave") {
      b.members = b.members.filter((m) => m !== me);
      if (!b.members.length) { await this.ctx.storage.deleteAll(); return json({ ok: true }); }
    } else if (url.pathname === "/rename") {
      b.name = name(body.name) || b.name;
    } else if (url.pathname === "/outside") {
      if (body.op === "add") {
        const kind = body.kind === "lastfm" ? "lastfm" : body.kind === "soundcloud" ? "soundcloud" : "";
        const ref = String(body.ref || "").slice(0, 200);
        if (!kind || !ref) return json({ error: "who?" }, 400);
        if (b.outside.length >= BLEND_OUTSIDE) return json({ error: "This Mixtape has " + BLEND_OUTSIDE + " friends from outside OmniPulse already." }, 409);
        if (!b.outside.some((o) => o.kind === kind && o.ref.toLowerCase() === ref.toLowerCase())) b.outside.push({ id: randomCode(10), kind, ref, name: name(body.name) || ref.slice(0, 40), by: me.id });
      } else if (body.op === "remove") {
        b.outside = b.outside.filter((o) => o.id !== String(body.id || ""));
      } else return json({ error: "unknown change" }, 400);
    } else return json({ error: "not found" }, 404);
    await save();
    return json(view(true));
  }

  async alarm() {
    const b = await this.ctx.storage.get("blend");
    if (b && Date.now() - (b.used || 0) < BLEND_IDLE_MS) {
      await this.ctx.storage.setAlarm((b.used || Date.now()) + BLEND_IDLE_MS);
      return;
    }
    await this.ctx.storage.deleteAll();
  }
}

// One shared playlist: what it holds, and the key its owner updates it with
export class Share {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
  }

  async fetch(req) {
    const url = new URL(req.url);
    const meta = await this.ctx.storage.get("meta");
    if (url.pathname === "/put") {
      const m = await req.json();
      if (m.fresh ? !!meta : !meta || m.key !== meta.key) return json({ error: "not yours to change" }, 403);
      await this.ctx.storage.put("meta", { key: meta ? meta.key : m.key, editKey: meta ? meta.editKey : undefined, used: Date.now() });
      const old = await this.ctx.storage.get("share");
      await this.ctx.storage.put("share", Object.assign(m.share, { rev: ((old && old.rev) || 0) + 1, collab: !!(meta && meta.editKey) }));
      await this.ctx.storage.setAlarm(Date.now() + SHARE_IDLE_MS);
      return json({ ok: true });
    }
    if (!meta) return json({ error: "this playlist isn't shared any more" }, 404);
    if (url.pathname === "/collab") {
      const m = await req.json();
      if (m.key !== meta.key) return json({ error: "not yours to change" }, 403);
      // the owner stopping it: the edit key goes (collaborators keep their copies, no longer joined)
      if (m.stop) {
        delete meta.editKey;
        const share = await this.ctx.storage.get("share");
        if (share) { share.collab = false; share.rev = (share.rev || 0) + 1; await this.ctx.storage.put("share", share); }
        await this.ctx.storage.put("meta", meta);
        return json({ ok: true });
      }
      if (!meta.editKey) {
        meta.editKey = randomCode(24);
        const share = await this.ctx.storage.get("share");
        if (share) { share.collab = true; await this.ctx.storage.put("share", share); }
      }
      meta.used = Date.now();
      await this.ctx.storage.put("meta", meta);
      return json({ editKey: meta.editKey });
    }
    if (url.pathname === "/edit") {
      const m = await req.json();
      if (!m.k || (m.k !== meta.key && m.k !== meta.editKey)) return json({ error: "not yours to change" }, 403);
      const share = (await this.ctx.storage.get("share")) || { title: "Playlist", tracks: [] };
      const idOf = (t) => (t && t.snap && t.snap.id != null ? String(t.snap.id) : "");
      if (m.op === "add" && m.track) {
        if (!share.tracks.some((t) => idOf(t) && idOf(t) === idOf(m.track)) && share.tracks.length < MAX_SHARE_TRACKS) share.tracks.push(m.track);
      } else if (m.op === "remove" && m.id) {
        share.tracks = share.tracks.filter((t) => idOf(t) !== m.id);
      } else return json({ error: "unknown edit" }, 400);
      share.rev = (share.rev || 0) + 1;
      await this.ctx.storage.put("share", share);
      meta.used = Date.now();
      await this.ctx.storage.put("meta", meta);
      await this.ctx.storage.setAlarm(Date.now() + SHARE_IDLE_MS);
      return json({ rev: share.rev });
    }
    meta.used = Date.now();
    await this.ctx.storage.put("meta", meta);
    await this.ctx.storage.setAlarm(Date.now() + SHARE_IDLE_MS);
    return json(await this.ctx.storage.get("share"));
  }

  async alarm() {
    const meta = await this.ctx.storage.get("meta");
    // a collaborative one stays for as long as it's collaborative (only stopping it lets it go)
    if (meta && meta.editKey) {
      await this.ctx.storage.setAlarm(Date.now() + SHARE_IDLE_MS);
      return;
    }
    if (meta && Date.now() - (meta.used || 0) < SHARE_IDLE_MS) {
      await this.ctx.storage.setAlarm((meta.used || Date.now()) + SHARE_IDLE_MS);
      return;
    }
    await this.ctx.storage.deleteAll();
  }
}

// A webhook's deliveries (Ko-fi's): the last 50, a week at most, sent on to whoever's listening on its socket.
// A socket says {"after": n} for those after n it missed, or {"after": "now"} for none (where it's up to)
// Throne's webhook key (Ed25519, public: from Throne's webhook help page), and whether a delivery's its
const THRONE_KEY = "MCowBQYDK2VwAyEAPXbUfxh7XL4SYUVcfhmYMIbxvtR9E9LDd8gPJ1PwSD8=";
// Kick's webhooks' signature: RSA (PKCS#1 v1.5, SHA-256) over "message id.timestamp.body", with Kick's public key
// (fetched, as Kick may change it: once again if a signature doesn't match the one we have)
let kickKey = null, kickKeyAt = 0;
async function kickKeyGet(fresh) {
  // (fetched again at most every five minutes, however many unsigned ones come in)
  if (kickKey && (!fresh || Date.now() - kickKeyAt < 300000)) return kickKey;
  kickKeyAt = Date.now();
  const text = await (await fetch("https://api.kick.com/public/v1/public-key", { headers: { accept: "application/json" } })).text();
  let pem = text;
  try { const j = JSON.parse(text); pem = (j.data && (j.data.public_key || j.data.publicKey)) || j.public_key || text; } catch (e) {}
  const b64 = String(pem).replace(/-----[^-]+-----/g, "").replace(/\\n/g, "").replace(/\s+/g, "");
  const der = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
  kickKey = await crypto.subtle.importKey("spki", der, { name: "RSASSA-PKCS1-v1_5", hash: "SHA-256" }, false, ["verify"]);
  return kickKey;
}
async function kickSigned(message, sigB64) {
  let sig;
  try { sig = Uint8Array.from(atob(sigB64), (c) => c.charCodeAt(0)); } catch (e) { return false; }
  const data = new TextEncoder().encode(message);
  for (const fresh of [false, true]) {
    try { if (await crypto.subtle.verify("RSASSA-PKCS1-v1_5", await kickKeyGet(fresh), sig, data)) return true; } catch (e) {}
  }
  return false;
}
// A channel's hook code: made from its user id with the app's secret, so only the relay can make one
async function kickHookCode(env, uid) {
  const key = await crypto.subtle.importKey("raw", new TextEncoder().encode(String(env.KICK_CLIENT_SECRET)), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  const mac = new Uint8Array(await crypto.subtle.sign("HMAC", key, new TextEncoder().encode("kick-hook:" + uid)));
  return Array.from(mac.slice(0, 16), (x) => x.toString(16).padStart(2, "0")).join("");
}

let throneKey = null;
async function throneSigned(message, sigHex) {
  try {
    if (!throneKey) {
      const der = Uint8Array.from(atob(THRONE_KEY), (c) => c.charCodeAt(0));
      try { throneKey = await crypto.subtle.importKey("spki", der, { name: "Ed25519" }, false, ["verify"]); }
      catch (e) { throneKey = await crypto.subtle.importKey("spki", der, { name: "NODE-ED25519", namedCurve: "NODE-ED25519" }, false, ["verify"]); }
    }
    const sig = Uint8Array.from(sigHex.match(/../g).map((h) => parseInt(h, 16)));
    return await crypto.subtle.verify(throneKey.algorithm.name === "Ed25519" ? "Ed25519" : { name: "NODE-ED25519" }, throneKey, sig, new TextEncoder().encode(message));
  } catch (e) { return false; }
}

export class Hooks {
  constructor(ctx) {
    this.ctx = ctx;
    this.sql = ctx.storage.sql;
    this.sql.exec("CREATE TABLE IF NOT EXISTS h (n INTEGER PRIMARY KEY AUTOINCREMENT, got INTEGER, data TEXT)");
  }

  last() { return this.sql.exec("SELECT MAX(n) AS n FROM h").toArray()[0].n || 0; }

  async fetch(req) {
    const url = new URL(req.url);
    if (url.pathname === "/add") {
      const data = await req.text(), now = Date.now();
      this.sql.exec("INSERT INTO h (got, data) VALUES (?, ?)", now, data);
      const n = this.last();
      this.sql.exec("DELETE FROM h WHERE got < ? OR n <= ?", now - 7 * 86400000, n - 50);
      const msg = JSON.stringify({ n, got: now, data });
      for (const ws of this.ctx.getWebSockets()) { try { ws.send(msg); } catch (e) {} }
      return json({ ok: true });
    }
    if (url.pathname === "/ws") {
      if (req.headers.get("upgrade") !== "websocket") return json({ error: "a socket only" }, 426);
      const pair = new WebSocketPair();
      this.ctx.acceptWebSocket(pair[1]);
      return new Response(null, { status: 101, webSocket: pair[0] });
    }
    return json({ error: "not found" }, 404);
  }

  async webSocketMessage(ws, msg) {
    let m = null;
    try { m = JSON.parse(String(msg)); } catch (e) { return; }
    if (!m || m.after == null) return;
    if (m.after !== "now") for (const r of this.sql.exec("SELECT n, got, data FROM h WHERE n > ? ORDER BY n", Number(m.after) || 0).toArray()) ws.send(JSON.stringify(r));
    ws.send(JSON.stringify({ caught: true, n: this.last() }));
  }

  async webSocketClose(ws, code) { try { ws.close(code, "bye"); } catch (e) {} }
}

// Seamless Mix ratings: one list of them, each with the install it came from and when it arrived
export class Reports {
  constructor(ctx) {
    this.sql = ctx.storage.sql;
    this.sql.exec("CREATE TABLE IF NOT EXISTS r (n INTEGER PRIMARY KEY AUTOINCREMENT, install TEXT, got INTEGER, report TEXT)");
  }

  async fetch(req) {
    const url = new URL(req.url);
    if (url.pathname === "/add") {
      const b = await req.json();
      const now = Date.now();
      // (one a minute from an install, and 20 a day: enough for anyone, not enough to flood it)
      const last = this.sql.exec("SELECT MAX(got) AS t, COUNT(*) AS c FROM r WHERE install = ? AND got > ?", b.install, now - 86400000).toArray()[0];
      if (last && last.t && now - last.t < 60000) return json({ error: "Wait a minute before sending another." }, 429);
      if (last && last.c >= 20) return json({ error: "That's a lot of reports today: try again tomorrow, or message @shwylie on Discord." }, 429);
      this.sql.exec("INSERT INTO r (install, got, report) VALUES (?, ?, ?)", b.install, now, JSON.stringify(b));
      return json({ ok: true });
    }
    const after = Number(url.searchParams.get("after") || 0) || 0;
    const rows = this.sql.exec("SELECT n, install, got, report FROM r WHERE n > ? ORDER BY n LIMIT 2000", after).toArray();
    const out = rows.map((x) => JSON.stringify(Object.assign({ n: x.n, got: x.got }, JSON.parse(x.report)))).join("\n");
    return new Response(out + (out ? "\n" : ""), { headers: { "content-type": "application/x-ndjson", "cache-control": "no-store" } });
  }
}

export class Ratings {
  constructor(ctx) {
    this.sql = ctx.storage.sql;
    this.sql.exec("CREATE TABLE IF NOT EXISTS r (n INTEGER PRIMARY KEY AUTOINCREMENT, install TEXT, got INTEGER, line TEXT)");
  }

  async fetch(req) {
    const url = new URL(req.url);
    if (url.pathname === "/add") {
      const b = await req.json();
      const now = Date.now();
      // (the app sends once each launch: more than one a minute from an install isn't the app)
      const last = this.sql.exec("SELECT MAX(got) AS t FROM r WHERE install = ?", b.install).toArray()[0];
      if (last && last.t && now - last.t < 60000) return json({ error: "too soon" }, 429);
      for (const l of b.lines) this.sql.exec("INSERT INTO r (install, got, line) VALUES (?, ?, ?)", b.install, now, JSON.stringify(l).slice(0, 64 * 1024));
      return json({ ok: true, kept: b.lines.length });
    }
    // (as JSON lines, after the one numbered "after": so a download can carry on where the last stopped)
    const after = Number(url.searchParams.get("after") || 0) || 0;
    const rows = this.sql.exec("SELECT n, install, got, line FROM r WHERE n > ? ORDER BY n LIMIT 5000", after).toArray();
    const out = rows.map((x) => JSON.stringify({ n: x.n, install: x.install, got: x.got, rating: JSON.parse(x.line) })).join("\n");
    return new Response(out + (out ? "\n" : ""), { headers: { "content-type": "application/x-ndjson", "cache-control": "no-store" } });
  }
}
