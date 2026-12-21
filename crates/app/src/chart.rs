//! The Full Editor's flow chart: an action's steps (a flat list, with If / Otherwise / End If, Repeat / End
//! Repeat, Pick One at Random / End Pick and For Each Line / End Each Line marking its blocks) laid out as boxes
//! and the lines between them. Story reads top to bottom, a split's paths side by side; Canvas reads left to
//! right, a split's paths one above the other. Nothing's kept here: it's drawn again from the steps each time.

use serde_json::Value;

/// What a + adds: a step at a place in the list, or (an If with no Otherwise yet) an Otherwise and a step
/// after it, before the End If at that place
#[derive(Clone, Debug, PartialEq)]
pub enum Ins { At(usize), Else(usize) }

impl Ins {
    pub fn act(&self) -> String { match self { Ins::At(i) => format!("ins:{i}"), Ins::Else(i) => format!("else:{i}") } }
}

/// A part of the steps, as a tree
#[derive(Debug)]
enum Item {
    Step(usize),
    If { at: usize, yes: Vec<Item>, no: Vec<Item>, else_at: Option<usize>, end_at: Option<usize> },
    Loop { at: usize, body: Vec<Item>, end_at: Option<usize> },
    Pick { at: usize, choices: Vec<Item>, end_at: Option<usize> },
}

impl Item {
    fn first(&self) -> usize { match self { Item::Step(i) => *i, Item::If { at, .. } | Item::Loop { at, .. } | Item::Pick { at, .. } => *at } }
    /// Where the list goes on after it
    fn after(&self, len: usize) -> usize {
        match self {
            Item::Step(i) => i + 1,
            Item::If { end_at, .. } | Item::Loop { end_at, .. } | Item::Pick { end_at, .. } => end_at.map_or(len, |e| e + 1),
        }
    }
}

fn kind(steps: &[Value], i: usize) -> &str { steps[i]["type"].as_str().unwrap_or("") }

/// The steps from `pos` up to (not taking) one of `stop`; a marker with nothing to close is passed over
fn parse(steps: &[Value], pos: &mut usize, stop: &[&str]) -> Vec<Item> {
    let mut out = Vec::new();
    while *pos < steps.len() {
        let t = kind(steps, *pos);
        if stop.contains(&t) { break; }
        let at = *pos;
        *pos += 1;
        match t {
            "ifblock" => {
                let yes = parse(steps, pos, &["else", "endif"]);
                let (mut else_at, mut no) = (None, Vec::new());
                if *pos < steps.len() && kind(steps, *pos) == "else" { else_at = Some(*pos); *pos += 1; no = parse(steps, pos, &["endif"]); }
                let end_at = (*pos < steps.len() && kind(steps, *pos) == "endif").then(|| { *pos += 1; *pos - 1 });
                out.push(Item::If { at, yes, no, else_at, end_at });
            }
            "repeat" | "eachline" => {
                let end = if t == "repeat" { "endrepeat" } else { "endeachline" };
                let body = parse(steps, pos, &[end]);
                let end_at = (*pos < steps.len() && kind(steps, *pos) == end).then(|| { *pos += 1; *pos - 1 });
                out.push(Item::Loop { at, body, end_at });
            }
            "randomblock" => {
                let choices = parse(steps, pos, &["endrandom"]);
                let end_at = (*pos < steps.len() && kind(steps, *pos) == "endrandom").then(|| { *pos += 1; *pos - 1 });
                out.push(Item::Pick { at, choices, end_at });
            }
            "else" | "endif" | "endrepeat" | "endeachline" | "endrandom" => {}
            _ => out.push(Item::Step(at)),
        }
    }
    out
}

/// A box: the step it is (-1: what starts it), where, and its look (tone: 0 the start, 1 a step, 2 a split,
/// 3 random, 4 a loop, 5 a stop)
#[derive(Clone, Debug, Default)]
pub struct Node { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub at: i32, pub tone: i32 }
/// A line, as an SVG path inside its own box
#[derive(Clone, Debug, Default)]
pub struct Link { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub vw: f32, pub vh: f32, pub path: String, pub tone: i32, pub straight: bool }
/// A + (its middle) and what it adds
#[derive(Clone, Debug)]
pub struct Plus { pub x: f32, pub y: f32, pub ins: Ins }
/// A path's label (its middle): Yes, Otherwise, a choice's odds; tone 0 yes, 1 otherwise, 2 random
#[derive(Clone, Debug)]
pub struct Tag { pub x: f32, pub y: f32, pub text: String, pub tone: i32 }
/// The frame around a Repeat's or For Each Line's steps
#[derive(Clone, Debug, Default)]
pub struct Frame { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }

