//! `splitMeshByChord` из geom.js — врезка отрезка (хорды) в сетку, как режет
//! линия в SketchUp. Повторяет JS бит в бит: та же арифметика THREE.Vector3
//! (length — sqrt суммы квадратов, multiplyScalar(1/L), lerpVectors), те же
//! пороги, тот же порядок. Вход — f32 сетки, концы хорды — f64 (THREE),
//! промежуточные точки — f64, в конце всё в f32, как Float32Array в JS.

use crate::{key_of, FxMap};
use std::collections::HashSet;
use std::hash::BuildHasherDefault;

type V3 = [f64; 3];
type K = (i64, i64, i64);
type P2 = [f64; 2];

#[inline]
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline]
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn len(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
#[inline]
fn dist(a: V3, b: V3) -> f64 {
    len(sub(a, b))
}
#[inline]
fn lerp(a: V3, b: V3, t: f64) -> V3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}
#[inline]
fn kv(v: V3) -> K {
    key_of(v[0], v[1], v[2])
}
/// ключ ребра без направления (в JS — строки по возрастанию; здесь важно
/// только равенство)
#[inline]
fn ekey(a: V3, b: V3) -> (K, K) {
    let (k1, k2) = (kv(a), kv(b));
    if k1 < k2 { (k1, k2) } else { (k2, k1) }
}
#[inline]
fn orr(p: P2, q: P2, r: P2) -> f64 {
    (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])
}
/// Math.min из JS для двух чисел (NaN заразен, в отличие от f64::min)
#[inline]
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b }
}
/// Math.hypot(a, b) из V8 — как js_hypot3
pub fn js_hypot2(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let max = a.max(b);
    if max == f64::INFINITY {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let (mut sum, mut comp) = (0.0f64, 0.0f64);
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - comp;
        let prelim = sum + summand;
        comp = (prelim - sum) - summand;
        sum = prelim;
    }
    sum.sqrt() * max
}
/// segCross2: строгое пересечение 2D-отрезков ab и cd
fn seg_cross2(a: P2, b: P2, c: P2, d: P2) -> bool {
    let (o1, o2, o3, o4) = (orr(a, b, c), orr(a, b, d), orr(c, d, a), orr(c, d, b));
    ((o1 > 0.0) != (o2 > 0.0)) && ((o3 > 0.0) != (o4 > 0.0))
}
/// ось, которую выбрасываем при проекции на плоскость грани
#[inline]
fn drop_axis(n: V3) -> usize {
    let (x, y, z) = (n[0].abs(), n[1].abs(), n[2].abs());
    if x >= y && x >= z { 0 } else if y >= z { 1 } else { 2 }
}
#[inline]
fn to2(p: V3, ax: usize) -> P2 {
    match ax {
        0 => [p[1], p[2]],
        1 => [p[0], p[2]],
        _ => [p[0], p[1]],
    }
}

