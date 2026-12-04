//! `textCarveCore` из geom.js целиком, бит в бит: контур надписи врезается в
//! сетку хордами ('outline'), потом ремонт, перерез пропущенных углов букв и
//! заливка плоских дыр в 3–4 точки — всё одним вызовом.

use crate::cracks::{boundary_loops, heal_cracks, remove_inverted_shells};
use crate::slivers::bad_edges;
use crate::{cleanup_mesh, heal_coplanar_overlaps, heal_t_junctions, js_round, split_chords, tidy_slivers, FxMap, Lock};

type V3 = [f64; 3];

// шаг поверх текущей сетки: Some — заменить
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

// хорды для split_chords: по 7 чисел, режим 2 = 'outline'
fn chords(segs: &[(V3, V3)]) -> Vec<f64> {
    let mut s = Vec::with_capacity(segs.len() * 7);
    for (a, b) in segs {
        s.extend_from_slice(&[a[0], a[1], a[2], b[0], b[1], b[2], 2.0]);
    }
    s
}

fn repair(cur: &mut Vec<f32>, lock: &Lock) {
    for _ in 0..80 {
        let len0 = cur.len();
        step(cur, cleanup_mesh);
        step(cur, heal_coplanar_overlaps);
        step(cur, heal_t_junctions);
        if cur.len() == len0 {
            break;
        }
    }
    step(cur, heal_cracks);
    step(cur, remove_inverted_shells);
    step(cur, |p| tidy_slivers(p, 0.05, lock));
    // после чистки щепок могут остаться единичные швы — закрываем их
    if bad_edges(cur) > 0 {
        step(cur, cleanup_mesh);
        step(cur, heal_t_junctions);
        step(cur, heal_cracks);
        step(cur, remove_inverted_shells);
    }
}

// перерез отрезков, у которых в сетке нет конца (с допуском 0.002 мм)
fn recut_missing(cur: &mut Vec<f32>, segs: &[(V3, V3)]) -> bool {
    const Q: f64 = 0.002;
    let qk = |x: f64, y: f64, z: f64| (js_round(x / Q) as i64, js_round(y / Q) as i64, js_round(z / Q) as i64);
    let mut have: FxMap<(i64, i64, i64), ()> = FxMap::default();
    for p in cur.chunks_exact(3) {
        have.insert(qk(p[0] as f64, p[1] as f64, p[2] as f64), ());
    }
    let has = |p: V3| {
        let (x, y, z) = qk(p[0], p[1], p[2]);
        for a in -1..=1 {
            for b in -1..=1 {
                for c in -1..=1 {
                    if have.contains_key(&(x + a, y + b, z + c)) {
                        return true;
                    }
                }
            }
        }
        false
    };
    let miss: Vec<(V3, V3)> = segs.iter().filter(|(a, b)| !has(*a) || !has(*b)).copied().collect();
    step(cur, |p| split_chords(p, &chords(&miss)));
    !miss.is_empty()
}

#[inline]
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

// дырка в 3–4 точки, лежащая в одной плоскости, — заливается веером
fn fill_flat_holes(cur: &mut Vec<f32>) {
    let mut add: Vec<f32> = Vec::new();
    for l in boundary_loops(cur) {
        if l.len() > 4 {
            continue;
        }
        let (u, v) = (sub(l[1], l[0]), sub(l[2], l[0]));
        let mut nn = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let ln = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt();
        if ln < 1e-9 {
            continue;
        }
        let s = 1.0 / ln;
        nn = [nn[0] * s, nn[1] * s, nn[2] * s];
        if l.iter().any(|p| {
            let d = sub(*p, l[0]);
            (nn[0] * d[0] + nn[1] * d[1] + nn[2] * d[2]).abs() > 1e-3
        }) {
            continue;
        }
        for i in 1..l.len() - 1 {
            for p in [l[0], l[i], l[i + 1]] {
                add.extend_from_slice(&[p[0] as f32, p[1] as f32, p[2] as f32]);
            }
        }
    }
    if add.is_empty() {
        return;
    }
    cur.extend_from_slice(&add);
    step(cur, cleanup_mesh);
}