#[derive(Default, Debug)]
pub struct Chart { pub nodes: Vec<Node>, pub links: Vec<Link>, pub pluses: Vec<Plus>, pub tags: Vec<Tag>, pub frames: Vec<Frame>, pub w: f32, pub h: f32, pub start: (f32, f32) }

/// Sizes along the way it reads (main) and across it (cross)
struct Dims { main: f32, cross: f32, gap: f32, cross_gap: f32, empty: f32, pad: f32, split: f32, wide: bool }

const STORY: Dims = Dims { main: 60.0, cross: 264.0, gap: 44.0, cross_gap: 28.0, empty: 120.0, pad: 16.0, split: 40.0, wide: false };
const CANVAS: Dims = Dims { main: 230.0, cross: 64.0, gap: 70.0, cross_gap: 28.0, empty: 44.0, pad: 14.0, split: 46.0, wide: true };

type P = (f32, f32); // (main, cross)

struct Lay<'a> { d: &'a Dims, len: usize, out: Chart }

impl Lay<'_> {
    fn width_seq(&self, items: &[Item]) -> f32 {
        if items.is_empty() { return self.d.empty; }
        items.iter().map(|i| self.width(i)).fold(self.d.cross, f32::max)
    }
    fn width(&self, item: &Item) -> f32 {
        match item {
            Item::Step(_) => self.d.cross,
            Item::If { yes, no, .. } => self.d.cross.max(self.width_seq(yes) + self.d.cross_gap + self.width_seq(no)),
            Item::Loop { body, .. } => self.d.cross.max(self.width_seq(body)) + 2.0 * self.d.pad,
            Item::Pick { choices, .. } => self.d.cross.max(choices.iter().map(|c| self.width(c) + self.d.cross_gap).sum::<f32>() + self.d.empty),
        }
    }
    /// A point, as (x, y)
    fn xy(&self, p: P) -> (f32, f32) { if self.d.wide { (p.0, p.1) } else { (p.1, p.0) } }
    fn node(&mut self, at: i32, tone: i32, m: f32, c: f32) {
        let (x, y) = self.xy((m, c - self.d.cross / 2.0));
        let (w, h) = if self.d.wide { (self.d.main, self.d.cross) } else { (self.d.cross, self.d.main) };
        self.out.nodes.push(Node { x, y, w, h, at, tone });
    }
    fn plus(&mut self, m: f32, c: f32, ins: Ins) { let (x, y) = self.xy((m, c)); self.out.pluses.push(Plus { x, y, ins }); }
    fn tag(&mut self, m: f32, c: f32, text: &str, tone: i32) { let (x, y) = self.xy((m, c)); self.out.tags.push(Tag { x, y, text: text.into(), tone }); }
    /// A line from a to b; out: it leaves a split (bends near its start), else it joins one (bends near its end)
    fn link(&mut self, a: P, b: P, out: bool, tone: i32) {
        let ((x1, y1), (x2, y2)) = (self.xy(a), self.xy(b));
        let (x0, y0) = (x1.min(x2) - 3.0, y1.min(y2) - 3.0);
        let (ax, ay, bx, by) = (x1 - x0, y1 - y0, x2 - x0, y2 - y0);
        let straight = (ax - bx).abs() < 0.5 || (ay - by).abs() < 0.5;
        let path = if straight {
            format!("M {ax:.1} {ay:.1} L {bx:.1} {by:.1}")
        } else if self.d.wide {
            let mx = (ax + bx) / 2.0;
            format!("M {ax:.1} {ay:.1} C {mx:.1} {ay:.1} {mx:.1} {by:.1} {bx:.1} {by:.1}")
        } else {
            // (Story: down, across with rounded corners, down)
            let ym = if out { ay + 16.0 } else { by - 16.0 };
            let r = 8.0f32.min((bx - ax).abs() / 2.0).min((ym - ay).abs()).min((by - ym).abs());
            let s = if bx > ax { 1.0 } else { -1.0 };
            format!("M {ax:.1} {ay:.1} L {ax:.1} {:.1} Q {ax:.1} {ym:.1} {:.1} {ym:.1} L {:.1} {ym:.1} Q {bx:.1} {ym:.1} {bx:.1} {:.1} L {bx:.1} {by:.1}", ym - r, ax + s * r, bx - s * r, ym + r)
        };
        let (w, h) = ((x1 - x2).abs() + 6.0, (y1 - y2).abs() + 6.0);
        self.out.links.push(Link { x: x0, y: y0, w, h, vw: w, vh: h, path, tone, straight });
    }

    /// Lines from several ways out into one place: in Story, each down to a bar, the bar across, one line down
    /// from it; in Canvas, a curve from each
    fn join(&mut self, from: &[P], to: P, out: bool) {
        if self.d.wide || from.len() < 2 || from.iter().all(|f| (f.1 - to.1).abs() < 0.5) {
            for f in from { self.link(*f, to, out, 0); }
            return;
        }
        let bar = to.0 - 16.0;
        for f in from { self.link(*f, (bar, f.1), false, 0); }
        let (lo, hi) = from.iter().map(|f| f.1).chain([to.1]).fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(c), b.max(c)));
        self.link((bar, lo), (bar, hi), false, 0);
        self.link((bar, to.1), to, false, 0);
    }
    /// Lines from one place out to several (a split's paths): in Story, down to a bar, across, then down each;
    /// answers where each path starts from
    fn fan(&mut self, from: P, to: &[f32], tone: i32) -> Vec<P> {
        if self.d.wide { return to.iter().map(|_| from).collect(); }
        let bar = from.0 + 16.0;
        self.link(from, (bar, from.1), false, tone);
        let (lo, hi) = to.iter().copied().chain([from.1]).fold((f32::MAX, f32::MIN), |(a, b), c| (a.min(c), b.max(c)));
        self.link((bar, lo), (bar, hi), false, tone);
        to.iter().map(|c| (bar, *c)).collect()
    }

    /// A list of steps, its middle at c, starting at m, coming in from `from`: a + before each, and one at
    /// its end; answers where it ends (that + is its way out)
    fn seq(&mut self, items: &[Item], c: f32, m: f32, from: Vec<P>, start: Ins, end: Ins, out: bool) -> (f32, P) {
        let mut from = from;
        let mut m = m;
        let mut first_link_out = out;
        for (k, item) in items.iter().enumerate() {
            let entry = (m + self.d.gap, c);
            self.join(&from.clone(), entry, first_link_out);
            first_link_out = false;
            self.plus(m + self.d.gap / 2.0, c, if k == 0 { start.clone() } else { Ins::At(item.first()) });
            let (m2, exits) = self.item(item, c, m + self.d.gap);
            from = exits;
            m = m2;
        }
        let end_p = (m + self.d.gap / 2.0, c);
        self.join(&from.clone(), end_p, first_link_out);
        self.plus(end_p.0, c, if items.is_empty() { start } else { end });
        (end_p.0, end_p)
    }

    /// A part at m (its top along the way it reads): where it ends, and the ways out of it
    fn item(&mut self, item: &Item, c: f32, m: f32) -> (f32, Vec<P>) {
        let d_main = self.d.main;
        match item {
            Item::Step(i) => { self.node(*i as i32, 1, m, c); (m + d_main, vec![(m + d_main, c)]) }
            Item::If { at, yes, no, else_at, end_at } => {
                self.node(*at as i32, 2, m, c);
                let exit = (m + d_main, c);
                let (wy, wn) = (self.width_seq(yes), self.width_seq(no));
                let total = wy + self.d.cross_gap + wn;
                let (cy, cn) = (c - total / 2.0 + wy / 2.0, c + total / 2.0 - wn / 2.0);
                let mb = m + d_main + self.d.split;
                let close = end_at.unwrap_or(self.len);
                let starts = self.fan(exit, &[cy, cn], 0);
                let (e1, p1) = self.seq(yes, cy, mb, vec![starts[0]], Ins::At(at + 1), Ins::At(else_at.unwrap_or(close)), true);
                let no_start = match else_at { Some(e) => Ins::At(e + 1), None => Ins::Else(close) };
                let (e2, p2) = self.seq(no, cn, mb, vec![starts[1]], no_start, Ins::At(close), true);
                let tm = m + d_main + if self.d.wide { self.d.split * 0.55 } else { self.d.split * 0.75 };
                self.tag(tm, cy, "Yes", 0);
                self.tag(tm, cn, "Otherwise", 1);
                (e1.max(e2), vec![p1, p2])
            }
            Item::Loop { at, body, end_at } => {
                let close = end_at.unwrap_or(self.len);
                let w = self.width(item);
                let top = m;
                self.node(*at as i32, 4, m, c);
                let (e, p) = self.seq(body, c, m + d_main, vec![(m + d_main, c)], Ins::At(at + 1), Ins::At(close), false);
                let (x, y) = self.xy((top - self.d.pad, c - w / 2.0));
                let (fw, fh) = if self.d.wide { (e - top + 2.0 * self.d.pad, w) } else { (w, e - top + 2.0 * self.d.pad) };
                self.out.frames.push(Frame { x, y, w: fw, h: fh });
                (e + self.d.pad, vec![p])
            }
            Item::Pick { at, choices, end_at } => {
                let close = end_at.unwrap_or(self.len);
                self.node(*at as i32, 3, m, c);
                let exit = (m + d_main, c);
                let w = self.width(item);
                let mc = m + d_main + self.d.split + self.d.gap;
                let mut x = c - w / 2.0;
                let (mut end, mut exits) = (mc, Vec::new());
                let n = choices.len();
                // (where each choice's middle is, and the + for another)
                let mut mids = Vec::new();
                for ch in choices { let cw = self.width(ch); mids.push(x + cw / 2.0); x += cw + self.d.cross_gap; }
                mids.push(x + self.d.empty / 2.0);
                let starts = self.fan(exit, &mids, 2);
                let mut x = c - w / 2.0;
                for (k, ch) in choices.iter().enumerate() {
                    let cw = self.width(ch);
                    let cc = x + cw / 2.0;
                    self.link(starts[k], (mc, cc), true, 2);
                    self.tag(m + d_main + if self.d.wide { self.d.split * 0.55 } else { self.d.split * 0.75 }, cc, &format!("1 in {n}"), 2);
                    let (e, ex) = self.item(ch, cc, mc);
                    end = end.max(e);
                    exits.extend(ex);
                    x += cw + self.d.cross_gap;
                }
                // (another choice)
                let cc = x + self.d.empty / 2.0;
                let pm = mc + d_main / 2.0;
                self.link(starts[n], (pm, cc), true, 2);
                self.plus(pm, cc, Ins::At(close));
                if n == 0 { exits.push((pm, cc)); end = end.max(pm); }
                (end, exits)
            }
        }
    }
}

