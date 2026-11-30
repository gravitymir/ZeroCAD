//! Хвост ремонта из geom.js, бит в бит: `weldOpenVertices`, `dropFlapSlivers`,
//! `boundaryLoops` + `closeSliverHoles`, `openEdgeCount`, `healCracks`,
//! `removeInvertedShells` и весь `healAll` одним вызовом.

use crate::chord::kstr;
use crate::{cleanup_mesh, heal_coplanar_overlaps, heal_tj_loop, js_hypot3, key_of, weld_vertices, FxMap};

type V3 = [f64; 3];
type K = (i64, i64, i64);

#[inline]
fn at(pos: &[f32], o: usize) -> V3 {
    [pos[o] as f64, pos[o + 1] as f64, pos[o + 2] as f64]
}
#[inline]
fn key_at(pos: &[f32], o: usize) -> K {
    key_of(pos[o] as f64, pos[o + 1] as f64, pos[o + 2] as f64)
}
#[inline]
fn ek(a: K, b: K) -> (K, K) {
    if a <= b { (a, b) } else { (b, a) }
}
#[inline]
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline]
fn len(a: V3) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
#[inline]
fn fl(x: f64) -> i64 {
    x.floor() as i64
}

// площадь 0 по Math.hypot — не грань (как в openEdgeCount и extractEdges)
#[inline]
fn degenerate(pos: &[f32], o: usize) -> bool {
    let p = |i: usize| pos[o + i] as f64;
    let (ux, uy, uz) = (p(3) - p(0), p(4) - p(1), p(5) - p(2));
    let (vx, vy, vz) = (p(6) - p(0), p(7) - p(1), p(8) - p(2));
    js_hypot3(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx) < 1e-6
}

/// `openEdgeCount()`.
pub fn open_edge_count(pos: &[f32]) -> usize {
    let mut cnt: FxMap<(K, K), u32> = FxMap::default();
    for o in (0..pos.len() / 9 * 9).step_by(9) {
        if degenerate(pos, o) {
            continue;
        }
        for e in 0..3 {
            let (k1, k2) = (key_at(pos, o + e * 3), key_at(pos, o + ((e + 1) % 3) * 3));
            if k1 == k2 {
                continue;
            }
            *cnt.entry(ek(k1, k2)).or_insert(0) += 1;
        }
    }
    cnt.values().filter(|&&c| c == 1).count()
}

/// `nonManifoldEdgeCount()`: рёбра на трёх и больше треугольниках
/// (вырожденные треугольники здесь считаются, в отличие от открытых рёбер).
pub fn non_manifold_edge_count(pos: &[f32]) -> usize {
    let mut cnt: FxMap<(K, K), u32> = FxMap::default();
    for o in (0..pos.len() / 9 * 9).step_by(9) {
        for e in 0..3 {
            let (k1, k2) = (key_at(pos, o + e * 3), key_at(pos, o + ((e + 1) % 3) * 3));
            if k1 == k2 {
                continue;
            }
            *cnt.entry(ek(k1, k2)).or_insert(0) += 1;
        }
    }
    cnt.values().filter(|&&c| c > 2).count()
}