/// `textCarveCore(segs)`. `None` — сетка не изменилась.
pub fn text_carve(before: &[f32], segs: &[(V3, V3)], lock: &Lock) -> Option<Vec<f32>> {
    let bad_in = bad_edges(before);
    let mut cur = before.to_vec();
    step(&mut cur, |p| split_chords(p, &chords(segs)));
    repair(&mut cur, lock);
    for _ in 0..3 {
        let keep = cur.clone();
        let bad0 = bad_edges(&cur);
        if !recut_missing(&mut cur, segs) {
            break;
        }
        repair(&mut cur, lock);
        if bad_edges(&cur) > bad0 {
            fill_flat_holes(&mut cur);
        }
        if bad_edges(&cur) > bad0 {
            cur = keep;
            break;
        }
    }
    // Врезка контура тело рвать не должна: хорды его только дробят, объём
    // при этом не меняется вовсе. На FINAL, объединённом со своей копией
    // (`final --seed 2 --first 4`), врезка «ZC» в грань, часть которой ушла
    // внутрь материала второй копии, давала 107 открытых рёбер и +331 мм³ —
    // внутренний откат в цикле перереза такого не ловит, он сравнивает
    // с состоянием уже после первого реза. Хуже входа — не берём вовсе
    if bad_edges(&cur) > bad_in {
        return None;
    }
    // сравнение по битам: -0 и 0 в сетке JS — разные числа
    let same = cur.len() == before.len() && cur.iter().zip(before).all(|(a, b)| a.to_bits() == b.to_bits());
    if same { None } else { Some(cur) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::afterbool::folded_edge_count;
    use crate::slivers::volume;

    /// вход врезки «CLIFFORDS BAR» на плитке (tests/core/fixtures): сетка,
    /// отрезки контура; линии — они же. Формат: 4 × u64 (числа: сетка, отрезки,
    /// линии, концы), сетка f32, отрезки и линии по 6 × f64, концы по 3 × f64
    fn load(b: &[u8]) -> (Vec<f32>, Vec<(V3, V3)>) {
        let u = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap()) as usize;
        let (nb, ns) = (u(0), u(8));
        let mut o = 32;
        let before: Vec<f32> = (0..nb).map(|i| f32::from_le_bytes(b[o + i * 4..o + i * 4 + 4].try_into().unwrap())).collect();
        o += nb * 4;
        let f = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        let segs = (0..ns)
            .map(|i| {
                let q = o + i * 48;
                ([f(q), f(q + 8), f(q + 16)], [f(q + 24), f(q + 32), f(q + 40)])
            })
            .collect();
        (before, segs)
    }

    // углы букв, у которых в сетке нет вершины ближе 0.001 мм
    fn lost_corners(pos: &[f32], segs: &[(V3, V3)]) -> usize {
        let mut n = 0;
        for (a, b) in segs {
            for p in [a, b] {
                let near = pos.chunks_exact(3).any(|v| {
                    (v[2] as f64 - p[2]).abs() < 1e-3 && ((v[0] as f64 - p[0]).powi(2) + (v[1] as f64 - p[1]).powi(2)).sqrt() <= 0.001
                });
                if !near {
                    n += 1;
                }
            }
        }
        n
    }

    /// Чистка щепок после врезки держит углы букв и не оставляет загибов
    /// (было: 15 мм — 31 угол уехал до 0.03 мм и 12 загибов; 10 мм — 6 углов
    /// и 6 загибов)
    #[test]
    fn text_outline_keeps_corners_without_folds() {
        for b in [&include_bytes!("../../tests/core/fixtures/text_plate_15.bin")[..], &include_bytes!("../../tests/core/fixtures/text_plate_10.bin")[..]] {
            let (before, segs) = load(b);
            let lock = Lock::new(segs.clone(), &[]);
            let out = text_carve(&before, &segs, &lock).unwrap();
            assert_eq!(lost_corners(&out, &segs), 0);
            assert_eq!(folded_edge_count(&out), 0);
            assert_eq!(bad_edges(&out), 0);
            assert!((volume(&out) - volume(&before)).abs() < 0.01);
        }
    }
}
