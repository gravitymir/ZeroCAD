//! Узоры полосой (add_pattern) для документа без вкладки — бит в бит с
//! app.js: поле узора `patternField` (соты, рельеф сот, меандр, трискель,
//! знаки, накатка), тело узора `patternSolid` (marching squares с рамкой
//! накатки, кольцом и обходом дыр) и гладкая область под точкой
//! `smoothRegionAt`. Порядок вызовов высоты верха — как во вкладке: у
//! рельефа сот наклон каждой соты берётся из генератора при первом обращении.
use crate::solids::V3;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use zc_core::jsmath::{js_cos, js_sin};
use zc_core::{js_hypot2, key_of};

const PI: f64 = std::f64::consts::PI;
pub type Tri = [V3; 3];

fn mn(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if b < a { b } else { a }
}
fn mx(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if b > a { b } else { a }
}
fn round(x: f64) -> f64 {
    crate::jsnum::js_round(x)
}
/// x >>> 0
fn to_u32(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    x.trunc().rem_euclid(4294967296.0)
}

/// косая сетка накатки: узел (i, j) = o + i·e1 + j·e2
#[derive(Clone, Copy)]
pub struct Frame {
    o: [f64; 2],
    e1: [f64; 2],
    e2: [f64; 2],
    nx: i64,
    ny: i64,
}

/// параметры patternField (opt)
pub struct Opt {
    pub ring: bool,
    pub fill: String,
    pub angle: Option<f64>,
    pub style: Option<String>,
    pub turns: Option<f64>,
    pub tilt: Option<String>,
    pub symbol: String,
    pub spin: Option<String>,
}

/// знак-силуэт, поставленный в точку: кольца и габарит
struct Fig {
    rings: Vec<Vec<[f64; 2]>>,
    bb: [f64; 4],
}

fn place_outline(rings: &[Vec<[f64; 2]>], cx: f64, cy: f64, k: f64) -> Fig {
    let rings: Vec<Vec<[f64; 2]>> = rings.iter().map(|r| r.iter().map(|p| [cx + p[0] * k, cy + p[1] * k]).collect()).collect();
    let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
    for r in &rings {
        for p in r {
            x0 = mn(x0, p[0]);
            y0 = mn(y0, p[1]);
            x1 = mx(x1, p[0]);
            y1 = mx(y1, p[1]);
        }
    }
    Fig { rings, bb: [x0, y0, x1, y1] }
}

/// symbolExtent: размах знака от центра
fn symbol_extent(segs: &[[f64; 4]]) -> f64 {
    let mut e = 0.0;
    for s in segs {
        e = mx(mx(e, js_hypot2(s[0], s[1])), js_hypot2(s[2], s[3]));
    }
    e
}

enum Shape {
    Knurl,
    Hex { r: f64, a: f64, bins: HashMap<(i64, i64), Vec<[f64; 2]>> },
    Segs,
}

/// поле узора и высота верха
pub struct Field {
    kind: String,
    l: f64,
    h: f64,
    cell: f64,
    t2: f64,
    ring: bool,
    shape: Shape,
    knurl_w: Option<([f64; 2], [f64; 2])>,
    pub frame: Option<Frame>,
    bins: HashMap<(i64, i64), Vec<([f64; 4], bool)>>,
    bsz: f64,
    figs: Vec<Fig>,
    tilt_opt: Option<String>,
    tilt: RefCell<HashMap<String, [f64; 2]>>,
    rnd: RefCell<f64>,
}

