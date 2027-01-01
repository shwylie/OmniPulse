// The Desk Pet's own page (crates/core/widget/cat.html, with ?dance), run without a browser: just enough of one for
// what it draws with, its clock moved by hand, and its picture read back as SVG. For the app's own visualiser, so the
// pet there is always the one on your stream (petdance.rs): petSet(its settings), petSong(a beat's length; 0: not known
// yet), petBar() (the next beat's a bar's first, right now), petStep(ms), petSvg()
var __t = 1, __raf = [], __timers = [];
(function (g) {
  function Node(tag) { this.tag = tag; this.at = {}; this.children = []; this.parentNode = null; this.style = {}; this.text = null; }
  Node.prototype = {
    setAttribute: function (k, v) { this.at[k] = String(v); },
    getAttribute: function (k) { return k in this.at ? this.at[k] : null; },
    removeAttribute: function (k) { delete this.at[k]; },
    remove: function () { var p = this.parentNode; if (p) { p.children.splice(p.children.indexOf(this), 1); this.parentNode = null; } },
    appendChild: function (c) { c.remove(); c.parentNode = this; this.children.push(c); return c; },
    insertBefore: function (c, b) { if (c === b) return c; c.remove(); var i = b ? this.children.indexOf(b) : -1; c.parentNode = this; if (i < 0) this.children.push(c); else this.children.splice(i, 0, c); return c; },
    replaceChildren: function () { while (this.children.length) this.children[0].remove(); },
    querySelector: function (tag) { for (var i = 0; i < this.children.length; i++) { var c = this.children[i]; if (c.tag === tag) return c; c = c.querySelector(tag); if (c) return c; } return null; },
    getContext: function () { return { measureText: function (s) { return { width: String(s).length * 55, actualBoundingBoxAscent: 72, actualBoundingBoxDescent: 0 }; } }; },
    getBBox: function () { return { x: 0, y: 0, width: 0, height: 0 }; },
  };
  Object.defineProperty(Node.prototype, "firstChild", { get: function () { return this.children[0] || null; } });
  Object.defineProperty(Node.prototype, "lastChild", { get: function () { return this.children[this.children.length - 1] || null; } });
  Object.defineProperty(Node.prototype, "textContent", { get: function () { return this.text || ""; }, set: function (v) { this.replaceChildren(); this.text = v === "" ? null : String(v); } });
  var esc = function (s) { return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/"/g, "&quot;"); };
  // (what isn't shown isn't written; nor its words: the visualiser's pet has none)
  Node.prototype.out = function () {
    if (this.at.class === "off" || this.style.display === "none" || this.tag === "text") return "";
    var s = "<" + this.tag, k;
    for (k in this.at) if (k !== "class") s += " " + (k === "href" ? "xlink:href" : k) + '="' + esc(this.at[k]) + '"';
    if (!this.children.length) return s + "/>";
    s += ">";
    for (var i = 0; i < this.children.length; i++) s += this.children[i].out();
    return s + "</" + this.tag + ">";
  };
  var root = new Node("svg"), head = new Node("head");
  g.window = g;
  g.innerWidth = 800; g.innerHeight = 600; g.devicePixelRatio = 1;
  g.location = { search: "?dance=1", pathname: "/pet", hash: "" };
  g.document = { head: head, documentElement: new Node("html"), body: new Node("body"), createElementNS: function (n, t) { return new Node(t); }, createElement: function (t) { return new Node(t); }, getElementById: function (id) { return id === "s" ? root : null; }, addEventListener: function () {} };
  g.addEventListener = function () {};
  g.performance = { now: function () { return __t; } };
  // (a made-up clock: the same song gives the same pictures every time)
  Date.now = function () { return 1700000000000 + __t; };
  var seed = 7;
  Math.random = function () { seed = (seed * 16807) % 2147483647; return seed / 2147483647; };
  g.requestAnimationFrame = function (f) { __raf.push(f); return __raf.length; };
  g.setTimeout = function (f, ms) { __timers.push([__t + (ms || 0), f]); return __timers.length; };
  g.setInterval = function () { return 0; };
  g.clearTimeout = g.clearInterval = function () {};
  g.URLSearchParams = function (s) { this.has = function (k) { return new RegExp("[?&]" + k + "\\b").test(s); }; this.get = function (k) { var m = new RegExp("[?&]" + k + "=([^&]*)").exec(s); return m ? m[1] : null; }; };
  g.fetch = function (u) {
    var now = {};
    if (u.indexOf("/pet.json") === 0) {
      now = { t: __t, k: { n: [0, 0], h: [0, 0], z: [0, 3] }, m: { x: 0, y: 0 }, idle: null, o: JSON.parse(opts), s: { on: song !== null } };
      if (song) { now.s.b = (__t - from) / song; now.s.p = song; now.s.l = 0.65; }
    } else if (u.indexOf("/vis/frame.json") === 0) now = { playing: song !== null };
    return Promise.resolve({ ok: true, json: function () { return Promise.resolve(now); } });
  };
  var opts = "{}", song = null, from = 0;
  g.petSet = function (o) { opts = JSON.stringify(o); };
  g.petSong = function (ms) { song = ms; from = __t; };
  // (on to where a bar starts, at this moment)
  g.petBar = function () { while (Math.abs(((__t - from) / song) % 4) > 0.02) g.petStep(5); };
  // (moved on by `ms`: what's due, then a frame. The app runs what's promised between one and the next)
  g.petStep = function (ms) {
    __t += ms;
    var due = __timers.filter(function (x) { return x[0] <= __t; });
    __timers = __timers.filter(function (x) { return x[0] > __t; });
    due.forEach(function (x) { x[1](); });
    var f = __raf; __raf = [];
    f.forEach(function (x) { x(__t); });
  };
  // (how big what it's drawn in is: its desk's picture goes right across that)
  g.petView = function (w, h) { g.innerWidth = w; g.innerHeight = h; };
  // (only its desk: what's drawn before the pet, and the desk's edge)
  g.petDesk = function (box, w, h) {
    var out = "";
    root.children.forEach(function (c) {
      if (c.tag !== "g") { out += c.out(); return; }
      var all = c.children, keep = [], past = false;
      all.forEach(function (x) { if (x.at["clip-path"] === "url(#above)") past = true; if (!past || x.at.id === "edge") keep.push(x); });
      c.children = keep; out += c.out(); c.children = all;
    });
    return '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="' + box + '" width="' + w + '" height="' + h + '">' + out + "</svg>";
  };
  // (it and its bed, closely cut: 385 by 295)
  g.petAdrift = function () {
    return '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="' + (JSON.parse(opts).adrift === "chair" ? "-40 14 980 750.9" : "50 20 770 590") + '" width="385" height="295">' + root.children.map(function (c) { return c.out(); }).join("") + "</svg>";
  };
  g.petSvg = function () {
    return '<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="' + (root.at.viewBox || "0 0 800 600") + '" width="800" height="600">' + root.children.map(function (c) { return c.out(); }).join("") + "</svg>";
  };
})(globalThis);
