//! Эскиз для документа без вкладки (doc.rs), бит в бит с app.js: линии
//! (`addGuide` — без наложения на уже нарисованные, `eraseGuideSegment`,
//! `guideLineThrough`), «отрезок на грани» (`segmentOnSomeFace`), точки
//! окружности (`circlePoints`), кривые Безье (`smoothAnchors`,
//! `curveChordPoints`, `bezierPoints`) и изгиб дугой (`circle3`,
//! `arcSampler`, `arcChordCount`, `arcBendPoints`).

use crate::solids::{adds, cross, dist, dot, len_sq, length, normalize, scale, sub, V3};
use zc_core::jsmath::{js_acos, js_asin, js_atan2, js_cos, js_sin};

const PI: f64 = std::f64::consts::PI;

/// нарисованная линия (guide): концы, «не продлевать», номер кривой
#[derive(Clone)]
pub struct Guide {
    pub a: V3,
    pub b: V3,
    pub no_ext: bool,
    pub curve: f64,
}

fn mn(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b }
}
fn mx(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}
fn mid(a: V3, b: V3) -> V3 {
    // a.clone().add(b).multiplyScalar(0.5)
    scale([a[0] + b[0], a[1] + b[1], a[2] + b[2]], 0.5)
}

/// addGuideRaw: в список, как есть
fn add_raw(gs: &mut Vec<Guide>, a: V3, b: V3, no_ext: bool, curve: f64) {
    gs.push(Guide { a, b, no_ext, curve });
}

/// addGuide(A, B, noExt, curve): только те части, что не лежат на уже
/// нарисованных линиях той же прямой
pub fn add_guide(gs: &mut Vec<Guide>, a: V3, b: V3, no_ext: bool, curve: f64) {
    let d = sub(b, a);
    let l = length(d);
    if l < 1e-6 {
        return;
    }
    let u = scale(d, 1.0 / l);
    let perp = |p: V3| {
        let w = sub(p, a);
        length(adds(w, u, -dot(w, u)))
    };
    let mut cov: Vec<[f64; 2]> = Vec::new();
    for g in gs.iter() {
        if perp(g.a) > 1e-3 || perp(g.b) > 1e-3 {
            continue;
        }
        let (t0, t1) = (dot(sub(g.a, a), u), dot(sub(g.b, a), u));
        let lo = mx(0.0, mn(t0, t1));
        let hi = mn(l, mx(t0, t1));
        if hi - lo > 1e-6 {
            cov.push([lo, hi]);
        }
    }
    if cov.is_empty() {
        add_raw(gs, a, b, no_ext, curve);
        return;
    }
    // sort((x, y) => x[0] - y[0]) — устойчиво
    cov.sort_by(|x, y| x[0].partial_cmp(&y[0]).unwrap_or(std::cmp::Ordering::Equal));
    let mut cur = 0.0;
    for [lo, hi] in cov {
        if lo - cur > 1e-3 {
            add_raw(gs, adds(a, u, cur), adds(a, u, lo), no_ext, curve);
        }
        cur = mx(cur, hi);
    }
    if l - cur > 1e-3 {
        add_raw(gs, adds(a, u, cur), b, no_ext, curve);
    }
}

/// eraseGuideSegment(A, B): стереть кусок A–B у первой линии, на которой он
/// лежит; хвосты остаются
pub fn erase_guide_segment(gs: &mut Vec<Guide>, a: V3, b: V3) -> bool {
    for i in 0..gs.len() {
        let g = gs[i].clone();
        let d = sub(g.b, g.a);
        let l = length(d);
        if l < 1e-6 {
            continue;
        }
        let u = scale(d, 1.0 / l);
        let (va, vb) = (sub(a, g.a), sub(b, g.a));
        let (ta, tb) = (dot(va, u), dot(vb, u));
        if length(adds(va, u, -ta)) > 0.02 {
            continue;
        }
        if length(adds(vb, u, -tb)) > 0.02 {
            continue;
        }
        let (t0, t1) = (mn(ta, tb), mx(ta, tb));
        if t1 < 0.05 || t0 > l - 0.05 {
            continue;
        }
        let mut tails = Vec::new();
        if t0 > 0.05 {
            tails.push((g.a, adds(g.a, u, t0)));
        }
        if t1 < l - 0.05 {
            tails.push((adds(g.a, u, t1), g.b));
        }
        gs.remove(i);
        for (pa, pb) in tails {
            add_guide(gs, pa, pb, g.no_ext, g.curve);
        }
        return true;
    }
    false
}

