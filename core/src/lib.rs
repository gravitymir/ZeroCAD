//! Ядро геометрии ZeroCAD на Rust (этап 2, README «Стратегия: ядро на Rust»).
//!
//! Функции повторяют `web/geom.js` бит в бит: те же ключи вершин, тот же
//! порядок перебора, те же пороги и та же арифметика в f64 (без FMA). Одна
//! сборка — WebAssembly для фонового потока (`geom-worker.js`, переключатель
//! `GEOM_RUST`), позже та же — нативно в сервере.
//!
//! Перенесено: `heal_t_junctions` (`healTJunctions`), `cleanup_mesh`
//! (`cleanupMesh`) и `heal_tj_loop` — цикл «чистка + Т-стыки до сходимости»,
//! который в geom.js повторяется в healAll, healCracks и фаске;
//! `split_mesh_by_chord` (`splitMeshByChord`, врезка линии) и `split_chords` —
//! пачка врезок за один вызов (контур текста, заживление перекрытий);
//! `tidy_slivers` (`tidySlivers`) — чистка щепок целиком, с замком линий.
//! `heal_coplanar_overlaps` (`healCoplanarOverlaps`) — заживление копланарных
//! перекрытий, обе фазы.
//! `weld_vertices` (`weldVertices`) и `collapse_collinear_vertices`
//! (`collapseCollinearVertices`) — сварка расщеплённых точек и вершины на прямых.
//! Хвост ремонта (`cracks.rs`): `weldOpenVertices`, `dropFlapSlivers`,
//! `closeSliverHoles`, `healCracks`, `removeInvertedShells` и `heal_all` —
//! весь `healAll` одним вызовом.
//! `text_carve` (`textCarveCore`) — врезка контура надписи с ремонтом.
//! `mesh_boolean` (`meshBoolean`) — точные булевы, вместе с запасным earcut
//! three (`earcut.rs`); `NeedJs` — только там, где JS бросил бы ошибку.
//! Ремонт после булевой (`afterbool.rs`): хвост `solidBoolMesh` и
//! `bevelRoundCore`.
//! `manifold_boolean` — булевы boolmesh (Manifold на Rust), `bool_auto` —
//! выбранный движок с запасным `mesh_boolean` (manifold_bool.rs).

mod afterbool;
pub use afterbool::{bevel_finish, drop_needle_fins, flip_folds, fold_gap, fold_kinds, folded_edge_count, repair_fold_pairs, resolve_degenerate, solid_bool_finish, tidy_after_bool};
mod boolean;
pub mod jsmath;
pub mod jspow;
pub use boolean::{mesh_boolean, NeedJs, Op};
mod manifold_bool;
pub use manifold_bool::{bool_auto, bool_engine, last_bool_engine, manifold_boolean, set_bool_engine};
mod chord;
pub use chord::js_hypot2;
mod earcut;
pub use earcut::triangulate_shape;
pub use chord::{split_chords, split_mesh_by_chord};
mod collinear;
mod cracks;
pub use cracks::{non_manifold_edge_count, boundary_loops, close_sliver_holes, drop_flap_slivers, heal_all, heal_cracks, open_edge_count, remove_inverted_shells, weld_open_vertices};
pub use collinear::{collapse_collinear_vertices, weld_vertices, Protect};
mod coplanar;
pub use coplanar::heal_coplanar_overlaps;
mod slivers;
mod text;
pub use text::text_carve;
pub use slivers::{collapse_short_edges, flip_needles, tidy_slivers, weld_tiny_edges, Lock};

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

