//! Фаски и скругления для документа без вкладки (doc.rs), бит в бит с
//! app.js: контуры области грани (`chainLoops`), площадь контура по Ньюэллу,
//! точка в многоугольнике, профиль фаски/скругления, сечения кольцевого
//! инструмента (`zcBevelLoopsCSG`).

use crate::solids::{cross, dot, length, normalize, sub, V3};
use std::collections::{HashMap, HashSet};
use zc_core::key_of;

type K = (i64, i64, i64);

pub fn adds(a: V3, v: V3, s: f64) -> V3 {
    [a[0] + v[0] * s, a[1] + v[1] * s, a[2] + v[2] * s]
}
fn kp(arr: &[f32], o: usize) -> K {
    key_of(arr[o] as f64, arr[o + 1] as f64, arr[o + 2] as f64)
}
fn at(arr: &[f32], o: usize) -> V3 {
    [arr[o] as f64, arr[o + 1] as f64, arr[o + 2] as f64]
}

/// граничные рёбра треугольников, сцепленные в петли (chainLoops / начало
/// zcBevelLoopsCSG); filter(a, b) — какие граничные рёбра брать
pub fn chain_loops(tris: &[usize], arr: &[f32], filter: Option<&dyn Fn(V3, V3) -> bool>) -> Vec<Vec<V3>> {
    struct R {
        c: u32,
        ka: K,
        kb: K,
        a: V3,
        b: V3,
    }
    let mut idx: HashMap<(K, K), usize> = HashMap::new();
    let mut recs: Vec<R> = Vec::new();
    for &t in tris {
        for e in 0..3 {
            let (o1, o2) = (t * 9 + e * 3, t * 9 + ((e + 1) % 3) * 3);
            let (k1, k2) = (kp(arr, o1), kp(arr, o2));
            if k1 == k2 {
                continue;
            }
            let ek = if k1 < k2 { (k1, k2) } else { (k2, k1) };
            match idx.get(&ek) {
                Some(&i) => recs[i].c += 1,
                None => {
                    idx.insert(ek, recs.len());
                    recs.push(R { c: 1, ka: k1, kb: k2, a: at(arr, o1), b: at(arr, o2) });
                }
            }
        }
    }
    // Map.set: повтор ключа меняет значение, место ключа остаётся
    let mut order: Vec<K> = Vec::new();
    let mut next: HashMap<K, usize> = HashMap::new();
    for (i, r) in recs.iter().enumerate() {
        if r.c == 1 && filter.is_none_or(|f| f(r.a, r.b)) {
            if next.insert(r.ka, i).is_none() {
                order.push(r.ka);
            }
        }
    }
    let mut loops = Vec::new();
    let mut used: HashSet<K> = HashSet::new();
    for &k0 in &order {
        if used.contains(&k0) {
            continue;
        }
        let mut l = Vec::new();
        let mut k = k0;
        let mut guard = next.len() as i64 + 2;
        loop {
            let go = guard > 0;
            guard -= 1;
            if !go || used.contains(&k) {
                break;
            }
            let Some(&i) = next.get(&k) else { break };
            used.insert(k);
            l.push(recs[i].a);
            k = recs[i].kb;
        }
        if k == k0 && l.len() >= 3 {
            loops.push(l);
        }
    }
    loops
}

