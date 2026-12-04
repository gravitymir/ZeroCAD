//! `meshBoolean` из geom.js — точные булевы над замкнутыми сетками, бит в
//! бит. Отрезки пересечения пар треугольников, перетриангуляция задетых
//! треугольников с этими отрезками как с рёбрами, классификация кусков
//! «внутри/снаружи» другого тела лучом — по одному на связную область.
//!
//! Повторено точно: THREE.Ray.intersectTriangle, Box3, lerp,
//! multiplyScalar(1/3) у центроидов, порядок обхода Map/Set (в том числе
//! удаление и повторное добавление ребра), сортировки — как
//! Array.prototype.sort в V8 (короткие массивы — бинарными вставками).
//! Запасной earcut из three (`ShapeUtils.triangulateShape`) — в earcut.rs.
//! `Err(NeedJs)` остался только там, где JS бросил бы ошибку: тогда geom.js
//! считает сам и бросает её же.

use crate::{key_of, FxMap};
use crate::chord::js_hypot2;
use crate::jsmath::{js_atan2, js_cbrt};
use crate::earcut::triangulate_shape;

type V3 = [f64; 3];
type P2 = [f64; 2];
type K = (i64, i64, i64);

/// Rust дошёл до пути, который не перенесён (earcut three) — считать на JS.
#[derive(Debug, PartialEq)]
pub struct NeedJs;

#[derive(Clone, Copy, PartialEq)]
pub enum Op {
    Union,
    Subtract,
    Intersect,
}

const EPS: f64 = 2e-5;
const POOL: f64 = 2e-4;

#[inline]
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline]
fn len_sq(a: V3) -> f64 {
    a[0] * a[0] + a[1] * a[1] + a[2] * a[2]
}
#[inline]
fn len(a: V3) -> f64 {
    len_sq(a).sqrt()
}
#[inline]
fn dist_sq(a: V3, b: V3) -> f64 {
    len_sq(sub(a, b))
}
// THREE: P[p].clone().add(P[q]).add(P[r]).multiplyScalar(1/3)
#[inline]
fn centroid(a: V3, b: V3, c: V3) -> V3 {
    scale(add(add(a, b), c), 1.0 / 3.0)
}
#[inline]
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b }
}
#[inline]
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}
#[inline]
fn fl(x: f64) -> i64 {
    x.floor() as i64
}

/// Array.prototype.sort из V8 (TimSort): до 64 элементов — серия и бинарные
/// вставки, точь-в-точь; длиннее — устойчивая сортировка слиянием (для
/// согласованного сравнения результат тот же). cmp — как у JS: число.
pub(crate) fn js_sort<T: Clone>(v: &mut [T], cmp: &mut impl FnMut(&T, &T) -> f64) {
    let n = v.len();
    if n < 2 {
        return;
    }
    if n < 64 {
        // CountAndMakeRun(0, n)
        let mut run = 2usize;
        let desc = cmp(&v[1], &v[0]) < 0.0;
        let mut idx = 2;
        while idx < n {
            let o = cmp(&v[idx], &v[idx - 1]);
            if desc {
                if o >= 0.0 {
                    break;
                }
            } else if o < 0.0 {
                break;
            }
            run += 1;
            idx += 1;
        }
        if desc {
            v[..run].reverse();
        }
        // BinaryInsertionSort(0, run, n)
        for start in run..n {
            let pivot = v[start].clone();
            let (mut left, mut right) = (0usize, start);
            while left < right {
                let mid = left + ((right - left) >> 1);
                if cmp(&pivot, &v[mid]) < 0.0 {
                    right = mid;
                } else {
                    left = mid + 1;
                }
            }
            let mut p = start;
            while p > left {
                v[p] = v[p - 1].clone();
                p -= 1;
            }
            v[left] = pivot;
        }
        return;
    }
    let mid = n / 2;
    js_sort(&mut v[..mid], cmp);
    js_sort(&mut v[mid..], cmp);
    let mut out: Vec<T> = Vec::with_capacity(n);
    let (mut i, mut j) = (0, mid);
    while i < mid && j < n {
        if cmp(&v[j], &v[i]) < 0.0 {
            out.push(v[j].clone());
            j += 1;
        } else {
            out.push(v[i].clone());
            i += 1;
        }
    }
    out.extend_from_slice(&v[i..mid]);
    out.extend_from_slice(&v[j..n]);
    v.clone_from_slice(&out);
}

#[derive(Clone, Copy)]
struct Plane {
    n: V3,
    d: f64,
    ok: bool,
}

#[derive(Clone, Copy)]
struct Bx {
    min: V3,
    max: V3,
}
impl Bx {
    fn empty() -> Bx {
        Bx { min: [f64::INFINITY; 3], max: [f64::NEG_INFINITY; 3] }
    }
    fn expand_pt(&mut self, p: V3) {
        for k in 0..3 {
            self.min[k] = js_min(self.min[k], p[k]);
            self.max[k] = js_max(self.max[k], p[k]);
        }
    }
    fn union(&mut self, b: &Bx) {
        for k in 0..3 {
            self.min[k] = js_min(self.min[k], b.min[k]);
            self.max[k] = js_max(self.max[k], b.max[k]);
        }
    }
    fn intersects(&self, b: &Bx) -> bool {
        !(b.max[0] < self.min[0]
            || b.min[0] > self.max[0]
            || b.max[1] < self.min[1]
            || b.min[1] > self.max[1]
            || b.max[2] < self.min[2]
            || b.min[2] > self.max[2])
    }
    fn is_empty(&self) -> bool {
        self.max[0] < self.min[0] || self.max[1] < self.min[1] || self.max[2] < self.min[2]
    }
}

/// THREE.Ray.intersectTriangle(a, b, c, backfaceCulling = false) != null
fn ray_hits(origin: V3, dir: V3, a: V3, b: V3, c: V3) -> bool {
    let e1 = sub(b, a);
    let e2 = sub(c, a);
    let nrm = cross(e1, e2);
    let mut ddn = dot(dir, nrm);
    let s;
    if ddn > 0.0 {
        s = 1.0;
    } else if ddn < 0.0 {
        s = -1.0;
        ddn = -ddn;
    } else {
        return false;
    }
    let diff = sub(origin, a);
    let o = s * dot(dir, cross(diff, e2));
    if o < 0.0 {
        return false;
    }
    let l = s * dot(dir, cross(e1, diff));
    if l < 0.0 {
        return false;
    }
    if o + l > ddn {
        return false;
    }
    let qdn = -s * dot(diff, nrm);
    !(qdn < 0.0)
}

// упорядоченное множество с удалением: порядок — как у Set в JS
struct OSet {
    items: Vec<Option<(usize, usize)>>,
    at: FxMap<(usize, usize), usize>,
    live: usize,
}
impl OSet {
    fn new() -> OSet {
        OSet { items: Vec::new(), at: FxMap::default(), live: 0 }
    }
    fn add(&mut self, e: (usize, usize)) {
        if !self.at.contains_key(&e) {
            self.at.insert(e, self.items.len());
            self.items.push(Some(e));
            self.live += 1;
        }
    }
    fn has(&self, e: &(usize, usize)) -> bool {
        self.at.contains_key(e)
    }
    fn delete(&mut self, e: &(usize, usize)) {
        if let Some(i) = self.at.remove(e) {
            self.items[i] = None;
            self.live -= 1;
        }
    }
    fn list(&self) -> Vec<(usize, usize)> {
        self.items.iter().flatten().copied().collect()
    }
}