/// `weldOpenVertices(eps)`: (сетка или `None`, число сведённых вершин).
pub fn weld_open_vertices(pos: &[f32], eps: f64) -> (Option<Vec<f32>>, usize) {
    // рёбра в порядке первой встречи: (меньший ключ-строка, больший, счёт)
    let mut eidx: FxMap<(K, K), usize> = FxMap::default();
    let mut edges: Vec<(K, K, u32)> = Vec::new();
    let mut ends: FxMap<K, V3> = FxMap::default();
    for o in (0..pos.len() / 9 * 9).step_by(9) {
        if degenerate(pos, o) {
            continue;
        }
        for e in 0..3 {
            let (o1, o2) = (o + e * 3, o + ((e + 1) % 3) * 3);
            let (k1, k2) = (key_at(pos, o1), key_at(pos, o2));
            if k1 == k2 {
                continue;
            }
            let i = *eidx.entry(ek(k1, k2)).or_insert_with(|| {
                let (a, b) = if kstr(&k1) < kstr(&k2) { (k1, k2) } else { (k2, k1) };
                edges.push((a, b, 0));
                edges.len() - 1
            });
            edges[i].2 += 1;
            ends.insert(k1, at(pos, o1));
            ends.insert(k2, at(pos, o2));
        }
    }
    let mut oidx: FxMap<K, ()> = FxMap::default();
    let mut open: Vec<(K, V3)> = Vec::new();
    for &(a, b, c) in &edges {
        if c != 1 {
            continue;
        }
        for k in [a, b] {
            if oidx.insert(k, ()).is_none() {
                open.push((k, ends[&k]));
            }
        }
    }
    if open.len() < 2 {
        return (None, 0);
    }
    let mut grid: FxMap<K, Vec<V3>> = FxMap::default();
    let mut target: FxMap<K, V3> = FxMap::default();
    for &(k, p) in &open {
        let (ci, cj, ck) = (fl(p[0] / eps), fl(p[1] / eps), fl(p[2] / eps));
        let mut hit: Option<V3> = None;
        's: for a in -1..=1 {
            for b in -1..=1 {
                for c in -1..=1 {
                    if let Some(arr) = grid.get(&(ci + a, cj + b, ck + c)) {
                        for r in arr {
                            if (r[0] - p[0]).abs() <= eps && (r[1] - p[1]).abs() <= eps && (r[2] - p[2]).abs() <= eps {
                                hit = Some(*r);
                                break 's;
                            }
                        }
                    }
                }
            }
        }
        match hit {
            Some(h) => {
                target.insert(k, h);
            }
            None => grid.entry((ci, cj, ck)).or_default().push(p),
        }
    }
    if target.is_empty() {
        return (None, 0);
    }
    let mut out = pos.to_vec();
    for i in (0..out.len() / 3 * 3).step_by(3) {
        if let Some(t) = target.get(&key_at(&out, i)) {
            out[i] = t[0] as f32;
            out[i + 1] = t[1] as f32;
            out[i + 2] = t[2] as f32;
        }
    }
    (Some(out), target.len())
}

/// `dropFlapSlivers()`: лоскут-игла на ребре с тремя треугольниками.
pub fn drop_flap_slivers(pos: &[f32]) -> Option<Vec<f32>> {
    let n_t = pos.len() / 9;
    let mut cnt: FxMap<(K, K), u32> = FxMap::default();
    for t in 0..n_t {
        for e in 0..3 {
            *cnt.entry(ek(key_at(pos, t * 9 + e * 3), key_at(pos, t * 9 + ((e + 1) % 3) * 3))).or_insert(0) += 1;
        }
    }
    let mut keep = Vec::with_capacity(pos.len());
    let mut dropped = 0usize;
    for t in 0..n_t {
        let o = t * 9;
        let p = |j: usize| at(pos, o + j * 3);
        let (mut e0, mut lm) = (0usize, -1.0f64);
        for e in 0..3 {
            let l = len(sub(p(e), p((e + 1) % 3)));
            if l > lm {
                lm = l;
                e0 = e;
            }
        }
        let h = if lm > 1e-9 { len(cross(sub(p(1), p(0)), sub(p(2), p(0)))) / lm } else { 0.0 };
        let ka = key_at(pos, o + e0 * 3);
        let kb = key_at(pos, o + ((e0 + 1) % 3) * 3);
        let kc = key_at(pos, o + ((e0 + 2) % 3) * 3);
        let c = |a: K, b: K| cnt.get(&ek(a, b)).copied().unwrap_or(0);
        if h < 0.02 && c(ka, kb) >= 3 && c(kb, kc) == 1 && c(kc, ka) == 1 {
            dropped += 1;
            continue;
        }
        keep.extend_from_slice(&pos[o..o + 9]);
    }
    if dropped > 0 { Some(keep) } else { None }
}