impl Field {
    fn clip(&self, x: f64, y: f64) -> f64 {
        if self.ring { mn(y, self.h - y) } else { mn(mn(mn(x, self.l - x), y), self.h - y) }
    }
    fn near(&self, x: f64, y: f64) -> Vec<[f64; 2]> {
        let Shape::Hex { a, bins, .. } = &self.shape else { return Vec::new() };
        let (i, j) = ((x / a).floor() as i64, (y / a).floor() as i64);
        let mut out = Vec::new();
        for di in -1..=1 {
            for dj in -1..=1 {
                if let Some(l) = bins.get(&(i + di, j + dj)) {
                    out.extend_from_slice(l);
                }
            }
        }
        out
    }
    /// f(x, y): > 0 — внутри узора
    pub fn f(&self, x: f64, y: f64) -> f64 {
        let mut m = match &self.shape {
            Shape::Knurl => self.clip(x, y),
            Shape::Hex { r, .. } => {
                let ap = r * 3f64.sqrt() / 2.0;
                let mut m = f64::NEG_INFINITY;
                for [cx, cy] in self.near(x, y) {
                    let (dx, dy) = (x - cx, y - cy);
                    let mut d = 0.0;
                    for k in 0..3 {
                        let ang = k as f64 * PI / 3.0;
                        d = mx(d, (dx * js_cos(ang) + dy * js_sin(ang)).abs());
                    }
                    m = mx(m, ap - d - self.t2);
                }
                mn(if m == f64::NEG_INFINITY { -1.0 } else { m }, self.clip(x, y))
            }
            Shape::Segs => {
                let mut m = f64::NEG_INFINITY;
                if let Some(l) = self.bins.get(&((x / self.bsz).floor() as i64, (y / self.bsz).floor() as i64)) {
                    for (s, sq) in l {
                        if *sq {
                            let xo = mx(mx(mn(s[0], s[2]) - x, x - mx(s[0], s[2])), 0.0);
                            let yo = mx(mx(mn(s[1], s[3]) - y, y - mx(s[1], s[3])), 0.0);
                            m = mx(m, self.t2 - mx(xo, yo));
                        } else {
                            m = mx(m, self.t2 - seg_dist(x, y, s));
                        }
                    }
                }
                mn(if m == f64::NEG_INFINITY { -self.t2 } else { m }, self.clip(x, y))
            }
        };
        for fg in &self.figs {
            let b = fg.bb;
            if x < b[0] - 1.0 || x > b[2] + 1.0 || y < b[1] - 1.0 || y > b[3] + 1.0 {
                continue;
            }
            m = mx(m, mn(crate::textsurf::poly_signed_dist(&fg.rings, x, y), self.clip(x, y)));
        }
        m
    }
    fn rand(&self) -> f64 {
        let mut r = self.rnd.borrow_mut();
        *r = (*r * 16807.0) % 2147483647.0;
        *r / 2147483647.0
    }
    /// heightAt(x, y, hmax)
    pub fn height_at(&self, x: f64, y: f64, hmax: f64) -> f64 {
        if let Some((w1, w2)) = self.knurl_w {
            let tri = |t: f64| 1.0 - (2.0 * (t + 0.5 - (t + 0.5).floor()) - 1.0).abs();
            let (xc, yc) = (x - self.l / 2.0, y - self.h / 2.0);
            let s1 = (xc * w1[0] + yc * w1[1]) / self.cell;
            let s2 = (xc * w2[0] + yc * w2[1]) / self.cell;
            return mx(0.05, hmax * mn(tri(s1), tri(s2)));
        }
        if self.kind != "honeycomb_relief" {
            return hmax;
        }
        let Shape::Hex { r, .. } = &self.shape else { return hmax };
        let r = *r;
        let (mut best, mut bd) = (None, f64::INFINITY);
        for c in self.near(x, y) {
            let d = js_hypot2(x - c[0], y - c[1]);
            if d < bd {
                bd = d;
                best = Some(c);
            }
        }
        let Some([cx, cy]) = best else { return hmax };
        let key = format!("{},{}", crate::jsnum::to_fixed(cx, 3), crate::jsnum::to_fixed(cy, 3));
        let tl = {
            let got = self.tilt.borrow().get(&key).copied();
            match got {
                Some(t) => t,
                None => {
                    let fixed = match self.tilt_opt.as_deref() {
                        Some("down") => Some(PI / 2.0),
                        Some("up") => Some(-PI / 2.0),
                        Some("left") => Some(0.0),
                        Some("right") => Some(PI),
                        _ => None,
                    };
                    let ang = match fixed {
                        Some(a) => a,
                        None => PI / 2.0 + (self.rand() * 6.0).floor() * PI / 3.0,
                    };
                    let t = [js_cos(ang), js_sin(ang)];
                    self.tilt.borrow_mut().insert(key, t);
                    t
                }
            }
        };
        let lr = matches!(self.tilt_opt.as_deref(), Some("left") | Some("right"));
        let ext = if lr { r * 3f64.sqrt() / 2.0 - self.t2 } else { r - self.t2 * 2.0 / 3f64.sqrt() };
        let s = 1.0 - ((x - cx) * tl[0] + (y - cy) * tl[1] + ext) / (2.0 * ext);
        hmax * mn(1.0, mx(0.0, s))
    }
}