#[inline]
fn ekey(i: usize, j: usize) -> (usize, usize) {
    if i < j { (i, j) } else { (j, i) }
}

enum Loc {
    Out,
    Vertex(usize),
    Edge(usize),
    Inside,
}

struct Ctx {
    p: Vec<V3>,
    hash: FxMap<K, Vec<usize>>,
    inter_key: FxMap<K, usize>,
    pooling: bool,
    on_edge: FxMap<(usize, usize), Vec<usize>>,
    cache_et: FxMap<(usize, usize, u8, usize), Vec<usize>>,
    cache_ee: FxMap<((usize, usize), (usize, usize)), isize>,
}

const CELL_S: f64 = POOL * 2.0;

impl Ctx {
    fn pool_find(&self, x: V3) -> Option<usize> {
        let (cx, cy, cz) = (fl(x[0] / CELL_S), fl(x[1] / CELL_S), fl(x[2] / CELL_S));
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(l) = self.hash.get(&(cx + dx, cy + dy, cz + dz)) {
                        for &id in l {
                            if dist_sq(self.p[id], x) < POOL * POOL {
                                return Some(id);
                            }
                        }
                    }
                }
            }
        }
        None
    }
    fn pool(&mut self, x: V3) -> usize {
        if let Some(f) = self.pool_find(x) {
            return f;
        }
        let kk = key_of(x[0], x[1], x[2]);
        if let Some(&same) = self.inter_key.get(&kk) {
            return same;
        }
        let id = self.p.len();
        self.p.push(x);
        if self.pooling {
            self.inter_key.insert(kk, id);
        }
        self.hash.entry((fl(x[0] / CELL_S), fl(x[1] / CELL_S), fl(x[2] / CELL_S))).or_default().push(id);
        id
    }
    fn reg_edge(&mut self, i: usize, j: usize, id: usize) {
        if id == i || id == j {
            return;
        }
        let s = self.on_edge.entry(ekey(i, j)).or_default();
        if !s.contains(&id) {
            s.push(id);
        }
    }
    fn sgn(&self, v: usize, pl: &Plane) -> i32 {
        let d = dot(pl.n, self.p[v]) - pl.d;
        if d > EPS { 1 } else if d < -EPS { -1 } else { 0 }
    }
    fn locate(&self, x: V3, tri: &[usize; 3], n: V3) -> Loc {
        let mut on_e: i32 = -1;
        for e in 0..3 {
            let a = self.p[tri[e]];
            let b = self.p[tri[(e + 1) % 3]];
            let ab = sub(b, a);
            let l = len(ab);
            let c = dot(cross(ab, sub(x, a)), n) / l;
            if c < -EPS {
                return Loc::Out;
            }
            if c < EPS && on_e < 0 {
                on_e = e as i32;
            }
        }
        for e in 0..3 {
            if dist_sq(self.p[tri[e]], x) < EPS * EPS {
                return Loc::Vertex(tri[e]);
            }
        }
        if on_e >= 0 { Loc::Edge(on_e as usize) } else { Loc::Inside }
    }
    fn attach(&mut self, id: usize, tri: &[usize; 3], loc: &Loc) -> usize {
        match *loc {
            Loc::Vertex(v) => v,
            Loc::Edge(e) => {
                self.reg_edge(tri[e], tri[(e + 1) % 3], id);
                id
            }
            _ => id,
        }
    }
    // пересечение двух рёбер в одной плоскости (нормаль n)
    fn edge_edge(&mut self, i: usize, j: usize, k: usize, l: usize, n: V3) -> isize {
        let (e1, e2) = (ekey(i, j), ekey(k, l));
        let key = if e1 <= e2 { (e1, e2) } else { (e2, e1) };
        if let Some(&c) = self.cache_ee.get(&key) {
            return c;
        }
        let mut res: isize = -1;
        let (a, b) = e1;
        let (pp, q) = e2;
        let r = sub(self.p[b], self.p[a]);
        let s = sub(self.p[q], self.p[pp]);
        let den = dot(cross(r, s), n);
        if den.abs() > 1e-12 {
            let qp = sub(self.p[pp], self.p[a]);
            let t = dot(cross(qp, s), n) / den;
            let u = dot(cross(qp, r), n) / den;
            let tl = EPS / len(r);
            let ul = EPS / len(s);
            if t > tl && t < 1.0 - tl && u > ul && u < 1.0 - ul {
                let pa = self.p[a];
                let x = [pa[0] + r[0] * t, pa[1] + r[1] * t, pa[2] + r[2] * t];
                let id = self.pool(x);
                res = id as isize;
                self.reg_edge(a, b, id);
                self.reg_edge(pp, q, id);
            }
        }
        self.cache_ee.insert(key, res);
        res
    }
    // точки ребра (i, j) на треугольнике: 0, 1 или 2 (ребро в плоскости)
    fn edge_tri(&mut self, i: usize, j: usize, tri: &[usize; 3], pl: &Plane, side: u8, idx: usize) -> Vec<usize> {
        let (lo, hi) = ekey(i, j);
        let key = (lo, hi, side, idx);
        if let Some(c) = self.cache_et.get(&key) {
            return c.clone();
        }
        let sl = self.sgn(lo, pl);
        let sh = self.sgn(hi, pl);
        let mut res: Vec<usize> = Vec::new();
        if sl != 0 && sh != 0 && sl != sh {
            let dl = dot(pl.n, self.p[lo]) - pl.d;
            let dh = dot(pl.n, self.p[hi]) - pl.d;
            let (a, b) = (self.p[lo], self.p[hi]);
            let al = dl / (dl - dh);
            // THREE lerp: x += (v.x - x) * alpha
            let x = [a[0] + (b[0] - a[0]) * al, a[1] + (b[1] - a[1]) * al, a[2] + (b[2] - a[2]) * al];
            let loc = self.locate(x, tri, pl.n);
            if !matches!(loc, Loc::Out) {
                let id0 = if let Loc::Vertex(v) = loc { v } else { self.pool(x) };
                let id = self.attach(id0, tri, &loc);
                self.reg_edge(lo, hi, id);
                res = vec![id];
            }
        } else if (sl == 0 && sh != 0) || (sh == 0 && sl != 0) {
            let v = if sl == 0 { lo } else { hi };
            let loc = self.locate(self.p[v], tri, pl.n);
            if !matches!(loc, Loc::Out) {
                res = vec![self.attach(v, tri, &loc)];
            }
        } else if sl == 0 && sh == 0 {
            let mut pts: Vec<usize> = Vec::new();
            for v in [lo, hi] {
                let loc = self.locate(self.p[v], tri, pl.n);
                if !matches!(loc, Loc::Out) {
                    let a = self.attach(v, tri, &loc);
                    pts.push(a);
                }
            }
            for e in 0..3 {
                let id = self.edge_edge(lo, hi, tri[e], tri[(e + 1) % 3], pl.n);
                if id >= 0 {
                    pts.push(id as usize);
                }
            }
            let d = sub(self.p[hi], self.p[lo]);
            let mut u: Vec<usize> = Vec::new();
            for x in pts {
                if !u.contains(&x) {
                    u.push(x);
                }
            }
            let plo = self.p[lo];
            let pp = &self.p;
            js_sort(&mut u, &mut |a: &usize, b: &usize| dot(sub(pp[*a], plo), d) - dot(sub(pp[*b], plo), d));
            res = if u.len() >= 2 { vec![u[0], u[u.len() - 1]] } else { u };
        }
        self.cache_et.insert(key, res.clone());
        res
    }
}

