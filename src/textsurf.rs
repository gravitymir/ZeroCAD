//! Знаки и текст на поверхности для документа без вкладки (doc.rs), бит в
//! бит с app.js: штрихи знаков (`SYMBOLS.*.strokes`), силуэт `{swirl}`
//! (`polySignedDist`), тело узора marching squares (`patternSolid` — в
//! варианте знака: без рамки, кольца и обхода дыр), тело знака
//! (`symbolSolid`), строка со знаками (`textSolidFlat`) и отображатель строки
//! на поверхность (`textMapper`: обёртка по цилиндру и проекция лучами).

use crate::solids::{cross, dot, length, normalize, sub, V3};
use std::collections::HashMap;
use zc_core::jsmath::{js_cos, js_sin};
use zc_core::js_hypot2;

type Tri = [V3; 3];
const PI: f64 = std::f64::consts::PI;

fn mn(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b }
}
fn mx(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}
fn adds(a: V3, v: V3, s: f64) -> V3 {
    [a[0] + v[0] * s, a[1] + v[1] * s, a[2] + v[2] * s]
}

/// штрихи знака [x1, y1, x2, y2] вокруг (0, 0), размах 1
fn strokes(name: &str) -> Vec<[f64; 4]> {
    strokes_with(name, None, 0.0)
}

/// SYMBOLS[name].strokes({turns, rotate})
pub fn strokes_with(name: &str, turns: Option<f64>, rot: f64) -> Vec<[f64; 4]> {
    let mut out = Vec::new();
    match name {
        "triskele" => {
            let turns = turns.unwrap_or(1.25);
            let th_all = turns * 2.0 * PI;
            let ns = 24f64.max(crate::jsnum::js_round(turns * 40.0)) as usize;
            for k in 0..3 {
                let ph = PI / 2.0 + rot + k as f64 * 2.0 * PI / 3.0;
                let (cx, cy) = (js_cos(ph), js_sin(ph));
                let mut prev: Option<[f64; 2]> = None;
                for q in 0..=ns {
                    let t = q as f64 / ns as f64;
                    let th = ph + PI + t * th_all;
                    let r = 1.0 - 0.9 * t;
                    let p = [cx + r * js_cos(th), cy + r * js_sin(th)];
                    if let Some(pr) = prev {
                        out.push([pr[0], pr[1], p[0], p[1]]);
                    }
                    prev = Some(p);
                }
            }
        }
        "spiral" => {
            let turns = turns.unwrap_or(2.25);
            let th_all = turns * 2.0 * PI;
            let ns = 32f64.max(crate::jsnum::js_round(turns * 48.0)) as usize;
            let mut prev: Option<[f64; 2]> = None;
            for q in 0..=ns {
                let t = q as f64 / ns as f64;
                let th = PI / 3.0 + rot + t * th_all;
                let r = 1.0 - 0.88 * t;
                let p = [r * js_cos(th), r * js_sin(th)];
                if let Some(pr) = prev {
                    out.push([pr[0], pr[1], p[0], p[1]]);
                }
                prev = Some(p);
            }
        }
        _ => {}
    }
    out
}

fn seg_dist(px: f64, py: f64, s: &[f64; 4]) -> f64 {
    let (dx, dy) = (s[2] - s[0], s[3] - s[1]);
    let l2 = dx * dx + dy * dy;
    let mut t = if l2 > 0.0 { ((px - s[0]) * dx + (py - s[1]) * dy) / l2 } else { 0.0 };
    t = mx(0.0, mn(1.0, t));
    js_hypot2(px - s[0] - t * dx, py - s[1] - t * dy)
}

pub fn poly_signed_dist(rings: &[Vec<[f64; 2]>], x: f64, y: f64) -> f64 {
    let (mut inside, mut d2) = (false, f64::INFINITY);
    for r in rings {
        let mut j = r.len() - 1;
        for i in 0..r.len() {
            let (a, b) = (r[i], r[j]);
            if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0] {
                inside = !inside;
            }
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l2 = dx * dx + dy * dy;
            let t = if l2 > 0.0 { mx(0.0, mn(1.0, ((x - a[0]) * dx + (y - a[1]) * dy) / l2)) } else { 0.0 };
            let (ex, ey) = (a[0] + t * dx - x, a[1] + t * dy - y);
            d2 = mn(d2, ex * ex + ey * ey);
            j = i;
        }
    }
    let d = d2.sqrt();
    if inside { d } else { -d }
}