/// Быстрый хэш для целочисленных ключей (как FxHash в rustc): SipHash
/// стандартной карты здесь съедал бы большую часть выигрыша.
#[derive(Default, Clone, Copy)]
pub struct Fx(u64);
impl Hasher for Fx {
    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        for &b in bytes {
            self.write_u64(b as u64);
        }
    }
    #[inline]
    fn write_u64(&mut self, i: u64) {
        self.0 = (self.0.rotate_left(5) ^ i).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    #[inline]
    fn write_i64(&mut self, i: i64) {
        self.write_u64(i as u64);
    }
    #[inline]
    fn write_u32(&mut self, i: u32) {
        self.write_u64(i as u64);
    }
    #[inline]
    fn write_usize(&mut self, i: usize) {
        self.write_u64(i as u64);
    }
    #[inline]
    fn finish(&self) -> u64 {
        self.0
    }
}
type FxMap<K, V> = HashMap<K, V, BuildHasherDefault<Fx>>;

/// Math.round из JS: ближайшее целое, половина — вверх (к +∞).
/// Знак нуля не повторён (Math.round(-0.4) в JS — минус ноль): здесь результат
/// всегда идёт в целое (ключи), а для координат — jsnum::js_round в сервере.
#[inline]
fn js_round(x: f64) -> f64 {
    let r = x.floor();
    if x - r >= 0.5 { r + 1.0 } else { r }
}

/// Ключ вершины, как `keyOf` в geom.js: координаты в микронах (QP = 1000).
/// -0 и 0 — один ключ, как у строки JS.
#[inline]
pub fn key_of(x: f64, y: f64, z: f64) -> (i64, i64, i64) {
    let k = |v: f64| js_round(v * 1000.0) as i64;
    (k(x), k(y), k(z))
}

/// Math.hypot из V8 (builtins/math.tq): деление на максимум и сумма Кэхэна —
/// иначе на границе допуска решения JS и Rust могли бы разойтись.
#[inline]
pub fn js_hypot3(a: f64, b: f64, c: f64) -> f64 {
    let (a, b, c) = (a.abs(), b.abs(), c.abs());
    let max = a.max(b).max(c);
    if max == f64::INFINITY {
        return f64::INFINITY;
    }
    if max.is_nan() || a.is_nan() || b.is_nan() || c.is_nan() {
        return f64::NAN;
    }
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    let mut comp = 0.0f64;
    for v in [a, b, c] {
        let n = v / max;
        let summand = n * n - comp;
        let prelim = sum + summand;
        comp = (prelim - sum) - summand;
        sum = prelim;
    }
    sum.sqrt() * max
}

