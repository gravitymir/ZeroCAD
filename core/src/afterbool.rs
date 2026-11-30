//! Ремонт после булевой из geom.js, бит в бит: `resolveDegenerate`,
//! `foldedEdgeCount`, `repairFoldPairs`, хвост `solidBoolMesh` (всё после
//! самой булевой — она остаётся за JS: Manifold — C++ в wasm) и хвост
//! `bevelRoundCore` по одному порядку рёбер (`healAfterBool` и уборка вершин
//! на прямых с откатом).

use crate::boolean::NeedJs;
use crate::cracks::{non_manifold_edge_count, open_edge_count, remove_inverted_shells};
use crate::slivers::volume;
use crate::{cleanup_mesh, collapse_collinear_vertices, heal_all, heal_tj_loop, js_hypot3, key_of, tidy_slivers, weld_tiny_edges, FxMap, Lock, Protect};

type V3 = [f64; 3];
type K = (i64, i64, i64);

// вершины по ключам: номер ключа в порядке первой встречи, точка — первое
// вхождение (как P = new Map() в geom.js)
struct Keys {
    idx: FxMap<K, usize>,
    p: Vec<V3>,
}
impl Keys {
    fn new() -> Keys {
        Keys { idx: FxMap::default(), p: Vec::new() }
    }
    fn of(&mut self, a: &[f32], o: usize) -> usize {
        let (x, y, z) = (a[o] as f64, a[o + 1] as f64, a[o + 2] as f64);
        let k = key_of(x, y, z);
        if let Some(&i) = self.idx.get(&k) {
            return i;
        }
        let i = self.p.len();
        self.idx.insert(k, i);
        self.p.push([x, y, z]);
        i
    }
}

#[inline]
fn emit(out: &mut Vec<f32>, p: V3) {
    out.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32]);
}

/// `resolveDegenerate(arr)`: вырожденный треугольник (a b c), c на ребре
/// a–b, и сосед (b a d) — режем соседа в c. `None` — ничего не поправлено.
pub fn resolve_degenerate(arr: &[f32]) -> Option<Vec<f32>> {
    let mut ks = Keys::new();
    let mut tris: Vec<[usize; 3]> = Vec::new();
    for o in (0..arr.len() / 9 * 9).step_by(9) {
        tris.push([ks.of(arr, o), ks.of(arr, o + 3), ks.of(arr, o + 6)]);
    }
    let p = &ks.p;
    let mut alive: Vec<bool> = Vec::new();
    let mut em: FxMap<(usize, usize), usize> = FxMap::default();
    fn add_e(em: &mut FxMap<(usize, usize), usize>, t: &[usize; 3], i: usize) {
        for e in 0..3 {
            em.insert((t[e], t[(e + 1) % 3]), i);
        }
    }
    fn del_e(em: &mut FxMap<(usize, usize), usize>, t: &[usize; 3], i: usize) {
        for e in 0..3 {
            let k = (t[e], t[(e + 1) % 3]);
            if em.get(&k) == Some(&i) {
                em.remove(&k);
            }
        }
    }
    let cross = |t: &[usize; 3]| {
        let (a, b, c) = (p[t[0]], p[t[1]], p[t[2]]);
        let (ux, uy, uz) = (b[0] - a[0], b[1] - a[1], b[2] - a[2]);
        let (vx, vy, vz) = (c[0] - a[0], c[1] - a[1], c[2] - a[2]);
        js_hypot3(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx)
    };
    let len = |a: usize, b: usize| js_hypot3(p[a][0] - p[b][0], p[a][1] - p[b][1], p[a][2] - p[b][2]);
    for i in 0..tris.len() {
        let t = tris[i];
        let al = !(t[0] == t[1] || t[1] == t[2] || t[0] == t[2]);
        alive.push(al);
        if al {
            add_e(&mut em, &t, i);
        }
    }
    let mut queue: Vec<usize> = Vec::new();
    for i in 0..tris.len() {
        if alive[i] && cross(&tris[i]) < 1e-6 {
            queue.push(i);
        }
    }
    let mut fixed = 0usize;
    let mut guard = queue.len() as i64 * 20 + 100;
    while !queue.is_empty() {
        let go = guard > 0;
        guard -= 1;
        if !go {
            break;
        }
        let i = queue.pop().unwrap();
        if !alive[i] {
            continue;
        }
        let t = tris[i];
        if cross(&t) >= 1e-6 {
            continue;
        }
        let (mut li, mut lm) = (0usize, -1.0f64);
        for e in 0..3 {
            let l = len(t[e], t[(e + 1) % 3]);
            if l > lm {
                lm = l;
                li = e;
            }
        }
        let (a, b, c) = (t[li], t[(li + 1) % 3], t[(li + 2) % 3]);
        let Some(&j) = em.get(&(b, a)) else { continue };
        if !alive[j] || j == i {
            continue;
        }
        let t2 = tris[j];
        let Some(ib) = t2.iter().position(|&x| x == b) else { continue };
        let d = t2[(ib + 2) % 3];
        if t2[(ib + 1) % 3] != a || d == c {
            continue;
        }
        del_e(&mut em, &t, i);
        del_e(&mut em, &t2, j);
        alive[i] = false;
        alive[j] = false;
        for nt in [[b, c, d], [c, a, d]] {
            let k = tris.len();
            tris.push(nt);
            alive.push(true);
            add_e(&mut em, &nt, k);
            if cross(&nt) < 1e-6 {
                queue.push(k);
            }
        }
        fixed += 1;
    }
    if fixed == 0 {
        return None;
    }
    let mut out = Vec::new();
    for i in 0..tris.len() {
        if alive[i] {
            for &k in &tris[i] {
                emit(&mut out, p[k]);
            }
        }
    }
    Some(out)
}