fn plane_of(p: &[V3], t: &[usize; 3]) -> Plane {
    let [i, j, k] = *t;
    let mut n = cross(sub(p[j], p[i]), sub(p[k], p[i]));
    let l = len(n);
    if l > 0.0 {
        n = scale(n, 1.0 / l);
    }
    Plane { n, d: dot(n, p[i]), ok: l > 1e-10 }
}

fn box_of(p: &[V3], t: &[usize; 3]) -> Bx {
    let mut b = Bx::empty();
    for &v in t {
        b.expand_pt(p[v]);
    }
    let s = EPS * 2.0;
    for k in 0..3 {
        b.min[k] += -s;
        b.max[k] += s;
    }
    b
}

fn dirs() -> [V3; 3] {
    let raw = [[0.5773, 0.5774, 0.5775], [-0.3141, 0.8192, -0.4794], [0.7071, -0.1003, 0.7]];
    raw.map(|d: V3| {
        let l = len(d);
        scale(d, 1.0 / if l == 0.0 { 1.0 } else { l })
    })
}

fn inside(p: &[V3], dirs: &[V3; 3], pt: V3, t: &[[usize; 3]]) -> bool {
    let mut votes = 0;
    for &d in dirs {
        let mut c = 0usize;
        for &[i, j, k] in t {
            if ray_hits(pt, d, p[i], p[j], p[k]) {
                c += 1;
            }
        }
        if c % 2 == 1 {
            votes += 1;
        }
    }
    votes >= 2
}

fn shell(p: &[V3], t: &[[usize; 3]], flip: bool, out: &mut Vec<f32>) {
    for &[i, j, k] in t {
        for v in if flip { [i, k, j] } else { [i, j, k] } {
            out.extend_from_slice(&[p[v][0] as f32, p[v][1] as f32, p[v][2] as f32]);
        }
    }
}

struct Frag {
    ids: [usize; 3],
    side: u8,
    parent: usize,
}