/// `healTJunctions` из geom.js. Т-стыки после подрезки: цельное ребро с одной
/// стороны против двух кусков с другой — ребро делится по чужой вершине. За
/// вызов не больше 16 делений, порядок тот же: первое граничное ребро по
/// порядку треугольников, на нём — вершина, раньше всех встретившаяся в сетке.
///
/// Вход — треугольники по 9 чисел. `None` — делить нечего (сетка та же).
pub fn heal_t_junctions(pos: &[f32]) -> Option<Vec<f32>> {
    let n_t0 = pos.len() / 9;
    let mut buf: Vec<f32> = Vec::with_capacity(pos.len() + 16 * 18);
    buf.extend_from_slice(pos);
    buf.resize(pos.len() + 16 * 18, 0.0);
    let mut buf_len = pos.len();
    let mut tris: Vec<usize> = (0..n_t0).map(|t| t * 9).collect();

    let mut v_id: FxMap<(i64, i64, i64), u32> = FxMap::default();
    v_id.reserve(n_t0 * 2);
    let mut v_last: Vec<usize> = Vec::new();
    let mut v_first: Vec<u64> = Vec::new();
    let mut cid: Vec<u32> = vec![0; buf.len() / 3];
    for c in 0..n_t0 * 3 {
        let o = c * 3;
        let k = key_of(buf[o] as f64, buf[o + 1] as f64, buf[o + 2] as f64);
        let id = match v_id.get(&k) {
            Some(&id) => {
                v_last[id as usize] = o;
                id
            }
            None => {
                let id = v_last.len() as u32;
                v_id.insert(k, id);
                v_last.push(o);
                v_first.push(c as u64);
                id
            }
        };
        cid[c] = id;
    }
    drop(v_id);
    let n_v = v_last.len();
    // координаты вершины — по последнему вхождению
    let mut vx = vec![0f64; n_v * 3];
    for i in 0..n_v {
        let o = v_last[i];
        vx[i * 3] = buf[o] as f64;
        vx[i * 3 + 1] = buf[o + 1] as f64;
        vx[i * 3 + 2] = buf[o + 2] as f64;
    }
    let nv64 = n_v as u64;
    let ek = |i: u32, j: u32| -> u64 {
        let (i, j) = (i as u64, j as u64);
        if i < j { i * nv64 + j } else { j * nv64 + i }
    };
    let mut cnt: FxMap<u64, i32> = FxMap::default();
    cnt.reserve(n_t0 * 2);
    for t in 0..n_t0 {
        for e in 0..3 {
            *cnt.entry(ek(cid[t * 3 + e], cid[t * 3 + (e + 1) % 3])).or_insert(0) += 1;
        }
    }
    // корзины вершин, шаг H = 1 мм
    let mut grid: FxMap<(i64, i64, i64), Vec<u32>> = FxMap::default();
    for i in 0..n_v {
        let k = (vx[i * 3].floor() as i64, vx[i * 3 + 1].floor() as i64, vx[i * 3 + 2].floor() as i64);
        grid.entry(k).or_default().push(i as u32);
    }

    let mut splits = 0;
    let mut t = 0usize;
    let mut seen: Vec<u32> = vec![u32::MAX; n_v]; // метка «уже смотрели» = номер поиска
    let mut search = 0u32;
    while splits < 16 && t < tris.len() {
        let mut hit: Option<(usize, u32)> = None;
        while t < tris.len() {
            let o = tris[t];
            let c0 = o / 3;
            for e in 0..3 {
                let i1 = cid[c0 + e];
                let i2 = cid[c0 + (e + 1) % 3];
                if cnt.get(&ek(i1, i2)).copied() != Some(1) {
                    continue; // только граничные
                }
                let o1 = o + e * 3;
                let o2 = o + ((e + 1) % 3) * 3;
                let a = [buf[o1] as f64, buf[o1 + 1] as f64, buf[o1 + 2] as f64];
                let b = [buf[o2] as f64, buf[o2 + 1] as f64, buf[o2 + 2] as f64];
                search = search.wrapping_add(1);
                let v = cand_on(&a, &b, i1, i2, &vx, &v_first, &grid, &mut seen, search);
                if v >= 0 {
                    hit = Some((e, v as u32));
                    break;
                }
            }
            if hit.is_some() {
                break;
            }
            t += 1;
        }
        let Some((e, v)) = hit else { break };
        // делим треугольник по точке на ребре
        let o = tris[t];
        let c0 = o / 3;
        let (a, b, c) = (e, (e + 1) % 3, (e + 2) % 3);
        let (ia, ib, ic) = (cid[c0 + a], cid[c0 + b], cid[c0 + c]);
        let vc = |k: usize| [buf[o + k * 3], buf[o + k * 3 + 1], buf[o + k * 3 + 2]];
        let vv = [vx[v as usize * 3] as f32, vx[v as usize * 3 + 1] as f32, vx[v as usize * 3 + 2] as f32];
        let (va, vb, vcc) = (vc(a), vc(b), vc(c));
        let n1 = buf_len;
        let n2 = buf_len + 9;
        let vals = [va, vv, vcc, vv, vb, vcc];
        for (j, p) in vals.iter().enumerate() {
            buf[buf_len + j * 3..buf_len + j * 3 + 3].copy_from_slice(p);
        }
        buf_len += 18;
        cid[n1 / 3] = ia;
        cid[n1 / 3 + 1] = v;
        cid[n1 / 3 + 2] = ic;
        cid[n2 / 3] = v;
        cid[n2 / 3 + 1] = ib;
        cid[n2 / 3 + 2] = ic;
        for (x, y, d) in [
            (ia, ib, -1), (ib, ic, -1), (ic, ia, -1),
            (ia, v, 1), (v, ic, 1), (ic, ia, 1),
            (v, ib, 1), (ib, ic, 1), (ic, v, 1),
        ] {
            let k = ek(x, y);
            let n = cnt.get(&k).copied().unwrap_or(0) + d;
            if n != 0 { cnt.insert(k, n); } else { cnt.remove(&k); }
        }
        tris.splice(t..t + 1, [n1, n2]);
        splits += 1;
        // первое вхождение вершин в новом порядке
        v_first.fill(u64::MAX);
        let mut cc = 0u64;
        for &o in &tris {
            for j in 0..3 {
                let i = cid[o / 3 + j] as usize;
                if cc < v_first[i] { v_first[i] = cc; }
                cc += 1;
            }
        }
    }
    if splits == 0 {
        return None;
    }
    let mut out = Vec::with_capacity(tris.len() * 9);
    for &o in &tris {
        out.extend_from_slice(&buf[o..o + 9]);
    }
    Some(out)
}