/// `foldedEdgeCount(pos)`: рёбра, где два треугольника смотрят навстречу.
pub fn folded_edge_count(pos: &[f32]) -> usize {
    let mut edges: FxMap<(K, K), Vec<usize>> = FxMap::default();
    let mut nn: Vec<Option<V3>> = Vec::new();
    for t in 0..pos.len() / 9 {
        let o = t * 9;
        let f = |i: usize| pos[o + i] as f64;
        let u = [f(3) - f(0), f(4) - f(1), f(5) - f(2)];
        let v = [f(6) - f(0), f(7) - f(1), f(8) - f(2)];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l2 = n[0] * n[0] + n[1] * n[1] + n[2] * n[2];
        nn.push(if l2 > 1e-18 {
            let l = l2.sqrt();
            let s = 1.0 / if l == 0.0 { 1.0 } else { l };
            Some([n[0] * s, n[1] * s, n[2] * s])
        } else {
            None
        });
        for e in 0..3 {
            let (o1, o2) = (o + e * 3, o + ((e + 1) % 3) * 3);
            let k1 = key_of(pos[o1] as f64, pos[o1 + 1] as f64, pos[o1 + 2] as f64);
            let k2 = key_of(pos[o2] as f64, pos[o2 + 1] as f64, pos[o2 + 2] as f64);
            if k1 == k2 {
                continue;
            }
            edges.entry(if k1 < k2 { (k1, k2) } else { (k2, k1) }).or_default().push(t);
        }
    }
    let mut n = 0;
    for l in edges.values() {
        if l.len() == 2 {
            if let (Some(a), Some(b)) = (nn[l[0]], nn[l[1]]) {
                if a[0] * b[0] + a[1] * b[1] + a[2] * b[2] < -0.98 {
                    n += 1;
                }
            }
        }
    }
    n
}