/// Вход — треугольники по 9 чисел f64 (как у THREE.Vector3). Выход — сетка
/// (может быть пустой) или `NeedJs`.
pub fn mesh_boolean(a_in: &[f64], b_in: &[f64], op: Op) -> Result<Vec<f32>, NeedJs> {
    let mut cx = Ctx {
        p: Vec::new(),
        hash: FxMap::default(),
        inter_key: FxMap::default(),
        pooling: false,
        on_edge: FxMap::default(),
        cache_et: FxMap::default(),
        cache_ee: FxMap::default(),
    };
    let mut key_id: FxMap<K, usize> = FxMap::default();
    let mut index = |cx: &mut Ctx, tris: &[f64]| -> Vec<[usize; 3]> {
        let mut t_out = Vec::new();
        for t in tris.chunks_exact(9) {
            let mut ids = [0usize; 3];
            for j in 0..3 {
                let (x, y, z) = (t[j * 3], t[j * 3 + 1], t[j * 3 + 2]);
                let k = key_of(x, y, z);
                ids[j] = match key_id.get(&k) {
                    Some(&id) => id,
                    None => {
                        let id = cx.pool([x as f32 as f64, y as f32 as f64, z as f32 as f64]);
                        key_id.insert(k, id);
                        id
                    }
                };
            }
            if ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2] {
                t_out.push(ids);
            }
        }
        t_out
    };
    let ta = index(&mut cx, a_in);
    let tb = index(&mut cx, b_in);
    cx.pooling = true;
    let pl_a: Vec<Plane> = ta.iter().map(|t| plane_of(&cx.p, t)).collect();
    let pl_b: Vec<Plane> = tb.iter().map(|t| plane_of(&cx.p, t)).collect();
    let bx_a: Vec<Bx> = ta.iter().map(|t| box_of(&cx.p, t)).collect();
    let bx_b: Vec<Bx> = tb.iter().map(|t| box_of(&cx.p, t)).collect();
    let mut all = Bx::empty();
    for b in &bx_b {
        all.union(b);
    }
    let sz = if all.is_empty() { [0.0; 3] } else { sub(all.max, all.min) };
    let n_b = if tb.len() > 1 { tb.len() as f64 } else { 1.0 };
    let cell = js_max(js_max(1e-3, js_cbrt(sz[0] * sz[1] * sz[2] / n_b) * 1.5), js_max(js_max(sz[0], sz[1]), sz[2]) / 128.0);
    let cix = |v: f64| fl(v / cell);
    let mut grid: FxMap<K, Vec<usize>> = FxMap::default();
    for (t, b) in bx_b.iter().enumerate() {
        for x in cix(b.min[0])..=cix(b.max[0]) {
            for y in cix(b.min[1])..=cix(b.max[1]) {
                for z in cix(b.min[2])..=cix(b.max[2]) {
                    grid.entry((x, y, z)).or_default().push(t);
                }
            }
        }
    }
    let mut seg_a: FxMap<usize, Vec<[usize; 2]>> = FxMap::default();
    let mut seg_b: FxMap<usize, Vec<[usize; 2]>> = FxMap::default();
    let mut cop_a: FxMap<usize, Vec<usize>> = FxMap::default();
    let mut cop_b: FxMap<usize, Vec<usize>> = FxMap::default();
    let mut stamp: Vec<isize> = vec![-1; tb.len()];
    let mut pairs = 0usize;
    for (a, t_a) in ta.iter().enumerate() {
        if !pl_a[a].ok {
            continue;
        }
        let b0 = bx_a[a];
        if !b0.intersects(&all) {
            continue;
        }
        for x in cix(b0.min[0])..=cix(b0.max[0]) {
            for y in cix(b0.min[1])..=cix(b0.max[1]) {
                for z in cix(b0.min[2])..=cix(b0.max[2]) {
                    let Some(l) = grid.get(&(x, y, z)) else { continue };
                    for &b in l {
                        if stamp[b] == a as isize || !pl_b[b].ok {
                            continue;
                        }
                        stamp[b] = a as isize;
                        if !b0.intersects(&bx_b[b]) {
                            continue;
                        }
                        let t_b = tb[b];
                        let coplanar = t_b.iter().all(|&v| cx.sgn(v, &pl_a[a]) == 0) && t_a.iter().all(|&v| cx.sgn(v, &pl_b[b]) == 0);
                        if coplanar {
                            let mut any = false;
                            for e in 0..3 {
                                let s1 = cx.edge_tri(t_b[e], t_b[(e + 1) % 3], t_a, &pl_a[a], 0, a);
                                if s1.len() == 2 {
                                    seg_a.entry(a).or_default().push([s1[0], s1[1]]);
                                    any = true;
                                }
                                let s2 = cx.edge_tri(t_a[e], t_a[(e + 1) % 3], &t_b, &pl_b[b], 1, b);
                                if s2.len() == 2 {
                                    seg_b.entry(b).or_default().push([s2[0], s2[1]]);
                                    any = true;
                                }
                                if !s1.is_empty() || !s2.is_empty() {
                                    any = true;
                                }
                            }
                            if any {
                                cop_a.entry(a).or_default().push(b);
                                cop_b.entry(b).or_default().push(a);
                                pairs += 1;
                            }
                            continue;
                        }
                        let mut pts: Vec<usize> = Vec::new();
                        for e in 0..3 {
                            for id in cx.edge_tri(t_a[e], t_a[(e + 1) % 3], &t_b, &pl_b[b], 1, b) {
                                if !pts.contains(&id) {
                                    pts.push(id);
                                }
                            }
                            for id in cx.edge_tri(t_b[e], t_b[(e + 1) % 3], t_a, &pl_a[a], 0, a) {
                                if !pts.contains(&id) {
                                    pts.push(id);
                                }
                            }
                        }
                        if pts.len() < 2 {
                            continue;
                        }
                        let mut arr = [pts[0], pts[1]];
                        if pts.len() > 2 {
                            let mut bd = -1.0f64;
                            for i in 0..pts.len() {
                                for j in i + 1..pts.len() {
                                    let d = dist_sq(cx.p[pts[i]], cx.p[pts[j]]);
                                    if d > bd {
                                        bd = d;
                                        arr = [pts[i], pts[j]];
                                    }
                                }
                            }
                        }
                        seg_a.entry(a).or_default().push(arr);
                        seg_b.entry(b).or_default().push(arr);
                        pairs += 1;
                    }
                }
            }
        }
    }
    let dirs = dirs();
    if pairs == 0 {
        // не касаются гранями: каждая оболочка A и каждая оболочка B целиком
        // внутри другого тела или снаружи. Раньше «A внутри B» проверялось
        // по первому треугольнику A — у модели из нескольких тел это одна
        // оболочка: резак, накрывший отдельное тело целиком, его не трогал
        // («nothing to cut»), объединение оставляло тело внутри другого
        let p = &cx.p;
        let cen = |t: &[usize; 3]| centroid(p[t[0]], p[t[1]], p[t[2]]);
        // оболочки по общим вершинам: номер оболочки у каждого треугольника
        // и первый треугольник оболочки (в порядке появления)
        fn comps_of(t: &[[usize; 3]]) -> (Vec<usize>, Vec<usize>) {
            let mut par: Vec<usize> = (0..t.len()).collect();
            fn root(par: &mut [usize], mut i: usize) -> usize {
                while par[i] != i {
                    par[i] = par[par[i]];
                    i = par[i];
                }
                i
            }
            let mut by_v: FxMap<usize, usize> = FxMap::default();
            for (i, tr) in t.iter().enumerate() {
                for &v in tr {
                    match by_v.get(&v) {
                        None => {
                            by_v.insert(v, i);
                        }
                        Some(&j) => {
                            let r1 = root(&mut par, i);
                            let r2 = root(&mut par, j);
                            if r1 != r2 {
                                par[r1] = r2;
                            }
                        }
                    }
                }
            }
            let mut cidx: FxMap<usize, usize> = FxMap::default();
            let mut of = Vec::with_capacity(t.len());
            let mut first = Vec::new();
            for i in 0..t.len() {
                let r = root(&mut par, i);
                let ci = *cidx.entry(r).or_insert_with(|| {
                    first.push(i);
                    first.len() - 1
                });
                of.push(ci);
            }
            (of, first)
        }
        let mut out = Vec::new();
        // A: остаются оболочки снаружи B (у пересечения — внутри), в своём порядке
        let (of_a, first_a) = comps_of(&ta);
        let keep_a: Vec<bool> = first_a.iter().map(|&i| inside(p, &dirs, cen(&ta[i]), &tb) == (op == Op::Intersect)).collect();
        let kept: Vec<[usize; 3]> = ta.iter().zip(&of_a).filter(|&(_, &c)| keep_a[c]).map(|(t, _)| *t).collect();
        shell(p, &kept, false, &mut out);
        // B: снаружи A — к объединению, внутри A — к пересечению и (вывернутой) к вычитанию
        let (of_b, first_b) = comps_of(&tb);
        for (ci, &i0) in first_b.iter().enumerate() {
            let in_a = inside(p, &dirs, cen(&tb[i0]), &ta);
            let c: Vec<[usize; 3]> = tb.iter().zip(&of_b).filter(|&(_, &k)| k == ci).map(|(t, _)| *t).collect();
            match op {
                Op::Union if !in_a => shell(p, &c, false, &mut out),
                Op::Intersect if in_a => shell(p, &c, false, &mut out),
                Op::Subtract if in_a => shell(p, &c, true, &mut out),
                _ => {}
            }
        }
        return Ok(out);
    }

    let mut constr_pieces: FxMap<(usize, usize), ()> = FxMap::default();
    let mut frags: Vec<Frag> = Vec::new();
    for side in 0..2u8 {
        let (t_list, pls, segs) = if side == 0 { (&ta, &pl_a, &seg_a) } else { (&tb, &pl_b, &seg_b) };
        for (i, t) in t_list.iter().enumerate() {
            let s = segs.get(&i);
            let touched = s.is_some() || (0..3).any(|e| cx.on_edge.contains_key(&ekey(t[e], t[(e + 1) % 3])));
            if !touched {
                frags.push(Frag { ids: *t, side, parent: i });
                continue;
            }
            let empty: Vec<[usize; 2]> = Vec::new();
            for fr in retri(&cx, t, &pls[i], s.unwrap_or(&empty), &mut constr_pieces)? {
                frags.push(Frag { ids: fr, side, parent: i });
            }
        }
    }
    let p = &cx.p;
    // совпавшие с чужой гранью куски: попутно (1) или встречно (2)
    let on_state: Vec<u8> = frags
        .iter()
        .map(|fr| {
            let cop = if fr.side == 0 { cop_a.get(&fr.parent) } else { cop_b.get(&fr.parent) };
            let Some(cop) = cop else { return 0 };
            let c = centroid(p[fr.ids[0]], p[fr.ids[1]], p[fr.ids[2]]);
            let my_n = if fr.side == 0 { pl_a[fr.parent].n } else { pl_b[fr.parent].n };
            for &o in cop {
                let (t, pl) = if fr.side == 0 { (&tb[o], &pl_b[o]) } else { (&ta[o], &pl_a[o]) };
                if !matches!(cx.locate(c, t, pl.n), Loc::Out) {
                    return if dot(pl.n, my_n) > 0.0 { 1 } else { 2 };
                }
            }
            0
        })
        .collect();
    let mut constr = constr_pieces;
    for m in [&seg_a, &seg_b] {
        for l in m.values() {
            for s in l {
                constr.insert(ekey(s[0], s[1]), ());
            }
        }
    }
    // Ребро, лежащее на цепочке граничных отрезков, — тоже граница. Линия
    // пересечения на неплоской грани идёт почти коллинеарными точками, и
    // earcut срезает «уши» в них: хорда поверх цепочки появляется у кусков по
    // обе стороны линии, и без этой проверки они склеивались в одну область
    // (вырез поперёк шва полки съедал всё тело). Следующая точка цепочки —
    // с наименьшим продвижением вдоль ребра: от порядка обхода не зависит
    let mut c_adj: FxMap<usize, Vec<usize>> = FxMap::default();
    for &(a, b) in constr.keys() {
        c_adj.entry(a).or_default().push(b);
        c_adj.entry(b).or_default().push(a);
    }
    let covered = |u: usize, v: usize| -> bool {
        if !c_adj.contains_key(&u) || !c_adj.contains_key(&v) {
            return false;
        }
        let pu = p[u];
        let d = sub(p[v], pu);
        let l2 = len_sq(d);
        if l2 < 1e-24 {
            return false;
        }
        let tol = js_min(5e-5, 1e-2 * l2.sqrt());
        let (mut cur, mut tc) = (u, 0.0f64);
        for _ in 0..64 {
            let Some(nb) = c_adj.get(&cur) else { return false };
            let mut best: Option<(f64, usize)> = None;
            for &w in nb {
                let t = dot(sub(p[w], pu), d) / l2;
                if !(t > tc + 1e-12 && t <= 1.0 + 1e-9) {
                    continue;
                }
                if dist_sq(p[w], add(pu, scale(d, t))) > tol * tol {
                    continue;
                }
                if best.map_or(true, |(bt, bw)| t < bt || (t == bt && w < bw)) {
                    best = Some((t, w));
                }
            }
            let Some((t, w)) = best else { return false };
            if w == v {
                return true;
            }
            cur = w;
            tc = t;
        }
        false
    };
    let mut par: Vec<usize> = (0..frags.len()).collect();
    fn root(par: &mut [usize], mut i: usize) -> usize {
        while par[i] != i {
            par[i] = par[par[i]];
            i = par[i];
        }
        i
    }
    // сколько кусков одного тела у ребра: хорда над цепочкой — граница, только
    // если у неё три куска и больше (куски с обеих сторон линии и «ухо» между
    // ними). Два куска — обычное ребро: «ухо» нулевой площади с одной стороны
    // (четыре конуса из одной точки) остаётся в своей области
    let mut e_count: FxMap<(u8, (usize, usize)), usize> = FxMap::default();
    for (i, fr) in frags.iter().enumerate() {
        if on_state[i] != 0 {
            continue;
        }
        for e in 0..3 {
            *e_count.entry((fr.side, ekey(fr.ids[e], fr.ids[(e + 1) % 3]))).or_insert(0) += 1;
        }
    }
    let mut by_edge: FxMap<(u8, (usize, usize)), usize> = FxMap::default();
    for (i, fr) in frags.iter().enumerate() {
        if on_state[i] != 0 {
            continue;
        }
        for e in 0..3 {
            let ek = ekey(fr.ids[e], fr.ids[(e + 1) % 3]);
            if constr.contains_key(&ek) {
                continue;
            }
            if e_count.get(&(fr.side, ek)).copied().unwrap_or(0) >= 3 && covered(ek.0, ek.1) {
                continue;
            }
            match by_edge.get(&(fr.side, ek)) {
                None => {
                    by_edge.insert((fr.side, ek), i);
                }
                Some(&j) => {
                    let r1 = root(&mut par, i);
                    let r2 = root(&mut par, j);
                    if r1 != r2 {
                        par[r1] = r2;
                    }
                }
            }
        }
    }
    let mut cidx: FxMap<usize, usize> = FxMap::default();
    let mut comps: Vec<Vec<usize>> = Vec::new();
    for i in 0..frags.len() {
        if on_state[i] != 0 {
            continue;
        }
        let r = root(&mut par, i);
        let ci = *cidx.entry(r).or_insert_with(|| {
            comps.push(Vec::new());
            comps.len() - 1
        });
        comps[ci].push(i);
    }
    let mut keep = vec![false; frags.len()];
    let mut flip = vec![false; frags.len()];
    for list in &comps {
        let mut best = list[0];
        let mut ba = -1.0f64;
        for &i in list {
            let [a, b, c] = frags[i].ids;
            let ar = len_sq(cross(sub(p[b], p[a]), sub(p[c], p[a])));
            if ar > ba {
                ba = ar;
                best = i;
            }
        }
        let fr = &frags[best];
        let [a, b, c] = fr.ids;
        let in_other = inside(p, &dirs, centroid(p[a], p[b], p[c]), if fr.side == 0 { &tb } else { &ta });
        let (k, fl_) = match op {
            Op::Intersect => (in_other, false),
            Op::Union => (!in_other, false),
            Op::Subtract => {
                if fr.side == 0 { (!in_other, false) } else { (in_other, true) }
            }
        };
        for &i in list {
            keep[i] = k;
            flip[i] = fl_;
        }
    }
    for (i, fr) in frags.iter().enumerate() {
        let st = on_state[i];
        if st == 0 {
            continue;
        }
        keep[i] = match op {
            Op::Union | Op::Intersect => st == 1 && fr.side == 0,
            Op::Subtract => st == 2 && fr.side == 0,
        };
    }
    let mut out = Vec::new();
    for (i, fr) in frags.iter().enumerate() {
        if !keep[i] {
            continue;
        }
        let ids = if flip[i] { [fr.ids[0], fr.ids[2], fr.ids[1]] } else { fr.ids };
        for id in ids {
            out.extend_from_slice(&[p[id][0] as f32, p[id][1] as f32, p[id][2] as f32]);
        }
    }
    Ok(out)
}