/// `cleanupMesh` из geom.js: выбрасывает вырожденные треугольники (площадь
/// < 1e-6 или две вершины с одним ключом) и пары «тот же треугольник в
/// обратном обходе» (грань и её изнанка). `None` — выбрасывать нечего.
pub fn cleanup_mesh(pos: &[f32]) -> Option<Vec<f32>> {
    type K = (i64, i64, i64);
    let n_t = pos.len() / 9;
    let mut drop = vec![false; n_t];
    // группа — один и тот же набор трёх ключей; внутри — по порядку треугольников
    let mut groups: FxMap<[K; 3], Vec<(usize, [K; 3])>> = FxMap::default();
    groups.reserve(n_t);
    for t in 0..n_t {
        let o = t * 9;
        let p = |j: usize| pos[o + j] as f64;
        let k = [key_of(p(0), p(1), p(2)), key_of(p(3), p(4), p(5)), key_of(p(6), p(7), p(8))];
        let (ux, uy, uz) = (p(3) - p(0), p(4) - p(1), p(5) - p(2));
        let (vx, vy, vz) = (p(6) - p(0), p(7) - p(1), p(8) - p(2));
        let ar = js_hypot3(uy * vz - uz * vy, uz * vx - ux * vz, ux * vy - uy * vx);
        if ar < 1e-6 || k[0] == k[1] || k[1] == k[2] || k[0] == k[2] {
            drop[t] = true;
            continue;
        }
        let mut sk = k;
        sk.sort();
        groups.entry(sk).or_default().push((t, k));
    }
    // b — та же тройка, что a, в обратном обходе?
    let opposite = |a: &[K; 3], b: &[K; 3]| {
        let r = [b[2], b[1], b[0]];
        (0..3).any(|s| r[s] == a[0] && r[(s + 1) % 3] == a[1] && r[(s + 2) % 3] == a[2])
    };
    // треугольник — ровно в одной группе, поэтому порядок групп не важен
    for a in groups.values() {
        if a.len() < 2 {
            continue;
        }
        for i in 0..a.len() {
            if drop[a[i].0] {
                continue;
            }
            for j in i + 1..a.len() {
                if drop[a[j].0] {
                    continue;
                }
                if opposite(&a[i].1, &a[j].1) {
                    drop[a[i].0] = true;
                    drop[a[j].0] = true;
                    break;
                }
            }
        }
    }
    if !drop.iter().any(|&d| d) {
        return None;
    }
    let mut out = Vec::with_capacity(pos.len());
    for t in 0..n_t {
        if !drop[t] {
            out.extend_from_slice(&pos[t * 9..t * 9 + 9]);
        }
    }
    Some(out)
}