/// Режим, как третий аргумент splitMeshByChord: 0 — одиночная линия (false),
/// 1 — вся линия (true), 2 — 'outline', 3 — 'segment'.
/// `None` — резать нечего (сетка та же).
pub fn split_mesh_by_chord(pos: &[f32], a: V3, b: V3, mode: u32) -> Option<Vec<f32>> {
    let exact = mode == 3;
    let outline = mode == 2;
    let whole = mode == 1 || mode == 2;
    let mut dir = sub(b, a);
    let chord_len = len(dir);
    if chord_len < 1e-6 {
        return None;
    }
    let s_ = 1.0 / chord_len;
    dir = [dir[0] * s_, dir[1] * s_, dir[2] * s_];
    let t_of = |p: V3| dir[0] * (p[0] - a[0]) + dir[1] * (p[1] - a[1]) + dir[2] * (p[2] - a[2]);
    let nt = pos.len() / 9;
    let mut split: FxMap<usize, Vec<[V3; 3]>> = FxMap::default();
    let mut cuts: FxMap<(K, K), V3> = FxMap::default();
    let snap = if exact { 1e-4 } else if outline { 0.005 } else { 0.02 };
    let near = if exact { 1e-4 } else if outline { 0.005 } else { 0.04 };
    let ct = if exact { 1e-4 } else { 0.05 };
    let vert = |o: usize| -> V3 { [pos[o] as f64, pos[o + 1] as f64, pos[o + 2] as f64] };

    // фаза 1: режем копланарные треугольники вдоль хорды
    for ti in 0..nt {
        let o = ti * 9;
        let v = [vert(o), vert(o + 3), vert(o + 6)];
        let mut n = cross(sub(v[1], v[0]), sub(v[2], v[0]));
        let a2 = len(n);
        if a2 < 1e-9 {
            continue;
        }
        let inv = 1.0 / a2;
        n = [n[0] * inv, n[1] * inv, n[2] * inv];
        if dot(n, sub(a, v[0])).abs() > 0.05 || dot(n, sub(b, v[0])).abs() > 0.05 {
            continue;
        }
        let nl = cross(n, dir);
        let d = [dot(nl, sub(v[0], a)), dot(nl, sub(v[1], a)), dot(nl, sub(v[2], a))];
        const EPS: f64 = 1e-3;
        let s: [i32; 3] = d.map(|x| if x > EPS { 1 } else if x < -EPS { -1 } else { 0 });
        if !(s.contains(&1) && s.contains(&-1)) {
            continue;
        }
        let ax = drop_axis(n);
        if whole {
            let t2 = [to2(v[0], ax), to2(v[1], ax), to2(v[2], ax)];
            let (a2p, b2p) = (to2(a, ax), to2(b, ax));
            let in_tri = |p: P2| {
                let (s1, s2, s3) = (orr(t2[0], t2[1], p), orr(t2[1], t2[2], p), orr(t2[2], t2[0], p));
                (s1 >= 0.0 && s2 >= 0.0 && s3 >= 0.0) || (s1 <= 0.0 && s2 <= 0.0 && s3 <= 0.0)
            };
            let mut ok = in_tri(a2p) || in_tri(b2p);
            if !ok {
                for e2 in 0..3 {
                    if seg_cross2(a2p, b2p, t2[e2], t2[(e2 + 1) % 3]) {
                        ok = true;
                        break;
                    }
                }
            }
            if !ok {
                continue;
            }
        }
        let snap_e = |p: V3, i: usize, j: usize| -> V3 {
            if dist(p, v[i]) < snap { v[i] } else if dist(p, v[j]) < snap { v[j] } else { p }
        };
        let is_vert = |p: V3| -> i32 {
            for i in 0..3 {
                if dist(p, v[i]) < 1e-6 {
                    return i as i32;
                }
            }
            -1
        };
        let in_chord = |t1: f64, t2: f64| {
            let tm = (t1 + t2) / 2.0;
            tm > -ct && tm < chord_len + ct
        };
        if !whole {
            let t2 = [to2(v[0], ax), to2(v[1], ax), to2(v[2], ax)];
            let o3 = orr(t2[0], t2[1], t2[2]);
            let sgn_t = if o3 > 0.0 { 1.0 } else if o3 < 0.0 { -1.0 } else { 1.0 };
            let lim = if exact { 1e-4 } else { 0.1 };
            let inside = |p: P2| {
                for e2 in 0..3 {
                    let (pa, pb) = (t2[e2], t2[(e2 + 1) % 3]);
                    let mut l = js_hypot2(pb[0] - pa[0], pb[1] - pa[1]);
                    if l == 0.0 || l.is_nan() {
                        l = 1.0;
                    }
                    if orr(pa, pb, p) * sgn_t / l < lim {
                        return false;
                    }
                }
                true
            };
            let (a2p, b2p) = (to2(a, ax), to2(b, ax));
            if inside(a2p) && inside(b2p) {
                let mut fan = Vec::with_capacity(5);
                for e2 in 0..3 {
                    let (x, y) = (v[e2], v[(e2 + 1) % 3]);
                    let (x2, y2) = (t2[e2], t2[(e2 + 1) % 3]);
                    let in_xya = orr(x2, y2, b2p) * sgn_t >= 0.0
                        && orr(y2, a2p, b2p) * sgn_t >= 0.0
                        && orr(a2p, x2, b2p) * sgn_t >= 0.0;
                    if in_xya {
                        fan.push([x, y, b]);
                        fan.push([y, a, b]);
                        fan.push([a, x, b]);
                    } else {
                        fan.push([x, y, a]);
                    }
                }
                split.insert(ti, fan);
                continue;
            }
            let mut done = false;
            for e in [a, b] {
                if !inside(to2(e, ax)) {
                    continue;
                }
                // точка входа хорды в треугольник
                let mut cand: Vec<(V3, i32)> = Vec::with_capacity(3);
                for e2 in 0..3 {
                    let j2 = (e2 + 1) % 3;
                    if s[e2] == 0 {
                        cand.push((v[e2], -1));
                        continue;
                    }
                    if s[e2] * s[j2] < 0 {
                        cand.push((lerp(v[e2], v[j2], d[e2] / (d[e2] - d[j2])), e2 as i32));
                    }
                }
                let in_range: Vec<(V3, i32)> = cand
                    .into_iter()
                    .filter(|c| {
                        let t = t_of(c.0);
                        t > -ct && t < chord_len + ct
                    })
                    .collect();
                if in_range.len() != 1 {
                    break;
                }
                let (p0, e0) = in_range[0];
                let p = if e0 >= 0 { snap_e(p0, e0 as usize, (e0 as usize + 1) % 3) } else { p0 };
                if dist(p, e) < lim {
                    break; // хорда едва зацепила треугольник
                }
                let edge = if is_vert(p) >= 0 { -1 } else { e0 };
                let mut fan = Vec::with_capacity(4);
                for e2 in 0..3 {
                    let (x, y) = (v[e2], v[(e2 + 1) % 3]);
                    if edge == e2 as i32 {
                        fan.push([x, p, e]);
                        fan.push([p, y, e]);
                    } else {
                        fan.push([x, y, e]);
                    }
                }
                split.insert(ti, fan);
                if edge >= 0 {
                    let ed = edge as usize;
                    cuts.insert(ekey(v[ed], v[(ed + 1) % 3]), p);
                }
                done = true;
                break;
            }
            if done {
                continue;
            }
        }
        if let Some(z) = s.iter().position(|&x| x == 0) {
            // вершина на линии, две другие по разные стороны
            let (a0, b0, c0) = (z, (z + 1) % 3, (z + 2) % 3);
            if js_min(d[b0].abs(), d[c0].abs()) < near {
                continue;
            }
            let p = snap_e(lerp(v[b0], v[c0], d[b0] / (d[b0] - d[c0])), b0, c0);
            if is_vert(p) >= 0 {
                continue;
            }
            if !whole && !in_chord(t_of(v[a0]), t_of(p)) {
                continue;
            }
            split.insert(ti, vec![[v[a0], v[b0], p], [v[a0], p, v[c0]]]);
            cuts.insert(ekey(v[b0], v[c0]), p);
        } else {
            let mut a0 = 0;
            if s[1] != s[0] && s[1] != s[2] {
                a0 = 1;
            } else if s[2] != s[0] && s[2] != s[1] {
                a0 = 2;
            }
            let (b0, c0) = ((a0 + 1) % 3, (a0 + 2) % 3);
            if d[a0].abs() < near {
                continue;
            }
            let pab = snap_e(lerp(v[a0], v[b0], d[a0] / (d[a0] - d[b0])), a0, b0);
            let pca = snap_e(lerp(v[c0], v[a0], d[c0] / (d[c0] - d[a0])), c0, a0);
            if !whole && !in_chord(t_of(pab), t_of(pca)) {
                continue;
            }
            let (va, vb) = (is_vert(pab), is_vert(pca));
            if va >= 0 && vb >= 0 {
                continue;
            }
            if va >= 0 {
                let va = va as usize;
                if va == a0 {
                    continue;
                }
                split.insert(ti, vec![[v[va], v[c0], pca], [v[va], pca, v[a0]]]);
                cuts.insert(ekey(v[c0], v[a0]), pca);
            } else if vb >= 0 {
                let vb = vb as usize;
                if vb == a0 {
                    continue;
                }
                split.insert(ti, vec![[v[a0], pab, v[vb]], [pab, v[b0], v[vb]]]);
                cuts.insert(ekey(v[a0], v[b0]), pab);
            } else {
                split.insert(ti, vec![[v[a0], pab, pca], [pab, v[b0], v[c0]], [pab, v[c0], pca]]);
                cuts.insert(ekey(v[a0], v[b0]), pab);
                cuts.insert(ekey(v[c0], v[a0]), pca);
            }
        }
    }
    if split.is_empty() {
        return None;
    }

    // фаза 2: сборка; у нерезаных соседей делим рёбра с точками реза
    let mut out: Vec<f64> = Vec::with_capacity(pos.len() + split.len() * 27);
    let push_tri = |out: &mut Vec<f64>, t: &[V3; 3]| {
        if len(cross(sub(t[1], t[0]), sub(t[2], t[0]))) < 1e-6 {
            return;
        }
        for p in t {
            out.extend_from_slice(p);
        }
    };
    for ti in 0..nt {
        let o = ti * 9;
        if let Some(st) = split.get(&ti) {
            for t in st {
                push_tri(&mut out, t);
            }
            continue;
        }
        let v = [vert(o), vert(o + 3), vert(o + 6)];
        // быстрый путь: ни одно ребро не резано (так почти всегда)
        if !cuts.contains_key(&ekey(v[0], v[1]))
            && !cuts.contains_key(&ekey(v[1], v[2]))
            && !cuts.contains_key(&ekey(v[2], v[0]))
        {
            for j in 0..9 {
                out.push(pos[o + j] as f64);
            }
            continue;
        }
        let mut subs: Vec<[V3; 3]> = vec![v];
        let mut again = true;
        while again {
            again = false;
            let mut si = 0;
            while si < subs.len() && !again {
                let [ta, tb, tc] = subs[si];
                let edges = [[ta, tb, tc], [tb, tc, ta], [tc, ta, tb]];
                for [x, y, z] in edges {
                    let Some(&p) = cuts.get(&ekey(x, y)) else { continue };
                    if dist(p, x) < 1e-6 || dist(p, y) < 1e-6 {
                        continue;
                    }
                    subs.splice(si..si + 1, [[x, p, z], [p, y, z]]);
                    again = true;
                    break;
                }
                si += 1;
            }
        }
        if subs.len() == 1 {
            for j in 0..9 {
                out.push(pos[o + j] as f64);
            }
        } else {
            for t in &subs {
                push_tri(&mut out, t);
            }
        }
    }

    // страховка: дубликаты с одинаковым обходом выкидываем
    let mut seen: HashSet<[K; 3], BuildHasherDefault<crate::Fx>> = HashSet::default();
    let mut ded: Vec<f32> = Vec::with_capacity(out.len());
    for t in out.chunks_exact(9) {
        let k = [key_of(t[0], t[1], t[2]), key_of(t[3], t[4], t[5]), key_of(t[6], t[7], t[8])];
        let m = rot_start(&k);
        if !seen.insert([k[m], k[(m + 1) % 3], k[(m + 2) % 3]]) {
            continue;
        }
        ded.extend(t.iter().map(|&x| x as f32));
    }
    Some(ded)
}