/// площадь петли со знаком вокруг n (формула Ньюэлла)
pub fn newell(l: &[V3], n: V3) -> f64 {
    let mut w = [0.0f64; 3];
    for i in 0..l.len() {
        let (p, q) = (l[i], l[(i + 1) % l.len()]);
        w[0] += (p[1] - q[1]) * (p[2] + q[2]);
        w[1] += (p[2] - q[2]) * (p[0] + q[0]);
        w[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    dot(w, n) / 2.0
}

pub fn in_poly(poly: &[[f64; 2]], p: [f64; 2]) -> bool {
    let (x, y) = (p[0], p[1]);
    let mut inside = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let ([xi, yi], [xj, yj]) = (poly[i], poly[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// профиль: кольцо k (0 — в стенке, segs — в грани) в точке контура
pub fn prof(p: V3, miter: V3, n: V3, size: f64, segs: usize, k: usize) -> V3 {
    let phi = k as f64 / segs as f64 * std::f64::consts::PI / 2.0;
    let (a, b) = if segs == 1 {
        (k as f64, 1.0 - k as f64)
    } else {
        (1.0 - zc_core::jsmath::js_cos(phi), 1.0 - zc_core::jsmath::js_sin(phi))
    };
    adds(adds(p, miter, a), n, -size * b)
}

/// точки на прямой (в допуске булевой) — прочь (simplify в zcBevelLoopsCSG)
pub fn simplify(l: &[V3]) -> Vec<V3> {
    let mut pts = l.to_vec();
    let mut changed = true;
    while changed && pts.len() > 3 {
        changed = false;
        let mut i = 0usize;
        while i < pts.len() && pts.len() > 3 {
            let m = pts.len();
            let (a, b, c) = (pts[(i + m - 1) % m], pts[i], pts[(i + 1) % m]);
            let ac = sub(c, a);
            let l2 = dot(ac, ac);
            let off = if l2 < 1e-12 { 0.0 } else { length(cross(sub(b, a), ac)) / l2.sqrt() };
            if off < 1e-5 {
                pts.remove(i);
                changed = true;
                continue;
            }
            i += 1;
        }
    }
    pts
}

/// расстояние от точки до отрезка
pub fn seg_dist(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    let t = if l2 < 1e-12 { 0.0 } else { 0f64.max(1f64.min(dot(sub(p, a), ab) / l2)) };
    length(sub(adds(a, ab, t), p))
}

/// кольцевой инструмент вдоль одного контура (zcBevelLoopsCSG, тело цикла
/// for(const P0 of pick)); Err — сообщение вкладки
pub fn ring_for_loop(p0: &[V3], n: V3, size: f64, segs: usize, e_up: f64, ring: &mut Vec<[V3; 3]>) -> Result<(), String> {
    let p = simplify(p0);
    let m = p.len();
    let far = |i: usize, step: i64| -> V3 {
        let mut j = i as i64;
        for _ in 1..m {
            j = (j + step + m as i64).rem_euclid(m as i64);
            if length(sub(p[j as usize], p[i])) >= 0.05 {
                return p[j as usize];
            }
        }
        p[((i as i64 + step + m as i64) % m as i64) as usize]
    };
    let mut miter = Vec::with_capacity(m);
    for i in 0..m {
        let ea = sub(p[i], far(i, -1));
        let eb = sub(far(i, 1), p[i]);
        if length(ea) < 1e-9 || length(eb) < 1e-9 {
            return Err("degenerate outline".into());
        }
        let a = cross(n, normalize(ea));
        let b = cross(n, normalize(eb));
        let bis = [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
        if length(bis) < 1e-6 {
            return Err("the outline turns back on itself".into());
        }
        let bis = normalize(bis);
        let c = dot(bis, a);
        if c < 0.35 {
            return Err("the outline has a corner sharper than 40° — too sharp to bevel".into());
        }
        let s = size / c;
        miter.push([bis[0] * s, bis[1] * s, bis[2] * s]);
    }
    let reversed = |f: &dyn Fn(usize) -> V3| -> bool {
        for i in 0..m {
            let j = (i + 1) % m;
            if length(sub(p[j], p[i])) < 0.05 {
                continue;
            }
            if dot(sub(f(j), f(i)), sub(p[j], p[i])) < 0.0 {
                return true;
            }
        }
        false
    };
    if reversed(&|i| [p[i][0] + miter[i][0], p[i][1] + miter[i][1], p[i][2] + miter[i][2]]) {
        return Err(format!("size {} mm is bigger than the rounded corners of the outline", crate::agent::Json::Num(size).dump()));
    }
    let mut e_out = 0.5f64.min(size * 0.5);
    let (pr, mr) = (&p, &miter);
    let back = |e: f64| move |i: usize| adds(pr[i], mr[i], -e / size);
    let mut g = 0;
    while g < 4 && reversed(&back(e_out)) {
        e_out /= 2.0;
        g += 1;
    }
    if e_out < 0.1 || reversed(&back(e_out)) {
        return Err("the hole is too small to bevel".into());
    }
    let (dc, dr) = (0.05, 0.002);
    let sec = |i: usize| -> Vec<V3> {
        let mut s: Vec<V3> = (0..=segs).map(|k| prof(p[i], miter[i], n, size, segs, k)).collect();
        let mh = normalize(miter[i]);
        if segs == 1 {
            let dir = normalize(sub(s[1], s[0]));
            s[0] = adds(s[0], dir, -dc);
            s[1] = adds(s[1], dir, dc);
        } else {
            s[0] = adds(s[0], mh, -dr);
            s[segs] = adds(s[segs], n, dr);
        }
        let o = adds(p[i], miter[i], -e_out / size);
        s.push(adds(s[segs], n, e_up));
        s.push(adds(o, n, e_up));
        s.push(adds(o, n, -size - dc));
        s
    };
    let secs: Vec<Vec<V3>> = (0..m).map(sec).collect();
    for i in 0..m {
        let (a, b) = (&secs[i], &secs[(i + 1) % m]);
        let s = a.len();
        for j in 0..s {
            let jj = (j + 1) % s;
            ring.push([a[j], a[jj], b[jj]]);
            ring.push([a[j], b[jj], b[j]]);
        }
    }
    Ok(())
}
