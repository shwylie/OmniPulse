// OmniPulse Chatbot: your chat's song requests, your actions (a trigger, then its steps, as Streamer.bot's),
// and your channel's events as alerts.
// Twitch: signed in by device code (your own Client ID), chat over Twitch's IRC WebSocket (as your
// channel, or a bot account), events over EventSub's WebSocket.

const S = () => OmniPulse.settings;

// ---------- Co-Stream: guest streamers' accounts beside yours for one event (several channels, one feed, one
// PC): their chat and their follows, subs, gifts, bits and raids come in with yours, each marked with whose
// channel it is. Their sign-ins live only while the event's on: switching it off signs them out and forgets them.
// A guest can also be added by their channel's name, with nothing signed in (Twitch, Kick, YouTube): their chat is
// read as anyone can read it, and nothing's sent as them.
// (keys: sharedOn; sharedGuests: a list, each { plat: "twitch" | "kick" | "youtube", login, userId, token, refresh,
// slug, byName }) ----------
const sharedOn = () => yes(S().sharedOn);
function guests() { try { const l = JSON.parse(S().sharedGuests || "[]"); return Array.isArray(l) ? l.filter((g) => g && typeof g === "object") : []; } catch (e) { return []; } }
async function saveGuests(list) { const keep = { sharedGuests: JSON.stringify(list) }; await OmniPulse.app.saveSettings(keep); Object.assign(OmniPulse.settings, keep); }
const twitchGuests = () => (sharedOn() ? guests().filter((g) => g.plat === "twitch" && g.login && (g.token || g.byName)) : []);
// (the ones signed in: what's asked of Twitch for them, or sent as them, needs their own sign-in)
const twitchGuestsIn = () => twitchGuests().filter((g) => g.token);
const ytGuests = () => (sharedOn() ? guests().filter((g) => g.plat === "youtube" && g.slug) : []);
// (a guest's name in the lists the docks get: Twitch by login, Kick and YouTube by their short name)
const guestName = (g) => (g.plat === "twitch" ? String(g.login).toLowerCase() : String(g.slug || ""));
const kickGuests = () => (sharedOn() ? guests().filter((g) => g.plat === "kick" && g.slug) : []);
const guestByChannel = (ch) => twitchGuests().find((g) => String(g.login).toLowerCase() === String(ch || "").replace(/^#/, "").toLowerCase()) || null;
const kickGuestBySlug = (slug) => kickGuests().find((g) => g.slug === String(slug || "").toLowerCase()) || null;
const isGuestChannel = (ch) => !!guestByChannel(ch);
// (a guest's name in a "who": "guest:<login>" for Twitch, "kickguest:<slug>" for Kick)
const guestOfWho = (who) => (String(who || "").startsWith("guest:") ? twitchGuests().find((g) => String(g.login).toLowerCase() === who.slice(6).toLowerCase()) || guests().find((g) => g.plat === "twitch" && String(g.login).toLowerCase() === who.slice(6).toLowerCase()) : null);
const kickGuestOfWho = (who) => (String(who || "").startsWith("kickguest:") ? guests().find((g) => g.plat === "kick" && g.slug === who.slice(10).toLowerCase()) || null : null);
// (each guest's connections: Twitch by login { chat, events }; Kick by slug { s, refresh })
const guestConns = new Map(), kickGuestConns = new Map();
// (whose chat the message being answered came from, so the reply goes back there)
let replyChannel = "", replyKickGuest = "";
function asWho(who) { return who === "bot" ? "as the bot account" : who === "guest" ? "as the guest streamer, with their own account" : "as your channel"; }
// (a guest signed in: added to the list, or their entry made new; never your own channel)
async function guestKeep(entry) {
  const list = guests().filter((g) => !(g.plat === entry.plat && (entry.plat === "twitch" ? String(g.login).toLowerCase() === String(entry.login).toLowerCase() : g.slug === entry.slug)));
  list.push(entry);
  await saveGuests(list);
}
const TWITCH_SCOPES_CHANNEL = [
  "chat:read", "chat:edit", "user:read:chat", "moderator:read:followers", "channel:read:subscriptions", "bits:read",
  "channel:read:hype_train", "channel:read:polls", "moderator:read:shoutouts", "channel:read:redemptions",
  "moderator:manage:banned_users", "moderator:manage:shoutouts", "moderator:manage:chat_messages",
  "moderator:manage:announcements", "channel:manage:broadcast", "clips:edit", "channel:read:ads",
  "channel:read:predictions", "channel:read:vips", "moderation:read", "channel:read:charity",
  "channel:manage:polls", "channel:manage:predictions", "channel:manage:redemptions", "channel:edit:commercial",
  "channel:manage:raids", "moderator:manage:chat_settings", "channel:manage:vips", "channel:manage:moderators",
  "moderator:manage:shield_mode", "moderator:read:shield_mode", "user:read:emotes", "moderator:read:chatters",
  // (the Mod Suite's too, as it shares this sign-in: the channels you moderate, and AutoMod's held messages)
  "user:read:moderated_channels", "moderator:manage:automod",
  // (A Viewer Banned's: Twitch's channel.ban needs it)
  "channel:moderate",
].join(" ");
const TWITCH_SCOPES_BOT = "chat:read chat:edit";

// ---------- signing in (Twitch's device code flow: no secret, no redirect) ----------
async function form(url, fields) {
  const body = Object.entries(fields).map(([k, v]) => encodeURIComponent(k) + "=" + encodeURIComponent(v)).join("&");
  const r = await OmniPulse.fetch(url, { method: "POST", headers: { "Content-Type": "application/x-www-form-urlencoded" }, body });
  let j = {};
  try { j = await r.json(); } catch (e) {}
  return { ok: r.ok, status: r.status, j };
}

// Signing in: the code given at once (a call gets 25 s, and signing in takes as long as it takes), the
// rest waited for in the background, said on the app's status line when it's done
// (copy: its link copied, not opened, for a browser of your choice: a private window, signed in as the bot
// while your own account stays signed in where it is)
async function signIn(who, scopes, values, copy) {
  let said = null;
  const first = new Promise((ok) => { said = ok; });
  signInFlow(who, scopes, values, said, copy).then((msg) => { if (msg) { said(msg); OmniPulse.app.say(msg); } }, (e) => { said("Couldn't sign in: " + e.message); });
  return first;
}

// A sign-in's page: opened in your browser, or its link copied for you to open where you like
async function signInPage(url, copy) {
  if (copy) await OmniPulse.app.copyText(url);
  else OmniPulse.app.openUrl(url);
}

// OmniPulse's own Twitch app: Twitch's Authorize page, its answer caught on this PC, finished by the relay
const TWITCH_REDIRECT = "http://localhost:" + 8476 + "/twitch";
async function twitchCodeFlow(who, scopes, clientId, relay, said, copy) {
  const state = randomText(24);
  // (the bot: Twitch asked to show whose account it is, so it isn't signed in as you by mistake)
  const q = { client_id: clientId, redirect_uri: TWITCH_REDIRECT, response_type: "code", scope: scopes, state };
  if (who === "bot" || who === "guest") q.force_verify = "true";
  const waiting = OmniPulse.app.awaitRedirect(8476, "/twitch");
  await signInPage("https://id.twitch.tv/oauth2/authorize?" + Object.entries(q).map(([k, x]) => k + "=" + encodeURIComponent(x)).join("&"), copy);
  const as = asWho(who);
  said(copy
    ? "Sign-in link copied. Within five minutes, paste it into a private window on this PC, sign in " + as + ", and click Authorize."
    : "Twitch is open in your browser. Sign in " + as + " and click Authorize.");
  const back = await waiting;
  const got = {};
  String(back.query || "").split("&").forEach((kv) => { const i = kv.indexOf("="); if (i > 0) got[kv.slice(0, i)] = decodeURIComponent(kv.slice(i + 1).replace(/\+/g, " ")); });
  if (got.error) return "Twitch's sign-in didn't finish: " + (got.error_description || got.error);
  if (got.state !== state || !got.code) return "Twitch's sign-in didn't come back as it should: try again.";
  const t = await viaRelay(relay, "twitch", "token", { code: got.code, redirect_uri: TWITCH_REDIRECT });
  if (!t.ok || !t.j.access_token) return "Twitch didn't take the sign-in: " + (t.j.message || t.j.error || t.status) + ". Try again in a moment.";
  return t.j;
}

async function signInFlow(who, scopes, values, said, copy) {
  const clientId = ((values && values.twitchClientId) || S().twitchClientId || "").trim();
  if (!clientId) return "Put your Twitch Client ID in first (its note says where), then sign in.";
  const relay = String((values && values.twitchRelay) || "").trim();
  if (relay) {
    const t = await twitchCodeFlow(who, scopes, clientId, relay, said, copy);
    if (typeof t === "string") return t;
    return twitchSignedIn(who, clientId, relay, t);
  }
  const d = await form("https://id.twitch.tv/oauth2/device", { client_id: clientId, scopes });
  if (!d.ok) return "Twitch didn't take that Client ID: " + (d.j.message || d.status) + ". Check its Client Type is Public.";
  // (the link carries its code, so there's nothing to type)
  let link = d.j.verification_uri || "https://www.twitch.tv/activate";
  if (!/device-code=/.test(link)) link += (link.includes("?") ? "&" : "?") + "device-code=" + encodeURIComponent(d.j.user_code || "");
  await signInPage(link, copy);
  const as = asWho(who);
  said(copy
    ? "Sign-in link copied. Paste it into a private window, sign in " + as + ", and click Authorize."
    : "Twitch is open in your browser. Sign in " + as + " and click Authorize.");
  // waited for: Twitch says when it's done
  const until = Date.now() + (d.j.expires_in || 1800) * 1000;
  let every = Math.max(5, d.j.interval || 5) * 1000;
  while (Date.now() < until) {
    await new Promise((ok) => setTimeout(ok, every));
    const t = await form("https://id.twitch.tv/oauth2/token", { client_id: clientId, scopes, device_code: d.j.device_code, grant_type: "urn:ietf:params:oauth:grant-type:device_code" });
    if (t.ok && t.j.access_token) return twitchSignedIn(who, clientId, "", t.j);
    const msg = (t.j.message || "").toLowerCase();
    if (msg.includes("slow_down")) every += 5000;
    else if (!msg.includes("pending")) return "Twitch's sign-in didn't finish: " + (t.j.message || t.status);
  }
  return "The sign-in wasn't finished in time: try again.";
}

// A Twitch sign-in done: who it is, kept (with how it's renewed: by the relay, or your own public app)
async function twitchSignedIn(who, clientId, relay, j) {
  const me = await validate(j.access_token);
  if (!me) return "Signed in, but Twitch didn't say who as: try again.";
  if (who === "bot" && S().login && me.login === String(S().login).toLowerCase()) return "That's your channel's own account: sign in the bot with its own Twitch account (a private window keeps you signed in as you).";
  if (who === "guest" && S().login && me.login === String(S().login).toLowerCase()) return "That's your own channel: the guest signs in with their own Twitch account (a private window keeps you signed in as you).";
  if (who === "guest") {
    await guestKeep({ plat: "twitch", login: me.login, userId: String(me.user_id || ""), token: j.access_token, refresh: j.refresh_token || "" });
    const app = { twitchClientId: clientId, twitchRelay: relay };
    await OmniPulse.app.saveSettings(app);
    Object.assign(OmniPulse.settings, app);
    restart();
    return "Signed in to Twitch as " + me.login + " (a guest).";
  }
  const keep = who === "bot"
    ? { twitchClientId: clientId, twitchRelay: relay, botToken: j.access_token, botRefresh: j.refresh_token, botLogin: me.login }
    : { twitchClientId: clientId, twitchRelay: relay, token: j.access_token, refresh: j.refresh_token, login: me.login, userId: me.user_id };
  await OmniPulse.app.saveSettings(keep);
  Object.assign(OmniPulse.settings, keep);
  restart();
  return "Signed in to Twitch as " + me.login + (who === "bot" ? " (the bot)." : ".");
}

// (an account's name with its capitals, kept to be shown; everything else goes by the lower-case login)
function nameKeep(key, name) {
  if (!name || S()[key] === name) return;
  OmniPulse.settings[key] = name;
  OmniPulse.app.saveSettings({ [key]: name }).catch(() => {});
}

async function validate(token) {
  const r = await OmniPulse.fetch("https://id.twitch.tv/oauth2/validate", { headers: { Authorization: "OAuth " + token } });
  return r.ok ? r.json() : null;
}

// A token that's run out, renewed (a public client's refresh needs no secret)
async function renew(who) {
  const s = S();
  const g = guestOfWho(who);
  const refresh = who === "bot" ? s.botRefresh : g ? g.refresh : s.refresh;
  if (!refresh || !s.twitchClientId) return false;
  const t = s.twitchRelay
    ? await viaRelay(s.twitchRelay, "twitch", "refresh", { refresh_token: refresh })
    : await form("https://id.twitch.tv/oauth2/token", { client_id: s.twitchClientId, grant_type: "refresh_token", refresh_token: refresh });
  if (!t.ok || !t.j.access_token) return false;
  if (g) { g.token = t.j.access_token; g.refresh = t.j.refresh_token || refresh; await guestKeep(g); return true; }
  const keep = who === "bot" ? { botToken: t.j.access_token, botRefresh: t.j.refresh_token || refresh } : { token: t.j.access_token, refresh: t.j.refresh_token || refresh };
  await OmniPulse.app.saveSettings(keep);
  Object.assign(OmniPulse.settings, keep);
  return true;
}

async function fresh(who) {
  const g = guestOfWho(who);
  const token = who === "bot" ? S().botToken : g ? g.token : S().token;
  if (!token) return null;
  if (await validate(token)) return token;
  return (await renew(who)) ? (who === "bot" ? S().botToken : g ? (guestOfWho(who) || {}).token || null : S().token) : null;
}

// ---------- chat: Twitch's IRC over WebSocket ----------
let chat = null, botChat = null, events = null, stopped = true, retry = 1000, apiToken = "";

function ircTags(raw) {
  const tags = {};
  raw.split(";").forEach((kv) => { const i = kv.indexOf("="); tags[kv.slice(0, i)] = kv.slice(i + 1).replace(/\\s/g, " ").replace(/\\:/g, ";"); });
  return tags;
}

// One line of IRC: its tags, who sent it, its command, its channel and its text
function parse(line) {
  let tags = {}, rest = line;
  if (rest[0] === "@") { const i = rest.indexOf(" "); tags = ircTags(rest.slice(1, i)); rest = rest.slice(i + 1); }
  let prefix = "";
  if (rest[0] === ":") { const i = rest.indexOf(" "); prefix = rest.slice(1, i); rest = rest.slice(i + 1); }
  const t = rest.indexOf(" :");
  const head = (t >= 0 ? rest.slice(0, t) : rest).split(" ");
  return { tags, nick: prefix.split("!")[0], command: head[0], channel: head[1], text: t >= 0 ? rest.slice(t + 2) : "" };
}

function connectChat(token, login, onLine, channel) {
  const s = OmniPulse.socket("wss://irc-ws.chat.twitch.tv:443");
  s.onopen = () => {
    s.send("CAP REQ :twitch.tv/tags twitch.tv/commands");
    if (token) s.send("PASS oauth:" + token);
    s.send("NICK " + login);
    s.send("JOIN #" + (channel || S().login));
    // (the bot account: in every guest's chat too, to answer there)
    if (!channel && S().botLogin && String(login).toLowerCase() === String(S().botLogin).toLowerCase()) twitchGuests().forEach((g) => s.send("JOIN #" + g.login));
  };
  s.onmessage = (data) => data.split("\r\n").filter(Boolean).forEach((line) => {
    if (line.startsWith("PING")) { s.send("PONG" + line.slice(4)); return; }
    if (/^:\S+ 001 /.test(line)) s.up = true;
    onLine(parse(line));
  });
  s.onclose = (why) => { s.up = false; if (!stopped) { OmniPulse.log("chat closed: " + why); setTimeout(start, retry); retry = Math.min(retry * 2, 60000); } };
  return s;
}

// A reply in chat, on the platform it's for ("all": every one connected): on Twitch from the bot account if
// there is one, else your channel; to the message it answers
// What it's done since it started (the settings page's bot card), and its last few doings (its live list)
const counts = { replies: 0, requests: 0, alerts: 0, actions: 0 };
let myName = "";
const recent = [];
// Action History: every run (the last 300), newest last: its action, what started it, who, when, how long, and
// what went wrong if it didn't finish
const history = [];
function ranOnce(a, ctx, started, error) {
  const t = new Date(started);
  history.push({ name: String(a.name || ""), from: String(ctx.command ? ctx.command : ctx.fromEvent || (a.trigger && a.trigger.type) || ""), who: String(ctx.user || ""), platform: String(ctx.platform || ""),
    time: t.toLocaleDateString(undefined, { month: "short", day: "numeric" }) + " " + t.toLocaleTimeString(), ms: Date.now() - started, error: error ? String(error).slice(0, 160) : "" });
  while (history.length > 300) history.shift();
  if (ctx.fromEvent === "reward" && !error) OmniPulse.log("reward: \"" + String(a.name || "") + "\" finished in " + Math.round((Date.now() - started) / 100) / 10 + " s");
}

function noted(who, heard, did, platform) {
  recent.push({ who: String(who || ""), heard: String(heard || "").slice(0, 80), did: String(did || "").slice(0, 120), platform: platform || "twitch", at: Date.now() });
  while (recent.length > 30) recent.shift();
}

function reply(to, text, platform) {
  if (!text) return;
  counts.replies++;
  const p = platform || "twitch";
  // (YouTube's chat: read only, for now: nothing said back there, and never to Twitch instead)
  if (p === "youtube") { OmniPulse.log("youtube (not sent: read only): " + String(text).slice(0, 120)); return; }
  if (p === "tiktok") { OmniPulse.log("tiktok (not sent: read only): " + String(text).slice(0, 120)); return; }
  if (p === "kick" || p === "all") kickSay(p === "kick" ? to : null, text, replyKickGuest);
  if (p === "kick") return;
  // (a command heard in a guest's chat: answered there, by the bot account, else as that guest)
  const g = guestByChannel(replyChannel);
  const chan = g ? g.login : S().login;
  // (a guest added by name: nobody's signed in to answer there, unless the bot account is)
  if (g && !g.token && !botChat) { OmniPulse.log("twitch (not sent: " + g.login + " was added by name, and there's no bot account): " + String(text).slice(0, 120)); return; }
  const s = botChat || (g ? (guestConns.get(String(g.login).toLowerCase()) || {}).chat : chat);
  if (!s) return;
  const lines = String(text).split("\n").filter(Boolean);
  const asLogin = g && !botChat ? g.login : S().login;
  if (!botChat) lines.forEach((line) => OmniPulse.app.dockChat({ platform: "twitch", id: "", user: asLogin, login: String(asLogin || "").toLowerCase(), text: line.slice(0, 480), self: true, badges: ["broadcaster"], channel: String(chan || "").toLowerCase(), shared: !!g, sharedFrom: g ? String(g.login) : "" }).catch(() => {}));
  lines.forEach((line) => s.send((to && p !== "all" ? "@reply-parent-msg-id=" + to + " " : "") + "PRIVMSG #" + chan + " :" + line.slice(0, 480)));
}

// What you type in the Chat Dock: said as you (your channel's own account, never the bot's), and taken as
// yours, so your commands run as if you'd typed them in chat
// (replyTo: a message's id, on that one platform: what's sent is a reply to it, its first line)
function sayAsMe(text, platform, replyTo) {
  const re = (i) => (replyTo && i === 0 ? replyTo : "");
  const lines = String(text).split("\n").map((l) => l.trim()).filter(Boolean);
  // (Co-Stream: from a guest's own account, in that guest's own chat)
  if (String(platform).startsWith("twitch:")) {
    const g = guestByChannel(platform.slice(7)), c = g && guestConns.get(String(g.login).toLowerCase());
    if (!g || !c || !c.chat) return;
    const glogin = String(g.login).toLowerCase();
    lines.forEach((line, i) => {
      line = line.slice(0, 480);
      c.chat.send((re(i) ? "@reply-parent-msg-id=" + re(i) + " " : "") + "PRIVMSG #" + g.login + " :" + line);
      onChat({ command: "PRIVMSG", platform: "twitch", channel: glogin, nick: glogin, text: line, tags: { "display-name": g.login, badges: "broadcaster/1", mod: "0", "user-id": String(g.userId || ""), id: "" } });
    });
    return;
  }
  if (String(platform).startsWith("kick:")) {
    const g = kickGuestBySlug(platform.slice(5));
    if (!g || !g.token || !g.userId) return;
    lines.forEach((line, i) => kickApi("POST", "chat", Object.assign({ content: kickEmotesIn(line).slice(0, 500), type: "user", broadcaster_user_id: Number(g.userId) }, re(i) ? { reply_to_message_id: re(i) } : {}), false, "kickguest:" + g.slug).catch((e) => OmniPulse.log("kick chat (guest): " + e.message)));
    return;
  }
  // (Kick sends it back, and as it's not one of the bot's own, it's taken as yours then)
  if ((platform === "kick" || platform === "all") && kick && S().kickToken) {
    const channel = Number(S().kickUserId || 0);
    lines.forEach((line, i) => kickApi("POST", "chat", Object.assign({ content: kickEmotesIn(line).slice(0, 500), type: "user", broadcaster_user_id: channel }, platform === "kick" && re(i) ? { reply_to_message_id: re(i) } : {}), false, "channel").catch((e) => OmniPulse.log("kick chat: " + e.message)));
  }
  if (platform === "kick" || !chat) return;
  const login = String(S().login || "").toLowerCase();
  lines.forEach((line, i) => {
    line = line.slice(0, 480);
    chat.send((platform === "twitch" && re(i) ? "@reply-parent-msg-id=" + re(i) + " " : "") + "PRIVMSG #" + S().login + " :" + line);
    // (Twitch never sends your own message back to you: shown and run here, as heard)
    onChat({ command: "PRIVMSG", platform: "twitch", nick: login, text: line, tags: { "display-name": myName || S().login, badges: "broadcaster/1", mod: "0", "user-id": String(S().userId || ""), id: "" } });
  });
}

// ---------- commands ----------
const cooldowns = {};

function commands() {
  const out = {};
  String(S().commands || "").split(";").forEach((pair) => {
    const i = pair.indexOf("=");
    if (i < 0) return;
    const name = pair.slice(0, i).trim().toLowerCase();
    if (name.startsWith("!")) out[name] = pair.slice(i + 1).trim();
  });
  return out;
}

async function onChat(m) {
  if (m.command === "USERNOTICE" && m.tags["msg-id"] === "viewermilestone" && m.tags["msg-param-category"] === "watch-streak") {
    onEvent("watch.streak", { user_name: m.tags["display-name"] || m.nick, user_id: m.tags["user-id"] || "", streak: m.tags["msg-param-value"] || "", message: { text: m.text || "" } });
    return;
  }
  if (m.command === "CLEARMSG") { dockGone("twitch", m.tags["target-msg-id"] || "", ""); return; }
  if (m.command === "CLEARCHAT") {
    dockGone("twitch", "", m.text || "");
    // (someone banned or timed out on your own channel, not the whole chat cleared: your pet's told, never who)
    if (m.text && String(m.channel || "").replace("#", "").toLowerCase() === String(S().login || "").toLowerCase()) petModded(num(m.tags["ban-duration"]) > 0 ? "timeout" : "ban");
    return;
  }
  if (m.command !== "PRIVMSG") return;
  const platform = m.platform || "twitch";
  // (which chat it came from: the reply goes back there)
  replyChannel = platform === "twitch" ? String(m.channel || "").replace(/^#/, "").toLowerCase() : "";
  replyKickGuest = platform === "kick" ? String(m.kickGuest || "") : "";
  if (platform === "twitch") dockTwitch(m);
  // (the bot's own messages never start anything)
  if (S().botLogin && m.nick === S().botLogin.toLowerCase()) return;
  chatLines++;
  const text = m.text.trim();
  const space = text.indexOf(" ");
  const cmd = (space < 0 ? text : text.slice(0, space)).toLowerCase();
  const args = space < 0 ? "" : text.slice(space + 1).trim();
  const user = m.tags["display-name"] || m.nick;
  const badges = m.tags.badges || "";
  const isMod = m.tags.mod === "1" || badges.includes("broadcaster/");
  const id = m.tags.id;
  // (moderation first: a message Auto-Ban takes down starts nothing; the check is at once, only taking it down
  // waits, so nothing else is held up for it)
  // (typed in a Channel Points reward's message: never a command, with that set)
  const viaReward = platform === "twitch" && !!m.tags["custom-reward-id"] && yes(S().rewardCommandsOff);
  const banned = autobanHit(m, text, user, platform);
  if (banned) { autoban(m, text, user, id, platform, banned); return; }
  // (Shared Chat: a partner channel's chatter can't use your commands, requests, games or points unless you
  // let them; their messages still show, and Auto-Ban still takes them down)
  if (platform === "twitch" && sharedFrom(m) && !yes(S().sharedCommands)) return;
  seen[(m.nick || user).toLowerCase()] = Date.now();
  seenRank[(m.nick || user).toLowerCase()] = rank(m.tags || {});
  present[platform + "|" + (m.nick || user).toLowerCase()] = { at: Date.now(), user, login: (m.nick || user).toLowerCase(), userId: m.tags["user-id"] || "", platform };
  viewerSeen(platform, m.nick || user, user, m.tags["user-id"] || "", badges, m.tags.color || "");
  onActions(m, text, cmd, args, user, id, viaReward);
  gameChat(user, text, platform);
  funChat(user, platform);
  qaChat(user, text, platform, id, badges.includes("broadcaster/"));
  cgChat(user, text, platform, isMod, id);
  // (a guess at Name That Tune, while a round's on)
  if (tune && !text.startsWith("!")) tuneGuess(user, text);
  const firstKey = platform + "|" + (m.nick || user).toLowerCase();
  if (!spoken.has(firstKey)) {
    spoken.add(firstKey);
    credit("chat", user);
    fire("firstwords", Object.assign({ user, userId: m.tags["user-id"] || "", message: text, rawInput: text, msgId: id, platform, isMod }, words(text)));
  }
  if (platform === "twitch" && m.tags["first-msg"] === "1") onEvent("first.message", { user_name: user, user_id: m.tags["user-id"] || "", message: { text }, msg_id: id });
  // (Kick and YouTube don't say: a viewer this chatbot has never seen talk, and with no points from chatting before)
  else if ((platform === "kick" || platform === "youtube") && !sharedFrom(m) && firstEver(platform, m.nick || user)) fire("firstmsg", { user, userId: m.tags["user-id"] || "", message: text, rawInput: text, msgId: id, platform, isMod });
  if (!text.startsWith("!") || viaReward) return;
  // (a second from the same viewer: each command at most once every 3 s per viewer)
  const k = cmd + "|" + user.toLowerCase();
  if (cooldowns[k] && Date.now() - cooldowns[k] < 3000) return;
  cooldowns[k] = Date.now();
  if (await suiteCommand(cmd, args, rank(m.tags), id, platform, user)) return;
  if (S().requests !== false) {
    const rq = reqCommands();
    if (rq.sr.includes(cmd)) {
      if (!args) return reply(id, "@" + user + " what song? " + cmd + " song by artist", platform);
      // (who may, how often, and what it costs: as Settings > Streaming > Song Requests has them)
      const who = String(S().srWho || "everyone");
      if (!allowed(who, rank(m.tags))) return reply(id, "@" + user + " song requests are for " + WHO_NAMES[who] + " right now.", platform);
      const wait = Math.max(0, num(S().srCooldown)) * 1000, k = user.toLowerCase();
      if (wait && srLast[k] && Date.now() - srLast[k] < wait) return reply(id, "@" + user + " you can request again in " + Math.ceil((wait - (Date.now() - srLast[k])) / 1000) + " s.", platform);
      if (channelMode() && num(S().srCost) > 0 && (S().srRewardTwitch || S().srRewardKick)) return reply(id, "@" + user + " to request a song, redeem Request a Song with your channel points.", platform);
      const cost = yes(S().pointsOn) && !channelMode() ? Math.max(0, num(S().srCost)) : 0;
      if (cost && pointsOf(user) < cost) return reply(id, "@" + user + " a request costs " + cost + " " + (S().pointsName || "points") + ". You have " + pointsOf(user) + ".", platform);
      try {
        const r = await OmniPulse.app.request(user, args, platform);
        counts.requests++;
        // (taken only for a song that's been added)
        if (r.ok !== false) { srLast[k] = Date.now(); if (cost) addPoints(user, -cost); }
        noted(user, cmd + " " + args, r.message, platform);
        reply(id, r.message, platform);
      } catch (e) { OmniPulse.log("request: " + e.message); }
      return;
    }
    if (rq.song.includes(cmd)) { try { reply(id, (await OmniPulse.app.nowPlaying()).message, platform); } catch (e) {} return; }
    if (rq.wrong.includes(cmd)) { try { reply(id, (await OmniPulse.app.wrongSong(user, isMod)).message, platform); } catch (e) {} return; }
  }
}

// ---------- actions: a trigger, then its steps, in order ----------
let all = [], live = [], chatLines = 0, timers = [];
const lastRun = {};
const vars = {};

// The actions as they're kept (the old way's commands, as actions, until there are some)
function loadActions() {
  let a = S().actions;
  if (typeof a === "string") { try { a = JSON.parse(a); } catch (e) { a = null; } }
  if (!Array.isArray(a)) {
    a = Object.entries(commands()).map(([cmd, said]) => ({ name: cmd, on: true, trigger: { type: "command", command: cmd, aliases: "", who: "everyone", cooldown: 0, usercooldown: 3 }, steps: [{ type: "say", text: said.replace(/\{user\}/g, "%user%").replace(/\{args\}/g, "%rawInput%"), reply: true }] }));
  }
  all = a.filter((x) => x && x.trigger);
  live = all.filter((x) => x.on !== false);
  setTimers();
  // (who earns points can change with them: a reward opened to other platforms)
  const was = Array.from(altPlats).sort().join();
  altPlats = new Set(live.flatMap((x) => { const alt = altOf(x); return alt ? alt.plats : []; }));
  if (!stopped && Array.from(altPlats).sort().join() !== was) setPoints();
}

// ---------- a channel points reward, on the platforms without it: a command, paid with the chatbot's own points ----------
let altPlats = new Set();
const ALT_ALL = ["twitch", "kick", "youtube", "tiktok"];
// (an action's: its command, its price, and where it's used: everywhere the reward itself isn't; null if it hasn't one)
function altOf(a) {
  const t = a.trigger || {};
  if (t.type !== "event" || t.event !== "reward" || !yes(t.alt)) return null;
  const cmd = String(t.altcommand || "").trim().toLowerCase().split(/\s+/)[0];
  if (!cmd) return null;
  const has = t.from === "twitch" || t.from === "kick" ? [t.from] : ["twitch", "kick"];
  const cost = t.altcost === undefined || t.altcost === null || t.altcost === "" ? 500 : Math.max(0, Math.round(num(t.altcost)));
  return { cmd, cost, plats: ALT_ALL.filter((p) => !has.includes(p)) };
}
// (what's been paid for and could be given back: by an id of its own, till OmniPulse closes)
const altPaid = new Map(), altTold = {};
let altN = 0;
// Typed in chat: paid for, then run just as the reward would be (and any action waiting for that reward). True if it was one
function altRedeem(base, login, cmd, args) {
  const list = live.filter((a) => {
    const alt = altOf(a), only = String(a.trigger.users || "").trim();
    return alt && alt.cmd === cmd && alt.plats.includes(base.platform) && (!only || oneOf(base.user, only));
  });
  if (!list.length) return false;
  // (once every 3 seconds each: a double press isn't paid for twice)
  const k = "alt|" + base.platform + "|" + login + "|" + cmd;
  if (cooldowns[k] && Date.now() - cooldowns[k] < 3000) return true;
  cooldowns[k] = Date.now();
  const cost = altOf(list[0]).cost, have = pointsOf(login), t = list[0].trigger;
  const title = String(t.reward || "").trim() || list[0].name;
  if (have < cost) {
    // (YouTube's and TikTok's chats can't be written in: you're told instead, once a minute for each viewer)
    if (base.platform === "youtube" || base.platform === "tiktok") {
      if (!altTold[k] || Date.now() - altTold[k] > 60000) { altTold[k] = Date.now(); OmniPulse.app.dockChat({ notice: base.user + " tried " + cmd + " but has " + have + " of the " + cost + " " + pointsName() + " it costs." }).catch(() => {}); }
    } else reply(base.msgId, "@" + base.user + " " + title + " costs " + cost + " " + pointsName() + ". You have " + have + ".", base.platform);
    return true;
  }
  if (cost) addPoints(login, -cost);
  const id = "points:" + (++altN) + ":" + Date.now();
  if (cost) { altPaid.set(id, { login, cost }); if (altPaid.size > 500) altPaid.delete(altPaid.keys().next().value); }
  const ctx = Object.assign({}, base, { reward: title, rewardId: String(t.rewardid || "").split(",")[0].trim(), redemptionId: cost ? id : "", rawInput: args, message: args, amount: "", altCmd: cmd }, words(args));
  fire("reward", ctx);
  return true;
}

const yes = (v) => v === true || v === "true";
const num = (v) => { const n = Number(v); return isFinite(n) ? n : 0; };

// The request commands, as set (each a list, with commas between)
const srLast = {};
const WHO_NAMES = { everyone: "everyone", subscribers: "subscribers", vips: "VIPs", mods: "moderators" };
function reqCommands() {
  const list = (v, d) => String(v == null || v === "" ? d : v).split(",").map((x) => x.trim().toLowerCase()).filter(Boolean).map((x) => (x.startsWith("!") ? x : "!" + x));
  return { sr: list(S().srCommands, "!sr, !request"), song: list(S().songCommands, "!song"), wrong: list(S().wrongCommands, "!wrongsong") };
}

// Who they are in your channel, from their badges
// ---------- moderation: Auto-Ban ----------
// A message with one of your terms in it (or one of the common spam ones, if that's on): taken down, and its
// sender banned, timed out, or only that, as set. Loosely, by default: capitals, spaces, dots and symbols don't
// count, nor letters swapped for numbers, so "stream . ai" is "streamai" and "fr3e v1ews" is "free views".
const SPAM_PACK = [
  "buy followers", "buy viewers", "buy views", "cheap viewers", "cheap followers", "best viewers on", "get viewers", "free viewers", "free followers",
  "followers primes and viewers", "primes and viewers", "wanna become famous", "boost your stream", "promote your stream", "remove the space",
  "dogehype", "bigfollows", "streamboo", "viewerlabs", "twitchboost", "streamviewers", "viewbotting",
];
const LEET = { "@": "a", "4": "a", "$": "s", "5": "s", "0": "o", "1": "i", "!": "i", "|": "i", "3": "e", "7": "t", "8": "b" };
function loose(t) {
  return String(t || "").toLowerCase().normalize("NFKD").replace(/[̀-ͯ]/g, "")
    .replace(/[@4$50!|1378]/g, (c) => LEET[c] || c).replace(/[^a-z0-9]/g, "");
}
function autobanTerms() {
  const own = String(S().abTerms || "").split(/\r?\n|\|/).map((x) => x.trim()).filter(Boolean);
  return yes(S().abPack === undefined ? true : S().abPack) ? own.concat(SPAM_PACK) : own;
}
// (each term's own ban reason, by the term in small letters: {} if none has one)
function autobanReasons() {
  try { const r = JSON.parse(S().abReasons || "{}"); return r && typeof r === "object" ? r : {}; } catch (e) { return {}; }
}
let autobanned = 0;
// (the term a message has, if Auto-Ban's to take it down: "" if not)
function autobanHit(m, text, user, platform) {
  const x = S();
  if (!yes(x.abOn)) return "";
  const r = rank(m.tags || {});
  // (you and your moderators always; VIPs or subscribers too, if it's set to)
  // ("mods", "vips", "subs" or "vips,subs": a switch each on Moderation's page)
  const spare = String(x.abSpare || "mods");
  if (r.mod || (spare.includes("vips") && r.vip) || (spare.includes("subs") && r.sub)) return "";
  if (yes(x.abFirstOnly) && !(m.tags["first-msg"] === "1" || !spoken.has(platform + "|" + String(m.nick || user).toLowerCase()))) return "";
  const lax = yes(x.abLoose === undefined ? true : x.abLoose);
  const hay = lax ? loose(text) : String(text).toLowerCase();
  return autobanTerms().find((t) => { const n = lax ? loose(t) : t.toLowerCase(); return n.length >= 3 && hay.includes(n); }) || "";
}
async function autoban(m, text, user, id, platform, hit) {
  const x = S();
  const what = ["ban", "timeout", "delete"].includes(x.abDo) ? x.abDo : "ban";
  // (the reason: the term's own if it has one (its cog on Moderation's page), else the usual)
  const base = { platform, id, userId: (m.tags && m.tags["user-id"]) || "", user, login: m.nick, reason: String(autobanReasons()[String(hit).toLowerCase()] || x.abReason || "Spam (auto-ban)") };
  try { if (id) await dockDo(Object.assign({ do: "delete" }, base)); } catch (e) { OmniPulse.log("auto-ban delete: " + e.message); }
  let said = "";
  try { if (what !== "delete") said = await dockDo(Object.assign({ do: what, seconds: Math.max(1, num(x.abSecs) || 600) }, base)); } catch (e) { OmniPulse.log("auto-ban: " + e.message); said = "Couldn't " + (what === "ban" ? "ban " : "time out ") + user + ": " + e.message; }
  autobanned++;
  // (said in the Chat Dock, and kept in the Activity Feed, with the term that caught it)
  OmniPulse.app.dockChat({ platform, id: "", user: "Auto-Ban", login: "", text: (said || "Deleted " + user + "'s message.") + " Matched: " + hit, self: true, badges: [] }).catch(() => {});
  feed("ban", { user, platform, message: "Auto-Ban: " + hit, rawInput: text, amount: "" });
  return true;
}

function rank(tags) {
  const b = tags.badges || "";
  const you = b.includes("broadcaster/");
  const mod = you || tags.mod === "1" || b.includes("moderator/");
  const vip = mod || b.includes("vip/");
  const sub = vip || tags.subscriber === "1" || b.includes("subscriber/") || b.includes("founder/");
  return { you, mod, vip, sub };
}

function allowed(who, r) {
  switch (who) {
    case "subscribers": return r.sub;
    case "vips": return r.vip;
    case "mods": return r.mod;
    case "you": return r.you;
    default: return true;
  }
}

// Its cooldowns: everyone's and this viewer's (seconds), passed or not; noted as run if they have
function cooled(a, user) {
  const t = a.trigger, now = Date.now(), k = a.name, ku = a.name + "|" + (user || "").toLowerCase();
  if (lastRun[k] && now - lastRun[k] < num(t.cooldown) * 1000) return false;
  if (user && lastRun[ku] && now - lastRun[ku] < num(t.usercooldown) * 1000) return false;
  lastRun[k] = now;
  if (user) lastRun[ku] = now;
  return true;
}

function words(rawInput) {
  const w = {};
  String(rawInput || "").split(/\s+/).filter(Boolean).slice(0, 10).forEach((x, i) => { w["input" + i] = x; });
  return w;
}

// A rule broken (a chat filter): a link, mostly capitals, a banned word, too long, too many emotes
function breaks(t, text, tags) {
  switch (t.rule) {
    case "caps": {
      const letters = text.replace(/[^A-Za-z]/g, "");
      return letters.length >= 12 && letters.replace(/[^A-Z]/g, "").length / letters.length >= 0.7;
    }
    case "words": {
      const words = String(t.words || "").split(",").map((x) => x.trim().toLowerCase()).filter(Boolean);
      const said = " " + text.toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ") + " ";
      return words.some((w) => said.includes(" " + w + " "));
    }
    case "long": return text.length > Math.max(1, num(t.most) || 300);
    case "emotes": {
      const n = String(tags.emotes || "").split("/").filter(Boolean).reduce((c, e) => c + (e.split(":")[1] || "").split(",").filter(Boolean).length, 0);
      return n > Math.max(1, num(t.most) || 10);
    }
    default: return /(https?:\/\/|www\.)\S+|\b[a-z0-9-]{2,}\.(com|net|org|tv|gg|io|ly|co|me|xyz|app|link|to)\b/i.test(text);
  }
}

function exempt(who, r) {
  if (r.you) return true;
  switch (who) {
    case "subscribers": return r.sub;
    case "vips": return r.vip;
    case "mods": return r.mod;
    default: return false;
  }
}

function matchAction(a, base, r, tags, text, cmd, args) {
  const t = a.trigger;
  if (!onPlatform(t, base.platform)) return null;
  if (t.type === "filter") {
    if (exempt(t.exempt, r) || !breaks(t, text, tags)) return null;
    // (Allow One Link: their one link let through, once)
    if ((t.rule || "links") === "links" && permitted(base.user)) return null;
    return Object.assign({}, base, { rawInput: text }, words(text));
  } else if (t.type === "command") {
    const names = [t.command].concat(String(t.aliases || "").split(",")).map((x) => String(x || "").trim().toLowerCase()).filter(Boolean);
    if (!names.includes(cmd) || !allowed(t.who, r)) return null;
    return Object.assign({}, base, { command: cmd, rawInput: args, rawInputUrlEncoded: encodeURIComponent(args) }, words(args));
  } else if (t.type === "message") {
    const want = String(t.text || "").toLowerCase(), said = text.toLowerCase();
    let hit = false;
    if (t.match === "starts") hit = said.startsWith(want);
    else if (t.match === "exact") hit = said === want;
    else if (t.match === "regex") { try { hit = new RegExp(t.text || "", "i").test(text); } catch (e) {} }
    else hit = want !== "" && said.includes(want);
    if (!hit || !allowed(t.who, r)) return null;
    return Object.assign({}, base, { rawInput: text }, words(text));
  }
  return null;
}

function onActions(m, text, cmd, args, user, msgId, noCommands) {
  const r = rank(m.tags);
  const months = /subscriber\/(\d+)/.exec(m.tags["badge-info"] || "");
  const base = { user, login: String(m.nick || user).toLowerCase(), userId: m.tags["user-id"] || "", message: text, msgId, platform: m.platform || "twitch", isMod: r.mod, submonths: months ? months[1] : "" };
  // (where it was sent: your channel, or a Shared Chat partner's; and its emotes, by name and picture)
  const sf = base.platform === "twitch" ? sharedFrom(m) : null;
  base.fromchannel = sf ? sf.name || sf.room : String(m.channel || (base.platform === "kick" ? S().kickLogin : S().login) || "").replace(/^#/, "");
  base.inmychannel = sf ? "no" : "yes";
  const em = emotesIn(base.platform, m.tags, text);
  base.emotes = em.map((x) => x[0]).join(", ");
  base.emoteurls = em.map((x) => x[1]).join(", ");
  // (Twitch's GIF emotes: how many, and their pictures' addresses)
  const gifs = Array.from(String((m.tags && m.tags.gifs) || "").matchAll(/(\d+)-(\d+)\|[^|,]*\|(https:\/\/[^\s,|]+)/g)).map((g) => g[3]);
  base.gifcount = String(gifs.length);
  base.gifurls = gifs.join(", ");
  let used = false;
  // (an emote combo: each combo action once its count's reached, again only after it's broken)
  const combo = comboHeard(base.platform, user, em);
  if (combo && combo.emote) {
    for (const a of live) {
      if (a.trigger.type !== "combo" || !onPlatform(a.trigger, base.platform)) continue;
      const need = Math.max(2, num(a.trigger.count) || 5);
      if (combo.who.length >= need && combo.fired < need) run(a, Object.assign({}, base, { emote: combo.emote, emoteurl: combo.url, combo: String(combo.who.length) }));
    }
    combo.fired = combo.who.length;
  }
  for (const a of live) {
    if (noCommands && a.trigger.type === "command") continue;
    const ctx = matchAction(a, base, r, m.tags, text, cmd, args);
    if (ctx && cooled(a, user)) { run(a, ctx); if (a.trigger.type === "command") used = true; }
  }
  if (!noCommands && !sf) altRedeem(base, base.login, cmd, args);
  // (a command that ran something: in the Activity Feed, for those who show commands there)
  if (used) OmniPulse.app.dockActivity({ type: "command", platform: base.platform, user, userId: base.userId, message: (cmd + " " + args).trim().slice(0, 120), chatbot: true }).catch(() => {});
}

// Whether it's a viewer's first message ever on Kick or YouTube (kept: up to 20,000 viewers, the oldest forgotten
// first). Anyone with points already has chatted before this was kept
let seenEver = null, seenSave = null;
function firstEver(platform, who) {
  const k = platform + "|" + String(who || "").toLowerCase();
  if (!seenEver) { try { seenEver = JSON.parse(S().seenViewers || "[]"); } catch (e) { seenEver = []; } seenEver = new Set(seenEver); }
  if (!who || seenEver.has(k)) return false;
  seenEver.add(k);
  if (seenEver.size > 20000) seenEver.delete(seenEver.values().next().value);
  if (!seenSave) seenSave = setTimeout(() => { seenSave = null; const v = JSON.stringify(Array.from(seenEver)); OmniPulse.settings.seenViewers = v; OmniPulse.app.saveSettings({ seenViewers: v }).catch(() => {}); }, 30000);
  return pointsOf(who) <= 0;
}

// A message's emotes, in order: [name, picture's address] (Twitch's from its tags, Kick's from its words)
function emotesIn(platform, tags, text) {
  const out = [];
  if (platform === "kick") {
    for (const x of String(text || "").matchAll(/\[emote:(\d+):([^\]]*)\]/g)) out.push([x[2], "https://files.kick.com/emotes/" + x[1] + "/fullsize"]);
    return out;
  }
  const chars = Array.from(String(text || "")), spots = [];
  String((tags && tags.emotes) || "").split("/").filter(Boolean).forEach((part) => {
    const [id, places] = part.split(":");
    (places || "").split(",").forEach((p) => { const [a, b] = p.split("-").map(Number); if (b >= a) spots.push([a, b, id]); });
  });
  spots.sort((x, y) => x[0] - y[0]);
  for (const [a, b, id] of spots) out.push([chars.slice(a, b + 1).join(""), "https://static-cdn.jtvnw.net/emoticons/v2/" + encodeURIComponent(id) + "/default/dark/2.0"]);
  return out;
}

// ---------- trying it: a line as a viewer would type it, what it'd answer and do, nothing sent or done ----------
const DRY_SAFE = new Set(["say", "random", "wait", "if", "ifblock", "else", "endif", "repeat", "endrepeat", "randomblock", "endrandom", "stop", "math", "randomnum", "text", "note", "run", "nowplaying", "quote", "status"]);
const DRY_SAYS = {
  lights: "set the lights",
  timeout: "time them out", ban: "ban or unban them", delete: "delete their message", role: "change their role", shoutout: "shout them out", announce: "post an announcement",
  sound: "play a sound", speak: "say it out loud", overlay: "show it on stream", credits: "roll the credits", alert: "show an alert", request: "request a song", skip: "skip the song",
  playpause: "play or pause", points: "change their points", setvar: "set a variable", addvar: "add to a variable", quoteadd: "add a quote", giveenter: "enter them in the giveaway",
  givepick: "pick a giveaway winner", vqueue: "change the viewer queue", permit: "allow them one link", gamble: "gamble their points", slots: "spin the slots", duel: "start a duel", heist: "start a heist", trivia: "ask a trivia question",
  strike: "give them a strike", writefile: "write to a file", discord: "post to Discord", fetch: "fetch a web address", marker: "add a stream marker", clip: "make a clip",
  title: "change the title", game: "change the category", poll: "start a poll", predict: "start a prediction", ad: "run an ad", raid: "start a raid", chatmode: "change the chat mode",
  obsscene: "switch the OBS scene", smartscene: "switch to a Smart Scene", obssource: "show or hide an OBS source", obstext: "change OBS text", obsmute: "mute or unmute in OBS", obsfilter: "switch an OBS filter",
  obsrecord: "start or stop recording", obsstream: "start or stop streaming", obsmedia: "control OBS media", obsbrowser: "change a browser source", obsreplay: "save a replay", obsshot: "take a screenshot", obsraw: "send OBS a request",
};

// (run for real: every step runs as it would from chat, but its replies stay in the test chat, and what's
// aimed at the chatter (a ban, a time-out...) is only said, as the one trying it isn't a real chatter)
const TRY_NEVER = new Set(["timeout", "ban", "delete", "role", "strike", "points", "gamble", "slots", "duel", "heist", "giveenter"]);
async function tryChat(text, platform, asMod, real) {
  const out = [];
  const t = String(text || "").trim();
  if (!t) return out;
  const p = platform === "kick" ? "kick" : "twitch";
  const user = "You";
  const space = t.indexOf(" ");
  const cmd = (space < 0 ? t : t.slice(0, space)).toLowerCase();
  const args = space < 0 ? "" : t.slice(space + 1).trim();
  if (S().requests !== false && t.startsWith("!")) {
    const rq = reqCommands();
    // (run for real: the song's really requested, as from chat; only its answer stays here)
    if (rq.sr.includes(cmd)) {
      if (!args) out.push("@" + user + " what song? " + cmd + " song by artist");
      else if (!real) out.push("(would request \u201c" + args + "\u201d, and say what it found)");
      else { try { out.push((await OmniPulse.app.request(user, args, p)).message); } catch (e) { out.push("(couldn't request it: " + e.message + ")"); } }
    }
    else if (rq.song.includes(cmd)) { try { out.push((await OmniPulse.app.nowPlaying()).message); } catch (e) {} }
    else if (rq.wrong.includes(cmd)) { if (!real) out.push("(would take back your last request)"); else { try { out.push((await OmniPulse.app.wrongSong(user, true)).message); } catch (e) {} } }
  }
  const tags = { "display-name": user, badges: asMod ? "moderator/1" : "", mod: asMod ? "1" : "0" };
  const r = rank(tags);
  const base = { user, userId: "", message: t, msgId: "", platform: p, isMod: r.mod, submonths: "", dry: out, real: !!real };
  const jobs = [];
  for (const a of live) {
    const ctx = matchAction(a, base, r, tags, t, cmd, args);
    if (ctx) { ctx.dry = out; ctx.real = !!real; jobs.push(runNow(a, ctx, 0)); }
    // (a reward's command: tried as if from a platform that has it, and nothing taken)
    const alt = altOf(a);
    if (alt && alt.cmd === cmd) {
      out.push("(on " + alt.plats.map((x) => ({ twitch: "Twitch", kick: "Kick", youtube: "YouTube", tiktok: "TikTok" })[x]).join(", ").replace(/, ([^,]*)$/, " and $1") + ", this takes " + alt.cost + " " + pointsName() + ")");
      jobs.push(runNow(a, Object.assign({}, base, { reward: String(a.trigger.reward || a.name), rawInput: args, message: args, fromEvent: "reward" }, words(args)), 0));
    }
  }
  await Promise.race([Promise.all(jobs), new Promise((ok) => setTimeout(ok, 5000))]);
  return out;
}

// An event (EventSub's type), to the actions waiting for it
const EVENT_OF = {
  "channel.follow": "follow", "channel.subscribe": "sub", "channel.subscription.message": "resub",
  "channel.subscription.gift": "gift", "channel.cheer": "bits", "channel.raid": "raid",
  "channel.hype_train.begin": "hypetrain", "channel.poll.begin": "poll",
  "channel.channel_points_custom_reward_redemption.add": "reward",
  "first.message": "firstmsg", "stream.online": "online", "stream.offline": "offline", "channel.ad_break.begin": "adbreak",
  "channel.prediction.begin": "prediction", "channel.prediction.end": "predictionend", "channel.poll.end": "pollend",
  "channel.hype_train.end": "hypetrainend", "channel.hype_train.progress": "hypetrainprogress", "channel.charity_campaign.donate": "charity", "channel.shoutout.receive": "shoutoutin",
  "channel.vip.add": "vip", "channel.moderator.add": "mod", "watch.streak": "watchstreak",
  "channel.shared_chat.begin": "sharedstart", "channel.shared_chat.end": "sharedend", "channel.ban": "banned",
};

// A trigger's platform (On: any, Twitch or Kick), and where this came from
function onPlatform(t, platform) {
  const want = t.from || "any";
  return want === "any" || platform === "all" || platform === want;
}

// An event (ours: follow, sub...), to the actions waiting for it
function fire(ev, ctx) {
  if (!ctx.replay) { credit(ev, ctx.user); feed(ev, ctx); suiteHear(ev, ctx); if (ev === "reward") smartReward(ctx.reward); }
  ctx.fromEvent = ev;
  let ran = 0;
  for (const x of live) {
    const t = x.trigger;
    if (t.type !== "event" || t.event !== ev) continue;
    // (redeemed with the chatbot's points: this action's own command, wherever its reward is)
    const alt = ctx.altCmd ? altOf(x) : null, own = !!alt && alt.cmd === ctx.altCmd && alt.plats.includes(ctx.platform);
    if (!own && !onPlatform(t, ctx.platform)) continue;
    if (ev !== "reward" && num(t.min) > 0 && num(ctx.amount) < num(t.min)) continue;
    if (String(t.users || "").trim() && !oneOf(ctx.user, t.users)) continue;
    // (by its id, or one of several: a Twitch reward's and a Kick reward's in one action)
    if (own) { ran++; run(x, ctx); continue; }
    if (ev === "reward" && String(t.rewardid || "").trim()) { if (!String(t.rewardid).split(",").map((x) => x.trim()).filter(Boolean).includes(String(ctx.rewardId || ""))) continue; }
    else if (ev === "reward" && String(t.reward || "").trim() && String(t.reward).trim().toLowerCase() !== String(ctx.reward || "").toLowerCase()) continue;
    ran++;
    run(x, ctx);
  }
  // (a reward: in the log whether anything ran for it, for when one seems not to have)
  if (ev === "reward") OmniPulse.log("reward: " + (ctx.user || "someone") + " redeemed \"" + (ctx.reward || "") + "\": " + (ran ? ran + (ran === 1 ? " action" : " actions") + " started" : "no action is set for it"));
  return ran;
}

// ---------- a post in Discord, with your stream's card if it's asked for ----------
// (its title, category, pictures and where to watch, on Twitch or Kick)
async function streamCard(platform) {
  if (platform === "kick") {
    const c = ((await kickApi("GET", "channels?broadcaster_user_id=" + encodeURIComponent(S().kickUserId))).data || [])[0] || {};
    const who = c.slug || S().kickLogin || "";
    return { who, url: "https://kick.com/" + who, title: c.stream_title || "", game: (c.category || {}).name || "", box: (c.category || {}).thumbnail || "", face: "", colour: 0x53fc18 };
  }
  const id = encodeURIComponent(S().userId);
  const c = ((await helix("GET", "channels?broadcaster_id=" + id)).data || [])[0] || {};
  const u = ((await helix("GET", "users?id=" + id)).data || [])[0] || {};
  const g = c.game_id ? ((await helix("GET", "games?id=" + encodeURIComponent(c.game_id))).data || [])[0] || {} : {};
  return { who: u.display_name || S().login, url: "https://twitch.tv/" + S().login, title: c.title || "", game: c.game_name || "", box: String(g.box_art_url || "").replace("{width}", "570").replace("{height}", "760"), face: u.profile_image_url || "", colour: 0x9146ff };
}
// (words of yours put in Discord's: none of them taken as its formatting, or a ping)
const dMd = (t) => String(t || "").replace(/\s+/g, " ").trim().replace(/[\\*_~`|[\]<>]/g, "\\$&").replace(/@/g, "@\u200b").replace(/^(?=[#+\-\d])/, "\u200b");
const PLACE = { twitch: "Twitch", kick: "Kick" };
const ranFor = (at) => { const m = Math.max(1, Math.round((Date.now() - at) / 60000)), h = Math.floor(m / 60); return (h ? h + "h " : "") + (m % 60) + "m"; };
// (a post as Discord's older cards have it: only where it turns down the newer layout)
const cardEmbed = (x, over) => {
  const c = x.card, e = { author: { name: (c.who + (over ? " was live" : " is live")).slice(0, 256), url: c.url }, title: (c.title || c.who || "Live").slice(0, 256), url: c.url, color: over ? 0x6b7280 : c.colour };
  if (/^https:/.test(c.face)) e.author.icon_url = c.face;
  if (c.game) e.fields = [{ name: over ? "Played" : "Playing", value: c.game.slice(0, 1024) }];
  if (/^https:/.test(c.box)) e.thumbnail = { url: c.box };
  e.description = over ? "The stream has ended. It ran for " + ranFor(x.at) + "." : x.links.map((l) => "[Watch on " + PLACE[l.on] + "](" + l.url + ")").join("  ·  ");
  return e;
};
// A going-live post: the banner (the app draws it), your words, where to watch, and who's pinged; over, it says so
// (type 17 a box, 12 pictures, 10 words, 14 a line)
function livePost(x, over) {
  const c = x.card, say = (t) => ({ type: 10, content: t }), links = x.links.map((l) => "[" + (over ? "Follow" : "Watch") + " on " + PLACE[l.on] + "](" + l.url + ")").join("  ·  ");
  const title = dMd(c.title || c.who), when = "<t:" + Math.floor(x.at / 1000) + ":R>";
  const inner = over
    ? [say("## That's a wrap!" + (title ? "\n" + title : "") + "\n-# " + (c.game ? dMd(c.game) + " · " : "") + "Live for " + ranFor(x.at)), { type: 14 }, say(links)]
    : [{ type: 12, instead: "## " + (title || "Live Now") + (c.game ? "\nPlaying **" + dMd(c.game) + "**" : "") }].concat(x.text ? [say(x.text)] : [], [say(links + "\n-# " + (x.ping ? x.ping + " · " : "") + "Started " + when)]);
  const body = { flags: 32768, components: [{ type: 17, components: inner }] };
  if (over) { body.components[0].accent_color = 0x6b7280; body.attachments = []; }
  return body;
}
const liveBanner = (c) => ({ title: c.title || "", who: c.who || "", game: c.game || "", box: c.box || "", pill: "LIVE NOW" });
// (a post that's there, changed: no one pinged again)
const postChange = (x, over) => {
  const body = x.plain ? { embeds: [cardEmbed(x, over)] } : livePost(x, over);
  body.allowed_mentions = { parse: [] };
  return OmniPulse.app.postJson(x.url, body, x.id, x.plain || over ? null : liveBanner(x.card));
};
// (one at a time: going live on two platforms at once, the second finds the first's post)
let discordLine = Promise.resolve();
const inLine = (f) => { const r = discordLine.then(f); discordLine = r.catch(() => {}); return r; };
const discordPost = (...a) => inLine(() => discordPostNow(...a));
async function discordPostNow(url, text, name, ping, card, after, ctx) {
  const body = {};
  if (name) body.username = name.slice(0, 80);
  const p = String(ping || "").replace(/^[@<&\s]+|[>\s]+$/g, "").toLowerCase();
  let at = "";
  if (p === "everyone" || p === "here") { at = "@" + p; body.allowed_mentions = { parse: ["everyone"] }; }
  else if (/^\d+$/.test(p)) { at = "<@&" + p + ">"; body.allowed_mentions = { roles: [p] }; }
  const plain = Object.assign({ content: ((at ? at + " " : "") + text).slice(0, 1900) }, body);
  if (!card) { await OmniPulse.app.postJson(url, plain); return; }
  const platform = ctx.platform === "kick" || !S().token ? "kick" : "twitch";
  // (its details not to be had: the post still goes, with its link)
  let c;
  try { c = await streamCard(platform); } catch (e) { OmniPulse.log("Send to Discord: no stream details, " + e.message); c = { who: platform === "kick" ? S().kickLogin : S().login, url: platform === "kick" ? "https://kick.com/" + S().kickLogin : "https://twitch.tv/" + S().login, colour: 0x8e9bff }; }
  const live = ctx.fromEvent === "online", link = { on: platform, url: c.url };
  // (live on the other one too, minutes apart: its link put on the post that's there, not a second post and ping)
  const posts = Array.isArray(S().discordPosts) ? S().discordPosts : [];
  const open = live ? posts.find((x) => x.url === url && Date.now() - x.at < 1800000 && !x.links.some((l) => l.on === platform)) : null;
  if (open) {
    open.links.push(link);
    open.on.push(platform);
    await keepPosts(posts);
    await postChange(open);
    return;
  }
  const x = { url, at: Date.now(), on: [platform], links: [link], card: c, text: text.slice(0, 1900), ping: at, after: !!after };
  let got;
  try { got = await OmniPulse.app.postJson(url, Object.assign(livePost(x), body), "", liveBanner(c)); } catch (e) {
    // (Discord turning the layout down: the older card, so the post isn't missed)
    if (!/Discord said 400/.test(e.message)) throw e;
    OmniPulse.log("Send to Discord: the banner post was turned down, so a plain one goes: " + e.message);
    x.plain = true;
    got = await OmniPulse.app.postJson(url, Object.assign({ embeds: [cardEmbed(x)] }, plain));
  }
  // (kept, for the other platform's link and to say when it's over: only one a stream started)
  const made = got && got.ok && got.ok.id; if (live && made) { x.id = String(made); await keepPosts(posts.concat([x]).slice(-10)); }
}
async function keepPosts(list) { OmniPulse.settings.discordPosts = list; await OmniPulse.app.saveSettings({ discordPosts: list }); }
// (a stream over: its posts say so, once it's over everywhere they said it was live)
const discordOver = (platform) => inLine(async () => {
  const posts = Array.isArray(S().discordPosts) ? S().discordPosts : [];
  if (!posts.length) return;
  const left = [];
  for (const x of posts) {
    x.on = x.on.filter((y) => y !== platform);
    if (x.on.length) { if (Date.now() - x.at < 3 * 86400000) left.push(x); continue; }
    if (!x.after) continue;
    try { await postChange(x, true); } catch (e) { OmniPulse.log("Send to Discord: the post couldn't be changed, " + e.message); }
  }
  await keepPosts(left);
});

function onEvent(type, e) {
  const ev = EVENT_OF[type];
  if (!ev) return;
  // (Twitch's own hype train: ours follows it, its level at least Twitch's)
  if (ev === "hypetrain" || ev === "hypetrainprogress" || ev === "hypetrainend") trainTwitch(ev, e);
  if (ev === "hypetrainprogress") return;
  if (ev === "online") { isLive = true; liveAt = Date.now(); spoken.clear(); credits = {}; chatters.clear(); viewersSoon(); }
  if (ev === "offline") { isLive = false; liveAt = 0; discordOver("twitch"); }
  const a = asAlert(type, e) || {};
  if (ev === "sub" && e.is_gift) return;
  // (a poll's or a prediction's winner: its top choice, or the outcome that won)
  const top = (list) => (list || []).slice().sort((x, y) => num(y.votes || y.channel_points) - num(x.votes || x.channel_points))[0];
  const won = ev === "predictionend" ? ((e.outcomes || []).find((o) => o.id === e.winning_outcome_id) || {}).title || "" : ev === "pollend" ? (top(e.choices) || {}).title || "" : "";
  const amount = ev === "bits" ? String(e.bits || 0) : ev === "raid" ? String(e.viewers || 0) : ev === "gift" ? String(e.total || 1) : ev === "resub" ? String(e.cumulative_months || 1)
    : ev === "hypetrain" || ev === "hypetrainend" ? String(e.level || 1) : ev === "charity" ? String(e.amount ? num(e.amount.value) / Math.pow(10, num(e.amount.decimal_places)) : 0)
    : ev === "shoutoutin" ? String(e.viewer_count || 0) : ev === "watchstreak" ? String(e.streak || 0) : "";
  const reward = (e.reward && e.reward.title) || "";
  const rewardId = (e.reward && e.reward.id) || "";
  const said = (e.message && e.message.text) || e.title || "";
  const ctx = { user: a.user || e.user_name || e.from_broadcaster_user_name || "", userId: e.user_id || e.from_broadcaster_user_id || "", amount: ev === "adbreak" ? String(e.duration_seconds || 0) : amount, message: a.message || said || e.user_input || "", reward, rewardId, redemptionId: ev === "reward" ? String(e.id || "") : "", rawInput: e.user_input || said || "", msgId: e.msg_id || "", platform: "twitch", winner: won, tier: String(e.tier || "") };
  Object.assign(ctx, words(ctx.rawInput));
  // (Co-Stream: whose channel it happened on; yours when it isn't said)
  ctx.channel = String(e.__channel || "");
  // (Shared Chat: who's hosting it, and every channel in it; a ban: why, for how long, by whom)
  if (ev === "sharedstart" || ev === "sharedend") {
    if (!e.__channel) twitchSharedChatOn = ev === "sharedstart";
    ctx.user = ctx.host = String(e.host_broadcaster_user_name || "");
    ctx.channels = (e.participants || []).map((x) => x.broadcaster_user_name).filter(Boolean).join(", ");
  }
  if (ev === "banned") {
    ctx.reason = String(e.reason || "");
    ctx.permanent = e.is_permanent ? "yes" : "no";
    ctx.amount = e.is_permanent ? "0" : String(Math.max(0, Math.round((Date.parse(e.ends_at) - Date.parse(e.banned_at)) / 1000)) || 0);
    ctx.by = String(e.moderator_user_name || "");
  }
  if (ev === "reward") {
    const cost = num(e.reward && e.reward.cost);
    if (paidOf("twitch", rewardId, reward)) { paidReward("twitch", rewardId, reward, ctx.redemptionId, ctx.user, ctx.userId, e.user_input || "", cost).catch((x) => OmniPulse.log("paid reward: " + x.message)); return; }
    addSpent(ctx.user, cost);
  }
  fire(ev, ctx);
}

// At a Set Time: whether now's one of its times ("20:00, 8:30pm") on one of its days ("Mon, Wed" or "weekdays";
// empty: every day)
const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
function clockDue(t, now, hm) {
  const times = String(t.time || "").split(",").map((x) => {
    const m = /^\s*(\d{1,2})(?::(\d{2}))?\s*(am|pm)?\s*$/i.exec(x);
    if (!m) return "";
    let h = Number(m[1]) % 24;
    if (m[3]) h = (h % 12) + (m[3].toLowerCase() === "pm" ? 12 : 0);
    return String(h).padStart(2, "0") + ":" + String(Number(m[2] || 0)).padStart(2, "0");
  });
  if (!times.includes(hm)) return false;
  const days = String(t.days || "").toLowerCase().replace(/weekdays?/, "mon tue wed thu fri").replace(/weekends?/, "sat sun");
  if (!days.trim()) return true;
  return days.includes(DAYS[now.getDay()].slice(0, 3).toLowerCase());
}

// Twitch's next ad (its ad schedule): "adsoon" 5 minutes before it and again 1 minute before, while you're live
let adSaid = "";
async function adLook() {
  if (!isLive || !S().userId || !apiToken) return;
  const d = ((await helix("GET", "channels/ads?broadcaster_id=" + S().userId)).data || [])[0];
  if (!d || !d.next_ad_at) return;
  const at = /^\d+$/.test(String(d.next_ad_at)) ? Number(d.next_ad_at) * 1000 : Date.parse(d.next_ad_at);
  const left = Math.round((at - Date.now()) / 1000);
  if (!(left > 0)) return;
  for (const mins of [5, 1]) {
    const k = at + "|" + mins;
    if (left <= mins * 60 + 30 && left > (mins === 5 ? 90 : 0) && !adSaid.includes(k)) {
      adSaid = (adSaid + " " + k).slice(-200);
      fire("adsoon", { user: "", platform: "twitch", minutes: String(mins), seconds: String(left), adlength: String(d.duration || ""), snoozes: String(d.snooze_count == null ? "" : d.snooze_count) });
    }
  }
}

// Every few minutes: each timed action, if chat's said enough since
function setTimers() {
  timers.forEach((id) => clearInterval(id));
  timers = [];
  for (const a of live) {
    if (a.trigger.type === "presence") {
      timers.push(setInterval(() => {
        const since = Date.now() - Math.max(1, num(a.trigger.within) || 15) * 60000;
        for (const p of Object.values(present)) if (p.at >= since) run(a, { user: p.user, userId: p.userId, platform: p.platform });
      }, Math.max(1, num(a.trigger.minutes) || 10) * 60000));
      continue;
    }
    if (a.trigger.type === "clock") {
      let last = "";
      timers.push(setInterval(() => {
        const now = new Date();
        const hm = String(now.getHours()).padStart(2, "0") + ":" + String(now.getMinutes()).padStart(2, "0");
        const key = now.toDateString() + " " + hm;
        if (key === last || !clockDue(a.trigger, now, hm)) return;
        last = key;
        run(a, { user: "", platform: "all", time: hm, day: DAYS[now.getDay()] });
      }, 20000));
      continue;
    }
    if (a.trigger.type !== "timer") continue;
    let seen = chatLines;
    timers.push(setInterval(() => {
      if ((!chat && !kick) || chatLines - seen < num(a.trigger.lines)) return;
      seen = chatLines;
      run(a, { user: "", platform: "all" });
    }, Math.max(1, num(a.trigger.minutes) || 15) * 60000));
  }
}

// %uptime%: how long you've been live (Going Live heard, else the stream's own start, Twitch's or Kick's)
let liveAt = 0;
function uptime() {
  const st = (x) => (x && x.live && x.started) || 0;
  const at = liveAt || st(sessionStats.twitch) || st(sessionStats.kick);
  if (!at) return "offline";
  const m = Math.max(0, Math.floor((Date.now() - at) / 60000)), h = Math.floor(m / 60);
  return h ? h + (h === 1 ? " hour " : " hours ") + (m % 60) + ((m % 60) === 1 ? " minute" : " minutes") : m + (m === 1 ? " minute" : " minutes");
}

// Allow One Link: who may post a link, and until when (lower-case name: time)
const permits = {};
function permitted(who) {
  const k = String(who || "").replace("@", "").trim().toLowerCase();
  if (!k || !(permits[k] > Date.now())) return false;
  delete permits[k];
  return true;
}

// The Viewer Queue: viewers lined up to play with you, in order (kept between restarts); open unless closed
let vq = null;
function vqList() {
  if (!vq) { try { vq = JSON.parse(S().viewerQueue || "null"); } catch (e) { vq = null; } }
  if (!vq || !Array.isArray(vq.list)) vq = { list: [], open: true };
  return vq;
}
function vqSave() {
  const v = JSON.stringify(vqList());
  OmniPulse.settings.viewerQueue = v;
  OmniPulse.app.saveSettings({ viewerQueue: v }).catch(() => {});
}

// An emote combo: the same emote in message after message, from different viewers (each platform its own)
const combos = {};
function comboHeard(platform, user, emotes) {
  const c = combos[platform] || (combos[platform] = { emote: "", url: "", who: [], fired: 0 });
  const first = emotes[0];
  if (!first) { combos[platform] = { emote: "", url: "", who: [], fired: 0 }; return null; }
  const u = String(user || "").toLowerCase();
  if (first[0] !== c.emote) { combos[platform] = { emote: first[0], url: first[1], who: [u], fired: 0 }; return combos[platform]; }
  if (!c.who.includes(u)) c.who.push(u);
  return c;
}

// A variable: this viewer's own, else everyone's; kept ones from the settings
function getVar(name, user) {
  const kept = S().vars || {};
  const mine = name + "|" + String(user || "").toLowerCase();
  for (const k of [mine, name]) {
    if (k in vars) return vars[k];
    if (k in kept) return kept[k];
  }
  return "";
}

let saveVarsSoon = null;
function setVar(name, value, per, keep, user) {
  if (!name) return;
  const k = per ? name + "|" + String(user || "").toLowerCase() : name;
  if (!keep) { vars[k] = value; return; }
  delete vars[k];
  const kept = Object.assign({}, S().vars || {});
  kept[k] = value;
  OmniPulse.settings.vars = kept;
  // (kept a moment after the last change, not on every one)
  if (saveVarsSoon) clearTimeout(saveVarsSoon);
  saveVarsSoon = setTimeout(() => { OmniPulse.app.saveSettings({ vars: S().vars }).catch(() => {}); }, 2000);
}

// An action's own random list: its lines, cleaned
function listItems(l) {
  const raw = Array.isArray(l && l.items) ? l.items : String((l && l.items) || "").split(/\r?\n/);
  return raw.map((x) => String(x == null ? "" : x).trim()).filter((x) => x !== "");
}

// A small number from words (the same words, the same number), for a viewer's own pick
function hashOf(s) {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) { h ^= s.charCodeAt(i); h = Math.imul(h, 16777619); }
  return h >>> 0;
}

// One line of the running action's list called this (none: undefined). New each time: at random, the same
// all through one run (so a chat line and an alert say the same). Same for each viewer: theirs, always the
// same while the list is (a run with nobody behind it, at random)
function listPick(name, ctx) {
  const lists = Array.isArray(ctx._lists) ? ctx._lists : [];
  const want = name.toLowerCase();
  const l = lists.find((x) => String((x && x.name) || "").trim().toLowerCase() === want);
  if (!l) return undefined;
  const items = listItems(l);
  if (!items.length) return "";
  const key = String(ctx._listAction || "") + "|" + want;
  ctx._picks = ctx._picks || {};
  if (key in ctx._picks) return ctx._picks[key];
  const who = String(ctx.user || "").trim().toLowerCase();
  const at = l.per === "viewer" && who ? hashOf(who + "|" + want + "|" + items.join("\n")) % items.length : Math.floor(Math.random() * items.length);
  return (ctx._picks[key] = items[at]);
}

// %name% filled in: the action's own random list, what started it, else a variable (%var:name%)
function fill(text, ctx) {
  return String(text == null ? "" : text).replace(/%([A-Za-z0-9_]+(?::[A-Za-z0-9_ ]+)?)%/g, (whole, k) => {
    if (k.startsWith("var:")) { const v = getVar(k.slice(4).trim(), ctx.user); return v === "" ? "0" : String(v); }
    if (!k.includes(":")) { const p = listPick(k, ctx); if (p !== undefined) return fill(p, Object.assign({}, ctx, { _lists: [] })); }
    if (k === "points") return String(channelMode() && !altPlats.has(ctx.platform) ? spentOf(ctx.user) : pointsOf(ctx.login || ctx.user));
    if (k === "pointsname") return pointsName();
    if (k === "rank") return rankOf(ctx.user);
    if (k === "credits") return creditsLine();
    if (k === "sharedchat") return twitchSharedChatOn ? "yes" : "no";
    if (k === "uptime") return uptime();
    if (k === "queue") return vqList().list.map((x) => x.user).join(", ") || "no one";
    if (k === "queuelength") return String(vqList().list.length);
    if (k in ctx) return String(ctx[k] == null ? "" : ctx[k]);
    return k.startsWith("input") ? "" : whole;
  });
}

// A name in a list (commas between), as it's written or with its @
function oneOf(who, list) {
  const w = String(who || "").replace("@", "").trim().toLowerCase();
  return !!w && String(list || "").split(",").some((x) => x.replace("@", "").trim().toLowerCase() === w);
}

function test(left, op, right) {
  const l = String(left).trim(), r = String(right).trim();
  switch (op) {
    case "oneof": return oneOf(l, r);
    case "is": return l.toLowerCase() === r.toLowerCase();
    case "isnt": return l.toLowerCase() !== r.toLowerCase();
    case "contains": return l.toLowerCase().includes(r.toLowerCase());
    case "more": return num(l) > num(r);
    case "less": return num(l) < num(r);
    case "empty": return l === "";
    default: return l !== "";
  }
}

// An action's steps as blocks: If ... Otherwise ... End If, Repeat ... End Repeat, Pick One at Random ...
// End Pick (one left open runs to the end)
const OPENS = { ifblock: "endif", repeat: "endrepeat", randomblock: "endrandom", eachline: "endeachline" };
function blocks(steps, from, until) {
  const out = [];
  let i = from;
  while (i < steps.length) {
    const st = steps[i];
    if (until && (st.type === until || (until === "endif" && st.type === "else"))) return { list: out, at: i };
    if (OPENS[st.type]) {
      const inner = blocks(steps, i + 1, OPENS[st.type]);
      const node = { st, then: inner.list, otherwise: [] };
      i = inner.at;
      if (st.type === "ifblock" && steps[i] && steps[i].type === "else") {
        const rest = blocks(steps, i + 1, "endif");
        node.otherwise = rest.list.filter((x) => x.st.type !== "else");
        i = rest.at;
      }
      out.push(node);
      i++;
      continue;
    }
    if (!["else", "endif", "endrepeat", "endrandom", "endeachline"].includes(st.type)) out.push({ st });
    i++;
  }
  return { list: out, at: i };
}

// An action's steps, in order (a step that says stop, stops it). Queued (One at a Time): after the one
// before it's finished
// One at a Time: each group's own queue (actions in no group share one). A queue can be paused (kept, so it
// stays paused after a restart) and its runs let out one by one: the next, one at random, or a named action's
// (Streamer.bot's action queues). Each run waits until the one before it in that queue is done
const queues = {};
function queueOf(name) {
  const k = String(name || "").trim().toLowerCase();
  if (!queues[k]) queues[k] = { waiting: [], busy: false, release: 0 };
  return queues[k];
}
function queuePaused(name) { return (S().queuesPaused || []).includes(String(name || "").trim().toLowerCase()); }
function queuePump(name) {
  const q = queueOf(name);
  if (q.busy || !q.waiting.length) return;
  if (queuePaused(name) && q.release <= 0) return;
  if (q.release > 0) q.release--;
  const w = q.waiting.shift();
  q.busy = true;
  runNow(w.a, w.ctx, 0).then(w.done, w.done).finally(() => { q.busy = false; queuePump(name); });
}
function run(a, ctx, depth) {
  if (a.queued && !depth) {
    const name = String(a.group || "");
    return new Promise((done) => { queueOf(name).waiting.push({ a, ctx, done }); queuePump(name); });
  }
  return runNow(a, ctx, depth);
}
async function queuePauseSet(name, paused) {
  const k = String(name || "").trim().toLowerCase();
  const list = (S().queuesPaused || []).filter((x) => x !== k);
  if (paused) list.push(k);
  OmniPulse.settings.queuesPaused = list;
  await OmniPulse.app.saveSettings({ queuesPaused: list });
  if (!paused) queuePump(name);
}

async function runNow(a, ctx, depth) {
  depth = depth || 0;
  if (depth > 5) return;
  if (!ctx.action) ctx.action = a.name;
  if (!depth && !ctx.dry) counts.actions++;
  // (its own random lists, while its steps run; one it runs has its own)
  const listsWere = ctx._lists, actionWas = ctx._listAction;
  ctx._lists = Array.isArray(a.lists) ? a.lists : [];
  ctx._listAction = a.name;
  const started = Date.now();
  let failed = "";
  try {
    await runBlocks(blocks(a.steps || [], 0, null).list, ctx, depth);
    if (!depth && !ctx.dry) noted(ctx.user, ctx.command ? ctx.command + (ctx.rawInput ? " " + ctx.rawInput : "") : ctx.fromEvent || (a.trigger && a.trigger.type) || "", a.name + (ctx._said ? ": " + ctx._said : ""), ctx.platform);
  } catch (e) {
    if (e === STOP) return;
    failed = e.message || String(e);
    OmniPulse.log(a.name + ": " + e.message);
    OmniPulse.app.say(a.name + ": " + e.message).catch(() => {});
  } finally {
    if (!ctx.dry) ranOnce(a, ctx, started, failed);
    if (depth) { ctx._lists = listsWere; ctx._listAction = actionWas; }
  }
}

const STOP = { stop: true };
// (For Each Line: at most this many times)
const EACH_LINE_MAX = 500;

// A text file's lines (the app reads it: a whole place on this PC)
async function fileLines(file) {
  const r = await OmniPulse.app.readFile(String(file || "").trim().replace(/^"|"$/g, ""));
  return String((r && r.text) || "").split(/\r?\n/);
}
// Whether a line has the words (capitals counting only when `exact` is on); nothing to find: any line with something on it
function lineHas(line, find, exact) {
  if (String(find || "") === "") return String(line).trim() !== "";
  return yes(exact) ? String(line).includes(find) : String(line).toLowerCase().includes(String(find).toLowerCase());
}
async function runBlocks(list, ctx, depth) {
  for (const n of list) {
    const st = n.st;
    const f = (k) => fill(st[k], ctx);
    if (st.type === "ifblock") { await runBlocks(test(f("left"), st.test, f("right")) ? n.then : n.otherwise, ctx, depth); continue; }
    if (st.type === "repeat") {
      const times = Math.min(100, Math.max(0, Math.floor(num(f("times")))));
      for (let k = 1; k <= times; k++) { ctx.loop = String(k); await runBlocks(n.then, ctx, depth); }
      continue;
    }
    if (st.type === "eachline") {
      // (each line of a file with the words in it (all of them, when it's empty): %line% and %linenumber%)
      const lines = await fileLines(f("file"));
      let ran = 0;
      for (let i = 0; i < lines.length && ran < EACH_LINE_MAX; i++) {
        if (!lineHas(lines[i], f("find"), st.case)) continue;
        ran++;
        ctx.line = lines[i];
        ctx.linenumber = String(i + 1);
        await runBlocks(n.then, ctx, depth);
      }
      continue;
    }
    if (st.type === "randomblock") { if (n.then.length) await runBlocks([n.then[Math.floor(Math.random() * n.then.length)]], ctx, depth); continue; }
    if (st.type === "stop") throw STOP;
    if ((await step(st, ctx, depth)) === false) throw STOP;
  }
}

// A step's "As": the variable its answer's kept in (for this run), %name%
function name(v, dflt) { return String(v || dflt).replace(/%/g, "").trim() || dflt; }

// A sum, worked out safely (numbers, + - * / % ^, brackets, and a few functions): never run as code
function maths(text) {
  const t = String(text).replace(/\s+/g, "");
  let i = 0;
  const FN = { round: Math.round, floor: Math.floor, ceil: Math.ceil, abs: Math.abs, sqrt: Math.sqrt, min: Math.min, max: Math.max,
    random: (a, b) => { const lo = Math.ceil(num(a)), hi = Math.floor(b === undefined ? num(a) : num(b)); return b === undefined ? Math.floor(Math.random() * lo) + 1 : lo + Math.floor(Math.random() * (hi - lo + 1)); } };
  const fail = () => { throw new Error("that sum (" + text + ") isn't one I can do"); };
  const atom = () => {
    if (t[i] === "(") { i++; const v = sum(); if (t[i] !== ")") fail(); i++; return v; }
    if (t[i] === "-") { i++; return -atom(); }
    if (t[i] === "+") { i++; return atom(); }
    const name = /^[a-z]+/i.exec(t.slice(i));
    if (name) {
      i += name[0].length;
      const fn = FN[name[0].toLowerCase()];
      if (!fn || t[i] !== "(") fail();
      i++;
      const args = [];
      if (t[i] !== ")") { args.push(sum()); while (t[i] === ",") { i++; args.push(sum()); } }
      if (t[i] !== ")") fail();
      i++;
      return fn(...args);
    }
    const n = /^\d*\.?\d+(e[+-]?\d+)?/i.exec(t.slice(i));
    if (!n) fail();
    i += n[0].length;
    return parseFloat(n[0]);
  };
  const power = () => { const b = atom(); if (t[i] === "^") { i++; return Math.pow(b, power()); } return b; };
  const product = () => { let v = power(); while (t[i] === "*" || t[i] === "/" || t[i] === "%") { const o = t[i++]; const r = power(); v = o === "*" ? v * r : o === "/" ? v / r : v % r; } return v; };
  const sum = () => { let v = product(); while (t[i] === "+" || t[i] === "-") { const o = t[i++]; const r = product(); v = o === "+" ? v + r : v - r; } return v; };
  const v = sum();
  if (i !== t.length || !isFinite(v)) fail();
  return Math.round(v * 1e6) / 1e6;
}

// How long ago a date was, in words ("2 years, 3 months")
function since(date) {
  const d = new Date(date);
  if (isNaN(d)) return "";
  const now = new Date();
  let months = (now.getFullYear() - d.getFullYear()) * 12 + (now.getMonth() - d.getMonth());
  if (now.getDate() < d.getDate()) months--;
  const years = Math.floor(months / 12);
  months %= 12;
  const days = Math.floor((now - d) / 86400000);
  const n = (k, w) => k + " " + w + (k === 1 ? "" : "s");
  if (years > 0) return n(years, "year") + (months ? ", " + n(months, "month") : "");
  if (months > 0) return n(months, "month");
  return n(Math.max(0, days), "day");
}

async function step(st, ctx, depth) {
  const f = (k) => fill(st[k], ctx);
  // (Send To: where it came from, or Twitch, Kick or both; a reply only in the chat it's replying to)
  const where = st.where || "here";
  const sendTo = where === "here" ? ctx.platform : where === "both" ? "all" : where;
  const say = (to, text) => { if (!text) return; ctx._said = String(text).slice(0, 100); if (ctx.dry) ctx.dry.push(String(text)); else reply(sendTo === ctx.platform ? to : null, text, sendTo); };
  if (ctx.dry && !DRY_SAFE.has(st.type) && !(ctx.real && !TRY_NEVER.has(st.type))) { ctx.dry.push("(would " + (DRY_SAYS[st.type] || "do its " + st.type + " step") + ")"); return true; }
  if (ctx.dry && !ctx.real && st.type === "wait") return true;
  const onKick = ctx.platform === "kick";
  // (Twitch's own steps, not Kick's: left out there)
  if (onKick && ["shoutout", "announce", "marker", "clip"].includes(st.type)) { OmniPulse.log(st.type + ": Twitch's own, not done on Kick"); return true; }
  const to = yes(st.reply) ? ctx.msgId : null;
  switch (st.type) {
    case "say": say(to, f("text")); break;
    case "random": {
      const l = f("lines").split("|").map((x) => x.trim()).filter(Boolean);
      if (l.length) say(null, l[Math.floor(Math.random() * l.length)]);
      break;
    }
    case "wait": await new Promise((ok) => setTimeout(ok, Math.min(3600, Math.max(0, num(f("seconds")))) * 1000)); break;
    case "sound": if (!f("file").trim()) break; await OmniPulse.app.sound(f("file").trim().replace(/^"|"$/g, ""), num(f("volume")), yes(st.wait)); break;
    case "speak": await OmniPulse.app.speak(f("text").slice(0, 500), f("voice").trim(), Math.min(3, Math.max(0.5, num(f("rate")) || 1)), num(f("volume"))); break;
    case "overlay": await OmniPulse.app.overlay({ text: f("text").slice(0, 300), image: f("image").trim().replace(/^"|"$/g, ""), video: f("video").trim().replace(/^"|"$/g, ""), place: st.place || "middle", seconds: Math.min(120, Math.max(1, num(f("seconds")) || 6)) }); break;
    case "if": return test(f("left"), st.test, f("right"));
    case "math": ctx[name(st.into, "answer")] = String(maths(f("expr"))); break;
    case "randomnum": {
      const lo = Math.ceil(num(f("min"))), hi = Math.floor(num(f("max")));
      ctx[name(st.into, "number")] = String(hi < lo ? lo : lo + Math.floor(Math.random() * (hi - lo + 1)));
      break;
    }
    case "text": {
      const v = f("value"), w = v.trim().split(/\s+/).filter(Boolean);
      const out = { upper: v.toUpperCase(), lower: v.toLowerCase(), title: v.toLowerCase().replace(/(^|\s)\S/g, (c) => c.toUpperCase()), trim: v.trim(),
        length: String(v.length), first: w[0] || "", last: w[w.length - 1] || "", word: w[Math.max(0, Math.floor(num(f("n"))) - 1)] || "",
        replace: f("n") ? v.split(f("n")).join(f("with")) : v, rest: w.slice(1).join(" ") }[st.do || "upper"];
      ctx[name(st.into, "text")] = out === undefined ? v : out;
      break;
    }
    case "userinfo": {
      if (onKick || ctx.platform === "kick") { OmniPulse.log("Look Up the Viewer: Twitch's, not Kick's yet"); break; }
      const login = f("who").replace("@", "").trim().toLowerCase();
      if (!login) break;
      const u = (await helix("GET", "users?login=" + encodeURIComponent(login))).data || [];
      if (!u[0]) throw new Error("there's no Twitch account called " + login);
      ctx.displayname = u[0].display_name || login;
      ctx.accountdate = String(u[0].created_at || "").slice(0, 10);
      ctx.accountage = since(u[0].created_at);
      const fo = ((await helix("GET", "channels/followers?broadcaster_id=" + S().userId + "&user_id=" + u[0].id)).data || [])[0];
      ctx.followdate = fo ? String(fo.followed_at || "").slice(0, 10) : "";
      ctx.followage = fo ? since(fo.followed_at) : "";
      let sub = null;
      try { sub = ((await helix("GET", "subscriptions?broadcaster_id=" + S().userId + "&user_id=" + u[0].id)).data || [])[0]; } catch (e) { sub = null; }
      ctx.subtier = sub ? tierName(sub.tier) : "";
      break;
    }
    case "setvar": setVar(fill(st.name, ctx).trim(), f("value"), yes(st.per), yes(st.keep), ctx.user); break;
    case "addvar": {
      const n = fill(st.name, ctx).trim();
      const was = num(getVar(n, yes(st.per) ? ctx.user : ""));
      setVar(n, was + num(f("amount")), yes(st.per), yes(st.keep), ctx.user);
      break;
    }
    case "request": {
      const r = await OmniPulse.app.request(ctx.user || S().login || "", f("query"), onKick ? "kick" : "twitch");
      ctx.reply = r.message;
      if (yes(st.reply)) say(ctx.msgId, r.message);
      break;
    }
    case "wrongsong": {
      const r = await OmniPulse.app.wrongSong(ctx.user || S().login || "", !!ctx.isMod);
      ctx.reply = r.message;
      if (st.say !== false && st.say !== "false") say(ctx.msgId, r.message);
      break;
    }
    case "nowplaying": {
      ctx.reply = (await OmniPulse.app.nowPlaying()).message;
      if (st.say !== false && st.say !== "false") say(ctx.msgId, ctx.reply);
      break;
    }
    case "lights": await OmniPulse.app.lights({ lights: f("lights"), what: st.what || "flash", colour: f("colour"), brightness: num(f("brightness")) || 100, seconds: num(f("for")) }); break;
    case "fetch": {
      const r = await OmniPulse.app.fetchText(f("url").trim());
      ctx[String(st.into || "reply").replace(/%/g, "").trim() || "reply"] = r.text;
      break;
    }
    case "skip": await OmniPulse.app.control("next"); break;
    case "playpause": await OmniPulse.app.control("play"); break;
    case "alert": await OmniPulse.app.alert({ type: st.alert || "follow", user: f("user"), amount: f("amount"), message: f("message"), platform: ctx.platform || "", feed: ctx.fromEvent ? false : undefined }); break;
    case "timeout": {
      if (!ctx.userId) break;
      await helix("POST", "moderation/bans?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId, { data: { user_id: ctx.userId, duration: Math.max(1, num(f("seconds"))), reason: f("reason") } });
      break;
    }
    case "shoutout": {
      const login = f("who").replace("@", "").trim().toLowerCase();
      if (!login) break;
      const u = await helix("GET", "users?login=" + encodeURIComponent(login));
      const id = u.data && u.data[0] && u.data[0].id;
      if (!id) throw new Error("there's no channel called " + login);
      await helix("POST", "chat/shoutouts?from_broadcaster_id=" + S().userId + "&to_broadcaster_id=" + id + "&moderator_id=" + S().userId);
      break;
    }
    case "delete": {
      if (!ctx.msgId) break;
      await helix("DELETE", "moderation/chat?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId + "&message_id=" + encodeURIComponent(ctx.msgId));
      break;
    }
    case "announce": await helix("POST", "chat/announcements?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId, { message: f("text").slice(0, 500), color: st.colour || "primary" }); break;
    case "marker": await helix("POST", "streams/markers", { user_id: S().userId, description: f("text").slice(0, 140) }); break;
    case "randomclip": {
      // (one of a channel's clips, at random: yours, or another's; its 50 most watched, or its featured ones)
      const who = f("who").replace("@", "").trim();
      const id = who ? await twitchUserId(who) : S().userId;
      const list = (await helix("GET", "clips?broadcaster_id=" + encodeURIComponent(id) + "&first=50" + (yes(st.featured) ? "&is_featured=true" : ""))).data || [];
      if (!list.length) throw new Error((who || "your channel") + " has no " + (yes(st.featured) ? "featured " : "") + "clips");
      const c = list[Math.floor(Math.random() * list.length)];
      ctx.clip = c.url || "https://clips.twitch.tv/" + c.id;
      ctx.cliptitle = c.title || "";
      ctx.clipby = c.creator_name || "";
      break;
    }
    case "clip": {
      const c = await helix("POST", "clips?broadcaster_id=" + S().userId);
      const id = c.data && c.data[0] && c.data[0].id;
      if (!id) throw new Error("Twitch didn't make the clip (are you live?)");
      ctx.clip = "https://clips.twitch.tv/" + id;
      break;
    }
    case "title": if (onKick) { await kickApi("PATCH", "channels", { stream_title: f("text").slice(0, 140) }); break; } await helix("PATCH", "channels?broadcaster_id=" + S().userId, { title: f("text").slice(0, 140) }); break;
    case "game": {
      const where = st.where || "here";
      const toKick = where === "kick" || where === "both" || (where === "here" && onKick);
      const toTwitch = where === "twitch" || where === "both" || (where === "here" && !onKick);
      // (on both: one that can't (not signed in, or no such category there) doesn't stop the other, or the steps
      // after; only when neither could)
      const bad = [];
      let set = 0;
      if (toKick) {
        try {
          const c = await kickCategories(f("text").trim());
          const id = c.data && c.data[0] && c.data[0].id;
          if (!id) throw new Error("Kick has no category called " + f("text"));
          await kickApi("PATCH", "channels", { category_id: id });
          set++;
        } catch (e) { bad.push(e.message); }
      }
      if (toTwitch) {
        try {
          const g = await helix("GET", "games?name=" + encodeURIComponent(f("text").trim()));
          const id = g.data && g.data[0] && g.data[0].id;
          if (!id) throw new Error("Twitch has no category called " + f("text"));
          await helix("PATCH", "channels?broadcaster_id=" + S().userId, { game_id: id });
          set++;
        } catch (e) { bad.push(e.message); }
      }
      if (bad.length && !set) throw new Error(bad.join(". "));
      if (bad.length) OmniPulse.log("Set the Category: " + bad.join(". "));
      break;
    }
    case "poll": {
      const choices = f("choices").split("|").map((x) => ({ title: x.trim().slice(0, 25) })).filter((x) => x.title).slice(0, 5);
      if (choices.length < 2) throw new Error("a poll needs two choices at least");
      await helix("POST", "polls", { broadcaster_id: S().userId, title: f("title").slice(0, 60) || "Poll", choices, duration: Math.min(1800, Math.max(15, num(f("seconds")) || 60)) });
      break;
    }
    case "pollend": {
      const p = ((await helix("GET", "polls?broadcaster_id=" + S().userId + "&first=1")).data || [])[0];
      if (!p || p.status !== "ACTIVE") throw new Error("there's no poll going");
      await helix("PATCH", "polls", { broadcaster_id: S().userId, id: p.id, status: "TERMINATED" });
      break;
    }
    case "predict": {
      const outcomes = f("outcomes").split("|").map((x) => ({ title: x.trim().slice(0, 25) })).filter((x) => x.title).slice(0, 10);
      if (outcomes.length < 2) throw new Error("a prediction needs two outcomes at least");
      await helix("POST", "predictions", { broadcaster_id: S().userId, title: f("title").slice(0, 45) || "Prediction", outcomes, prediction_window: Math.min(1800, Math.max(30, num(f("seconds")) || 120)) });
      break;
    }
    case "predictend": {
      const p = ((await helix("GET", "predictions?broadcaster_id=" + S().userId + "&first=1")).data || [])[0];
      if (!p || !["ACTIVE", "LOCKED"].includes(p.status)) throw new Error("there's no prediction going");
      if (st.what === "lock") { await helix("PATCH", "predictions", { broadcaster_id: S().userId, id: p.id, status: "LOCKED" }); break; }
      if (st.what === "cancel") { await helix("PATCH", "predictions", { broadcaster_id: S().userId, id: p.id, status: "CANCELED" }); break; }
      const w = f("winner").trim().toLowerCase();
      const o = (p.outcomes || []).find((x) => String(x.title).toLowerCase() === w) || (p.outcomes || []).find((x) => String(x.title).toLowerCase().startsWith(w) && w);
      if (!o) throw new Error("the prediction has no outcome called " + f("winner"));
      await helix("PATCH", "predictions", { broadcaster_id: S().userId, id: p.id, status: "RESOLVED", winning_outcome_id: o.id });
      break;
    }
    case "reward": {
      const title = f("title").trim();
      if (st.what === "create") { await helix("POST", "channel_points/custom_rewards?broadcaster_id=" + S().userId, { title: title.slice(0, 45), cost: Math.max(1, Math.round(num(f("cost")) || 500)) }); break; }
      const all = (await helix("GET", "channel_points/custom_rewards?broadcaster_id=" + S().userId + "&only_manageable_rewards=true")).data || [];
      const r = all.find((x) => String(x.title).toLowerCase() === title.toLowerCase());
      if (!r) throw new Error("there's no reward called " + title + " that OmniPulse made (Twitch only lets an app change its own)");
      const set = { enable: { is_enabled: true }, disable: { is_enabled: false }, pause: { is_paused: true }, unpause: { is_paused: false }, cost: { cost: Math.max(1, Math.round(num(f("cost")))) } }[st.what || "enable"];
      await helix("PATCH", "channel_points/custom_rewards?broadcaster_id=" + S().userId + "&id=" + r.id, set);
      break;
    }
    case "ad": await helix("POST", "channels/commercial", { broadcaster_id: S().userId, length: Math.min(180, Math.max(30, Math.round(num(f("seconds")) / 30) * 30 || 60)) }); break;
    // (Chat Games: a break started or stopped by an action: a Stream Deck key, a scene change, a command of yours)
    case "chatgames": {
      const w = String(st.what || "start");
      const said = cgBreak(w === "toggle" ? undefined : w !== "stop");
      OmniPulse.log("chat games (" + w + "): " + said);
      break;
    }
    case "raid": {
      if (st.what === "cancel") { await helix("DELETE", "raids?broadcaster_id=" + S().userId); break; }
      const id = await twitchUserId(f("who"));
      await helix("POST", "raids?from_broadcaster_id=" + S().userId + "&to_broadcaster_id=" + id);
      break;
    }
    case "chatmode": {
      const on = yes(st.on), wait = Math.max(0, Math.round(num(f("seconds"))));
      const body = { emote: { emote_mode: on }, subscriber: { subscriber_mode: on }, unique: { unique_chat_mode: on },
        slow: on ? { slow_mode: true, slow_mode_wait_time: Math.min(120, Math.max(3, wait || 10)) } : { slow_mode: false },
        follower: on ? { follower_mode: true, follower_mode_duration: Math.min(129600, wait) } : { follower_mode: false } }[st.mode || "emote"];
      await helix("PATCH", "chat/settings?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId, body);
      break;
    }
    case "ban": {
      const who = f("who").replace("@", "").trim();
      if (!who) break;
      if (onKick) {
        if (who.toLowerCase() !== String(ctx.user || "").toLowerCase() || !ctx.userId) throw new Error("on Kick, only whoever started it can be banned or unbanned (Kick's API has no look-up by name)");
        if (st.what === "unban") await kickApi("DELETE", "moderation/bans", { broadcaster_user_id: Number(S().kickUserId), user_id: Number(ctx.userId) });
        else await kickApi("POST", "moderation/bans", { broadcaster_user_id: Number(S().kickUserId), user_id: Number(ctx.userId), reason: f("reason") || undefined });
        break;
      }
      const id = await twitchUserId(who);
      if (st.what === "unban") await helix("DELETE", "moderation/bans?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId + "&user_id=" + id);
      else await helix("POST", "moderation/bans?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId, { data: { user_id: id, reason: f("reason") } });
      break;
    }
    case "role": {
      const login = f("who").replace("@", "").trim().toLowerCase();
      const id = await twitchUserId(login);
      const q = "?broadcaster_id=" + S().userId + "&user_id=" + id;
      const path = { vip: ["POST", "channels/vips"], unvip: ["DELETE", "channels/vips"], mod: ["POST", "moderation/moderators"], unmod: ["DELETE", "moderation/moderators"] }[st.what || "vip"];
      const timed = vipTimes();
      // (a VIP for a while already, given more time: Twitch turns down making them one again)
      try { await helix(path[0], path[1] + q); } catch (e) { if (!(st.what === "vip" && timed[id])) throw e; }
      if ((st.what || "vip") === "vip") {
        const hours = num(f("hours"));
        if (hours > 0) {
          const from = yes(st.extend) && timed[id] && timed[id].until > Date.now() ? timed[id].until : Date.now();
          timed[id] = { login, until: from + hours * 3600000 };
        } else delete timed[id];
        vipKeep(timed);
        ctx.viphours = timed[id] ? String(Math.round((timed[id].until - Date.now()) / 360000) / 10) : "0";
      } else if (st.what === "unvip" && timed[id]) { delete timed[id]; vipKeep(timed); }
      break;
    }
    case "discord": {
      await discordPost(f("webhook").trim(), f("text"), f("name").trim(), f("ping"), yes(st.card), yes(st.after), ctx);
      break;
    }
    case "obsmedia": await obsCall("TriggerMediaInputAction", { inputName: f("source"), mediaAction: "OBS_WEBSOCKET_MEDIA_INPUT_ACTION_" + String(st.what || "restart").toUpperCase() }); break;
    case "obsbrowser": await obsCall("SetInputSettings", { inputName: f("source"), inputSettings: { url: f("url") } }); break;
    case "obsreplay": await obsCall("SaveReplayBuffer"); break;
    case "obsshot": await obsCall("SaveSourceScreenshot", { sourceName: f("source"), imageFormat: "png", imageFilePath: f("file") }); break;
    case "obsraw": {
      let data = {};
      try { data = JSON.parse(f("data") || "{}"); } catch (e) { throw new Error("its request data isn't JSON"); }
      ctx.obs = JSON.stringify(await obsCall(f("request").trim(), data)).slice(0, 500);
      break;
    }
    case "obsscene": await obsCall("SetCurrentProgramScene", { sceneName: f("scene") }); break;
    case "smartscene": await smartGo(f("name").trim()); break;
    case "obssource": {
      const sceneName = f("scene") || (await obsCall("GetCurrentProgramScene")).currentProgramSceneName;
      const sceneItemId = (await obsCall("GetSceneItemId", { sceneName, sourceName: f("source") })).sceneItemId;
      const was = (await obsCall("GetSceneItemEnabled", { sceneName, sceneItemId })).sceneItemEnabled;
      const on = st.show === "toggle" ? !was : st.show !== "hide";
      await obsCall("SetSceneItemEnabled", { sceneName, sceneItemId, sceneItemEnabled: on });
      const back = num(f("for"));
      if (back > 0) setTimeout(() => { obsCall("SetSceneItemEnabled", { sceneName, sceneItemId, sceneItemEnabled: was }).catch(() => {}); }, Math.min(3600, back) * 1000);
      break;
    }
    case "obstext": await obsCall("SetInputSettings", { inputName: f("source"), inputSettings: { text: f("text") } }); break;
    case "obsmute": {
      if (st.what === "toggle") await obsCall("ToggleInputMute", { inputName: f("source") });
      else await obsCall("SetInputMute", { inputName: f("source"), inputMuted: st.what !== "unmute" });
      break;
    }
    case "obsfilter": await obsCall("SetSourceFilterEnabled", { sourceName: f("source"), filterName: f("filter"), filterEnabled: st.what !== "off" }); break;
    case "obsrecord": await obsCall(st.what === "stop" ? "StopRecord" : st.what === "toggle" ? "ToggleRecord" : "StartRecord"); break;
    case "obsstream": await obsCall(st.what === "stop" ? "StopStream" : st.what === "toggle" ? "ToggleStream" : "StartStream"); break;
    case "quoteadd": {
      const q = await quoteAddNew(f("text"), ctx.user || "");
      if (q) ctx.quotenumber = String(q.n);
      break;
    }
    case "quote": {
      // (by its number, else one at random; shown on stream too, with its sound, video or GIF)
      const n = parseInt(f("number"), 10);
      const got = quotePick(n > 0 ? String(n) : "");
      if (got.miss) { ctx.quote = got.miss; break; }
      ctx.quote = quoteSay(got.q);
      ctx.quotenumber = String(got.q.n);
      if (!ctx.dry) quoteShow(got.q, ctx.user, ctx.platform);
      break;
    }
    case "points": {
      const who = f("who").replace("@", "").trim();
      const n = Math.round(num(f("amount")));
      const c = f("currency"), cname = currencyKey(c) ? c.trim() : pointsName();
      if (!who || (channelMode() && !currencyKey(c))) break;
      if (n < 0 && balanceOf(who, c) < -n) { say(ctx.msgId, "@" + who + ", that takes " + -n + " " + cname + " (you have " + balanceOf(who, c) + ")."); return false; }
      addBalance(who, n, c);
      break;
    }
    case "pointsgive": {
      // (one viewer to another: !give @friend 50)
      const from = f("from").replace("@", "").trim(), to = f("to").replace("@", "").trim();
      const n = Math.round(num(f("amount")));
      const c = f("currency"), cname = currencyKey(c) ? c.trim() : pointsName();
      if (!from || !to || from.toLowerCase() === to.toLowerCase() || !(n > 0)) { say(ctx.msgId, "@" + from + ", give someone else a number of " + cname + ", like !give @friend 50."); return false; }
      if (channelMode() && !currencyKey(c)) break;
      if (balanceOf(from, c) < n) { say(ctx.msgId, "@" + from + ", you have " + balanceOf(from, c) + " " + cname + "."); return false; }
      addBalance(from, -n, c);
      addBalance(to, n, c);
      ctx.given = String(n);
      ctx.balance = String(balanceOf(from, c));
      break;
    }
    case "pointscheck": {
      const who = f("who").replace("@", "").trim();
      ctx.balance = String(balanceOf(who, f("currency")));
      break;
    }
    case "gamble":
    case "slots": {
      const fxBet = { user: String(ctx.user || ""), platform: ctx.platform || "" };
      const bet = betOf(f("bet"), ctx.user, num(f("least")), say, ctx);
      if (bet === null) return false;
      let pays = 0;
      if (st.type === "gamble") pays = Math.random() * 100 < num(f("chance")) ? num(f("payout")) : 0;
      else {
        const sym = f("symbols").split(/\s+/).filter(Boolean);
        const reels = [0, 1, 2].map(() => sym[Math.floor(Math.random() * sym.length)] || "?");
        ctx.reels = reels.join(" ");
        pays = reels[0] === reels[1] && reels[1] === reels[2] ? num(f("three")) : reels[0] === reels[1] || reels[1] === reels[2] || reels[0] === reels[2] ? num(f("two")) : 0;
      }
      const winnings = Math.round(bet * pays);
      addPoints(ctx.user, winnings - bet);
      if (st.type === "slots") fxShow(Object.assign(fxBet, { kind: "slots", reels: String(ctx.reels).split(" "), symbols: f("symbols").split(/\s+/).filter(Boolean).slice(0, 12), bet, winnings, win: winnings > bet }));
      else fxShow(Object.assign(fxBet, { kind: "gamble", chance: Math.max(1, Math.min(99, num(f("chance")) || 50)), bet, winnings, win: winnings > bet }));
      Object.assign(ctx, { bet: String(bet), winnings: String(winnings), won: winnings > bet ? "yes" : "no" });
      say(ctx.msgId, f(winnings > bet ? "win" : "lose"));
      break;
    }
    case "duel": {
      const target = f("who").replace("@", "").trim();
      if (!target || target.toLowerCase() === String(ctx.user).toLowerCase()) break;
      const bet = betOf(f("bet"), ctx.user, 1, say, ctx);
      if (bet === null) return false;
      if (pointsOf(target) < bet) { say(ctx.msgId, "@" + ctx.user + ", " + target + " hasn't " + bet + " " + pointsName() + "."); return false; }
      const secs = Math.min(300, Math.max(5, num(f("seconds")) || 30));
      const c = Object.assign({}, ctx, { target, bet: String(bet), accept: f("accept").trim().toLowerCase() || "!accept", seconds: String(secs) });
      const key = c.platform + "|" + target.toLowerCase();
      say(null, fill(st.ask, c));
      duels[key] = { from: ctx.user, bet, word: c.accept, go: () => {
        delete duels[key];
        if (pointsOf(ctx.user) < bet || pointsOf(target) < bet) return;
        const first = Math.random() < 0.5;
        c.winner = first ? ctx.user : target; c.loser = first ? target : ctx.user;
        addPoints(c.winner, bet); addPoints(c.loser, -bet);
        fxShow({ kind: "duel", a: String(ctx.user), b: String(target), winner: String(c.winner), bet });
        say(null, fill(st.win, c));
      }, off: setTimeout(() => { if (duels[key]) { delete duels[key]; say(null, fill(st.off, c)); } }, secs * 1000) };
      break;
    }
    case "heist": {
      const bet = betOf(f("bet"), ctx.user, num(f("least")), say, ctx);
      if (bet === null) return false;
      const key = ctx.action || "heist";
      const h = heists[key];
      if (h) {
        if (h.crew.some((x) => x.user.toLowerCase() === String(ctx.user).toLowerCase())) break;
        addPoints(ctx.user, -bet);
        h.crew.push({ user: ctx.user, bet });
        break;
      }
      const secs = Math.min(600, Math.max(10, num(f("seconds")) || 60));
      const c = Object.assign({}, ctx, { seconds: String(secs) });
      addPoints(ctx.user, -bet);
      heists[key] = { crew: [{ user: ctx.user, bet }] };
      fxShow({ kind: "heist", phase: "start", user: String(ctx.user), secs });
      say(null, fill(st.start, c));
      setTimeout(() => {
        const crew = (heists[key] || { crew: [] }).crew;
        delete heists[key];
        const out = [], caught = [];
        for (const x of crew) {
          if (Math.random() * 100 < num(fill(st.chance, c))) { const w = Math.round(x.bet * num(fill(st.payout, c))); addPoints(x.user, w); out.push(x.user + " (" + w + ")"); }
          else caught.push(x.user);
        }
        c.winners = out.join(", ") || "no one"; c.losers = caught.join(", ") || "no one";
        fxShow({ kind: "heist", phase: "end", away: out.slice(0, 12), caught: caught.slice(0, 12) });
        say(null, fill(st.end, c));
      }, secs * 1000);
      break;
    }
    case "trivia": {
      if (trivia) break;
      const r = await OmniPulse.fetch("https://opentdb.com/api.php?amount=1&type=multiple&encode=url3986");
      const q = r.ok ? ((await r.json()).results || [])[0] : null;
      if (!q) throw new Error("the Open Trivia Database didn't answer");
      const d = (x) => decodeURIComponent(String(x || ""));
      const choices = q.incorrect_answers.map(d).concat([d(q.correct_answer)]).sort(() => Math.random() - 0.5);
      const letter = "ABCD"[choices.indexOf(d(q.correct_answer))];
      const secs = Math.min(300, Math.max(5, num(f("seconds")) || 30));
      const c = Object.assign({}, ctx, { question: d(q.question), choices: choices.map((x, i) => "ABCD"[i] + ") " + x).join("  "), answer: letter + ") " + d(q.correct_answer), prize: String(Math.round(num(f("prize")))), seconds: String(secs) });
      say(null, fill(st.ask, c));
      trivia = { right: [letter.toLowerCase(), d(q.correct_answer).toLowerCase()], platform: ctx.platform, won: (who) => {
        clearTimeout(trivia.off); trivia = null;
        c.winner = who; addPoints(who, num(c.prize));
        say(null, fill(st.win, c));
      }, off: setTimeout(() => { trivia = null; say(null, fill(st.none, c)); }, secs * 1000) };
      break;
    }
    case "strike": {
      const who = f("who").replace("@", "").trim();
      if (!who) break;
      const k = who.toLowerCase(), all = Object.assign({}, S().strikes || {});
      const had = all[k] && Date.now() - all[k].at < Math.max(1, num(f("forget")) || 24) * 3600000 ? all[k].n : 0;
      const n = had + 1;
      all[k] = { n, at: Date.now() };
      OmniPulse.settings.strikes = all;
      OmniPulse.app.saveSettings({ strikes: all }).catch(() => {});
      ctx.strikes = String(n);
      const banAt = num(f("banat")), outAt = num(f("timeoutat"));
      const c = Object.assign({}, ctx, { user: who });
      if (banAt > 0 && n >= banAt) await step(Object.assign({}, st, { type: "ban", what: "ban", who, reason: f("reason") || "strike " + n }), c, depth);
      else if (outAt > 0 && n >= outAt) {
        if (onKick) await step(Object.assign({}, st, { type: "ban", what: "ban", who, reason: f("reason") }), c, depth);
        else await helix("POST", "moderation/bans?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId, { data: { user_id: await twitchUserId(who), duration: Math.max(1, num(f("seconds"))), reason: f("reason") || "strike " + n } });
      } else say(null, f("warn"));
      break;
    }
    case "readfile": {
      // (the first line with the words in it, and its number; nothing to find: the whole file, and how many lines)
      const lines = await fileLines(f("file"));
      const into = String(st.into || "line").trim() || "line";
      if (f("find") === "") { ctx[into] = lines.join("\n").slice(0, 10000); ctx[into + "number"] = String(lines.length); break; }
      const at = lines.findIndex((l) => lineHas(l, f("find"), st.case));
      ctx[into] = at < 0 ? "" : lines[at];
      ctx[into + "number"] = String(at + 1);
      break;
    }
    case "writefile": await OmniPulse.app.writeFile(f("file").trim().replace(/^"|"$/g, ""), f("text"), st.how === "append"); break;
    case "credits": creditsGo(f("title"), Math.min(120, Math.max(5, num(f("seconds")) || 25))); break;
    case "permit": {
      const who = f("who").replace("@", "").trim().toLowerCase();
      if (!who) break;
      permits[who] = Date.now() + Math.max(5, num(f("seconds")) || 60) * 1000;
      ctx.permitted = who;
      break;
    }
    case "vqueue": {
      const q = vqList(), me = String(ctx.user || "").toLowerCase();
      const at = () => q.list.findIndex((x) => x.user.toLowerCase() === me);
      const most = Math.max(0, Math.floor(num(st.most)));
      let said = "";
      switch (st.do || "join") {
        case "join":
          if (!me) break;
          if (at() >= 0) said = "already";
          else if (!q.open) said = "closed";
          else if (most && q.list.length >= most) said = "full";
          else { q.list.push({ user: ctx.user, platform: ctx.platform || "twitch", at: Date.now() }); said = "joined"; vqSave(); }
          break;
        case "leave": { const i = at(); if (i >= 0) { q.list.splice(i, 1); vqSave(); said = "left"; } else said = "notin"; break; }
        case "next": {
          const n = Math.max(1, Math.floor(num(f("count"))) || 1);
          const took = q.list.splice(0, n);
          ctx.picked = took.map((x) => x.user).join(", ") || "no one (the queue's empty)";
          said = took.length ? "picked" : "empty";
          vqSave();
          break;
        }
        case "remove": {
          const who = f("who").replace("@", "").trim().toLowerCase();
          const i = q.list.findIndex((x) => x.user.toLowerCase() === who);
          if (i >= 0) { q.list.splice(i, 1); vqSave(); said = "removed"; } else said = "notin";
          break;
        }
        case "clear": q.list = []; vqSave(); said = "cleared"; break;
        case "open": q.open = true; vqSave(); said = "opened"; break;
        case "close": q.open = false; vqSave(); said = "closed"; break;
        default: said = q.open ? "open" : "closed";
      }
      const i = at();
      ctx.position = i >= 0 ? String(i + 1) : "";
      ctx.queueresult = said;
      ctx.queueopen = q.open ? "yes" : "no";
      break;
    }
    case "giveenter": {
      if (ctx.user && !entries.some((x) => x.toLowerCase() === ctx.user.toLowerCase())) entries.push(ctx.user);
      break;
    }
    case "givepick": {
      ctx.entries = String(entries.length);
      ctx.winner = entries.length ? entries[Math.floor(Math.random() * entries.length)] : "no one (no one entered)";
      if (yes(st.clear)) entries = [];
      break;
    }
    case "run": {
      const name = f("action").trim().toLowerCase();
      const next = all.find((x) => String(x.name || "").toLowerCase() === name);
      if (next) await run(next, ctx, depth + 1);
      break;
    }
    case "status": await OmniPulse.app.say(f("text")); break;
    // (Meld Studio's: its things found by name; a show or hide only if it isn't already)
    case "meldscene": {
      const sc = meldFind("scene", f("scene"));
      if (!sc) throw new Error("Meld Studio has no scene called " + f("scene"));
      await meldCall("showScene", [sc.id]);
      break;
    }
    case "meldlayer": case "meldeffect": {
      const sc = f("scene").trim() ? meldFind("scene", f("scene")) : Object.entries(meldItems()).map(([id, x]) => Object.assign({ id }, x)).find((x) => x.type === "scene" && x.current);
      if (!sc) throw new Error("Meld Studio has no scene called " + (f("scene") || "(the current one)"));
      const ly = meldFind("layer", f("layer"), sc.id);
      if (!ly) throw new Error("that scene has no layer called " + f("layer"));
      const what = st.what || "toggle";
      if (st.type === "meldlayer") {
        const want = what === "show";
        if (what === "toggle") await meldCall("toggleLayer", [sc.id, ly.id]);
        else if (!!ly.visible !== want) { if (meldObj.methods.setProperty != null) await meldCall("setProperty", [ly.id, "visible", want]); else await meldCall("toggleLayer", [sc.id, ly.id]); }
      } else {
        const fx = meldFind("effect", f("effect"), ly.id);
        if (!fx) throw new Error("that layer has no effect called " + f("effect"));
        if (what === "toggle" || !!fx.enabled !== (what === "on")) await meldCall("toggleEffect", [sc.id, ly.id, fx.id]);
      }
      break;
    }
    case "meldmute": {
      const tr = meldFind("track", f("track"));
      if (!tr) throw new Error("Meld Studio has no audio track called " + f("track"));
      const what = st.what || "toggle";
      if (what === "toggle" || !!tr.muted !== (what === "mute")) await meldCall("toggleMute", [tr.id]);
      break;
    }
    case "meldstream": case "meldrecord": {
      const kind = st.type === "meldstream" ? "Streaming" : "Recording";
      const what = st.what || "toggle";
      await meldCall("sendCommand", ["meld." + what + kind + "Action"]);
      break;
    }
    case "vtshotkey": {
      const want = f("hotkey").trim();
      const list = (await vtsCall("HotkeysInCurrentModelRequest")).availableHotkeys || [];
      const hk = list.find((h) => String(h.name || "").toLowerCase() === want.toLowerCase()) || list.find((h) => h.hotkeyID === want);
      if (!hk) throw new Error("the model in VTube Studio has no hotkey called " + want);
      await vtsCall("HotkeyTriggerRequest", { hotkeyID: hk.hotkeyID });
      break;
    }
    case "vtsexpression": {
      let file = f("expression").trim();
      if (!/\.exp3\.json$/i.test(file)) file += ".exp3.json";
      await vtsCall("ExpressionActivationRequest", { expressionFile: file, active: st.what !== "off" });
      break;
    }
    case "vtsmodel": {
      const want = f("model").trim().toLowerCase();
      const m = ((await vtsCall("AvailableModelsRequest")).availableModels || []).find((x) => String(x.modelName || "").toLowerCase() === want);
      if (!m) throw new Error("VTube Studio has no model called " + f("model"));
      await vtsCall("ModelLoadRequest", { modelID: m.modelID });
      break;
    }
    case "vtsraw": {
      let data = {};
      const raw = f("data").trim();
      if (raw) { try { data = JSON.parse(raw); } catch (e) { throw new Error("its data isn't JSON"); } }
      ctx.vts = JSON.stringify(await vtsCall(f("request").trim(), data)).slice(0, 500);
      break;
    }
    case "aitum": {
      const vertical = st.app !== "multistream";
      const vendor = vertical ? "aitum-vertical-canvas" : "aitum-multistream";
      const what = String(st.what || "start_streaming");
      const data = {};
      if (what === "switch_scene") data.scene = f("scene");
      if (what === "add_chapter") data.chapter_name = f("name");
      if (what === "save_backtrack" && f("name").trim()) data.filename = f("name").trim();
      if (what === "start_output" || what === "stop_output") data.name = f("name");
      await aitumCall(vendor, what, data);
      break;
    }
    case "aitumsource": {
      const { sc, it } = await aitumItem(f("scene"), f("source"));
      const now = st.show === "toggle" ? !it.sceneItemEnabled : st.show !== "hide";
      await obsCall("SetSceneItemEnabled", { sceneUuid: sc.sceneUuid, sceneItemId: it.sceneItemId, sceneItemEnabled: now });
      break;
    }
    case "queue": {
      const name = f("queue");
      const q = queueOf(name);
      const what = String(st.what || "next");
      if (what === "pause") await queuePauseSet(name, true);
      else if (what === "resume") await queuePauseSet(name, false);
      else if (what === "togglepause") await queuePauseSet(name, !queuePaused(name));
      else if (what === "clear") { for (const w of q.waiting.splice(0)) w.done(); }
      else if (what === "shuffle") { for (let i = q.waiting.length - 1; i > 0; i--) { const j = Math.floor(Math.random() * (i + 1)); [q.waiting[i], q.waiting[j]] = [q.waiting[j], q.waiting[i]]; } }
      else {
        // (let one out: the next, one at random, or the first of a named action's)
        let i = what === "random" ? Math.floor(Math.random() * q.waiting.length) : what === "named" ? q.waiting.findIndex((w) => String(w.a.name || "").toLowerCase() === f("action").trim().toLowerCase()) : 0;
        if (i < 0 || !q.waiting.length) break;
        q.waiting.unshift(q.waiting.splice(i, 1)[0]);
        q.release++;
        queuePump(name);
      }
      break;
    }
    case "queuestate": {
      const q = queueOf(f("queue"));
      ctx.queuecount = String(q.waiting.length);
      ctx.queuepaused = queuePaused(f("queue")) ? "yes" : "no";
      ctx.queuebusy = q.busy ? "yes" : "no";
      break;
    }
    case "midiout": {
      const r = await OmniPulse.app.midiOut(f("device"), st.kind || "note", num(f("channel")) || 1, num(f("number")), num(f("value")));
      if (r && r.error) throw new Error(r.error);
      break;
    }
    case "wlchannel": {
      const ch = wlFind("channels", f("channel"), "channel");
      const what = String(st.what || "volume");
      const mixName = f("mix").trim();
      const body = { id: ch.id };
      if (mixName) {
        // (in one mix only: what you hear, or what the stream hears)
        const mx = wlFind("mixes", mixName, "mix");
        const now = (ch.mixes || []).find((y) => y.mixId === mx.id) || {};
        body.mixes = [what === "volume" ? { mixId: mx.id, level: wlLevel(f("value"), now.level) } : { mixId: mx.id, isMuted: wlMuted(what, now.isMuted) }];
      } else if (what === "volume") body.level = wlLevel(f("value"), ch.level);
      else body.isMuted = wlMuted(what, ch.isMuted);
      await wlCall("setChannel", body);
      break;
    }
    case "wleffect": {
      const ch = wlFind("channels", f("channel"), "channel");
      const want = f("effect").trim().toLowerCase();
      const fx = (ch.effects || []).find((e) => String(e.name || e.id || "").toLowerCase() === want || e.id === f("effect").trim());
      if (!fx) throw new Error("the channel " + ch.name + " has no effect called " + f("effect") + ((ch.effects || []).length ? " (it has " + ch.effects.map((e) => e.name || e.id).join(", ") + ")" : ""));
      const on = st.what === "toggle" ? !fx.isEnabled : st.what !== "off";
      await wlCall("setChannel", { id: ch.id, effects: [{ id: fx.id, isEnabled: on }] });
      break;
    }
    case "wlmix": {
      const mx = wlFind("mixes", f("mix"), "mix");
      const what = String(st.what || "volume");
      await wlCall("setMix", what === "volume" ? { id: mx.id, level: wlLevel(f("value"), mx.level) } : { id: mx.id, isMuted: wlMuted(what, mx.isMuted) });
      break;
    }
    case "wlinput": {
      const { device, input } = wlInput(f("input"));
      const what = String(st.what || "mute");
      const one = { id: input.id };
      if (what === "gain") one.gain = { value: wlLevel(f("value"), input.gain && input.gain.value) };
      else if (what === "balance") one.micPcMix = { value: wlLevel(f("value"), input.micPcMix && input.micPcMix.value) };
      else if (what === "gainlock" || what === "gainunlock") one.isGainLockOn = what === "gainlock";
      else one.isMuted = wlMuted(what, input.isMuted);
      await wlCall("setInputDevice", { id: device.id, inputs: [one] });
      break;
    }
    case "wloutput": {
      // (the device you hear Wave Link through, or its volume)
      const want = f("output").trim().toLowerCase();
      let dev = null, out = null;
      for (const d of wlInfo.outputDevices) for (const o of d.outputs || []) if (!out && (String(o.name || "").toLowerCase() === want || String(d.name || "").toLowerCase() === want)) { dev = d; out = o; }
      if (!out) throw new Error("Wave Link has no output called " + f("output"));
      if (st.what === "main") await wlCall("setOutputDevice", { mainOutput: { outputDeviceId: dev.id, outputId: out.id } });
      else if (st.what === "volume") await wlCall("setOutputDevice", { outputDevice: { id: dev.id, outputs: [{ id: out.id, level: wlLevel(f("value"), out.level) }] } });
      else await wlCall("setOutputDevice", { outputDevice: { id: dev.id, outputs: [{ id: out.id, isMuted: wlMuted(st.what, out.isMuted) }] } });
      break;
    }
    case "wlmonitor": {
      // (which mix an output plays: your headphones' Personal Mix, say, swapped for the Stream Mix to hear what
      // the stream hears; an empty output is the one you listen through)
      const want = f("output").trim().toLowerCase();
      let dev = null, out = null;
      for (const d of wlInfo.outputDevices) for (const o of d.outputs || []) {
        if (out) continue;
        const mine = want ? String(o.name || "").toLowerCase() === want || String(d.name || "").toLowerCase() === want
          : wlInfo.mainOutput && d.id === wlInfo.mainOutput.outputDeviceId && o.id === wlInfo.mainOutput.outputId;
        if (mine) { dev = d; out = o; }
      }
      if (!out) throw new Error(want ? "Wave Link has no output called " + f("output") : "Wave Link isn't listening through any output");
      const a = wlFind("mixes", f("mix"), "mix");
      let to = a.id;
      if (st.what === "toggle") { const b = wlFind("mixes", f("mix2"), "mix"); to = out.mixId === a.id ? b.id : a.id; }
      await wlCall("setOutputDevice", { outputDevice: { id: dev.id, outputs: [{ id: out.id, mixId: to }] } });
      out.mixId = to;
      ctx.wlmix = wlName("mixes", to);
      break;
    }
    case "wladdapp": {
      // (the app you're in, moved to a channel: as Wave Link's own Add to Channel)
      if (!wlFocused.id) throw new Error("Wave Link hasn't said which app you're in yet");
      const ch = wlFind("channels", f("channel"), "channel");
      if (!(ch.apps || []).some((x) => x.id === wlFocused.id)) await wlCall("addToChannel", { appId: wlFocused.id, channelId: ch.id });
      ctx.app = wlFocused.name;
      break;
    }
    case "wlsound": {
      const want = f("sound").trim().toLowerCase();
      const so = wlInfo.sounds.find((x) => String(x.friendlyName || x.name || "").toLowerCase() === want || x.id === f("sound").trim());
      if (!so) throw new Error("Wave Link's soundboard has no sound called " + f("sound") + (wlInfo.sounds.length ? " (it has " + wlInfo.sounds.map((x) => x.friendlyName || x.name).join(", ") + ")" : ""));
      await wlCall("triggerSound", { id: so.id });
      break;
    }
    case "wlinfo": {
      // (a channel's volume and mute now, overall and in each mix: %wlvolume%, %wlmuted%, %wlmix_<mix>%)
      await wlRead();
      const ch = wlFind("channels", f("channel"), "channel");
      ctx.wlvolume = String(Math.round(num(ch.level) * 100));
      ctx.wlmuted = ch.isMuted ? "yes" : "no";
      for (const m of ch.mixes || []) ctx["wlmix_" + wlName("mixes", m.mixId).toLowerCase().replace(/\s+/g, "")] = String(Math.round(num(m.level) * 100)) + (m.isMuted ? " (muted)" : "");
      break;
    }
    case "wlraw": {
      let params = null;
      const raw = f("params").trim();
      if (raw) { try { params = JSON.parse(raw); } catch (e) { throw new Error("its parameters aren't JSON"); } }
      ctx.wavelink = JSON.stringify(await wlCall(f("method").trim(), params)).slice(0, 500);
      break;
    }
    case "meldclip": await meldCall("sendCommandWithArgs", ["meld.recordClip", [Math.max(0, Math.min(90, num(f("seconds"))))]]); break;
    case "meldshot": await meldCall("sendCommand", [st.vertical === true || st.vertical === "true" ? "meld.screenshot.vertical" : "meld.screenshot"]); break;
    case "meldwidget": {
      const ev = String(st.event || "CONFETTIPOP_TRIGGER");
      await meldCall("sendStreamEvent", ev === "SUBATHONTIMER_ADDTIME" ? [ev, { amount: Math.max(0, num(f("seconds"))) }] : [ev]);
      break;
    }
    // (Streamlabs Desktop's: its scenes, sources and audio by name)
    case "slobsscene": {
      const sc = await slobsScene(f("scene"));
      await slobsCall("makeSceneActive", "ScenesService", [sc.id]);
      break;
    }
    case "slobssource": {
      const sc = f("scene").trim() ? await slobsScene(f("scene")) : await slobsCall("activeScene", "ScenesService");
      const items = (await slobsCall("getItems", sc.resourceId || 'Scene["' + sc.id + '"]')) || [];
      const it = items.find((x) => String(x.name || "").toLowerCase() === f("source").trim().toLowerCase());
      if (!it) throw new Error("that scene has no source called " + f("source"));
      const what = st.show || "toggle";
      await slobsCall("setVisibility", it.resourceId, [what === "toggle" ? !it.visible : what === "show"]);
      break;
    }
    case "slobsmute": {
      const all = (await slobsCall("getSources", "AudioService")) || [];
      const a = all.find((x) => String(x.name || "").toLowerCase() === f("source").trim().toLowerCase());
      if (!a) throw new Error("Streamlabs Desktop has no audio called " + f("source"));
      const what = st.what || "toggle";
      await slobsCall("setMuted", a.resourceId, [what === "toggle" ? !a.muted : what === "mute"]);
      break;
    }
    case "slobsstream": case "slobsrecord": {
      const m = (await slobsCall("getModel", "StreamingService")) || {};
      const on = st.type === "slobsstream" ? m.streamingStatus && m.streamingStatus !== "offline" : m.recordingStatus && m.recordingStatus !== "offline";
      const what = st.what || "toggle";
      if (what === "toggle" || (what === "start") !== !!on) await slobsCall(st.type === "slobsstream" ? "toggleStreaming" : "toggleRecording", "StreamingService");
      break;
    }
    case "slobsreplay": await slobsCall("saveReplay", "StreamingService"); break;
    // (the fun's steps: a free spin for whoever started it; hype added; a burst of emotes)
    case "spin": await wheelSpin(ctx.user || "", ctx.msgId || null, ctx.platform, true); break;
    case "hypeadd": hypeAdd(Math.max(0, num(f("amount")))); break;
    case "emoterain": fun.burst++; suitePush(); break;
    case "tune": tuneStart(ctx.user || "", null, ctx.platform); break;
    case "groupstate": {
      const g = f("group").trim().toLowerCase();
      // (no group named: nothing to switch; an empty name matched every action outside a group)
      if (!g) break;
      const list = (S().actions || []).map((x) => {
        if (String(x.group || "").trim().toLowerCase() !== g) return x;
        return Object.assign({}, x, { on: st.what === "toggle" ? x.on === false : st.what !== "off" });
      });
      OmniPulse.settings.actions = list;
      loadActions();
      await OmniPulse.app.saveSettings({ actions: list });
      break;
    }
    case "keys": await OmniPulse.app.pressKeys(String(st.keys || "")); break;
    case "open": await OmniPulse.app.openThing(String(st.target || ""), String(st.args || "")); break;
  }
  return true;
}

// ---------- OBS: its own WebSocket server (obs-websocket 5, OBS 28 and later), its password ----------
let obs = null, obsReady = false, obsN = 0;
const obsWaiting = {};
// (how the connection is, for the app: "disconnected", "connecting", "connected" or "error", and why; and OBS's scenes)
let obsState = "disconnected", obsWhy = "", obsSceneNames = [], obsTries = 0;

// SHA-256 (OBS's sign-in: the script has no crypto of its own), of bytes, as bytes
function sha256(bytes) {
  const K = [], H = [];
  let n = 2, found = 0;
  const frac = (x) => ((x - Math.floor(x)) * 4294967296) >>> 0;
  while (found < 64) {
    let prime = true;
    for (let d = 2; d * d <= n; d++) if (n % d === 0) { prime = false; break; }
    if (prime) { if (found < 8) H[found] = frac(Math.pow(n, 1 / 2)); K[found] = frac(Math.pow(n, 1 / 3)); found++; }
    n++;
  }
  const m = bytes.slice();
  const bits = bytes.length * 8;
  m.push(0x80);
  while (m.length % 64 !== 56) m.push(0);
  m.push(0, 0, 0, 0, (bits >>> 24) & 255, (bits >>> 16) & 255, (bits >>> 8) & 255, bits & 255);
  const rotr = (x, k) => (x >>> k) | (x << (32 - k));
  for (let i = 0; i < m.length; i += 64) {
    const w = [];
    for (let j = 0; j < 16; j++) w[j] = (m[i + j * 4] << 24) | (m[i + j * 4 + 1] << 16) | (m[i + j * 4 + 2] << 8) | m[i + j * 4 + 3];
    for (let j = 16; j < 64; j++) {
      const s0 = rotr(w[j - 15], 7) ^ rotr(w[j - 15], 18) ^ (w[j - 15] >>> 3);
      const s1 = rotr(w[j - 2], 17) ^ rotr(w[j - 2], 19) ^ (w[j - 2] >>> 10);
      w[j] = (w[j - 16] + s0 + w[j - 7] + s1) | 0;
    }
    let [a, b, c, d, e, f, g, h] = H;
    for (let j = 0; j < 64; j++) {
      const t1 = (h + (rotr(e, 6) ^ rotr(e, 11) ^ rotr(e, 25)) + ((e & f) ^ (~e & g)) + K[j] + w[j]) | 0;
      const t2 = ((rotr(a, 2) ^ rotr(a, 13) ^ rotr(a, 22)) + ((a & b) ^ (a & c) ^ (b & c))) | 0;
      h = g; g = f; f = e; e = (d + t1) | 0; d = c; c = b; b = a; a = (t1 + t2) | 0;
    }
    H[0] = (H[0] + a) | 0; H[1] = (H[1] + b) | 0; H[2] = (H[2] + c) | 0; H[3] = (H[3] + d) | 0;
    H[4] = (H[4] + e) | 0; H[5] = (H[5] + f) | 0; H[6] = (H[6] + g) | 0; H[7] = (H[7] + h) | 0;
  }
  const out = [];
  H.forEach((x) => out.push((x >>> 24) & 255, (x >>> 16) & 255, (x >>> 8) & 255, x & 255));
  return out;
}

function utf8(t) {
  const out = [];
  for (const ch of String(t)) {
    const c = ch.codePointAt(0);
    if (c < 0x80) out.push(c);
    else if (c < 0x800) out.push(0xc0 | (c >> 6), 0x80 | (c & 63));
    else if (c < 0x10000) out.push(0xe0 | (c >> 12), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
    else out.push(0xf0 | (c >> 18), 0x80 | ((c >> 12) & 63), 0x80 | ((c >> 6) & 63), 0x80 | (c & 63));
  }
  return out;
}

function b64(bytes) {
  const A = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
  let out = "";
  for (let i = 0; i < bytes.length; i += 3) {
    const n = (bytes[i] << 16) | ((bytes[i + 1] || 0) << 8) | (bytes[i + 2] || 0);
    out += A[(n >> 18) & 63] + A[(n >> 12) & 63] + (i + 1 < bytes.length ? A[(n >> 6) & 63] : "=") + (i + 2 < bytes.length ? A[n & 63] : "=");
  }
  return out;
}

// What OBS asks for to sign in: base64(sha256(base64(sha256(password + salt)) + challenge))
function obsAuth(password, salt, challenge) {
  return b64(sha256(utf8(b64(sha256(utf8(password + salt))) + challenge)));
}

function obsConnect() {
  if (!yes(S().obsOn)) return;
  const addr = String(S().obsAddress || "127.0.0.1:4455").trim().replace(/^wss?:\/\//, "");
  const s = OmniPulse.socket("ws://" + addr);
  obs = s;
  obsReady = false;
  if (obsState !== "error") { obsState = "connecting"; obsWhy = ""; }
  s.onmessage = (data) => {
    let m;
    try { m = JSON.parse(data); } catch (e) { return; }
    if (m.op === 0) {
      // (its scenes' events and its outputs')
      // (and Vendors': Aitum Vertical's and Aitum Multistream's, through OBS)
      const d = { rpcVersion: 1, eventSubscriptions: (1 << 2) | (1 << 6) | (1 << 9) };
      const a = m.d && m.d.authentication;
      if (a) d.authentication = obsAuth(String(S().obsPassword || ""), a.salt, a.challenge);
      s.send(JSON.stringify({ op: 1, d }));
    } else if (m.op === 2) {
      obsReady = true;
      obsState = "connected"; obsWhy = ""; obsTries = 0;
      obsCall("GetSceneList").then((d) => { obsSceneNames = obsNames(d.scenes); cgSceneIs(d.currentProgramSceneName); smartSaw(d.currentProgramSceneName); }).catch(() => {});
    } else if (m.op === 5) {
      onObs(m.d.eventType, m.d.eventData || {});
    } else if (m.op === 9) {
      // (a batch, done: how each of its requests went)
      const w = obsWaiting[m.d.requestId];
      if (w) { delete obsWaiting[m.d.requestId]; w.ok(m.d.results || []); }
    } else if (m.op === 7) {
      const w = obsWaiting[m.d.requestId];
      if (!w) return;
      delete obsWaiting[m.d.requestId];
      if (m.d.requestStatus && m.d.requestStatus.result) w.ok(m.d.responseData || {});
      else w.no(new Error("OBS said: " + ((m.d.requestStatus && m.d.requestStatus.comment) || "no")));
    }
  };
  s.onclose = (why) => {
    obsReady = false;
    if (obs !== s) return;
    obs = null;
    // (whatever was being waited for isn't coming)
    for (const k of Object.keys(obsWaiting)) { const w = obsWaiting[k]; delete obsWaiting[k]; w.no(new Error("OBS closed")); }
    // (OBS closed, or its password's wrong: tried again a little later while the chatbot runs. A wrong password's said
    // once, and tried less often)
    const wrong = String(why).includes("4009");
    if (wrong && obsState !== "error") OmniPulse.app.say("OBS didn't take the password in the chatbot's settings.").catch(() => {});
    obsState = wrong ? "error" : "disconnected";
    obsWhy = wrong ? "OBS didn't take the password. Copy it from OBS again (Tools > WebSocket Server Settings > Show Connect Info)." : "OBS isn't answering. Open it, with its WebSocket server on (Tools > WebSocket Server Settings).";
    obsTries++;
    if (!stopped) setTimeout(() => { if (!obs && !stopped) obsConnect(); }, wrong ? 60000 : obsTries < 3 ? 5000 : 15000);
  };
}

function obsCall(requestType, requestData) {
  if (!obs || !obsReady) return Promise.reject(new Error("OBS isn't connected: switch it on in the chatbot's settings, with OBS open (Tools > WebSocket Server Settings: Enable)"));
  const requestId = "r" + ++obsN;
  return new Promise((ok, no) => {
    obsWaiting[requestId] = { ok, no };
    obs.send(JSON.stringify({ op: 6, d: { requestType, requestId, requestData: requestData || {} } }));
    setTimeout(() => { if (obsWaiting[requestId]) { delete obsWaiting[requestId]; no(new Error("OBS didn't answer")); } }, 5000);
  });
}

const obsNames = (scenes) => (scenes || []).map((x) => String(x.sceneName || "")).reverse();
const same = (a, b) => String(a || "").trim().toLowerCase() === String(b || "").trim().toLowerCase();

// ---------- Smart Scenes (WIP): one button for a kind of scene, like Gameplay. It looks at your stream's category and
// goes to that game's scene; with none for it, to the usual one, or the one it went to last. Set off by a shortcut, a
// Stream Deck key, the overlay, a chat command, a redeem, words said, or an action's step ----------
// (each: id, name, scenes [{ game, scene }], other "scene" or "last", scene, command, who "mods" or "all", reward)
function smartList() {
  const v = S().smartScenes;
  try { const l = typeof v === "string" ? JSON.parse(v || "[]") : v; return Array.isArray(l) ? l.filter((x) => x && typeof x === "object" && x.id) : []; } catch (e) { return []; }
}
// (your category now: asked for as it's pressed, so it's never out of date. Twitch's, then Kick's)
async function smartGames() {
  const out = [];
  if (S().userId && apiToken) { try { out.push(String((((await helix("GET", "channels?broadcaster_id=" + S().userId)).data || [])[0] || {}).game_name || "")); } catch (e) {} }
  if (yes(S().kickOn) && S().kickToken && S().kickUserId) { try { out.push(String(((((await kickApi("GET", "channels?broadcaster_user_id=" + encodeURIComponent(S().kickUserId))).data || [])[0] || {}).category || {}).name || "")); } catch (e) {} }
  return out.filter(Boolean);
}
// (where it goes, and why: worked out apart from the going, so it can be tried)
function smartPick(b, games, last) {
  const list = (b.scenes || []).filter((x) => x && x.game && x.scene);
  for (const g of games) { const m = list.find((x) => same(x.game, g)); if (m) return { scene: m.scene, game: g }; }
  const usual = String(b.scene || "").trim();
  const was = String(last || "").trim();
  return { scene: b.other === "last" ? was || usual : usual || was, game: "" };
}
let smartLast = {};
// (a scene of one of the buttons live, however it got there: that button's last one)
function smartSaw(scene) {
  const name = String(scene || "");
  if (!name) return;
  for (const b of smartList()) if ([b.scene].concat((b.scenes || []).map((x) => x && x.scene)).some((x) => x && (same(x, name) || ovIs(name, x)))) smartLast[b.id] = name;
}
async function smartGo(which) {
  const b = smartList().find((x) => x.id === which || same(x.name, which));
  if (!b) throw new Error("There's no Smart Scene called " + which + ". Make one in the Stream Suite, under Smart Scenes.");
  const on = obsReady ? "obs" : slobsReady ? "slobs" : meldReady ? "meld" : "";
  if (!on) throw new Error("Connect OBS, Streamlabs Desktop or Meld Studio first, in the Stream Suite.");
  const games = await smartGames();
  const to = smartPick(b, games, smartLast[b.id]);
  if (!to.scene) throw new Error((games[0] ? "There's no scene for " + games[0] : "Your category couldn't be read") + ", and " + b.name + " has no usual scene. Pick one in Smart Scenes.");
  // (picked from a list, where | and = in a name are spaces: the scene's own name)
  // (a game's scene that's gone from there: the usual one instead)
  const there = (await ovState("")).scenes || [], real = (n) => there.find((x) => same(x, n) || ovIs(x, n)) || "";
  let scene = real(to.scene);
  if (!scene && to.game) { to.game = ""; scene = real(smartPick(b, [], smartLast[b.id]).scene) || real(b.scene); }
  if (!scene) throw new Error("There's no scene called " + to.scene + " in your streaming software.");
  await step({ type: on + "scene", scene }, { user: S().login || S().kickLogin || "", platform: "all", rawInput: "", message: "" }, 0);
  smartLast[b.id] = scene;
  return "Switched to " + scene + (to.game ? " for " + to.game : "") + ".";
}
const smartTold = (p) => p.catch((e) => { OmniPulse.log("Smart Scenes: " + e.message); OmniPulse.app.say(e.message).catch(() => {}); });
// (a command of one of them: your moderators' and yours, unless it's for everyone. Once every 3 seconds)
let smartAt = 0;
function smartCommand(cmd, mod) {
  const b = smartList().find((x) => String(x.command || "").trim() && String(x.command).trim().toLowerCase() === cmd);
  if (!b) return false;
  if ((mod || b.who === "all") && Date.now() - smartAt > 3000) { smartAt = Date.now(); smartTold(smartGo(b.id)); }
  return true;
}
function smartReward(title) { for (const b of smartList()) if (String(b.reward || "").trim() && same(b.reward, title)) smartTold(smartGo(b.id)); }

// OBS's events, to the actions waiting for them
function onObs(type, d) {
  if (type === "SceneListChanged") { obsSceneNames = obsNames(d.scenes); return; }
  if (type === "VendorEvent") return onAitum(d.vendorName, d.eventType, d.eventData || {});
  let when = "", scene = d.sceneName || "";
  if (type === "CurrentProgramSceneChanged") when = "scene";
  else if (type === "StreamStateChanged" && d.outputState === "OBS_WEBSOCKET_OUTPUT_STARTED") when = "streamstart";
  else if (type === "StreamStateChanged" && d.outputState === "OBS_WEBSOCKET_OUTPUT_STOPPED") when = "streamstop";
  else if (type === "RecordStateChanged" && d.outputState === "OBS_WEBSOCKET_OUTPUT_STARTED") when = "recordstart";
  else if (type === "RecordStateChanged" && d.outputState === "OBS_WEBSOCKET_OUTPUT_STOPPED") when = "recordstop";
  if (when) onBroadcast("obs", when, scene);
}

// Aitum Vertical's and Aitum Multistream's events (OBS plugins: their vendor events, as Mix It Up reads them).
// Vertical's are like OBS's own, for its vertical canvas; Multistream's are its extra outputs starting or stopping
function onAitum(vendor, type, d) {
  if (vendor === "aitum-vertical-canvas") {
    const when = { switch_scene: "scene", streaming_started: "streamstart", streaming_stopped: "streamstop", recording_started: "recordstart", recording_stopped: "recordstop" }[type];
    if (when) onBroadcast("aitum", when, when === "scene" ? String(d.new_scene || "") : aitumScene);
    if (type === "switch_scene") aitumScene = String(d.new_scene || "");
  } else if (vendor === "aitum-multistream" && (type === "output_started" || type === "output_stopped")) {
    onBroadcast("aitum", type === "output_started" ? "outputstart" : "outputstop", "", String(d.name || ""));
  }
}
let aitumScene = "";

// Asks Aitum (through OBS): "aitum-vertical-canvas" or "aitum-multistream", one of their requests
async function aitumCall(vendor, requestType, requestData) {
  const r = await obsCall("CallVendorRequest", { vendorName: vendor, requestType, requestData: requestData || {} });
  return (r && r.responseData) || {};
}

// Aitum Vertical's canvas: its scene (the one named, or the one it's showing) and a source's item in it
async function aitumItem(sceneName, sourceName) {
  const canvases = ((await obsCall("GetCanvasList")).canvases || []);
  const cv = canvases.find((c) => /vertical/i.test(String(c.canvasName || ""))) || canvases.find((c) => String(c.canvasName || "") !== "Main");
  if (!cv) throw new Error("OBS has no vertical canvas: is Aitum Vertical installed, with OBS 32 or later?");
  const want = String(sceneName || "").trim() || (await aitumCall("aitum-vertical-canvas", "current_scene")).scene || aitumScene;
  const scenes = (await obsCall("GetSceneList", { canvasUuid: cv.canvasUuid })).scenes || [];
  const sc = scenes.find((x) => String(x.sceneName || "").toLowerCase() === String(want).toLowerCase());
  if (!sc) throw new Error("Aitum Vertical has no scene called " + want);
  if (!sourceName) return { sc };
  const items = (await obsCall("GetSceneItemList", { sceneUuid: sc.sceneUuid })).sceneItems || [];
  const it = items.find((x) => String(x.sourceName || "").toLowerCase() === String(sourceName).trim().toLowerCase());
  if (!it) throw new Error("Aitum Vertical's scene " + sc.sceneName + " has no source called " + sourceName);
  return { sc, it };
}

// Streaming software's events (OBS's, Meld Studio's, Streamlabs Desktop's, Aitum's), to the actions waiting for
// them: on the one they're set to, or any (Any leaves out Aitum: its vertical stream starting isn't your stream)
function onBroadcast(app, when, scene, output) {
  if (when === "scene" && app !== "aitum") { cgSceneIs(scene); smartSaw(scene); }
  for (const a of live) {
    const t = a.trigger;
    if (t.type !== "obs" || (t.when || "scene") !== when) continue;
    const want = t.app || "any";
    if (want !== "any" && want !== app) continue;
    if (want === "any" && app === "aitum") continue;
    if (when === "scene" && String(t.scene || "").trim() && String(t.scene).trim().toLowerCase() !== String(scene || "").toLowerCase()) continue;
    run(a, { user: "", scene, platform: "all", software: app, output: output || "" });
  }
}

// ---------- Elgato Wave Link 3: its local JSON-RPC 2.0 socket (the one Elgato's own Stream Deck plugin uses; no
// published API: as Agash/WaveLink.Client's PROTOCOL.md writes it down). Its port from ws-info.json, else 1884 to
// 1893; Origin "streamdeck://". Levels are 0 to 1 (shown as 0 to 100). Channels are what used to be inputs ----------
let wl = null, wlReady = false, wlN = 0, wlTry = 0, wlInfo = { channels: [], mixes: [], inputDevices: [], outputDevices: [], mainOutput: null, sounds: [] }, wlFocused = { id: "", name: "" };
const wlWaiting = {};
function wlSend(method, params) {
  if (!wl) return Promise.reject(new Error("Wave Link isn't connected: switch it on in the Suite's Connections, with Wave Link 3 open"));
  const id = ++wlN;
  return new Promise((ok, no) => {
    wlWaiting[id] = { ok, no };
    wl.send(JSON.stringify({ id, jsonrpc: "2.0", method, params: params === undefined ? null : params }));
    setTimeout(() => { if (wlWaiting[id]) { delete wlWaiting[id]; no(new Error("Wave Link didn't answer")); } }, 5000);
  });
}
async function wlCall(method, params) {
  if (!wlReady) throw new Error("Wave Link isn't connected: switch it on in the Suite's Connections, with Wave Link 3 open");
  return wlSend(method, params);
}
// (everything it has, read again: after connecting, and when it says something's changed)
let wlReadSoon = null;
async function wlRead() {
  const [c, m, i, o, so] = await Promise.all([wlSend("getChannels"), wlSend("getMixes"), wlSend("getInputDevices"), wlSend("getOutputDevices"), wlSend("getSounds").catch(() => null)]);
  wlInfo = { channels: (c && c.channels) || [], mixes: (m && m.mixes) || [], inputDevices: (i && i.inputDevices) || [], outputDevices: (o && o.outputDevices) || [], mainOutput: (o && o.mainOutput) || null, sounds: (so && so.sounds) || [] };
}
async function wlConnect() {
  if (!yes(S().wlOn)) return;
  // (where it is: its own note of the port, else each of its ports in turn)
  let port = 0;
  try { port = num((await OmniPulse.app.waveLinkPort()).port); } catch (e) {}
  if (!port) port = 1884 + (wlTry++ % 10);
  const s = OmniPulse.socket("ws://127.0.0.1:" + port, { origin: "streamdeck://" });
  wl = s;
  wlReady = false;
  s.onopen = async () => {
    try {
      const info = await wlSend("getApplicationInfo");
      if (!info || info.appID !== "EWL") { s.onclose = null; s.close(); wl = null; if (!stopped) setTimeout(wlConnect, 500); return; }
      await wlRead();
      // (the app you're in is only told once asked for)
      await wlSend("setSubscription", { focusedAppChanged: { isEnabled: true } }).catch(() => {});
      wlReady = true;
      wlTry = 0;
      wlEvent("connected", {});
    } catch (e) { OmniPulse.log("wave link: " + e.message); }
  };
  s.onmessage = (data) => {
    let m;
    try { m = JSON.parse(data); } catch (e) { return; }
    if (m.id != null && wlWaiting[m.id]) {
      const w = wlWaiting[m.id];
      delete wlWaiting[m.id];
      if (m.error) w.no(new Error("Wave Link said: " + (m.error.message || "no"))); else w.ok(m.result || {});
      return;
    }
    // (its notifications: what changed, read again a moment later; the app you're in, to the actions)
    if (!m.method) return;
    if (m.method === "focusedAppChanged") {
      // (its channel: the one whose apps have it)
      const p = m.params || {};
      wlFocused = { id: String(p.id || ""), name: String(p.name || "") };
      const ch = wlInfo.channels.find((y) => (y.apps || []).some((a) => a.id === wlFocused.id));
      wlEvent("focus", { app: wlFocused.name, channel: ch ? String(ch.name || "") : "" });
      return;
    }
    // (the mix you hear: Wave Link empties it a moment, then sets the new one; only the new one counts)
    if (m.method === "outputDeviceChanged" && m.params && wlInfo.mainOutput && m.params.id === wlInfo.mainOutput.outputDeviceId) {
      const now = (m.params.outputs || []).find((o) => o.id === wlInfo.mainOutput.outputId);
      const dev = wlInfo.outputDevices.find((d) => d.id === m.params.id);
      const was = dev && (dev.outputs || []).find((o) => o.id === wlInfo.mainOutput.outputId);
      if (now && now.mixId && was && was.mixId !== now.mixId) { was.mixId = now.mixId; wlEvent("heard", { mix: wlName("mixes", now.mixId) }); }
      else if (now && !now.mixId && was) was.mixId = "";
    }
    if (/Changed$/.test(m.method) && m.method !== "levelMeterChanged") {
      if (m.method === "mixChanged" || m.method === "mixesChanged") wlEvent("mix", {});
      if (wlReadSoon) clearTimeout(wlReadSoon);
      wlReadSoon = setTimeout(() => { wlReadSoon = null; wlRead().catch(() => {}); }, 300);
    }
  };
  s.onclose = () => {
    const was = wlReady;
    wlReady = false;
    if (wl !== s) return;
    wl = null;
    if (was) wlEvent("disconnected", {});
    // (not open, or not found yet: the next port soon; it was open: again in a while)
    if (!stopped) setTimeout(() => { if (!wl && !stopped) wlConnect(); }, was || wlTry % 10 === 0 ? 15000 : 300);
  };
}
function wlName(list, id) { const x = (wlInfo[list] || []).find((y) => y.id === id); return x ? String(x.name || "") : ""; }
// (one of its channels, mixes or inputs by name: as it shows it, capitals not counting; or by its id)
function wlFind(list, name, what) {
  const want = String(name || "").trim().toLowerCase();
  const x = (wlInfo[list] || []).find((y) => String(y.name || "").toLowerCase() === want || y.id === name);
  if (!x) throw new Error("Wave Link has no " + what + " called " + name + (wlInfo[list].length ? " (it has " + wlInfo[list].map((y) => y.name).join(", ") + ")" : ""));
  return x;
}
function wlInput(name) {
  const want = String(name || "").trim().toLowerCase();
  for (const d of wlInfo.inputDevices) for (const i of d.inputs || []) if (String(i.name || "").toLowerCase() === want || String(d.name || "").toLowerCase() === want || i.id === name) return { device: d, input: i };
  throw new Error("Wave Link has no input called " + name);
}
// (a level from what's typed: "60" is 60%; "+10" / "-10" moves it from where it is)
function wlLevel(typed, now) {
  const t = String(typed || "").trim();
  const n = num(t) / 100;
  const v = /^[+-]/.test(t) ? num(now) + n : n;
  return Math.max(0, Math.min(1, Math.round(v * 1000) / 1000));
}
function wlMuted(what, now) { return what === "toggle" ? !now : what === "mute"; }
function wlEvent(when, extra) {
  for (const a of live) {
    if (a.trigger.type !== "wavelink" || (a.trigger.when || "connected") !== when) continue;
    run(a, Object.assign({ user: "", platform: "all" }, extra));
  }
}

// ---------- VTube Studio: its API (Settings > General > Start API, port 8001), with a token it gives once you allow
// OmniPulse in it. The token's kept; Mix It Up's VTube Studio service works the same way ----------
let vts = null, vtsReady = false, vtsN = 0, vtsAsked = false;
const vtsWaiting = {};
function vtsSend(messageType, data) {
  if (!vts) return Promise.reject(new Error("VTube Studio isn't connected: switch it on in the Suite's Connections, with VTube Studio open"));
  const requestID = "op" + ++vtsN;
  return new Promise((ok, no) => {
    vtsWaiting[requestID] = { ok, no };
    vts.send(JSON.stringify({ apiName: "VTubeStudioPublicAPI", apiVersion: "1.0", requestID, messageType, data: data || {} }));
    // (allowing OmniPulse in VTube Studio waits on you: a minute for that one)
    setTimeout(() => { if (vtsWaiting[requestID]) { delete vtsWaiting[requestID]; no(new Error("VTube Studio didn't answer")); } }, messageType === "AuthenticationTokenRequest" ? 60000 : 5000);
  });
}
const VTS_ME = { pluginName: "OmniPulse", pluginDeveloper: "OmniPulse" };
function vtsConnect() {
  if (!yes(S().vtsOn)) return;
  const addr = String(S().vtsAddress || "127.0.0.1:8001").trim().replace(/^wss?:\/\//, "");
  const s = OmniPulse.socket("ws://" + addr);
  vts = s;
  vtsReady = false;
  s.onopen = async () => {
    try {
      let token = String(S().vtsToken || "");
      // (not allowed yet: VTube Studio asks you, once)
      if (!token) {
        if (vtsAsked) return;
        vtsAsked = true;
        OmniPulse.app.say("VTube Studio is asking whether to allow OmniPulse. Click Allow in VTube Studio.").catch(() => {});
        token = String((await vtsSend("AuthenticationTokenRequest", VTS_ME)).authenticationToken || "");
        if (!token) return;
        OmniPulse.settings.vtsToken = token;
        await OmniPulse.app.saveSettings({ vtsToken: token });
      }
      const r = await vtsSend("AuthenticationRequest", Object.assign({ authenticationToken: token }, VTS_ME));
      if (r.authenticated) { vtsReady = true; return; }
      // (its permission taken back in VTube Studio: asked for again the next time it connects)
      OmniPulse.settings.vtsToken = "";
      await OmniPulse.app.saveSettings({ vtsToken: "" });
      vtsAsked = false;
      OmniPulse.app.say("VTube Studio no longer allows OmniPulse. Switch VTube Studio off and on in the Suite's Connections to ask again.").catch(() => {});
    } catch (e) { OmniPulse.log("vtube studio: " + e.message); }
  };
  s.onmessage = (data) => {
    let m;
    try { m = JSON.parse(data); } catch (e) { return; }
    const w = vtsWaiting[m.requestID];
    if (!w) return;
    delete vtsWaiting[m.requestID];
    if (m.messageType === "APIError") w.no(new Error("VTube Studio said: " + ((m.data && m.data.message) || "no")));
    else w.ok(m.data || {});
  };
  s.onclose = () => {
    vtsReady = false;
    if (vts !== s) return;
    vts = null;
    if (!stopped) setTimeout(() => { if (!vts && !stopped) vtsConnect(); }, 15000);
  };
}
async function vtsCall(messageType, data) {
  if (!vtsReady) throw new Error("VTube Studio isn't connected: switch it on in the Suite's Connections, with VTube Studio open and its API started (Settings > General)");
  return vtsSend(messageType, data);
}

// ---------- Meld Studio: its WebChannel (Qt's), on this PC at 127.0.0.1:13376 ----------
// Its object "meld": session.items (its scenes, layers, effects and tracks, by id), isStreaming, isRecording;
// functions called by their index, as Qt's WebChannel has it (github.com/MeldStudio/streamdeck, WebChannelAPI.md)
let meld = null, meldReady = false, meldN = 0, meldObj = null;
const meldWaiting = {};
function meldConnect() {
  if (!yes(S().meldOn)) return;
  const addr = String(S().meldAddress || "127.0.0.1:13376").trim().replace(/^wss?:\/\//, "");
  const s = OmniPulse.socket("ws://" + addr);
  meld = s;
  meldReady = false;
  s.onopen = () => s.send(JSON.stringify({ type: 3, id: ++meldN }));
  s.onmessage = (data) => {
    let m;
    try { m = JSON.parse(data); } catch (e) { return; }
    // (its answer to init: the object, its methods, properties and signals)
    if (m.type === 10 && !meldReady && m.data && m.data.meld) {
      const o = m.data.meld;
      meldObj = { methods: {}, props: {}, propIdx: {}, sig: {} };
      for (const [name, i] of o.methods || []) meldObj.methods[name] = i;
      for (const [i, name, , value] of o.properties || []) { meldObj.props[name] = value; meldObj.propIdx[i] = name; }
      for (const [name, i] of o.signals || []) meldObj.sig[name] = i;
      for (const name of ["sessionChanged", "isStreamingChanged", "isRecordingChanged"]) if (meldObj.sig[name] != null) s.send(JSON.stringify({ type: 7, object: "meld", signal: meldObj.sig[name] }));
      meldReady = true;
      meldScene = meldCurrentScene();
      cgSceneIs(meldScene); smartSaw(meldScene);
      s.send(JSON.stringify({ type: 4 }));
      return;
    }
    if (m.type === 10) { const w = meldWaiting[m.id]; if (w) { delete meldWaiting[m.id]; w(m.data); } return; }
    // (what's changed: its properties' new values, and which signals)
    if (m.type === 2) {
      const was = { streaming: !!(meldObj && meldObj.props.isStreaming), recording: !!(meldObj && meldObj.props.isRecording) };
      for (const u of m.data || []) for (const [i, v] of Object.entries(u.properties || {})) { const name = meldObj.propIdx[i]; if (name) meldObj.props[name] = v; }
      s.send(JSON.stringify({ type: 4 }));
      const now = { streaming: !!meldObj.props.isStreaming, recording: !!meldObj.props.isRecording };
      if (now.streaming !== was.streaming) onBroadcast("meld", now.streaming ? "streamstart" : "streamstop", "");
      if (now.recording !== was.recording) onBroadcast("meld", now.recording ? "recordstart" : "recordstop", "");
      const sc = meldCurrentScene();
      if (sc && sc !== meldScene) { meldScene = sc; onBroadcast("meld", "scene", sc); }
    }
  };
  s.onclose = () => {
    meldReady = false;
    if (meld !== s) return;
    meld = null;
    if (!stopped) setTimeout(() => { if (!meld && !stopped) meldConnect(); }, 15000);
  };
}
let meldScene = "";
function meldItems() { return (meldObj && meldObj.props.session && meldObj.props.session.items) || {}; }
function meldCurrentScene() { const it = Object.values(meldItems()).find((x) => x.type === "scene" && x.current); return it ? it.name : ""; }
// (one of its things by its name: a scene, a layer (in a scene, or any), an effect, a track)
function meldFind(type, name, parent) {
  const want = String(name || "").trim().toLowerCase();
  for (const [id, x] of Object.entries(meldItems())) {
    if (x.type !== type || String(x.name || "").trim().toLowerCase() !== want) continue;
    if (parent && x.parent !== parent) continue;
    return Object.assign({ id }, x);
  }
  return null;
}
function meldCall(method, args) {
  if (!meld || !meldReady || !meldObj) return Promise.reject(new Error("Meld Studio isn't connected: switch it on in the Suite's Connections, with Meld open"));
  const i = meldObj.methods[method];
  if (i == null) return Promise.reject(new Error("this Meld Studio hasn't " + method + " (update Meld?)"));
  const id = ++meldN;
  return new Promise((ok, no) => {
    meldWaiting[id] = ok;
    meld.send(JSON.stringify({ type: 6, object: "meld", method: i, args: args || [], id }));
    setTimeout(() => { if (meldWaiting[id]) { delete meldWaiting[id]; ok(null); } }, 4000);
  });
}

// ---------- Streamlabs Desktop: its Remote Control (Settings > Remote Control), JSON-RPC, on port 59650 ----------
let slobs = null, slobsReady = false, slobsN = 0;
const slobsWaiting = {};
function slobsConnect() {
  if (!yes(S().slobsOn) || !String(S().slobsToken || "").trim()) return;
  const addr = String(S().slobsAddress || "127.0.0.1:59650").trim().replace(/^wss?:\/\//, "");
  const s = OmniPulse.socket("ws://" + addr + "/api/websocket");
  slobs = s;
  slobsReady = false;
  s.onopen = async () => {
    try {
      await slobsCall("auth", "TcpServerService", [String(S().slobsToken).trim()], true);
      slobsReady = true;
      for (const [ev, res] of [["sceneSwitched", "ScenesService"], ["streamingStatusChange", "StreamingService"], ["recordingStatusChange", "StreamingService"]]) slobsCall(ev, res, [], true).catch(() => {});
      slobsCall("activeScene", "ScenesService").then((x) => { cgSceneIs(x && x.name); smartSaw(x && x.name); }).catch(() => {});
    } catch (e) { OmniPulse.app.say("Streamlabs Desktop didn't take its token: " + e.message).catch(() => {}); }
  };
  s.onmessage = (data) => {
    let m;
    try { m = JSON.parse(data); } catch (e) { return; }
    // (an event subscribed to: a scene switched, the stream or recording starting or stopping)
    if (m.result && m.result._type === "EVENT") {
      const r = m.result.resourceId || "", d = m.result.data;
      if (r === "ScenesService.sceneSwitched") onBroadcast("slobs", "scene", (d && d.name) || "");
      if (r === "StreamingService.streamingStatusChange") { if (d === "live") onBroadcast("slobs", "streamstart", ""); if (d === "offline") onBroadcast("slobs", "streamstop", ""); }
      if (r === "StreamingService.recordingStatusChange") { if (d === "recording") onBroadcast("slobs", "recordstart", ""); if (d === "offline") onBroadcast("slobs", "recordstop", ""); }
      return;
    }
    const w = slobsWaiting[m.id];
    if (!w) return;
    delete slobsWaiting[m.id];
    if (m.error) w.no(new Error(m.error.message || "Streamlabs Desktop said no")); else w.ok(m.result);
  };
  s.onclose = () => {
    slobsReady = false;
    if (slobs !== s) return;
    slobs = null;
    if (!stopped) setTimeout(() => { if (!slobs && !stopped) slobsConnect(); }, 15000);
  };
}
function slobsCall(method, resource, args, early) {
  if (!slobs || (!slobsReady && !early)) return Promise.reject(new Error("Streamlabs Desktop isn't connected: switch it on in the Suite's Connections, with its Remote Control on"));
  const id = ++slobsN;
  return new Promise((ok, no) => {
    slobsWaiting[id] = { ok, no };
    slobs.send(JSON.stringify({ jsonrpc: "2.0", id, method, params: { resource, args: args || [] } }));
    setTimeout(() => { if (slobsWaiting[id]) { delete slobsWaiting[id]; no(new Error("Streamlabs Desktop didn't answer")); } }, 5000);
  });
}
// ---------- YouTube: its live chat, read as its own chat window reads it (no key, no sign-in): chat, Super
// Chats and Stickers, new members and their milestones, gifted memberships. Read only for now: nothing's sent
// back to YouTube. Your channel looked at every minute until it's live; its chat then asked for every few
// seconds, as YouTube says to ----------
// One reader for each channel read: yours (key ""), and each Co-Stream guest's added by name (key: their name).
// (a reader: { key, chan, label, yt: its chat while it's live, lookT })
const ytReaders = new Map();
let ytUp = false;
function ytWant() {
  const w = new Map();
  if (ytOn()) w.set("", { chan: String(S().ytChannel || "").trim(), label: "" });
  for (const g of ytGuests()) w.set(g.slug, { chan: g.login || g.slug, label: g.login || g.slug });
  return w;
}
const ytHas = (R) => !stopped && ytReaders.get(R.key) === R;
function ytDrop(R) { if (R.yt && R.yt.timer) clearTimeout(R.yt.timer); if (R.lookT) clearTimeout(R.lookT); R.yt = null; R.lookT = null; }
const YT_HEAD = { "User-Agent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36", "Accept-Language": "en-US,en;q=0.9" };
function ytOn() { return yes(S().ytOn) && !!String(S().ytChannel || "").trim(); }
function ytChannelUrl(chan) {
  const c = String(chan || "").trim().replace(/\/+$/, "");
  if (/^https?:\/\//.test(c)) return c.replace(/\/(live|featured|videos|streams)$/, "");
  if (/^UC[\w-]{20,}$/.test(c)) return "https://www.youtube.com/channel/" + c;
  return "https://www.youtube.com/" + (c.startsWith("@") ? c : "@" + c);
}
// (every channel wanted has its reader, each looking for its live stream; one no longer wanted is dropped)
function ytLook() {
  if (stopped) return;
  const want = ytWant();
  for (const [k, R] of [...ytReaders]) { if (!want.has(k)) { ytDrop(R); ytReaders.delete(k); } }
  for (const [k, w] of want) { if (!ytReaders.has(k)) { const R = { key: k, chan: w.chan, label: w.label, yt: null, lookT: null }; ytReaders.set(k, R); ytLookOne(R); } }
}
async function ytLookOne(R) {
  R.lookT = null;
  if (!ytHas(R) || R.yt) return;
  try {
    let video = "";
    const c = R.chan;
    const m = c.match(/(?:[?&]v=|youtu\.be\/|\/live\/|\/watch\/)([\w-]{11})/);
    if (m) video = m[1];
    else {
      const r = await OmniPulse.fetch(ytChannelUrl(R.chan) + "/live", { headers: YT_HEAD });
      const html = await r.text();
      const v = html.match(/<link rel="canonical" href="https:\/\/www\.youtube\.com\/watch\?v=([\w-]{11})"/) || html.match(/"videoId":"([\w-]{11})"/);
      if (v && /"isLive(Now|Content)?":true/.test(html)) video = v[1];
    }
    if (video) await ytStart(R, video);
  } catch (e) { OmniPulse.log("youtube" + (R.key ? " (guest " + R.key + ")" : "") + ": " + e.message); }
  if (!R.yt && ytHas(R)) R.lookT = setTimeout(() => ytLookOne(R), 60000);
}
async function ytStart(R, video) {
  const r = await OmniPulse.fetch("https://www.youtube.com/live_chat?is_popout=1&v=" + video, { headers: YT_HEAD });
  const html = await r.text();
  const key = (html.match(/"INNERTUBE_API_KEY":"([^"]+)"/) || [])[1];
  const version = (html.match(/"INNERTUBE_CLIENT_VERSION":"([^"]+)"/) || [])[1] || "2.20240101.00.00";
  const cont = (html.match(/"continuation":"([^"]+)"/) || [])[1];
  if (!key || !cont) throw new Error("its chat isn't open (is the stream live, with chat on?)");
  if (!ytHas(R)) return;
  R.yt = { video, key, version, cont, seen: new Set(), timer: null };
  if (!R.key) ytUp = true;
  OmniPulse.app.say(R.key ? R.label + "'s YouTube chat is connected." : "YouTube's chat is connected.").catch(() => {});
  ytPoll(R, true);
}
async function ytPoll(R, first) {
  const yt = R.yt;
  if (!yt || !ytHas(R)) return;
  let wait = 3000;
  try {
    const r = await OmniPulse.fetch("https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?prettyPrint=false&key=" + yt.key, {
      method: "POST",
      headers: Object.assign({ "Content-Type": "application/json" }, YT_HEAD),
      body: JSON.stringify({ context: { client: { clientName: "WEB", clientVersion: yt.version, hl: "en" } }, continuation: yt.cont }),
    });
    if (!r.ok) throw new Error("YouTube said " + r.status);
    const j = await r.json();
    const lc = j.continuationContents && j.continuationContents.liveChatContinuation;
    if (!lc) throw new Error("the stream's chat has ended");
    const c = (lc.continuations || [])[0] || {};
    const next = c.invalidationContinuationData || c.timedContinuationData || c.reloadContinuationData || {};
    if (next.continuation) yt.cont = next.continuation;
    wait = Math.max(1500, Math.min(10000, num(next.timeoutMs) || 3000));
    // (the first answer: what was said before OmniPulse came, not acted on again)
    for (const a of lc.actions || []) { const it = a.addChatItemAction && a.addChatItemAction.item; const d = it && it[Object.keys(it)[0]]; if (d && d.id) { if (first) yt.seen.add(d.id); else ytItem(R, it); } }
  } catch (e) {
    OmniPulse.log("youtube chat: " + e.message);
    if (R.yt === yt) R.yt = null;
    if (!R.key) ytUp = false;
    if (ytHas(R)) R.lookT = setTimeout(() => ytLookOne(R), 30000);
    return;
  }
  if (R.yt === yt) yt.timer = setTimeout(() => ytPoll(R, false), wait);
}
function ytText(runs) { return (runs || []).map((r) => r.text != null ? r.text : r.emoji ? ((r.emoji.shortcuts || [])[0] || r.emoji.emojiId || "") : "").join(""); }
function ytItem(R, item) {
  const yt = R.yt;
  if (!yt) return;
  const k = Object.keys(item)[0], d = item[k] || {};
  if (!d.id || yt.seen.has(d.id)) return;
  yt.seen.add(d.id);
  if (yt.seen.size > 3000) yt.seen = new Set([...yt.seen].slice(-1000));
  const user = (d.authorName && d.authorName.simpleText) || "";
  const userId = d.authorExternalChannelId || "";
  const badges = (d.authorBadges || []).map((b) => { const t = b.liveChatAuthorBadgeRenderer || {}; const ic = (t.icon && t.icon.iconType) || ""; return ic === "OWNER" ? "broadcaster" : ic === "MODERATOR" ? "moderator" : ic === "VERIFIED" ? "verified" : t.customThumbnail ? "member" : ""; }).filter(Boolean);
  const text = ytText(d.message && d.message.runs);
  if (k === "liveChatTextMessageRenderer") {
    OmniPulse.app.dockChat({ platform: "youtube", channel: R.key, shared: !!R.key, sharedFrom: R.label, id: d.id, user, login: user.toLowerCase(), userId, color: "", badges, text, self: false }).catch(() => {});
    onChat({ command: "PRIVMSG", platform: "youtube", channel: R.key, nick: user.toLowerCase(), text, tags: { "display-name": user, badges: badges.map((b) => (b === "member" ? "subscriber" : b) + "/1").join(","), mod: badges.includes("moderator") ? "1" : "0", subscriber: badges.includes("member") ? "1" : "0", id: d.id, "user-id": userId } });
    return;
  }
  const alert = (a) => { if (S().alerts !== false) sendAlert(Object.assign({ platform: "youtube", channel: R.key }, a)); };
  const go = (ev, ctx) => { const c = Object.assign({ platform: "youtube", channel: R.key, user, userId, rawInput: text, message: text, amount: "" }, ctx); Object.assign(c, words(c.rawInput)); fire(ev, c); };
  if (k === "liveChatPaidMessageRenderer" || k === "liveChatPaidStickerRenderer") {
    const amt = (d.purchaseAmountText && d.purchaseAmountText.simpleText) || "";
    alert({ type: "donation", user, amount: amt, message: text });
    go("donation", { amount: amt });
  } else if (k === "liveChatMembershipItemRenderer") {
    const head = d.headerPrimaryText ? ytText(d.headerPrimaryText.runs) : "";
    const months = (head.match(/(\d+)\s*month/i) || [])[1] || "";
    if (months) { alert({ type: "sub", user, amount: months + " months", message: text }); go("resub", { amount: months }); }
    else { alert({ type: "sub", user, amount: "" }); go("sub", { amount: "1" }); }
  } else if (k === "liveChatSponsorshipsGiftPurchaseAnnouncementRenderer") {
    const h = d.header && d.header.liveChatSponsorshipsHeaderRenderer;
    const n = ((h && ytText(h.primaryText && h.primaryText.runs)) || "").match(/(\d+)/);
    const giver = (h && h.authorName && h.authorName.simpleText) || user;
    alert({ type: "gift", user: giver, amount: String(n ? n[1] : 1) });
    go("gift", { user: giver, amount: String(n ? n[1] : 1) });
  }
}
function ytStop() { for (const R of ytReaders.values()) ytDrop(R); ytReaders.clear(); ytUp = false; }

// ---------- TikTok: your LIVE's chat, read by OmniPulse itself by your name (no key, no sign-in; TikTok has no
// official way): chat, gifts and follows. Read only: nothing's sent back to TikTok. OmniPulse looks for your
// LIVE, connects while it's on, and hands what it hears to tiktok() below ----------
let ttUp = false, ttWatching = 0, ttAsked = false, ttSeen = new Set();
function ttName() { return String(S().ttUser || "").trim().replace(/^https?:\/\/(www\.|m\.)?tiktok\.com\//i, "").replace(/[/?#].*$/, "").replace(/^@/, "").trim(); }
function ttOn() { return yes(S().ttOn) && !!ttName(); }
function ttStart(tries) {
  if (stopped || !ttOn()) return;
  ttAsked = true;
  // (asked as the chatbot starts, the app may not be ready to answer yet: asked again a few seconds on)
  const n = tries || 0;
  OmniPulse.app.tiktok({ user: ttName() }).catch((e) => {
    if (n < 10) setTimeout(() => ttStart(n + 1), 3000);
    else OmniPulse.log("tiktok: " + e.message);
  });
}
function ttStop() {
  if (ttAsked) OmniPulse.app.tiktok({ user: "" }).catch(() => {});
  ttUp = false; ttWatching = 0; ttAsked = false;
}
function ttEvent(ev) {
  ev = ev || {};
  if (stopped || !ttOn()) return;
  if (ev.type === "state") {
    const was = ttUp;
    ttUp = !!ev.up;
    if (!ttUp) ttWatching = 0;
    if (ttUp && !was) OmniPulse.app.say("TikTok's chat is connected.").catch(() => {});
    if (ev.note) OmniPulse.log("tiktok: " + ev.note);
    return;
  }
  if (ev.type === "viewers") { ttWatching = num(ev.count); return; }
  // (a message TikTok sends twice is taken once)
  if (ev.id) { if (ttSeen.has(ev.id)) return; ttSeen.add(ev.id); if (ttSeen.size > 3000) ttSeen = new Set([...ttSeen].slice(-1000)); }
  const user = String(ev.name || ev.login || "").trim(), login = String(ev.login || user).toLowerCase(), userId = String(ev.userId || "");
  if (!user) return;
  const text = String(ev.text || "");
  if (ev.type === "chat") {
    if (!text) return;
    const badges = Array.isArray(ev.badges) ? ev.badges : [];
    OmniPulse.app.dockChat({ platform: "tiktok", id: String(ev.id || ""), user, login, userId, color: "", badges, text, self: false }).catch(() => {});
    onChat({ command: "PRIVMSG", platform: "tiktok", nick: login, text, tags: { "display-name": user, badges: badges.map((b) => b + "/1").join(","), mod: badges.includes("moderator") ? "1" : "0", subscriber: badges.includes("subscriber") ? "1" : "0", id: String(ev.id || ""), "user-id": userId } });
    return;
  }
  const alert = (a) => { if (S().alerts !== false) sendAlert(Object.assign({ platform: "tiktok" }, a)); };
  const go = (name, ctx) => { const c = Object.assign({ platform: "tiktok", user, userId, rawInput: text, message: text, amount: "" }, ctx); Object.assign(c, words(c.rawInput)); fire(name, c); };
  if (ev.type === "follow") { alert({ type: "follow", user }); go("follow", {}); }
  else if (ev.type === "gift") {
    // (a gift, in TikTok's words: its name, how many, and what they're worth in diamonds)
    const count = Math.max(1, Math.round(num(ev.count))), worth = Math.round(num(ev.diamonds) * count);
    const amount = (ev.gift || "a gift") + (count > 1 ? " \u00d7" + count : "") + (worth > 0 ? " (" + worth + (worth === 1 ? " diamond)" : " diamonds)") : "");
    alert({ type: "donation", user, amount, message: "" });
    go("donation", { amount });
  }
}

async function slobsScene(name) {
  const all = (await slobsCall("getScenes", "ScenesService")) || [];
  const sc = all.find((x) => String(x.name || "").toLowerCase() === String(name || "").trim().toLowerCase());
  if (!sc) throw new Error("Streamlabs Desktop has no scene called " + name);
  return sc;
}

// ---------- the Viewer List dock: who's in your Twitch chat (Twitch's own list, which needs the moderator
// permission to read chatters), and on Kick and YouTube (which have no such list) who's chatted this stream; each
// with their role, sent to the app for the dock (/dock/viewers) ----------
const chatters = new Map();
let viewersTimer = null, viewersWait = null;
let twitchIn = { list: [], total: 0, can: null, note: "" }, twitchMods = new Set(), twitchVips = new Set(), rolesAt = 0;
let kickWatching = null;
function roleOf(badges) {
  const s = String(badges || "");
  return /broadcaster\//.test(s) ? "broadcaster" : /moderator\//.test(s) ? "moderator" : /vip\//.test(s) ? "vip" : /(subscriber|founder)\//.test(s) ? "subscriber" : "viewer";
}
function viewerSeen(platform, login, name, userId, badges, color) {
  const k = platform + "|" + String(login).toLowerCase();
  chatters.set(k, { platform, login: String(login).toLowerCase(), name: String(name || login), userId: String(userId || ""), role: roleOf(badges), color: String(color || ""), at: Date.now() });
  if (chatters.size > 5000) { const old = Array.from(chatters.entries()).sort((a, c) => a[1].at - c[1].at).slice(0, 1000); for (const [o] of old) chatters.delete(o); }
  viewersSoon();
}
// (sent a moment after a change, at most every 3 s)
function viewersSoon() { if (!viewersWait) viewersWait = setTimeout(() => { viewersWait = null; viewersPush(); }, 3000); }
// Twitch's list of who's in chat (all of it, a page at a time), its moderators and VIPs (every 10 minutes), and
// how many are watching on Kick
async function viewersRefresh() {
  if (S().token && S().userId && apiToken) {
    try {
      const list = [];
      let cursor = "", total = 0;
      for (let page = 0; page < 10; page++) {
        const j = await helix("GET", "chat/chatters?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId + "&first=1000" + (cursor ? "&after=" + encodeURIComponent(cursor) : ""));
        for (const u of j.data || []) list.push({ login: String(u.user_login || "").toLowerCase(), name: u.user_name || u.user_login, userId: String(u.user_id || "") });
        total = num(j.total) || list.length;
        cursor = (j.pagination && j.pagination.cursor) || "";
        if (!cursor) break;
      }
      twitchIn = { list, total, can: true, note: "" };
    } catch (e) {
      twitchIn = { list: [], total: 0, can: false, note: /40[13]/.test(e.message) ? "To see everyone in your Twitch chat, sign your channel in to Twitch again (Settings > Streaming > Suite > Twitch). Until then, this shows who's chatted." : "" };
    }
    if (Date.now() - rolesAt > 10 * 60000) {
      rolesAt = Date.now();
      const all = async (path) => { const out = new Set(); let cursor = ""; for (let page = 0; page < 10; page++) { const j = await helix("GET", path + "&first=100" + (cursor ? "&after=" + encodeURIComponent(cursor) : "")); for (const u of j.data || []) out.add(String(u.user_id)); cursor = (j.pagination && j.pagination.cursor) || ""; if (!cursor) break; } return out; };
      try { twitchMods = await all("moderation/moderators?broadcaster_id=" + S().userId); } catch (e) {}
      try { twitchVips = await all("channel/vips?broadcaster_id=" + S().userId); } catch (e) {}
    }
  }
  if (yes(S().kickOn) && String(S().kickChannel || "").trim()) {
    try {
      const slug = String(S().kickChannel).trim().toLowerCase().replace(/_/g, "-");
      const r = await OmniPulse.fetch("https://kick.com/api/v2/channels/" + encodeURIComponent(slug), { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
      if (r.ok) { const ch = await r.json(); kickWatching = ch.livestream ? num(ch.livestream.viewer_count) : null; }
    } catch (e) {}
  }
  viewersPush();
}
function viewersPush() {
  const rows = [], twitchSeen = new Set();
  const seen = (platform, login) => chatters.get(platform + "|" + login);
  // (Twitch: everyone in chat, by Twitch's list; who's chatted, if it can't be read)
  for (const u of twitchIn.list) {
    const c = seen("twitch", u.login);
    const role = u.userId === String(S().userId) ? "broadcaster" : twitchMods.has(u.userId) ? "moderator" : twitchVips.has(u.userId) ? "vip" : c ? c.role : "viewer";
    rows.push({ p: "twitch", login: u.login, name: u.name, userId: u.userId, role, color: c ? c.color : "", at: c ? c.at : 0 });
    twitchSeen.add(u.login);
  }
  for (const c of chatters.values()) {
    if (c.platform === "twitch" && twitchSeen.has(c.login)) continue;
    rows.push({ p: c.platform, login: c.login, name: c.name, userId: c.userId, role: c.platform === "twitch" && twitchMods.has(c.userId) ? "moderator" : c.role, color: c.color, at: c.at });
  }
  const count = (pl) => rows.filter((r) => r.p === pl).length;
  OmniPulse.app.dockViewers({
    at: Date.now(), live: isLive, rows: rows.slice(0, 10000),
    platforms: {
      twitch: { on: !!(S().token && S().userId), full: twitchIn.can === true, inChat: twitchIn.can ? twitchIn.total : count("twitch"), note: twitchIn.note },
      kick: { on: yes(S().kickOn), watching: kickWatching, chatted: count("kick") },
      youtube: { on: count("youtube") > 0, chatted: count("youtube") },
      tiktok: { on: ttOn() && (ttUp || count("tiktok") > 0), watching: ttWatching, chatted: count("tiktok") },
    },
  }).catch(() => {});
}

// ---------- points (a currency, as Mix It Up's): for chatting while you're live, kept ----------
const seen = {};
// (each chatter's rank as they last chatted: for payouts' multipliers)
const seenRank = {};
// (who's chatted, and when: Each Viewer, Every Few Minutes)
const present = {};
let entries = [], pointsTimer = null, saveSoon = null, isLive = false, adTimer = null;

// ---------- Mix It Up's extras: games on points, ranks, the credits ----------
let duels = {}, heists = {}, trivia = null, credits = {};

// A bet: a number or "all", at least so many, and theirs to bet (taken from them by the game)
function betOf(text, user, least, say, ctx) {
  if (channelMode()) { say(ctx.msgId, "@" + user + ", games on points are off here: this channel uses channel points."); return null; }
  const have = pointsOf(user);
  const bet = String(text).trim().toLowerCase() === "all" ? have : Math.floor(num(text));
  if (!(bet > 0) || bet < Math.max(1, least)) { say(ctx.msgId, "@" + user + ", bet at least " + Math.max(1, least) + " " + pointsName() + " (you have " + have + ")."); return null; }
  if (bet > have) { say(ctx.msgId, "@" + user + ", you have " + have + " " + pointsName() + "."); return null; }
  return bet;
}

// (chat: a duel's accept word from whoever was challenged; a trivia question's answer)
function gameChat(user, text, platform) {
  const said = text.trim().toLowerCase(), key = platform + "|" + String(user).toLowerCase();
  const d = duels[key];
  if (d && said === d.word) { clearTimeout(d.off); d.go(); }
  if (trivia && trivia.platform === platform && trivia.right.includes(said)) trivia.won(user);
}

// A viewer's rank, by their points (the settings' list: "0 Newcomer, 100 Regular...")
function rankOf(user) {
  const have = rankScore(user);
  let best = "";
  String(S().pointsRanks || "").split(",").map((x) => /^\s*(\d+)\s+(.+?)\s*$/.exec(x)).filter(Boolean)
    .map((m) => [num(m[1]), m[2]]).sort((a, b) => a[0] - b[0]).forEach(([at, title]) => { if (have >= at) best = title; });
  return best;
}

// Who did what since going live, for the credits
const CREDIT_OF = { follow: "Followers", sub: "Subscribers", resub: "Subscribers", gift: "Gifted Subs", bits: "Cheers", raid: "Raiders", donation: "Donations", charity: "Donations", chat: "Chatters", song: "Songs Played" };
function credit(ev, user) {
  const part = CREDIT_OF[ev];
  if (!part || !user) return;
  const list = (credits[part] = credits[part] || []);
  if (!list.some((x) => x.toLowerCase() === String(user).toLowerCase())) list.push(String(user));
}
function creditParts() { return Object.values(CREDIT_OF).filter((p, i, a) => a.indexOf(p) === i && credits[p] && credits[p].length); }
function creditsLine() { return creditParts().map((p) => p + ": " + credits[p].join(", ")).join(" \u{b7} ") || "no one yet"; }
// (the Credits widget's: each part that's switched on (all are, at first), in order, with its names; when they
// were last rolled, and how)
const CREDIT_PARTS = ["Followers", "Subscribers", "Gifted Subs", "Cheers", "Raiders", "Donations", "Chatters", "Songs Played"];
function creditsWidget() {
  const x = S(), on = (p) => x["credits_" + p.replace(/\s+/g, "")] !== false;
  return {
    title: String(x.creditsTitle || "Thanks for watching!"), end: String(x.creditsEnd === undefined ? "See you next stream!" : x.creditsEnd),
    parts: CREDIT_PARTS.filter((p) => on(p) && credits[p] && credits[p].length).map((p) => ({ name: p, list: credits[p].slice(0, 400) })),
    speed: String(x.creditsSpeed || "normal"), loop: yes(x.creditsLoop), rollAt: fun.creditsAt || 0,
  };
}
// (rolled now: the widget's, if it's on; else as an overlay, as the step always did)
function creditsGo(title, seconds) {
  if (!widgetsOff().includes("credits")) { fun.creditsAt = Date.now(); suitePush(); return; }
  OmniPulse.app.overlay({ text: creditsRoll(title), place: "roll", seconds }).catch(() => {});
}
function creditsRoll(title) { return [title].concat(creditParts().map((p) => "\n" + p + "\n" + credits[p].join("\n"))).join("\n").trim(); }

function pointsName() { return String(S().pointsName || "points").trim() || "points"; }
function pointsOf(who) { return num((S().points || {})[String(who || "").toLowerCase()]); }

// A payout: times their rank's multiplier (the highest that fits), and never past the cap (0: none)
function payOut(who, base, r) {
  const x = S();
  const times = Math.max(1, ...[[r.mod, x.pointsModX], [r.vip, x.pointsVipX], [r.sub, x.pointsSubX]].filter((y) => y[0]).map((y) => num(y[1]) || 1));
  let n = Math.round(base * times);
  const cap = Math.round(num(x.pointsCap));
  if (cap > 0) n = Math.min(n, cap - pointsOf(who));
  if (n > 0) addPoints(who, n);
}

// Other currencies (tickets, gems: any name), kept apart from the main points and changed only by actions
function currencyKey(c) { const k = String(c || "").trim().toLowerCase(); return k && k !== pointsName().toLowerCase() && k !== "points" ? k : ""; }
function balanceOf(who, c) { const k = currencyKey(c); return k ? num(((S().currencies || {})[k] || {})[String(who || "").toLowerCase()]) : pointsOf(who); }
function addBalance(who, n, c) {
  const k = currencyKey(c);
  if (!k) return addPoints(who, n);
  const u = String(who || "").toLowerCase();
  if (!u || !n) return;
  const all = Object.assign({}, S().currencies || {});
  all[k] = Object.assign({}, all[k] || {});
  all[k][u] = Math.max(0, num(all[k][u]) + n);
  OmniPulse.settings.currencies = all;
  if (currencySoon) clearTimeout(currencySoon);
  currencySoon = setTimeout(() => { OmniPulse.app.saveSettings({ currencies: S().currencies }).catch(() => {}); }, 3000);
}
let currencySoon = null;

function addPoints(who, n) {
  const k = String(who || "").toLowerCase();
  if (!k || !n) return;
  const all = Object.assign({}, S().points || {});
  all[k] = Math.max(0, num(all[k]) + n);
  OmniPulse.settings.points = all;
  if (saveSoon) clearTimeout(saveSoon);
  saveSoon = setTimeout(() => { OmniPulse.app.saveSettings({ points: S().points }).catch(() => {}); }, 3000);
}

// ---------- channel points as the currency: Twitch and Kick let no app see or take a viewer's channel points, so
// what costs something is a reward they redeem (Request a Song, Spin the Wheel), given back if it can't be done;
// and the channel points each viewer spends on your rewards are kept, for their rank ----------
function channelMode() { return yes(S().pointsOn) && S().pointsCurrency === "channel"; }
function spentOf(who) { return num((S().spent || {})[String(who || "").toLowerCase()]); }
let spentSoon = null;
function addSpent(who, n) {
  const k = String(who || "").toLowerCase();
  if (!k || !(n > 0)) return;
  const all = Object.assign({}, S().spent || {});
  all[k] = num(all[k]) + n;
  OmniPulse.settings.spent = all;
  if (spentSoon) clearTimeout(spentSoon);
  spentSoon = setTimeout(() => { OmniPulse.app.saveSettings({ spent: S().spent }).catch(() => {}); }, 3000);
}
// (what a rank counts: the app's points, the channel points spent on your rewards, or both)
function rankBy() { const by = String(S().pointsRankBy || ""); return by === "spent" || by === "both" || by === "points" ? by : channelMode() ? "spent" : "points"; }
function rankScore(who) { const by = rankBy(); return by === "spent" ? spentOf(who) : by === "both" ? pointsOf(who) + spentOf(who) : pointsOf(who); }
function rankScoreName() { return rankBy() === "spent" ? "channel points spent" : pointsName(); }

// (the paid features' rewards, as kept: "<feature>Reward<Platform>" ids)
const PAID = {
  sr: { title: "Request a Song", prompt: "The song and who it's by, like: take on me by a-ha", input: true, cost: (x) => Math.max(1, Math.round(num(x.srCost) || 500)), colour: "#1DB954" },
  wheel: { title: "Spin the Wheel", prompt: "", input: false, cost: (x) => Math.max(1, Math.round(num(x.wheelCost) || 300)), colour: "#B48EFF" },
};
function paidOf(platform, rewardId, title) {
  const x = S(), key = platform === "kick" ? "Kick" : "Twitch";
  return Object.keys(PAID).find((k) => (rewardId && String(x[k + "Reward" + key] || "") === String(rewardId)) || (!rewardId && title && title === PAID[k].title && x[k + "Reward" + key])) || "";
}
// A paid feature's reward redeemed: done (a song requested, the wheel spun) and kept, or given back if it can't
// be done. True if it was one of them
async function paidReward(platform, rewardId, title, redemptionId, user, userId, input, cost) {
  const which = paidOf(platform, rewardId, title);
  if (!which) return false;
  let ok = false;
  try {
    if (which === "sr") {
      if (S().requests === false) reply(null, "@" + user + " song requests are off right now, so your points are given back.", platform);
      else if (!String(input || "").trim()) reply(null, "@" + user + " put the song in the box when you redeem it. Your points are given back.", platform);
      else {
        const r = await OmniPulse.app.request(user, input, platform);
        counts.requests++;
        ok = r.ok !== false;
        noted(user, "Request a Song: " + input, r.message, platform);
        reply(null, r.message + (ok ? "" : " Your points are given back."), platform);
      }
    } else {
      if (wheelPrizes().length < 2 || (fun.wheel && Date.now() - fun.wheel.at < 9000)) reply(null, "@" + user + " the wheel can't spin right now, so your points are given back.", platform);
      else { await wheelSpin(user, null, platform, true); ok = true; }
    }
  } catch (e) { OmniPulse.log("paid reward: " + e.message); }
  // (counted for their rank only if it's kept: one given back cost them nothing)
  if (ok) addSpent(user, cost);
  settleRedemption(platform, rewardId || String(S()[which + "Reward" + (platform === "kick" ? "Kick" : "Twitch")] || ""), redemptionId, userId, ok).catch((e) => OmniPulse.log("redemption: " + e.message));
  return true;
}
// (kept, or given back: Twitch's redemption fulfilled or cancelled; Kick's accepted or rejected, found among the
// reward's waiting ones by who redeemed it if Kick's live feed didn't say which)
async function settleRedemption(platform, rewardId, redemptionId, userId, ok) {
  if (platform === "kick") {
    let id = redemptionId;
    if (!id && rewardId) {
      const j = await kickApi("GET", "channels/rewards/redemptions?reward_id=" + encodeURIComponent(rewardId) + "&status=pending", null, false, "channel");
      const list = ((j.data || [])[0] || {}).redemptions || [];
      const mine = list.filter((r) => !userId || String((r.redeemer || {}).user_id || "") === String(userId)).sort((a, c) => String(c.redeemed_at || "").localeCompare(String(a.redeemed_at || "")));
      id = mine[0] && mine[0].id;
    }
    if (id) await kickApi("POST", "channels/rewards/redemptions/" + (ok ? "accept" : "reject"), { ids: [id] }, false, "channel");
    return;
  }
  if (!redemptionId || !rewardId || !S().userId) return;
  await helix("PATCH", "channel_points/custom_rewards/redemptions?broadcaster_id=" + S().userId + "&reward_id=" + encodeURIComponent(rewardId) + "&id=" + encodeURIComponent(redemptionId), { status: ok ? "FULFILLED" : "CANCELED" });
}
// The paid features' rewards made (or brought up to date: their price) on Twitch and Kick, as signed in. Only
// rewards OmniPulse makes can have their points given back, so it makes its own
async function makePointRewards(values) {
  const x = Object.assign({}, S(), values || {});
  const done = [], failed = [], keep = {};
  const want = Object.keys(PAID).filter((k) => k !== "wheel" || yes(x.wheelOn));
  for (const k of want) {
    const r = PAID[k], cost = r.cost(x);
    if (x.token && x.userId) {
      const body = { title: r.title, cost, prompt: r.prompt, is_user_input_required: r.input, background_color: r.colour, should_redemptions_skip_request_queue: false };
      try {
        let id = String(x[k + "RewardTwitch"] || "");
        if (id) { try { await helix("PATCH", "channel_points/custom_rewards?broadcaster_id=" + x.userId + "&id=" + encodeURIComponent(id), { cost, title: r.title, is_enabled: true }); } catch (e) { if (/404|403/.test(e.message)) id = ""; else throw e; } }
        if (!id) id = String((((await helix("POST", "channel_points/custom_rewards?broadcaster_id=" + x.userId, body)).data || [])[0] || {}).id || "");
        if (id) { keep[k + "RewardTwitch"] = id; done.push(r.title + " on Twitch (" + cost + ")"); }
      } catch (e) { failed.push(r.title + " on Twitch: " + e.message); }
    }
    if (yes(x.kickOn) && x.kickToken) {
      const body = { title: r.title, cost, description: r.prompt, is_user_input_required: r.input, background_color: r.colour, should_redemptions_skip_request_queue: false };
      try {
        let id = String(x[k + "RewardKick"] || "");
        if (id) { try { await kickApi("PATCH", "channels/rewards/" + encodeURIComponent(id), { cost, title: r.title, is_enabled: true }, false, "channel"); } catch (e) { if (/404|403/.test(e.message)) id = ""; else throw e; } }
        if (!id) { const j = await kickApi("POST", "channels/rewards", body, false, "channel"); id = String((j.data && j.data.id) || j.id || ""); }
        if (id) { keep[k + "RewardKick"] = id; done.push(r.title + " on Kick (" + cost + ")"); }
      } catch (e) { failed.push(r.title + " on Kick: " + e.message); }
    }
  }
  Object.assign(OmniPulse.settings, keep);
  await OmniPulse.app.saveSettings(keep);
  if (!done.length && !failed.length) return "Sign in to Twitch or Kick first, so the rewards can be made there.";
  return (done.length ? "Ready: " + done.join(", ") + "." : "") + (failed.length ? " Couldn't make " + failed.join("; ") : "");
}

// Every so often while you're live (or always, if it's set so): each viewer who's chatted since, given theirs
// (none with channel points as the currency)
function setPoints() {
  if (pointsTimer) clearInterval(pointsTimer);
  pointsTimer = null;
  // (Points off, or channel points in their place: only viewers where a reward's opened to these points earn them)
  const some = !yes(S().pointsOn) || channelMode();
  if (some && !altPlats.size) return;
  const every = Math.max(1, num(S().pointsEvery) || 10) * 60000;
  pointsTimer = setInterval(() => {
    const since = Date.now() - every;
    // (live: heard going live, or found live since (OmniPulse opened mid-stream, or only on Kick); and YouTube's and
    // TikTok's chats are only there with a stream)
    const here = Object.values(present).filter((p) => p.at >= since);
    const on = isLive || !!(sessionStats.twitch && sessionStats.twitch.live) || !!(sessionStats.kick && sessionStats.kick.live) || here.some((p) => p.platform === "youtube" || p.platform === "tiktok");
    if (stopped || (!on && !yes(S().pointsOffline))) return;
    const base = Math.round(num(S().pointsAmount) || 10);
    const paid = new Set();
    if (some) { for (const p of here) if (altPlats.has(p.platform) && !paid.has(p.login)) { payOut(p.login, base, seenRank[p.login] || {}); paid.add(p.login); } return; }
    for (const [who, at] of Object.entries(seen)) if (at >= since) { payOut(who, base, seenRank[who] || {}); paid.add(who); }
    // (Lurkers Too: everyone in your Twitch chat by Twitch's list, chatting or not; mods and VIPs by Twitch's lists)
    if (yes(S().pointsLurkers)) for (const u of twitchIn.list || []) if (!paid.has(u.login)) payOut(u.login, base, { mod: twitchMods.has(u.userId), vip: twitchVips.has(u.userId) });
  }, every);
}


// ---------- Kick: signed in with its OAuth (your own app's Client ID and secret, PKCE), chat read from
// Kick's own realtime socket (as kick.com's page reads it: a guest's), sent through its API ----------
const KICK_SCOPES = "user:read channel:read channel:write chat:write moderation:ban moderation:chat_message:manage channel:rewards:read channel:rewards:write events:subscribe";
// (a bot account: only what posting needs, as Mix It Up's)
const KICK_BOT_SCOPES = "user:read chat:write";
const KICK_REDIRECT_PORT = 8476;
const KICK_REDIRECT = "http://localhost:" + KICK_REDIRECT_PORT + "/kick";
let kick = null, kickRoom = 0, kickChannelId = 0, kickRefresh = null, kickN = 10, kickRetry = 2000;
const kickSent = [];

function b64url(bytes) { return b64(bytes).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, ""); }
function randomText(n) {
  const A = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~";
  let out = "";
  for (let i = 0; i < n; i++) out += A[Math.floor(Math.random() * A.length)];
  return out;
}

// (who: "bot" for a second Kick account that posts the replies; else your channel)
function signInKick(values, copy, who) {
  let said = null;
  const first = new Promise((ok) => { said = ok; });
  kickSignInFlow(values, said, copy, who).then((msg) => { if (msg) { said(msg); OmniPulse.app.say(msg); } }, (e) => { said("Couldn't sign in to Kick: " + e.message); OmniPulse.app.say("Couldn't sign in to Kick: " + e.message); });
  return first;
}

async function kickSignInFlow(values, said, copy, who) {
  const bot = who === "bot", guest = who === "guest";
  const v = Object.assign({}, S(), values || {});
  const id = String(v.kickClientId || "").trim(), secret = String(v.kickClientSecret || "").trim();
  // (OmniPulse's own app: no secret here, the relay finishes the sign-in)
  const relay = secret ? "" : String(v.kickRelay || "").trim();
  if (!id || (!secret && !relay)) return "Put your Kick app's Client ID and Client Secret in first, then sign in.";
  const verifier = randomText(64), state = randomText(24);
  const q = { client_id: id, response_type: "code", redirect_uri: KICK_REDIRECT, scope: bot ? KICK_BOT_SCOPES : KICK_SCOPES, state, code_challenge: b64url(sha256(utf8(verifier))), code_challenge_method: "S256" };
  const waiting = OmniPulse.app.awaitRedirect(KICK_REDIRECT_PORT, "/kick");
  await signInPage("https://id.kick.com/oauth/authorize?" + Object.entries(q).map(([k, x]) => k + "=" + encodeURIComponent(x)).join("&"), copy);
  const as = asWho(who);
  said(copy
    ? "Sign-in link copied. Within five minutes, paste it into a private window on this PC, sign in " + as + ", and click Allow."
    : "Kick is open in your browser. Sign in " + as + " and click Allow.");
  const back = await waiting;
  const got = {};
  String(back.query || "").split("&").forEach((kv) => { const i = kv.indexOf("="); if (i > 0) got[kv.slice(0, i)] = decodeURIComponent(kv.slice(i + 1).replace(/\+/g, " ")); });
  if (got.error) return "Kick's sign-in didn't finish: " + (got.error_description || got.error);
  if (got.state !== state || !got.code) return "Kick's sign-in didn't come back as it should: try again.";
  const t = relay
    ? await viaRelay(relay, "kick", "token", { code: got.code, code_verifier: verifier, redirect_uri: KICK_REDIRECT })
    : await form("https://id.kick.com/oauth/token", { grant_type: "authorization_code", client_id: id, client_secret: secret, redirect_uri: KICK_REDIRECT, code: got.code, code_verifier: verifier });
  if (!t.ok || !t.j.access_token) return "Kick didn't take the sign-in: " + (t.j.error_description || t.j.message || t.j.error || t.status) + (relay ? ". Try again in a moment." : ". Check your app's Client Secret, and that its Redirect URL is " + KICK_REDIRECT + ".");
  const p = bot ? "kickBot" : "kick";
  // (a guest: kept in the guests' list once Kick says who they are, not in your channel's keys)
  const keep = guest ? { kickClientId: id, kickClientSecret: secret, kickRelay: relay } : { kickClientId: id, kickClientSecret: secret, kickRelay: relay, [p + "Token"]: t.j.access_token, [p + "RefreshToken"]: t.j.refresh_token || "" };
  Object.assign(OmniPulse.settings, keep);
  if (guest) {
    const pending = { plat: "kick", slug: "", login: "", userId: "", token: t.j.access_token, refresh: t.j.refresh_token || "" };
    const r2 = await OmniPulse.fetch("https://api.kick.com/public/v1/users", { headers: { Authorization: "Bearer " + pending.token, Accept: "application/json" } });
    const u2 = r2.ok ? ((await r2.json()).data || [])[0] : null;
    if (!u2) return "Signed in, but Kick didn't say who as: try again.";
    pending.userId = String(u2.user_id); pending.login = String(u2.name || ""); pending.slug = String(u2.name || "").toLowerCase().replace(/_/g, "-");
    if (pending.login && pending.login.toLowerCase() === String(S().kickLogin || "").toLowerCase()) return "That's your own Kick channel: the guest signs in with their own Kick account (a private window keeps you signed in as you).";
    await guestKeep(pending);
    await OmniPulse.app.saveSettings(keep);
    restart();
    return "Signed in to Kick as " + (u2.name || "the guest") + " (a guest).";
  }
  const me = await kickApi("GET", "users", null, false, who);
  const u = me.data && me.data[0];
  if (!u) return "Signed in, but Kick didn't say who as: try again.";
  if (bot) {
    keep.kickBotLogin = String(u.name || "");
    if (keep.kickBotLogin && keep.kickBotLogin.toLowerCase() === String(S().kickLogin || "").toLowerCase()) return "That's your channel's own account: sign in the bot with its own Kick account (a private window keeps you signed in as you).";
  } else {
    keep.kickUserId = String(u.user_id);
    keep.kickLogin = String(u.name || "");
    if (!String(v.kickChannel || "").trim()) keep.kickChannel = String(u.name || "").toLowerCase();
  }
  await OmniPulse.app.saveSettings(keep);
  Object.assign(OmniPulse.settings, keep);
  restart();
  return "Signed in to Kick as " + (u.name || "you") + (bot ? " (the bot)." : ".");
}

// Categories by name, on Twitch and Kick (whichever's signed in), each name once: { name, art }
async function catFind(q) {
  const list = [];
  if (q && S().userId && apiToken) {
    try { ((await helix("GET", "search/categories?first=8&query=" + encodeURIComponent(q))).data || []).forEach((c) => list.push({ name: c.name, art: String(c.box_art_url || "").replace("{width}", "52").replace("{height}", "72") })); } catch (e) {}
  }
  if (q && S().kickToken) {
    try { ((await kickCategories(q)).data || []).slice(0, 8).forEach((c) => { if (!list.some((x) => x.name.toLowerCase() === String(c.name || "").toLowerCase())) list.push({ name: c.name, art: c.thumbnail || "" }); }); } catch (e) {}
  }
  return list;
}

// Kick's API, as your channel (or who: "bot", the bot account); a token that's run out, renewed once
// Kick's categories for a search: v2's by name first (v1's search is deprecated since 15/01/2026, to be
// removed), v1's while it's there when v2 finds none (v2's doesn't say it searches inside names)
async function kickCategories(q, who) {
  q = String(q || "").trim();
  if (q.length >= 3 && q.length <= 100 && !q.includes(",")) {
    try { const r = await kickApi("GET", "v2/categories?limit=25&name=" + encodeURIComponent(q), null, false, who); if ((r.data || []).length) return r; } catch (e) {}
  }
  return kickApi("GET", "categories?q=" + encodeURIComponent(q), null, false, who);
}

async function kickApi(method, path, body, again, who) {
  const kg = kickGuestOfWho(who);
  const token = who === "bot" ? S().kickBotToken : kg ? kg.token : S().kickToken;
  if (!token) throw new Error("sign in to Kick first (in the chatbot's settings)");
  // (a "v2/" path: Kick's newer endpoints, beside v1's)
  const r = await OmniPulse.fetch("https://api.kick.com/public/" + (path.startsWith("v2/") ? "" : "v1/") + path, {
    method,
    headers: { Authorization: "Bearer " + token, "Content-Type": "application/json", Accept: "application/json" },
    body: body ? JSON.stringify(body) : undefined,
  });
  if (r.status === 401 && !again && (await kickRenew(who))) return kickApi(method, path, body, true, who);
  if (!r.ok) {
    let why = "";
    try { why = (await r.json()).message || ""; } catch (e) {}
    throw new Error("Kick said " + r.status + (why ? ": " + why : "") + (r.status === 401 || r.status === 403 ? " (sign in to Kick again, in the chatbot's settings)" : ""));
  }
  if (r.status === 204) return {};
  try { return await r.json(); } catch (e) { return {}; }
}

// A sign-in (or renewal) finished by OmniPulse's relay, which keeps its app's secret (platform: kick, twitch)
async function viaRelay(relay, platform, what, body) {
  const r = await OmniPulse.fetch(relay.replace(/\/$/, "") + "/api/" + platform + "/" + what, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  let j = {};
  try { j = await r.json(); } catch (e) {}
  return { ok: r.ok, status: r.status, j };
}

async function kickRenew(who) {
  const s = S();
  const kg = kickGuestOfWho(who);
  const p = who === "bot" ? "kickBot" : "kick";
  const had = kg ? kg.refresh : s[p + "RefreshToken"];
  if (!had || !s.kickClientId || (!s.kickClientSecret && !s.kickRelay)) return false;
  const t = s.kickClientSecret
    ? await form("https://id.kick.com/oauth/token", { grant_type: "refresh_token", client_id: s.kickClientId, client_secret: s.kickClientSecret, refresh_token: had })
    : await viaRelay(s.kickRelay, "kick", "refresh", { refresh_token: had });
  if (!t.ok || !t.j.access_token) return false;
  if (kg) { kg.token = t.j.access_token; kg.refresh = t.j.refresh_token || had; await guestKeep(kg); return true; }
  const keep = { [p + "Token"]: t.j.access_token, [p + "RefreshToken"]: t.j.refresh_token || had };
  await OmniPulse.app.saveSettings(keep);
  Object.assign(OmniPulse.settings, keep);
  return true;
}

// (the Chat Dock's emote menu: Twitch's you can use (all of them with the emotes permission, else the global
// ones and your channel's), and Kick's global, emoji and channel ones; Kick's by name, to send as Kick wants)
let kickEmoteIds = new Map();
async function emotesRead() {
  const out = [];
  const tw = (e, g) => out.push({ c: e.name, u: "https://static-cdn.jtvnw.net/emoticons/v2/" + e.id + "/default/dark/2.0", f: "twitch", g });
  if (S().userId && apiToken) {
    let all = [];
    try {
      let after = "";
      for (let i = 0; i < 20; i++) {
        const r = await helix("GET", "chat/emotes/user?user_id=" + encodeURIComponent(S().userId) + (after ? "&after=" + encodeURIComponent(after) : ""));
        all = all.concat(r.data || []);
        after = (r.pagination && r.pagination.cursor) || "";
        if (!after) break;
      }
    } catch (e) { all = []; }
    if (all.length) all.forEach((e) => tw(e, e.emote_type === "globals" || e.owner_id === "0" ? "Twitch" : e.owner_id === S().userId ? "Your Channel" : "Twitch: Other Channels"));
    else {
      try { ((await helix("GET", "chat/emotes?broadcaster_id=" + encodeURIComponent(S().userId))).data || []).forEach((e) => tw(e, "Your Channel")); } catch (e) {}
      try { ((await helix("GET", "chat/emotes/global")).data || []).forEach((e) => tw(e, "Twitch")); } catch (e) {}
    }
  }
  if (yes(S().kickOn) && String(S().kickChannel || "").trim()) {
    const slug = String(S().kickChannel).trim().toLowerCase().replace(/_/g, "-");
    try {
      const r = await OmniPulse.fetch("https://kick.com/emotes/" + encodeURIComponent(slug), { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
      const ids = new Map();
      if (r.ok) for (const grp of (await r.json()) || []) {
        const g = grp.slug ? "Kick: Your Channel" : grp.name === "Emojis" ? "Kick Emoji" : "Kick";
        for (const e of grp.emotes || []) { if (!e.name || !e.id) continue; ids.set(e.name, e.id); out.push({ c: e.name, u: "https://files.kick.com/emotes/" + e.id + "/fullsize", f: "kick", g }); }
      }
      if (ids.size) kickEmoteIds = ids;
    } catch (e) {}
  }
  if (out.length) OmniPulse.app.dockEmotes(out).catch(() => {});
}

// Kick's emotes by name in what you send: as Kick wants them ([emote:id:name]), so they show as pictures
function kickEmotesIn(text) {
  if (!kickEmoteIds.size) return text;
  return String(text).split(/(\s+)/).map((w) => (kickEmoteIds.has(w) ? "[emote:" + kickEmoteIds.get(w) + ":" + w + "]" : w)).join("");
}

// A message in your Kick chat (to the one it answers): from the bot account if there is one, else you; kept
// a moment, so its echo isn't taken as chat
// A Kick message that's a reply: the id of the message it answers ("" if it isn't one). Kick sends it in the
// message's metadata, as an object or as that object written out
function kickReplyTo(d) {
  let meta = d && d.metadata;
  if (typeof meta === "string") { try { meta = JSON.parse(meta); } catch (e) { meta = null; } }
  return String((meta && meta.original_message && meta.original_message.id) || "");
}

function kickSay(to, text, guestSlug) {
  // (a command heard in a guest's Kick chat: answered there, by the bot account, else as that guest)
  const g = guestSlug ? kickGuestBySlug(guestSlug) : null;
  if (g) {
    const who = S().kickBotToken ? "bot" : "kickguest:" + g.slug;
    if (!g.userId || !(who === "bot" ? S().kickBotToken : g.token)) return;
    String(text).split("\n").filter(Boolean).forEach((line) => {
      const body = { content: kickEmotesIn(line).slice(0, 500), type: "user", broadcaster_user_id: Number(g.userId) };
      if (to) body.reply_to_message_id = to;
      kickApi("POST", "chat", body, false, who).catch((e) => OmniPulse.log("kick chat (guest): " + e.message));
    });
    return;
  }
  const who = S().kickBotToken ? "bot" : "channel";
  if (!kick || !(who === "bot" ? S().kickBotToken : S().kickToken)) return;
  const channel = Number(S().kickUserId || 0);
  String(text).split("\n").filter(Boolean).forEach((line) => {
    const content = kickEmotesIn(line).slice(0, 500);
    kickSent.push({ content, at: Date.now() });
    while (kickSent.length > 30) kickSent.shift();
    const body = { content, type: "user", broadcaster_user_id: channel };
    if (to) body.reply_to_message_id = to;
    kickApi("POST", "chat", body, false, who).catch((e) => OmniPulse.log("kick chat: " + e.message));
  });
}

async function kickPost(path, body) {
  const r = await OmniPulse.fetch("https://web.kick.com/api/v1/realtime/" + path, { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body) });
  if (!r.ok) throw new Error("Kick's chat said " + r.status);
  return (await r.json()).data || {};
}

// (Co-Stream: a guest's Kick chat and events, read from their public channel the same way)
async function kickGuestConnect(slug) {
  slug = String(slug || "").toLowerCase();
  if (!slug) return;
  const g = kickGuestBySlug(slug);
  const r = await OmniPulse.fetch("https://kick.com/api/v2/channels/" + encodeURIComponent(slug), { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
  if (!r.ok) throw new Error("Kick didn't answer for " + slug + " (" + r.status + ")");
  const ch = await r.json();
  const room = ch.chatroom && ch.chatroom.id, channelId = ch.id;
  if (!room) throw new Error("Kick has no channel called " + slug);
  kickGuestBadges[slug] = kickBadgeSet(ch);
  if (g && !g.userId && ch.user_id) { g.userId = String(ch.user_id); await guestKeep(g); }
  const client = randomText(8) + "-" + randomText(4) + "-4" + randomText(3) + "-a" + randomText(3) + "-" + randomText(12);
  const conn = await kickPost("connection", { client: { id: client, type: "web" }, capabilities: { accepted_providers: [{ provider: "centrifugo" }] } });
  const url = conn.connections && conn.connections[0] && conn.connections[0].credentials && conn.connections[0].credentials.url;
  if (!url) throw new Error("Kick's chat didn't say where to connect");
  const token = (await kickPost("auth/connection", { client_id: client })).token;
  const s = OmniPulse.socket(url);
  const me = { s, refresh: null };
  kickGuestConns.set(slug, me);
  kickPast(channelId, slug, slug);
  s.onopen = () => {
    s.send(JSON.stringify({ connect: { token, name: "js" }, id: 1 }));
    s.send(JSON.stringify({ subscribe: { channel: "chatrooms." + room + ".v2" }, id: 2 }));
    s.send(JSON.stringify({ subscribe: { channel: "channel." + channelId }, id: 3 }));
  };
  s.onmessage = (data) => String(data).split("\n").filter(Boolean).forEach((line) => {
    if (line === "{}") { s.send("{}"); return; }
    let m;
    try { m = JSON.parse(line); } catch (e) { return; }
    if (m.id === 1 && m.connect) s.up = true;
    if (m.id === 1 && m.connect && m.connect.ttl) {
      if (me.refresh) clearInterval(me.refresh);
      me.refresh = setInterval(() => {
        kickPost("auth/connection", { client_id: client }).then((t) => { if (kickGuestConns.get(slug) === me) s.send(JSON.stringify({ refresh: { token: t.token }, id: ++kickN })); }).catch((e) => OmniPulse.log("kick token (guest): " + e.message));
      }, Math.max(60, m.connect.ttl * 0.75) * 1000);
    }
    const pub = m.push && m.push.pub && m.push.pub.data;
    if (!pub) return;
    let d = pub.data;
    if (typeof d === "string") { try { d = JSON.parse(d); } catch (e) { d = {}; } }
    onKick(String(pub.event || ""), d || {}, slug);
  });
  s.onclose = (why) => {
    if (kickGuestConns.get(slug) !== me) return;
    kickGuestConns.delete(slug);
    if (me.refresh) { clearInterval(me.refresh); me.refresh = null; }
    if (!stopped && kickGuestBySlug(slug)) { OmniPulse.log("kick (guest " + slug + ") closed: " + why); setTimeout(() => { if (!kickGuestConns.has(slug) && !stopped) kickGuestConnect(slug).catch((e) => OmniPulse.log("kick (guest): " + e.message)); }, kickRetry); }
  };
}

// Kick's chat and its channel's events: a guest's connection (Centrifugo), kept going
async function kickConnect() {
  if (!yes(S().kickOn) || !String(S().kickChannel || "").trim()) return;
  const slug = String(S().kickChannel).trim().toLowerCase().replace(/_/g, "-");
  // (its front door turns away a request that doesn't say what it is)
  const r = await OmniPulse.fetch("https://kick.com/api/v2/channels/" + encodeURIComponent(slug), { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
  if (!r.ok) throw new Error("Kick didn't answer for " + slug + " (" + r.status + ")");
  const ch = await r.json();
  kickRoom = ch.chatroom && ch.chatroom.id;
  kickSubBadges = kickBadgeSet(ch);
  kickChannelId = ch.id;
  if (!kickRoom) throw new Error("Kick has no channel called " + slug);
  if (!S().kickUserId && ch.user_id) OmniPulse.settings.kickUserId = String(ch.user_id);
  const client = randomText(8) + "-" + randomText(4) + "-4" + randomText(3) + "-a" + randomText(3) + "-" + randomText(12);
  const conn = await kickPost("connection", { client: { id: client, type: "web" }, capabilities: { accepted_providers: [{ provider: "centrifugo" }] } });
  const url = conn.connections && conn.connections[0] && conn.connections[0].credentials && conn.connections[0].credentials.url;
  if (!url) throw new Error("Kick's chat didn't say where to connect");
  const token = (await kickPost("auth/connection", { client_id: client })).token;
  const s = OmniPulse.socket(url);
  kick = s;
  kickPast(kickChannelId, slug);
  s.onopen = () => {
    s.send(JSON.stringify({ connect: { token, name: "js" }, id: 1 }));
    s.send(JSON.stringify({ subscribe: { channel: "chatrooms." + kickRoom + ".v2" }, id: 2 }));
    s.send(JSON.stringify({ subscribe: { channel: "channel." + kickChannelId }, id: 3 }));
    kickRetry = 2000;
  };
  s.onmessage = (data) => String(data).split("\n").filter(Boolean).forEach((line) => {
    if (line === "{}") { s.send("{}"); return; }
    let m;
    try { m = JSON.parse(line); } catch (e) { return; }
    // (its guest token, renewed before it runs out)
    if (m.id === 1 && m.connect) s.up = true;
    if (m.id === 1 && m.connect && m.connect.ttl) {
      if (kickRefresh) clearInterval(kickRefresh);
      kickRefresh = setInterval(() => {
        kickPost("auth/connection", { client_id: client }).then((t) => { if (kick === s) s.send(JSON.stringify({ refresh: { token: t.token }, id: ++kickN })); }).catch((e) => OmniPulse.log("kick token: " + e.message));
      }, Math.max(60, m.connect.ttl * 0.75) * 1000);
    }
    const pub = m.push && m.push.pub && m.push.pub.data;
    if (!pub) return;
    let d = pub.data;
    if (typeof d === "string") { try { d = JSON.parse(d); } catch (e) { d = {}; } }
    onKick(String(pub.event || ""), d || {});
  });
  s.onclose = (why) => {
    if (kick !== s) return;
    kick = null;
    if (kickRefresh) { clearInterval(kickRefresh); kickRefresh = null; }
    if (!stopped && yes(S().kickOn)) { OmniPulse.log("kick closed: " + why); setTimeout(() => { if (!kick && !stopped) kickConnect().catch((e) => OmniPulse.log("kick: " + e.message)); }, kickRetry); kickRetry = Math.min(kickRetry * 2, 60000); }
  };
}

const KICK_SEEN = {};
// (your Kick rewards' prices, by id and by title: for what each redemption cost, which Kick's live feed may not say)
const kickRewardCosts = {};
let kickCostsAt = 0;
function kickCostsFetch() {
  if (!S().kickToken || Date.now() - kickCostsAt < 60000) return;
  kickCostsAt = Date.now();
  kickApi("GET", "channels/rewards", null, false, "channel").then((j) => (j.data || []).forEach((r) => { kickRewardCosts[String(r.id)] = num(r.cost); kickRewardCosts["t:" + r.title] = num(r.cost); })).catch(() => {});
}
// A Kick follow, from the live feed or Kick's webhook (whichever comes first): alerted and its actions started once
const kickFollows = new Map();
function kickFollowed(user) {
  const k = String(user).toLowerCase(), now = Date.now();
  if (now - (kickFollows.get(k) || 0) < 10 * 60000) return;
  kickFollows.set(k, now);
  if (kickFollows.size > 500) for (const [n, t] of kickFollows) if (now - t > 10 * 60000) kickFollows.delete(n);
  if (S().alerts !== false) sendAlert({ platform: "kick", type: "follow", user });
  const c = Object.assign({ platform: "kick", rawInput: "", message: "", amount: "", user }, words(""));
  fire("follow", c);
}

// Kick's own webhooks (OmniPulse's Kick app's, on the relay): follows with who followed, which the live feed often
// leaves out. The channel's hook on the relay (given once its sign-in shows it's that channel), and Kick asked to
// send its follows there (once per sign-in)
const kickHookIds = new Set();
async function kickHook() {
  const relay = String(S().kickRelay || "").trim().replace(/\/$/, "");
  if (!yes(S().kickOn) || !S().kickToken || !relay || String(S().kickClientSecret || "").trim()) return;
  if (!S().kickHookUrl) {
    const r = await OmniPulse.fetch(relay + "/api/hook/kick/key", { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify({ token: S().kickToken }) });
    let j = {};
    try { j = await r.json(); } catch (e) {}
    if (!r.ok || !j.url) throw new Error("the relay didn't give a hook: " + (j.error || r.status));
    S().kickHookUrl = j.url;
    await OmniPulse.app.saveSettings({ kickHookUrl: j.url });
  }
  if (S().kickHookFor !== S().kickToken.slice(-12)) {
    try {
      const have = await kickApi("GET", "events/subscriptions", null, false, "channel");
      if (!(have.data || []).some((x) => (x.event || x.name) === "channel.followed")) {
        await kickApi("POST", "events/subscriptions", { events: [{ name: "channel.followed", version: 1 }], method: "webhook" }, false, "channel");
      }
      S().kickHookFor = S().kickToken.slice(-12);
      await OmniPulse.app.saveSettings({ kickHookFor: S().kickHookFor });
    } catch (e) {
      OmniPulse.log("kick follows: " + e.message);
      if (/40[13]/.test(e.message)) OmniPulse.app.say("Kick follows need one more permission. Sign your channel in to Kick again (Settings > Streaming > Suite > Kick), then they'll come through with names.").catch(() => {});
      return;
    }
  }
  hookSocket("kick", S().kickHookUrl, "", (data) => {
    let h;
    try { h = JSON.parse(data); } catch (e) { return; }
    // (Kick may send one more than once: each taken once)
    if (h.id) { if (kickHookIds.has(h.id)) return; kickHookIds.add(h.id); if (kickHookIds.size > 300) kickHookIds.clear(); }
    let e = {};
    try { e = JSON.parse(h.body || "{}"); } catch (x) { return; }
    if (h.type === "channel.followed") {
      const f = e.follower || {};
      if (f.username) kickFollowed(f.username);
    }
  });
}
// (who's spoken this stream: their first words; begun again as you go live)
const spoken = new Set();
// (a Kick message as the Chat Dock has it)
function kickLine(d, guest) {
  const sender = d.sender || {}, content = String(d.content || ""), gch = guest ? String(guest).toLowerCase() : "";
  const slug = String(sender.slug || sender.username || "").toLowerCase();
  const own = [S().kickLogin, S().kickBotLogin].some((x) => x && String(x).toLowerCase() === String(sender.username || "").toLowerCase());
  const kinds = ((sender.identity && sender.identity.badges) || []).map((b) => String(b.type || "").toLowerCase());
  // (a subscriber's badge as the channel's own picture, for how long they've subscribed)
  const sub = ((sender.identity && sender.identity.badges) || []).find((b) => String(b.type || "").toLowerCase() === "subscriber");
  const subImg = sub ? (guest ? kickGuestBadges[String(guest).toLowerCase()] || [] : kickSubBadges).filter((b) => b.months <= Math.max(1, num(sub.count))).sort((a, b) => b.months - a.months)[0] : null;
  const badgeImgs = subImg ? [{ url: subImg.url, title: "Subscriber (" + Math.max(1, num(sub.count)) + " months)" }] : [];
  // (each badge as Kick names it, new ones too (Pioneer...): Kick sends no pictures for them)
  const badgeList = ((sender.identity && sender.identity.badges) || []).map((b) => ({ type: String(b.type || "").toLowerCase(), text: String(b.text || b.type || ""), count: num(b.count) }));
  return { platform: "kick", id: String(d.id || ""), user: sender.username || slug, login: slug, userId: String(sender.id || ""), color: (sender.identity && sender.identity.color) || "", badges: kinds, badgeImgs, badgeList, text: content, self: own, channel: gch || String(S().kickChannel || "").toLowerCase(), shared: !!guest, sharedFrom: gch, replyTo: kickReplyTo(d) };
}
// What Kick sends: its chat as ours (a Twitch line's shape, its platform Kick), its events as ours
// (Kick sends going live and offline on both its chat channel and the channel itself: said once per change)
let kickLiveSaid = "";
function onKick(event, d, guest) {
  const ev = event.replace(/^App\\Events\\/, "");
  // (Co-Stream: a guest's channel's (guest: its slug), marked with its name)
  const gch = guest ? String(guest).toLowerCase() : "";
  if (ev === "MessageDeletedEvent") { dockGone("kick", String((d.message && d.message.id) || d.id || ""), ""); return; }
  if (ev === "UserBannedEvent") { const u = d.user || {}; dockGone("kick", "", String(u.slug || u.username || "")); if (!guest) petModded(d.permanent === false || d.expires_at || num(d.duration) > 0 ? "timeout" : "ban"); return; }
  if (ev === "ChatroomClearEvent") { dockGone("kick", "", ""); return; }
  if (ev === "ChatMessageEvent") {
    const sender = d.sender || {};
    const content = String(d.content || "");
    {
      OmniPulse.app.dockChat(kickLine(d, guest)).catch(() => {});
    }
    // (the bot account's messages never start anything; our own message coming back: not chat)
    if (S().kickBotLogin && String(sender.username || "").toLowerCase() === String(S().kickBotLogin).toLowerCase()) return;
    if (S().kickLogin && String(sender.username || "").toLowerCase() === String(S().kickLogin).toLowerCase()) {
      const k = kickSent.findIndex((x) => x.content === content && Date.now() - x.at < 30000);
      if (k >= 0) { kickSent.splice(k, 1); return; }
    }
    const types = ((sender.identity && sender.identity.badges) || []).map((b) => String(b.type || "").toLowerCase());
    const badges = types.map((t) => (t === "moderator" ? "moderator" : t === "founder" || t === "og" ? "founder" : t) + "/1").join(",");
    const emotes = (content.match(/\[emote:\d+:[^\]]*\]/g) || []).length;
    onChat({
      command: "PRIVMSG", platform: "kick", kickGuest: gch, nick: String(sender.slug || sender.username || "").toLowerCase(), text: content.replace(/\[emote:\d+:([^\]]*)\]/g, "$1"),
      tags: { "display-name": sender.username || "", badges, mod: types.includes("moderator") ? "1" : "0", subscriber: types.includes("subscriber") ? "1" : "0", id: String(d.id || ""), "user-id": String(sender.id || ""), emotes: emotes ? "kick:" + new Array(emotes).fill("0-0").join(",") : "" },
    });
    return;
  }
  const alert = (a) => { if (S().alerts !== false) sendAlert(Object.assign({ platform: "kick", channel: gch }, a)); };
  const go = (ours, ctx) => { if (guest && (ours === "online" || ours === "offline")) return; if (ours === "online" || ours === "offline") { if (kickLiveSaid === ours) return; kickLiveSaid = ours; if (ours === "offline") discordOver("kick"); } const c = Object.assign({ platform: "kick", channel: gch, rawInput: "", message: "", amount: "" }, ctx); Object.assign(c, words(c.rawInput)); fire(ours, c); };
  switch (ev) {
    case "SubscriptionEvent": {
      const months = num(d.months);
      const user = d.username || "";
      alert({ type: "sub", user, amount: months > 1 ? months + " months" : "" });
      go(months > 1 ? "resub" : "sub", { user, amount: String(months || 1) });
      return;
    }
    case "GiftedSubscriptionsEvent": {
      const n = (d.gifted_usernames || []).length || 1;
      const user = d.gifter_username || "Anonymous";
      alert({ type: "gift", user, amount: String(n) });
      go("gift", { user, amount: String(n) });
      return;
    }
    case "StreamHostEvent": {
      const user = d.host_username || "";
      alert({ type: "raid", user, amount: String(d.number_viewers || 0) });
      go("raid", { user, amount: String(d.number_viewers || 0), message: d.optional_message || "" });
      return;
    }
    case "FollowersUpdated": {
      // (Kick's live feed often doesn't say who: those come from Kick's webhook instead, kickHook)
      const user = d.username || "";
      if (d.followed === false || !user) return;
      kickFollowed(user);
      return;
    }
    case "RewardRedeemedEvent": {
      const user = d.username || (d.redeemer && d.redeemer.username) || "";
      const input = String(d.user_input || "");
      const rid = String(d.reward_id || (d.reward && d.reward.id) || ""), title = d.reward_title || (d.reward && d.reward.title) || "";
      // (what it cost: Kick's live feed may not say, so from your rewards' list)
      const cost = num(d.cost || (d.reward && d.reward.cost)) || num((kickRewardCosts[rid] || kickRewardCosts["t:" + title]) || 0);
      if (!cost) kickCostsFetch();
      if (paidOf("kick", rid, title)) { paidReward("kick", rid || "", title, String(d.redemption_id || ""), user, String(d.user_id || (d.redeemer && d.redeemer.user_id) || ""), input, cost).catch((x) => OmniPulse.log("paid reward: " + x.message)); return; }
      addSpent(user, cost);
      go("reward", { user, reward: d.reward_title || (d.reward && d.reward.title) || "", rewardId: String(d.reward_id || (d.reward && d.reward.id) || ""), rawInput: input, message: input });
      return;
    }
    case "StreamerIsLive": spoken.clear(); go("online", {}); return;
    case "StopStreamBroadcast": go("offline", {}); return;
  }
  // (one Kick sends that OmniPulse hasn't a use for yet: noted once, to add later)
  if (!KICK_SEEN[ev]) { KICK_SEEN[ev] = true; OmniPulse.log("kick event not used yet: " + ev + " " + JSON.stringify(d).slice(0, 300)); }
}

// A Twitch channel's id, by its name
async function twitchUserId(name) {
  const login = String(name || "").replace("@", "").trim().toLowerCase();
  if (!login) throw new Error("no channel named");
  const u = ((await helix("GET", "users?login=" + encodeURIComponent(login))).data || [])[0];
  if (!u) throw new Error("there's no Twitch account called " + login);
  return u.id;
}

// Twitch's API, as your channel (its moderation, its shoutouts)
async function helix(method, path, body, again, token, who) {
  if (token) {
    const r = await OmniPulse.fetch("https://api.twitch.tv/helix/" + path, { method, headers: { "Client-Id": S().twitchClientId, Authorization: "Bearer " + token, "Content-Type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
    if (r.status === 401 && !again && who && (await renew(who))) return helix(method, path, body, true, (guestOfWho(who) || {}).token || token, who);
    if (!r.ok) throw new Error("Twitch said " + r.status + (r.status === 401 || r.status === 403 ? ": the guest needs to sign in again (in Co-Stream), for the permission" : ""));
    if (r.status === 204) return {};
    try { return await r.json(); } catch (e) { return {}; }
  }
  const r = await OmniPulse.fetch("https://api.twitch.tv/helix/" + path, {
    method,
    headers: { "Client-Id": S().twitchClientId, Authorization: "Bearer " + apiToken, "Content-Type": "application/json" },
    body: body ? JSON.stringify(body) : undefined,
  });
  // (Twitch's sign-ins run out after about four hours: renewed with its refresh token, then tried once more,
  // so a long stream doesn't lose its permissions part way)
  if (r.status === 401 && !again && (await renew("channel"))) { apiToken = S().token; return helix(method, path, body, true); }
  if (!r.ok) throw new Error("Twitch said " + r.status + (r.status === 401 || r.status === 403 ? ": sign in to your channel again (in its settings), for the permission" : ""));
  if (r.status === 204) return {};
  try { return await r.json(); } catch (e) { return {}; }
}

// ---------- events: EventSub over WebSocket, to alerts ----------
const SUBS = (me) => [
  ["channel.follow", "2", { broadcaster_user_id: me, moderator_user_id: me }],
  ["channel.subscribe", "1", { broadcaster_user_id: me }],
  ["channel.subscription.message", "1", { broadcaster_user_id: me }],
  ["channel.subscription.gift", "1", { broadcaster_user_id: me }],
  ["channel.cheer", "1", { broadcaster_user_id: me }],
  ["channel.raid", "1", { to_broadcaster_user_id: me }],
  ["channel.hype_train.begin", "2", { broadcaster_user_id: me }],
  ["channel.poll.begin", "1", { broadcaster_user_id: me }],
  ["channel.channel_points_custom_reward_redemption.add", "1", { broadcaster_user_id: me }],
  ["stream.online", "1", { broadcaster_user_id: me }],
  ["stream.offline", "1", { broadcaster_user_id: me }],
  ["channel.ad_break.begin", "1", { broadcaster_user_id: me }],
  ["channel.prediction.begin", "1", { broadcaster_user_id: me }],
  ["channel.prediction.end", "1", { broadcaster_user_id: me }],
  ["channel.poll.end", "1", { broadcaster_user_id: me }],
  ["channel.hype_train.end", "2", { broadcaster_user_id: me }],
  ["channel.hype_train.progress", "2", { broadcaster_user_id: me }],
  ["channel.charity_campaign.donate", "1", { broadcaster_user_id: me }],
  ["channel.shoutout.receive", "1", { broadcaster_user_id: me, moderator_user_id: me }],
  ["channel.vip.add", "1", { broadcaster_user_id: me }],
  ["channel.moderator.add", "1", { broadcaster_user_id: me }],
  ["channel.shared_chat.begin", "1", { broadcaster_user_id: me }],
  ["channel.shared_chat.end", "1", { broadcaster_user_id: me }],
  ["channel.ban", "1", { broadcaster_user_id: me }],
];

// An event, as an alert (the alerts' types, as the bots send them)
function asAlert(type, e) {
  const user = e.user_name || e.from_broadcaster_user_name || "";
  switch (type) {
    case "channel.follow": return { type: "follow", user };
    case "channel.subscribe": return e.is_gift ? null : { type: "sub", user, amount: tierName(e.tier) };
    case "channel.subscription.message": return { type: "sub", user, amount: (e.cumulative_months || 1) + " months", message: (e.message && e.message.text) || "" };
    case "channel.subscription.gift": return { type: "gift", user: e.is_anonymous ? "Anonymous" : user, amount: String(e.total || 1) };
    case "channel.cheer": return { type: "bits", user: e.is_anonymous ? "Anonymous" : user, amount: String(e.bits || 0), message: e.message || "" };
    case "channel.raid": return { type: "raid", user, amount: String(e.viewers || 0) };
    case "channel.hype_train.begin": return { type: "hypetrain", user: "", amount: "Level " + (e.level || 1) };
    case "channel.poll.begin": return { type: "poll", user: "", message: e.title || "" };
  }
  return null;
}

function tierName(t) { return t === "3000" ? "Tier 3" : t === "2000" ? "Tier 2" : "Tier 1"; }

// Twitch's subscriptions for this app left from before (a socket closed without them: the app quit, or lost
// its connection): taken away, as they count against how many it may have and new ones are refused (429)
async function staleSubsGone(token) {
  const head = { "Client-Id": S().twitchClientId, Authorization: "Bearer " + token };
  for (const status of ["websocket_disconnected", "websocket_failed_ping_pong", "websocket_received_inbound_traffic", "websocket_connection_unused", "websocket_internal_error", "websocket_network_timeout", "websocket_network_error"]) {
    try {
      let cursor = "", left = 10;
      do {
        const r = await OmniPulse.fetch("https://api.twitch.tv/helix/eventsub/subscriptions?status=" + status + (cursor ? "&after=" + cursor : ""), { headers: head });
        if (!r.ok) break;
        const j = await r.json();
        for (const s of j.data || []) await OmniPulse.fetch("https://api.twitch.tv/helix/eventsub/subscriptions?id=" + encodeURIComponent(s.id), { method: "DELETE", headers: head });
        cursor = (j.pagination && j.pagination.cursor) || "";
      } while (cursor && --left > 0);
    } catch (e) {}
  }
}

function connectEvents(token, url, who) {
  const s = OmniPulse.socket(url || "wss://eventsub.wss.twitch.tv/ws");
  // (whose: yours, or a guest's (Co-Stream, who: "guest:<login>"), each feed its own connection)
  const guest = String(who || "").startsWith("guest:");
  const glogin = guest ? who.slice(6).toLowerCase() : "";
  const mine = () => (guest ? (guestConns.get(glogin) || {}).events : events);
  const setMine = (x) => { if (guest) { const c = guestConns.get(glogin) || {}; c.events = x; guestConns.set(glogin, c); } else events = x; };
  s.onmessage = async (data) => {
    let m;
    try { m = JSON.parse(data); } catch (e) { return; }
    const kind = m.metadata && m.metadata.message_type;
    if (kind === "session_welcome" && !url) {
      // (the sign-in as it is now: renewed if it's run out since the chatbot started, as on a long stream)
      token = (await fresh(guest ? who : "channel")) || token;
      if (!guest) apiToken = token;
      // (subscribed to at once, all together: Twitch closes a connection with none within 10 seconds, so the
      // old ones are cleared after, not before, and any refused for being too many (429) tried again then)
      const session = m.payload.session.id;
      const follow = async ([type, version, condition]) => {
        const r = await OmniPulse.fetch("https://api.twitch.tv/helix/eventsub/subscriptions", {
          method: "POST",
          headers: { "Client-Id": S().twitchClientId, Authorization: "Bearer " + token, "Content-Type": "application/json" },
          body: JSON.stringify({ type, version, condition, transport: { method: "websocket", session_id: session } }),
        });
        if (r.ok || r.status === 409) return null;
        let why = "";
        try { why = ((await r.json()) || {}).message || ""; } catch (e) {}
        return { sub: [type, version, condition], status: r.status, why };
      };
      const failed = (await Promise.all(SUBS(guest ? String((guestOfWho(who) || {}).userId || "") : S().userId).map((x) => follow(x).catch((e) => ({ sub: x, status: 0, why: e.message }))))).filter(Boolean);
      await staleSubsGone(token);
      const again = failed.filter((f) => f.status === 429).map((f) => f.sub);
      const still = failed.filter((f) => f.status !== 429).concat((await Promise.all(again.map((x) => follow(x).catch((e) => ({ sub: x, status: 0, why: e.message }))))).filter(Boolean));
      for (const f of still) OmniPulse.log("couldn't follow " + f.sub[0] + ": " + f.status + (f.why ? " (" + f.why + ")" : ""));
    } else if (kind === "session_reconnect") {
      // (Twitch moving it: the new one's opened first, then this one let go)
      const old = s;
      setMine(connectEvents(token, m.payload.session.reconnect_url, who));
      old.onclose = null;
      old.close();
    } else if (kind === "notification") {
      const type = m.payload.subscription.type, e = m.payload.event || {};
      // (the guest's: marked with their channel; their going live or offline is theirs, not yours)
      if (guest) { e.__channel = glogin; if (type === "stream.online" || type === "stream.offline") return; }
      if (S().alerts !== false) {
        const a = asAlert(type, e);
        if (a) { if (guest) a.channel = e.__channel; sendAlert(a); }
      }
      onEvent(type, e);
    }
  };
  s.onclose = (why) => { if (!stopped && mine() === s) { OmniPulse.log((guest ? "guest " : "") + "events closed: " + why); setTimeout(() => { setMine(connectEvents(token, undefined, who)); }, retry); } };
  return s;
}

// (some of the sign-ins forgotten, the rest kept; the chatbot started again without them)
async function signOutOf(none, said) {
  await OmniPulse.app.saveSettings(none);
  Object.assign(OmniPulse.settings, none);
  restart();
  return said;
}

// ---------- running ----------
async function start() {
  stopAll();
  stopped = false;
  loadActions();
  // (the Suite's widgets: what's kept, sent to the app as it starts)
  suite = null;
  suitePush();
  setPoints();
  // (the Viewer List dock: read now, then every minute)
  if (viewersTimer) clearInterval(viewersTimer);
  viewersTimer = setInterval(() => { viewersRefresh().catch(() => {}); statsRefresh().catch(() => {}); }, 60000);
  if (adTimer) clearInterval(adTimer);
  adTimer = setInterval(() => { adLook().catch((e) => OmniPulse.log("ad schedule: " + e.message)); }, 30000);
  setTimeout(() => { viewersRefresh().catch(() => {}); statsRefresh().catch(() => {}); }, 5000);
  obsConnect();
  meldConnect();
  slobsConnect();
  vtsConnect();
  wlConnect();
  ytLook();
  ttStart();
  tipConnect();
  kickConnect().catch((e) => { OmniPulse.log("kick: " + e.message); OmniPulse.app.say("Kick's chat didn't connect: " + e.message).catch(() => {}); });
  for (const g of kickGuests()) kickGuestConnect(g.slug).catch((e) => OmniPulse.log("kick (guest " + g.slug + "): " + e.message));
  // (Kick's emotes now; Twitch's join them once it's signed in, below)
  emotesRead();
  if (!S().token || !S().login) { await twitchGuestsConnect(); retry = 1000; return; }
  const token = await fresh("channel");
  if (!token) { OmniPulse.app.say("Your Twitch sign-in has run out: sign in again in its settings."); await twitchGuestsConnect(); return; }
  apiToken = token;
  const badges = twitchBadgesRead();
  emotesRead();
  // (your name as Twitch shows it, capitals and all: the sign-in keeps only the lower-case login)
  if (S().userId) helix("GET", "users?id=" + encodeURIComponent(S().userId)).then((r) => { myName = ((r.data || [])[0] || {}).display_name || ""; nameKeep("loginName", myName); }).catch(() => {});
  // (and the bot's, the same way)
  if (S().botLogin) helix("GET", "users?login=" + encodeURIComponent(S().botLogin)).then((r) => nameKeep("botName", ((r.data || [])[0] || {}).display_name || "")).catch(() => {});
  chat = connectChat(token, S().login, onChat);
  // (once its badges are known, a few seconds at most)
  Promise.race([badges, new Promise((d) => setTimeout(d, 5000))]).then(() => twitchPast(S().login));
  if (S().botToken && S().botLogin) {
    const bot = await fresh("bot");
    if (bot) botChat = connectChat(bot, S().botLogin, () => {});
  }
  events = connectEvents(token);
  await twitchGuestsConnect();
  retry = 1000;
}
// (Co-Stream: each guest's chat read as their account, and their channel's events; one added by name: only their
// chat, read without signing in. Whether or not you're signed in to Twitch yourself)
async function twitchGuestsConnect() {
  for (const g of twitchGuests()) {
    const glogin = String(g.login).toLowerCase();
    if (guestConns.has(glogin)) continue;
    twitchPast(glogin);
    if (!g.token) {
      guestConns.set(glogin, { chat: connectChat("", "justinfan" + (10000 + Math.floor(Math.random() * 80000)), (m) => onChat(Object.assign(m, { channel: glogin })), glogin), events: null });
      continue;
    }
    const tok = await fresh("guest:" + g.login);
    if (!tok) { OmniPulse.app.say(g.login + "'s Twitch sign-in has run out: sign them in again in Co-Stream.").catch(() => {}); continue; }
    const c = { chat: connectChat(tok, g.login, (m) => onChat(Object.assign(m, { channel: glogin })), g.login), events: null };
    guestConns.set(glogin, c);
    c.events = connectEvents(tok, undefined, "guest:" + g.login);
  }
}

// ---------- the Suite's widgets: goals, a timer, the latest follow and sub, a raid's shoutout ----------
// Each event heard is counted here, kept (suiteState), and sent to the app for its pages (/goals, /timer,
// /latest-follow, /latest-sub, /raid). What each shows and how is in the Suite's settings.
let suite = null, suiteSaveT = null, suitePushT = null;
const today = () => new Date().toISOString().slice(0, 10);
// (the points games' pictures: the last few, each numbered, for the page to play in turn)
let fxList = [], fxN = 0;
function fxShow(e) {
  fxList.push(Object.assign(e, { n: ++fxN, at: Date.now() }));
  while (fxList.length > 6) fxList.shift();
  suitePush();
}
function suiteNow() {
  if (!suite) {
    const k = S().suiteState || {};
    suite = {
      goals: Object.assign({ follow: 0, sub: 0, bits: 0, donation: 0, common: 0, day: today() }, k.goals || {}),
      latest: Object.assign({ follow: null, sub: null }, k.latest || {}),
      timer: Object.assign({ running: false, leftMs: num(S().timerStart || 60) * 60000, endsAt: 0, startedAt: 0, elapsedMs: 0, addedMs: 0 }, k.timer || {}),
      raid: null,
      lastRaid: k.lastRaid || null,
    };
  }
  // (goals start again each day, week or month, if that's how they're set: the day kept is the period's first)
  const per = String(S().goalReset || "stream"), start = periodStart(per);
  if (start && suite.goals.day !== start) Object.assign(suite.goals, { follow: 0, sub: 0, bits: 0, donation: 0, common: 0, day: start });
  return suite;
}
function periodStart(per) {
  const d = new Date();
  if (per === "daily") return today();
  if (per === "weekly") { d.setDate(d.getDate() - ((d.getDay() + 6) % 7)); return d.toISOString().slice(0, 10); }
  if (per === "monthly") return today().slice(0, 7) + "-01";
  return "";
}
// (the Common Goal: everything counted toward one, at the points each is worth)
function commonAdd(ev, ctx) {
  const x = S(), g = suiteNow().goals;
  const pts = (k, d) => { const v = x[k]; return v === undefined || v === "" ? d : num(v); };
  let add = 0;
  if (ev === "follow") add = pts("goalPtsFollow", 1);
  if (ev === "sub" || ev === "resub") add = pts("goalPtsSub", 5);
  if (ev === "gift") add = pts("goalPtsSub", 5) * Math.max(1, num(ctx.amount));
  if (ev === "bits") add = num(ctx.amount) / 100 * pts("goalPtsBits", 1);
  if (ev === "donation") add = money(ctx.amount) * pts("goalPtsDono", 1);
  if (ev === "raid") add = num(ctx.amount) * pts("goalPtsRaid", 0);
  g.common = Math.round((num(g.common) + add) * 100) / 100;
}
function suiteKeep() {
  clearTimeout(suiteSaveT);
  suiteSaveT = setTimeout(() => { const k = { goals: suite.goals, latest: suite.latest, timer: suite.timer, lastRaid: suite.lastRaid }; OmniPulse.settings.suiteState = k; OmniPulse.app.saveSettings({ suiteState: k }).catch(() => {}); }, 4000);
}
// (to the app, for the pages: what's counted, and how each is set)
// (the widgets switched off, by id: goals, timer, latest-follow, latest-sub, raid, hype, voteskip, wheel,
// leaderboard, emotes, tune, sponsors, cam, hud, multichat, dockchat, dockfeed, dockmod)
// (the hype meter or train: on (its tile's switch, on the Widgets page), and counting)
function hypeLive() { return funOn("hypeOn") && !widgetsOff().includes("hype"); }
function widgetsOff() { return String(S().widgetsOff || "").split("|").map((s) => s.trim()).filter(Boolean); }

// (each widget's animation and speed, set on its own page: by the page's id, from its settings' <key>Anim and <key>Speed)
const MOTION_KEYS = { goals: "goals", timer: "timer", "latest-follow": "latest", "latest-sub": "latest", raid: "raid", hype: "hype", voteskip: "voteskip", wheel: "wheel", leaderboard: "leaderboard", tune: "tune" };
function widgetMotion() {
  const x = S(), out = {};
  for (const [id, k] of Object.entries(MOTION_KEYS)) out[id] = { anim: String(x[k + "Anim"] || ""), speed: String(x[k + "Speed"] || "normal") };
  return out;
}

function suitePush() {
  clearTimeout(suitePushT);
  suitePushT = setTimeout(() => {
    const st = suiteNow(), x = S();
    const goal = (k, label, dflt) => ({ on: yes(x["goal" + k + "On"] === undefined ? true : x["goal" + k + "On"]), label: String(x["goal" + k + "Label"] || label), target: Math.max(1, num(x["goal" + k + "Target"]) || dflt) });
    OmniPulse.app.suiteWidget({
      goals: { counts: st.goals, follow: goal("Follow", "Follower goal", 10), sub: goal("Sub", "Sub goal", 5), bits: goal("Bits", "Bits goal", 1000), donation: goal("Dono", "Donation goal", 50),
        common: Object.assign(goal("Common", "Community goal", 100), { on: yes(x.goalCommonOn) }),
        currency: String(x.goalCurrency || "$"), style: String(x.goalStyle || "bars"), shape: String(x.goalShape || "jar"), image: String(x.goalImage || ""), drops: String(x.goalDrops || "mixed"), pct: yes(x.goalPercent) },
      latest: { follow: st.latest.follow, sub: st.latest.sub, look: String(x.latestLook || "card") },
      timer: Object.assign({ stopwatch: yes(x.timerStopwatch), label: String(x.timerLabel || ""), now: Date.now() }, st.timer),
      raid: st.raid,
      moment: st.moment || null,
      modded: st.modded || null,
      // (the fun's: the meter's level and how full, the skip votes, the wheel's last spin, the top points, and
      // emote rain's bursts)
      hype: trainMode() ? {
        on: hypeLive(), train: true, running: !!fun.train, show: String(x.hypeShow || "train"), level: fun.train ? fun.train.level : 0,
        fill: fun.train ? (fun.train.pts % hypeStep()) / hypeStep() : 0, levelAt: fun.levelAt, endsAt: fun.train ? fun.train.endsAt : 0, secs: trainSecs(), now: Date.now(),
        top: fun.train ? (Object.entries(fun.train.by).sort((a, b) => b[1] - a[1])[0] || [""])[0] : "", from: fun.train ? fun.train.from : [], race: fun.train ? raceOf(fun.train.race) : [], done: fun.trainDone || null,
        label: String(x.hypeLabel || "Hype Train"),
        // (a special train's own look and name, a shared train's tag and a record's, when they're wanted)
        ...(() => { const t = fun.train || fun.trainDone, sp = funOn("hypeSpecial") && t; return { kind: sp ? t.kind || "regular" : "regular", kindName: sp ? trainKindName(t.kind || "regular") : "", shared: sp ? num(t.shared) : 0, record: !!(sp && t.record) }; })(),
      } : { on: hypeLive(), level: fun.level, fill: (fun.hype % hypeStep()) / hypeStep(), levelAt: fun.levelAt, label: String(x.hypeLabel || "Hype"), race: raceOf(fun.plat) },
      answer: { on: qaLive(), cur: qa.cur, now: Date.now() },
      quotes: quoteState(),
      games: cgState(),
      // (the points games, shown: a slot machine, a wheel, a duel, a heist. Only a picture of what the chatbot did;
      // with Points Games on Stream off, or no source showing it, the games play the same in chat)
      fx: { on: S().gamesFx !== false, list: fxList },
      voteskip: { on: yes(x.skipOn), votes: fun.votes.size, need: Math.max(1, num(x.skipVotes) || 5), song: fun.song, command: String(x.skipCommand || "!skip") },
      wheel: Object.assign({ prizes: wheelPrizes(), weights: wheelList().map((p) => p.w), command: String(x.wheelCommand || "!spin"), secs: wheelSecs(), colors: String(x.wheelColors || "theme"), hide: yes(x.wheelHide) }, fun.wheel || {}),
      leaderboard: { list: leaders(), name: rankScoreName() },
      credits: creditsWidget(),
      tune: fun.tune || null,
      burst: fun.burst,
      rain: { src: String(x.rainSource || "chat"), imgs: String(x.rainImages || "").split(/[|\n]/).map((u) => u.trim()).filter((u) => /^https?:\/\//.test(u)).slice(0, 20), chat: yes(x.rainChat === undefined ? true : x.rainChat),
        dir: String(x.rainDir || "down"), from: String(x.rainFrom || "all"), x: num(x.rainX) || 85, y: num(x.rainY) || 85, size: String(x.rainSize || "medium"), speed: String(x.rainSpeed || "normal"),
        amount: num(x.rainAmount) || 30, spin: yes(x.rainSpin === undefined ? true : x.rainSpin) },
      // (the widgets switched off: their pages blank and idle, so they cost nothing in OBS)
      off: widgetsOff(),
      // (each widget's own way in and out, and how fast: "" for the Suite's)
      motion: widgetMotion(),
      anim: String(x.suiteAnim || "rise"),
      theme: String(x.suiteTheme || "dark"),
      // (how solid the panels are, 10 to 100: 0 as the theme has them)
      bg: num(x.suiteBg) || 0,
      colors: suiteColors(),
      fonts: themeFonts(),
      creators: [camOverlay(), panelSet(), hudSet(), sceneSet(), sceneSet(true)],
      sponsors: sponsorPlug(),
      // (moderation, for the Chat Dock's panel: Auto-Ban's terms, Twitch's chat modes and Shield Mode, a lockdown)
      stats: sessionStats,
      // (Co-Stream, for the Chat Dock: whose channels are in, and the accounts a typed message can go from)
      shared: sharedOn() ? { on: true, host: { twitch: String(S().login || "").toLowerCase(), kick: String(S().kickChannel || "").toLowerCase() },
        guests: guests().map((g) => ({ plat: g.plat, name: guestName(g), label: g.login || g.slug })),
        accounts: [S().login ? { id: "twitch", label: "Twitch: " + S().login } : null, S().kickLogin ? { id: "kick", label: "Kick: " + S().kickLogin } : null]
          .concat(twitchGuestsIn().map((g) => ({ id: "twitch:" + String(g.login).toLowerCase(), label: "Twitch: " + g.login + " (guest)" })))
          .concat(kickGuests().filter((g) => g.token).map((g) => ({ id: "kick:" + g.slug, label: "Kick: " + (g.login || g.slug) + " (guest)" }))).filter(Boolean) } : { on: false },
      raidbox: { q: raidBox.q, list: raidBox.list, going: raidBox.going && Date.now() - raidBox.going.at < 90000 ? raidBox.going : null },
      info: { twitch: streamInfo.twitch, kick: streamInfo.kick, guests: sharedOn() ? streamInfo.guests || [] : [], found: streamInfo.found, said: streamInfo.said, at: streamInfo.at, twitchWhy: streamInfo.twitchWhy, kickWhy: streamInfo.kickWhy, canTwitch: !!(S().userId && apiToken), canKick: !!(S().kickToken && S().kickUserId) },
      mod: { autoban: { on: yes(x.abOn), terms: String(x.abTerms || "").split(/\r?\n|\|/).map((t) => t.trim()).filter(Boolean) }, chat: modState.chat, shield: modState.shield, lock: !!modState.lock, twitch: !!(S().userId && apiToken) },
      gifs: { goals: x.gifGoals || "", timer: x.gifTimer || "", latest: x.gifLatest || "", raid: x.gifRaid || "", hype: x.gifHype || "", voteskip: x.gifVoteskip || "", wheel: x.gifWheel || "", leaderboard: x.gifLeaderboard || "", tune: x.gifTune || "" },
      gifPlace: String(x.gifPlace || "top"),
      gifSize: String(x.gifSize || "medium"),
    }).catch(() => {});
  }, 250);
}
// (the webcam overlay, from the Creators' settings: the camera's shape, its frame, and each part that's on. Where
// it goes on stream is OBS's to say: it's one source, moved and resized there)
const CAM_PARTS = [["name", true, "below", "medium"], ["live", true, "corner", "small"], ["now", false, "above", "medium"], ["alerts", true, "above", "large"], ["follow", false, "left", "medium"], ["sub", false, "left", "medium"], ["goals", false, "left", "medium"], ["hype", false, "above", "medium"], ["chat", false, "left", "medium"], ["socials", false, "below", "medium"], ["clock", false, "in-top", "small"], ["sticker", false, "corner", "medium"]];
function camOverlay() {
  const x = S(), v = (k, d) => (x[k] === undefined || x[k] === "" ? d : x[k]);
  return {
    id: "main", kind: "cam", ratio: String(v("camRatio", "wide")),
    shape: String(v("camShape", "rounded")), border: String(v("camBorder", "glow")), theme: String(v("camTheme", "dark")),
    thick: String(v("camThick", "normal")), anim: String(v("camAnim", "none")), decor: String(v("camDecor", "none")), shadow: yes(v("camShadow", false)),
    tagAnim: String(v("camTagAnim", "none")), enter: String(v("camEnter", "none")), colors: suiteColors(), font: themeFonts()[String(v("camTheme", "dark"))] || "",
    // (each side's parts, stacked or side by side; "auto" stacked if there's room)
    flows: Object.fromEntries(["above", "below", "left", "right", "in-top", "in-bottom"].map((k) => [k, String(v("camFlow_" + k, "auto"))])),
    parts: CAM_PARTS.filter(([id, on]) => yes(v("camP_" + id, on))).map(([id, , place, size]) => ({
      type: id, place: String(v("camP_" + id + "Place", place)), size: String(v("camP_" + id + "Size", size)),
      text: id === "name" ? String(v("camNameText", x.login || "Your Name")) : "", img: id === "sticker" ? String(v("camStickerImg", "")) : "",
    })),
  };
}
// (OmniPulse's own site, for the Powered by panel: none yet, so the panel says what it is without a link)
const OMNIPULSE_SITE = "";
// (the Scene Creator's scenes (WIP): your pictures and the widgets in each, each where it's put, in a wide scene
// of 1920 x 1080 (/scene) or a tall one of 1080 x 1920 (/scene?tall=1); the last is on top)
function sceneSet(tall) {
  let items = [];
  try { items = JSON.parse(String((tall ? S().sceneTallItems : S().sceneItems) || "[]")); } catch (e) {}
  return { id: tall ? "scene-tall" : "scene", kind: "scene", w: tall ? 1080 : 1920, h: tall ? 1920 : 1080, items: Array.isArray(items) ? items.filter((it) => it && typeof it === "object") : [], colors: suiteColors() };
}
// (game HUD frames: where they're marked on the screenshot, in its pixels)
// The frames are made in the Scene Creator now, as things in your scene: once there are some there, /hud (an
// older Browser source) shows those, in the scene's pixels over its guide screenshot, so it keeps up
function hudSet() {
  const x = S();
  let frames = [];
  try { frames = JSON.parse(String(x.hudFrames || "[]")); } catch (e) {}
  let inScene = [];
  try { inScene = (JSON.parse(String(x.sceneItems || "[]")) || []).filter((it) => it && it.kind === "frame"); } catch (e) {}
  if (inScene.length) return { id: "hud", kind: "hud", shot: String(x.sceneGuide || ""), w: 1920, h: 1080, frames: inScene, colors: suiteColors() };
  return { id: "hud", kind: "hud", shot: String(x.hudShot || ""), w: num(x.hudW) || 1920, h: num(x.hudH) || 1080, frames: Array.isArray(frames) ? frames : [], colors: suiteColors() };
}
// (the Sponsor Plug: each "Name: its line" in turn, with its logo (the logos' list, in the same order))
function sponsorPlug() {
  const x = S(), v = (k, d) => (x[k] === undefined || x[k] === "" ? d : x[k]);
  const logos = String(v("sponsorLogos", "")).split("|").map((u) => u.trim());
  const list = String(v("sponsorList", "")).split("|").map((p, i) => [p.trim(), i]).filter((p) => p[0]).slice(0, 16).map(([p, i]) => {
    const k = p.indexOf(":"), c = suiteColors() || {};
    return { handle: k < 0 ? p : p.slice(0, k).trim(), name: k < 0 ? "" : p.slice(k + 1).trim(), icon: /^(https?:\/\/|\/overlay\/)/.test(logos[i] || "") ? logos[i] : "", col1: c.c1 || "", col2: c.c2 || "" };
  });
  return { list, tag: String(x.sponsorTag === undefined ? "Sponsored by" : x.sponsorTag), style: String(v("sponsorStyle", "card")), align: String(v("sponsorAlign", "left")), motion: String(v("sponsorMotion", "rise")),
    secs: num(v("sponsorSecs", 10)) || 10, all: yes(v("sponsorAll", false)), coloured: yes(v("sponsorColoured", false)), rounded: true };
}
// (your channel panels: each "Title: its line", in one theme)
function panelSet() {
  const x = S(), v = (k, d) => (x[k] === undefined || x[k] === "" ? d : x[k]);
  const list = String(v("panelList", "About Me | My Music | PC Specs | Sponsors | Donate")).split("|").map((p) => p.trim()).filter(Boolean).slice(0, 12);
  // (as kept now: a title, its words (formatted: **bold**, *italics*, __underline__, "- " and "1. " lists, a line
  // each), its own icon; before, the list's "Title: words | ...", " / " a new line, and the icons' list)
  let items = null;
  try { const a = JSON.parse(String(x.panelItems || "")); if (Array.isArray(a)) items = a.slice(0, 12); } catch (e) {}
  const own = (img) => (/^(\/overlay\/|https?:\/\/)/.test(String(img || "")) ? { img: String(img) } : {});
  const panels = items
    ? items.filter((p) => p && (String(p.title || "").trim() || String(p.body || "").trim())).map((p) => Object.assign({ title: String(p.title || "").trim(), line: String(p.body || "").replace(/\r\n?/g, "\n").trim(), icon: /^[a-z]{1,20}$/.test(String(p.icon || "")) ? String(p.icon) : "" },
      // (its picture made into an icon (its background cut out): that, drawn in the icons' colour; else the picture)
      p.mask && own(p.mask).img ? Object.assign(own(p.mask), { tint: true }) : own(p.img)))
    : list.map((p, n) => { const i = p.indexOf(":"), img = (String(v("panelOwnIcons", "")).split("|")[n] || "").trim(); return Object.assign(i < 0 ? { title: p, line: "" } : { title: p.slice(0, i).trim(), line: p.slice(i + 1).trim().split(" / ").join("\n") }, own(img)); });
  return {
    id: "panels", kind: "panels", logoColours: String(v("panelLogoColours", "theme")), font: themeFonts()[String(v("panelTheme", "dark"))] || "", scale: num(v("panelScale", 2)) === 1 ? 1 : 2, extended: yes(v("panelExtended", false)), powered: yes(v("panelPowered", true)), site: OMNIPULSE_SITE, theme: String(v("panelTheme", "dark")), shape: String(v("panelShape", "rounded")), height: String(v("panelHeight", "medium")), icons: yes(v("panelIcons", true)), colors: panelColors(), ink: hexOr(v("panelInk", "")), bg: hexOr(v("panelBg", "")),
    panels,
  };
}
// (each theme's font, as picked: a Google Font's name, by theme)
function themeFonts() { try { const m = JSON.parse(String(S().themeFonts || "{}")); return m && typeof m === "object" ? m : {}; } catch (e) { return {}; } }
// (the widgets' colours: your accent (none sent), one of the palettes, or your own two)
const PALETTES = { sunset: ["#ff8a5c", "#ff4f8b"], ocean: ["#3ec7ff", "#5a6bff"], candy: ["#ff8fd8", "#b48eff"], mint: ["#5ef2b8", "#3ab0ff"], fire: ["#ffb03a", "#ff3d3d"], gold: ["#ffd76e", "#ff9f43"], mono: ["#f2f2f2", "#9a9aa6"] };
function suiteColors() {
  const x = S(), k = String(x.suiteColors || "accent");
  const hex = (v, d) => /^#[0-9a-f]{6}$/i.test(String(v || "").trim()) ? String(v).trim() : d;
  if (k === "custom") return { c1: hex(x.suiteC1, "#8e9bff"), c2: hex(x.suiteC2, "#ff7ac8") };
  return PALETTES[k] ? { c1: PALETTES[k][0], c2: PALETTES[k][1] } : null;
}
// (the panels': the widgets' (the default), a palette, or their own two)
function panelColors() {
  const x = S(), k = String(x.panelColors || "suite");
  const hex = (v, d) => /^#[0-9a-f]{6}$/i.test(String(v || "").trim()) ? String(v).trim() : d;
  if (k === "suite") return suiteColors();
  if (k === "custom") return { c1: hex(x.panelC1, "#8e9bff"), c2: hex(x.panelC2, "#ff7ac8") };
  return PALETTES[k] ? { c1: PALETTES[k][0], c2: PALETTES[k][1] } : null;
}
const hexOr = (v) => /^#[0-9a-f]{6}$/i.test(String(v || "").trim()) ? String(v).trim() : "";
function money(v) { const n = parseFloat(String(v || "").replace(/[^0-9.]/g, "")); return isNaN(n) ? 0 : n; }
function tierOf(t) { return t === "3000" ? 3 : t === "2000" ? 2 : 1; }

// (the subathon: time added for what's happened, up to its cap)
function timerAdd(ms) {
  const t = suiteNow().timer, x = S();
  if (yes(x.timerStopwatch) || ms <= 0) return;
  const cap = num(x.timerCap) * 3600000;
  if (cap > 0) ms = Math.max(0, Math.min(ms, cap - t.addedMs));
  if (!ms) return;
  t.addedMs += ms;
  if (t.running) t.endsAt += ms; else t.leftMs += ms;
}

function suiteHear(ev, ctx) {
  const st = suiteNow(), x = S(), g = st.goals;
  if (ev === "online" && String(x.goalReset || "stream") === "stream") Object.assign(g, { follow: 0, sub: 0, bits: 0, donation: 0, common: 0, day: today() });
  if (["follow", "sub", "resub", "gift", "bits", "donation", "raid"].includes(ev)) commonAdd(ev, ctx);
  const sub = ev === "sub" || ev === "resub" || ev === "gift";
  // (the Session Stats dock: subs this stream, by platform)
  if (ev === "online") sessionSubs.twitch = 0;
  if (sub) { const pl = ctx.platform === "kick" ? "kick" : "twitch"; sessionSubs[pl] += ev === "gift" ? Math.max(1, num(ctx.amount)) : 1; }
  // (the Desk Pet's glow: what just happened, and when; never whose)
  const kind = momentOf(ev);
  if (kind) st.moment = { kind, at: Date.now() };
  if (ev === "follow") { g.follow++; st.latest.follow = { user: ctx.user, platform: ctx.platform, at: Date.now() }; if (yes(x.timerSubathon)) timerAdd(num(x.timerFollow) * 1000); }
  if (sub) {
    const n = ev === "gift" ? Math.max(1, num(ctx.amount)) : 1, tier = tierOf(ctx.tier);
    g.sub += n;
    st.latest.sub = { user: ctx.user, platform: ctx.platform, tier, months: ev === "resub" ? num(ctx.amount) : 0, gift: ev === "gift" ? n : 0, at: Date.now() };
    if (yes(x.timerSubathon)) timerAdd(n * num(x["timerSub" + tier] || [0, 5, 10, 25][tier]) * 60000);
  }
  if (ev === "bits") { g.bits += num(ctx.amount); if (yes(x.timerSubathon)) timerAdd(num(ctx.amount) / 100 * num(x.timerBits) * 60000); }
  if (ev === "donation") { g.donation += money(ctx.amount); if (yes(x.timerSubathon)) timerAdd(money(ctx.amount) * num(x.timerDono) * 60000); }
  if (ev === "raid" && num(ctx.amount) >= Math.max(1, num(x.raidMin) || 1)) st.lastRaid = { user: ctx.user, userId: ctx.userId, viewers: num(ctx.amount), platform: ctx.platform, at: Date.now() };
  // (the hype meter: what happens fills it more than chat does; a sub, a raid or a good cheer pours emotes)
  if (ev === "follow" && !trainMode()) hypeAdd(10, "", ctx.platform);
  if (sub) hypeAdd(25 * (ev === "gift" ? Math.max(1, num(ctx.amount)) : 1), ctx.user, ctx.platform);
  if (ev === "bits") hypeAdd(num(ctx.amount) / 10, ctx.user, ctx.platform);
  if (ev === "kicks") hypeAdd(num(ctx.amount) / 10, ctx.user, ctx.platform);
  if (ev === "donation") hypeAdd(money(ctx.amount) * 10, ctx.user, ctx.platform);
  if (ev === "raid" && !trainMode()) hypeAdd(Math.max(10, num(ctx.amount)), "", ctx.platform);
  if (pours(ev, ctx)) fun.burst++;
  if (["follow", "bits", "kicks", "donation", "raid", "online"].includes(ev) || sub) { suiteKeep(); suitePush(); }
}
// (what pours emotes, as Emote Rain's set)
function pours(ev, ctx) {
  const x = S();
  const pour = (k, d) => yes(x[k] === undefined ? d : x[k]);
  const sub = ev === "sub" || ev === "resub" || ev === "gift";
  return ((sub && pour("rainOnSub", true)) || (ev === "raid" && pour("rainOnRaid", true)) || (ev === "bits" && num(ctx.amount) >= 100 && pour("rainOnBits", true)) || (ev === "follow" && pour("rainOnFollow", false)) || (ev === "donation" && pour("rainOnDono", true)));
}
// (what the Desk Pet glows and reacts for)
const momentOf = (ev) => { const kind = ev === "resub" ? "sub" : ev === "kicks" ? "bits" : ev; return ["follow", "sub", "gift", "bits", "donation", "raid"].includes(kind) ? kind : ""; };
// (something from the feed shown again: the widgets react as they did, and nothing's counted twice: not the goals,
// the timer, the hype meter or the session's numbers)
function suiteAgain(ev, ctx) {
  const st = suiteNow(), kind = momentOf(ev), at = Date.now();
  if (kind) st.moment = { kind, at };
  if (pours(ev, ctx)) fun.burst++;
  // (the latest follow or sub: its card slides in again, if it's still theirs)
  const l = kind === "follow" ? st.latest.follow : kind === "sub" || kind === "gift" ? st.latest.sub : null;
  if (l && l.user === ctx.user) l.at = at;
  if (ev === "banned") petModded(num(ctx.amount) > 0 ? "timeout" : "ban");
  suitePush();
}

// (the shoutout, when it's asked for (the Stream Deck's Raid Shoutout, or its sheet): your latest raider shown,
// one of their recent clips if it's set to, and said in chat if that's on)
async function shoutout() {
  const st = suiteNow();
  if (!st.lastRaid) return "No one's raided yet.";
  await raidIn(st.lastRaid);
  return "Shouting out " + st.lastRaid.user + ".";
}
async function raidIn(ctx) {
  const st = suiteNow(), x = S();
  st.raid = { user: ctx.user, login: String(ctx.user || "").toLowerCase(), viewers: num(ctx.viewers != null ? ctx.viewers : ctx.amount), platform: ctx.platform, at: Date.now(), secs: Math.max(5, num(x.raidSecs) || 20), clip: null };
  if (ctx.viewers != null) ctx = Object.assign({}, ctx, { amount: ctx.viewers });
  if (yes(x.raidChat === undefined ? true : x.raidChat)) {
    const said = String(x.raidMessage || "Thanks for the raid, {user}! Go follow them at twitch.tv/{user} 💜").replace(/\{user\}/g, ctx.user).replace(/\{login\}/g, String(ctx.user || "").toLowerCase()).replace(/\{viewers\}/g, String(num(ctx.amount)));
    reply(null, said, ctx.platform === "kick" ? "kick" : "twitch");
  }
  if (yes(x.raidClip) && ctx.platform === "twitch" && ctx.userId) {
    try {
      const since = new Date(Date.now() - 60 * 86400000).toISOString();
      let r = await helix("GET", "clips?broadcaster_id=" + encodeURIComponent(ctx.userId) + "&first=20&started_at=" + encodeURIComponent(since));
      if (!r.data || !r.data.length) r = await helix("GET", "clips?broadcaster_id=" + encodeURIComponent(ctx.userId) + "&first=20");
      const c = (r.data || [])[Math.floor(Math.random() * Math.max(1, (r.data || []).length))];
      if (c) {
        st.raid.clip = { id: c.id, title: c.title || "", secs: Math.ceil(num(c.duration) || 20) };
        st.raid.secs = Math.max(st.raid.secs, st.raid.clip.secs + 4);
      }
    } catch (e) { OmniPulse.log("raid clip: " + e.message); }
  }
  suitePush();
}

// ---------- the Single Monitor overlay (WIP): its scenes and keys, in OBS, Streamlabs Desktop or Meld Studio
// (whichever's connected, in that order) and on Twitch and Kick ----------
// (your microphone, by its name in OBS: the one picked, or OBS's own first Mic/Aux)
// (picked from a list, where | and = in a name are spaces)
const ovIs = (name, want) => !!want && (name === want || String(name).replace(/[|=]/g, " ") === want);
async function ovMic(want) {
  const list = ((await obsCall("GetInputList")).inputs || []).map((x) => String(x.inputName || ""));
  const mine = list.find((x) => ovIs(x, want));
  if (mine) return mine;
  const sp = await obsCall("GetSpecialInputs");
  return [sp.mic1, sp.mic2, sp.mic3, sp.mic4].find((x) => x && list.includes(x)) || "";
}
async function ovState(want) {
  const out = { app: "", scene: "", scenes: [], mic: "", muted: null, mics: [], recording: null, replay: null,
    twitch: !!(S().token && S().userId), kick: yes(S().kickOn) && !!S().kickLogin, raided: !!(suite && suite.lastRaid), actions: all.map((a) => String(a.name || "")).filter(Boolean),
    watching: null, since: 0 };
  // (live since: the first of them to start, in ms)
  const starts = [sessionStats.twitch, sessionStats.kick].map((x) => (x && x.live && x.started) || 0).filter(Boolean).map((x) => new Date(x).getTime()).filter((x) => x > 0);
  if (starts.length) out.since = Math.min(...starts);
  const seen = [sessionStats.twitch, sessionStats.kick].map((x) => x && x.live ? x.viewers : null).filter((x) => x != null);
  if (seen.length) out.watching = seen.reduce((a, b) => a + num(b), 0);
  if (obsReady) {
    out.app = "OBS";
    // (each asked at once; one that's not there, like a replay buffer that's off, leaves the rest alone)
    const ask = (t, d) => obsCall(t, d).catch(() => null);
    const [sc, rec, rep, inputs, mic] = await Promise.all([ask("GetSceneList"), ask("GetRecordStatus"), ask("GetReplayBufferStatus"), ask("GetInputList"), ovMic(String(want || "")).catch(() => "")]);
    if (sc) { out.scene = String(sc.currentProgramSceneName || ""); out.scenes = obsNames(sc.scenes); }
    if (rec) out.recording = !!rec.outputActive;
    if (rep) out.replay = !!rep.outputActive;
    // (only what makes sound can be a microphone)
    out.mics = ((inputs && inputs.inputs) || []).filter((x) => /wasapi|audio|dshow|coreaudio|pulse|alsa|asio/i.test(String(x.inputKind || "")) && !/output/i.test(String(x.inputKind || ""))).map((x) => String(x.inputName || ""));
    out.mic = mic;
    if (mic) { const m = await ask("GetInputMute", { inputName: mic }); if (m) out.muted = !!m.inputMuted; }
  } else if (slobsReady) {
    out.app = "Streamlabs Desktop";
    const ask = (m, r) => slobsCall(m, r).catch(() => null);
    const [list, now, audio, st] = await Promise.all([ask("getScenes", "ScenesService"), ask("activeScene", "ScenesService"), ask("getSources", "AudioService"), ask("getModel", "StreamingService")]);
    out.scenes = (list || []).map((x) => String(x.name || ""));
    out.scene = String((now && now.name) || "");
    out.mics = (audio || []).map((x) => String(x.name || ""));
    const m = (audio || []).find((x) => ovIs(x.name, want)) || (audio || []).find((x) => /mic/i.test(String(x.name || "")));
    if (m) { out.mic = m.name; out.muted = !!m.muted; }
    if (st) { out.recording = st.recordingStatus === "recording"; out.replay = st.replayBufferStatus === "running"; }
  } else if (meldReady) {
    out.app = "Meld Studio";
    const list = Object.values(meldItems());
    out.scenes = list.filter((x) => x.type === "scene").map((x) => String(x.name || ""));
    out.scene = meldCurrentScene();
    const tracks = list.filter((x) => x.type === "track");
    out.mics = tracks.map((x) => String(x.name || ""));
    const m = tracks.find((x) => ovIs(x.name, want)) || tracks.find((x) => /mic/i.test(String(x.name || "")));
    if (m) { out.mic = m.name; out.muted = !!m.muted; }
    out.recording = !!(meldObj && meldObj.props.isRecording);
  }
  return out;
}
// (what it did, in words; why it couldn't is thrown)
async function ovDo(what, want) {
  const at = what.indexOf(":"), kind = at < 0 ? what : what.slice(0, at), arg = at < 0 ? "" : what.slice(at + 1);
  const on = obsReady ? "obs" : slobsReady ? "slobs" : meldReady ? "meld" : "";
  const go = (st) => step(st, { user: S().login || S().kickLogin || "", platform: "all", rawInput: "", message: "" }, 0);
  const soft = () => { if (!on) throw new Error("Connect OBS, Streamlabs Desktop or Meld Studio first, on the Suite's page."); };
  const twitch = () => { if (!S().token || !S().userId) throw new Error("Sign in to Twitch first, on the Suite's page."); };
  switch (kind) {
    case "scene": soft(); await go({ type: on + "scene", scene: arg }); return "Switched to " + arg + ".";
    case "mic": {
      soft();
      const now = await ovState(want);
      if (!now.mic) throw new Error("Pick your microphone in Single Monitor's settings first.");
      await go(on === "meld" ? { type: "meldmute", track: now.mic, what: now.muted ? "unmute" : "mute" } : { type: on + "mute", source: now.mic, what: now.muted ? "unmute" : "mute" });
      return now.muted ? "Your microphone's on." : "Your microphone's muted.";
    }
    case "record": soft(); await go({ type: on + "record", what: "toggle" }); return "";
    case "replay": {
      soft();
      if (on === "obs") {
        const r = await obsCall("GetReplayBufferStatus").catch(() => null);
        if (!r) throw new Error("Turn the replay buffer on in OBS first (Settings > Output > Replay Buffer).");
        if (!r.outputActive) { await obsCall("StartReplayBuffer"); return "Started the replay buffer. Press it again to save a replay."; }
        await obsCall("SaveReplayBuffer");
        return "Saved a replay.";
      }
      if (on === "meld") { await go({ type: "meldclip", seconds: "30" }); return "Saved a clip in Meld Studio."; }
      await slobsCall("saveReplay", "StreamingService");
      return "Saved a replay.";
    }
    case "clip": twitch(); await go({ type: "clip" }); return "Clipped it.";
    case "marker": twitch(); await go({ type: "marker", text: "" }); return "Added a stream marker.";
    case "ad": twitch(); await go({ type: "ad", seconds: "60" }); return "Running a 60 second ad on Twitch.";
    case "shoutout": return shoutout();
    case "wheel": return suiteTest("wheel");
    case "smart": return smartGo(arg);
    case "action": {
      loadActions();
      const a = all.find((x) => same(x.name, arg));
      if (!a) throw new Error("There's no action called " + arg + " any more.");
      await run(a, { user: S().login || S().kickLogin || "", rawInput: "", message: "", platform: "all" });
      return "Ran " + a.name + ".";
    }
  }
  throw new Error("The overlay has no key called " + what + ".");
}

// ---------- the Suite's fun: a hype meter, vote skip, a wheel, emote rain's bursts, a leaderboard ----------
// Each shown by its own page (/hype, /voteskip, /wheel, /leaderboard, /emotes), sent with the others in suitePush.
const fun = { hype: 0, plat: {}, level: 0, levelAt: 0, chatAt: {}, votes: new Set(), song: "", wheel: null, spunAt: {}, burst: 0, train: null, warm: [] };
const funOn = (k) => yes(S()[k] === undefined ? true : S()[k]);
// (Chat Games: whether a break's running, the round on now, the break's wins, and what just ended)
const cg = { always: false, on: false, round: null, scores: {}, n: 0, t: null, hintT: null, doneT: null, last: "", next: 0, done: null, pick: null, intro: null, bag: [], lastKind: "", spins: 0, qs: [], qsLevel: "", filling: null, asking: false };
// (Quick Answers: when each was last given, the ones waiting, and the one on stream now)
const qa = { at: {}, queue: [], cur: null, n: 0, t: null };
const hypeStep = () => Math.max(10, num(S().hypeLevel) || 100);
// (the platforms' race: each one's points, Twitch's, Kick's and YouTube's, as [platform, points] with the most
// first; only those with some, and only with Platforms Race on)
const RACERS = ["twitch", "kick", "youtube", "tiktok"];
function raceOf(by) { return !funOn("hypeRace") ? [] : RACERS.filter((p) => num(by[p]) > 0).map((p) => [p, Math.round(num(by[p]))]).sort((a, b) => b[1] - a[1]); }
function raceAdd(by, n, platform) { if (RACERS.includes(platform)) by[platform] = (by[platform] || 0) + n; }

// (the hype train, across platforms: subs, gifts, bits, Kicks, donations and Super Chats from Twitch, Kick and
// YouTube all count. Enough of them close together starts one (or Twitch's own starting does); each one keeps it
// going, a level at a time, and it ends when nothing's come in for a while)
const trainMode = () => String(S().hypeMode || "train") === "train";
const trainSecs = () => Math.max(60, Math.min(900, num(S().hypeSecs) || 300));
function trainAdd(n, user, platform) {
  if (!hypeLive() || n <= 0) return;
  const x = S(), now = Date.now();
  if (!fun.train) {
    if (String(x.hypeStart || "any") === "twitch") return;
    // (not yet: kept for 5 minutes, and a train starts once they reach its start)
    fun.warm = fun.warm.filter((w) => now - w.at < 300000);
    fun.warm.push({ at: now, n });
    if (fun.warm.reduce((a, w) => a + w.n, 0) < Math.max(1, num(x.hypeStartPts) || 50)) return;
    trainStart(fun.warm.reduce((a, w) => a + w.n, 0) - n);
  }
  const t = fun.train;
  t.pts += n;
  t.endsAt = now + trainSecs() * 1000;
  if (user) t.by[user] = (t.by[user] || 0) + n;
  raceAdd(t.race, n, platform);
  if (platform && !t.from.includes(platform)) t.from.push(platform);
  trainLevel();
  suitePush();
}
// (Twitch's special trains: its Golden Kappa Train, Treasure Train and Mythic Train, by the type its events give.
// A type it adds later is named from the type itself, so it still shows as its own)
const TRAIN_KINDS = { golden_kappa: "Golden Kappa", treasure: "Treasure", mythic: "Mythic" };
const trainKind = (t) => { t = String(t || "regular").toLowerCase().replace(/[^a-z0-9_]/g, ""); return !t || t === "regular" ? "regular" : t; };
const trainKindName = (k) => k === "regular" ? "" : TRAIN_KINDS[k] || k.split("_").filter(Boolean).map((w) => w[0].toUpperCase() + w.slice(1)).join(" ");
function trainSpecialSay(kind) {
  if (!funOn("hypeChat") || !funOn("hypeSpecial")) return false;
  reply(null, String(S().hypeSpecialMessage || "✨ A {kind} Train's started! Keep it going.").replace(/\{kind\}/g, trainKindName(kind)).replace(/\{level\}/g, String(fun.train ? fun.train.level : 1)), "all");
  return true;
}
function trainStart(pts, kind) {
  kind = trainKind(kind);
  fun.warm = [];
  fun.train = { pts: Math.max(0, pts || 0), level: 1, twitch: 0, startedAt: Date.now(), endsAt: Date.now() + trainSecs() * 1000, by: {}, race: {}, from: [], kind, shared: 0, best: -1, record: false };
  fun.level = 1; fun.levelAt = Date.now(); fun.burst++;
  if (!(kind !== "regular" && trainSpecialSay(kind)) && funOn("hypeChat")) reply(null, String(S().hypeStartMessage || "🚂 A hype train's started! Subs, bits, Kicks and donations on any platform keep it going.").replace(/\{level\}/g, "1"), "all");
  fire("suitetrain", { user: "", amount: "1", message: trainKindName(kind), rawInput: "", platform: "all", replay: true });
  clearInterval(fun.trainT);
  fun.trainT = setInterval(() => { if (fun.train && Date.now() > fun.train.endsAt) trainEnd(); }, 1000);
}
function trainLevel() {
  const t = fun.train, lvl = Math.max(t.twitch, 1 + Math.floor(t.pts / hypeStep()));
  if (lvl > t.level) {
    t.level = lvl; fun.level = lvl; fun.levelAt = Date.now(); fun.burst++;
    if (funOn("hypeChat")) reply(null, String(S().hypeMessage || "Hype level {level}! 🔥").replace(/\{level\}/g, String(lvl)), "all");
    fire("hypelevel", { user: "", amount: String(lvl), message: "", rawInput: "", platform: "all", replay: true });
  }
}
function trainEnd() {
  const t = fun.train;
  if (!t) return;
  clearInterval(fun.trainT);
  fun.train = null;
  const top = Object.entries(t.by).sort((a, b) => b[1] - a[1])[0];
  fun.trainDone = { level: t.level, top: top ? top[0] : "", at: Date.now(), kind: t.kind, shared: t.shared, record: t.record };
  if (funOn("hypeChat")) reply(null, String(S().hypeEndMessage || "The hype train ended at level {level}. Thank you!{top}").replace(/\{level\}/g, String(t.level)).replace(/\{top\}/g, top ? " Top: " + top[0] + "." : ""), "all");
  fire("suitetrainend", { user: top ? top[0] : "", amount: String(t.level), message: "", rawInput: "", platform: "all", replay: true });
  fun.level = 0;
  suitePush();
}
function trainTwitch(ev, e) {
  if (!hypeLive() || !trainMode()) return;
  if (ev === "hypetrainend") { if (fun.train && String(S().hypeStart || "any") === "twitch") trainEnd(); return; }
  const kind = trainKind(e.type);
  if (!fun.train) trainStart(0, kind);
  const t = fun.train;
  // (a train already going from another platform, and Twitch's turns out to be a special one: it becomes that)
  if (kind !== "regular" && t.kind !== kind) { t.kind = kind; fun.burst++; trainSpecialSay(kind); }
  // (a shared train: one across several channels; how many, when Twitch says)
  if (e.is_shared_train) t.shared = Math.max(1, (e.shared_train_participants || []).length);
  // (this channel's best before this train, as its first event gave it: passing it is a record)
  if (t.best < 0 && e.all_time_high_level !== undefined) t.best = num(e.all_time_high_level);
  fun.train.twitch = Math.max(fun.train.twitch, num(e.level) || 1);
  if (!t.record && t.best > 0 && t.twitch > t.best) { t.record = true; fun.burst++; }
  fun.train.endsAt = Math.max(fun.train.endsAt, e.expires_at ? Date.parse(e.expires_at) : 0, Date.now() + 30000);
  if (!fun.train.from.includes("twitch")) fun.train.from.push("twitch");
  // (Twitch's top contributor)
  for (const c of e.top_contributions || []) if (c.user_name) fun.train.by[c.user_name] = Math.max(fun.train.by[c.user_name] || 0, num(c.total) / (c.type === "bits" ? 10 : 20));
  trainLevel();
  suitePush();
}

// ---------- Quick Answers: a pop-up on stream that answers a viewer by name, when their message has the words
// you've listed. Nothing's hidden or held back: chat is as it was ----------
const QA_DEFAULT = [
  { ask: "how request, how song request, request a song", say: "Here's how! Type !sr and a song's name or its link." },
  { ask: "what song, song name, whats playing", say: "This is {song}." },
];
// (yours as kept; nothing kept yet: the two it starts with, with your own request command)
function qaList() {
  const kept = String(S().qaList || "").trim();
  if (!kept) { const c = String(S().srCommands || "!sr").split(",")[0].trim() || "!sr"; return QA_DEFAULT.map((a) => ({ ask: a.ask, say: a.say.replace("!sr", c) })); }
  try { const l = JSON.parse(kept); return Array.isArray(l) ? l : []; } catch (e) { return []; }
}
function qaLive() { return funOn("qaOn") && !widgetsOff().includes("answers"); }
const qaWords = (t) => String(t || "").toLowerCase().replace(/['’`]/g, "").replace(/[^\p{L}\p{N}!]+/gu, " ").split(" ").filter(Boolean);
// (a message has a way of asking when every word of it is there, in any order; a word of three letters or more
// also by how it starts, so "request" finds "requests" and "what" finds "whats")
function qaFind(text) {
  const have = qaWords(text);
  if (!have.length) return null;
  const has = (w) => have.some((h) => h === w || (w.length >= 3 && h.startsWith(w)));
  const list = qaList();
  for (let i = 0; i < list.length; i++) {
    const say = String(list[i].say || "").trim();
    if (!say) continue;
    for (const way of String(list[i].ask || "").split(/[,\n]/)) {
      const w = qaWords(way);
      // (in chat too: this answer's own switch; one kept before each had its own: as the old switch for all of them was)
      if (w.length && w.every(has)) return { i, say, chat: list[i].chat === undefined ? yes(S().qaChat) : !!list[i].chat };
    }
  }
  return null;
}
const qaSong = () => (fun.title ? fun.title + (fun.artist ? " by " + fun.artist : "") : "nothing right now");
const qaText = (say, user) => String(say).replace(/\{user\}/g, user).replace(/\{song\}/g, qaSong()).slice(0, 300);
function qaChat(user, text, platform, id, own) {
  // (a command isn't a question, and your own messages never answer themselves)
  if (!qaLive() || own || text.startsWith("!")) return;
  const hit = qaFind(text);
  if (!hit) return;
  // (the same answer, not again for a while: a busy chat doesn't get it over and over)
  const kept = S().qaCool, cool = (kept === undefined || kept === "" ? 30 : Math.max(0, num(kept))) * 1000, now = Date.now();
  if (qa.at[hit.i] && now - qa.at[hit.i] < cool) return;
  qa.at[hit.i] = now;
  qaShow(user, hit.say, platform);
  if (hit.chat) reply(id, "@" + user + " " + qaText(hit.say, user), platform);
}
// (one at a time on stream; five waiting at most)
function qaShow(user, say, platform) {
  if (qa.queue.length >= 5) return;
  qa.queue.push({ user, text: qaText(say, user), platform: platform || "twitch" });
  if (!qa.cur) qaNext();
}
function qaNext() {
  clearTimeout(qa.t);
  qa.cur = qa.queue.shift() || null;
  if (qa.cur) {
    const secs = Math.max(3, Math.min(60, num(S().qaSecs) || 10));
    Object.assign(qa.cur, { n: ++qa.n, secs, at: Date.now() });
    qa.t = setTimeout(qaNext, secs * 1000 + 600);
  }
  suitePush();
}

// ---------- Quotes: !addquote keeps one, !quote says one at random, !quote 549 that one alone. A quote can have
// a sound, a video or a GIF with it (added in the app: the Suite, then Quotes), played on stream with it ----------
const qt = { queue: [], cur: null, k: 0, t: null, last: [] };
// (each quote's number is its own, kept with it, so a number never moves when another is taken away. One kept
// before numbers were: its place in the list; one whose place is taken: the next free number. The app reads them
// the same way: botpage.rs's quotes_of)
function quotesAll() {
  let raw = S().quotes;
  if (typeof raw === "string") { try { raw = JSON.parse(raw); } catch (e) { raw = []; } }
  const list = (Array.isArray(raw) ? raw : []).filter((q) => q && typeof q === "object" && String(q.text || "").trim()).map((q) => Object.assign({}, q));
  const used = new Set();
  for (const q of list) { const n = Math.floor(Number(q.n)); if (n > 0 && !used.has(n)) { q.n = n; used.add(n); } else q.n = 0; }
  list.forEach((q, i) => {
    if (q.n) return;
    let n = i + 1;
    if (used.has(n)) n = Math.max(0, ...used) + 1;
    q.n = n; used.add(n);
  });
  return list;
}
async function quotesKeep(list) {
  OmniPulse.settings.quotes = list;
  await OmniPulse.app.saveSettings({ quotes: list });
}
function quotesOn() { return funOn("quotesOn"); }
function quotesShown() { return quotesOn() && !widgetsOff().includes("quotes"); }
const quoteSay = (q) => "#" + q.n + ": \"" + q.text + "\"" + (q.date ? " (" + q.date + ")" : "");
const quoteDay = () => { const d = new Date(); return d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0"); };
// (one added: the next number after the highest)
async function quoteAddNew(text, by) {
  const t = String(text || "").replace(/\s+/g, " ").trim().slice(0, 400);
  if (!t) return null;
  const list = quotesAll();
  const q = { n: list.reduce((m, x) => Math.max(m, x.n), 0) + 1, text: t, by: String(by || ""), date: quoteDay() };
  list.push(q);
  await quotesKeep(list);
  return q;
}
// (the one asked for: by its number ("549" or "#549"), one with these words in it, or any; the last few said are
// left out of a random pick while there are others)
function quotePick(arg) {
  const list = quotesAll();
  const a = String(arg || "").trim();
  if (!list.length) return { miss: "There are no quotes yet." };
  if (/^#?\d+$/.test(a)) {
    const n = Number(a.replace("#", ""));
    const q = list.find((x) => x.n === n);
    return q ? { q } : { miss: "There's no quote #" + n + "." };
  }
  let from = list;
  if (a) {
    const want = a.toLowerCase().split(/\s+/).filter(Boolean);
    from = list.filter((x) => { const t = String(x.text).toLowerCase(); return want.every((w) => t.includes(w)); });
    if (!from.length) return { miss: "No quote has \"" + a.slice(0, 40) + "\" in it." };
  }
  const fresh = from.filter((x) => !qt.last.includes(x.n));
  const pool = fresh.length ? fresh : from;
  const q = pool[Math.floor(Math.random() * pool.length)];
  qt.last = [q.n].concat(qt.last.filter((n) => n !== q.n)).slice(0, Math.min(5, Math.max(0, list.length - 1)));
  return { q };
}
// (on stream, with its sound, video or GIF: one at a time, five waiting at most. It shows for as long as its
// sound or video runs, or the seconds set, whichever is longer)
function quoteShow(q, user, platform) {
  if (!quotesShown() || qt.queue.length >= 5) return false;
  const m = q.media && typeof q.media === "object" && /^(\/overlay\/[A-Za-z0-9.]+|https:\/\/\S+)$/.test(String(q.media.src || "")) ? q.media : null;
  qt.queue.push({ n: q.n, text: String(q.text), date: String(q.date || ""), by: String(q.by || ""), user: String(user || ""), platform: platform || "twitch",
    media: m ? { kind: String(m.kind || ""), src: String(m.src), secs: num(m.secs) } : null });
  if (!qt.cur) quoteNext();
  return true;
}
function quoteNext() {
  clearTimeout(qt.t);
  qt.cur = qt.queue.shift() || null;
  if (qt.cur) {
    const own = Math.max(3, Math.min(60, num(S().quoteSecs) || 8));
    const m = qt.cur.media, runs = m && (m.kind === "audio" || m.kind === "video");
    // (a sound or video whose length isn't known: 15 seconds at least)
    const secs = Math.min(90, Math.max(own, runs ? (m.secs > 0 ? m.secs + 0.5 : 15) : 0));
    Object.assign(qt.cur, { k: ++qt.k, secs, at: Date.now() });
    qt.t = setTimeout(quoteNext, secs * 1000 + 600);
  }
  suitePush();
}
function quoteState() {
  const v = S().quoteVolume;
  return { on: quotesShown(), cur: qt.cur, now: Date.now(), volume: Math.max(0, Math.min(100, v === undefined || v === "" ? 80 : num(v))) };
}
// (one of your actions on the same command: it runs instead, so nothing answers twice)
function actionTakes(cmd) {
  return live.some((a) => a.trigger && a.trigger.type === "command" && [a.trigger.command].concat(String(a.trigger.aliases || "").split(",")).map((x) => String(x || "").trim().toLowerCase()).includes(cmd));
}
const quoteCmdOf = (v, d) => { const c = String(v || d).trim().toLowerCase(); return c.startsWith("!") ? c : "!" + c; };
async function quoteCommand(cmd, args, r, id, platform, user) {
  const x = S();
  if (!quotesOn()) return false;
  if (cmd === quoteCmdOf(x.quoteCommand, "!quote") && !actionTakes(cmd)) {
    const got = quotePick(args);
    if (got.miss) { reply(id, "@" + user + " " + got.miss, platform); return true; }
    if (x.quoteChat === undefined || yes(x.quoteChat)) reply(id, quoteSay(got.q), platform);
    quoteShow(got.q, user, platform);
    noted(user, (cmd + " " + args).trim(), quoteSay(got.q), platform);
    return true;
  }
  if (cmd === quoteCmdOf(x.quoteAddCommand, "!addquote") && !actionTakes(cmd)) {
    const who = String(x.quoteAddWho || "mods");
    if (!allowed(who, r)) { reply(id, "@" + user + " adding quotes is for " + (WHO_NAMES[who] || "moderators") + ".", platform); return true; }
    if (!String(args || "").trim()) { reply(id, "@" + user + " what's the quote? " + cmd + " and their words.", platform); return true; }
    const q = await quoteAddNew(args, user);
    reply(id, "Quote #" + q.n + " added.", platform);
    noted(user, (cmd + " " + args).trim().slice(0, 120), "Quote #" + q.n + " added.", platform);
    return true;
  }
  return false;
}

// ---------- Chat Games: games chat plays on stream by typing, made for a break (you step away, they keep
// playing). Unscramble: a word with its letters mixed up. The Numbers Game: six numbers and a target to reach
// with + - x /. Quick Maths: a sum. A break runs them one after another until it's stopped ----------
const CG_WORDS = "adventure airplane anchor apple balloon basket beach birthday blanket bread bridge butterfly button campfire candle captain castle chair cheese chicken chocolate circle cloud coffee computer cookie corner cottage crown crystal dance desert diamond dinner dinosaur doctor dolphin dragon eagle elephant engine factory family feather fireworks flame flower football forest fortune friend galaxy garden ghost giraffe grape guitar hammer harvest heart helmet holiday honey horse hospital house internet island jacket journey juice jungle keyboard kitchen kitten knife ladder lantern laptop laser legend lemon library light lizard lunch machine magic magnet market melon mirror monkey mountain mouse movie museum music mystery napkin night notebook number ocean octopus office orange package paint painter painting parrot party pencil penguin pepper piano picture pillow pineapple pirate pixel pizza planet plant pocket popcorn potato puzzle queen rabbit racket radio rainbow record ribbon river robot rocket saddle salmon sandwich school shark sheep shelter silver singer sister sketch smile snake soccer space spaghetti spider spoon spring square station stone storm stream street sugar summer sunset sword table tablet teacher telephone thunder ticket tiger toast tomato tornado tower train travel treasure triangle truck tunnel turtle umbrella universe vacation valley violin volcano walnut watch water weather whale wheel whisper window winter wizard world yellow zebra zipper".split(" ");
function cgLive() { return funOn("gamesOn") && !widgetsOff().includes("games"); }
const cgNum = (k, d, lo, hi) => { const v = S()[k]; return Math.max(lo, Math.min(hi, v === undefined || v === "" || isNaN(Number(v)) ? d : Number(v))); };
const cgRnd = (n) => Math.floor(Math.random() * n);
const cgShuffle = (a) => { for (let i = a.length - 1; i > 0; i--) { const j = cgRnd(i + 1); [a[i], a[j]] = [a[j], a[i]]; } return a; };
const cgSorted = (w) => String(w).split("").sort().join("");
// (Unscramble's words: its own, and yours with them)
function cgPool() {
  const own = String(S().gamesWords || "").split(/[,\n]/).map((w) => w.trim().toLowerCase()).filter((w) => /^[a-z]{4,12}$/.test(w));
  return CG_WORDS.concat(own.filter((w) => !CG_WORDS.includes(w)));
}
function cgWord() {
  const pool = cgPool();
  let w;
  do { w = pool[cgRnd(pool.length)]; } while (pool.length > 1 && w === cg.last);
  cg.last = w;
  let tiles;
  do { tiles = cgShuffle(w.split("")); } while (tiles.join("") === w);
  return { game: "unscramble", name: "Unscramble", how: "Type the word in chat", tiles: tiles.map((c) => c.toUpperCase()), answer: w, show: w.toUpperCase() };
}
// (six numbers, one or two of them big, and a target that can be made: some of them put together at random
// until it lands between 101 and 999; the way it was made is kept, to show if no one gets there)
function cgNumbers() {
  const SIGN = { "+": "+", "-": "\u2212", "*": "\u00d7", "/": "\u00f7" };
  for (let tries = 0; tries < 2000; tries++) {
    const big = cgShuffle([25, 50, 75, 100]).slice(0, 1 + cgRnd(2));
    const nums = cgShuffle(big.concat(cgShuffle([1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10]).slice(0, 6 - big.length)));
    const pick = cgShuffle(nums.slice()).slice(0, 4 + cgRnd(3));
    let val = pick[0], text = String(pick[0]), low = false;
    for (let i = 1; i < pick.length && val > 0; i++) {
      const n = pick[i], ops = ["+", "*", "-"];
      if (n > 1 && val % n === 0) ops.push("/");
      const op = ops[cgRnd(ops.length)];
      const next = op === "+" ? val + n : op === "-" ? val - n : op === "*" ? val * n : val / n;
      if (next <= 0 || next > 5000 || (op === "*" && n === 1)) { val = -1; break; }
      text = ((op === "*" || op === "/") && low ? "(" + text + ")" : text) + " " + SIGN[op] + " " + n;
      low = op === "+" || op === "-";
      val = next;
    }
    if (val >= 101 && val <= 999) return { game: "numbers", name: "Numbers Game", how: "Type a sum that makes the target", tiles: nums.map(String), target: val, way: text + " = " + val, best: null };
  }
  return { game: "numbers", name: "Numbers Game", how: "Type a sum that makes the target", tiles: ["100", "4", "7", "3", "9", "2"], target: 725, way: "(100 + 4) \u00d7 7 \u2212 3 = 725", best: null };
}
function cgMaths() {
  const a = 6 + cgRnd(19), b = 3 + cgRnd(10), k = cgRnd(3), c = Math.min(1 + cgRnd(20), k === 1 ? a * b - 1 : 20);
  const [text, val] = k === 0 ? [a + " \u00d7 " + b + " + " + c, a * b + c] : k === 1 ? [a + " \u00d7 " + b + " \u2212 " + c, a * b - c] : [a * b + " \u00f7 " + b + " + " + c, a + c];
  return { game: "maths", name: "Quick Maths", how: "Type the answer in chat", text, answer: String(val), show: text + " = " + val };
}
// (a viewer's sum for the Numbers Game: only numbers, + - x / and brackets; each of the round's numbers once at
// most; dividing only when it goes exactly. What it makes, and how it reads; null for anything else, so ordinary
// chat is never taken for one)
function cgCalc(said, tiles) {
  let t = String(said).toLowerCase().replace(/[x\u00d7]/g, "*").replace(/[\u00f7:]/g, "/").replace(/[\u2212\u2013]/g, "-").replace(/\s+/g, "");
  const eq = t.indexOf("=");
  if (eq >= 0) t = t.slice(0, eq);
  if (!t || t.length > 60 || !/^[\d+\-*\/()]+$/.test(t) || !/[+\-*\/]/.test(t)) return null;
  const toks = t.match(/\d+|[+\-*\/()]/g), used = [];
  let i = 0;
  const atom = () => {
    const k = toks[i++];
    if (k === "(") { const v = sum(); if (toks[i++] !== ")") throw 0; return v; }
    if (!/^\d+$/.test(k || "")) throw 0;
    used.push(String(Number(k)));
    return Number(k);
  };
  const prod = () => { let v = atom(); while (toks[i] === "*" || toks[i] === "/") { const op = toks[i++], w = atom(); if (op === "*") v *= w; else { if (!w || v % w) throw 0; v /= w; } } return v; };
  const sum = () => { let v = prod(); while (toks[i] === "+" || toks[i] === "-") { const op = toks[i++], w = prod(); v = op === "+" ? v + w : v - w; } return v; };
  try {
    const v = sum();
    if (i !== toks.length || !(v > 0) || v > 1e7) return null;
    const left = tiles.slice();
    for (const u of used) { const at = left.indexOf(u); if (at < 0) return null; left.splice(at, 1); }
    return { value: v, text: toks.join(" ").replace(/\*/g, "\u00d7").replace(/\//g, "\u00f7").replace(/-/g, "\u2212").replace(/\( /g, "(").replace(/ \)/g, ")") };
  } catch (e) { return null; }
}
// (one of a list, not the one picked last time)
function cgOne(pool) {
  let w;
  do { w = pool[cgRnd(pool.length)]; } while (pool.length > 1 && w === cg.last);
  cg.last = w;
  return w;
}
// (Missing Letters: a word with its letters hidden. Chat finds them a letter at a time, with six misses to spare)
function cgMissing() {
  const all = cgPool().filter((w) => w.length >= 5 && w.length <= 10), w = cgOne(all.length ? all : ["streams"]);
  return { game: "missing", name: "Missing Letters", how: "Type a letter, or the whole word", answer: w, show: w.toUpperCase(), tiles: w.split("").map(() => ""), found: new Set(), wrong: [], lives: 6, view: { wrong: [], lives: 6 }, foot: "Six misses and it's over" };
}
// (a message in it: a letter that's there, one that isn't, or the whole word; what came of it)
function cgMissingSay(r, user, said) {
  if (said === r.answer) return "win";
  if (!/^[a-z]$/.test(said) || r.found.has(said) || r.wrong.includes(said.toUpperCase())) return "";
  if (r.answer.includes(said)) {
    r.found.add(said);
    r.tiles = r.answer.split("").map((c) => (r.found.has(c) ? c.toUpperCase() : ""));
    if (!r.tiles.includes("")) return "win";
    r.foot = user + " found " + said.toUpperCase();
  } else {
    r.wrong.push(said.toUpperCase());
    r.view = { wrong: r.wrong.slice(), lives: r.lives - r.wrong.length };
    if (r.wrong.length >= r.lives) return "out";
    r.foot = "No " + said.toUpperCase();
  }
  return "changed";
}
// (Missing Vowels: a word with its vowels taken out; the gaps are shown)
function cgVowels() {
  const all = cgPool().filter((w) => w.length >= 5 && (w.match(/[aeiou]/g) || []).length >= 2 && (w.match(/[^aeiou]/g) || []).length >= 2), w = cgOne(all.length ? all : ["streams"]);
  const pat = w.split("").map((c) => ("aeiou".includes(c) ? "" : c.toUpperCase()));
  return { game: "vowels", name: "Missing Vowels", how: "Type the word in chat", answer: w, show: w.toUpperCase(), tiles: pat.slice(), pat };
}
// (does a word fit its letters: the same ones where they're shown, a vowel in each gap)
function cgVowelsFit(r, said) {
  return said === r.answer || (said.length === r.answer.length && cgPool().includes(said) && r.pat.every((t, i) => (t ? t.toLowerCase() === said[i] : "aeiou".includes(said[i]))));
}
// (Typing Race: three of the game's words to type, exactly)
function cgType() {
  const words = cgShuffle(cgPool().filter((w) => w.length <= 8)).slice(0, 3), text = words.join(" ");
  return { game: "type", name: "Typing Race", how: "Type it exactly. First wins", text, answer: text, show: text.toUpperCase() };
}
// (What Comes Next: five numbers that follow a rule, and the sixth to find; the rule is said at the end)
// (its level: Easy, the plain rules; Hard, two rules at once, cubes, primes and the like; Mixed, either)
const CG_PRIMES = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67, 71, 73, 79, 83, 89, 97, 101, 103, 107, 109, 113];
function cgNextHard() {
  const kind = cgRnd(8), seq = [];
  let rule = "";
  if (kind === 0) {
    // (add, then times, in turn)
    const a = 1 + cgRnd(6), m = 2 + cgRnd(2); let v = 1 + cgRnd(9);
    for (let i = 0; i < 6; i++) { seq.push(v); v = i % 2 ? v * m : v + a; }
    rule = "add " + a + ", then times " + m + ", in turn";
  } else if (kind === 1) {
    // (two lists, taking turns)
    const a = 1 + cgRnd(20), da = 2 + cgRnd(7), b = 30 + cgRnd(40), db = 2 + cgRnd(7);
    for (let i = 0; i < 6; i++) seq.push(i % 2 ? b - db * ((i - 1) / 2) : a + da * (i / 2));
    rule = "two lists in turn: one adds " + da + ", the other takes " + db + " away";
  } else if (kind === 2) {
    // (double it, take some away)
    const c = 1 + cgRnd(5); let v = c + 2 + cgRnd(6);
    for (let i = 0; i < 6; i++) { seq.push(v); v = v * 2 - c; }
    rule = "double it, then take " + c + " away";
  } else if (kind === 3) {
    // (cube numbers, plus a bit)
    const s = 1 + cgRnd(3), c = cgRnd(6);
    for (let i = 0; i < 6; i++) seq.push((s + i) ** 3 + c);
    rule = "cube numbers" + (c ? ", plus " + c : "");
  } else if (kind === 4) {
    // (prime numbers, from somewhere along)
    const s = 2 + cgRnd(18);
    for (let i = 0; i < 6; i++) seq.push(CG_PRIMES[s + i]);
    rule = "prime numbers";
  } else if (kind === 5) {
    // (the step doubles each time)
    let v = 1 + cgRnd(10), d = 1 + cgRnd(4);
    for (let i = 0; i < 6; i++) { seq.push(v); v += d; d *= 2; }
    rule = "the step doubles each time";
  } else if (kind === 6) {
    // (each is the three before it, added)
    seq.push(cgRnd(3), 1 + cgRnd(3), 1 + cgRnd(4));
    while (seq.length < 6) seq.push(seq[seq.length - 1] + seq[seq.length - 2] + seq[seq.length - 3]);
    rule = "each is the three before it, added";
  } else {
    // (a number times the next one up)
    const s = 1 + cgRnd(6), k = 1 + cgRnd(3);
    for (let i = 0; i < 6; i++) seq.push((s + i) * (s + i + k));
    rule = "n times n + " + k;
  }
  return { seq, rule };
}
function cgNext() {
  const lvl = String(S().gamesNextLevel || "hard");
  if (lvl === "hard" || (lvl === "mixed" && cgRnd(2))) {
    const { seq, rule } = cgNextHard();
    return { game: "next", name: "What Comes Next", how: "Type the next number", text: seq.slice(0, 5).join(", ") + ", ?", answer: String(seq[5]), show: seq[5] + " (" + rule + ")", seq, rule };
  }
  const kind = cgRnd(6), seq = [];
  let rule = "";
  if (kind === 0) { const a = 1 + cgRnd(20), d = 2 + cgRnd(11); for (let i = 0; i < 6; i++) seq.push(a + d * i); rule = "add " + d + " each time"; }
  else if (kind === 1) { const a = 1 + cgRnd(5), m = 2 + cgRnd(2); for (let i = 0; i < 6; i++) seq.push(a * m ** i); rule = "times " + m + " each time"; }
  else if (kind === 2) { const s = 1 + cgRnd(6), c = cgRnd(4); for (let i = 0; i < 6; i++) seq.push((s + i) ** 2 + c); rule = "square numbers" + (c ? ", plus " + c : ""); }
  else if (kind === 3) { seq.push(1 + cgRnd(9), 1 + cgRnd(9)); while (seq.length < 6) seq.push(seq[seq.length - 1] + seq[seq.length - 2]); rule = "each is the two before it, added"; }
  else if (kind === 4) { const k = 1 + cgRnd(4); let v = 1 + cgRnd(12), d = 1 + cgRnd(5); for (let i = 0; i < 6; i++) { seq.push(v); v += d; d += k; } rule = "the step grows by " + k; }
  else { const d = 3 + cgRnd(9), a = d * 6 + 1 + cgRnd(40); for (let i = 0; i < 6; i++) seq.push(a - d * i); rule = "take " + d + " away each time"; }
  const shown = seq.slice(0, 5).join(", ");
  return { game: "next", name: "What Comes Next", how: "Type the next number", text: shown + ", ?", answer: String(seq[5]), show: seq[5] + " (" + rule + ")", seq, rule };
}
// (Higher or Lower: a number from 1 to 100 to find; each guess narrows where it can be)
function cgHilo() {
  const max = 100, n = 1 + cgRnd(max);
  return { game: "hilo", name: "Higher or Lower", how: "Guess the number, 1 to " + max, answer: String(n), secret: n, show: "It was " + n, view: { lo: 1, hi: max, min: 1, max, last: null }, foot: "Each guess narrows it down" };
}
// (a message in it: a number that can still be it; what came of it)
function cgHiloSay(r, user, said) {
  if (!/^\d{1,4}$/.test(said)) return "";
  const n = Number(said), v = r.view;
  if (n < v.lo || n > v.hi) return "";
  if (n === r.secret) return "win";
  const way = n < r.secret ? "higher" : "lower";
  r.view = Object.assign({}, v, way === "higher" ? { lo: n + 1 } : { hi: n - 1 }, { last: { user, n, way } });
  r.foot = user + " said " + n + ": it's " + way;
  return "changed";
}
// (Quick Count: circles, squares and triangles scattered about, and one kind to count. One guess each)
function cgCount() {
  const SHAPES = ["circle", "square", "triangle"], ask = SHAPES[cgRnd(3)];
  let dots, n;
  do {
    // (a grid of nine by three; some of its cells filled, each shape nudged about inside its own, never onto a neighbour)
    const cells = cgShuffle(Array.from({ length: 27 }, (_, i) => i)).slice(0, 12 + cgRnd(10));
    dots = cells.map((c) => [Math.round((((c % 9) + 0.3 + Math.random() * 0.4) / 9) * 1000) / 10, Math.round(((Math.floor(c / 9) + 0.3 + Math.random() * 0.4) / 3) * 1000) / 10, SHAPES[cgRnd(3)][0], cgRnd(2)]);
    n = dots.filter((d) => d[2] === ask[0]).length;
  } while (n < 3);
  return { game: "count", name: "Quick Count", how: "How many " + ask + "s?", answer: String(n), show: n + " " + ask + "s", view: { dots, ask }, said: new Set(), foot: "One guess each" };
}
// (Trivia: a question and four answers, from the Open Trivia Database. Is one short enough to fit the widget?)
function cgTriviaOk(q) {
  const all = [q.right].concat(q.wrong || []);
  return !!q.question && q.question.length <= 130 && all.length === 4 && all.every((a) => a && a.length <= 34) && new Set(all.map((a) => a.toLowerCase())).size === 4;
}
// (its round: the four answers mixed; which one's right kept here, never sent to the widget)
function cgTriviaMake(q) {
  const opts = cgShuffle([q.right].concat(q.wrong)), right = opts.indexOf(q.right), answer = "ABCD"[right] + ": " + q.right;
  return { game: "trivia", name: "Trivia", how: "Type A, B, C or D", answer, show: answer, right, view: { q: q.question, opts, cat: q.category || "", gone: [] }, said: new Set(), foot: "One guess each", credit: "Question from the Open Trivia Database" };
}
// (a message in it: a letter, or an answer's own words; one guess each)
function cgTriviaSay(r, user, said) {
  const who = String(user).toLowerCase();
  const i = /^[a-d]$/.test(said) ? "abcd".indexOf(said) : r.view.opts.findIndex((o) => o.toLowerCase() === said);
  if (i < 0 || r.said.has(who) || r.view.gone.includes(i)) return "";
  r.said.add(who);
  return i === r.right ? "win" : "";
}
// (halfway: two of the wrong answers go)
function cgTriviaHalve(r) {
  const wrong = cgShuffle([0, 1, 2, 3].filter((i) => i !== r.right)).slice(0, 2);
  r.view = Object.assign({}, r.view, { gone: wrong });
  r.foot = "Two wrong answers are gone";
}
// (questions fetched a batch at a time and kept for the rounds to come; the ones too long for the widget left out.
// Nothing about you or your chat is sent)
function cgTriviaFill() {
  const lvl = String(S().gamesTriviaLevel || "any");
  if (lvl !== cg.qsLevel) { cg.qs = []; cg.qsLevel = lvl; }
  if (cg.qs.length >= 3) return Promise.resolve();
  if (cg.filling) return cg.filling;
  cg.filling = (async () => {
    try {
      const r = await OmniPulse.fetch("https://opentdb.com/api.php?amount=20&type=multiple&encode=url3986" + (["easy", "medium", "hard"].includes(lvl) ? "&difficulty=" + lvl : ""));
      const d = (x) => { try { return decodeURIComponent(String(x || "")).trim(); } catch (e) { return ""; } };
      for (const q of r.ok ? (await r.json()).results || [] : []) {
        const x = { question: d(q.question), right: d(q.correct_answer), wrong: (q.incorrect_answers || []).map(d), category: d(q.category) };
        if (cgTriviaOk(x)) cg.qs.push(x);
      }
    } catch (e) {}
    cg.filling = null;
  })();
  return cg.filling;
}
function cgTrivia() {
  const q = cg.qs.shift();
  if (cg.qs.length < 3) setTimeout(cgTriviaFill, 6000);
  return cgTriviaMake(q);
}
// (Longest Word: nine letters with a real word of six to eight hidden in them, so there's always one to find; the
// rest filled in so there are three vowels at least)
function cgLetters() {
  const all = cgPool().filter((w) => w.length >= 6 && w.length <= 8), pool = all.length ? all : ["streams"];
  let seed;
  do { seed = pool[cgRnd(pool.length)]; } while (pool.length > 1 && seed === cg.last);
  cg.last = seed;
  const V = "aaaeeeeiiioou", C = "bcddfghlllmnnnprrrssstttwy";
  const tiles = seed.split("");
  while (tiles.length < 9) {
    const vowels = tiles.filter((c) => "aeiou".includes(c)).length;
    const from = vowels < 3 ? V : vowels >= 4 ? C : cgRnd(2) ? V : C;
    tiles.push(from[cgRnd(from.length)]);
  }
  return { game: "letters", name: "Longest Word", how: "Type the longest word you can make", tiles: cgShuffle(tiles).map((c) => c.toUpperCase()), seed, show: seed.toUpperCase(), tried: new Set(), waiting: 0 };
}
// (a word made of the tiles, each one used once at most)
function cgFits(word, tiles) {
  const left = tiles.map((t) => String(t).toLowerCase());
  for (const c of String(word)) { const i = left.indexOf(c); if (i < 0) return false; left.splice(i, 1); }
  return true;
}
// (is it a real word? The game's own words and yours are. Any other is asked of a free dictionary online: only the
// word is sent, never who typed it, and what comes back is kept. No answer at all (no internet): not known, and
// it can be asked again)
const cgKnown = new Map();
async function cgLookup(word) {
  if (cgPool().includes(word)) return true;
  if (cgKnown.has(word)) return cgKnown.get(word);
  let ok = null;
  try {
    const r = await OmniPulse.fetch("https://api.dictionaryapi.dev/api/v2/entries/en/" + encodeURIComponent(word));
    if (r.status === 200) ok = true;
    else if (r.status === 404) ok = false;
  } catch (e) {}
  if (ok === null) {
    // (the first isn't answering: a second, which must have the word itself, with a meaning, and not as a name)
    try {
      const r = await OmniPulse.fetch("https://api.datamuse.com/words?max=1&md=dp&sp=" + encodeURIComponent(word));
      if (r.status === 200) { const hit = ((await r.json()) || [])[0]; ok = !!(hit && hit.word === word && (hit.defs || []).length && !(hit.tags || []).includes("prop")); }
    } catch (e) {}
  }
  if (ok !== null) { if (cgKnown.size > 5000) cgKnown.clear(); cgKnown.set(word, ok); }
  return ok;
}
// (which games a break plays: the ones switched on; none: Unscramble)
// (Chat Pinball and Bumper Rally as rounds: played on their own pages (on the Chat Games stage, and their own
// sources), started by telling the app, and over when the page says so: the pinball game ended (the player who
// flipped the most wins the round), the race won, or nobody joined. Long rounds, so they start switched off)
function cgPinball() { return { game: "pinball", name: "Chat Pinball", how: "Every message flips a flipper. Everyone who plays shares the score.", big: true, show: "" }; }
function cgRally() { return { game: "rally", name: "Bumper Rally", how: "Join the race with the command on screen, then boost when the window opens.", big: true, show: "" }; }
// (Plunge It! and Pancake Tower: played on their own pages too (/plunge, /pancake), always as rounds)
function cgPlunge() { return { game: "plunge", name: "Plunge It!", how: "Chat is the plunger. Match the force on screen: GENTLE, STEADY or HARD.", big: true, show: "" }; }
function cgPancake() { return { game: "pancake", name: "Pancake Tower", how: "Type join to play. On your turn, type drop to drop a pancake on the stack. Don't tumble it.", big: true, show: "" }; }
// (the most a big round can take: past it, it's stopped and the break goes on)
const CG_BIG_MS = { pinball: 8 * 60000, rally: 5 * 60000, plunge: 4 * 60000, pancake: 8 * 60000 };
const CG_GAMES = [
  ["unscramble", "Unscramble", "gamesUnscramble", cgWord], ["letters", "Longest Word", "gamesLetters", cgLetters], ["missing", "Missing Letters", "gamesMissing", cgMissing],
  ["vowels", "Missing Vowels", "gamesVowels", cgVowels], ["type", "Typing Race", "gamesType", cgType], ["numbers", "Numbers Game", "gamesNumbers", cgNumbers],
  ["maths", "Quick Maths", "gamesMaths", cgMaths], ["next", "What Comes Next", "gamesNext", cgNext], ["hilo", "Higher or Lower", "gamesHilo", cgHilo], ["count", "Quick Count", "gamesCount", cgCount],
  ["trivia", "Trivia", "gamesTrivia", cgTrivia], ["pinball", "Chat Pinball", "gamesPinball", cgPinball, false], ["rally", "Bumper Rally", "gamesRally", cgRally, false],
  ["plunge", "Plunge It!", "gamesPlunge", cgPlunge, false], ["pancake", "Pancake Tower", "gamesPancake", cgPancake, false],
];
// (a game's switch: on unless set, or off unless set for the long ones)
const cgOn = (g) => yes(S()[g[2]] === undefined ? g[4] !== false : S()[g[2]]);
function cgKinds() { const k = CG_GAMES.filter(cgOn).map((g) => g[0]); return k.length ? k : ["unscramble"]; }
const cgShuffled = () => String(S().gamesOrder || "shuffle") === "shuffle";
// (the next game: in turn, or shuffled: every switched-on game once, in a mixed order, before any comes round
// again, and never the same one twice running)
function cgNextKind() {
  const kinds = cgKinds();
  if (!cgShuffled() || kinds.length < 2) return kinds[cg.n % kinds.length];
  cg.bag = cg.bag.filter((k) => kinds.includes(k));
  // (the one just played is next, as when you tried it by hand meanwhile: it goes to the back; it's all that's left: a new mix)
  if (cg.bag.length < 2 && cg.bag[0] === cg.lastKind) cg.bag = [];
  if (!cg.bag.length) cg.bag = cgShuffle(kinds.slice());
  if (cg.bag[0] === cg.lastKind) cg.bag.push(cg.bag.shift());
  return cg.bag.shift();
}
// (the wheel: before a shuffled round, the switched-on games on a wheel that spins and lands on the next one; then
// its round starts. Not shuffled, the wheel off, or one game only: straight to the round)
const CG_SPIN = 4200, CG_LAND = 2000;
// (what the games say in chat: "all" each round and its result, "wins" one line when someone wins, "none"
// nothing, so they're on screen only. Not chosen yet: as the old Say Rounds in Chat switch was)
function cgTalk() { const t = String(S().gamesTalk || ""); return ["all", "wins", "none"].includes(t) ? t : funOn("gamesChat") ? "all" : "none"; }
// (Always On: a break that starts by itself and carries on for as long as its switch is on. Switched off, the
// break it started stops)
// (when they run: all the time, while one scene's live, or when you start them. Not picked yet: as the old
// Always On switch was)
function cgWhen() { const w = String(S().gamesWhen || ""); return ["always", "scene", "hand"].includes(w) ? w : yes(S().gamesAlways) ? "always" : "hand"; }
// (the break scene: games start as it goes live in OBS, Streamlabs Desktop or Meld Studio, and stop once it's left.
// Acted on only when that changes, so a break you've stopped or started by hand on the way stays as you left it.
// While it isn't live its source shows a made-up game, to place it by: from a few seconds after it's left, with the
// change of scene over, till the moment it's live again)
let cgSceneNow = "", cgSceneWas = "", cgSceneT = null;
function cgSceneIs(name) { cgSceneNow = String(name || ""); cgScene(); }
function cgScene() {
  const want = cgWhen() === "scene" && cgLive() ? String(S().gamesScene || "").trim() : "";
  const here = !!want && !!cgSceneNow && (same(cgSceneNow, want) || ovIs(cgSceneNow, want));
  const key = want + "|" + here + "|" + !!cgSceneNow;
  if (key === cgSceneWas) return;
  cgSceneWas = key;
  clearTimeout(cgSceneT);
  if (here) {
    cg.sample = false;
    if (!cg.on) { cg.byScene = true; cgBreak(true); } else suitePush();
    return;
  }
  cgSceneT = setTimeout(() => {
    if (cg.on && cg.byScene) cgBreak(false);
    cg.sample = !!want;
    suitePush();
  }, 2500);
}
function cgAlways() {
  cgScene();
  const want = cgWhen() === "always" && cgLive();
  if (want && !cg.on) { cg.always = true; cgBreak(true); }
  else if (!want && cg.on && cg.always) { cg.always = false; cgBreak(false, true); }
}
setInterval(() => { try { cgAlways(); } catch (e) {} }, 4000);
// (the Up Next screen: before each round, the game's name, its rules (yours, or the game's own) and a countdown,
// for as long as it's set to (Off: straight in). Its animation is the page's: Slide, Zoom, Flip, Glitch or Typewriter)
const CG_RULES = {
  unscramble: "The letters of a word, mixed up. Type the word in chat. The first right answer wins. Halfway through, you get its first letter.",
  letters: "Nine letters. Type the longest real word you can make from them, using each letter once. The longest word when time runs out wins.",
  missing: "A hidden word. Type one letter at a time, or the whole word. Six wrong letters and it's over.",
  vowels: "A word with its vowels taken out. Type the whole word. Halfway through, one vowel comes back.",
  type: "Words appear on screen. Type them exactly. The first to get them right wins.",
  numbers: "Six numbers and a target. Type a sum that makes the target, like (100 + 4) x 7 - 3, using each number once at most. Closest wins.",
  maths: "A sum on screen. Type the answer. The fastest right answer wins.",
  next: "Five numbers that follow a rule. Type the sixth.",
  hilo: "A hidden number from 1 to 100. Guess it. Each guess shows everyone whether it's higher or lower.",
  count: "Shapes on screen. Count the kind asked for. One guess each.",
  trivia: "A question and four answers. Type A, B, C or D. One guess each. Halfway through, two wrong answers go.",
  pinball: "Every message flips a flipper, left or right. Type !nudge to shake the table, but not too often. Everyone who plays shares the score.",
  rally: "Type the join command on screen to race. When the boost window opens, type the boost command. First over the line wins.",
  plunge: "Chat is the plunger. Every 5 seconds it plunges, as hard as chat is busy. The screen says how hard the next plunge should be: GENTLE (only a few messages), STEADY (chat like normal) or HARD (spam it). Too hard when it wants gentle and it splashes. Three splashes floods it. Clear the clog in time and everyone who plunged wins.",
  pancake: "Type join to play. Players take turns: a pancake swings over the stack on a pan, and you type drop to let it go. The pan swings wider the taller the stack gets, and luck decides how each one lands. Subs pour syrup on it: sticky pancakes slide less and hold on longer. Whoever tumbles the tower gets nothing, and everyone else shares the winnings.",
};
// (each game's title: yours, or its own name. It's the Chat Games screen's title while that game's on, and its
// name on the card, the wheel and the Up Next screen)
const cgTitle = (kind) => String(S()["gamesTitle_" + kind] || "").trim().slice(0, 40) || (CG_GAMES.find((g) => g[0] === kind) || CG_GAMES[0])[1];
const cgRules = (kind) => String(S()["gamesRules_" + kind] || "").trim().slice(0, 400) || CG_RULES[kind] || "";
function cgIntro(kind) {
  const secs = Math.max(0, Math.min(30, num(S().gamesIntro === undefined ? 8 : S().gamesIntro)));
  if (!secs || cg.round) return cgStart(kind);
  cg.spins++;
  const anim = ["slide", "zoom", "flip", "glitch", "type"].includes(String(S().gamesIntroAnim)) ? String(S().gamesIntroAnim) : "slide";
  cg.intro = { kind, name: cgTitle(kind), rules: cgRules(kind), at: Date.now(), ms: secs * 1000, anim, n: cg.spins };
  cg.pick = null; cg.done = null; cg.next = 0;
  // (Trivia's questions asked for meanwhile, so it starts on time)
  if (kind === "trivia") cgTriviaFill();
  clearTimeout(cg.t);
  cg.t = setTimeout(() => { cg.intro = null; cgStart(kind); }, secs * 1000);
  suitePush();
}
function cgSpin(force) {
  if (cg.round || cg.pick || cg.intro) return;
  const kinds = cgKinds(), kind = cgNextKind();
  if (kinds.length < 2 || (!force && (!cgShuffled() || !funOn("gamesWheel")))) return cgIntro(kind);
  if (kind === "trivia") cgTriviaFill();
  cg.spins++;
  cg.pick = { names: kinds.map(cgTitle), to: kinds.indexOf(kind), at: Date.now(), ms: CG_SPIN, n: cg.spins };
  cg.done = null; cg.next = 0;
  clearTimeout(cg.t);
  cg.t = setTimeout(() => { cg.pick = null; cgIntro(kind); }, CG_SPIN + CG_LAND);
  suitePush();
}
// (what chat's told when a round starts. The Typing Race's words aren't said: they could be copied from chat)
function cgSay(r, secs) {
  switch (r.game) {
    case "unscramble": return "Unscramble: " + r.tiles.join(" ") + ". First to type the word wins!";
    case "letters": return "Longest Word: " + r.tiles.join(" ") + ". The longest real word in " + secs + " seconds wins!";
    case "missing": return "Missing Letters: a word of " + r.answer.length + " letters. Type one letter at a time, or the whole word!";
    case "vowels": return "Missing Vowels: " + r.tiles.map((t) => t || "_").join(" ") + ". First to type the word wins!";
    case "type": return "Typing Race: type the words on screen. First wins!";
    case "numbers": return "Numbers Game: make " + r.target + " from " + r.tiles.join(", ") + " with + - x /. Closest in " + secs + " seconds wins!";
    case "next": return "What Comes Next: " + r.text + " First right answer wins!";
    case "hilo": return "Higher or Lower: guess the number, from 1 to " + r.view.max + ". Each guess narrows it down!";
    case "trivia": return "Trivia: " + r.view.q + " " + r.view.opts.map((o, i) => "ABCD"[i] + ": " + o).join(", ") + ". One guess each!";
    case "count": return "Quick Count: " + r.how.toLowerCase() + " Look at the stream. One guess each!";
    case "pinball": return "Chat Pinball! Every message flips a flipper, and everyone who plays shares the score.";
    case "rally": return "Bumper Rally! Join the race with the command on screen.";
    case "plunge": return "Plunge It! Chat is the plunger: match the force on screen, GENTLE, STEADY or HARD.";
    case "pancake": return "Pancake Tower! Type join to play. On your turn, type drop to drop a pancake on the stack. Whoever tumbles it gets nothing; everyone else shares the winnings.";
    default: return "Quick Maths: " + r.text + " = ? First right answer wins!";
  }
}
function cgStart(kind) {
  if (cg.round) return;
  clearTimeout(cg.t); clearTimeout(cg.hintT);
  const g = kind || cgNextKind();
  if (g === "trivia" && !cg.qs.length) {
    if (cg.asking) return;
    cg.asking = true;
    cgTriviaFill().then(() => {
      cg.asking = false;
      if (cg.round) return;
      const other = cgKinds().filter((k) => k !== "trivia");
      cgStart(cg.qs.length ? "trivia" : other.length ? other[cgRnd(other.length)] : "unscramble");
    });
    return;
  }
  const r = (CG_GAMES.find((x) => x[0] === g) || CG_GAMES[0])[3]();
  cg.pick = null; cg.intro = null; cg.lastKind = r.game;
  const secs = cgNum("gamesSecs", 45, 15, 180);
  cg.n++; cg.done = null; cg.next = 0;
  cg.round = Object.assign(r, { name: cgTitle(r.game), n: cg.n, secs, endsAt: Date.now() + secs * 1000 });
  if (cgTalk() === "all") reply(null, cgSay(r, secs), "all");
  // (a big one: its page told to start it; its end comes from the page, or the most it can take)
  if (r.big) {
    const ms = CG_BIG_MS[r.game] || 300000;
    r.secs = Math.round(ms / 1000); r.endsAt = Date.now() + ms;
    OmniPulse.app.gamePoke({ game: r.game, what: "round" }).catch(() => {});
    cg.t = setTimeout(() => { OmniPulse.app.gamePoke({ game: r.game, what: "stop" }).catch(() => {}); cgEnd(""); }, ms);
    suitePush();
    return;
  }
  cg.t = setTimeout(() => cgEnd(""), secs * 1000);
  // (Unscramble, halfway: its first letter given)
  if (r.game === "unscramble") cg.hintT = setTimeout(() => { if (cg.round === r) { r.hint = "It starts with " + r.show[0]; suitePush(); } }, secs * 500);
  // (Trivia, halfway: two wrong answers taken away)
  if (r.game === "trivia") cg.hintT = setTimeout(() => { if (cg.round === r) { cgTriviaHalve(r); r.rev = (r.rev || 0) + 1; suitePush(); } }, secs * 500);
  // (Missing Vowels, halfway: its first vowel put back)
  if (r.game === "vowels") cg.hintT = setTimeout(() => { if (cg.round === r) { const i = r.tiles.indexOf(""); if (i >= 0) { r.tiles[i] = r.answer[i].toUpperCase(); r.rev = (r.rev || 0) + 1; suitePush(); } } }, secs * 500);
  suitePush();
}
// (a round over: won, or out of time; the Numbers Game's closest wins then. In a break, the next one follows)
function cgEnd(winner) {
  const r = cg.round;
  if (!r) return;
  // (Longest Word, out of time while a word's still being looked up: a moment more, once, for its answer)
  if (!winner && r.game === "letters" && r.waiting > 0 && !r.held) { r.held = true; clearTimeout(cg.t); cg.t = setTimeout(() => cgEnd(""), 2500); return; }
  clearTimeout(cg.t); clearTimeout(cg.hintT);
  cg.round = null;
  const exact = r.game !== "numbers" || (r.best && r.best.off === 0);
  if (!winner && (r.game === "numbers" || r.game === "letters") && r.best) winner = r.best.user;
  // (Longest Word says its own: who won and with how many letters; a longer one there was, shown with it)
  const head = r.game === "letters" ? (winner ? winner + " wins with " + r.best.len + " letters!" : "Time's up!") : r.out ? "Out of tries!"
    : r.game === "pinball" ? (winner ? winner + " flipped the most!" : "Game over!") : r.game === "rally" ? (winner ? winner + " won the race!" : "No race this time.") : r.head || "";
  const prize = winner && yes(S().pointsOn) && !channelMode() ? cgNum("gamesPrize", 25, 0, 1000000) : 0;
  if (winner) { cg.scores[winner] = (cg.scores[winner] || 0) + 1; if (prize) addPoints(winner, prize); }
  const answer = r.game === "numbers" ? (r.best && r.best.off === 0 ? r.best.text + " = " + r.target : "One way: " + r.way)
    : r.game === "letters" ? (r.best ? r.best.word.toUpperCase() + (r.best.len < r.seed.length ? " (longer: " + r.show + ")" : "") : "One word: " + r.show)
    : r.show;
  cg.done = { game: r.game, name: r.name, winner: winner || "", exact: !!exact, off: (r.best && r.best.off) || 0, head, answer, prize, credit: r.credit || "", at: Date.now(), n: r.n };
  const talk = cgTalk();
  if (talk === "all") reply(null, (head ? head + " " : winner ? (exact ? winner + " got it! " : winner + " was closest, " + r.best.off + " away. ") : "Time's up! ") + answer + (prize ? " (+" + prize + " " + pointsName() + ")" : ""), "all");
  else if (talk === "wins" && winner) reply(null, winner + " won " + r.name + "!" + (prize ? " (+" + prize + " " + pointsName() + ")" : ""), "all");
  if (winner) fire("gamewon", { user: winner, amount: String(prize), message: r.name, rawInput: answer, platform: "all", replay: true });
  if (cg.on) { const gap = cgNum("gamesGap", 15, 5, 300); cg.next = Date.now() + gap * 1000; cg.t = setTimeout(() => cgSpin(), gap * 1000); }
  suitePush();
  // (said again when the result's few seconds are up, so a page that has only just opened has the time right)
  clearTimeout(cg.doneT); cg.doneT = setTimeout(suitePush, 9100);
}
// (a break: rounds one after another until it's stopped; its wins counted from its start)
function cgBreak(on, quiet) {
  on = on === undefined ? !cg.on : !!on;
  // (Always On: they don't stop till that's switched off)
  if (!on && !quiet && cgWhen() === "always" && cgLive()) return "Games are set to run all the time. Change When They Run in Settings > Streaming > Suite > Games to stop them.";
  if (on === cg.on) return on ? "A break's running already." : "No break's running.";
  if (on && !cgLive()) return "Chat Games is switched off. Switch it on in the Suite's Widgets first.";
  cg.on = on;
  if (on) {
    cg.scores = {};
    if (!cg.round) cgSpin();
    return "A break's started: games run until you stop it.";
  }
  cg.byScene = false;
  clearTimeout(cg.t); clearTimeout(cg.hintT);
  if (cg.round && cg.round.big) OmniPulse.app.gamePoke({ game: cg.round.game, what: "stop" }).catch(() => {});
  cg.round = null; cg.done = null; cg.next = 0; cg.pick = null; cg.intro = null; cg.asking = false;
  const top = Object.entries(cg.scores).sort((a, b) => b[1] - a[1])[0];
  if (!quiet && cgTalk() !== "none") reply(null, "The break's over. Thanks for playing!" + (top ? " Most wins: " + top[0] + " (" + top[1] + ")." : ""), "all");
  suitePush();
  return "The break's stopped.";
}
function cgChat(user, text, platform, isMod, id) {
  const said = text.trim().toLowerCase();
  // (the break's command: yours and your mods'; it starts one, or stops the one running)
  const cmd = String(S().gamesCommand === undefined ? "!break" : S().gamesCommand).trim().toLowerCase();
  if (cmd && said === cmd) { if (isMod) reply(id, cgBreak(), platform); return; }
  const r = cg.round;
  // (Chat Pinball and Bumper Rally read chat on their own pages)
  if (!r || r.big || !cgLive() || said.startsWith("!")) return;
  if (r.game === "unscramble") {
    // (the word, or another real one made of the same letters)
    if (said === r.answer || (said.length === r.answer.length && said !== r.tiles.join("").toLowerCase() && cgSorted(said) === cgSorted(r.answer) && cgPool().includes(said))) { r.show = said.toUpperCase(); cgEnd(user); }
  } else if (r.game === "maths") {
    if (said.replace(/\s/g, "") === r.answer) cgEnd(user);
  } else if (r.game === "next" || r.game === "type") {
    if (said.replace(/\s+/g, " ") === r.answer) cgEnd(user);
  } else if (r.game === "vowels") {
    if (cgVowelsFit(r, said)) { r.show = said.toUpperCase(); cgEnd(user); }
  } else if (r.game === "missing" || r.game === "hilo") {
    const got = r.game === "missing" ? cgMissingSay(r, user, said) : cgHiloSay(r, user, said);
    if (got === "win") cgEnd(user);
    else if (got === "out") { r.out = true; cgEnd(""); }
    else if (got === "changed") { r.rev = (r.rev || 0) + 1; suitePush(); }
  } else if (r.game === "trivia") {
    if (cgTriviaSay(r, user, said) === "win") cgEnd(user);
  } else if (r.game === "count") {
    // (one guess each)
    const who = String(user).toLowerCase();
    if (!/^\d{1,3}$/.test(said) || r.said.has(who)) return;
    r.said.add(who);
    if (said === r.answer) cgEnd(user);
  } else if (r.game === "letters") {
    // (one word, made of the tiles, longer than the longest so far, and not asked about already this round)
    if (r.held || !/^[a-z]{3,9}$/.test(said) || said.length <= (r.best ? r.best.len : 2) || r.tried.has(said) || !cgFits(said, r.tiles)) return;
    r.tried.add(said);
    const at = Date.now();
    r.waiting++;
    cgLookup(said).then((ok) => {
      r.waiting--;
      if (ok === null) r.tried.delete(said);
      if (cg.round !== r) return;
      // (the longest wins; two the same length: whoever typed theirs first. All nine letters: won at once)
      if (ok && !(r.best && (said.length < r.best.len || (said.length === r.best.len && at >= r.best.at)))) {
        r.best = { user, len: said.length, word: said, at };
        if (said.length === r.tiles.length) return cgEnd(user);
        if (!r.held) suitePush();
      }
      if (r.held && r.waiting <= 0) cgEnd("");
    });
  } else {
    const got = cgCalc(text, r.tiles);
    if (!got) return;
    const off = Math.abs(r.target - got.value);
    if (!r.best || off < r.best.off) { r.best = { user, off, text: got.text }; if (off === 0) cgEnd(user); else suitePush(); }
  }
}
// (what the widget's told: never the answer while the round's on)
function cgState() {
  const r = cg.round;
  return {
    on: cgLive(), brk: cg.on, sample: !!cg.sample && !cg.on, scene: cgWhen() === "scene" ? String(S().gamesScene || "") : "", now: Date.now(), next: cg.next, done: cg.done, pick: cg.pick, intro: cg.intro,
    round: r ? { game: r.game, name: r.name, how: r.how, big: !!r.big, tiles: r.tiles, target: r.target || 0, text: r.text || "", hint: r.hint || "", best: r.best ? { user: r.best.user, off: r.best.off || 0, len: r.best.len || 0 } : null, secs: r.secs, endsAt: r.endsAt, n: r.n, view: r.view || null, foot: r.foot || "", rev: r.rev || 0 } : null,
    scores: Object.entries(cg.scores).sort((a, b) => b[1] - a[1]).slice(0, 5),
    // (the full-screen page's own look: /games/full)
    titles: Object.fromEntries(CG_GAMES.map((g) => [g[0], cgTitle(g[0])])),
    // (Plunge It! and Pancake Tower's own settings, read by their pages)
    play: { plunge: { clog: String(S().gamesPlungeClog || "random") }, pancake: { syrup: S().gamesPancakeSyrup !== false } },
    full: { look: String(S().gamesFullLook || "theme"), bg: String(S().gamesFullBg || "glow"), title: String(S().gamesFullTitle ?? ""), board: S().gamesFullBoard !== false, how: S().gamesFullHow !== false, idle: String(S().gamesFullIdle || "card"), idleText: String(S().gamesFullIdleText || "Back soon. Chat games start here on the next break."), size: String(S().gamesFullSize || "m"), top: S().gamesFullTop !== false },
    cmd: String(S().gamesCommand || "!break"),
  };
}

// (the meter: chat and what happens fill it; each level reached, said and celebrated, and actions run)
function hypeAdd(n, user, platform) {
  if (!hypeLive() || n <= 0) return;
  if (trainMode()) return trainAdd(n, user, platform);
  fun.hype += n;
  raceAdd(fun.plat, n, platform);
  const lvl = Math.floor(fun.hype / hypeStep());
  if (lvl > fun.level) {
    fun.level = lvl;
    fun.levelAt = Date.now();
    fun.burst++;
    if (funOn("hypeChat")) reply(null, String(S().hypeMessage || "Hype level {level}! 🔥").replace(/\{level\}/g, String(lvl)), "all");
    fire("hypelevel", { user: "", amount: String(lvl), message: "", rawInput: "", platform: "all", replay: true });
  }
  suitePush();
}
// (a message: a little each, at most once every 10 s per viewer, so one can't fill it alone)
function funChat(user, platform) {
  const k = String(user || "").toLowerCase();
  if (trainMode()) return;
  if (!fun.chatAt[k] || Date.now() - fun.chatAt[k] > 10000) { fun.chatAt[k] = Date.now(); hypeAdd(Math.max(0, num(S().hypeChatPts) || 2), "", platform); }
}
// (and it cools, slowly: a level's lost again only once it's well under it)
setInterval(() => {
  if (fun.hype <= 0 || trainMode()) return;
  const step = hypeStep();
  const was = fun.hype;
  fun.hype = Math.max(0, fun.hype - step * Math.max(0, num(S().hypeCool) || 2) / 100);
  // (each platform's share cooling with it)
  for (const p of Object.keys(fun.plat)) fun.plat[p] = was > 0 ? fun.plat[p] * fun.hype / was : 0;
  const lvl = Math.floor(fun.hype / step);
  if (lvl < fun.level) fun.level = lvl;
  suitePush();
}, 5000);

// (vote skip: each viewer once a song; enough of them, and it's skipped)
function voteSkip(user, id, platform) {
  const x = S();
  const k = String(user || "").toLowerCase();
  if (fun.votes.has(k)) return reply(id, "@" + user + " you've voted to skip this one already.", platform);
  fun.votes.add(k);
  const need = Math.max(1, num(x.skipVotes) || 5);
  if (fun.votes.size >= need) {
    fun.votes.clear();
    OmniPulse.app.control("next").catch(() => {});
    reply(null, "Chat voted: skipped. ⏭", "all");
    fire("voteskip", { user, amount: String(need), message: fun.song, rawInput: fun.song, platform: "all", replay: true });
  } else reply(id, "@" + user + " voted to skip (" + fun.votes.size + "/" + need + ").", platform);
  suitePush();
}

// (the wheel: its prizes, one picked; shown spinning, then said, and the actions waiting for it run with %prize%)
// (the prizes, each with its chance: "Nothing! x3" is three times as likely as one without)
function wheelList() {
  return String(S().wheelPrizes || "A shoutout | 100 points | Pick the next song | Nothing! | Hydrate").split("|").map((p) => p.trim()).filter(Boolean).slice(0, 16)
    .map((p) => { const m = /^(.*?)\s+[x\u00d7](\d{1,2})$/i.exec(p); return m ? { name: m[1].trim(), w: Math.max(1, Math.min(20, Number(m[2]))) } : { name: p, w: 1 }; });
}
function wheelPrizes() { return wheelList().map((p) => p.name); }
function wheelSecs() { return Math.max(3, Math.min(12, num(S().wheelSecs) || 6)); }
async function wheelSpin(user, id, platform, free) {
  const x = S(), k = String(user || "").toLowerCase();
  const prizes = wheelPrizes();
  if (prizes.length < 2) return reply(id, "The wheel needs two prizes at least (in the Suite's Spin the Wheel).", platform);
  if (fun.wheel && Date.now() - fun.wheel.at < 9000) return reply(id, "@" + user + " the wheel's still spinning.", platform);
  if (!free) {
    const wait = Math.max(0, num(x.wheelCooldown)) * 1000;
    if (wait && fun.spunAt[k] && Date.now() - fun.spunAt[k] < wait) return reply(id, "@" + user + " you can spin again in " + Math.ceil((wait - (Date.now() - fun.spunAt[k])) / 1000) + " s.", platform);
    if (channelMode() && num(x.wheelCost) > 0 && (x.wheelRewardTwitch || x.wheelRewardKick)) return reply(id, "@" + user + " to spin, redeem Spin the Wheel with your channel points.", platform);
    const cost = Math.max(0, num(x.wheelCost));
    if (cost && yes(x.pointsOn) && !channelMode()) {
      if (pointsOf(user) < cost) return reply(id, "@" + user + " a spin costs " + cost + " " + pointsName() + ".", platform);
      addPoints(user, -cost);
    }
    fun.spunAt[k] = Date.now();
  }
  // (by their chances)
  const list = wheelList(), total = list.reduce((a, p) => a + p.w, 0);
  let r = Math.random() * total, pick = 0;
  while (pick < list.length - 1 && r >= list[pick].w) { r -= list[pick].w; pick++; }
  fun.wheel = { prizes, pick, user, at: Date.now() };
  suitePush();
  // (said once the wheel's stopped, as the page has it spin)
  setTimeout(() => {
    const prize = prizes[pick];
    if (funOn("wheelChat")) reply(null, String(x.wheelMessage || "{user} spun the wheel: {prize}!").replace(/\{user\}/g, user || "The wheel").replace(/\{prize\}/g, prize), platform || "all");
    fire("wheel", { user: user || "", amount: String(pick + 1), message: prize, rawInput: prize, prize, platform: platform || "all", replay: true });
  }, wheelSecs() * 1000 + 500);
}

// (Name That Tune: chat guesses what's playing. Its name and artist are hidden from the Stream Widget, a hint
// shows more of the name as time goes, and the first to type the name or the artist wins points)
let tune = null;
function tuneClean(t) { return String(t || "").replace(/\s*[\(\[][^\)\]]*[\)\]]/g, "").replace(/\s+(feat\.?|ft\.?|featuring)\s.*$/i, "").replace(/\s+-\s+.*$/, "").trim(); }
function tuneHint(title, shown) {
  // (letters hidden, some shown: the first of each word first, then others, as the round goes on)
  const chars = Array.from(title);
  const letters = chars.map((c, i) => (/[a-z0-9]/i.test(c) ? i : -1)).filter((i) => i >= 0);
  const firsts = letters.filter((i) => i === 0 || !/[a-z0-9]/i.test(chars[i - 1]));
  const order = firsts.concat(letters.filter((i) => !firsts.includes(i)).sort((a, b) => ((a * 7919) % 13) - ((b * 7919) % 13)));
  const keep = new Set(order.slice(0, Math.round(order.length * shown)));
  return chars.map((c, i) => (/[a-z0-9]/i.test(c) ? (keep.has(i) ? c : "_") : c)).join("");
}
function tunePush() {
  const now = Date.now();
  fun.tune = tune ? { on: true, hint: tuneHint(tune.title, tune.shown), endsAt: tune.endsAt, secs: tune.secs, now } : fun.tune && fun.tune.on ? Object.assign({}, fun.tune, { on: false }) : fun.tune;
  suitePush();
}
function tuneStart(user, id, platform) {
  const x = S();
  if (tune) return reply(id, "A round's on already: guess the song!", platform);
  if (!fun.title) return reply(id, "Play a song first, then start Name That Tune.", platform);
  const secs = Math.max(15, Math.min(300, num(x.tuneSecs) || 60));
  tune = { title: tuneClean(fun.title), artist: String(fun.artist || "").split(/,|&| x | and /i)[0].trim(), full: fun.title, by: fun.artist, secs, endsAt: Date.now() + secs * 1000, shown: 0, platform: platform || "all" };
  fun.tune = null;
  OmniPulse.app.tuneMask(true).catch(() => {});
  reply(null, String(x.tuneMessage || "🎵 Name That Tune! First to type the song's name or its artist wins {points} {pointsname}.").replace(/\{points\}/g, String(Math.max(0, num(x.tunePoints) || 100))).replace(/\{pointsname\}/g, pointsName()), "all");
  // (a little more of the name every so often; out of time, the answer)
  tune.tick = setInterval(() => {
    if (!tune) return;
    const left = tune.endsAt - Date.now();
    if (left <= 0) return tuneEnd(null);
    tune.shown = Math.min(0.6, (1 - left / (tune.secs * 1000)) * 0.75);
    tunePush();
  }, 5000);
  tunePush();
}
function tuneGuess(user, text) {
  if (!tune) return false;
  const g = loose(text);
  const hit = (a) => { const n = loose(a); return n.length >= 3 && g.includes(n); };
  if (hit(tune.title) || hit(tune.artist)) { tuneEnd(user); return true; }
  return false;
}
function tuneEnd(winner) {
  if (!tune) return;
  clearInterval(tune.tick);
  const t = tune;
  tune = null;
  OmniPulse.app.tuneMask(false).catch(() => {});
  const pts = Math.max(0, num(S().tunePoints) || 100);
  if (winner) {
    if (pts && yes(S().pointsOn)) addPoints(winner, pts);
    reply(null, "🎉 " + winner + " got it! It's " + t.full + (t.by ? " by " + t.by : "") + "." + (pts && yes(S().pointsOn) ? " +" + pts + " " + pointsName() : ""), "all");
    fire("tunewin", { user: winner, amount: String(pts), message: t.full, rawInput: t.full, platform: t.platform, replay: true });
  } else reply(null, "⏱ Nobody got it: it was " + t.full + (t.by ? " by " + t.by : "") + ".", "all");
  fun.tune = { on: false, winner: winner || "", title: t.full, artist: t.by || "", at: Date.now() };
  suitePush();
}

// (the leaderboard: the most points, from the points kept)
function leaders() {
  const names = new Set(Object.keys(S().points || {}).concat(Object.keys(S().spent || {})));
  return Array.from(names).map((k) => ({ user: k, points: rankScore(k) })).filter((x) => x.points > 0).sort((a, b) => b.points - a.points).slice(0, Math.min(10, Math.max(3, num(S().boardCount) || 5)));
}

// (the timer's command: start, pause, add or take away minutes, reset; moderators and you. And the fun's own:
// vote skip and the wheel)
async function suiteCommand(cmd, args, r, id, platform, user) {
  const x = S();
  if (smartCommand(cmd, !!r.mod)) return true;
  // (both off until they're switched on: neither takes a command you might already use)
  if (yes(x.skipOn) && cmd === String(x.skipCommand || "!skip").trim().toLowerCase()) { voteSkip(user, id, platform); return true; }
  if (yes(x.wheelOn) && cmd === String(x.wheelCommand || "!spin").trim().toLowerCase()) { await wheelSpin(user, id, platform, false); return true; }
  // (Name That Tune: started by you or a moderator, or anyone if it's set to)
  if (yes(x.tuneOn) && cmd === String(x.tuneCommand || "!tune").trim().toLowerCase()) {
    if (!r.mod && !yes(x.tuneAnyone)) return true;
    tuneStart(user, id, platform);
    return true;
  }
  // (the credits: rolled by you or a moderator)
  if (cmd === String(x.creditsCommand || "!credits").trim().toLowerCase()) {
    if (r.mod) creditsGo(String(x.creditsTitle || "Thanks for watching!"), 25);
    return true;
  }
  // (quotes: !quote and !addquote, unless one of your actions takes the command)
  if (await quoteCommand(cmd, args, r, id, platform, user)) return true;
  const c = String(S().timerCommand || "!timer").trim().toLowerCase();
  if (!c || cmd !== c) return false;
  if (!r.mod) return true;
  const [what, n] = String(args || "").toLowerCase().split(/\s+/);
  const t = suiteNow().timer;
  const said = timerDo(what, num(n));
  if (said) reply(id, said, platform);
  return true;
}
function timerDo(what, n) {
  const t = suiteNow().timer, x = S(), now = Date.now();
  const left = () => t.running ? Math.max(0, t.endsAt - now) : t.leftMs;
  if (what === "start" || what === "resume") {
    if (t.running) return "The timer's already running.";
    t.running = true;
    if (yes(x.timerStopwatch)) t.startedAt = now - t.elapsedMs; else t.endsAt = now + t.leftMs;
  } else if (what === "pause" || what === "stop") {
    if (!t.running) return "The timer's already paused.";
    t.running = false;
    if (yes(x.timerStopwatch)) t.elapsedMs = now - t.startedAt; else t.leftMs = left();
  } else if (what === "add" || what === "remove") {
    const ms = (what === "remove" ? -1 : 1) * Math.max(0, n) * 60000;
    if (t.running) t.endsAt += ms; else t.leftMs = Math.max(0, t.leftMs + ms);
  } else if (what === "reset") {
    Object.assign(t, { running: false, leftMs: num(x.timerStart || 60) * 60000, endsAt: 0, startedAt: 0, elapsedMs: 0, addedMs: 0 });
  } else return "Use " + (x.timerCommand || "!timer") + " start, pause, add 5, remove 5 or reset.";
  suiteKeep();
  suitePush();
  return what === "add" || what === "remove" ? "Timer: " + (what === "add" ? "added " : "took off ") + n + " min." : "Timer: " + what + ".";
}
// (a widget tried from its sheet: a follow, a sub, a raid, as if it had happened; not counted for keeps)
function petModded(kind) { suiteNow().modded = { kind, at: Date.now() }; suitePush(); }
function suiteTest(kind) {
  const st = suiteNow();
  if (kind === "modban" || kind === "modtimeout") { petModded(kind.slice(3)); return "Watch your pet."; }
  if (kind.startsWith("glow")) { st.moment = { kind: kind.slice(4), at: Date.now() }; suitePush(); return "Watch your pet."; }
  if (kind === "follow") st.latest.follow = { user: "TestFollower", platform: "twitch", at: Date.now() };
  if (kind === "sub") st.latest.sub = { user: "TestSubscriber", platform: "twitch", tier: 1, months: 6, gift: 0, at: Date.now() };
  if (kind === "raid") st.raid = { user: "TestRaider", login: "testraider", viewers: 42, platform: "twitch", at: Date.now(), secs: Math.max(5, num(S().raidSecs) || 20), clip: null };
  if (kind === "goals") { st.goals.follow++; st.goals.sub++; st.goals.bits += 100; st.goals.donation += 5; st.goals.common = num(st.goals.common) + 10; suiteKeep(); }
  if (kind === "goalsreset") { Object.assign(st.goals, { follow: 0, sub: 0, bits: 0, donation: 0, common: 0 }); suiteKeep(); suitePush(); return "The goals are back to 0."; }
  // (the fun's: a level's worth of hype, a couple of skip votes, a free spin, a burst of emotes)
  if (kind === "hype") {
    if (trainMode()) { if (!fun.train) trainStart(0); trainAdd(hypeStep() * 0.6, "You", "twitch"); return "A test hype train: it ends in " + trainSecs() + " s unless more comes in."; }
    hypeAdd(hypeStep()); return "Added a level's worth of hype.";
  }
  // (a special train, a shared one or a record, to see its look: only Twitch starts these for real)
  if (kind.startsWith("hype") && kind.length > 4) {
    if (!trainMode()) return "Set it to work as A Hype Train first.";
    if (!funOn("hypeSpecial")) return "Turn on Give Them Their Own Look first.";
    const what = kind.slice(4), k = what === "gold" ? "golden_kappa" : what === "treasure" || what === "mythic" ? what : "";
    if (!fun.train) trainStart(0, k); else if (k) fun.train.kind = k;
    if (what === "shared") fun.train.shared = 3;
    if (what === "record") fun.train.record = true;
    fun.burst++;
    trainAdd(hypeStep() * 0.6, "You", "twitch");
    return (k ? "A test " + trainKindName(k) + " Train" : what === "shared" ? "A test shared train" : "A test record") + ": it ends in " + trainSecs() + " s unless more comes in.";
  }
  // (the points games' pictures, one of each, to see them: pretend players, no points moved)
  if (kind === "fxall") {
    if (S().gamesFx === false) return "Switch on Show Them on Stream first.";
    fxShow({ kind: "slots", user: "ZiplineZoe", platform: "twitch", reels: ["🍒", "🍒", "🔔"], symbols: ["🍒", "🍋", "🔔", "⭐", "7"], bet: 100, winnings: 150, win: true });
    fxShow({ kind: "gamble", user: "HanzoMainSorry", platform: "twitch", chance: 45, bet: 50, winnings: 0, win: false });
    fxShow({ kind: "duel", a: "ZiplineZoe", b: "HanzoMainSorry", winner: "HanzoMainSorry", bet: 25 });
    fxShow({ kind: "heist", phase: "start", user: "LootGoblinLenny", secs: 60 });
    fxShow({ kind: "heist", phase: "end", away: ["LootGoblinLenny", "ZiplineZoe"], caught: ["HanzoMainSorry"] });
    return "Showing one of each: a spin, a gamble, a duel and a heist. Nobody's points changed.";
  }
  // (Chat Games: a break started or stopped, or one round of a game, to see it)
  if (kind === "gamesbreak") return cgBreak(true);
  if (kind === "gamesstop") return cgBreak(false);
  // (a made-up viewer's message, into the round that's on: for trying a game without a chat)
  if (kind.startsWith("gamessay ")) { cgChat("ZiplineZoe", kind.slice(9), "twitch", false, null); return "Said."; }
  if (kind.startsWith("games")) {
    if (!cgLive()) return "Chat Games is switched off. Switch it on in the Suite's Widgets first.";
    if (cg.round || cg.pick || cg.intro) return "A round's on already: it ends by itself.";
    if (kind === "gameswheel") {
      if (cgKinds().length < 2) return "Switch on two games at least: a wheel needs something to choose from.";
      cgSpin(true);
      return "The wheel's spinning. The game it lands on plays one round.";
    }
    const g = kind.slice(5);
    cgIntro(CG_GAMES.some((x) => x[0] === g) ? g : cgNextKind());
    return cg.intro ? "The Up Next screen for " + cg.intro.name + " is on. Its round starts after it. Type in your own chat to play it." : cg.round ? "A round of " + cg.round.name + " has started. Type in your own chat to play it." : "Getting a question. The round starts in a moment.";
  }
  if (kind === "quotes") {
    if (!quotesShown()) return "Switch Quotes on first (and its widget, in the Widgets list).";
    const got = quotePick("");
    quoteShow(got.q || { n: 1, text: "It works on my machine.", date: quoteDay() }, "You", "twitch");
    return got.q ? "Showing quote #" + got.q.n + "." : "Showing a sample quote. Add one to show your own.";
  }
  if (kind === "answers") {
    const a = qaList().find((q) => String(q.say || "").trim());
    if (!a) return "Add an answer first.";
    qaShow("You", a.say, "twitch");
    return "Showing your first answer.";
  }
  if (kind === "voteskip") { fun.votes.add("test-a"); fun.votes.add("test-b"); suitePush(); return "Two test votes added. The next song clears them."; }
  if (kind === "wheel") { wheelSpin("You", null, "all", true); return "Spinning."; }
  if (kind === "emoterain") { fun.burst++; suitePush(); return "Raining emotes."; }
  if (kind === "credits") {
    const made = !creditParts().length;
    if (made) Object.assign(credits, { Followers: ["ZiplineZoe", "TankDiffTim", "VexMilkEnjoyer"], Subscribers: ["SixDpsNoHealer", "CowKiller2007"], Cheers: ["IronBannerDad"], Raiders: ["PotgStolenAgain"], Chatters: ["FishingLvl99", "LostInALostSector", "TankDiffTim", "ZiplineZoe"], "Songs Played": ["A Song You Love — Your Favourite Artist"] });
    fun.creditsAt = Date.now(); suitePush();
    if (made) setTimeout(() => { for (const k of Object.keys(credits)) delete credits[k]; suitePush(); }, 1500);
    return made ? "Rolling, with made-up names (no one's in them yet)." : "Rolling the credits.";
  }
  if (kind === "tune") { if (!fun.title) return "Play a song first."; tuneStart("You", null, "all"); return "A round's started: what's playing is hidden from the Stream Widget."; }
  suitePush();
  return "Sent to the widget.";
}

// ---------- OBS's docks: the chat (its moderation buttons) and the activity feed ----------
let lastAlert = null;

// An alert the chatbot made for an event: shown, and kept for the event's place in the feed (not fed twice)
function sendAlert(a) {
  counts.alerts++;
  lastAlert = { a, at: Date.now() };
  OmniPulse.app.alert(Object.assign({ feed: false }, a)).catch((e) => OmniPulse.log("alert: " + e.message));
}

function feed(ev, ctx) {
  let alert = null;
  if (lastAlert && Date.now() - lastAlert.at < 3000 && String(lastAlert.a.user || "").toLowerCase() === String(ctx.user || "").toLowerCase()) { alert = lastAlert.a; lastAlert = null; }
  const keep = { type: ev, platform: ctx.platform || "twitch", channel: String(ctx.channel || ""), user: ctx.user || "", userId: ctx.userId || "", amount: String(ctx.amount == null ? "" : ctx.amount), message: ctx.message || "", rawInput: ctx.rawInput || "", reward: ctx.reward || "", rewardId: ctx.rewardId || "", altCmd: ctx.altCmd || "", redemptionId: ctx.redemptionId || "", currency: ctx.currency || "", winner: ctx.winner || "", service: ctx.service || "", chatbot: true };
  if (alert) keep.alert = Object.assign({ feed: false }, alert);
  // (an ad's warnings: one in the feed at a time, its minutes as its amount; gone when the ad starts)
  if (ev === "adsoon") { keep.amount = String(ctx.minutes || ""); keep.replaces = ["adsoon"]; }
  if (ev === "adbreak") keep.replaces = ["adsoon"];
  OmniPulse.app.dockActivity(keep).catch(() => {});
}

function dockGone(platform, id, login) { OmniPulse.app.dockGone({ platform, id, login }).catch(() => {}); }

// (Twitch's badges as pictures, by "set/version": the global ones and your channel's own (its subscriber
// badges, bits), read once it's signed in)
let twitchBadges = {};
let globalBadges = {};
// (another channel's own, by its id: a Shared Chat partner's or a Co-Stream guest's)
const roomBadges = {};
const badgeSet = (r) => { const into = {}; ((r && r.data) || []).forEach((s) => (s.versions || []).forEach((v) => { into[s.set_id + "/" + v.id] = { url: v.image_url_2x || v.image_url_1x || "", title: v.title || s.set_id }; })); return into; };
async function twitchBadgesRead() {
  let own = {};
  try { globalBadges = badgeSet(await helix("GET", "chat/badges/global")); } catch (e) {}
  if (S().userId) { try { own = badgeSet(await helix("GET", "chat/badges?broadcaster_id=" + encodeURIComponent(S().userId))); } catch (e) {} }
  if (Object.keys(globalBadges).length || Object.keys(own).length) twitchBadges = Object.assign({}, globalBadges, own);
}
// (looked up once and kept; not to be had: asked again after a minute)
function roomBadgesRead(room) {
  const had = roomBadges[room];
  if (!room || (had && (had.set || Date.now() - had.at < 60000))) return;
  const mine = roomBadges[room] = { at: Date.now(), set: null };
  helix("GET", "chat/badges?broadcaster_id=" + encodeURIComponent(room)).then((r) => { mine.set = badgeSet(r); }).catch(() => {});
}
// A message's badges ("set/version"), and as pictures. From another channel's chat: the ones they have there, drawn
// as that channel has them, never as yours (theirs not read yet: Twitch's plain ones)
const badgesOf = (m) => { const t = m.tags || {}; return String(sharedFrom(m) && t["source-badges"] !== undefined ? t["source-badges"] : t.badges || "").split(",").filter(Boolean); };
function badgePics(m) {
  const sf = sharedFrom(m), room = sf ? sf.room : String((m.tags || {})["room-id"] || "");
  const own = !room || room === String(S().userId || "");
  if (!own) roomBadgesRead(room);
  const set = own ? twitchBadges : Object.assign({}, globalBadges, (roomBadges[room] || {}).set || {});
  return badgesOf(m).map((b) => set[b] || (/^subscriber\//.test(b) ? globalBadges["subscriber/0"] : null)).filter((b) => b && b.url);
}
// (Kick's subscriber badges, by months: from the channel, as its chat connects)
let kickSubBadges = [];
// (and a Co-Stream guest's, by their channel)
const kickGuestBadges = {};
const kickBadgeSet = (ch) => (ch.subscriber_badges || []).map((b) => ({ months: num(b.months), url: (b.badge_image && b.badge_image.src) || "" })).filter((b) => b.url);

// (Twitch Shared Chat: a partner channel's name by its id, looked up once and kept; and whether one's on now,
// from its start and end, and read again with the chat modes)
const sharedNames = {};
const sharedPics = {};
let twitchSharedChatOn = false;
function sharedFrom(m) {
  const room = String((m.tags && m.tags["source-room-id"]) || "");
  if (!room || room === String(S().userId || "") || room === String((m.tags && m.tags["room-id"]) || room)) return null;
  if (!(room in sharedNames)) {
    sharedNames[room] = "";
    helix("GET", "users?id=" + encodeURIComponent(room)).then((r) => { const u = (r.data || [])[0] || {}; sharedNames[room] = u.display_name || ""; sharedPics[room] = u.profile_image_url || ""; }).catch(() => {});
  }
  return { room, name: sharedNames[room], pic: sharedPics[room] || "" };
}
// (a Co-Stream guest's own picture, the same way, by their Twitch name)
function guestPic(login) {
  const k = "@" + String(login || "").toLowerCase();
  if (!(k in sharedPics)) {
    sharedPics[k] = "";
    helix("GET", "users?login=" + encodeURIComponent(k.slice(1))).then((r) => { sharedPics[k] = ((r.data || [])[0] || {}).profile_image_url || ""; }).catch(() => {});
  }
  return sharedPics[k];
}
function dockTwitch(m) { OmniPulse.app.dockChat(twitchLine(m)).catch(() => {}); }
// (a Twitch message as the Chat Dock has it)
function twitchLine(m) {
  const login = String(m.nick || "").toLowerCase();
  let text = String(m.text || "");
  const me = /^\u0001ACTION (.*)\u0001?$/.exec(text);
  if (me) text = me[1].replace(/\u0001$/, "");
  return {
    platform: "twitch", id: m.tags.id || "", user: m.tags["display-name"] || login, login, userId: m.tags["user-id"] || "", color: m.tags.color || "",
    // (a reply: the message it answers, so a moderator's "!flag" reply highlights that one in the Chat Dock)
    replyTo: m.tags["reply-parent-msg-id"] || "",
    // (from a Shared Chat partner: their badges in their own channel, and whose chat it is; each as Twitch
    // draws it, where it's known)
    badges: badgesOf(m).map((b) => b.split("/")[0]),
    badgeImgs: badgePics(m), text, emotes: m.tags.emotes || "", gifs: m.tags.gifs || "", first: m.tags["first-msg"] === "1", me: !!me,
    // (Co-Stream: from a guest's chat, marked with their channel, for the dock's split and its tag)
    shared: isGuestChannel(m.channel) || !!sharedFrom(m), sharedFrom: isGuestChannel(m.channel) ? String(guestByChannel(m.channel).login) : (sharedFrom(m) || {}).name || "",
    sharedPic: isGuestChannel(m.channel) ? guestPic(guestByChannel(m.channel).login) : (sharedFrom(m) || {}).pic || "",
    channel: String(m.channel || S().login || "").replace(/^#/, "").toLowerCase(),
    self: [S().login, S().botLogin, isGuestChannel(m.channel) ? guestByChannel(m.channel).login : ""].some((x) => x && String(x).toLowerCase() === login),
  };
}

// ---------- chat from before OmniPulse opened (or from while it was cut off), for the Chat Dock ----------
// Kick gives its own channel page's. Twitch has no way to ask, so it's recent-messages.robotty.de's, which other
// chat apps use: told the channel's name and nothing else. Only read: it starts no command, alert or action
const pastAt = {};
async function chatPast(platform, key, url, lines) {
  const k = platform + "|" + key;
  // (a connection that keeps dropping: asked for at most once a minute)
  if (!key || Date.now() - (pastAt[k] || 0) < 60000) return;
  try {
    const on = await OmniPulse.app.dockPast();
    if (!on || !on.want) return;
    pastAt[k] = Date.now();
    const r = await OmniPulse.fetch(url, { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
    if (!r.ok) throw new Error("the answer was " + r.status);
    const list = lines(await r.json()).filter((m) => m && m.id && m.ts && (m.text || m.gifs)).slice(-80);
    if (list.length) await OmniPulse.app.dockPast(list);
  } catch (e) { OmniPulse.log("chat from before (" + platform + "): " + e.message); }
}
function twitchPast(channel) {
  const login = String(channel || "").replace(/^#/, "").toLowerCase();
  if (!/^[a-z0-9_]+$/.test(login)) return Promise.resolve();
  return chatPast("twitch", login, "https://recent-messages.robotty.de/api/v2/recent-messages/" + login + "?limit=80&hide_moderation_messages=true&hide_moderated_messages=true", (j) =>
    (j.messages || []).map((l) => parse(String(l))).filter((m) => m.command === "PRIVMSG").map((m) => Object.assign(twitchLine(Object.assign(m, { channel: login })), { ts: num(m.tags["tmi-sent-ts"] || m.tags["rm-received-ts"]), first: false })));
}
// (the channel by its number, as its page asks; `guest`: a Co-Stream guest's, by its name)
function kickPast(id, slug, guest) {
  return chatPast("kick", slug, "https://kick.com/api/v2/channels/" + encodeURIComponent(id) + "/messages", (j) =>
    ((j.data && j.data.messages) || []).filter((d) => d && d.sender && ["message", "reply"].includes(String(d.type || "message"))).map((d) => Object.assign(kickLine(d, guest), { ts: Date.parse(d.created_at) || 0 })));
}

// A dock's button: a message taken down, a viewer timed out, banned or let back, something said, an event's actions run again
// (Twitch's chat modes and Shield Mode, as last read: read again every half minute, and after each change)
const modState = { chat: {}, shield: false, lock: null };
async function modRead() {
  if (!S().userId || !apiToken) return;
  const q = "broadcaster_id=" + S().userId + "&moderator_id=" + S().userId;
  try {
    const c = ((await helix("GET", "chat/settings?" + q)).data || [])[0] || {};
    modState.chat = { slow: !!c.slow_mode, slowSecs: c.slow_mode_wait_time, follow: !!c.follower_mode, followMins: c.follower_mode_duration, sub: !!c.subscriber_mode, emote: !!c.emote_mode, unique: !!c.unique_chat_mode };
  } catch (e) {}
  try { modState.shield = !!(((await helix("GET", "moderation/shield_mode?" + q)).data || [])[0] || {}).is_active; } catch (e) {}
  try {
    const on = ((await helix("GET", "shared_chat/session?broadcaster_id=" + S().userId)).data || [])[0];
    twitchSharedChatOn = !!on;
    // (each partner's badges read before their chatters' messages come)
    ((on && on.participants) || []).forEach((p) => { if (String(p.broadcaster_id) !== String(S().userId)) roomBadgesRead(String(p.broadcaster_id || "")); });
  } catch (e) {}
  suitePush();
}
setInterval(modRead, 30000);

// VIPs given for a while (by Twitch id: { login, until }), kept with the settings
function vipTimes() {
  let t = S().vipUntil;
  if (typeof t === "string") { try { t = JSON.parse(t); } catch (e) { t = null; } }
  return t && typeof t === "object" ? Object.assign({}, t) : {};
}
function vipKeep(t) {
  OmniPulse.settings.vipUntil = t;
  OmniPulse.app.saveSettings({ vipUntil: t }).catch(() => {});
}
async function vipExpire() {
  if (!S().userId || !apiToken || stopped) return;
  const t = vipTimes();
  const over = Object.entries(t).filter(([, x]) => !x || num(x.until) <= Date.now());
  if (!over.length) return;
  for (const [id, x] of over) {
    try { await helix("DELETE", "channels/vips?broadcaster_id=" + S().userId + "&user_id=" + encodeURIComponent(id)); OmniPulse.log("VIP time over: " + ((x && x.login) || id)); }
    catch (e) { OmniPulse.log("couldn't take away " + ((x && x.login) || id) + "'s VIP: " + e.message); }
    delete t[id];
  }
  vipKeep(t);
}
setInterval(() => { vipExpire().catch(() => {}); }, 60000);
setTimeout(modRead, 4000);
// (a chat mode's fields, as Twitch's chat settings have them)
function modeBody(mode, on, secs, mins) {
  if (mode === "slow") return on ? { slow_mode: true, slow_mode_wait_time: Math.max(3, Math.min(120, num(secs) || 10)) } : { slow_mode: false };
  if (mode === "follow") return on ? { follower_mode: true, follower_mode_duration: Math.max(0, Math.min(129600, num(mins))) } : { follower_mode: false };
  if (mode === "sub") return { subscriber_mode: !!on };
  if (mode === "emote") return { emote_mode: !!on };
  if (mode === "unique") return { unique_chat_mode: !!on };
  return {};
}
// ---------- the Session Stats dock: live or not, for how long, who's watching, followers and subs, on each
// platform (Twitch's by its API; Kick's by its API when signed in, else its public channel page; Kick shares
// no sub count) ----------
const sessionStats = { twitch: null, kick: null, guests: [], host: { twitch: "", kick: "" }, at: 0 };
// (subs this stream, counted as they're heard: Kick's tile shows these when its API gives no total (not signed in))
const sessionSubs = { twitch: 0, kick: 0 };
let kickWasLive = false;
// (one Twitch channel's numbers, read with its own sign-in: yours, or a Co-Stream guest's)
async function twitchStatsFor(userId, token, who) {
  const t = { on: true, live: false, started: 0, viewers: null, followers: null, subs: null, clips: null, note: "" };
  const hx = (path) => helix("GET", path, null, false, token, who);
  try {
    const st = ((await hx("streams?user_id=" + userId)).data || [])[0];
    if (st) { t.live = st.type === "live"; t.viewers = num(st.viewer_count); t.started = Date.parse(st.started_at) || 0; }
  } catch (e) { t.note = "Couldn't read the stream."; }
  // (clips made this stream: Twitch's, from when it started)
  if (t.live && t.started) {
    try {
      let n = 0, cursor = "";
      for (let p = 0; p < 10; p++) {
        const j = await hx("clips?broadcaster_id=" + userId + "&first=100&started_at=" + encodeURIComponent(new Date(t.started).toISOString()) + "&ended_at=" + encodeURIComponent(new Date().toISOString()) + (cursor ? "&after=" + encodeURIComponent(cursor) : ""));
        n += (j.data || []).length;
        cursor = (j.pagination && j.pagination.cursor) || "";
        if (!cursor) break;
      }
      t.clips = n;
    } catch (e) {}
  }
  try { t.followers = num((await hx("channels/followers?broadcaster_id=" + userId + "&first=1")).total); } catch (e) {}
  try { t.subs = num((await hx("subscriptions?broadcaster_id=" + userId + "&first=1")).total); } catch (e) { t.subs = null; if (/40[13]/.test(e.message)) t.note = who ? "They need to sign in to Twitch again to show subs." : "Sign in to Twitch again to see subs."; }
  return t;
}
// (one Kick channel's numbers: by Kick's API when signed in (the sub total with it), else its public channel page;
// subs stays null without the API)
async function kickStatsFor(slug, userId, token, who) {
  const k = { on: true, live: false, started: 0, viewers: null, followers: null, subs: null, clips: null, subsLabel: "", note: "" };
  let got = false;
  if (token && userId) {
    try {
      const c = ((await kickApi("GET", "channels?broadcaster_user_id=" + encodeURIComponent(userId), null, false, who)).data || [])[0] || {};
      const s = c.stream || {};
      k.live = !!s.is_live; k.viewers = s.is_live ? num(s.viewer_count) : null; k.started = s.is_live ? (Date.parse(s.start_time) || 0) : 0; got = true;
      // (Kick's API gives the subscriber total since January 2026: active_subscribers_count, gifted ones among them)
      if (c.active_subscribers_count != null) k.subs = num(c.active_subscribers_count);
      if (c.followers_count != null) k.followers = num(c.followers_count);
    } catch (e) {}
  }
  if (slug) {
    try {
      const r = await OmniPulse.fetch("https://kick.com/api/v2/channels/" + encodeURIComponent(slug), { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
      if (r.ok) {
        const ch = await r.json();
        k.followers = num(ch.followers_count);
        if (!got) { k.live = !!ch.livestream; k.viewers = ch.livestream ? num(ch.livestream.viewer_count) : null; k.started = ch.livestream ? (Date.parse(ch.livestream.start_time || ch.livestream.created_at) || 0) : 0; }
      }
    } catch (e) {}
  }
  // (clips made this stream: Kick's public list, newest first, counted back to when the stream started)
  if (k.live && k.started && slug) {
    try {
      let n = 0, cursor = "0";
      for (let p = 0; p < 5 && cursor; p++) {
        const r = await OmniPulse.fetch("https://kick.com/api/v2/channels/" + encodeURIComponent(slug) + "/clips?cursor=" + encodeURIComponent(cursor) + "&sort=date&time=all", { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
        if (!r.ok) break;
        const j = await r.json(), list = (j && j.clips) || [];
        let older = false;
        for (const c of list) { if ((Date.parse(c.created_at) || 0) >= k.started) n++; else older = true; }
        if (older || !list.length) break;
        cursor = j.nextCursor ? String(j.nextCursor) : "";
      }
      k.clips = n;
    } catch (e) {}
  }
  return k;
}
async function statsRefresh() {
  sessionStats.twitch = S().userId && apiToken ? await twitchStatsFor(S().userId, undefined, undefined) : null;
  const slug = String(S().kickChannel || "").trim().toLowerCase().replace(/_/g, "-");
  if ((yes(S().kickOn) && slug) || (S().kickToken && S().kickUserId)) {
    const k = await kickStatsFor(slug, S().kickUserId, S().kickToken, undefined);
    // (a new stream on Kick: its count starts again)
    if (k.live && !kickWasLive) sessionSubs.kick = 0;
    kickWasLive = k.live;
    if (k.subs == null) { k.subs = sessionSubs.kick; k.subsLabel = "Subs this stream"; k.note = "Sign in to Kick (Settings > Streaming > Suite) for your sub total; this counts the stream's."; }
    sessionStats.kick = k;
  } else sessionStats.kick = null;
  // (Co-Stream: each guest's numbers too, for the dock's tabs and its combined total)
  const gs = [];
  if (sharedOn()) {
    for (const g of twitchGuestsIn()) {
      try { gs.push(Object.assign({ plat: "twitch", name: String(g.login).toLowerCase(), label: g.login }, await twitchStatsFor(g.userId, g.token, "guest:" + g.login))); } catch (e) {}
    }
    for (const g of kickGuests()) {
      try {
        const k = await kickStatsFor(g.slug, g.userId, g.token, "kickguest:" + g.slug);
        if (k.subs == null) k.note = "Their sub total needs their Kick sign-in.";
        gs.push(Object.assign({ plat: "kick", name: g.slug, label: g.login || g.slug }, k));
      } catch (e) {}
    }
  }
  sessionStats.guests = gs;
  sessionStats.host = { twitch: String(S().login || ""), kick: String(S().kickLogin || S().kickChannel || "") };
  sessionStats.at = Date.now();
  suitePush();
}

// ---------- the Stream Info dock: your title and category on Twitch and Kick, read and changed ----------
const streamInfo = { twitch: null, kick: null, guests: [], found: { q: "", list: [] }, said: "", at: 0, twitchWhy: "", kickWhy: "", kickSet: null };
// (the Chat Dock's raid box: the Twitch channels found for what's typed, and the raid that's leaving)
const raidBox = { q: "", list: [], going: null };
// (Co-Stream: each guest's title and category, read with their own sign-in)
async function infoReadGuests() {
  const out = [];
  for (const g of twitchGuestsIn()) {
    try {
      const c = ((await helix("GET", "channels?broadcaster_id=" + encodeURIComponent(g.userId), null, false, g.token, "guest:" + g.login)).data || [])[0] || {};
      out.push({ plat: "twitch", name: String(g.login).toLowerCase(), label: g.login, title: c.title || "", category: c.game_name || "" });
    } catch (e) { out.push({ plat: "twitch", name: String(g.login).toLowerCase(), label: g.login, title: "", category: "", error: e.message }); }
  }
  for (const g of kickGuests()) {
    if (!g.token || !g.userId) { out.push({ plat: "kick", name: g.slug, label: g.login || g.slug, title: "", category: "", error: "not signed in" }); continue; }
    try {
      const c = ((await kickApi("GET", "channels?broadcaster_user_id=" + encodeURIComponent(g.userId), null, false, "kickguest:" + g.slug)).data || [])[0] || {};
      out.push({ plat: "kick", name: g.slug, label: g.login || g.slug, title: c.stream_title || "", category: (c.category && c.category.name) || "" });
    } catch (e) { out.push({ plat: "kick", name: g.slug, label: g.login || g.slug, title: "", category: "", error: e.message }); }
  }
  return out;
}
async function infoRead() {
  if (S().userId && apiToken) {
    try { const c = ((await helix("GET", "channels?broadcaster_id=" + S().userId)).data || [])[0] || {}; streamInfo.twitch = { title: c.title || "", category: c.game_name || "" }; streamInfo.twitchWhy = ""; } catch (e) { streamInfo.twitch = null; streamInfo.twitchWhy = e.message; }
  } else streamInfo.twitch = null;
  if (S().kickToken && S().kickUserId) {
    try {
      // (by your channel's id; with nothing back for it, asked again as "my own channel", which needs no id)
      let c = ((await kickApi("GET", "channels?broadcaster_user_id=" + encodeURIComponent(S().kickUserId))).data || [])[0];
      if (!c) c = ((await kickApi("GET", "channels")).data || [])[0];
      if (!c) throw new Error("Kick sent nothing back for your channel");
      streamInfo.kick = { title: c.stream_title || "", category: (c.category && c.category.name) || "" };
      streamInfo.kickWhy = "";
    } catch (e) { streamInfo.kick = null; streamInfo.kickWhy = e.message; }
    // (just changed from here: Kick can take a while to send the new ones back, and may not let them be read at
    // all, so what you set shows meanwhile, said as such)
    const set = streamInfo.kickSet;
    if (set && (!streamInfo.kick || Date.now() - set.at < 120000)) {
      const k = streamInfo.kick || { title: "", category: "" };
      const same = (!set.title || set.title === k.title) && (!set.category || set.category.toLowerCase() === String(k.category).toLowerCase());
      if (!same) streamInfo.kick = { title: set.title || k.title, category: set.category || k.category, asSet: true };
    }
  } else streamInfo.kick = null;
  streamInfo.guests = sharedOn() ? await infoReadGuests() : [];
  streamInfo.at = Date.now();
  suitePush();
}

// (Bumper Rally's races already heard from: "<race id>:<what>")
const rallySeen = [];
// (Chat Pinball's games already heard from: "<game id>:<what>")
const pinballSeen = [];
const playSeen = [];
// (a number with commas: 12,500)
const commas = (n) => String(Math.floor(n)).replace(/\B(?=(\d{3})+(?!\d))/g, ",");
async function dockDo(cmd) {
  // (the message acted on is Kick's: not `kick`, which is the Kick connection itself)
  const fromKick = cmd.platform === "kick";
  const who = cmd.user || cmd.login || "them";
  // (Co-Stream: a message from a guest's chat is dealt with there, with that guest's own sign-in)
  const tg = !fromKick ? guestByChannel(cmd.channel) : null;
  const twitchMod = tg ? "broadcaster_id=" + tg.userId + "&moderator_id=" + tg.userId : "broadcaster_id=" + S().userId + "&moderator_id=" + S().userId;
  const hx = (method, path, body) => helix(method, path, body, false, tg ? tg.token : undefined, tg ? "guest:" + tg.login : undefined);
  const kg = fromKick ? kickGuestBySlug(cmd.channel) : null;
  const kx = (method, path, body) => kickApi(method, path, body, false, kg ? "kickguest:" + kg.slug : undefined);
  const kickBroadcaster = Number(kg ? kg.userId : S().kickUserId);
  switch (cmd.do) {
    // (a Twitch reward's points given back: its redemption cancelled. Twitch allows it only for rewards this
    // app made (in OmniPulse), not ones made on its dashboard)
    case "refund": {
      const rid = String(cmd.rewardId || ""), id = String(cmd.redemptionId || "");
      // (paid with the chatbot's points)
      if (id.startsWith("points:")) {
        const p = altPaid.get(id);
        if (!p) throw new Error("it's been refunded already, or it was before OmniPulse last started");
        altPaid.delete(id);
        addPoints(p.login, p.cost);
        OmniPulse.app.dockChat({ notice: "Gave " + (cmd.user || p.login) + " " + p.cost + " " + pointsName() + " back for " + (cmd.reward || "the reward") + "." }).catch(() => {});
        return "";
      }
      if (!rid || !id) throw new Error("that redemption can't be refunded from here");
      try {
        await helix("PATCH", "channel_points/custom_rewards/redemptions?broadcaster_id=" + S().userId + "&reward_id=" + encodeURIComponent(rid) + "&id=" + encodeURIComponent(id), { status: "CANCELED" });
      } catch (e) {
        if (/403|404/.test(e.message)) throw new Error("Twitch only lets the app that made a reward refund it. Rewards made in OmniPulse can be refunded here; for ones made on Twitch, refund them in your Reward Requests queue on Twitch");
        if (/400/.test(e.message)) throw new Error("it's been refunded or completed already");
        throw e;
      }
      OmniPulse.app.dockChat({ notice: "Refunded " + (cmd.user || "their") + "'s points for " + (cmd.reward || "the reward") + "." }).catch(() => {});
      return "";
    }
    // (the Stream Info dock: read again; categories found as it's typed; the title and category set)
    case "info": await infoRead(); return "";
    // (the Session Stats dock: read again)
    case "stats": await statsRefresh(); return "";
    case "catsearch": {
      const q = String(cmd.q || "").trim().slice(0, 80);
      const list = await catFind(q);
      streamInfo.found = { q, list };
      suitePush();
      return "";
    }
    case "setinfo": {
      const title = String(cmd.title || "").trim().slice(0, 140), cat = String(cmd.category || "").trim();
      const done = [], failed = [];
      if (cmd.twitch && S().userId && apiToken) {
        try {
          const body = {};
          if (title) body.title = title;
          if (cat) { const g = await helix("GET", "games?name=" + encodeURIComponent(cat)); const id = g.data && g.data[0] && g.data[0].id; if (!id) throw new Error("no category called " + cat); body.game_id = id; }
          if (Object.keys(body).length) await helix("PATCH", "channels?broadcaster_id=" + S().userId, body);
          done.push("Twitch");
        } catch (e) { failed.push("Twitch (" + e.message + ")"); }
      }
      if (cmd.kick && S().kickToken) {
        try {
          const body = {};
          if (title) body.stream_title = title;
          let hitName = "";
          if (cat) { const c = await kickCategories(cat); const hit = ((c.data || []).find((x) => String(x.name || "").toLowerCase() === cat.toLowerCase())) || (c.data || [])[0]; if (!hit) throw new Error("no category called " + cat); body.category_id = hit.id; hitName = String(hit.name || ""); }
          if (Object.keys(body).length) await kickApi("PATCH", "channels", body);
          done.push("Kick");
          // (kept, to show under the button till Kick sends them back itself; read again a little later)
          const was = streamInfo.kickSet || {};
          streamInfo.kickSet = { title: title || was.title || "", category: cat ? hitName || cat : was.category || "", at: Date.now() };
          [6000, 25000, 70000].forEach((ms) => setTimeout(() => infoRead().catch(() => {}), ms));
        } catch (e) { failed.push("Kick (" + e.message + ")"); }
      }
      // (Co-Stream: each guest's own title (cmd.titles, by "plat:name"), the one category for all of them)
      const titles = cmd.titles && typeof cmd.titles === "object" ? cmd.titles : {};
      for (const g of sharedOn() ? twitchGuestsIn() : []) {
        const key = "twitch:" + String(g.login).toLowerCase();
        if (!(key in titles) && !cat) continue;
        const gt = String(titles[key] || "").trim().slice(0, 140);
        try {
          const body = {};
          if (gt) body.title = gt;
          if (cat) { const gm = await helix("GET", "games?name=" + encodeURIComponent(cat)); const gid = gm.data && gm.data[0] && gm.data[0].id; if (!gid) throw new Error("no category called " + cat); body.game_id = gid; }
          if (Object.keys(body).length) await helix("PATCH", "channels?broadcaster_id=" + encodeURIComponent(g.userId), body, false, g.token, "guest:" + g.login);
          done.push(g.login + " (Twitch)");
        } catch (e) { failed.push(g.login + " (" + e.message + ")"); }
      }
      for (const g of sharedOn() ? kickGuests().filter((x) => x.token && x.userId) : []) {
        const key = "kick:" + g.slug;
        if (!(key in titles) && !cat) continue;
        const gt = String(titles[key] || "").trim().slice(0, 140);
        try {
          const body = {};
          if (gt) body.stream_title = gt;
          if (cat) { const c = await kickCategories(cat, "kickguest:" + g.slug); const hit = ((c.data || []).find((x) => String(x.name || "").toLowerCase() === cat.toLowerCase())) || (c.data || [])[0]; if (!hit) throw new Error("no category called " + cat); body.category_id = hit.id; }
          if (Object.keys(body).length) await kickApi("PATCH", "channels", body, false, "kickguest:" + g.slug);
          done.push((g.login || g.slug) + " (Kick)");
        } catch (e) { failed.push((g.login || g.slug) + " (" + e.message + ")"); }
      }
      streamInfo.said = (done.length ? "Updated on " + done.join(" and ") + "." : "") + (failed.length ? " Couldn't on " + failed.join(", ") + "." : "") || "Nothing to update: pick Twitch or Kick.";
      await infoRead();
      // (asked from the Chat Dock's /title or /game: said there too)
      return cmd.tell ? streamInfo.said : "";
    }
    // (the Chat Dock's "/" commands and its raid box. The raid box's Twitch channels: live ones that match first,
    // then others by that name, yours left out)
    case "raidfind": {
      const q = String(cmd.q || "").replace(/^@/, "").trim().slice(0, 40);
      const list = [], me = String(S().login || "").toLowerCase();
      if (q && S().userId && apiToken) {
        try {
          const live = (await helix("GET", "search/channels?first=8&live_only=true&query=" + encodeURIComponent(q))).data || [];
          const rest = live.length >= 6 ? [] : (await helix("GET", "search/channels?first=6&query=" + encodeURIComponent(q))).data || [];
          for (const c of live.concat(rest)) {
            const login = String(c.broadcaster_login || "").toLowerCase();
            if (!login || login === me || list.some((x) => x.login === login) || list.length >= 8) continue;
            list.push({ login, name: c.display_name || login, game: c.game_name || "", live: !!c.is_live });
          }
          // (the one whose name is exactly what's typed: first)
          list.sort((a, b) => (b.login === q.toLowerCase()) - (a.login === q.toLowerCase()) || b.live - a.live);
        } catch (e) { OmniPulse.log("raid search: " + e.message); }
      }
      raidBox.q = q; raidBox.list = list;
      suitePush();
      return "";
    }
    case "raid": {
      const tw = String(cmd.twitch || "").replace(/^@/, "").trim().toLowerCase(), kk = String(cmd.kick || "").replace(/^@/, "").trim().toLowerCase().replace(/[^a-z0-9_-]/g, "");
      if (!tw && !kk) throw new Error("name a channel to raid");
      const done = [], failed = [];
      if (tw) {
        try {
          if (!(S().userId && apiToken)) throw new Error("sign in to Twitch first");
          const id = await twitchUserId(tw);
          await helix("POST", "raids?from_broadcaster_id=" + S().userId + "&to_broadcaster_id=" + id);
          raidBox.going = { name: tw, at: Date.now() };
          done.push(tw + " on Twitch (it leaves in 90 seconds, or when you click Raid Now on Twitch)");
        } catch (e) { failed.push("Twitch (" + e.message + ")"); }
      }
      if (kk) {
        // (Kick has no raid for other apps to start: sent as its own /host command, as you)
        try {
          if (!(S().kickToken && S().kickUserId)) throw new Error("sign in to Kick first");
          await kickApi("POST", "chat", { content: "/host " + kk, type: "user", broadcaster_user_id: Number(S().kickUserId || 0) }, false, "channel");
          done.push(kk + " on Kick (sent as Kick's /host)");
        } catch (e) { failed.push("Kick (" + e.message + ")"); }
      }
      suitePush();
      return (done.length ? "Raiding " + done.join(" and ") + "." : "") + (failed.length ? " Couldn't on " + failed.join(", ") + "." : "");
    }
    case "unraid":
      await helix("DELETE", "raids?broadcaster_id=" + S().userId);
      raidBox.going = null;
      suitePush();
      return "Cancelled the raid.";
    case "shoutout": {
      const name = String(cmd.user || "").replace(/^@/, "").trim();
      const id = await twitchUserId(name);
      await helix("POST", "chat/shoutouts?from_broadcaster_id=" + S().userId + "&to_broadcaster_id=" + id + "&moderator_id=" + S().userId);
      return "Shouted out " + name + " on Twitch.";
    }
    case "announce": {
      const text = String(cmd.text || "").trim().slice(0, 500);
      if (!text) throw new Error("there's nothing to announce");
      await helix("POST", "chat/announcements?broadcaster_id=" + S().userId + "&moderator_id=" + S().userId, { message: text, color: "primary" });
      return "Announced on Twitch.";
    }
    case "marker":
      await helix("POST", "streams/markers", { user_id: S().userId, description: String(cmd.text || "").trim().slice(0, 140) });
      return "Added a stream marker.";
    case "ad": {
      const len = Math.min(180, Math.max(30, Math.round(num(cmd.seconds) / 30) * 30 || 60));
      await helix("POST", "channels/commercial", { broadcaster_id: S().userId, length: len });
      return "Running a " + len + " second ad on Twitch.";
    }
    // (Auto-Ban from the Chat Dock: on or off, a term added (which turns it on) or taken away; kept at once)
    case "autoban": {
      const x = S();
      let terms = String(x.abTerms || "").split(/\r?\n|\|/).map((t) => t.trim()).filter(Boolean);
      const term = String(cmd.term || "").trim().slice(0, 100);
      if (cmd.op === "on" || cmd.op === "off") x.abOn = cmd.op === "on";
      if (cmd.op === "add" && term) { if (!terms.some((t) => t.toLowerCase() === term.toLowerCase())) terms.push(term); x.abOn = true; }
      // (a term taken away: its own reason with it)
      const own = autobanReasons();
      if (cmd.op === "remove") { terms = terms.filter((t) => t.toLowerCase() !== term.toLowerCase()); delete own[term.toLowerCase()]; }
      x.abTerms = terms.join(" | ");
      x.abReasons = Object.keys(own).length ? JSON.stringify(own) : "";
      OmniPulse.app.saveSettings({ abOn: !!x.abOn, abTerms: x.abTerms, abReasons: x.abReasons }).catch(() => {});
      suitePush();
      OmniPulse.log("Auto-Ban from the Chat Dock: " + cmd.op + (term ? " " + term : ""));
      // (from a message: whoever sent it banned too, and the message taken down)
      const w = cmd.op === "add" && term ? cmd.who : null;
      if (w && typeof w === "object") {
        const base = { platform: w.platform, id: String(w.id || ""), user: w.user, login: w.login, userId: w.userId, channel: w.channel || "", reason: String(own[term.toLowerCase()] || x.abReason || "Spam (auto-ban)") };
        if (base.id) { try { await dockDo(Object.assign({ do: "delete" }, base)); } catch (e) { OmniPulse.log("auto-ban delete: " + e.message); } }
        return await dockDo(Object.assign({ do: "ban" }, base));
      }
      return "";
    }
    // (Twitch's chat modes, Shield Mode and clearing chat, from the dock)
    case "chatmode":
      await helix("PATCH", "chat/settings?" + twitchMod, modeBody(cmd.mode, cmd.on, cmd.secs, cmd.mins));
      await modRead();
      // (typed as a "/" command: said when it's done, in the words the dock gave)
      return String(cmd.tell || "").slice(0, 80);
    case "shield":
      await helix("PUT", "moderation/shield_mode?" + twitchMod, { is_active: !!cmd.on });
      await modRead();
      return String(cmd.tell || "").slice(0, 80);
    case "clearchat": {
      // (Twitch's through its API. Kick's public API can't clear chat: "/clear" sent through it is posted as a
      // message, so Kick isn't touched)
      const done = [];
      if (S().userId && apiToken) { await helix("DELETE", "moderation/chat?" + twitchMod); done.push("Twitch"); }
      if (!done.length) throw new Error(yes(S().kickOn) ? "Kick doesn't let other apps clear its chat yet: type /clear in Kick's own chat" : "not connected to Twitch");
      return "Cleared chat on " + done.join(" and ") + ".";
    }
    // (a lockdown: what it's set to turn on, the modes as they were kept so lifting it puts them back)
    case "lockdown": {
      if (cmd.on) {
        modState.lock = { chat: Object.assign({}, modState.chat), shield: modState.shield };
        const body = Object.assign({}, cmd.follow ? modeBody("follow", true, 0, cmd.mins) : {}, cmd.slow ? modeBody("slow", true, cmd.secs) : {}, cmd.emote ? modeBody("emote", true) : {}, cmd.sub ? modeBody("sub", true) : {});
        if (Object.keys(body).length) await helix("PATCH", "chat/settings?" + twitchMod, body);
        if (cmd.shield) await helix("PUT", "moderation/shield_mode?" + twitchMod, { is_active: true });
        OmniPulse.log("Raid Lockdown on, from the Chat Dock");
      } else if (modState.lock) {
        const was = modState.lock, c = was.chat || {};
        modState.lock = null;
        await helix("PATCH", "chat/settings?" + twitchMod, { follower_mode: !!c.follow, slow_mode: !!c.slow, emote_mode: !!c.emote, subscriber_mode: !!c.sub, ...(c.follow ? { follower_mode_duration: num(c.followMins) } : {}), ...(c.slow ? { slow_mode_wait_time: num(c.slowSecs) || 10 } : {}) });
        if (!was.shield) await helix("PUT", "moderation/shield_mode?" + twitchMod, { is_active: false });
        OmniPulse.log("Raid Lockdown lifted, from the Chat Dock");
      }
      await modRead();
      return "";
    }
    // (from the bot, not you: a request it told chat about that turned out to have nothing to play it from)
    case "botsay": reply(null, String(cmd.text || "").trim().slice(0, 500), "all"); return "";
    case "say": {
      const text = String(cmd.text || "").trim().slice(0, 500);
      if (text) sayAsMe(text, cmd.platform === "kick" || cmd.platform === "twitch" || /^(twitch|kick):./.test(String(cmd.platform || "")) ? cmd.platform : "all", String(cmd.replyTo || "").slice(0, 100));
      return "";
    }
    // (Bumper Rally, the race game's page: its lobby open and boost window said in chat (with Say It in Chat on),
    // and its winner given the points and A Chat Game Won's actions. Each once a race, however many copies of
    // the page are open)
    case "rally": {
      const id = String(cmd.id || "") + ":" + String(cmd.ev || "");
      if (!cmd.id || rallySeen.includes(id)) return "";
      rallySeen.push(id); while (rallySeen.length > 60) rallySeen.shift();
      // (a Chat Games round of it: over with this race. Its winner wins the round; Chat Games says it and gives the prize)
      const round = cg.round && cg.round.game === "rally" ? cg.round : null;
      if (round && (cmd.ev === "empty" || cmd.ev === "stopped")) { round.show = cmd.ev === "empty" ? "No one joined the race." : "The race was stopped."; cgEnd(""); return ""; }
      if (round && cmd.ev === "won") {
        const winner = String(cmd.user || "").slice(0, 40);
        const prize = num(cmd.prize) > 0 && yes(S().pointsOn) && !channelMode() ? Math.min(1000000, Math.floor(num(cmd.prize))) : 0;
        if (prize && winner) addPoints(String(cmd.login || winner), prize);
        round.show = Math.max(0, Math.floor(num(cmd.racers))) + " racers";
        cgEnd(winner);
        return "";
      }
      if (cmd.ev === "won") {
        const winner = String(cmd.user || "").slice(0, 40);
        if (!winner) return "";
        const prize = num(cmd.prize) > 0 && yes(S().pointsOn) && !channelMode() ? Math.min(1000000, Math.floor(num(cmd.prize))) : 0;
        if (prize) addPoints(String(cmd.login || winner), prize);
        if (cmd.say) reply(null, winner + " won Bumper Rally!" + (prize ? " (+" + prize + " " + pointsName() + ")" : ""), "all");
        fire("gamewon", { user: winner, amount: String(prize), message: "Bumper Rally", rawInput: String(num(cmd.racers)) + " racers", platform: "all", replay: true });
      } else if ((cmd.ev === "open" || cmd.ev === "boost") && cmd.say) {
        const text = String(cmd.text || "").trim().slice(0, 300);
        if (text) reply(null, text, "all");
      }
      return "";
    }
    // (Chat Pinball's page: a game started said in chat (with Say It in Chat on); a game over, its score shared:
    // each player given their share as points, the share said in chat, and A Chat Game Won's actions run for the
    // player who flipped the most. Each once a game, however many copies of the page are open)
    case "pinball": {
      const id = String(cmd.id || "") + ":" + String(cmd.ev || "");
      if (!cmd.id || pinballSeen.includes(id)) return "";
      pinballSeen.push(id); while (pinballSeen.length > 60) pinballSeen.shift();
      const round = cg.round && cg.round.game === "pinball" ? cg.round : null;
      if (round && cmd.ev === "stopped") { round.show = "The game was stopped."; cgEnd(""); return ""; }
      if (cmd.ev === "over") {
        const players = (Array.isArray(cmd.players) ? cmd.players : []).slice(0, 500).filter((p) => p && (p.login || p.user));
        const each = Math.max(0, Math.floor(num(cmd.share))), score = Math.max(0, Math.floor(num(cmd.score)));
        const prize = num(cmd.prize) > 0 && yes(S().pointsOn) && !channelMode() ? Math.min(100000, Math.floor(num(cmd.prize))) : 0;
        if (prize) for (const p of players) addPoints(String(p.login || p.user), prize);
        // (a Chat Games round of it: the shares given as above, then the round over, won by the top flipper)
        if (round) {
          const n = players.length;
          round.show = n ? (n === 1 ? "Scored " + commas(score) : n + " players shared " + commas(score) + ": " + commas(each) + " each") + (prize ? " (+" + prize + " " + pointsName() + (n > 1 ? " each)" : ")") : "") : "No one played.";
          cgEnd(String(cmd.top || "").slice(0, 40));
          return "";
        }
        if (cmd.say && players.length) {
          const n = players.length;
          reply(null, "Chat Pinball is over! " + (n === 1 ? String(players[0].user || players[0].login) + " scored " + commas(score) : n + " players share " + commas(score) + ": " + commas(each) + " each") + (prize ? " (+" + prize + " " + pointsName() + (n > 1 ? " each)" : ")") : ""), "all");
        }
        const top = String(cmd.top || "").slice(0, 40);
        if (top) fire("gamewon", { user: top, amount: String(prize), message: "Chat Pinball", rawInput: players.length + " players share " + score, platform: "all", replay: true });
      } else if (cmd.ev === "start" && cmd.say) {
        const text = String(cmd.text || "").trim().slice(0, 300);
        if (text) reply(null, text, "all");
      }
      return "";
    }
    // (Plunge It! and Pancake Tower's pages: their Chat Games round over. Plunge It!: cleared, everyone who
    // plunged in a hit gets the prize, and the top plunger wins the round. Pancake Tower: whoever tumbled it loses, the rest share the pot.
    // Each once a game, however many copies of the page are open)
    case "plunge":
    case "pancake": {
      const id = cmd.do + ":" + String(cmd.id || "") + ":" + String(cmd.ev || "");
      if (!cmd.id || playSeen.includes(id)) return "";
      playSeen.push(id); while (playSeen.length > 60) playSeen.shift();
      const round = cg.round && cg.round.game === cmd.do ? cg.round : null;
      if (!round) return "";
      if (cmd.ev === "stopped" || cmd.ev === "empty") { round.show = cmd.ev === "empty" ? "Nobody came to play." : "The game was stopped."; cgEnd(""); return ""; }
      if (cmd.ev !== "over") return "";
      let winner = String(cmd.winner || "").slice(0, 40); const text = String(cmd.text || "").slice(0, 120);
      if (cmd.do === "plunge") {
        const players = (Array.isArray(cmd.players) ? cmd.players : []).slice(0, 500).filter((p) => p && (p.login || p.user));
        const prize = winner && yes(S().pointsOn) && !channelMode() ? cgNum("gamesPrize", 25, 0, 1000000) : 0;
        if (prize) for (const p of players) if (String(p.user) !== winner) addPoints(String(p.login || p.user), prize);
        round.head = winner ? "Clog cleared! " + winner + " plunged the most!" : text || "The clog won.";
        round.show = winner ? players.length + (players.length === 1 ? " plunger" : " plungers") + (prize ? " (+" + prize + " " + pointsName() + " each)" : "") : String(cmd.clog || "");
      } else {
        // (Pancake Tower: whoever tumbled it gets nothing; everyone else who joined shares the pot, the prize once
        // for each player. Still standing at the end, everyone shares)
        const loser = String(cmd.loser || "").slice(0, 40);
        const players = (Array.isArray(cmd.players) ? cmd.players : []).slice(0, 500).filter((p) => p && (p.login || p.user));
        const safe = players.filter((p) => String(p.user) !== loser);
        const pot = yes(S().pointsOn) && !channelMode() ? cgNum("gamesPrize", 25, 0, 1000000) * players.length : 0;
        const each = safe.length ? Math.floor(pot / safe.length) : 0;
        if (each) for (const p of safe) addPoints(String(p.login || p.user), each);
        round.head = loser ? loser + " tumbled the tower!" : "The tower stands!";
        round.show = !players.length ? "No one played." : safe.length ? (safe.length === 1 ? String(safe[0].user) + " keeps it all" : safe.length + " players share it") + (each ? ": +" + each + " " + pointsName() + (safe.length > 1 ? " each" : "") : "") + "." : "No one's left to share it.";
        winner = "";
      }
      cgEnd(winner);
      return "";
    }
    case "delete":
      if (!cmd.id) throw new Error("that message has no id to delete it by");
      if (fromKick) await kx("DELETE", "chat/" + encodeURIComponent(cmd.id));
      else await hx("DELETE", "moderation/chat?" + twitchMod + "&message_id=" + encodeURIComponent(cmd.id));
      return "Deleted " + who + "'s message.";
    case "timeout":
    case "ban":
    case "unban": {
      const secs = Math.max(1, Math.min(1209600, Math.round(num(cmd.seconds)) || 600));
      if (fromKick) {
        if (!cmd.userId) throw new Error("Kick didn't say who that is");
        const body = { broadcaster_user_id: kickBroadcaster, user_id: Number(cmd.userId) };
        if (cmd.reason && cmd.do !== "unban") body.reason = String(cmd.reason).slice(0, 100);
        if (cmd.do === "unban") await kx("DELETE", "moderation/bans", body);
        else await kx("POST", "moderation/bans", Object.assign(body, cmd.do === "timeout" ? { duration: Math.max(1, Math.round(secs / 60)) } : {}));
      } else {
        const id = cmd.userId || (await twitchUserId(cmd.login || cmd.user));
        if (cmd.do === "unban") await hx("DELETE", "moderation/bans?" + twitchMod + "&user_id=" + id);
        else await hx("POST", "moderation/bans?" + twitchMod, { data: Object.assign({ user_id: id }, cmd.do === "timeout" ? { duration: secs } : {}, cmd.reason ? { reason: String(cmd.reason).slice(0, 500) } : {}) });
      }
      const long = secs % 3600 === 0 ? secs / 3600 + (secs === 3600 ? " hour" : " hours") : secs % 60 === 0 ? secs / 60 + (secs === 60 ? " minute" : " minutes") : secs + " seconds";
      return cmd.do === "timeout" ? "Timed out " + who + " for " + long + "." : cmd.do === "ban" ? "Banned " + who + "." : "Let " + who + " back in.";
    }
    case "rewidget":
    case "rerun": {
      const e = cmd.event || {};
      const ctx = { user: e.user || "", userId: e.userId || "", amount: e.amount || "", message: e.message || "", rawInput: e.rawInput || "", reward: e.reward || "", rewardId: e.rewardId || "", altCmd: e.altCmd || "", channel: e.channel || "", currency: e.currency || "", winner: e.winner || "", platform: e.platform || "twitch", replay: true };
      Object.assign(ctx, words(ctx.rawInput));
      suiteAgain(String(e.type || ""), ctx);
      // (its alert shown again: only the widgets with it)
      if (cmd.do === "rewidget") return "";
      const ran = fire(String(e.type || ""), ctx), what = e.type === "reward" && e.reward ? e.reward : e.type || "it";
      return (ran ? "Ran " + (ran === 1 ? "1 action" : ran + " actions") + " again for " + what : "No actions are set for " + what) + (ctx.user ? " (" + ctx.user + ")" : "") + ".";
    }
  }
  throw new Error("a dock can't " + cmd.do);
}

// ---------- donations: Streamlabs' and StreamElements' own sockets, and Ko-fi's webhook (through the relay) ----------
let tipSockets = [];

// A donation, from whichever: its alert (if alerts are on) and A Donation's actions
function onTip(user, amount, currency, message, from) {
  const value = String(Math.round(num(amount) * 100) / 100);
  if (S().alerts !== false) sendAlert({ type: "donation", user, amount: (currency ? currency + " " : "") + value, message });
  const ctx = { user, userId: "", amount: value, currency: currency || "", message: message || "", rawInput: message || "", platform: "all", service: from };
  Object.assign(ctx, words(ctx.rawInput));
  fire("donation", ctx);
}

// (each kept going: tried again a little later if it closes, while the chatbot runs)
function tipSocket(url, opened, onmessage, label) {
  const s = OmniPulse.socket(url);
  s.label = label;
  tipSockets.push(s);
  let ping = null;
  s.onmessage = (data) => { s.up = true; onmessage(s, String(data), (ms) => { if (ping) clearInterval(ping); ping = setInterval(() => s.send("2"), ms); }); };
  if (opened) opened(s);
  s.onclose = () => {
    if (ping) clearInterval(ping);
    tipSockets = tipSockets.filter((x) => x !== s);
    if (!stopped) setTimeout(() => { if (!stopped) tipConnect(label); }, 30000);
  };
}

function tipConnect(only) {
  const sl = String(S().streamlabsToken || "").trim(), se = String(S().streamelementsToken || "").trim();
  // Streamlabs: socket.io (its version 3): "0" opens (how often to ping), "42" an event
  if (sl && (!only || only === "streamlabs")) tipSocket("wss://sockets.streamlabs.com/socket.io/?token=" + encodeURIComponent(sl) + "&EIO=3&transport=websocket", null, (s, d, pings) => {
    if (d.startsWith("0{")) { try { pings(num(JSON.parse(d.slice(1)).pingInterval) || 25000); } catch (e) { pings(25000); } return; }
    if (!d.startsWith("42")) return;
    let m;
    try { m = JSON.parse(d.slice(2)); } catch (e) { return; }
    const e = m[1] || {};
    if (m[0] !== "event" || e.type !== "donation") return;
    for (const t of [].concat(e.message || [])) onTip(t.name || t.from || "Someone", t.amount, t.currency, t.message, "streamlabs");
  }, "streamlabs");
  // StreamElements: its Astro socket, tips' topic
  if (se && (!only || only === "streamelements")) tipSocket("wss://astro.streamelements.com", (s) => {
    s.send(JSON.stringify({ type: "subscribe", nonce: "omnipulse" + Date.now(), data: { topic: "channel.tips", token: se, token_type: "jwt" } }));
  }, (s, d) => {
    let m;
    try { m = JSON.parse(d); } catch (e) { return; }
    if (m.type === "error") { OmniPulse.app.say("StreamElements didn't take its token: " + ((m.data && m.data.message) || m.error || "check it in the chatbot's settings")).catch(() => {}); return; }
    if (m.type !== "message" || m.topic !== "channel.tips") return;
    const x = m.data || {}, t = x.donation || x;
    onTip((t.user && (t.user.username || t.user.name)) || t.username || t.name || "Someone", t.amount, t.currency, t.message, "streamelements");
  }, "streamelements");
  // Ko-fi: its webhook's deliveries, from the relay's socket for your hook; Ko-fi's Verification Token checked
  const kf = String(S().kofiUrl || "").trim(), kt = String(S().kofiToken || "").trim();
  const kofiKeep = (n) => { if (n == null) return; S().kofiLast = String(n); OmniPulse.app.saveSettings({ kofiLast: String(n) }).catch(() => {}); };
  if (kf && kt && (!only || only === "kofi")) tipSocket(kf.replace(/^http/, "ws") + "/ws", (s) => {
    // (the ones missed while it was off, after the last it had; the first time, none)
    s.send(JSON.stringify({ after: S().kofiLast ? num(S().kofiLast) : "now" }));
  }, (s, d, pings) => {
    let m;
    try { m = JSON.parse(d); } catch (e) { return; }
    if (m.caught) { pings(30000); if (!S().kofiLast) kofiKeep(m.n); return; }
    if (!m.data) return;
    kofiKeep(m.n);
    let k;
    try { k = JSON.parse(m.data); } catch (e) { return; }
    if (String(k.verification_token || "") !== kt) { OmniPulse.app.say("A Ko-fi tip came in with a different Verification Token, so it wasn't shown. Check the token in Tips and Donations.").catch(() => {}); return; }
    // (one from long ago (the app was off): counted, not alerted)
    if (Date.now() - num(m.got) > 10 * 60000) return;
    // (a private one: no name or message shown, as Ko-fi asks)
    const open = k.is_public !== false, msg = open ? String(k.message || "") : "";
    const kind = String(k.type || "Donation");
    const what = kind === "Subscription" ? (k.is_first_subscription_payment === false ? "Renewed their Ko-fi membership" : "Joined on Ko-fi" + (k.tier_name ? " (" + k.tier_name + ")" : "")) + (msg ? ": " + msg : "")
      : kind === "Shop Order" ? "Bought from the Ko-fi shop" + (msg ? ": " + msg : "")
      : kind === "Commission" ? "Commissioned you on Ko-fi" + (msg ? ": " + msg : "") : msg;
    onTip(open ? String(k.from_name || "Someone") : "Someone", k.amount, k.currency, what, "kofi");
  }, "kofi");
  // Kick's follows, from Kick's own webhooks (on the relay, as these)
  if (!only || only === "kick") kickHook().catch((e) => OmniPulse.log("kick follows: " + e.message));
  // Throne and Fourthwall: their webhooks' deliveries, from the relay's socket for each hook (as Ko-fi's)
  hookSocket("throne", yes(S().throneOn) && String(S().throneUrl || "").trim(), only, (data) => {
    let t;
    try { t = JSON.parse(data); } catch (e) { return; }
    const d = t.data || {}, who = String(d.gifter_username || "Someone"), msg = String(d.message || "");
    const cents = (v) => num(v) / 100, item = String(d.item_name || "a gift");
    if (t.event_type === "gift_purchased") onTip(who, cents(d.price), d.currency, (d.is_surprise_gift ? "Sent you a surprise gift" : "Gifted you " + item) + " on Throne" + (msg ? ": " + msg : ""), "throne");
    else if (t.event_type === "contribution_purchased") onTip(who, cents(d.amount), d.currency, "Chipped in for " + item + " on Throne" + (msg ? ": " + msg : ""), "throne");
    else if (t.event_type === "gift_crowdfunded") onTip(d.gifter_username ? who : "Chat", cents(d.price), d.currency, (d.is_surprise_gift ? "A surprise gift" : item) + " was fully funded on Throne!", "throne");
  });
  const fwSecret = String(S().fourthwallSecret || "").trim();
  hookSocket("fourthwall", fwSecret && String(S().fourthwallUrl || "").trim(), only, (data) => {
    let w;
    try { w = JSON.parse(data); } catch (e) { return; }
    // (your shop's signature: made with its secret, so only Fourthwall could have sent it)
    if (hmacB64(fwSecret, String(w.body || "")) !== String(w.sig || "")) { OmniPulse.app.say("A Fourthwall delivery came in with a different signature, so it wasn't shown. Check the secret in Tips and Donations.").catch(() => {}); return; }
    let f;
    try { f = JSON.parse(w.body); } catch (e) { return; }
    const d = f.data || {}, total = (d.amounts && d.amounts.total) || {}, msg = String(d.message || "");
    const who = String(d.username || d.nickname || "Someone");
    if (f.type === "DONATION") onTip(who, total.value, total.currency, msg, "fourthwall");
    else if (f.type === "ORDER_PLACED") onTip(who, total.value, total.currency, "Bought from your Fourthwall shop" + (msg ? ": " + msg : ""), "fourthwall");
    else if (f.type === "GIFT_PURCHASE") onTip(who, total.value, total.currency, "Gifted " + (num(d.quantity) > 1 ? d.quantity + " of " : "") + String((d.offer && d.offer.name) || "something") + " from your shop" + (msg ? ": " + msg : ""), "fourthwall");
    else if (f.type === "SUBSCRIPTION_PURCHASED") onTip(who, "", "", "Joined your Fourthwall membership", "fourthwall");
  });
}

// A webhook's deliveries, kept on the relay (Throne's, Fourthwall's): the ones missed while it was off after the
// last it had (the first time, none); one from long ago counted, not alerted; each delivery once
function hookSocket(id, url, only, take) {
  if (!url || (only && only !== id)) return;
  const lastKey = id + "Last", keep = (n) => { if (n == null) return; S()[lastKey] = String(n); OmniPulse.app.saveSettings({ [lastKey]: String(n) }).catch(() => {}); };
  tipSocket(String(url).replace(/^http/, "ws") + "/ws", (s) => {
    s.send(JSON.stringify({ after: S()[lastKey] ? num(S()[lastKey]) : "now" }));
  }, (s, d, pings) => {
    let m;
    try { m = JSON.parse(d); } catch (e) { return; }
    if (m.caught) { pings(30000); if (!S()[lastKey]) keep(m.n); return; }
    if (!m.data) return;
    keep(m.n);
    if (Date.now() - num(m.got) > 10 * 60000) return;
    take(m.data);
  }, id);
}

// HMAC-SHA256 of a message with a key, as base64 (Fourthwall's signature)
function hmacB64(key, message) {
  let k = Array.from(utf8(key));
  if (k.length > 64) k = Array.from(sha256(k));
  // (as lists of bytes, as sha256 takes them)
  const pad = (x) => Array.from({ length: 64 }, (_, i) => (k[i] || 0) ^ x);
  return b64(sha256(pad(0x5c).concat(Array.from(sha256(pad(0x36).concat(Array.from(utf8(message))))))));
}

function stopAll() {
  stopped = true;
  timers.forEach((id) => clearInterval(id));
  timers = [];
  if (pointsTimer) { clearInterval(pointsTimer); pointsTimer = null; }
  if (kickRefresh) { clearInterval(kickRefresh); kickRefresh = null; }
  if (viewersTimer) { clearInterval(viewersTimer); viewersTimer = null; }
  if (adTimer) { clearInterval(adTimer); adTimer = null; }
  for (const c of guestConns.values()) for (const s of [c.chat, c.events]) { if (s) { s.onclose = null; s.close(); } }
  guestConns.clear();
  for (const c of kickGuestConns.values()) { if (c.refresh) clearInterval(c.refresh); if (c.s) { c.s.onclose = null; c.s.close(); } }
  kickGuestConns.clear();
  for (const s of [chat, botChat, events, obs, kick, meld, slobs, vts, wl]) { if (s) { s.onclose = null; s.close(); } }
  chat = botChat = events = obs = kick = meld = slobs = vts = wl = null;
  meldReady = slobsReady = vtsReady = wlReady = false;
  vtsAsked = false;
  ytStop();
  ttStop();
  for (const s of tipSockets) { s.onclose = null; s.close(); }
  for (const d of Object.values(duels)) clearTimeout(d.off);
  if (trivia) clearTimeout(trivia.off);
  duels = {}; heists = {}; trivia = null;
  if (tune) { clearInterval(tune.tick); tune = null; OmniPulse.app.tuneMask(false).catch(() => {}); }
  tipSockets = [];
  obsReady = false; obsState = "disconnected"; obsWhy = ""; obsTries = 0;
}

function restart() { start().catch((e) => OmniPulse.log("start: " + e.message)); }

OmniPulse.register({
  start() { restart(); return true; },
  dock(cmd) { return dockDo(cmd || {}); },
  // (Category Switching's page: a category searched for; signed: whether there's an account to search with)
  async catFind(q) { return { signed: !!((S().userId && apiToken) || S().kickToken), list: await catFind(String(q || "").trim().slice(0, 80)) }; },
  // (what OmniPulse hears on your TikTok LIVE, an event at a time)
  tiktok(ev) { ttEvent(ev); return true; },
  suiteTest(kind) { return suiteTest(String(kind || "")); },
  // (Quotes, from its page in the app: one added, its words changed, one taken away, its media set or taken
  // off ({ kind: "pic" | "video" | "audio", src, secs, name }; no kind: none), one shown on stream now)
  async quoteAdd(v) {
    const q = await quoteAddNew(v && v.text, "");
    return q ? "Quote #" + q.n + " added." :"Type the quote first.";
  },
  async quoteEdit(v) {
    const list = quotesAll(), q = list.find((x) => x.n === Number(v && v.n));
    const t = String((v && v.text) || "").replace(/\s+/g, " ").trim().slice(0, 400);
    if (!q) return "That quote isn't there any more.";
    if (!t) return "A quote needs words. To take it away, use its bin.";
    if (q.text === t) return "";
    q.text = t;
    await quotesKeep(list);
    return "Quote #" + q.n + " changed.";
  },
  async quoteDel(v) {
    const list = quotesAll(), n = Number(v && v.n);
    if (!list.some((x) => x.n === n)) return "That quote isn't there any more.";
    await quotesKeep(list.filter((x) => x.n !== n));
    return "Quote #" + n + " taken away. The others keep their numbers.";
  },
  async quoteMedia(v) {
    const list = quotesAll(), q = list.find((x) => x.n === Number(v && v.n));
    if (!q) return "That quote isn't there any more.";
    const kind = String((v && v.kind) || "");
    if (!kind) { delete q.media; await quotesKeep(list); return "Quote #" + q.n + " has no media now."; }
    if (!["pic", "video", "audio"].includes(kind) || !/^\/overlay\/[A-Za-z0-9.]+$/.test(String(v.src || ""))) return "That file can't be used.";
    q.media = { kind, src: String(v.src), secs: Math.max(0, num(v.secs)), name: String(v.name || "").slice(0, 60) };
    await quotesKeep(list);
    return "Quote #" + q.n + " now plays " + (kind === "audio" ? "its sound" : kind === "video" ? "its video" : "its GIF") + " on stream.";
  },
  quoteTry(v) {
    const got = quotePick(String(Number(v && v.n) || ""));
    if (got.miss) return got.miss;
    if (!quotesShown()) return "Switch Quotes on first (and its widget, in the Widgets list).";
    quoteShow(got.q, "You", "twitch");
    return "Showing quote #" + got.q.n + " on stream.";
  },
  // (the Single Monitor overlay (WIP): how your streaming software is now, for its scenes and keys; one of its keys pressed)
  async overlayState(mic) { return ovState(mic); },
  async overlayDo(what, mic) { return ovDo(String(what || ""), mic); },
  suiteShoutout() { return shoutout(); },
  // (the games from a Stream Deck key: a Chat Games break started or stopped, a round played or ended, the
  // wheel spun, a Name That Tune round)
  gameDo(what) {
    switch (String(what || "")) {
      case "break": return cgBreak();
      case "round": return suiteTest(cgKinds().length > 1 && funOn("gamesWheel") ? "gameswheel" : "games");
      case "end": if (!cg.round) return "No round's on."; cgEnd(""); return "The round's over.";
      case "spin": return suiteTest("wheel");
      case "tune": return suiteTest("tune");
    }
    return "That isn't one of the games.";
  },
  suiteTimer(what) { return timerDo(String(what || "").split(":")[0], num(String(what || "").split(":")[1])) || "Done."; },
  suiteRefresh() { suitePush(); return "ok"; },
  // (the Webcam Overlay and the HUD frames as they'd be with these settings over the saved ones: for their live
  // previews in the app, while a page has changes not saved yet; nothing's kept)
  creatorsWith(vals) {
    const s = OmniPulse.settings, was = {}, add = vals && typeof vals === "object" ? vals : {};
    for (const k of Object.keys(add)) { was[k] = Object.prototype.hasOwnProperty.call(s, k) ? { v: s[k] } : null; s[k] = add[k]; }
    let out;
    try { out = { list: [camOverlay(), hudSet(), sceneSet(), sceneSet(true)] }; } finally { for (const k of Object.keys(was)) { if (was[k]) s[k] = was[k].v; else delete s[k]; } }
    return out;
  },
  // the Actions page's pickers: your rewards on Twitch and Kick, and OBS's scenes and sources (each one only
  // if it's reachable now)
  async pickLists() {
    // (and what couldn't be read, and why: Look Again says so)
    const out = { rewards: [], scenes: [], sources: [], errors: [], asked: [] };
    const jobs = [];
    if (S().token && S().userId) { out.asked.push("twitch"); jobs.push(helix("GET", "channel_points/custom_rewards?broadcaster_id=" + S().userId).then((j) => (j.data || []).forEach((r) => out.rewards.push({ platform: "twitch", id: r.id, title: r.title, cost: r.cost }))).catch((e) => out.errors.push("Twitch: " + e.message))); }
    if (S().kickToken) { out.asked.push("kick"); jobs.push(kickApi("GET", "channels/rewards").then((j) => (j.data || []).forEach((r) => out.rewards.push({ platform: "kick", id: String(r.id), title: r.title, cost: r.cost }))).catch((e) => out.errors.push("Kick: " + e.message))); }
    if (obs && obsReady) {
      jobs.push(obsCall("GetSceneList").then((d) => { out.scenes = (d.scenes || []).map((x) => x.sceneName).reverse(); }).catch(() => {}));
      jobs.push(obsCall("GetInputList").then((d) => { out.sources = (d.inputs || []).map((x) => x.inputName).sort((a, b) => a.localeCompare(b)); }).catch(() => {}));
    }
    // (Meld Studio's, from its session as it is; Streamlabs Desktop's, asked for)
    if (meldReady) {
      const all = Object.values(meldItems());
      const names = (t) => [...new Set(all.filter((x) => x.type === t).sort((a, b) => num(a.index) - num(b.index)).map((x) => String(x.name || "")).filter(Boolean))];
      Object.assign(out, { meldScenes: names("scene"), meldLayers: names("layer"), meldEffects: names("effect"), meldTracks: names("track") });
    }
    if (slobsReady) {
      jobs.push(slobsCall("getScenes", "ScenesService").then((l) => { out.slobsScenes = (l || []).map((x) => x.name); }).catch(() => {}));
      jobs.push(slobsCall("getSources", "SourcesService").then((l) => { out.slobsSources = [...new Set((l || []).map((x) => x.name))].sort((a, b) => a.localeCompare(b)); }).catch(() => {}));
    }
    await Promise.all(jobs);
    return out;
  },
  // a new Channel Points reward, from the Actions page's wizard: on Twitch, Kick or both
  async createReward(f) {
    const made = [], failed = [];
    if (f.where !== "kick") {
      try {
        if (!S().token) throw new Error("sign in to Twitch first");
        const body = { title: String(f.title).slice(0, 45), cost: Math.max(1, Math.round(num(f.cost))), prompt: String(f.prompt || "").slice(0, 200), is_user_input_required: !!f.input, background_color: f.colour,
          is_global_cooldown_enabled: num(f.cooldown) > 0, global_cooldown_seconds: Math.max(1, Math.round(num(f.cooldown))),
          is_max_per_stream_enabled: num(f.perStream) > 0, max_per_stream: Math.max(1, Math.round(num(f.perStream))),
          is_max_per_user_per_stream_enabled: num(f.perUser) > 0, max_per_user_per_stream: Math.max(1, Math.round(num(f.perUser))),
          should_redemptions_skip_request_queue: !!f.skip };
        const j = await helix("POST", "channel_points/custom_rewards?broadcaster_id=" + S().userId, body);
        const r = (j.data || [])[0];
        if (!r) throw new Error("Twitch didn't say");
        made.push({ platform: "twitch", id: r.id });
      } catch (e) { failed.push("Twitch: " + e.message); }
    }
    if (f.where !== "twitch") {
      try {
        if (!S().kickToken) throw new Error("sign in to Kick first");
        const j = await kickApi("POST", "channels/rewards", { title: String(f.title).slice(0, 50), cost: Math.max(1, Math.round(num(f.cost))), description: String(f.prompt || ""), is_user_input_required: !!f.input, background_color: f.colour, should_redemptions_skip_request_queue: !!f.skip });
        const r = j.data || {};
        if (!r.id) throw new Error("Kick didn't say");
        made.push({ platform: "kick", id: String(r.id) });
      } catch (e) { failed.push("Kick: " + e.message + (/403|scope|permission/i.test(e.message) ? " (sign in to Kick again in the Suite, for the permission)" : "")); }
    }
    return { made, failed: failed.join("; ") };
  },
  signInChannel(values) { return signIn("channel", TWITCH_SCOPES_CHANNEL, values); },
  signInBot(values) { return signIn("bot", TWITCH_SCOPES_BOT, values); },
  signInChannelCopy(values) { return signIn("channel", TWITCH_SCOPES_CHANNEL, values, true); },
  signInBotCopy(values) { return signIn("bot", TWITCH_SCOPES_BOT, values, true); },
  signInKick(values) { return signInKick(values); },
  makePointRewards(values) { return makePointRewards(values); },
  signInKickCopy(values) { return signInKick(values, true); },
  signInKickBot(values) { return signInKick(values, false, "bot"); },
  signInKickBotCopy(values) { return signInKick(values, true, "bot"); },
  async signOutChannel() { return signOutOf({ token: "", refresh: "", login: "", userId: "" }, "Signed your channel out of Twitch."); },
  async signOutBot() { return signOutOf({ botToken: "", botRefresh: "", botLogin: "" }, "Signed the bot out of Twitch."); },
  async signOutKickChannel() { return signOutOf({ kickToken: "", kickRefreshToken: "", kickUserId: "", kickLogin: "", kickHookUrl: "", kickHookFor: "", kickLast: "" }, "Signed your channel out of Kick."); },
  async signOutKickBot() { return signOutOf({ kickBotToken: "", kickBotRefreshToken: "", kickBotLogin: "" }, "Signed the bot out of Kick."); },
  // (Co-Stream: the guest's accounts; and the event over: every one of them signed out and forgotten)
  signInGuest(values) { return signIn("guest", TWITCH_SCOPES_CHANNEL, values); },
  signInGuestCopy(values) { return signIn("guest", TWITCH_SCOPES_CHANNEL, values, true); },
  // (one guest signed out: by the login (Twitch) or slug (Kick) the page names in guestOut)
  async signOutGuest(values) {
    const who = String((values && values.guestOut) || "").toLowerCase();
    await saveGuests(guests().filter((g) => !(g.plat === "twitch" && String(g.login).toLowerCase() === who)));
    restart();
    return "Signed " + (who || "the guest") + " out of Twitch.";
  },
  // (a guest's channel added by its name, nothing signed in: { plat: twitch | kick | youtube, name: typed, or a link })
  async guestAdd(v) {
    v = v && typeof v === "object" ? v : {};
    const plat = String(v.plat || ""), raw = String(v.name || "").trim().replace(/[/]+$/, "");
    const tail = raw.replace(/^https?:[/][/]/i, "").replace(/^(www[.]|m[.])/i, "").replace(/^(twitch[.]tv|kick[.]com|youtube[.]com)[/]/i, "").replace(/[?#].*$/, "");
    if (!tail) return "Type their channel's name first.";
    if (plat === "twitch") {
      const name = tail.split("/")[0].replace(/^@/, "").toLowerCase();
      if (!/^[a-z0-9_]{2,25}$/.test(name)) return "That isn't a Twitch name: letters, numbers and _ only.";
      if (name === String(S().login || "").toLowerCase()) return "That's your own channel.";
      if (guests().some((g) => g.plat === "twitch" && String(g.login).toLowerCase() === name)) return name + " is already a guest.";
      let userId = "", shown = name;
      if (apiToken) {
        try { const u = ((await helix("GET", "users?login=" + encodeURIComponent(name))).data || [])[0]; if (!u) return "Twitch has no channel called " + name + "."; userId = String(u.id || ""); shown = u.display_name || name; } catch (e) {}
      }
      await guestKeep({ plat: "twitch", login: shown, userId, token: "", refresh: "", byName: true });
      restart();
      return "Added " + shown + " on Twitch. You get their chat. Their follows, subs and bits need their sign-in.";
    }
    if (plat === "kick") {
      const name = tail.split("/")[0].replace(/^@/, ""), slug = name.toLowerCase().replace(/_/g, "-");
      if (!/^[a-z0-9-]{2,40}$/.test(slug)) return "That isn't a Kick name.";
      if (slug === String(S().kickChannel || "").toLowerCase() || name.toLowerCase() === String(S().kickLogin || "").toLowerCase()) return "That's your own channel.";
      if (guests().some((g) => g.plat === "kick" && g.slug === slug)) return name + " is already a guest.";
      const r = await OmniPulse.fetch("https://kick.com/api/v2/channels/" + encodeURIComponent(slug), { headers: { Accept: "application/json", "User-Agent": "OmniPulse" } });
      if (r.status === 404) return "Kick has no channel called " + name + ".";
      await guestKeep({ plat: "kick", slug, login: name, userId: "", token: "", refresh: "", byName: true });
      restart();
      return "Added " + name + " on Kick. You get their chat and alerts.";
    }
    if (plat === "youtube") {
      const part = tail.replace(/^channel[/]/i, "").split("/")[0];
      const chan = /^UC[A-Za-z0-9_-]{20,}$/.test(part) ? part : "@" + part.replace(/^@/, "");
      if (chan.startsWith("@") && !/^@[A-Za-z0-9_.-]{3,30}$/.test(chan)) return "That isn't a YouTube name. Use their @name, or their channel's link.";
      const slug = chan.toLowerCase();
      if (slug === ytChannelUrl(S().ytChannel).replace(/^.*[/]/, "").toLowerCase()) return "That's your own channel.";
      if (guests().some((g) => g.plat === "youtube" && g.slug === slug)) return chan + " is already a guest.";
      await guestKeep({ plat: "youtube", slug, login: chan, userId: "", token: "", refresh: "", byName: true });
      restart();
      return "Added " + chan + " on YouTube. Their chat comes in once they're live. It's read only.";
    }
    return "Pick where they stream first.";
  },
  async signOutYouTubeGuest(values) {
    const who = String((values && values.guestOut) || "").toLowerCase();
    await saveGuests(guests().filter((g) => !(g.plat === "youtube" && g.slug === who)));
    restart();
    return "Took " + (who || "the guest") + " away.";
  },
  signInKickGuest(values) { return signInKick(values, false, "guest"); },
  signInKickGuestCopy(values) { return signInKick(values, true, "guest"); },
  async signOutKickGuest(values) {
    const who = String((values && values.guestOut) || "").toLowerCase();
    await saveGuests(guests().filter((g) => !(g.plat === "kick" && g.slug === who)));
    restart();
    return "Signed " + (who || "the guest") + " out of Kick.";
  },
  async sharedOff() {
    return signOutOf({ sharedOn: false, sharedGuests: "[]" }, "Co-Stream is off. The guests' accounts are signed out and forgotten.");
  },
  tryChat(text, platform, asMod, real) { return tryChat(text, platform, asMod, real); },
  // (settings that change only how things look or behave, saved: taken as they are, nothing restarted, the
  // widgets sent them at once)
  applySettings(vals) {
    if (vals && typeof vals === "object") Object.assign(OmniPulse.settings, vals);
    suitePush();
    return "Saved.";
  },
  status() {
    const tip = (label) => tipSockets.some((x) => x.label === label && x.up);
    return {
      running: !stopped,
      twitch: { clientId: !!String(S().twitchClientId || "").trim(), login: S().login || "", name: myName, bot: S().botLogin || "", up: !!(chat && chat.up) },
      shared: { on: sharedOn(), guests: guests().map((g) => ({ plat: g.plat, name: g.plat === "twitch" ? g.login : g.slug, up: g.plat === "kick" ? !!((kickGuestConns.get(g.slug) || {}).s || {}).up : g.plat === "youtube" ? !!(ytReaders.get(g.slug) || {}).yt : !!((guestConns.get(String(g.login).toLowerCase()) || {}).chat || {}).up })) },
      kick: { on: yes(S().kickOn), app: !!String(S().kickClientId || "").trim() && (!!String(S().kickClientSecret || "").trim() || !!String(S().kickRelay || "").trim()), login: S().kickLogin || "", bot: S().kickBotLogin || "", channel: S().kickChannel || "", up: !!(kick && kick.up) },
      obs: { on: yes(S().obsOn), up: !!obsReady, state: yes(S().obsOn) ? obsState : "disconnected", why: obsWhy, scenes: obsSceneNames },
      meld: { on: yes(S().meldOn), up: !!meldReady },
      vts: { on: yes(S().vtsOn), up: !!vtsReady },
      wavelink: { on: yes(S().wlOn), up: !!wlReady },
      youtube: { on: ytOn(), up: ytUp },
      tiktok: { on: ttOn(), up: ttUp },
      slobs: { on: yes(S().slobsOn), up: !!slobsReady },
      streamlabs: { on: !!String(S().streamlabsToken || "").trim(), up: tip("streamlabs") },
      streamelements: { on: !!String(S().streamelementsToken || "").trim(), up: tip("streamelements") },
      kofi: { on: !!String(S().kofiUrl || "").trim() && !!String(S().kofiToken || "").trim(), up: tip("kofi") },
      throne: { on: yes(S().throneOn) && !!String(S().throneUrl || "").trim(), up: tip("throne") },
      fourthwall: { on: !!String(S().fourthwallUrl || "").trim() && !!String(S().fourthwallSecret || "").trim(), up: tip("fourthwall") },
      counts, recent: recent.slice(-12).reverse(), history: history.slice().reverse(), actions: { all: all.length, on: live.length },
    };
  },
  async signOutKick() {
    const none = { kickToken: "", kickRefreshToken: "", kickUserId: "", kickLogin: "", kickBotToken: "", kickBotRefreshToken: "", kickBotLogin: "", kickHookUrl: "", kickHookFor: "", kickLast: "" };
    await OmniPulse.app.saveSettings(none);
    Object.assign(OmniPulse.settings, none);
    restart();
    return "Signed out of Kick.";
  },
  // the Actions page: its actions as they're changed (kept by the app), and Run Now
  setActions(list) { OmniPulse.settings.actions = list; loadActions(); return true; },
  // (Smart Scenes: one of them, by its id or its name; and your category now, for its page)
  async smartScene(which) { return smartGo(String(which || "")); },
  smartWhere(b, games, last) { return smartPick(b, games, last); },
  async smartCategory() { return (await smartGames())[0] || ""; },
  // (OBS's sign-in, for its test)
  obsAuth(password, salt, challenge) { return obsAuth(password, salt, challenge); },
  async runAction(name, typed) {
    loadActions();
    const a = all.find((x) => String(x.name || "").toLowerCase() === String(name || "").toLowerCase());
    if (!a) return "There's no action called " + name + ".";
    if (!chat && !obs && !kick) return "Not in your chat yet: sign in to Twitch or Kick first (in the chatbot's settings).";
    await run(a, Object.assign({ user: S().login || S().kickLogin || "", rawInput: typed || "", message: typed || "", platform: "all" }, words(typed || "")));
    return "Ran " + a.name + ".";
  },
  // the app's own: a song starting, a song requested
  appEvent(kind, data) {
    const d = data || {};
    // (a game controller's button: on this one or any, pressed or let go)
    if (kind === "pad") {
      for (const a of live) {
        const t = a.trigger;
        if (t.type !== "pad" || String(t.button || "A") !== d.button || (t.when === "release") !== !!d.up) continue;
        if (t.pad && t.pad !== "any" && String(t.pad) !== String(d.pad)) continue;
        run(a, { user: S().login || S().kickLogin || "", platform: "all", button: d.button, controller: String(d.pad) });
      }
      return true;
    }
    // (MIDI: a note or a control, on a channel (or any), its number (or any))
    if (kind === "midi") {
      for (const a of live) {
        const t = a.trigger;
        if (t.type !== "midi") continue;
        const want = t.kind || "note";
        if (want !== d.kind) continue;
        if (String(t.channel || "").trim() && num(t.channel) !== num(d.channel)) continue;
        if (String(t.number || "").trim() && num(t.number) !== num(d.number)) continue;
        if (String(t.device || "").trim() && !String(d.device).toLowerCase().includes(String(t.device).trim().toLowerCase())) continue;
        run(a, { user: S().login || S().kickLogin || "", platform: "all", mididevice: d.device, midichannel: String(d.channel), midinumber: String(d.number), midivalue: String(d.value) });
      }
      return true;
    }
    // (a voice command: one of its phrases, heard)
    if (kind === "voice") {
      const said = String(d.phrase || "").trim().toLowerCase();
      for (const a of live) {
        if (a.trigger.type !== "voice") continue;
        if (!String(a.trigger.phrase || "").split(",").some((p) => p.trim().toLowerCase() === said)) continue;
        run(a, { user: S().login || S().kickLogin || "", platform: "all", phrase: d.phrase });
      }
      return true;
    }
    if (kind === "web") {
      const want = String(d.name || "").trim().toLowerCase();
      const hits = live.filter((a) => a.trigger.type === "web" && String(a.trigger.name || a.name || "").trim().toLowerCase() === want);
      hits.forEach((a) => run(a, Object.assign({ user: d.user || "", rawInput: d.input || "", message: d.input || "", platform: "all" }, words(d.input || ""))));
      return hits.length ? "Ran " + hits.map((a) => a.name).join(", ") + "." : "There's no action called " + d.name + " with A Web Address as its trigger.";
    }
    if (kind === "process") {
      const plain = (n) => String(n || "").trim().toLowerCase().replace(/^.*[\\/]/, "").replace(/\.exe$/, "");
      const when = d.when === "stop" ? "stop" : "start";
      for (const a of live) if (a.trigger.type === "process" && plain(a.trigger.name) === plain(d.name) && (a.trigger.when === "stop" ? "stop" : "start") === when) run(a, { user: S().login || S().kickLogin || "", platform: "all", path: d.path || "", process: d.name || "" });
      return true;
    }
    // (a file in a watched folder: added, changed or removed)
    if (kind === "file") {
      const norm = (f) => String(f || "").trim().replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
      const like = (pat, name) => {
        const p = String(pat || "*").trim() || "*";
        const re = new RegExp("^" + p.toLowerCase().replace(/[.+^${}()|[\]\\]/g, "\\$&").replace(/\*/g, ".*").replace(/\?/g, ".") + "$");
        return re.test(String(name || "").toLowerCase());
      };
      for (const a of live) {
        const t = a.trigger;
        if (t.type !== "file" || norm(t.folder) !== norm(d.folder) || !like(t.pattern, d.name)) continue;
        if (t.change && t.change !== "any" && t.change !== d.change) continue;
        run(a, { user: S().login || S().kickLogin || "", platform: "all", file: d.file || "", fileName: d.name || "", change: d.change || "" });
      }
      return true;
    }
    if (kind === "hotkey") {
      const keys = (k) => String(k || "").toLowerCase().replace(/\s+/g, "").replace(/win|windows|cmd|command/g, "super").replace(/control/g, "ctrl");
      for (const a of live) if (a.trigger.type === "hotkey" && keys(a.trigger.keys) === keys(d.keys) && (a.trigger.when === "release") === !!d.up) run(a, { user: S().login || S().kickLogin || "", platform: "all" });
      return true;
    }
    // (a new song: the skip votes start again)
    if (kind === "start") {
      fun.votes.clear();
      fun.song = [d.title, d.artist].filter(Boolean).join(" — ");
      if (fun.song) credit("song", fun.song);
      // (Name That Tune: the song it's on; a new one mid-round ends it, with the answer)
      if (tune && d.title !== tune.full) tuneEnd(null);
      fun.title = d.title || "";
      fun.artist = d.artist || "";
      suitePush();
    }
    for (const a of live) {
      if (a.trigger.type !== "song" || (a.trigger.when || "start") !== kind) continue;
      run(a, { user: d.user || "", song: d.title || "", artist: d.artist || "", platform: "all" });
    }
    return true;
  },
  async signOut() {
    stopAll();
    const none = { token: "", refresh: "", login: "", userId: "", botToken: "", botRefresh: "", botLogin: "" };
    await OmniPulse.app.saveSettings(none);
    Object.assign(OmniPulse.settings, none);
    return "Signed out of Twitch.";
  },
});