/// Цикл из geom.js: `for(i<max_iter){ len0; cleanupMesh(); healTJunctions();
/// if(длина та же) break; }` — целиком здесь, без копирования сетки туда и
/// обратно на каждом проходе. `None` — сетка не менялась.
pub fn heal_tj_loop(pos: &[f32], max_iter: usize) -> Option<Vec<f32>> {
    let mut cur: Option<Vec<f32>> = None;
    for _ in 0..max_iter {
        let now: &[f32] = cur.as_deref().unwrap_or(pos);
        let len0 = now.len();
        let mut next = cleanup_mesh(now);
        if let Some(v) = heal_t_junctions(next.as_deref().unwrap_or(now)) {
            next = Some(v);
        }
        if let Some(v) = next {
            cur = Some(v);
        }
        if cur.as_deref().unwrap_or(pos).len() == len0 {
            break;
        }
    }
    cur
}

/// Вершина на ребре AB (не его концы i1, i2): внутри отрезка (1e-3 от
/// концов) и не дальше 0.01 мм от него; из таких — раньше всех встреченная.
#[allow(clippy::too_many_arguments)]
fn cand_on(
    a: &[f64; 3], b: &[f64; 3], i1: u32, i2: u32,
    vx: &[f64], v_first: &[u64], grid: &FxMap<(i64, i64, i64), Vec<u32>>,
    seen: &mut [u32], search: u32,
) -> i64 {
    let abx = b[0] - a[0];
    let aby = b[1] - a[1];
    let abz = b[2] - a[2];
    let l2 = abx * abx + aby * aby + abz * abz;
    if l2 < 1e-9 {
        return -1;
    }
    const R: f64 = 0.011;
    let x0 = (a[0].min(b[0]) - R).floor() as i64;
    let x1 = (a[0].max(b[0]) + R).floor() as i64;
    let y0 = (a[1].min(b[1]) - R).floor() as i64;
    let y1 = (a[1].max(b[1]) + R).floor() as i64;
    let z0 = (a[2].min(b[2]) - R).floor() as i64;
    let z1 = (a[2].max(b[2]) + R).floor() as i64;
    let test = |i: u32| -> bool {
        if i == i1 || i == i2 {
            return false;
        }
        let i = i as usize;
        let (vx_, vy, vz) = (vx[i * 3], vx[i * 3 + 1], vx[i * 3 + 2]);
        let tp = ((vx_ - a[0]) * abx + (vy - a[1]) * aby + (vz - a[2]) * abz) / l2;
        if tp <= 1e-3 || tp >= 1.0 - 1e-3 {
            return false;
        }
        let qx = a[0] + abx * tp;
        let qy = a[1] + aby * tp;
        let qz = a[2] + abz * tp;
        js_hypot3(vx_ - qx, vy - qy, vz - qz) <= 0.01
    };
    let mut best: i64 = -1;
    let mut take = |i: u32| {
        if test(i) && (best < 0 || v_first[i as usize] < v_first[best as usize]) {
            best = i as i64;
        }
    };
    if (x1 - x0 + 1) * (y1 - y0 + 1) * (z1 - z0 + 1) > 4096 {
        for i in 0..vx.len() / 3 {
            take(i as u32);
        }
    } else {
        for x in x0..=x1 {
            for y in y0..=y1 {
                for z in z0..=z1 {
                    if let Some(l) = grid.get(&(x, y, z)) {
                        for &i in l {
                            if seen[i as usize] != search {
                                seen[i as usize] = search;
                                take(i);
                            }
                        }
                    }
                }
            }
        }
    }
    best
}

// ---------- вход-выход для WebAssembly ----------
// Без wasm-bindgen: поток кладёт треугольники в буфер zc_in(len), зовёт
// функцию и читает ответ из zc_out() длиной, которую она вернула (0 — сетка
// не изменилась). Память после вызова может вырасти — вид на неё JS
// пересоздаёт каждый раз.
#[cfg(target_arch = "wasm32")]
mod ffi {
    use std::cell::RefCell;
    thread_local! {
        static IN: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
        static OUT: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
        static SEG: RefCell<Vec<f64>> = const { RefCell::new(Vec::new()) };
        static STAT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }

    // второе число ответа (например, сколько вершин стянуто)
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_stat() -> usize {
        STAT.with(|c| c.get())
    }