/// The chart of an action's steps: Story (wide false) or Canvas (true), at a zoom
pub fn layout(steps: &[Value], wide: bool, zoom: f32) -> Chart {
    let mut pos = 0;
    let items = parse(steps, &mut pos, &[]);
    let d = if wide { &CANVAS } else { &STORY };
    let mut lay = Lay { d, len: steps.len(), out: Chart::default() };
    lay.node(-1, 0, 0.0, 0.0);
    let start = (d.main, 0.0);
    let end = Ins::At(items.last().map_or(0, |i| i.after(steps.len())));
    lay.seq(&items, 0.0, d.main, vec![start], Ins::At(0), end, false);
    // (all of it moved in from the top left, and zoomed)
    let mut c = lay.out;
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut grow = |x: f32, y: f32, w: f32, h: f32| { x0 = x0.min(x); y0 = y0.min(y); x1 = x1.max(x + w); y1 = y1.max(y + h); };
    for n in &c.nodes { grow(n.x, n.y, n.w, n.h); }
    for p in &c.pluses { grow(p.x - 12.0, p.y - 12.0, 24.0, 24.0); }
    for t in &c.tags { grow(t.x - 40.0, t.y - 11.0, 80.0, 22.0); }
    for f in &c.frames { grow(f.x, f.y, f.w, f.h); }
    let margin = 30.0;
    let (dx, dy) = (margin - x0, margin - y0);
    let z = zoom.clamp(0.4, 2.0);
    for n in c.nodes.iter_mut() { n.x = (n.x + dx) * z; n.y = (n.y + dy) * z; n.w *= z; n.h *= z; }
    for l in c.links.iter_mut() {
        // (its path kept at its own size: the box zoomed, its view box (vw, vh) as it was)
        l.x = (l.x + dx) * z; l.y = (l.y + dy) * z; l.w *= z; l.h *= z;
    }
    for p in c.pluses.iter_mut() { p.x = (p.x + dx) * z; p.y = (p.y + dy) * z; }
    for t in c.tags.iter_mut() { t.x = (t.x + dx) * z; t.y = (t.y + dy) * z; }
    for f in c.frames.iter_mut() { f.x = (f.x + dx) * z; f.y = (f.y + dy) * z; f.w *= z; f.h *= z; }
    // (the start's middle, for the view to open on it)
    if let Some(n) = c.nodes.first() { c.start = (n.x + n.w / 2.0, n.y + n.h / 2.0); }
    c.w = (x1 - x0 + 2.0 * margin) * z;
    c.h = (y1 - y0 + 2.0 * margin) * z;
    c
}