/// `boundaryLoops()`: контуры дыр, развёрнутые задом наперёд.
pub fn boundary_loops(pos: &[f32]) -> Vec<Vec<V3>> {
    struct Seen {
        n: u32,
        a: K,
        b: K,
        pb: V3,
    }
    let mut sidx: FxMap<(K, K), usize> = FxMap::default();
    let mut seen: Vec<Seen> = Vec::new();
    for t in 0..pos.len() / 9 {
        for e in 0..3 {
            let (o1, o2) = (t * 9 + e * 3, t * 9 + ((e + 1) % 3) * 3);
            let (k1, k2) = (key_at(pos, o1), key_at(pos, o2));
            match sidx.get(&ek(k1, k2)) {
                Some(&i) => seen[i].n += 1,
                None => {
                    sidx.insert(ek(k1, k2), seen.len());
                    seen.push(Seen { n: 1, a: k1, b: k2, pb: at(pos, o2) });
                }
            }
        }
    }
    // nxt: ключ -> (откуда, куда); повтор ключа меняет значение, не место
    let mut nidx: FxMap<K, usize> = FxMap::default();
    let mut nxt: Vec<(K, V3, K)> = Vec::new();
    for r in &seen {
        if r.n != 1 {
            continue;
        }
        match nidx.get(&r.b) {
            Some(&i) => nxt[i] = (r.b, r.pb, r.a),
            None => {
                nidx.insert(r.b, nxt.len());
                nxt.push((r.b, r.pb, r.a));
            }
        }
    }
    let mut loops = Vec::new();
    let mut used: FxMap<K, ()> = FxMap::default();
    for &(k0, _, _) in &nxt {
        if used.contains_key(&k0) {
            continue;
        }
        let mut lp: Vec<V3> = Vec::new();
        let mut k = k0;
        loop {
            let Some(&i) = nidx.get(&k) else { break };
            if used.contains_key(&k) {
                break;
            }
            used.insert(k, ());
            lp.push(nxt[i].1);
            k = nxt[i].2;
            if k == k0 {
                if lp.len() >= 3 {
                    loops.push(lp);
                }
                break;
            }
        }
    }
    loops
}

fn perimeter(l: &[V3]) -> f64 {
    let mut per = 0.0;
    for i in 0..l.len() {
        per += len(sub(l[i], l[(i + 1) % l.len()]));
    }
    per
}

/// `closeSliverHoles()`: (сетка или `None`, число закрытых петель).
pub fn close_sliver_holes(pos: &[f32]) -> (Option<Vec<f32>>, usize) {
    let loops: Vec<Vec<V3>> = boundary_loops(pos)
        .into_iter()
        .filter(|l| {
            if l.len() > 8 {
                return false;
            }
            let mut ar = [0.0f64; 3];
            for i in 1..l.len() - 1 {
                let c = cross(sub(l[i], l[0]), sub(l[i + 1], l[0]));
                ar = [ar[0] + c[0], ar[1] + c[1], ar[2] + c[2]];
            }
            len(ar) / 2.0 < 0.05 && perimeter(l) < 2.0
        })
        .collect();
    if loops.is_empty() {
        return (None, 0);
    }
    let mut add: Vec<f32> = Vec::new();
    let mut merge: FxMap<K, V3> = FxMap::default();
    for l in &loops {
        if perimeter(l) < 0.05 {
            for p in l {
                merge.insert(key_of(p[0], p[1], p[2]), l[0]);
            }
            continue;
        }
        for i in 1..l.len() - 1 {
            for p in [l[0], l[i], l[i + 1]] {
                add.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32]);
            }
        }
    }
    let mut out = Vec::with_capacity(pos.len() + add.len());
    out.extend_from_slice(pos);
    if !merge.is_empty() {
        for i in (0..pos.len() / 3 * 3).step_by(3) {
            if let Some(t) = merge.get(&key_at(pos, i)) {
                out[i] = t[0] as f32;
                out[i + 1] = t[1] as f32;
                out[i + 2] = t[2] as f32;
            }
        }
    }
    out.extend_from_slice(&add);
    (Some(out), loops.len())
}

// шаг ремонта поверх текущей сетки: Some — заменить
#[inline]
fn step(cur: &mut Option<Vec<f32>>, base: &[f32], f: impl FnOnce(&[f32]) -> Option<Vec<f32>>) -> bool {
    let r = f(cur.as_deref().unwrap_or(base));
    match r {
        Some(v) => {
            *cur = Some(v);
            true
        }
        None => false,
    }
}

