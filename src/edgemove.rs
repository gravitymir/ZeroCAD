//! Сдвиг ребра или линии (move_edge) для документа без вкладки (doc.rs), бит
//! в бит с app.js: нормаль грани под ребром (`edgeFaceNormal`), сгиб граней по
//! обе стороны (`edgeFoldInfo`), скольжение концов по соседним граням
//! (`edgeSlideInfo`), клин V-канавки (`edgeMoveCutPrism`) и точка внутри тела
//! по чётности лучом (`pointInsideMesh`).

use crate::sketch::Guide;
use crate::solids::{cross, dot, length, normalize, sub, V3};
use std::collections::HashMap;
use zc_core::key_of;

type K = (i64, i64, i64);
type Tri = [V3; 3];

fn at(pos: &[f32], o: usize) -> V3 {
    [pos[o] as f64, pos[o + 1] as f64, pos[o + 2] as f64]
}
fn adds(a: V3, v: V3, s: f64) -> V3 {
    [a[0] + v[0] * s, a[1] + v[1] * s, a[2] + v[2] * s]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dist(a: V3, b: V3) -> f64 {
    length(sub(a, b))
}
fn jmin3(a: f32, b: f32, c: f32) -> f64 {
    (a as f64).min(b as f64).min(c as f64)
}
fn jmax3(a: f32, b: f32, c: f32) -> f64 {
    (a as f64).max(b as f64).max(c as f64)
}
fn tri_normal_at(pos: &[f32], t: usize) -> V3 {
    let (a, b, c) = (at(pos, t * 9), at(pos, t * 9 + 3), at(pos, t * 9 + 6));
    normalize(cross(sub(b, a), sub(c, a)))
}
/// треугольник касается точки E (в пределах 0.012 мм) — с отсевом по коробке
fn touches(pos: &[f32], o: usize, e: V3) -> bool {
    if jmin3(pos[o], pos[o + 3], pos[o + 6]) > e[0] + 0.012 || jmax3(pos[o], pos[o + 3], pos[o + 6]) < e[0] - 0.012
        || jmin3(pos[o + 1], pos[o + 4], pos[o + 7]) > e[1] + 0.012 || jmax3(pos[o + 1], pos[o + 4], pos[o + 7]) < e[1] - 0.012
        || jmin3(pos[o + 2], pos[o + 5], pos[o + 8]) > e[2] + 0.012 || jmax3(pos[o + 2], pos[o + 5], pos[o + 8]) < e[2] - 0.012
    {
        return false;
    }
    let cp = crate::solids::closest_point_pub(at(pos, o), at(pos, o + 3), at(pos, o + 6), e);
    dist(cp, e) <= 0.012
}
fn tri_w(pos: &[f32], o: usize) -> V3 {
    let f = |k: usize| pos[o + k] as f64;
    cross([f(3) - f(0), f(4) - f(1), f(5) - f(2)], [f(6) - f(0), f(7) - f(1), f(8) - f(2)])
}

/// edgeFaceNormal(A, B): средняя нормаль граней, в плоскости которых лежит ребро
pub fn face_normal(pos: &[f32], guides: &[Guide], a: V3, b: V3) -> Option<V3> {
    let dir0 = sub(b, a);
    if length(dir0) < 1e-6 {
        return None;
    }
    let dir = normalize(dir0);
    let mut cand: Vec<(usize, f64, V3)> = Vec::new();
    for t in 0..pos.len() / 9 {
        let o = t * 9;
        if !touches(pos, o, a) {
            continue;
        }
        let w = tri_w(pos, o);
        let ar = length(w);
        if ar < 1e-4 {
            continue;
        }
        if dot(w, dir).abs() / ar > 0.05 {
            continue;
        }
        cand.push((t, ar, scale(w, 1.0 / ar)));
    }
    cand.sort_by(|x, y| y.1.partial_cmp(&x.1).unwrap_or(std::cmp::Ordering::Equal));
    let mut sum = [0.0f64; 3];
    let mut used: Vec<std::collections::HashSet<usize>> = Vec::new();
    for (t, _, n) in cand {
        if used.iter().any(|s| s.contains(&t)) {
            continue;
        }
        let p = crate::face::face_patch_at(pos, guides, t);
        used.push(p.tris.iter().copied().collect());
        let mut pn = p.normal;
        if dot(pn, n) < 0.0 {
            pn = scale(pn, -1.0);
        }
        sum = add(sum, pn);
        if used.len() == 2 {
            break;
        }
    }
    if dot(sum, sum) > 1e-9 { Some(normalize(sum)) } else { None }
}

pub struct Fold {
    /// (смещение в сетке, исходная точка, вес)
    pub offs: Vec<(usize, V3, f64)>,
    pub lp: f64,
    pub ln: f64,
    pub side: V3,
}

/// edgeFoldInfo: вершины граней по обе стороны линии и их веса сгиба
pub fn fold_info(pos: &[f32], guides: &[Guide], n: V3, a: V3, b: V3, moving: &std::collections::HashSet<usize>) -> (Option<Fold>, HashMap<K, f64>) {
    if dist(a, b) < 1e-6 {
        return (None, HashMap::new());
    }
    let u = normalize(sub(b, a));
    let side = normalize(cross(u, n));
    let d0 = dot(n, a);
    let lab = dist(a, b);
    let on_line = |p: V3| {
        let w = sub(p, a);
        let t = dot(w, u);
        t > -0.012 && t < lab + 0.012 && length(adds(w, u, -t)) < 0.012
    };
    let mut patches: Vec<(std::collections::HashSet<usize>, Vec<usize>)> = Vec::new();
    for t in 0..pos.len() / 9 {
        let o = t * 9;
        let (mut touch, mut in_plane) = (false, true);
        for j in 0..3 {
            let p = at(pos, o + j * 3);
            if (dot(n, p) - d0).abs() > 0.05 {
                in_plane = false;
                break;
            }
            if on_line(p) {
                touch = true;
            }
        }
        if !in_plane || !touch || patches.iter().any(|p| p.0.contains(&t)) {
            continue;
        }
        if dot(tri_normal_at(pos, t), n).abs() < 0.99 {
            continue;
        }
        let p = crate::face::face_patch_at(pos, guides, t);
        patches.push((p.tris.iter().copied().collect(), p.tris));
    }
    if patches.is_empty() {
        return (None, HashMap::new());
    }
    let mut by_key: HashMap<K, Vec<usize>> = HashMap::new();
    for i in (0..pos.len() / 3 * 3).step_by(3) {
        by_key.entry(key_of(pos[i] as f64, pos[i + 1] as f64, pos[i + 2] as f64)).or_default().push(i);
    }
    let mut vorder: Vec<K> = Vec::new();
    let mut verts: HashMap<K, (V3, f64)> = HashMap::new();
    for (_, tris) in &patches {
        for &t in tris {
            for j in 0..3 {
                let o = t * 9 + j * 3;
                let k = key_of(pos[o] as f64, pos[o + 1] as f64, pos[o + 2] as f64);
                if verts.contains_key(&k) {
                    continue;
                }
                let p = at(pos, o);
                verts.insert(k, (p, dot(sub(p, a), side)));
                vorder.push(k);
            }
        }
    }
    let (mut lp, mut ln) = (0.0f64, 0.0f64);
    for k in &vorder {
        let s = verts[k].1;
        if s > lp {
            lp = s;
        }
        if -s > ln {
            ln = -s;
        }
    }
    let mut offs = Vec::new();
    let mut fw: HashMap<K, f64> = HashMap::new();
    for k in &vorder {
        let (p, s) = verts[k];
        let l = if s >= 0.0 { lp } else { ln };
        if l < 1e-6 {
            continue;
        }
        let w = 1.0 - s.abs() / l;
        if w <= 1e-6 {
            continue;
        }
        fw.insert(*k, w);
        for &o in by_key.get(k).map(|v| v.as_slice()).unwrap_or(&[]) {
            if moving.contains(&o) {
                continue;
            }
            offs.push((o, p, w));
        }
    }
    let fold = if lp > 1e-6 || ln > 1e-6 { Some(Fold { offs, lp, ln, side }) } else { None };
    (fold, fw)
}

pub struct Slide {
    pub a: V3,
    pub u: V3,
    pub l: f64,
    pub n: V3,
    pub ka: f64,
    pub kb: f64,
    pub na: Option<V3>,
    pub nb: Option<V3>,
    pub pa: Option<V3>,
    pub pb: Option<V3>,
}

/// edgeSlideInfo: концы линии скользят, оставаясь в плоскостях соседних граней
pub fn slide_info(pos: &[f32], n: V3, a: V3, b: V3, straight: bool) -> Option<Slide> {
    let l = dist(a, b);
    if l < 1e-6 {
        return None;
    }
    let u = normalize(sub(b, a));
    if straight {
        return Some(Slide { a, u, l, n, ka: 0.0, kb: 0.0, na: None, nb: None, pa: None, pb: None });
    }
    let k_at = |e: V3| -> (f64, Option<V3>, Option<V3>) {
        struct G {
            n: V3,
            sum: V3,
            ar: f64,
            c: V3,
        }
        let mut groups: Vec<G> = Vec::new();
        for t in 0..pos.len() / 9 {
            let o = t * 9;
            if !touches(pos, o, e) {
                continue;
            }
            let w = tri_w(pos, o);
            let ar = length(w);
            if ar < 1e-4 {
                continue;
            }
            let nn = scale(w, 1.0 / ar);
            if dot(nn, n).abs() > 0.99 || dot(nn, u).abs() < 0.05 {
                continue;
            }
            let f = |k: usize| pos[o + k] as f64;
            let c = scale([f(0) + f(3) + f(6), f(1) + f(4) + f(7), f(2) + f(5) + f(8)], ar / 3.0);
            match groups.iter_mut().find(|q| dot(q.n, nn) > 0.999) {
                Some(g) => {
                    g.sum = add(g.sum, w);
                    g.ar += ar;
                    g.c = add(g.c, c);
                }
                None => groups.push(G { n: nn, sum: w, ar, c }),
            }
        }
        groups.sort_by(|p, q| q.ar.partial_cmp(&p.ar).unwrap_or(std::cmp::Ordering::Equal));
        let Some(g0) = groups.first() else { return (0.0, None, None) };
        let best = normalize(g0.sum);
        let on_face = scale(g0.c, 1.0 / g0.ar);
        let k = -dot(n, best) / dot(u, best);
        if k.abs() <= 5.0 { (k, Some(best), Some(on_face)) } else { (0.0, None, None) }
    };
    let (ka, na, pa) = k_at(a);
    let (kb, nb, pb) = k_at(b);
    Some(Slide { a, u, l, n, ka, kb, na, nb, pa, pb })
}

/// pointInsideMesh: чётность всех пересечений луча (без склейки совпавших)
pub fn point_inside(p: V3, pos: &[f32]) -> bool {
    let dir = normalize([0.5773, 0.5774, 0.5775]);
    let mut n = 0;
    for o in (0..pos.len() / 9 * 9).step_by(9) {
        if crate::face::ray_tri(p, dir, at(pos, o), at(pos, o + 3), at(pos, o + 6)).is_some() {
            n += 1;
        }
    }
    n % 2 == 1
}

/// edgeMoveCutPrism(s, extra): клин V-канавки (s < 0 — глубина в тело)
pub fn cut_prism(fold: Option<&Fold>, sl: Option<&Slide>, snap_pos: &[f32], s: f64, extra: f64) -> Option<Vec<Tri>> {
    let (fold, sl) = (fold?, sl?);
    if s > -0.01 {
        return None;
    }
    let (a0, u, l, n, side) = (sl.a, sl.u, sl.l, sl.n, fold.side);
    let m = 1f64.max(-s * 0.5);
    let e = 1f64.max(-s * 0.5);
    let ext = |a: f64| {
        let len = zc_core::js_hypot2(a, -s);
        [a + a / len * e, -s / len * e]
    };
    let ([pa, pb], [na, nb]) = (ext(fold.lp), ext(-fold.ln));
    let top = pb.max(nb) + m;
    let sec = [[pa, pb], [pa, top], [na, top], [na, nb], [0.0, s]];
    // which: 1 — сосед у A (nA, pA), 2 — у B
    let cap_t = |which: u8, t_end: f64, a: f64, b: f64| -> f64 {
        let (nn, pp) = if which == 1 { (sl.na, sl.pa) } else { (sl.nb, sl.pb) };
        let Some(nn) = nn else { return t_end };
        let un = dot(u, nn);
        if un.abs() < 1e-6 {
            return t_end;
        }
        let off = match pp {
            Some(p) => dot(nn, sub(p, adds(a0, u, t_end))),
            None => 0.0,
        };
        t_end + (off - a * dot(side, nn) - b * dot(n, nn)) / un
    };
    let margin = |which: u8, t_end: f64, sign: f64| -> f64 {
        let nn = if which == 1 { sl.na } else { sl.nb };
        if nn.is_none() {
            return 0.0;
        }
        let probes = [[0.0, s * 0.5], [0.0, s * 0.9], [fold.lp * 0.5, s * 0.25], [-fold.ln * 0.5, s * 0.25], [fold.lp * 0.2, s * 0.6], [-fold.ln * 0.2, s * 0.6]];
        for [a, b] in probes {
            let t = cap_t(which, t_end, a, b) + sign * 0.3;
            let q = adds(adds(adds(a0, side, a), n, b), u, t);
            if point_inside(q, snap_pos) {
                return 0.0;
            }
        }
        2f64.max(fold.lp).max(fold.ln).max(-s) * 1.5
    };
    let ma = margin(1, 0.0, -1.0) + extra;
    let mb = margin(2, l, 1.0) + extra;
    let pt = |a: f64, b: f64, t: f64| adds(adds(adds(a0, side, a), n, b), u, t);
    let ss: Vec<V3> = sec.iter().map(|&[a, b]| pt(a, b, cap_t(1, 0.0, a, b) - ma)).collect();
    let ee: Vec<V3> = sec.iter().map(|&[a, b]| pt(a, b, cap_t(2, l, a, b) + mb)).collect();
    let mut tris: Vec<Tri> = Vec::new();
    for i in 1..sec.len() - 1 {
        tris.push([ss[0], ss[i + 1], ss[i]]);
        tris.push([ee[0], ee[i], ee[i + 1]]);
    }
    for i in 0..sec.len() {
        let j = (i + 1) % sec.len();
        tris.push([ss[i], ss[j], ee[j]]);
        tris.push([ss[i], ee[j], ee[i]]);
    }
    let mut vol = 0.0;
    for [p, q, r] in &tris {
        vol += dot(*p, cross(*q, *r)) / 6.0;
    }
    if vol < 0.0 {
        for t in tris.iter_mut() {
            t.swap(1, 2);
        }
    }
    Some(tris)
}