/// patternSolid(L, H, g, f, () => above, below) без рамки, кольца и дыр:
/// точки [x, y, z] от левого нижнего угла квадрата
fn pattern_solid(l: f64, h: f64, g: f64, f: &dyn Fn(f64, f64) -> f64, above: f64, below: f64) -> Vec<Tri> {
    let nx = (l / g).ceil() as i64;
    let ny = (h / g).ceil() as i64;
    let (gx, gy) = (l / nx as f64, h / ny as f64);
    let w = (nx + 1) as usize;
    let mut val = vec![0.0f64; w * (ny + 1) as usize];
    for j in 0..=ny {
        for i in 0..=nx {
            let (x, y) = (i as f64 * gx, j as f64 * gy);
            let mut v = f(x, y);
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
    let vv = |i: i64, j: i64| val[j as usize * w + i as usize];
    let mut ept: HashMap<(i64, i64, i64, i64), [f64; 2]> = HashMap::new();
    let mut edge_pt = |i1: i64, j1: i64, i2: i64, j2: i64| -> [f64; 2] {
        let k = if i1 < i2 || (i1 == i2 && j1 < j2) { (i1, j1, i2, j2) } else { (i2, j2, i1, j1) };
        if let Some(p) = ept.get(&k) {
            return *p;
        }
        let (a, b) = (vv(i1, j1), vv(i2, j2));
        let t = a / (a - b);
        let p = [(i1 as f64 + (i2 - i1) as f64 * t) * gx, (j1 as f64 + (j2 - j1) as f64 * t) * gy];
        ept.insert(k, p);
        p
    };
    let top = |p: [f64; 2]| [p[0], p[1], above];
    let bot = |p: [f64; 2]| [p[0], p[1], -below];
    let mut tris = Vec::new();
    for j in 0..ny {
        for i in 0..nx {
            let c = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
            let (mut poly, mut is_edge): (Vec<[f64; 2]>, Vec<bool>) = (Vec::new(), Vec::new());
            for k in 0..4 {
                let ((ai, aj), (bi, bj)) = (c[k], c[(k + 1) % 4]);
                let (va, vb) = (vv(ai, aj), vv(bi, bj));
                if va > 0.0 {
                    poly.push([ai as f64 * gx, aj as f64 * gy]);
                    is_edge.push(false);
                }
                if (va > 0.0) != (vb > 0.0) {
                    poly.push(edge_pt(ai, aj, bi, bj));
                    is_edge.push(true);
                }
            }
            if poly.len() < 3 {
                continue;
            }
            // верх ровный: диагональ целой клетки не выбирается (p0 = 0)
            for k in 1..poly.len() - 1 {
                tris.push([top(poly[0]), top(poly[k]), top(poly[k + 1])]);
                tris.push([bot(poly[0]), bot(poly[k + 1]), bot(poly[k])]);
            }
            for k in 0..poly.len() {
                let k2 = (k + 1) % poly.len();
                if is_edge[k] && is_edge[k2] {
                    let (a, b) = (poly[k], poly[k2]);
                    tris.push([bot(a), bot(b), top(b)]);
                    tris.push([bot(a), top(b), top(a)]);
                }
            }
        }
    }
    tris
}

/// symbolSolid(name, h, above, below): тело знака в квадрате h × h
fn symbol_solid(name: &str, h: f64, above: f64, below: f64) -> Vec<Tri> {
    if name == "swirl" {
        let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
        for r in crate::text::SWIRL {
            for p in r.iter() {
                x0 = mn(x0, p[0]);
                y0 = mn(y0, p[1]);
                x1 = mx(x1, p[0]);
                y1 = mx(y1, p[1]);
            }
        }
        let k = h * 0.98 / mx(x1 - x0, y1 - y0);
        let (cx, cy) = (h / 2.0 - (x0 + x1) / 2.0 * k, h / 2.0 - (y0 + y1) / 2.0 * k);
        let rings: Vec<Vec<[f64; 2]>> = crate::text::SWIRL.iter().map(|r| r.iter().map(|p| [cx + p[0] * k, cy + p[1] * k]).collect()).collect();
        return pattern_solid(h, h, mn(0.5, h / 40.0), &|x, y| poly_signed_dist(&rings, x, y), above, below);
    }
    let line = 0.1 * h;
    let t2 = line / 2.0;
    let raw = strokes(name);
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    for sg in &raw {
        x0 = mn(mn(x0, sg[0]), sg[2]);
        x1 = mx(mx(x1, sg[0]), sg[2]);
        y0 = mn(mn(y0, sg[1]), sg[3]);
        y1 = mx(mx(y1, sg[1]), sg[3]);
    }
    let k = (h - line) / mx(x1 - x0, y1 - y0);
    let (cmx, cmy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let segs: Vec<[f64; 4]> =
        raw.iter().map(|sg| [h / 2.0 + (sg[0] - cmx) * k, h / 2.0 + (sg[1] - cmy) * k, h / 2.0 + (sg[2] - cmx) * k, h / 2.0 + (sg[3] - cmy) * k]).collect();
    let f = |x: f64, y: f64| {
        let mut m = f64::NEG_INFINITY;
        for sg in &segs {
            m = mx(m, t2 - seg_dist(x, y, sg));
        }
        m
    };
    pattern_solid(h, h, mn(0.5, line / 3.0), &f, above, below)
}

/// textSolidFlat(P0, u, v, n, p, above, below): буквы по клеткам + знаки
#[allow(clippy::too_many_arguments)]
pub fn text_solid_flat(p0: V3, u: V3, v: V3, n: V3, st: &str, h: f64, above: f64, below: f64) -> Vec<Tri> {
    let s = h / 14.0;
    let cells = crate::text::cells_fine(st);
    let mut tris = crate::text::build_solid(p0, u, v, n, &cells, s, above, below);
    let Ok((items, _)) = crate::text::layout(st) else { return tris };
    for it in items {
        let Some(sym) = it.sym else { continue };
        let x0 = it.x as f64 * 2.0 * s;
        for t in symbol_solid(&sym, h, above, below) {
            tris.push(t.map(|q| {
                let a = adds(p0, u, x0 + q[0]);
                let b = adds(a, v, q[1]);
                adds(b, n, q[2])
            }));
        }
    }
    tris
}

/// textSolidFlat(…, cells): только эти клетки (одна буква эскиза)
#[allow(clippy::too_many_arguments)]
pub fn text_solid_cells(p0: V3, u: V3, v: V3, n: V3, cells: &crate::text::Cells, h: f64, above: f64, below: f64) -> Vec<Tri> {
    crate::text::build_solid(p0, u, v, n, cells, h / 14.0, above, below)
}

/// v.applyAxisAngle(axis, angle)
fn apply_axis_angle(v: V3, axis: V3, angle: f64) -> V3 {
    let half = angle / 2.0;
    let s = js_sin(half);
    let (qx, qy, qz, qw) = (axis[0] * s, axis[1] * s, axis[2] * s, js_cos(half));
    crate::solids::apply_quat(v, [qx, qy, qz, qw])
}

enum Hit {
    Miss,
    Steep,
    On(V3, V3),
}

pub enum Mapper {
    /// плоскость: mapAll — как есть
    Plane,
    Wrap { c: V3, u: V3, v: V3, n: V3, a0: V3, ax: V3, axp: V3, er: V3, r0: f64, sgn: f64, dir: f64 },
    Project { c: V3, u: V3, v: V3, n: V3, tp: Vec<f32>, bins: HashMap<(i64, i64), Vec<usize>>, cache: HashMap<(i64, i64), Option<(bool, V3, V3)>>, missed: usize },
}

pub struct Mapped {
    pub u: V3,
    pub v: V3,
    pub p0: V3,
    pub m: Mapper,
    pub info: Vec<(&'static str, f64)>,
}

/// textMapper('wrap', C, n, …): axis_point, axis — уже разобраны
pub fn wrap_mapper(c: V3, n: V3, w: f64, hh: f64, a0: V3, axis: V3) -> Result<Mapped, String> {
    wrap_mapper_band(c, n, w, hh, a0, axis, 0)
}

/// textMapper('wrap', …) с пределом длины: band 0 — текст (полуокружность),
/// 1 — узор (fullTurn: почти вся окружность), 2 — кольцо (ring: вся)
#[allow(clippy::too_many_arguments)]
pub fn wrap_mapper_band(c: V3, n: V3, w: f64, hh: f64, a0: V3, axis: V3, band: u8) -> Result<Mapped, String> {
    if length(axis) < 1e-9 {
        return Err("wrap.axis must not be zero".into());
    }
    let ax = normalize(axis);
    let (u, v) = crate::text::basis(n);
    if dot(v, ax).abs() < 0.999 {
        return Err("wrap: the face must be parallel to the axis (the line runs around it)".into());
    }
    let axp = adds(a0, ax, dot(sub(c, a0), ax));
    let er0 = sub(c, axp);
    let r0 = length(er0);
    if r0 < 1.0 {
        return Err("wrap: the centre is on the axis".into());
    }
    let er = normalize(er0);
    let sgn = dot(n, er);
    if (sgn.abs() - 1.0).abs() > 0.01 {
        return Err("wrap: normal must point along the radius (away from or to the axis)".into());
    }
    let lim = match band {
        2 => 2.0 * PI * r0 * (1.0 + 1e-9),
        1 => 2.0 * PI * r0 * 0.999,
        _ => PI * r0,
    };
    if w > lim {
        return Err(if band > 0 { "wrap: the band is longer than the circumference" } else { "wrap: the text is longer than half the circumference" }.into());
    }
    let sg = dot(u, cross(ax, er));
    let dir = if sg > 0.0 { 1.0 } else if sg < 0.0 { -1.0 } else { 1.0 };
    let p0 = adds(adds(c, u, -w / 2.0), v, -hh / 2.0);
    let info = vec![("wrapped_radius_mm", crate::jsnum::fixed(r0, 3)), ("arc_deg", crate::jsnum::fixed(w / r0 * 180.0 / PI, 2))];
    Ok(Mapped { u, v, p0, m: Mapper::Wrap { c, u, v, n, a0, ax, axp, er, r0, sgn, dir }, info })
}

/// textMapper('project', C, n, …, {rotate})
pub fn project_mapper(c: V3, n: V3, w: f64, hh: f64, rotate: f64, pos: &[f32]) -> Result<Mapped, String> {
    project_mapper_only(c, n, w, hh, rotate, pos, None)
}

/// то же с opt.onlyTris: лучи — только по этим треугольникам
pub fn project_mapper_only(c: V3, n: V3, w: f64, hh: f64, rotate: f64, pos: &[f32], only: Option<&std::collections::HashSet<usize>>) -> Result<Mapped, String> {
    let (bu, bv) = crate::text::basis(n);
    let ra = rotate * PI / 180.0;
    let (cr, sr) = (js_cos(ra), js_sin(ra));
    let u = adds([bu[0] * cr, bu[1] * cr, bu[2] * cr], bv, sr);
    let v = adds([bv[0] * cr, bv[1] * cr, bv[2] * cr], bu, -sr);
    let p0 = adds(adds(c, u, -w / 2.0), v, -hh / 2.0);
    const BIN: f64 = 2.0;
    const M0: f64 = 3.0;
    let (xlo, xhi, ylo, yhi) = (-w / 2.0 - M0, w / 2.0 + M0, -hh / 2.0 - M0, hh / 2.0 + M0);
    let mut bins: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut tp: Vec<f32> = Vec::new();
    for (ti, t) in pos.chunks_exact(9).enumerate() {
        if only.is_some_and(|s| !s.contains(&ti)) {
            continue;
        }
        let f = |o: usize| [t[o] as f64, t[o + 1] as f64, t[o + 2] as f64];
        let (a, b, cc) = (f(0), f(3), f(6));
        let nf = cross(sub(b, a), sub(cc, a));
        let ln = length(nf);
        if ln < 1e-4 || !(dot(nf, n) > 1e-9 * ln) {
            continue;
        }
        let (mut lx, mut hx, mut ly, mut hy, mut below) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY, false);
        for p in [a, b, cc] {
            let d = sub(p, c);
            let (x, y) = (dot(d, u), dot(d, v));
            if dot(d, n) <= 1e-3 {
                below = true;
            }
            lx = mn(lx, x);
            hx = mx(hx, x);
            ly = mn(ly, y);
            hy = mx(hy, y);
        }
        if !below || hx < xlo || lx > xhi || hy < ylo || ly > yhi {
            continue;
        }
        let id = tp.len() / 9;
        tp.extend_from_slice(t);
        for i in (lx / BIN).floor() as i64..=(hx / BIN).floor() as i64 {
            for j in (ly / BIN).floor() as i64..=(hy / BIN).floor() as i64 {
                bins.entry((i, j)).or_default().push(id);
            }
        }
    }
    Ok(Mapped { u, v, p0, m: Mapper::Project { c, u, v, n, tp, bins, cache: HashMap::new(), missed: 0 }, info: Vec::new() })
}

/// луч из точки строки (x, y) вдоль −n: попадание, «ребром» или мимо
#[allow(clippy::too_many_arguments)]
fn project_hit(c: V3, u: V3, v: V3, n: V3, tp: &[f32], bins: &HashMap<(i64, i64), Vec<usize>>,
               cache: &mut HashMap<(i64, i64), Option<(bool, V3, V3)>>, missed: &mut usize, x: f64, y: f64) -> Hit {
    let look = [-n[0], -n[1], -n[2]];
    let cast = |o: V3| -> Option<(V3, V3)> {
        let d = sub(o, c);
        let l = bins.get(&((dot(d, u) / 2.0).floor() as i64, (dot(d, v) / 2.0).floor() as i64))?;
        let (mut best, mut bt) = (None, f64::INFINITY);
        for &id in l {
            let q = &tp[id * 9..id * 9 + 9];
            let f = |k: usize| [q[k] as f64, q[k + 1] as f64, q[k + 2] as f64];
            let (a, b, cc) = (f(0), f(3), f(6));
            let e1 = sub(b, a);
            let e2 = sub(cc, a);
            let pv = cross(look, e2);
            let det = dot(e1, pv);
            if det.abs() < 1e-12 {
                continue;
            }
            let inv = 1.0 / det;
            let tv = sub(o, a);
            let uu = dot(tv, pv) * inv;
            if uu < -1e-6 || uu > 1.0 + 1e-6 {
                continue;
            }
            let qv = cross(tv, e1);
            let vv = dot(look, qv) * inv;
            if vv < -1e-6 || uu + vv > 1.0 + 1e-6 {
                continue;
            }
            let t = dot(e2, qv) * inv;
            if t > 1e-6 && t < bt {
                bt = t;
                best = Some((adds(o, look, t), normalize(cross(e1, e2))));
            }
        }
        best
    };
    let k = (crate::jsnum::js_round(x * 1e5) as i64, crate::jsnum::js_round(y * 1e5) as i64);
    let r = match cache.get(&k) {
        Some(r) => *r,
        None => {
            let o = adds(adds(adds(c, u, x), v, y), n, 1e-3);
            let r = match cast(o) {
                None => {
                    *missed += 1;
                    None
                }
                Some((s, mut nf)) => {
                    if dot(nf, n) < 0.0 {
                        nf = [-nf[0], -nf[1], -nf[2]];
                    }
                    Some((dot(nf, n) < 0.17, s, nf))
                }
            };
            cache.insert(k, r);
            r
        }
    };
    match r {
        None => Hit::Miss,
        Some((true, _, _)) => Hit::Steep,
        Some((false, s, nf)) => Hit::On(s, nf),
    }
}

impl Mapped {
    /// узор на плоскости: {u, v, P0, mapAll: t => t, info: {}}
    pub fn plane(u: V3, v: V3, p0: V3) -> Mapped {
        Mapped { u, v, p0, m: Mapper::Plane, info: Vec::new() }
    }
    /// plan(P): место точки в строке (x, y) и глубина над поверхностью
    pub fn plan(&mut self, p: V3) -> (f64, f64, f64) {
        match &mut self.m {
            Mapper::Plane => (dot(sub(p, self.p0), self.u), dot(sub(p, self.p0), self.v), 0.0),
            Mapper::Wrap { c, v, a0, ax, er, r0, sgn, dir, .. } => {
                let mut w = sub(p, *a0);
                w = adds(w, *ax, -dot(w, *ax));
                let phi = zc_core::jsmath::js_atan2(dot(*ax, cross(*er, w)), dot(*er, w));
                (*dir * phi * *r0, dot(sub(p, *c), *v), *sgn * (length(w) - *r0))
            }
            Mapper::Project { c, u, v, n, tp, bins, cache, missed } => {
                let d = sub(p, *c);
                let (x, y) = (dot(d, *u), dot(d, *v));
                let depth = match project_hit(*c, *u, *v, *n, tp, bins, cache, missed, x, y) {
                    Hit::On(s, nf) => dot(sub(p, s), nf),
                    _ => f64::INFINITY,
                };
                (x, y, depth)
            }
        }
    }
    /// hits(x, y): под точкой полосы есть нормальная поверхность (обход дыр узором)
    pub fn hits(&mut self, x: f64, y: f64) -> bool {
        match &mut self.m {
            Mapper::Wrap { .. } | Mapper::Plane => true,
            Mapper::Project { c, u, v, n, tp, bins, cache, missed } => {
                matches!(project_hit(*c, *u, *v, *n, tp, bins, cache, missed, x, y), Hit::On(..))
            }
        }
    }
    /// число точек, посчитанных лучом (у проекции)
    pub fn points(&self) -> Option<usize> {
        match &self.m {
            Mapper::Project { cache, .. } => Some(cache.len()),
            _ => None,
        }
    }
    /// mapAll(flat): треугольники строки — на поверхность
    pub fn map_all(&mut self, flat: &[Tri]) -> Result<Vec<Tri>, String> {
        match &mut self.m {
            Mapper::Plane => Ok(flat.to_vec()),
            Mapper::Wrap { c, u, v, n, ax, axp, er, r0, sgn, dir, .. } => Ok(flat
                .iter()
                .map(|t| {
                    t.map(|x| {
                        let d = sub(x, *c);
                        let (xx, yy, zz) = (dot(d, *u), dot(d, *v), dot(d, *n));
                        let e = apply_axis_angle(*er, *ax, *dir * xx / *r0);
                        adds(adds(*axp, e, *r0 + zz * *sgn), *v, yy)
                    })
                })
                .collect()),
            Mapper::Project { c, u, v, n, tp, bins, cache, missed } => {
                let (c, u, v, n) = (*c, *u, *v, *n);
                let mut hit_at = |x: f64, y: f64| project_hit(c, u, v, n, tp, bins, cache, missed, x, y);
                let (mut miss, mut steep) = (false, false);
                let mut tris = Vec::with_capacity(flat.len());
                for t in flat {
                    tris.push(t.map(|x| {
                        let d = sub(x, c);
                        match hit_at(dot(d, u), dot(d, v)) {
                            Hit::On(s, nf) => adds(s, nf, dot(d, n)),
                            Hit::Steep => {
                                steep = true;
                                x
                            }
                            Hit::Miss => {
                                miss = true;
                                x
                            }
                        }
                    }));
                }
                if miss {
                    return Err(format!("project: part of the text falls past the model ({} points) — move it or make it smaller", missed));
                }
                if steep {
                    return Err("project: part of the text lands on faces almost parallel to the view — the letters would stand on edge".into());
                }
                for (i, f) in flat.iter().enumerate() {
                    for e in 0..3 {
                        let l0 = length(sub(f[e], f[(e + 1) % 3]));
                        let l1 = length(sub(tris[i][e], tris[i][(e + 1) % 3]));
                        if l0 > 1e-6 && l1 > 8.0 * l0 + 0.5 {
                            return Err("project: the text runs over another surface on the way (a fin, a rib, a step) — part of the letters would jump onto it; move or rotate the text".into());
                        }
                    }
                }
                Ok(tris)
            }
        }
    }
}