/// `healCracks()`.
pub fn heal_cracks(before: &[f32]) -> Option<Vec<f32>> {
    let mut cur: Option<Vec<f32>> = None;
    if open_edge_count(before) > 0 {
        let (w, n) = weld_open_vertices(before, 0.012);
        if n > 0 {
            cur = w;
            step(&mut cur, before, |p| heal_tj_loop(p, 250));
        }
    }
    if step(&mut cur, before, drop_flap_slivers) {
        step(&mut cur, before, cleanup_mesh);
    }
    for _ in 0..4 {
        let (o, n) = close_sliver_holes(cur.as_deref().unwrap_or(before));
        if n == 0 {
            break;
        }
        cur = o;
        step(&mut cur, before, cleanup_mesh);
    }
    cur
}

/// `removeInvertedShells()`: вывернутые замкнутые оболочки (объём < -0.1).
pub fn remove_inverted_shells(pos: &[f32]) -> Option<Vec<f32>> {
    let n_t = pos.len() / 9;
    if n_t < 4 {
        return None;
    }
    let mut parent: Vec<usize> = (0..n_t).collect();
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut emap: FxMap<(K, K), usize> = FxMap::default();
    for t in 0..n_t {
        for e in 0..3 {
            let k = ek(key_at(pos, t * 9 + e * 3), key_at(pos, t * 9 + ((e + 1) % 3) * 3));
            match emap.get(&k) {
                Some(&prev) => {
                    let a = find(&mut parent, prev);
                    let b = find(&mut parent, t);
                    if a != b {
                        parent[a] = b;
                    }
                }
                None => {
                    emap.insert(k, t);
                }
            }
        }
    }
    let mut vol = vec![0.0f64; n_t];
    let mut root = vec![0usize; n_t];
    for t in 0..n_t {
        let o = t * 9;
        let r = find(&mut parent, t);
        root[t] = r;
        let p = |i: usize| pos[o + i] as f64;
        let v = (p(0) * (p(4) * p(8) - p(5) * p(7)) - p(1) * (p(3) * p(8) - p(5) * p(6))
            + p(2) * (p(3) * p(7) - p(4) * p(6)))
            / 6.0;
        // (vol.get(r)||0) + v: NaN и -0 в JS сбрасываются в 0
        let prev = if vol[r].is_nan() { 0.0 } else { vol[r] };
        vol[r] = prev + v;
    }
    if !vol.iter().any(|&v| v < -0.1) {
        return None;
    }
    let mut keep = Vec::with_capacity(pos.len());
    for t in 0..n_t {
        if !(vol[root[t]] < -0.1) {
            keep.extend_from_slice(&pos[t * 9..t * 9 + 9]);
        }
    }
    Some(keep)
}

/// `healAll()` целиком.
pub fn heal_all(before: &[f32]) -> Option<Vec<f32>> {
    let mut cur: Option<Vec<f32>> = None;
    step(&mut cur, before, |p| weld_vertices(p, 0.0015));
    step(&mut cur, before, cleanup_mesh);
    step(&mut cur, before, heal_coplanar_overlaps);
    step(&mut cur, before, |p| heal_tj_loop(p, 250));
    step(&mut cur, before, heal_cracks);
    step(&mut cur, before, remove_inverted_shells);
    cur
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tetra() -> Vec<f32> {
        let p = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
        let f = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        f.iter().flat_map(|t| t.iter().flat_map(|&i| p[i])).map(|x: f64| x as f32).collect()
    }

    #[test]
    fn closed_tetra_is_clean() {
        let t = tetra();
        assert_eq!(open_edge_count(&t), 0);
        assert!(heal_all(&t).is_none());
        assert!(boundary_loops(&t).is_empty());
    }

    #[test]
    fn inverted_tetra_is_removed() {
        let mut t = tetra();
        for tri in t.chunks_exact_mut(9) {
            for j in 0..3 {
                tri.swap(3 + j, 6 + j);
            }
        }
        assert_eq!(remove_inverted_shells(&t).map(|v| v.len()), Some(0), "объём -1/6 < -0.1 — уходит");
        let small: Vec<f32> = t.iter().map(|x| x * 0.5).collect();
        assert_eq!(remove_inverted_shells(&small), None, "объём -1/48 — малый не трогаем");
    }

    #[test]
    fn missing_face_gives_one_loop() {
        let t = tetra();
        let l = boundary_loops(&t[9..]);
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].len(), 3);
        assert_eq!(open_edge_count(&t[9..]), 3);
    }
}