    // SEG: [число отрезков, отрезки по 6, число линий, число точек, линии
    // по 6, точки по 3]
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_text_carve() -> usize {
        let (segs, lock) = SEG.with(|s| {
            let s = s.borrow();
            let ns = s[0] as usize;
            let segs: Vec<([f64; 3], [f64; 3])> =
                s[1..1 + ns * 6].chunks_exact(6).map(|c| ([c[0], c[1], c[2]], [c[3], c[4], c[5]])).collect();
            let r = &s[1 + ns * 6..];
            let (ng, na) = (r[0] as usize, r[1] as usize);
            let g = &r[2..2 + ng * 6];
            let a = &r[2 + ng * 6..2 + ng * 6 + na * 3];
            let lock = super::Lock::new(
                g.chunks_exact(6).map(|c| ([c[0], c[1], c[2]], [c[3], c[4], c[5]])).collect(),
                &a.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>(),
            );
            (segs, lock)
        });
        put(IN.with(|b| super::text_carve(&b.borrow(), &segs, &lock)))
    }

    // SEG: [число чисел A, A по 9 на треугольник, B]; op: 0 union, 1 subtract,
    // 2 intersect. zc_stat: 0 — готово (длина может быть 0), 1 — считать на JS
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_mesh_boolean(op: u32) -> usize {
        let r = SEG.with(|s| {
            let s = s.borrow();
            let na = s[0] as usize;
            let op = match op { 0 => super::Op::Union, 2 => super::Op::Intersect, _ => super::Op::Subtract };
            super::mesh_boolean(&s[1..1 + na], &s[1 + na..], op)
        });
        match r {
            Ok(v) => {
                STAT.with(|c| c.set(0));
                OUT.with(|o| *o.borrow_mut() = v);
                OUT.with(|o| o.borrow().len())
            }
            Err(_) => {
                STAT.with(|c| c.set(1));
                OUT.with(|o| o.borrow_mut().clear());
                0
            }
        }
    }

    // булева boolmesh (manifold_bool.rs), вход как у zc_mesh_boolean; zc_stat:
    // 0 — готово (длина может быть 0), 1 — вход не годится, считать exact
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_manifold_boolean(op: u32) -> usize {
        let r = SEG.with(|s| {
            let s = s.borrow();
            let na = s[0] as usize;
            let op = match op { 0 => super::Op::Union, 2 => super::Op::Intersect, _ => super::Op::Subtract };
            super::manifold_boolean(&s[1..1 + na], &s[1 + na..], op)
        });
        match r {
            Some(v) => {
                STAT.with(|c| c.set(0));
                OUT.with(|o| *o.borrow_mut() = v);
                OUT.with(|o| o.borrow().len())
            }
            None => {
                STAT.with(|c| c.set(1));
                OUT.with(|o| o.borrow_mut().clear());
                0
            }
        }
    }

    // для сверки с THREE.ShapeUtils.triangulateShape: SEG = [число контуров,
    // точек в каждом (первый — внешний), координаты x,y…]; ответ — номера
    // вершин (f32), zc_stat 1 — JS упал бы
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_triangulate_shape() -> usize {
        let r = SEG.with(|s| {
            let s = s.borrow();
            let nr = s[0] as usize;
            let mut at = 1 + nr;
            let mut rings: Vec<Vec<[f64; 2]>> = Vec::new();
            for k in 0..nr {
                let n = s[1 + k] as usize;
                rings.push(s[at..at + 2 * n].chunks_exact(2).map(|c| [c[0], c[1]]).collect());
                at += 2 * n;
            }
            super::triangulate_shape(&rings[0], &rings[1..])
        });
        match r {
            Some(t) => {
                STAT.with(|c| c.set(0));
                put(Some(t.iter().flatten().map(|&i| i as f32).collect()))
            }
            None => {
                STAT.with(|c| c.set(1));
                put(None)
            }
        }
    }

