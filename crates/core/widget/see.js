// How see-through the widgets' panels are (the Suite's Background choice, on every widget page that has panels):
// each panel's own colours at the chosen amount (10 to 100; none: as its theme has them), over a dark scene where
// it's made more solid than it was. Panels added later (a chat message) are done as they come
window.seeThrough = function (selector) {
  let want = 0;
  const base = [16, 16, 24];
  const at = (rgb, a) => {
    if (!(a > 0)) return null;
    const w = want / 100;
    const c = w >= a ? rgb.map((x, k) => x * a + base[k] * (1 - a)) : rgb;
    return "rgba(" + c.map((x) => Math.round(Math.max(0, Math.min(255, x)))).join(", ") + ", " + w + ")";
  };
  const redo = (css) => css
    .replace(/rgba?\(([^)]+)\)/g, (all, inner) => { const p = inner.split(/[\s,\/]+/).filter(Boolean).map(Number); return at(p.slice(0, 3), p.length > 3 ? p[3] : 1) || all; })
    // (a mixed colour's worked out as color(srgb r g b), each 0 to 1)
    .replace(/color\(srgb ([^)]+)\)/g, (all, inner) => { const p = inner.split(/[\s\/]+/).filter(Boolean).map(Number); return at(p.slice(0, 3).map((x) => x * 255), p.length > 3 ? p[3] : 1) || all; });
  function one(el) {
    el.style.backgroundColor = ""; el.style.backgroundImage = "";
    if (!want) return;
    const st = getComputedStyle(el), c = st.backgroundColor, i = st.backgroundImage;
    if (c && redo(c) !== c) el.style.backgroundColor = redo(c);
    if (/gradient/.test(i)) el.style.backgroundImage = redo(i);
  }
  const all = () => document.querySelectorAll(selector).forEach(one);
  let queued = false;
  const soon = () => { if (queued) return; queued = true; requestAnimationFrame(() => { queued = false; all(); }); };
  const seen = new MutationObserver((list) => {
    if (!want) return;
    if (list.some((m) => m.type === "attributes")) return soon();
    for (const m of list) for (const n of m.addedNodes) {
      if (n.nodeType !== 1) continue;
      if (n.matches(selector)) one(n);
      n.querySelectorAll(selector).forEach(one);
    }
  });
  seen.observe(document.body, { childList: true, subtree: true });
  // (the theme and the colours are on the body)
  seen.observe(document.body, { attributes: true, attributeFilter: ["class", "style"] });
  return (v) => { const n = Math.max(0, Math.min(100, Number(v) || 0)); if (n !== want) { want = n; all(); } };
};
