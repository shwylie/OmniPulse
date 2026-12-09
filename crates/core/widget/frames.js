// Game HUD frames' drawing, shared by /hud and /scene (a frame is a thing in a scene too): its styles and
// animations, and frameEl(f, kx, ky), a frame as an element placed in its page's pixels (the frame's own are
// multiplied by kx and ky). Served at /frames.js.
"use strict";
(() => {
const css = `
.fr { position: absolute; box-sizing: border-box; pointer-events: none; --tk: 1; }
.fr svg { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
.fr svg path { fill: none; stroke-linejoin: round; stroke-linecap: round; vector-effect: non-scaling-stroke; }
.ln { stroke: var(--c1); stroke-width: calc(2.5px * var(--tk)); }
.in { stroke: var(--c2); stroke-width: calc(2px * var(--tk)); }
.tk { stroke: var(--c2); stroke-width: calc(4px * var(--tk)); }
.fl { fill: color-mix(in srgb, var(--c1) 16%, transparent) !important; stroke: none; }
.dt { fill: var(--c2) !important; stroke: none; }
/* the styles */
.st-brackets .ln { stroke-width: calc(3.5px * var(--tk)); }
.st-glow .ln { filter: drop-shadow(0 0 5px var(--c1)) drop-shadow(0 0 10px var(--c1)); }
.st-neon .ln { filter: drop-shadow(0 0 6px var(--c1)); }
.st-neon .in { filter: drop-shadow(0 0 4px var(--c2)); }
.st-soft .ln, .st-ribbon .ln { stroke: url(#grad); stroke-width: calc(3.5px * var(--tk)); }
.st-ribbon .ln { stroke-width: calc(7px * var(--tk)); }
.st-dashed .ln { stroke-dasharray: 10 8; }
.st-dots .ln { stroke-width: calc(1.5px * var(--tk)); opacity: 0.85; }
.st-glass .ln { stroke-width: calc(1.5px * var(--tk)); stroke: color-mix(in srgb, var(--c1) 70%, #fff); }
/* its label, above its top left corner */
.lbl { position: absolute; left: 0; bottom: 100%; margin-bottom: 0.35em; padding: 0.15em 0.6em; font-size: var(--ls, 14px); font-weight: 800; letter-spacing: 0.08em; text-transform: uppercase; white-space: nowrap; color: var(--c1); text-shadow: 0 0 6px rgba(0, 0, 0, 0.9); }
.lb-tag .lbl { background: var(--c1); color: #fff; text-shadow: none; border-radius: 6px 6px 0 0; margin-bottom: 0; }
.lb-pill .lbl { background: linear-gradient(90deg, var(--c1), var(--c2)); color: #fff; text-shadow: none; border-radius: 999px; }
.lb-cut .lbl { background: linear-gradient(90deg, var(--c1), var(--c2)); color: #fff; text-shadow: none; clip-path: polygon(0 0, calc(100% - 10px) 0, 100% 100%, 0 100%); padding-right: 1.4em; }
.lb-glow .lbl { text-shadow: 0 0 8px var(--c1), 0 0 2px #000; }
/* the animations (each on the whole frame, or on a line of its own running round it) */
.an-pulse { animation: pulse 2.4s ease-in-out infinite; }
@keyframes pulse { 50% { opacity: 0.5; } }
.an-breathe .ln { animation: breathe 3s ease-in-out infinite; }
@keyframes breathe { 0%, 100% { filter: drop-shadow(0 0 2px var(--c1)); } 50% { filter: drop-shadow(0 0 8px var(--c1)) drop-shadow(0 0 16px var(--c1)); } }
.an-flicker { animation: flicker 4s linear infinite; }
@keyframes flicker { 0%, 43%, 47%, 51%, 80%, 84%, 100% { opacity: 1; } 45%, 82% { opacity: 0.35; } 49% { opacity: 0.7; } }
.run { stroke: #fff; stroke-width: calc(3px * var(--tk)); stroke-dasharray: 12 88; filter: drop-shadow(0 0 6px var(--c2)) drop-shadow(0 0 3px #fff); animation: run 3s linear infinite; }
@keyframes run { to { stroke-dashoffset: -100; } }
.an-march .ln { stroke-dasharray: 10 8; animation: march 0.9s linear infinite; }
@keyframes march { to { stroke-dashoffset: -18; } }
.an-draw .ln, .an-draw .in { stroke-dasharray: 100; animation: drawin 6s ease-in-out infinite; }
@keyframes drawin { 0% { stroke-dashoffset: 100; } 25%, 85% { stroke-dashoffset: 0; } 100% { stroke-dashoffset: -100; } }
.scan { fill: color-mix(in srgb, var(--c2) 55%, transparent) !important; stroke: none; animation: scan 2.8s ease-in-out infinite; }
@keyframes scan { 0% { transform: translateY(0); opacity: 0; } 12%, 88% { opacity: 1; } 100% { transform: translateY(var(--sh)); opacity: 0; } }
.an-spin .ln { stroke-dasharray: 22 6 4 6; animation: spin 5s linear infinite; }
@keyframes spin { to { stroke-dashoffset: -100; } }
`;
const st = document.createElement("style");
st.textContent = css;
document.head.append(st);
const NS = "http://www.w3.org/2000/svg";
let gradN = 0;
// A frame's lines, in its box's pixels (w x h), round its corners (p): its outline (its corners rounded, if
// asked), then what its style adds (Neon's second line inside it, Corner Brackets' short lines from each corner,
// Tech's ticks on its longest edges, Dots at each corner, a faint fill for Glass), then what its animation adds
// (a light running round it, a line scanning down it)
function frameSvg(pts, w, h, f) {
  const style = f.style || "brackets", anim = f.anim || (f.pulse ? "pulse" : "none");
  const p = pts.map(([x, y]) => [x * w, y * h]), n = p.length;
  const rad = f.round ? Math.min(w, h) * 0.12 : 0;
  // (a closed line through its corners, each rounded by `r`)
  const line = (q, r) => {
    if (!r) return "M" + q.map(([x, y]) => x.toFixed(1) + " " + y.toFixed(1)).join(" L") + " Z";
    let d = "";
    q.forEach((b, i) => {
      const a = q[(i + q.length - 1) % q.length], c = q[(i + 1) % q.length];
      const cut = (o) => { const dx = o[0] - b[0], dy = o[1] - b[1], l = Math.max(1, Math.hypot(dx, dy)), k = Math.min(r, l / 2) / l; return [b[0] + dx * k, b[1] + dy * k]; };
      const s = cut(a), e = cut(c);
      d += (i ? " L" : "M") + s[0].toFixed(1) + " " + s[1].toFixed(1) + " Q" + b[0].toFixed(1) + " " + b[1].toFixed(1) + " " + e[0].toFixed(1) + " " + e[1].toFixed(1);
    });
    return d + " Z";
  };
  // (its line moved in by d pixels all the way round, each side parallel to its own: hud.rs's inset, the two
  // kept the same; a sharp corner's reach held to three times that)
  const inset = (d) => {
    let area = 0;
    for (let i = 0; i < n; i++) { const a = p[i], b = p[(i + 1) % n]; area += a[0] * b[1] - b[0] * a[1]; }
    const s = area >= 0 ? 1 : -1;
    const unit = (a, b) => { const dx = b[0] - a[0], dy = b[1] - a[1], l = Math.max(0.001, Math.hypot(dx, dy)); return [dx / l, dy / l]; };
    return p.map((b, i) => {
      const u = unit(p[(i + n - 1) % n], b), v = unit(b, p[(i + 1) % n]);
      const n1 = [-u[1] * s, u[0] * s], n2 = [-v[1] * s, v[0] * s];
      let bx = n1[0] + n2[0], by = n1[1] + n2[1];
      const bl = Math.hypot(bx, by);
      if (bl < 0.001) return [b[0] + n1[0] * d, b[1] + n1[1] * d];
      bx /= bl; by /= bl;
      const k = Math.min(d / Math.max(0.01, bx * n1[0] + by * n1[1]), d * 3);
      return [b[0] + bx * k, b[1] + by * k];
    });
  };
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 " + w + " " + h);
  svg.setAttribute("preserveAspectRatio", "none");
  const add = (d, cls, len) => { const e = document.createElementNS(NS, "path"); e.setAttribute("d", d); e.setAttribute("class", cls); if (len) e.setAttribute("pathLength", "100"); svg.append(e); return e; };
  const gid = "grad" + ++gradN;
  svg.innerHTML = '<defs><linearGradient id="' + gid + '" x1="0" y1="0" x2="1" y2="1"><stop offset="0" style="stop-color:var(--c1)"/><stop offset="1" style="stop-color:var(--c2)"/></linearGradient></defs>';
  const outline = line(p, rad);
  if (style === "glass" || f.fill) add(outline, "fl");
  if (style === "brackets") {
    const reach = Math.min(w, h) * 0.24;
    let d = "";
    p.forEach((b, i) => {
      const to = (o) => { const dx = o[0] - b[0], dy = o[1] - b[1], l = Math.max(1, Math.hypot(dx, dy)), r = Math.min(reach, l * 0.4); return [b[0] + (dx / l) * r, b[1] + (dy / l) * r]; };
      const s = to(p[(i + n - 1) % n]), e = to(p[(i + 1) % n]);
      d += "M" + s[0] + " " + s[1] + " L" + b[0] + " " + b[1] + " L" + e[0] + " " + e[1] + " ";
    });
    add(d, "ln");
  } else {
    const ln = add(outline, "ln", true);
    if (style === "soft" || style === "ribbon") ln.style.stroke = "url(#" + gid + ")";
  }
  if (style === "neon" || style === "double") add(line(inset(Math.min(7, Math.max(3.5, Math.min(w, h) * 0.1))), rad * 0.8), "in", true);
  if (style === "tech") {
    const edges = p.map((a, i) => [a, p[(i + 1) % n]]).sort((u, v) => Math.hypot(v[1][0] - v[0][0], v[1][1] - v[0][1]) - Math.hypot(u[1][0] - u[0][0], u[1][1] - u[0][1])).slice(0, 2);
    for (const [a, c] of edges) add("M" + (a[0] + (c[0] - a[0]) * 0.55) + " " + (a[1] + (c[1] - a[1]) * 0.55) + " L" + (a[0] + (c[0] - a[0]) * 0.85) + " " + (a[1] + (c[1] - a[1]) * 0.85), "tk");
  }
  if (style === "dots") { const r = 3.5 * (Number(f.thick) || 1); add(p.map(([x, y]) => "M" + (x - r) + " " + y + " a" + r + " " + r + " 0 1 0 " + r * 2 + " 0 a" + r + " " + r + " 0 1 0 " + -r * 2 + " 0").join(" "), "dt"); }
  // (a light running round it: on a line of its own over the outline, whatever the style)
  if (anim === "run") add(outline, "run", true);
  // (a line scanning down it: a thin bar across its box, kept inside its outline)
  if (anim === "scan") {
    const cid = "clip" + gradN;
    const cp = document.createElementNS(NS, "clipPath"); cp.id = cid;
    const cpp = document.createElementNS(NS, "path"); cpp.setAttribute("d", outline); cp.append(cpp);
    svg.querySelector("defs").append(cp);
    const g = document.createElementNS(NS, "g"); g.setAttribute("clip-path", "url(#" + cid + ")");
    const bar = document.createElementNS(NS, "path"); bar.setAttribute("d", "M0 -3 H" + w + " V3 H0 Z"); bar.setAttribute("class", "scan"); bar.style.setProperty("--sh", h + "px");
    g.append(bar); svg.append(g);
  }
  return svg;
}
// (a frame as kept, as an element: its box with the room round it, in the page's pixels; its lines; its label)
function frameEl(f, kx, ky) {
  const pad = Number(f.pad) || 0;
  const el = document.createElement("div");
  const own = Array.isArray(f.pts) && f.pts.length >= 3 ? f.pts.filter((q) => Array.isArray(q) && q.length === 2).map((q) => [Number(q[0]) || 0, Number(q[1]) || 0]) : null;
  const pts = own || [[0, 0], [1, 0], [1, 1], [0, 1]];
  const anim = f.anim || (f.pulse ? "pulse" : "none");
  el.className = "fr st-" + (f.style || "brackets") + " an-" + anim + " lb-" + (f.labelStyle || "plain");
  el.style.setProperty("--tk", String(Math.max(0.5, Math.min(3, Number(f.thick) || 1))));
  // (its own colours, if it has them: else the page's)
  if (f.c1) el.style.setProperty("--c1", f.c1);
  if (f.c2) el.style.setProperty("--c2", f.c2);
  const bw = ((Number(f.w) || 4) + pad * 2) * kx, bh = ((Number(f.h) || 4) + pad * 2) * ky;
  Object.assign(el.style, { left: ((Number(f.x) || 0) - pad) * kx + "px", top: ((Number(f.y) || 0) - pad) * ky + "px", width: bw + "px", height: bh + "px" });
  el.append(frameSvg(pts, bw, bh, f));
  el.style.setProperty("--ls", Math.max(10, Math.min(22, 14 * ky)) + "px");
  if (f.label) { const l = document.createElement("div"); l.className = "lbl"; l.textContent = f.label; el.append(l); }
  return el;
}
window.HudFrames = { frameEl, frameSvg };
})();