/// guideLineThrough(P, tol): прямая из нарисованных отрезков через точку
pub struct LineRun {
    pub a: V3,
    pub b: V3,
    pub curve: f64,
}
pub fn guide_line_through(gs: &[Guide], p: V3, tol: f64) -> Option<LineRun> {
    let on_seg = |g: &Guide| {
        let u = sub(g.b, g.a);
        let l2 = len_sq(u);
        if l2 < 1e-12 {
            return false;
        }
        let t = mx(0.0, mn(1.0, dot(sub(p, g.a), u) / l2));
        dist(adds(g.a, u, t), p) < tol
    };
    let start = gs.iter().find(|g| on_seg(g))?;
    let dir = normalize(sub(start.b, start.a));
    let on_line = |g: &Guide| {
        let u = sub(g.b, g.a);
        if len_sq(u) < 1e-12 || dot(normalize(u), dir).abs() < 0.9999 {
            return false;
        }
        let w = sub(g.a, p);
        length(adds(w, dir, -dot(w, dir))) < tol
    };
    let run: Vec<&Guide> = gs.iter().filter(|g| on_line(g)).collect();
    if run.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    let (mut ra, mut rb) = (None, None);
    for g in &run {
        for q in [g.a, g.b] {
            let t = dot(sub(q, p), dir);
            if t < lo {
                lo = t;
                ra = Some(q);
            }
            if t > hi {
                hi = t;
                rb = Some(q);
            }
        }
    }
    let (ra, rb) = (ra?, rb?);
    if dist(ra, rb) < 0.5 {
        return None;
    }
    Some(LineRun { a: ra, b: rb, curve: run[0].curve })
}

/// segmentOnSomeFace(A, B): на земле или в плоскости какого-то треугольника
pub fn segment_on_some_face(mesh: &[f32], a: V3, b: V3) -> bool {
    if a[2].abs() < 0.01 && b[2].abs() < 0.01 {
        return true;
    }
    for t in 0..mesh.len() / 9 {
        let n = crate::solids::tri_normal(mesh, t);
        let d0 = n[0] * mesh[t * 9] as f64 + n[1] * mesh[t * 9 + 1] as f64 + n[2] * mesh[t * 9 + 2] as f64;
        if (dot(n, a) - d0).abs() < 0.05 && (dot(n, b) - d0).abs() < 0.05 {
            return true;
        }
    }
    false
}

/// circlePoints(center, normal, R, n)
pub fn circle_points(c: V3, normal: V3, r: f64, n: usize) -> Vec<V3> {
    let u = normalize(cross(if normal[2].abs() < 0.9 { [0., 0., 1.] } else { [1., 0., 0.] }, normal));
    let v = cross(normal, u);
    (0..n)
        .map(|i| {
            let a = i as f64 / n as f64 * PI * 2.0;
            adds(adds(c, u, js_cos(a) * r), v, js_sin(a) * r)
        })
        .collect()
}

/// узел кривой: точка и ручки
#[derive(Clone, Copy)]
pub struct Anchor {
    pub p: V3,
    pub h_in: Option<V3>,
    pub h_out: Option<V3>,
}

/// smoothAnchors(points, closed, tension)
pub fn smooth_anchors(pts: &[V3], closed: bool, t: f64) -> Vec<Anchor> {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let p = pts[i];
            let prev = pts[if closed { (i + n - 1) % n } else { i.saturating_sub(1) }];
            let next = pts[if closed { (i + 1) % n } else { (i + 1).min(n - 1) }];
            let dir = scale(sub(next, prev), t);
            Anchor { p, h_in: Some(sub(p, dir)), h_out: Some([p[0] + dir[0], p[1] + dir[1], p[2] + dir[2]]) }
        })
        .collect()
}

/// bezierPoints: деление пополам по де Кастельжо, пока ручки не лягут
fn bezier_points(p0: V3, c1: V3, c2: V3, p3: V3, tol: f64, out: &mut Vec<V3>, depth: u32) {
    let d = sub(p3, p0);
    let l = length(d);
    let flat = if l < 1e-9 {
        mx(dist(c1, p0), dist(c2, p0))
    } else {
        let u = scale(d, 1.0 / l);
        let off = |q: V3| {
            let w = sub(q, p0);
            length(adds(w, u, -dot(w, u)))
        };
        mx(off(c1), off(c2))
    };
    if depth >= 12 || flat <= tol {
        out.push(p3);
        return;
    }
    let (a1, a2, a3) = (mid(p0, c1), mid(c1, c2), mid(c2, p3));
    let (b1, b2) = (mid(a1, a2), mid(a2, a3));
    let m = mid(b1, b2);
    bezier_points(p0, a1, b1, m, tol, out, depth + 1);
    bezier_points(m, b2, a3, p3, tol, out, depth + 1);
}