    // SEG — как у zc_tidy_slivers: [число линий, число точек, линии, точки]
    fn seg_guides() -> (super::Lock, super::Protect) {
        SEG.with(|s| {
            let s = s.borrow();
            let (ng, na) = (s[0] as usize, s[1] as usize);
            let g = &s[2..2 + ng * 6];
            let a = &s[2 + ng * 6..2 + ng * 6 + na * 3];
            let lock = super::Lock::new(
                g.chunks_exact(6).map(|c| ([c[0], c[1], c[2]], [c[3], c[4], c[5]])).collect(),
                &a.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>(),
            );
            let pts: Vec<[f64; 3]> = s[2..2 + ng * 6 + na * 3].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
            (lock, super::Protect::new(&pts))
        })
    }

    // хвост solidBoolMesh; ответ всегда сетка (может быть пустой), zc_stat 1 —
    // JS упал бы, считать на JS
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_solid_bool_finish() -> usize {
        let (lock, _) = seg_guides();
        match IN.with(|b| super::solid_bool_finish(&b.borrow(), &lock)) {
            Ok(v) => {
                STAT.with(|c| c.set(0));
                put(Some(v))
            }
            Err(_) => {
                STAT.with(|c| c.set(1));
                put(None)
            }
        }
    }

    // хвост bevelRoundCore для одного порядка рёбер; ответ всегда сетка
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_bevel_finish() -> usize {
        let (lock, prot) = seg_guides();
        put(Some(IN.with(|b| super::bevel_finish(&b.borrow(), &prot, &lock))))
    }

    // tidyAfterBool: SEG — как у zc_tidy_slivers; None — сетка та же
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_tidy_after_bool() -> usize {
        let (lock, _) = seg_guides();
        put(IN.with(|b| super::tidy_after_bool(&b.borrow(), &lock)))
    }

    // dropNeedleFins: None — плавников нет
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_drop_needle_fins() -> usize {
        put(IN.with(|b| super::drop_needle_fins(&b.borrow())))
    }