/// `repairFoldPairs(pos)`: щепка u, сложенная на треугольник t, — t режется
/// в вершине r щепки, u выпадает, сосед w через ребро x–y режется там же.
/// `Err` — там, где JS упал бы (у вырожденного треугольника нет третьей
/// вершины: `P.get(undefined)`).
pub fn repair_fold_pairs(pos: &[f32], max_passes: usize) -> Result<Vec<f32>, NeedJs> {
    let mut cur = pos.to_vec();
    for _ in 0..max_passes {
        let n_t = cur.len() / 9;
        let mut ks = Keys::new();
        let mut tt: Vec<[usize; 3]> = Vec::with_capacity(n_t);
        for t in 0..n_t {
            tt.push([ks.of(&cur, t * 9), ks.of(&cur, t * 9 + 3), ks.of(&cur, t * 9 + 6)]);
        }
        let p = &ks.p;
        let mut half: FxMap<(usize, usize), usize> = FxMap::default();
        for t in 0..n_t {
            for e in 0..3 {
                half.insert((tt[t][e], tt[t][(e + 1) % 3]), t);
            }
        }
        let nrm = |t: usize| -> V3 {
            let (a, b, c) = (p[tt[t][0]], p[tt[t][1]], p[tt[t][2]]);
            let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
            [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
        };
        let on_seg = |r: V3, x: V3, y: V3| -> bool {
            let d = [y[0] - x[0], y[1] - x[1], y[2] - x[2]];
            let l2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if !(l2 > 0.0) {
                return false;
            }
            let s = ((r[0] - x[0]) * d[0] + (r[1] - x[1]) * d[1] + (r[2] - x[2]) * d[2]) / l2;
            if s <= 1e-6 || s >= 1.0 - 1e-6 {
                return false;
            }
            js_hypot3(x[0] + s * d[0] - r[0], x[1] + s * d[1] - r[1], x[2] + s * d[2] - r[2]) < 0.002
        };
        let mut drop = vec![false; n_t];
        let mut any_drop = false;
        let mut add: Vec<[usize; 3]> = Vec::new();
        let mut used = vec![false; n_t];
        for t in 0..n_t {
            if used[t] {
                continue;
            }
            let nt = nrm(t);
            let lt = js_hypot3(nt[0], nt[1], nt[2]);
            if lt < 1e-12 {
                continue;
            }
            let mut e = 0;
            while e < 3 && !used[t] {
                let (a, b) = (tt[t][e], tt[t][(e + 1) % 3]);
                let Some(&u) = half.get(&(b, a)) else {
                    e += 1;
                    continue;
                };
                if used[u] {
                    e += 1;
                    continue;
                }
                let nu = nrm(u);
                let lu = js_hypot3(nu[0], nu[1], nu[2]);
                if lu < 1e-12 || lu / 2.0 > 0.05 {
                    e += 1;
                    continue;
                }
                if (nt[0] * nu[0] + nt[1] * nu[1] + nt[2] * nu[2]) / (lt * lu) > -0.98 {
                    e += 1;
                    continue;
                }
                let r = tt[u].iter().copied().find(|&k| k != a && k != b);
                for f in 0..3 {
                    if f == e {
                        continue;
                    }
                    let (x, y, o) = (tt[t][f], tt[t][(f + 1) % 3], tt[t][(f + 2) % 3]);
                    let Some(r) = r else { return Err(NeedJs) };
                    if !on_seg(p[r], p[x], p[y]) {
                        continue;
                    }
                    let Some(&w) = half.get(&(y, x)) else { break };
                    if w == u || used[w] {
                        break;
                    }
                    let z = tt[w].iter().copied().find(|&k| k != x && k != y);
                    let parts = [[x, r, o], [r, y, o]];
                    let keep: Vec<[usize; 3]> = parts.iter().copied().filter(|pp| !pp.iter().all(|k| tt[u].contains(k))).collect();
                    if keep.len() != 1 {
                        break;
                    }
                    let Some(z) = z else { return Err(NeedJs) };
                    drop[t] = true;
                    drop[u] = true;
                    drop[w] = true;
                    any_drop = true;
                    add.push(keep[0]);
                    add.push([y, r, z]);
                    add.push([r, x, z]);
                    used[t] = true;
                    used[u] = true;
                    used[w] = true;
                    break;
                }
                e += 1;
            }
        }
        if !any_drop {
            break;
        }
        let mut out = Vec::new();
        for t in 0..n_t {
            if !drop[t] {
                for &k in &tt[t] {
                    emit(&mut out, p[k]);
                }
            }
        }
        for tri in &add {
            for &k in tri {
                emit(&mut out, p[k]);
            }
        }
        cur = out;
    }
    Ok(cur)
}

#[inline]
fn step(cur: &mut Vec<f32>, f: impl FnOnce(&[f32]) -> Option<Vec<f32>>) -> bool {
    match f(cur) {
        Some(v) => {
            *cur = v;
            true
        }
        None => false,
    }
}

// finish из solidBoolMesh: (сетка, «плохость»)
fn finish(arr: &[f32], lock: &Lock) -> Result<(Vec<f32>, usize), NeedJs> {
    let mut cur = arr.to_vec();
    step(&mut cur, cleanup_mesh);
    if open_edge_count(&cur) > 0 {
        step(&mut cur, heal_all);
    }
    for _ in 0..4 {
        let n0 = cur.len();
        step(&mut cur, |p| tidy_slivers(p, 0.05, lock));
        if cur.len() == n0 {
            break; // tidySlivers() > 0 — только если длина изменилась
        }
    }
    let f0 = folded_edge_count(&cur);
    if f0 > 0 {
        let keep_a = cur.clone();
        cur = repair_fold_pairs(&keep_a, 4)?;
        step(&mut cur, cleanup_mesh);
        if open_edge_count(&cur) > 0 || non_manifold_edge_count(&cur) > 0 || folded_edge_count(&cur) >= f0 {
            cur = keep_a;
        }
    }
    let bad = (open_edge_count(&cur) + non_manifold_edge_count(&cur)) * 1000 + folded_edge_count(&cur);
    Ok((cur, bad))
}

/// Хвост `solidBoolMesh`: `out` — результат булевой (непустой).
pub fn solid_bool_finish(out: &[f32], lock: &Lock) -> Result<Vec<f32>, NeedJs> {
    let welded = weld_tiny_edges(out, 0.01);
    let base: &[f32] = welded.as_deref().unwrap_or(out);
    let resolved = resolve_degenerate(base);
    let changed = welded.is_some() || resolved.is_some();
    let fixed_out: Vec<f32> = match resolved {
        Some(v) => v,
        None => base.to_vec(),
    };
    let mut best = finish(&fixed_out, lock)?;
    let open_bad = best.1 >= 1000;
    let small = out.len() / 9 < 40000;
    if best.1 > 0 && changed && (open_bad || small) {
        let alt = finish(out, lock)?;
        if alt.1 < best.1 {
            best = alt;
        }
    }
    Ok(best.0)
}

/// Хвост `bevelRoundCore` для одного порядка: `arr` — тело после булевых,
/// округлённое до 0.001 мм. `healAfterBool`, затем уборка вершин на прямых —
/// откат, если она открыла рёбра, дала рёбра на три грани или сдвинула объём.
pub fn bevel_finish(arr: &[f32], prot: &Protect) -> Vec<f32> {
    let mut cur = arr.to_vec();
    // healAfterBool
    step(&mut cur, cleanup_mesh);
    if !(open_edge_count(&cur) == 0 && non_manifold_edge_count(&cur) == 0) {
        step(&mut cur, heal_all);
    }
    let pre = cur.clone();
    let (b0o, b0n, b0v) = (open_edge_count(&pre), non_manifold_edge_count(&pre), volume(&pre));
    let (col, n) = collapse_collinear_vertices(&cur, prot);
    if n > 0 {
        if let Some(c) = col {
            cur = c;
        }
        step(&mut cur, |p| heal_tj_loop(p, 40));
        step(&mut cur, remove_inverted_shells);
        let (b1o, b1n, b1v) = (open_edge_count(&cur), non_manifold_edge_count(&cur), volume(&cur));
        let tol = if 0.05 > (b0v.abs() * 1e-5) { 0.05 } else { b0v.abs() * 1e-5 };
        if b1o > b0o || b1n > b0n || (b1v - b0v).abs() > tol {
            cur = pre;
        }
    }
    // загибы (две иглы друг на друге у торца фаски — косое ребро крыши
    // полки, 1 мм) — тот же ремонт, что у solidBoolMesh; берём, только если
    // сетка осталась замкнутой, загибов меньше и объём тот же
    let f0 = folded_edge_count(&cur);
    if f0 > 0 {
        if let Ok(mut r) = repair_fold_pairs(&cur, 4) {
            step(&mut r, cleanup_mesh);
            let (o0, n0, v0) = (open_edge_count(&cur), non_manifold_edge_count(&cur), volume(&cur));
            let tol = if 0.05 > (v0.abs() * 1e-5) { 0.05 } else { v0.abs() * 1e-5 };
            if open_edge_count(&r) <= o0 && non_manifold_edge_count(&r) <= n0 && folded_edge_count(&r) < f0 && (volume(&r) - v0).abs() <= tol {
                cur = r;
            }
        }
    }
    cur
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_count_on_flat_pair() {
        // два одинаковых треугольника навстречу
        let pos: Vec<f32> = vec![0., 0., 0., 1., 0., 0., 0., 1., 0., 1., 0., 0., 0., 0., 0., 0., 1., 0.];
        assert_eq!(folded_edge_count(&pos), 3); // общие все три ребра
    }

    #[test]
    fn degenerate_with_neighbour_is_split() {
        // вырожденный (0,0)-(2,0)-(1,0) и сосед (2,0)-(0,0)-(1,-1)
        let pos: Vec<f32> = vec![0., 0., 0., 2., 0., 0., 1., 0., 0., 2., 0., 0., 0., 0., 0., 1., -1., 0.];
        let out = resolve_degenerate(&pos).expect("режет");
        assert_eq!(out.len(), 18);
    }
}