/// curveChordPoints(anchors, closed, tol)
pub fn curve_chord_points(an: &[Anchor], closed: bool, tol: f64) -> Vec<V3> {
    let tol = if tol == 0.0 || tol.is_nan() { 0.4 } else { tol }; // tol || PEN_TOL
    let n = an.len();
    if n < 2 {
        return an.iter().map(|a| a.p).collect();
    }
    let last = if closed { n } else { n - 1 };
    let mut pts = Vec::new();
    for i in 0..last {
        let (a, b) = (an[i], an[(i + 1) % n]);
        let c1 = a.h_out.unwrap_or(a.p);
        let c2 = b.h_in.unwrap_or(b.p);
        let mut part = vec![a.p];
        bezier_points(a.p, c1, c2, b.p, tol, &mut part, 0);
        let stop = if closed && i == last - 1 { part.len() - 1 } else { part.len() };
        for k in (if i > 0 { 1 } else { 0 })..stop {
            pts.push(part[k]);
        }
    }
    pts
}

/// circle3(A, B, C): центр, нормаль, радиус окружности через три точки
fn circle3(a: V3, b: V3, c: V3) -> Option<(V3, V3, f64)> {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let n = cross(ab, ac);
    let n2 = len_sq(n);
    if n2 < 1e-9 {
        return None;
    }
    let s = 1.0 / (2.0 * n2);
    let t = adds(adds([0.0; 3], cross(n, ab), len_sq(ac)), cross(ac, n), len_sq(ab));
    let center = { let q = scale(t, s); [q[0] + a[0], q[1] + a[1], q[2] + a[2]] };
    Some((center, n, dist(center, a)))
}

/// arcSampler(A, B, P): t ∈ [0, 1] → точка дуги через ручку P; R = 0 — прямая
pub struct Arc {
    pub r: f64,
    center: V3,
    u: V3,
    v: V3,
    sweep: f64,
    a: V3,
    b: V3,
}
impl Arc {
    pub fn at(&self, t: f64) -> V3 {
        if self.r == 0.0 {
            // lerpVectors(A, B, t)
            return [self.a[0] + (self.b[0] - self.a[0]) * t, self.a[1] + (self.b[1] - self.a[1]) * t, self.a[2] + (self.b[2] - self.a[2]) * t];
        }
        adds(adds(self.center, self.u, js_cos(t * self.sweep) * self.r), self.v, js_sin(t * self.sweep) * self.r)
    }
}
pub fn arc_sampler(a: V3, b: V3, p: V3) -> Arc {
    let Some((center, n, r)) = circle3(a, b, p) else {
        return Arc { r: 0.0, center: [0.0; 3], u: [0.0; 3], v: [0.0; 3], sweep: 0.0, a, b };
    };
    let u = normalize(sub(a, center));
    let w = normalize(n);
    let v = cross(w, u);
    let ang = |x: V3| {
        let d = sub(x, center);
        js_atan2(dot(d, v), dot(d, u))
    };
    let tau = PI * 2.0;
    let mut th_b = ((ang(b) % tau) + tau) % tau;
    let th_p = ((ang(p) % tau) + tau) % tau;
    if th_b < 1e-9 {
        th_b = tau;
    }
    let sweep = if th_p > th_b { th_b - tau } else { th_b };
    Arc { r, center, u, v, sweep, a, b }
}

/// arcChordCount(R, sweep)
fn arc_chord_count(r: f64, sweep: f64) -> usize {
    if !(r > 0.0) || !(sweep.abs() > 1e-6) {
        return 1;
    }
    let step = 2.0 * js_acos(mx(-1.0, 1.0 - 0.05 / r));
    mx(2.0, mn(96.0, (sweep.abs() / mx(step, 1e-6)).ceil())) as usize
}

/// arcBendPoints(A, B, P): точки дуги через ручку
pub fn arc_bend_points(a: V3, b: V3, p: V3) -> Vec<V3> {
    let f = arc_sampler(a, b, p);
    if f.r == 0.0 {
        return vec![a, p, b];
    }
    let half = mn(1.0, dist(a, b) / (2.0 * f.r));
    let mut sweep = 2.0 * js_asin(half);
    let m = [a[0] + (b[0] - a[0]) * 0.5, a[1] + (b[1] - a[1]) * 0.5, a[2] + (b[2] - a[2]) * 0.5];
    if dist(p, m) > f.r {
        sweep = 2.0 * PI - sweep;
    }
    let n = arc_chord_count(f.r, sweep);
    (0..=n).map(|i| f.at(i as f64 / n as f64)).collect()
}