    // flipFolds: None — переворачивать нечего
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_flip_folds() -> usize {
        put(IN.with(|b| super::flip_folds(&b.borrow())))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_heal_cracks() -> usize {
        put(IN.with(|b| super::heal_cracks(&b.borrow())))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_heal_all() -> usize {
        put(IN.with(|b| super::heal_all(&b.borrow())))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_remove_inverted_shells() -> usize {
        put(IN.with(|b| super::remove_inverted_shells(&b.borrow())))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_weld_vertices(eps: f64) -> usize {
        put(IN.with(|b| super::weld_vertices(&b.borrow(), eps)))
    }

    // SEG — как у zc_tidy_slivers; защищены концы линий и точки
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_collapse_collinear() -> usize {
        let prot = SEG.with(|s| {
            let s = s.borrow();
            let (ng, na) = (s[0] as usize, s[1] as usize);
            let pts: Vec<[f64; 3]> = s[2..2 + ng * 6 + na * 3].chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
            super::Protect::new(&pts)
        });
        let (out, n) = IN.with(|b| super::collapse_collinear_vertices(&b.borrow(), &prot));
        STAT.with(|c| c.set(n));
        put(out)
    }

    // отрезки для zc_split_chords: по 7 чисел (A, B, режим), f64 — как у THREE
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_seg(len: usize) -> *mut f64 {
        SEG.with(|b| {
            let mut b = b.borrow_mut();
            b.clear();
            b.resize(len, 0.0);
            b.as_mut_ptr()
        })
    }

    // SEG: [число линий, число точек, линии по 6 чисел, точки по 3]
    #[unsafe(no_mangle)]
    pub extern "C" fn zc_tidy_slivers(max_len: f64) -> usize {
        let lock = SEG.with(|s| {
            let s = s.borrow();
            let (ng, na) = (s[0] as usize, s[1] as usize);
            let g = &s[2..2 + ng * 6];
            let a = &s[2 + ng * 6..2 + ng * 6 + na * 3];
            super::Lock::new(
                g.chunks_exact(6).map(|c| ([c[0], c[1], c[2]], [c[3], c[4], c[5]])).collect(),
                &a.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect::<Vec<_>>(),
            )
        });
        put(IN.with(|b| super::tidy_slivers(&b.borrow(), max_len, &lock)))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_heal_coplanar() -> usize {
        put(IN.with(|b| super::heal_coplanar_overlaps(&b.borrow())))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_split_chords() -> usize {
        put(IN.with(|b| SEG.with(|s| super::split_chords(&b.borrow(), &s.borrow()))))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_in(len: usize) -> *mut f32 {
        IN.with(|b| {
            let mut b = b.borrow_mut();
            b.clear();
            b.resize(len, 0.0);
            b.as_mut_ptr()
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_out() -> *const f32 {
        OUT.with(|b| b.borrow().as_ptr())
    }

    // ответ — в OUT, длина; 0 — сетка не изменилась
    fn put(r: Option<Vec<f32>>) -> usize {
        OUT.with(|o| {
            let mut o = o.borrow_mut();
            match r {
                Some(v) => { *o = v; o.len() }
                None => { o.clear(); 0 }
            }
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_heal_t_junctions() -> usize {
        put(IN.with(|b| super::heal_t_junctions(&b.borrow())))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_cleanup_mesh() -> usize {
        put(IN.with(|b| super::cleanup_mesh(&b.borrow())))
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn zc_heal_tj_loop(max_iter: usize) -> usize {
        put(IN.with(|b| super::heal_tj_loop(&b.borrow(), max_iter)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_round_ties_up() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(-0.4), 0.0);
        assert_eq!(key_of(-0.0001, 0.0, 0.0005), (0, 0, 1));
    }

    #[test]
    fn hypot_matches_plain_on_simple() {
        assert_eq!(js_hypot3(3.0, 4.0, 0.0), 5.0);
        assert_eq!(js_hypot3(0.0, 0.0, 0.0), 0.0);
    }

    /// Квадрат из двух треугольников, у одного из которых на ребре лежит
    /// вершина соседа (T-стык): ребро делится.
    #[test]
    fn splits_a_t_junction() {
        // большой треугольник (0,0)-(2,0)-(0,2); снизу ребро (0,0)-(2,0)
        // против двух кусков (0,0)-(1,0) и (1,0)-(2,0)
        let pos: Vec<f32> = vec![
            0., 0., 0., 2., 0., 0., 0., 2., 0., // большой
            1., 0., 0., 0., 0., 0., 1., -1., 0., // кусок 1 (навстречу)
            2., 0., 0., 1., 0., 0., 1., -1., 0., // кусок 2
        ];
        let out = heal_t_junctions(&pos).expect("должен делить");
        assert_eq!(out.len(), 4 * 9);
        // первые два треугольника — половинки большого
        assert_eq!(&out[0..9], &[0., 0., 0., 1., 0., 0., 0., 2., 0.]);
        assert_eq!(&out[9..18], &[1., 0., 0., 2., 0., 0., 0., 2., 0.]);
    }

    #[test]
    fn cleanup_drops_degenerate_and_inside_out_pairs() {
        let tri = [0f32, 0., 0., 1., 0., 0., 0., 1., 0.];
        let back = [0f32, 0., 0., 0., 1., 0., 1., 0., 0.];
        let flat = [0f32, 0., 0., 1., 0., 0., 2., 0., 0.];
        let keep = [5f32, 5., 5., 6., 5., 5., 5., 6., 5.];
        let pos: Vec<f32> = [tri, flat, back, keep].concat();
        assert_eq!(cleanup_mesh(&pos).unwrap(), keep.to_vec());
        assert!(cleanup_mesh(&keep).is_none());
    }

    #[test]
    fn clean_mesh_is_untouched() {
        let pos: Vec<f32> = vec![0., 0., 0., 1., 0., 0., 0., 1., 0.];
        assert!(heal_t_junctions(&pos).is_none());
    }
}