/// Циклическая нормализация из JS: начало — с наименьшего ключа по
/// СТРОКОВОМУ сравнению ("x,y,z"), первое из равных. Для трёх разных ключей
/// годится любой порядок (классы совпадают), а при двух равных результат
/// зависит от того, какой ключ меньше как строка — там сравниваем строки
fn rot_start(k: &[K; 3]) -> usize {
    if k[0] != k[1] && k[1] != k[2] && k[0] != k[2] {
        let mut m = 0;
        if k[1] < k[m] {
            m = 1;
        }
        if k[2] < k[m] {
            m = 2;
        }
        return m;
    }
    let lt = |x: &K, y: &K| x != y && kstr(x) < kstr(y);
    let mut m = 0;
    if lt(&k[1], &k[m]) {
        m = 1;
    }
    if lt(&k[2], &k[m]) {
        m = 2;
    }
    m
}
pub(crate) fn kstr(k: &K) -> Vec<u8> {
    // как String(n) в JS для целых; без format! — он тянет в wasm лишние 30 КБ
    let mut out = Vec::with_capacity(36);
    for (i, n) in [k.0, k.1, k.2].into_iter().enumerate() {
        if i > 0 {
            out.push(b',');
        }
        if n < 0 {
            out.push(b'-');
        }
        let mut u = n.unsigned_abs();
        let start = out.len();
        loop {
            out.push(b'0' + (u % 10) as u8);
            u /= 10;
            if u == 0 {
                break;
            }
        }
        out[start..].reverse();
    }
    out
}