/// patternSegDist
fn seg_dist(px: f64, py: f64, s: &[f64; 4]) -> f64 {
    let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
    let l2 = dx * dx + dy * dy;
    let mut t = if l2 > 0.0 { ((px - s[0]) * dx + (py - s[1]) * dy) / l2 } else { 0.0 };
    t = mx(0.0, mn(1.0, t));
    js_hypot2(px - s[0] - t * dx, py - s[1] - t * dy)
}

/// patternField(kind, L, H, cell, line, seed, opt)
#[allow(clippy::too_many_arguments)]
pub fn field(kind: &str, l: f64, h: f64, cell: f64, line: f64, seed: f64, opt: &Opt) -> Result<Field, String> {
    let t2 = line / 2.0;
    let ring = opt.ring;
    let fill_cells = opt.fill == "cells";
    let mut segs: Vec<[f64; 4]> = Vec::new();
    let mut square: Vec<[f64; 4]> = Vec::new();
    let mut figs: Vec<Fig> = Vec::new();
    let mut knurl_w = None;
    let mut frame = None;
    let mut hex: Option<(Vec<[f64; 2]>, f64, f64)> = None;
    if kind == "knurl" {
        let style = opt.style.clone().unwrap_or_else(|| "diamond".into());
        if !["straight", "diamond", "cross"].contains(&style.as_str()) {
            return Err("knurl style must be straight, diamond or cross".into());
        }
        let al = opt.angle.unwrap_or(if style == "straight" { 0.0 } else { 30.0 }) * PI / 180.0;
        if style == "straight" && !(al.abs() <= PI + 1e-9) {
            return Err("knurl angle must be -180…180° for straight".into());
        }
        if style == "diamond" && !(al >= 10.0 * PI / 180.0 - 1e-9 && al <= PI / 3.0 + 1e-9) {
            return Err("knurl angle must be 10…60°".into());
        }
        let (w1, w2) = match style.as_str() {
            "straight" => ([js_cos(al), -js_sin(al)], [js_cos(al), -js_sin(al)]),
            "cross" => ([1.0, 0.0], [0.0, 1.0]),
            _ => ([js_cos(al), -js_sin(al)], [js_cos(al), js_sin(al)]),
        };
        let m = 4.0;
        let pr = |v: [f64; 2]| [-v[1], v[0]];
        let dt = |a: [f64; 2], b: [f64; 2]| a[0] * b[0] + a[1] * b[1];
        let (e1, mut e2);
        if style == "straight" {
            e1 = [w1[0] * cell / m, w1[1] * cell / m];
            e2 = [-w1[1] * cell / 2.0, w1[0] * cell / 2.0];
        } else {
            let (q2, q1) = (pr(w2), pr(w1));
            e1 = [q2[0] * (cell / m) / dt(w1, q2), q2[1] * (cell / m) / dt(w1, q2)];
            e2 = [q1[0] * (cell / m) / dt(w2, q1), q1[1] * (cell / m) / dt(w2, q1)];
        }
        if e1[0] * e2[1] - e1[1] * e2[0] < 0.0 {
            e2 = [-e2[0], -e2[1]];
        }
        let det = e1[0] * e2[1] - e1[1] * e2[0];
        let lat = |x: f64, y: f64| [(x * e2[1] - y * e2[0]) / det, (e1[0] * y - e1[1] * x) / det];
        let (mut i0, mut i1, mut j0, mut j1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
        for [x, y] in [[0.0, 0.0], [l, 0.0], [l, h], [0.0, h]] {
            let [a, b] = lat(x - l / 2.0, y - h / 2.0);
            i0 = mn(i0, a.floor() - 1.0);
            i1 = mx(i1, a.ceil() + 1.0);
            j0 = mn(j0, b.floor() - 1.0);
            j1 = mx(j1, b.ceil() + 1.0);
        }
        frame = Some(Frame {
            o: [l / 2.0 + i0 * e1[0] + j0 * e2[0], h / 2.0 + i0 * e1[1] + j0 * e2[1]],
            e1,
            e2,
            nx: (i1 - i0) as i64,
            ny: (j1 - j0) as i64,
        });
        knurl_w = Some((w1, w2));
    } else if kind == "symbol" {
        let name = opt.symbol.to_lowercase();
        if !["triskele", "spiral", "swirl"].contains(&name.as_str()) {
            return Err("symbol must be one of triskele, spiral, swirl".into());
        }
        let outline: Option<Vec<Vec<[f64; 2]>>> = if name == "swirl" { Some(crate::text::SWIRL.iter().map(|r| r.to_vec()).collect()) } else { None };
        let raw = if outline.is_none() { crate::textsurf::strokes_with(&name, None, 0.0) } else { Vec::new() };
        if opt.spin.as_deref().is_some_and(|s| s != "none" && s != "random") {
            return Err("spin must be none or random".into());
        }
        let spin = opt.spin.as_deref() == Some("random");
        let s0 = to_u32(seed);
        let mut sr = (if s0 == 0.0 { 1.0 } else { s0 }) * 7919.0 % 2147483647.0;
        if sr == 0.0 {
            sr = 1.0;
        }
        let ext = match &outline {
            Some(o) => o.iter().flatten().fold(f64::NEG_INFINITY, |e, p| mx(e, js_hypot2(p[0], p[1]))),
            None => symbol_extent(&raw),
        };
        let k = 0.4 * cell / ext;
        let e = 0.4 * cell + if outline.is_some() { 0.0 } else { t2 };
        let dy_row = cell * 3f64.sqrt() / 2.0;
        let nr = mx(0.0, ((h - 2.0 * e) / dy_row + 1e-9).floor() + 1.0) as i64;
        let n0 = mx(0.0, ((l - 2.0 * e) / cell + 1e-9).floor() + 1.0) as i64;
        let y0 = (h - (nr - 1) as f64 * dy_row) / 2.0;
        let x0 = (l - (n0 - 1) as f64 * cell - if nr > 1 { cell / 2.0 } else { 0.0 }) / 2.0;
        for j in 0..nr {
            for i in -1..=n0 {
                let cx = x0 + i as f64 * cell + if j & 1 == 1 { cell / 2.0 } else { 0.0 };
                let cy = y0 + j as f64 * dy_row;
                if cx - e < -1e-9 || cx + e > l + 1e-9 || cy - e < -1e-9 || cy + e > h + 1e-9 {
                    continue;
                }
                let ang = if spin {
                    sr = (sr * 16807.0) % 2147483647.0;
                    sr / 2147483647.0 * 2.0 * PI
                } else {
                    0.0
                };
                let (ca, sa) = (js_cos(ang), js_sin(ang));
                let rot = |p: [f64; 2]| [p[0] * ca - p[1] * sa, p[0] * sa + p[1] * ca];
                if let Some(o) = &outline {
                    let rings: Vec<Vec<[f64; 2]>> = if spin { o.iter().map(|r| r.iter().map(|p| rot(*p)).collect()).collect() } else { o.clone() };
                    figs.push(place_outline(&rings, cx, cy, k));
                } else {
                    for sg in &raw {
                        let (a, b) = (rot([sg[0], sg[1]]), rot([sg[2], sg[3]]));
                        segs.push([cx + a[0] * k, cy + a[1] * k, cx + b[0] * k, cy + b[1] * k]);
                    }
                }
            }
        }
        if segs.is_empty() && figs.is_empty() {
            return Err("symbol: not a single whole figure fits — make the band bigger or the cell smaller".into());
        }
    } else if kind == "triskele" {
        let turns = opt.turns.unwrap_or(1.75);
        if !(turns >= 0.5 && turns <= 4.0) {
            return Err("triskele turns must be 0.5…4".into());
        }
        let rho = cell * 0.21;
        let motif = |cx: f64, cy: f64, rot: f64| -> Vec<[f64; 4]> {
            crate::textsurf::strokes_with("triskele", Some(turns), rot - PI / 2.0)
                .iter()
                .map(|sg| [cx + sg[0] * rho, cy + sg[1] * rho, cx + sg[2] * rho, cy + sg[3] * rho])
                .collect()
        };
        let e = symbol_extent(&motif(0.0, 0.0, 0.0)) + t2;
        let dy_row = cell * 3f64.sqrt() / 2.0;
        let wob = cell * 0.1;
        let nr = mx(0.0, ((h - 2.0 * e - 2.0 * wob) / dy_row + 1e-9).floor() + 1.0) as i64;
        let n0 = mx(0.0, ((l - 2.0 * e) / cell + 1e-9).floor() + 1.0) as i64;
        let y0 = (h - (nr - 1) as f64 * dy_row) / 2.0;
        let x0 = (l - (n0 - 1) as f64 * cell - if nr > 1 { cell / 2.0 } else { 0.0 }) / 2.0;
        for j in 0..nr {
            for i in -1..=n0 {
                let up = ((i + j) & 1) == 0;
                let cx = x0 + i as f64 * cell + if j & 1 == 1 { cell / 2.0 } else { 0.0 };
                let cy = y0 + j as f64 * dy_row + if up { -wob } else { wob };
                if cx - e < -1e-9 || cx + e > l + 1e-9 || cy - e < -1e-9 || cy + e > h + 1e-9 {
                    continue;
                }
                segs.extend(motif(cx, cy, PI / 2.0 + if up { 0.0 } else { PI / 3.0 }));
            }
        }
        if segs.is_empty() {
            return Err("triskele: not a single whole figure fits — make the band bigger or the cell smaller".into());
        }
    } else if kind == "meander" {
        let u = cell;
        let n = mx(1.0, ((l - line) / (6.0 * u)).floor()) as i64;
        let x0 = (l - n as f64 * 6.0 * u) / 2.0;
        let yb = (h - 8.0 * u) / 2.0;
        let p = |x: f64, y: f64| [x0 + x * u, yb + y * u];
        let mut add = |a: [f64; 2], b: [f64; 2]| {
            let (pa, pb) = (p(a[0], a[1]), p(b[0], b[1]));
            square.push([pa[0], pa[1], pb[0], pb[1]]);
        };
        let nn = 6.0 * n as f64;
        add([0.0, 0.0], [nn, 0.0]);
        add([0.0, 8.0], [nn, 8.0]);
        for k in 0..n {
            let o = 6.0 * k as f64;
            add([o, 2.0], [o + 6.0, 2.0]);
            add([o, 2.0], [o, 6.0]);
            add([o, 6.0], [o + 4.0, 6.0]);
            add([o + 4.0, 6.0], [o + 4.0, 4.0]);
            add([o + 4.0, 4.0], [o + 2.0, 4.0]);
        }
        add([nn, 2.0], [nn, 6.0]);
    } else if kind == "honeycomb" || kind == "honeycomb_relief" {
        let a = cell;
        let r = a / 3f64.sqrt();
        let dy = 1.5 * r;
        let mut centers = Vec::new();
        let nr = mx(0.0, ((h - line - 2.0 * r) / dy + 1e-9).floor() + 1.0) as i64;
        let n0 = if ring { round(l / a) } else { mx(0.0, ((l - line) / a + 1e-9).floor()) } as i64;
        let y0 = (h - (2.0 * r + (nr - 1) as f64 * dy)) / 2.0 + r;
        let x0 = if ring { a / 2.0 } else { (l - (n0 as f64 * a + if nr > 1 { a / 2.0 } else { 0.0 })) / 2.0 + a / 2.0 };
        for j in 0..nr {
            for i in -1..=n0 {
                let cx = x0 + i as f64 * a + if j & 1 == 1 { a / 2.0 } else { 0.0 };
                let cy = y0 + j as f64 * dy;
                let in_y = cy - r - t2 >= -1e-9 && cy + r + t2 <= h + 1e-9;
                if in_y && (ring || (cx - a / 2.0 - t2 >= -1e-9 && cx + a / 2.0 + t2 <= l + 1e-9)) {
                    centers.push([cx, cy]);
                }
            }
        }
        if centers.is_empty() {
            return Err("honeycomb: not a single whole cell fits — make the band bigger or the cell smaller".into());
        }
        let mut seen: HashSet<String> = HashSet::new();
        let vtx = |c: [f64; 2], k: i64| {
            let ang = PI / 2.0 + k as f64 * PI / 3.0;
            [c[0] + r * js_cos(ang), c[1] + r * js_sin(ang)]
        };
        let key1 = |v: [f64; 2]| format!("{},{}", crate::export::js_num_str(round(v[0] * 100.0)), crate::export::js_num_str(round(v[1] * 100.0)));
        for c in &centers {
            for k in 0..6 {
                let (p, q) = (vtx(*c, k), vtx(*c, (k + 1) % 6));
                let mut ks = [key1(p), key1(q)];
                ks.sort();
                let key = ks.join("|");
                if !seen.insert(key) {
                    continue;
                }
                segs.push([p[0], p[1], q[0], q[1]]);
            }
        }
        if kind == "honeycomb_relief" || fill_cells {
            hex = Some((centers, r, a));
        }
    } else {
        return Err("pattern must be honeycomb, honeycomb_relief, meander, triskele, symbol or knurl".into());
    }
    // корзины отрезков
    let bsz = mx(cell, line) * 1.5;
    let mut bins: HashMap<(i64, i64), Vec<([f64; 4], bool)>> = HashMap::new();
    let mut put = |s: [f64; 4], sq: bool| {
        let x1 = ((mn(s[0], s[2]) - t2) / bsz).floor() as i64;
        let x2 = ((mx(s[0], s[2]) + t2) / bsz).floor() as i64;
        let y1 = ((mn(s[1], s[3]) - t2) / bsz).floor() as i64;
        let y2 = ((mx(s[1], s[3]) + t2) / bsz).floor() as i64;
        for i in x1..=x2 {
            for j in y1..=y2 {
                bins.entry((i, j)).or_default().push((s, sq));
            }
        }
    };
    for s in &segs {
        put(*s, false);
    }
    for s in &square {
        put(*s, true);
    }
    let shape = if knurl_w.is_some() {
        Shape::Knurl
    } else if let Some((centers, r, a)) = hex {
        let mut cb: HashMap<(i64, i64), Vec<[f64; 2]>> = HashMap::new();
        for c in &centers {
            cb.entry(((c[0] / a).floor() as i64, (c[1] / a).floor() as i64)).or_default().push(*c);
        }
        Shape::Hex { r, a, bins: cb }
    } else {
        Shape::Segs
    };
    let s0 = to_u32(seed);
    Ok(Field {
        kind: kind.to_string(),
        l,
        h,
        cell,
        t2,
        ring,
        shape,
        knurl_w,
        frame,
        bins,
        bsz,
        figs,
        tilt_opt: opt.tilt.clone(),
        tilt: RefCell::new(HashMap::new()),
        rnd: RefCell::new(if s0 == 0.0 { 1.0 } else { s0 }),
    })
}

/// точка полосы и её ключ (для общих точек края)
#[derive(Clone, Copy)]
struct Pt {
    x: f64,
    y: f64,
}

/// patternSolid(L, H, g, f, top, below, outsideAt, periodic, frame)
#[allow(clippy::too_many_arguments)]
pub fn solid(l: f64, h: f64, g: f64, f: &dyn Fn(f64, f64) -> f64, top: &dyn Fn(f64, f64) -> f64, below: f64,
             outside_at: Option<&mut dyn FnMut(f64, f64) -> bool>, periodic: bool, frame: Option<Frame>) -> Vec<Tri> {
    let mut outside_at = outside_at;
    let (nx, ny, gx, gy) = match frame {
        Some(fr) => (fr.nx, fr.ny, 0.0, 0.0),
        None => {
            let nx = (l / g).ceil() as i64;
            let ny = (h / g).ceil() as i64;
            (nx, ny, l / nx as f64, h / ny as f64)
        }
    };
    let xy = |i: f64, j: f64| -> [f64; 2] {
        match frame {
            Some(fr) => [fr.o[0] + i * fr.e1[0] + j * fr.e2[0], fr.o[1] + i * fr.e1[1] + j * fr.e2[1]],
            None => [i * gx, j * gy],
        }
    };
    let w = (nx + 1) as usize;
    let mut val = vec![0.0f64; w * (ny + 1) as usize];
    for j in 0..=ny {
        for i in 0..=nx {
            let [x, y] = xy(if periodic && i == nx { 0.0 } else { i as f64 }, j as f64);
            let out = match outside_at.as_mut() {
                Some(o) => o(x, y),
                None => false,
            };
            let mut v = if out { -1.0 } else { f(x, y) };
            if v.abs() < 0.01 {
                v = if v > 0.0 { 0.01 } else { -0.01 };
            }
            val[j as usize * w + i as usize] = v;
        }
    }
    {
        let at = |val: &[f64], i: i64, j: i64| val[j as usize * w + i as usize];
        let mut flip = Vec::new();
        for j in 1..ny {
            for i in 1..nx {
                let s = at(&val, i, j) > 0.0;
                if (at(&val, i - 1, j) > 0.0) != s && (at(&val, i + 1, j) > 0.0) != s && (at(&val, i, j - 1) > 0.0) != s && (at(&val, i, j + 1) > 0.0) != s {
                    flip.push(j as usize * w + i as usize);
                }
            }
        }
        for k in flip {
            val[k] = if val[k] > 0.0 { -0.01 } else { 0.01 };
        }
    }
    let vv = |i: i64, j: i64| val[j as usize * w + if periodic { (i % nx) as usize } else { i as usize }];
    let ni = |i: i64| if periodic { i % nx } else { i };
    let mut ept: HashMap<(i64, i64, i64, i64), Pt> = HashMap::new();
    let mut edge_pt = |i1: i64, j1: i64, i2: i64, j2: i64, outside_at: &mut Option<&mut dyn FnMut(f64, f64) -> bool>| -> Pt {
        let (a1, a2) = (ni(i1), ni(i2));
        let k = if a1 < a2 || (a1 == a2 && j1 < j2) { (a1, j1, a2, j2) } else { (a2, j2, a1, j1) };
        if let Some(p) = ept.get(&k) {
            return *p;
        }
        let (a, b) = (vv(i1, j1), vv(i2, j2));
        let t = a / (a - b);
        let [mut x, mut y] = xy(i1 as f64 + (i2 - i1) as f64 * t, j1 as f64 + (j2 - j1) as f64 * t);
        if periodic && x > l - 1e-9 {
            x -= l;
        }
        if let Some(o) = outside_at.as_mut() {
            let (ia, ja, ib, jb) = if a > 0.0 { (i1, j1, i2, j2) } else { (i2, j2, i1, j1) };
            let pb = xy(ib as f64, jb as f64);
            if o(pb[0], pb[1]) {
                let (mut lo, mut hi) = (0.0f64, 1.0f64);
                for _ in 0..10 {
                    let m = (lo + hi) / 2.0;
                    let q = xy(ia as f64 + (ib - ia) as f64 * m, ja as f64 + (jb - ja) as f64 * m);
                    if o(q[0], q[1]) {
                        hi = m;
                    } else {
                        lo = m;
                    }
                }
                let tt = mn(lo * 0.95, if a > 0.0 { t } else { 1.0 - t });
                [x, y] = xy(ia as f64 + (ib - ia) as f64 * tt, ja as f64 + (jb - ja) as f64 * tt);
            }
        }
        let p = Pt { x, y };
        ept.insert(k, p);
        p
    };
    let mut tris = Vec::new();
    let tp = |p: Pt| [p.x, p.y, top(p.x, p.y)];
    let bt = |p: Pt| [p.x, p.y, -below];
    for j in 0..ny {
        for i in 0..nx {
            let c = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            let mut poly: Vec<Pt> = Vec::new();
            let mut is_edge: Vec<bool> = Vec::new();
            for k in 0..4 {
                let ((ai, aj), (bi, bj)) = (c[k], c[(k + 1) % 4]);
                let (va, vb) = (vv(ai, aj), vv(bi, bj));
                if va > 0.0 {
                    let [x, y] = xy(if periodic && ai == nx { 0.0 } else { ai as f64 }, aj as f64);
                    poly.push(Pt { x, y });
                    is_edge.push(false);
                }
                if (va > 0.0) != (vb > 0.0) {
                    poly.push(edge_pt(ai, aj, bi, bj, &mut outside_at));
                    is_edge.push(true);
                }
            }
            if poly.len() < 3 {
                continue;
            }
            let mut p0 = 0;
            if poly.len() == 4 && is_edge.iter().all(|e| !e) {
                let hh: Vec<f64> = poly.iter().map(|p| top(p.x, p.y)).collect();
                let (cx, cy) = ((poly[0].x + poly[2].x) / 2.0, (poly[0].y + poly[2].y) / 2.0);
                let hc = top(cx, cy);
                if ((hh[1] + hh[3]) / 2.0 - hc).abs() < ((hh[0] + hh[2]) / 2.0 - hc).abs() - 1e-9 {
                    p0 = 1;
                }
            }
            let pp: Vec<Pt> = if p0 == 1 { poly[1..].iter().chain(poly[..1].iter()).copied().collect() } else { poly.clone() };
            for k in 1..pp.len() - 1 {
                let t = [tp(pp[0]), tp(pp[k]), tp(pp[k + 1])];
                tris.push(t);
                tris.push([bt(pp[0]), bt(pp[k + 1]), bt(pp[k])]);
            }
            let n = poly.len();
            for k in 0..n {
                let k2 = (k + 1) % n;
                if is_edge[k] && is_edge[k2] {
                    let (a, b) = (poly[k], poly[k2]);
                    let tb = tp(b);
                    tris.push([bt(a), bt(b), tb]);
                    let tb2 = tp(b);
                    let ta = tp(a);
                    tris.push([bt(a), tb2, ta]);
                }
            }
        }
    }
    tris
}

/// smoothRegionAt(P): треугольники, связанные рёбрами с изломом меньше 20°
pub fn smooth_region_at(pos: &[f32], p: V3) -> Result<HashSet<usize>, String> {
    let t0 = crate::solids::face_at(pos, p, None).ok_or("onto_point is not on the surface of the model")?;
    let nt = pos.len() / 9;
    let mut nrm: Vec<Option<V3>> = Vec::with_capacity(nt);
    let mut em: HashMap<((i64, i64, i64), (i64, i64, i64)), Vec<usize>> = HashMap::new();
    for t in 0..nt {
        let o = t * 9;
        let f = |k: usize| pos[o + k] as f64;
        let a = [f(3) - f(0), f(4) - f(1), f(5) - f(2)];
        let b = [f(6) - f(0), f(7) - f(1), f(8) - f(2)];
        let n = crate::solids::cross(a, b);
        nrm.push(if crate::solids::length(n) > 1e-12 { Some(crate::solids::normalize(n)) } else { None });
        for e in 0..3 {
            let (ia, ib) = (o + e * 3, o + ((e + 1) % 3) * 3);
            let ka = key_of(pos[ia] as f64, pos[ia + 1] as f64, pos[ia + 2] as f64);
            let kb = key_of(pos[ib] as f64, pos[ib + 1] as f64, pos[ib + 2] as f64);
            if ka == kb {
                continue;
            }
            em.entry(if ka < kb { (ka, kb) } else { (kb, ka) }).or_default().push(t);
        }
    }
    let mut nb: HashMap<usize, Vec<usize>> = HashMap::new();
    for l in em.values() {
        if l.len() == 2 {
            nb.entry(l[0]).or_default().push(l[1]);
            nb.entry(l[1]).or_default().push(l[0]);
        }
    }
    let cs = js_cos(20.0 * PI / 180.0);
    let mut seen: HashSet<usize> = HashSet::from([t0]);
    let mut st = vec![t0];
    while let Some(t) = st.pop() {
        for &u in nb.get(&t).map(|v| v.as_slice()).unwrap_or(&[]) {
            if seen.contains(&u) {
                continue;
            }
            if let (Some(a), Some(b)) = (nrm[t], nrm[u]) {
                if crate::solids::dot(a, b) < cs {
                    continue;
                }
            }
            seen.insert(u);
            st.push(u);
        }
    }
    Ok(seen)
}