// перетриангуляция одного треугольника с отрезками
fn retri(
    cx: &Ctx,
    tri: &[usize; 3],
    pl: &Plane,
    segs: &[[usize; 2]],
    constr_pieces: &mut FxMap<(usize, usize), ()>,
) -> Result<Vec<[usize; 3]>, NeedJs> {
    let p = &cx.p;
    let n = pl.n;
    let ax = if n[0].abs() > n[1].abs() {
        if n[0].abs() > n[2].abs() { 0 } else { 2 }
    } else if n[1].abs() > n[2].abs() {
        1
    } else {
        2
    };
    let sg = if n[ax] >= 0.0 { 1.0 } else { -1.0 };
    let to2 = |v: V3| -> P2 {
        match ax {
            0 => [v[1], sg * v[2]],
            1 => [v[2], sg * v[0]],
            _ => [v[0], sg * v[1]],
        }
    };
    let mut loc: FxMap<usize, usize> = FxMap::default();
    let mut xs: Vec<P2> = Vec::new();
    let mut g: Vec<usize> = Vec::new();
    let mut corner_key: FxMap<K, usize> = FxMap::default();
    for &v in tri {
        corner_key.insert(key_of(p[v][0], p[v][1], p[v][2]), v);
    }
    let mut l_of = |id0: usize, xs: &mut Vec<P2>, g: &mut Vec<usize>| -> usize {
        let mut id = id0;
        if let Some(&c) = corner_key.get(&key_of(p[id][0], p[id][1], p[id][2])) {
            id = c;
        }
        match loc.get(&id) {
            Some(&l) => l,
            None => {
                let l = xs.len();
                xs.push(to2(p[id]));
                g.push(id);
                loc.insert(id, l);
                l
            }
        }
    };
    let mut edges = OSet::new();
    let add_e = |edges: &mut OSet, u: usize, v: usize| {
        if u != v {
            edges.add(ekey(u, v));
        }
    };
    for e in 0..3 {
        let i = tri[e];
        let j = tri[(e + 1) % 3];
        let ds = sub(p[j], p[i]);
        let mut ch: Vec<usize> = vec![i];
        if let Some(s) = cx.on_edge.get(&ekey(i, j)) {
            let mut s2 = s.clone();
            let pi = p[i];
            js_sort(&mut s2, &mut |a: &usize, b: &usize| dot(sub(p[*a], pi), ds) - dot(sub(p[*b], pi), ds));
            ch.extend(s2);
        }
        ch.push(j);
        for c in 0..ch.len() - 1 {
            let u = l_of(ch[c], &mut xs, &mut g);
            let v = l_of(ch[c + 1], &mut xs, &mut g);
            add_e(&mut edges, u, v);
        }
    }
    let mut seg_e: FxMap<(usize, usize), ()> = FxMap::default();
    for s in segs {
        let u = l_of(s[0], &mut xs, &mut g);
        let v = l_of(s[1], &mut xs, &mut g);
        if u != v {
            add_e(&mut edges, u, v);
            seg_e.insert(ekey(u, v), ());
        }
    }
    // наложенные рёбра на одной прямой делятся точками, лежащими на них
    for e in edges.list() {
        let (u, v) = e;
        let (a, b) = (xs[u], xs[v]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = dx * dx + dy * dy;
        let mut mids: Vec<(f64, usize)> = Vec::new();
        for w in 0..xs.len() {
            if w == u || w == v {
                continue;
            }
            let c = dx * (xs[w][1] - a[1]) - dy * (xs[w][0] - a[0]);
            if c * c > EPS * EPS * l2 {
                continue;
            }
            let t = ((xs[w][0] - a[0]) * dx + (xs[w][1] - a[1]) * dy) / l2;
            if t > 1e-9 && t < 1.0 - 1e-9 {
                mids.push((t, w));
            }
        }
        if mids.is_empty() {
            continue;
        }
        edges.delete(&e);
        js_sort(&mut mids, &mut |x: &(f64, usize), y: &(f64, usize)| x.0 - y.0);
        let mut ch = vec![u];
        ch.extend(mids.iter().map(|m| m.1));
        ch.push(v);
        let was_seg = seg_e.contains_key(&e);
        for c in 0..ch.len() - 1 {
            add_e(&mut edges, ch[c], ch[c + 1]);
            if was_seg {
                seg_e.insert(ekey(ch[c], ch[c + 1]), ());
            }
        }
    }
    for e in seg_e.keys() {
        if edges.has(e) {
            constr_pieces.insert(ekey(g[e.0], g[e.1]), ());
        }
    }
    let nx = xs.len();
    let mut nb: Vec<Vec<usize>> = vec![Vec::new(); nx];
    for (u, v) in edges.list() {
        nb[u].push(v);
        nb[v].push(u);
    }
    let mut changed = true;
    while changed {
        changed = false;
        for v in 0..nx {
            if nb[v].len() == 1 {
                let w = nb[v][0];
                nb[w].retain(|&x| x != v);
                nb[v].clear();
                changed = true;
            }
        }
    }
    for v in 0..nx {
        let xv = xs[v];
        let xr = &xs;
        js_sort(&mut nb[v], &mut |a: &usize, b: &usize| {
            js_atan2(xr[*a][1] - xv[1], xr[*a][0] - xv[0]) - js_atan2(xr[*b][1] - xv[1], xr[*b][0] - xv[0])
        });
    }
    let mut used: FxMap<(usize, usize), ()> = FxMap::default();
    let mut loops: Vec<Vec<usize>> = Vec::new();
    let esize = edges.live as i64;
    for u in 0..nx {
        for vi in 0..nb[u].len() {
            let v = nb[u][vi];
            if used.contains_key(&(u, v)) {
                continue;
            }
            let mut lp = Vec::new();
            let (mut a, mut b) = (u, v);
            let mut guard = esize * 2 + 4;
            loop {
                let go = guard > 0;
                guard -= 1;
                if !go || used.contains_key(&(a, b)) {
                    break;
                }
                used.insert((a, b), ());
                lp.push(a);
                let lst = &nb[b];
                let Some(idx) = lst.iter().position(|&x| x == a) else { return Err(NeedJs) };
                let c = lst[(idx + lst.len() - 1) % lst.len()];
                a = b;
                b = c;
            }
            loops.push(lp);
        }
    }
    let area = |lp: &[usize]| -> f64 {
        let mut s = 0.0;
        for i in 0..lp.len() {
            let (pp, q) = (xs[lp[i]], xs[lp[(i + 1) % lp.len()]]);
            s += pp[0] * q[1] - q[0] * pp[1];
        }
        s / 2.0
    };
    struct Face {
        lp: Vec<usize>,
        a: f64,
        holes: Vec<Vec<usize>>,
    }
    let mut faces: Vec<Face> = Vec::new();
    let mut holes: Vec<(Vec<usize>, f64)> = Vec::new();
    for lp in loops {
        let a = area(&lp);
        if a > 1e-14 {
            faces.push(Face { lp, a, holes: Vec::new() });
        } else if a < -1e-14 {
            holes.push((lp, a));
        }
    }
    js_sort(&mut holes, &mut |x: &(Vec<usize>, f64), y: &(Vec<usize>, f64)| x.1 - y.1);
    if !holes.is_empty() {
        holes.remove(0); // самый отрицательный — сам треугольник
    }
    let pip = |pt: P2, lp: &[usize]| -> bool {
        let mut c = false;
        let mut j = lp.len() - 1;
        for i in 0..lp.len() {
            let (a, b) = (xs[lp[i]], xs[lp[j]]);
            if (a[1] > pt[1]) != (b[1] > pt[1]) && pt[0] < (b[0] - a[0]) * (pt[1] - a[1]) / (b[1] - a[1]) + a[0] {
                c = !c;
            }
            j = i;
        }
        c
    };
    for (h, _) in &holes {
        let (pp, q) = (xs[h[0]], xs[h[1]]);
        let (dx, dy) = (q[0] - pp[0], q[1] - pp[1]);
        let pt = [(pp[0] + q[0]) / 2.0 - dy * 1e-4, (pp[1] + q[1]) / 2.0 + dx * 1e-4];
        let mut host: Option<usize> = None;
        for (fi, fc) in faces.iter().enumerate() {
            if pip(pt, &fc.lp) && (host.is_none() || fc.a < faces[host.unwrap()].a) {
                host = Some(fi);
            }
        }
        if let Some(hf) = host {
            faces[hf].holes.push(h.clone());
        }
    }
    let seg_cross = |p1: P2, p2: P2, p3: P2, p4: P2| -> bool {
        let d = |a: P2, b: P2, c: P2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let (d1, d2, d3, d4) = (d(p3, p4, p1), d(p3, p4, p2), d(p1, p2, p3), d(p1, p2, p4));
        ((d1 > 0.0 && d2 < 0.0) || (d1 < 0.0 && d2 > 0.0)) && ((d3 > 0.0 && d4 < 0.0) || (d3 < 0.0 && d4 > 0.0))
    };
    let cr = |a: usize, b: usize, c: usize| (xs[b][0] - xs[a][0]) * (xs[c][1] - xs[a][1]) - (xs[b][1] - xs[a][1]) * (xs[c][0] - xs[a][0]);
    let hyp = |a: usize, b: usize| {
        let h = js_hypot2(xs[b][0] - xs[a][0], xs[b][1] - xs[a][1]);
        if h == 0.0 || h.is_nan() { 1.0 } else { h }
    };
    let mut lid: FxMap<usize, usize> = FxMap::default();
    for (i, &gg) in g.iter().enumerate() {
        lid.entry(gg).or_insert(i);
    }
    let mut out: Vec<[usize; 3]> = Vec::new();
    for fc in faces.iter_mut() {
        let face_start = out.len();
        let mut poly = fc.lp.clone();
        let maxx = |h: &Vec<usize>| h.iter().map(|&v| xs[v][0]).fold(f64::NEG_INFINITY, js_max);
        js_sort(&mut fc.holes, &mut |pp: &Vec<usize>, q: &Vec<usize>| maxx(q) - maxx(pp));
        for h in fc.holes.clone() {
            let mut hi = 0;
            for (i, &v) in h.iter().enumerate() {
                if xs[v][0] > xs[h[hi]][0] {
                    hi = i;
                }
            }
            let hv = h[hi];
            let mut cand: Vec<usize> = (0..poly.len()).collect();
            {
                let polyr = &poly;
                js_sort(&mut cand, &mut |&i: &usize, &j: &usize| {
                    let (a, b) = (xs[polyr[i]], xs[polyr[j]]);
                    let (ax_, ay_) = (a[0] - xs[hv][0], a[1] - xs[hv][1]);
                    let (bx_, by_) = (b[0] - xs[hv][0], b[1] - xs[hv][1]);
                    ax_ * ax_ + ay_ * ay_ - bx_ * bx_ - by_ * by_
                });
            }
            let mut oi = cand[0];
            let on_bridge = |a: P2, b: P2, w: P2| -> bool {
                let c = (b[0] - a[0]) * (w[1] - a[1]) - (b[1] - a[1]) * (w[0] - a[0]);
                let l2 = (b[0] - a[0]) * (b[0] - a[0]) + (b[1] - a[1]) * (b[1] - a[1]);
                if c * c > 1e-12 * l2 {
                    return false;
                }
                let t = ((w[0] - a[0]) * (b[0] - a[0]) + (w[1] - a[1]) * (b[1] - a[1])) / l2;
                t > 1e-9 && t < 1.0 - 1e-9
            };
            for &i in &cand {
                let mut clear = true;
                let rings: Vec<&Vec<usize>> = std::iter::once(&poly).chain(fc.holes.iter()).collect();
                for r in rings {
                    let mut k = 0;
                    while k < r.len() && clear {
                        if seg_cross(xs[poly[i]], xs[hv], xs[r[k]], xs[r[(k + 1) % r.len()]]) {
                            clear = false;
                        } else if r[k] != poly[i] && r[k] != hv && on_bridge(xs[poly[i]], xs[hv], xs[r[k]]) {
                            clear = false;
                        }
                        k += 1;
                    }
                    if !clear {
                        break;
                    }
                }
                if clear {
                    oi = i;
                    break;
                }
            }
            let mut np: Vec<usize> = poly[..=oi].to_vec();
            np.extend_from_slice(&h[hi..]);
            np.extend_from_slice(&h[..hi]);
            np.push(hv);
            np.push(poly[oi]);
            np.extend_from_slice(&poly[oi + 1..]);
            poly = np;
        }
        let mut idx = poly.clone();
        let cw = area(&idx) < 0.0;
        if cw {
            idx.reverse();
        }
        let emit = |out: &mut Vec<[usize; 3]>, a: usize, b: usize, c: usize| {
            out.push(if cw { [g[c], g[b], g[a]] } else { [g[a], g[b], g[c]] });
        };
        let mut guard = (idx.len() * idx.len() + 10) as i64;
        while idx.len() > 3 {
            let go = guard > 0;
            guard -= 1;
            if !go {
                break;
            }
            let mut cut: isize = -1;
            for tol in [EPS, 0.0] {
                let mut i = 0;
                while i < idx.len() && cut < 0 {
                    let nl = idx.len();
                    let (a, b, c) = (idx[(i + nl - 1) % nl], idx[i], idx[(i + 1) % nl]);
                    let (lab, lbc, lca) = (hyp(a, b), hyp(b, c), hyp(c, a));
                    if cr(a, b, c) / lca <= (if tol == 0.0 { 1e-12 } else { tol }) {
                        i += 1;
                        continue;
                    }
                    let mut ok = true;
                    for &w in &idx {
                        if w == a || w == b || w == c {
                            continue;
                        }
                        if cr(a, b, w) / lab > tol && cr(b, c, w) / lbc > tol && cr(c, a, w) / lca > -tol {
                            ok = false;
                            break;
                        }
                    }
                    if ok {
                        cut = i as isize;
                    }
                    i += 1;
                }
                if cut >= 0 {
                    break;
                }
            }
            if cut < 0 {
                break;
            }
            let cu = cut as usize;
            let nl = idx.len();
            emit(&mut out, idx[(cu + nl - 1) % nl], idx[cu], idx[(cu + 1) % nl]);
            idx.remove(cu);
        }
        if idx.len() == 3 {
            emit(&mut out, idx[0], idx[1], idx[2]);
        } else if idx.len() > 3 {
            let mut per = 0.0;
            for i in 0..idx.len() {
                let (pp, q) = (xs[idx[i]], xs[idx[(i + 1) % idx.len()]]);
                per += js_hypot2(q[0] - pp[0], q[1] - pp[1]);
            }
            if area(&idx).abs() > EPS * per {
                // застряли на настоящем куске: весь кусок заново earcut'ом
                // three (обход — как у исходного куска)
                let cont: Vec<P2> = poly.iter().map(|&i| xs[i]).collect();
                let fs = match triangulate_shape(&cont, &[]) {
                    Some(f) if !f.is_empty() => f,
                    _ => return Err(NeedJs), // JS бросит «could not triangulate»
                };
                out.truncate(face_start);
                let want = if area(&poly) >= 0.0 { 1.0 } else { -1.0 };
                for f in fs {
                    let (i0, i1, i2) = (poly[f[0]], poly[f[1]], poly[f[2]]);
                    let c2 = (xs[i1][0] - xs[i0][0]) * (xs[i2][1] - xs[i0][1]) - (xs[i1][1] - xs[i0][1]) * (xs[i2][0] - xs[i0][0]);
                    out.push(if c2 * want >= 0.0 { [g[i0], g[i1], g[i2]] } else { [g[i0], g[i2], g[i1]] });
                }
            } else {
                for i in 1..idx.len() - 1 {
                    emit(&mut out, idx[0], idx[i], idx[i + 1]);
                }
            }
        }
        if !fc.holes.is_empty() {
            let tri_a = |t: &[usize; 3]| {
                let (a, b, c) = (xs[lid[&t[0]]], xs[lid[&t[1]]], xs[lid[&t[2]]]);
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
            };
            let mut got = 0.0;
            for t in &out[face_start..] {
                got += tri_a(t);
            }
            let mut want = fc.a.abs();
            for h in &fc.holes {
                want -= area(h).abs();
            }
            if (got - want).abs() > 1e-9 + 1e-6 * fc.a.abs() {
                // наложение мостов — кусок заново earcut'ом three с отверстиями
                let v2 = |l: &Vec<usize>| -> Vec<P2> { l.iter().map(|&i| xs[i]).collect() };
                let hs: Vec<Vec<P2>> = fc.holes.iter().map(v2).collect();
                let Some(tri) = triangulate_shape(&v2(&fc.lp), &hs) else { return Err(NeedJs) };
                if !tri.is_empty() {
                    // как в JS: номера earcut — по контурам без повторной последней
                    // точки, а «all» — по исходным
                    let mut all = fc.lp.clone();
                    for h in &fc.holes {
                        all.extend_from_slice(h);
                    }
                    let sg = if area(&fc.lp) >= 0.0 { 1.0 } else { -1.0 };
                    out.truncate(face_start);
                    for f in tri {
                        let (Some(&i0), Some(&i1), Some(&i2)) = (all.get(f[0]), all.get(f[1]), all.get(f[2])) else { return Err(NeedJs) };
                        let c2 = (xs[i1][0] - xs[i0][0]) * (xs[i2][1] - xs[i0][1]) - (xs[i1][1] - xs[i0][1]) * (xs[i2][0] - xs[i0][0]);
                        out.push(if c2 * sg >= 0.0 { [g[i0], g[i1], g[i2]] } else { [g[i0], g[i2], g[i1]] });
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(c: [f64; 3], s: f64) -> Vec<f64> {
        let v = |x: f64, y: f64, z: f64| [c[0] + x * s, c[1] + y * s, c[2] + z * s];
        let q = [
            [v(0., 0., 0.), v(0., 1., 0.), v(1., 1., 0.), v(1., 0., 0.)],
            [v(0., 0., 1.), v(1., 0., 1.), v(1., 1., 1.), v(0., 1., 1.)],
            [v(0., 0., 0.), v(1., 0., 0.), v(1., 0., 1.), v(0., 0., 1.)],
            [v(0., 1., 0.), v(0., 1., 1.), v(1., 1., 1.), v(1., 1., 0.)],
            [v(0., 0., 0.), v(0., 0., 1.), v(0., 1., 1.), v(0., 1., 0.)],
            [v(1., 0., 0.), v(1., 1., 0.), v(1., 1., 1.), v(1., 0., 1.)],
        ];
        let mut out = Vec::new();
        for f in q {
            for t in [[0, 1, 2], [0, 2, 3]] {
                for i in t {
                    out.extend_from_slice(&f[i]);
                }
            }
        }
        out
    }
    fn vol(a: &[f32]) -> f64 {
        let mut v = 0.0;
        for t in a.chunks_exact(9) {
            let f = |i: usize| t[i] as f64;
            v += (f(0) * (f(4) * f(8) - f(5) * f(7)) - f(1) * (f(3) * f(8) - f(5) * f(6)) + f(2) * (f(3) * f(7) - f(4) * f(6))) / 6.0;
        }
        v
    }

    #[test]
    fn overlapping_cubes() {
        let a = cube([0., 0., 0.], 2.);
        let b = cube([1., 1., 1.], 2.);
        let u = mesh_boolean(&a, &b, Op::Union).unwrap();
        assert!((vol(&u) - 15.0).abs() < 1e-4, "{}", vol(&u));
        let s = mesh_boolean(&a, &b, Op::Subtract).unwrap();
        assert!((vol(&s) - 7.0).abs() < 1e-4, "{}", vol(&s));
        let i = mesh_boolean(&a, &b, Op::Intersect).unwrap();
        assert!((vol(&i) - 1.0).abs() < 1e-4, "{}", vol(&i));
    }

    #[test]
    fn disjoint_and_nested() {
        let a = cube([0., 0., 0.], 4.);
        let far = cube([10., 0., 0.], 1.);
        assert!((vol(&mesh_boolean(&a, &far, Op::Union).unwrap()) - 65.0).abs() < 1e-4);
        let inner = cube([1., 1., 1.], 1.);
        assert!((vol(&mesh_boolean(&a, &inner, Op::Subtract).unwrap()) - 63.0).abs() < 1e-4);
        assert!(mesh_boolean(&inner, &a, Op::Subtract).unwrap().is_empty());
    }

    /// модель из двух тел, резак накрывает второе целиком и не касается
    /// первого: второе тело уходит (раньше «A внутри B» решалось по первой
    /// оболочке A — второе оставалось, рез отвечал «nothing to cut»)
    #[test]
    fn tool_covers_a_separate_shell() {
        let mut a = cube([0., 0., 0.], 2.);
        a.extend(cube([10., 0., 0.], 2.));
        let tool = cube([9., -1., -1.], 4.);
        assert!((vol(&mesh_boolean(&a, &tool, Op::Subtract).unwrap()) - 8.0).abs() < 1e-4);
        assert!((vol(&mesh_boolean(&a, &tool, Op::Union).unwrap()) - 72.0).abs() < 1e-4);
        assert!((vol(&mesh_boolean(&a, &tool, Op::Intersect).unwrap()) - 8.0).abs() < 1e-4);
        // порядок: второе тело первым — то же самое
        let mut b = cube([10., 0., 0.], 2.);
        b.extend(cube([0., 0., 0.], 2.));
        assert!((vol(&mesh_boolean(&b, &tool, Op::Subtract).unwrap()) - 8.0).abs() < 1e-4);
    }

    #[test]
    fn sort_like_v8() {
        let mut v = vec![3, 1, 2, 5, 4, 1];
        js_sort(&mut v, &mut |a: &i32, b: &i32| (*a - *b) as f64);
        assert_eq!(v, vec![1, 1, 2, 3, 4, 5]);
        let mut w: Vec<i32> = (0..200).rev().collect();
        js_sort(&mut w, &mut |a: &i32, b: &i32| (*a - *b) as f64);
        assert!(w.windows(2).all(|p| p[0] <= p[1]));
    }
}