/// Несколько врезок подряд (каждая — по результату предыдущей), как цикл
/// `for(const [A,B] of segs) splitMeshByChord(A, B, mode)`. segs — по 7
/// чисел: A, B, режим.
pub fn split_chords(pos: &[f32], segs: &[f64]) -> Option<Vec<f32>> {
    let mut cur: Option<Vec<f32>> = None;
    for s in segs.chunks_exact(7) {
        let src = cur.as_deref().unwrap_or(pos);
        if let Some(o) = split_mesh_by_chord(src, [s[0], s[1], s[2]], [s[3], s[4], s[5]], s[6] as u32) {
            cur = Some(o);
        }
    }
    cur
}

#[cfg(test)]
mod tests {
    use super::*;

    /// квадрат 0..2 из двух треугольников, хорда x = 1 поперёк — режет оба
    #[test]
    fn cuts_square_across() {
        let pos: Vec<f32> = vec![
            0., 0., 0., 2., 0., 0., 2., 2., 0., //
            0., 0., 0., 2., 2., 0., 0., 2., 0.,
        ];
        let out = split_mesh_by_chord(&pos, [1., -1., 0.], [1., 3., 0.], 1).expect("режет");
        assert!(out.len() > pos.len());
        // все новые вершины — либо старые, либо на прямой x = 1
        for p in out.chunks_exact(3) {
            let x = p[0];
            assert!(x == 0. || x == 2. || (x - 1.).abs() < 1e-6, "{p:?}");
        }
    }

    #[test]
    fn chord_off_plane_is_ignored() {
        let pos: Vec<f32> = vec![0., 0., 0., 2., 0., 0., 0., 2., 0.];
        assert!(split_mesh_by_chord(&pos, [0.5, -1., 5.], [0.5, 3., 5.], 0).is_none());
    }

    #[test]
    fn rot_start_ties_use_string_order() {
        // "10,0,0" < "9,0,0" как строки, хотя 10 > 9
        let a = (10, 0, 0);
        let b = (9, 0, 0);
        assert_eq!(rot_start(&[b, a, a]), 1);
        assert_eq!(rot_start(&[a, b, a]), 0);
        assert_eq!(kstr(&(-12, 0, 305)), b"-12,0,305".to_vec());
    }
}