/// Whether a step opens a block (removing it takes the whole block)
pub fn opens(t: &str) -> bool { matches!(t, "ifblock" | "repeat" | "randomblock" | "eachline") }

/// Whether a step is a block's marker (never shown as a box of its own)
pub fn marker(t: &str) -> bool { matches!(t, "else" | "endif" | "endrepeat" | "endrandom" | "endeachline") }

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn st(t: &str) -> Value { json!({ "type": t }) }

    #[test]
    fn a_split_lays_its_paths_side_by_side_then_meets_again() {
        let steps = vec![st("ifblock"), st("say"), st("sound"), st("else"), st("say"), st("endif"), st("addvar")];
        let c = layout(&steps, false, 1.0);
        // (the start, the If, three steps in its paths, the one after: six boxes, markers never shown)
        assert_eq!(c.nodes.len(), 6);
        let at = |i: i32| c.nodes.iter().find(|n| n.at == i).unwrap().clone();
        assert!(at(1).x < at(4).x, "Yes is left of Otherwise");
        assert!((at(1).y - at(4).y).abs() < 0.5, "both paths start level");
        assert!(at(6).y > at(2).y, "the step after comes below both paths");
        assert!(c.tags.iter().any(|t| t.text == "Yes") && c.tags.iter().any(|t| t.text == "Otherwise"));
        // (a + at the start of each path, inserting there)
        assert!(c.pluses.iter().any(|p| p.ins == Ins::At(1)));
        assert!(c.pluses.iter().any(|p| p.ins == Ins::At(4)));
        assert!(c.pluses.iter().any(|p| p.ins == Ins::At(7)));
    }

    #[test]
    fn an_if_with_no_otherwise_offers_to_make_one() {
        let steps = vec![st("ifblock"), st("say"), st("endif")];
        let c = layout(&steps, false, 1.0);
        assert!(c.pluses.iter().any(|p| p.ins == Ins::Else(2)));
    }

    #[test]
    fn canvas_reads_left_to_right() {
        let steps = vec![st("say"), st("wait"), st("say")];
        let c = layout(&steps, true, 1.0);
        let xs: Vec<f32> = c.nodes.iter().map(|n| n.x).collect();
        assert!(xs.windows(2).all(|w| w[0] < w[1]), "{xs:?}");
        assert!(c.w > c.h);
    }

    #[test]
    fn a_pick_and_a_loop_and_stray_markers_still_lay_out() {
        let steps = vec![st("endif"), st("randomblock"), st("say"), st("say"), st("endrandom"), st("repeat"), st("say")];
        let c = layout(&steps, false, 1.0);
        assert_eq!(c.nodes.len(), 6);
        assert_eq!(c.frames.len(), 1);
        assert_eq!(c.tags.iter().filter(|t| t.text == "1 in 2").count(), 2);
        // (another choice goes in before End Pick)
        assert!(c.pluses.iter().any(|p| p.ins == Ins::At(4)));
        // (and the Repeat left open: its steps run to the end)
        assert!(c.pluses.iter().any(|p| p.ins == Ins::At(7)));
    }

    #[test]
    fn nothing_yet_is_the_start_and_one_plus() {
        let c = layout(&[], false, 1.0);
        assert_eq!(c.nodes.len(), 1);
        assert_eq!(c.pluses.len(), 1);
        assert_eq!(c.pluses[0].ins, Ins::At(0));
    }
}

