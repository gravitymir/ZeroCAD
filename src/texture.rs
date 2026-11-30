//! Текстура по поверхности (texture_surface) для документа без вкладки —
//! бит в бит с app.js (`zcTextureSurface`, `TEXTURES`, `texHash`…): дробление
//! по длинному ребру с замыканием, перевороты Делоне в плоских парах,
//! слияние совпавших вершин, сглаженные нормали, маски и плавный переход у
//! границы, проекции и сдвиг вершин по нормали. Текстура из картинки
//! (декодирует браузер) — только во вкладке.
use crate::agent::Json;
use crate::jsnum::num;
use crate::solids::{cross, dot, normalize, sub, V3};
use std::collections::HashMap;
use zc_core::jsmath::{js_atan2, js_cos, js_sin};
use zc_core::jspow::js_pow_int;
use zc_core::{js_hypot2, js_hypot3, key_of};

const PI: f64 = std::f64::consts::PI;
const K: u64 = 4194304;

fn mn(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if b < a { b } else { a }
}
fn mx(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if b > a { b } else { a }
}
/// ToInt32
fn i32_of(x: f64) -> i32 {
    if !x.is_finite() {
        return 0;
    }
    (x.trunc().rem_euclid(4294967296.0) as u64 as u32) as i32
}

/// texHash(i, j, s)
fn tex_hash(i: f64, j: f64, s: f64) -> f64 {
    let a = i32_of(i).wrapping_mul(374761393) as f64 + i32_of(j).wrapping_mul(668265263) as f64 + i32_of(s).wrapping_mul(1442695041) as f64;
    let mut h = i32_of(a);
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1274126177);
    ((h ^ ((h as u32) >> 16) as i32) as u32) as f64 / 4294967296.0
}
fn tex_noise(x: f64, y: f64, s: f64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let (fx, fy) = (x - i, y - j);
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let (a, b, c, d) = (tex_hash(i, j, s), tex_hash(i + 1.0, j, s), tex_hash(i, j + 1.0, s), tex_hash(i + 1.0, j + 1.0, s));
    a + (b - a) * u + (c - a) * v + (a - b - c + d) * u * v
}
fn tex_fbm(x: f64, y: f64, s: f64) -> f64 {
    let (mut v, mut amp, mut f, mut n) = (0.0, 0.5, 1.0, 0.0);
    for k in 0..5 {
        v += amp * tex_noise(x * f, y * f, s + k as f64 * 17.0);
        n += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    v / n
}
fn tex_smooth(t: f64) -> f64 {
    let t = mx(0.0, mn(1.0, t));
    t * t * (3.0 - 2.0 * t)
}
fn tex_tri(t: f64) -> f64 {
    1.0 - (2.0 * (t + 0.5 - (t + 0.5).floor()) - 1.0).abs()
}

pub const KINDS: [&str; 6] = ["noise", "voronoi", "hex", "knurl", "brick", "wood"];

/// TEXTURES[kind](u, v, s): 0…1
fn sample(kind: &str, u: f64, v: f64, s: f64) -> f64 {
    match kind {
        "noise" => tex_fbm(u * 1.5, v * 1.5, s),
        "voronoi" => {
            let (i, j) = (u.floor(), v.floor());
            let (mut d1, mut d2) = (9.0, 9.0);
            for di in -1..=1 {
                for dj in -1..=1 {
                    let (ci, cj) = (i + di as f64, j + dj as f64);
                    let d = js_hypot2(u - ci - tex_hash(ci, cj, s), v - cj - tex_hash(ci, cj, s + 101.0));
                    if d < d1 {
                        d2 = d1;
                        d1 = d;
                    } else if d < d2 {
                        d2 = d;
                    }
                }
            }
            tex_smooth((d2 - d1) / 0.2)
        }
        "hex" => {
            let hy = 3f64.sqrt() / 2.0;
            let j0 = crate::jsnum::js_round(v / hy) as i64;
            let mut best = 9.0;
            for j in j0 - 1..=j0 + 1 {
                let off = if j & 1 == 1 { 0.5 } else { 0.0 };
                let i0 = crate::jsnum::js_round(u - off) as i64;
                for i in i0 - 1..=i0 + 1 {
                    let x = u - (i as f64 + off);
                    let y = v - j as f64 * hy;
                    let d = mx(mx(x.abs(), (x / 2.0 + y * hy).abs()), (x / 2.0 - y * hy).abs());
                    best = mn(best, d);
                }
            }
            tex_smooth((0.5 - best) / 0.08)
        }
        "knurl" => mn(tex_tri(u + v), tex_tri(u - v)),
        "brick" => {
            let row = (v * 2.0).floor();
            let uu = u + if (row as i64) & 1 == 1 { 0.5 } else { 0.0 };
            let fx = uu - uu.floor();
            let fy = v * 2.0 - row;
            let d = mn(mn(fx, 1.0 - fx), mn(fy, 1.0 - fy) * 0.5);
            tex_smooth((d - 0.025) / 0.04)
        }
        _ => {
            let w = v * 4.0 + 1.2 * tex_fbm(u * 0.25, v * 0.6, s);
            0.55 + 0.35 * js_cos(2.0 * PI * w) + 0.1 * tex_fbm(u * 4.0, v * 8.0, s + 7.0)
        }
    }
}

fn truthy(v: Option<&Json>) -> bool {
    crate::jsnum::truthy(v)
}
fn null(a: &Json, k: &str) -> bool {
    matches!(a.get(k), None | Some(Json::Null))
}
/// +x || 0
fn num0(v: Option<&Json>) -> f64 {
    let x = num(v);
    if x.is_nan() || x == 0.0 { 0.0 } else { x }
}
fn v3(a: &Json, k: &str) -> Result<V3, String> {
    match a.get(k) {
        Some(Json::Arr(v)) if v.len() == 3 && v.iter().all(|x| num(Some(x)).is_finite()) => Ok([num(v.first()), num(v.get(1)), num(v.get(2))]),
        _ => Err(format!("{k} must be [x, y, z] in mm")),
    }
}

/// Результат: новая сетка и поля ответа (до zcSummary)
pub struct Out {
    pub mesh: Vec<f32>,
    pub info: Vec<(&'static str, Json)>,
}

/// zcTextureSurface(a) на сетке pos
pub fn texture_surface(pos: &[f32], a: &Json) -> Result<Out, String> {
    let kind = match a.get("texture") {
        None | Some(Json::Null) => "voronoi".to_string(),
        Some(Json::Str(s)) => s.clone(),
        Some(Json::Num(n)) => crate::export::js_num_str(*n),
        Some(x) => x.dump(),
    };
    if kind == "image" {
        return Err("texture image needs the editor open in a browser (the browser decodes the picture); procedural textures work without it".into());
    }
    if !KINDS.contains(&kind.as_str()) {
        return Err(format!("texture must be one of {}, image", KINDS.join(", ")));
    }
    let seed = if null(a, "seed") { 1.0 } else { crate::jsnum::js_round(num(a.get("seed"))) };
    let depth = num(a.get("depth"));
    if !depth.is_finite() || depth == 0.0 || depth.abs() > 20.0 {
        return Err("depth: mm, + out of the surface, − into it (|depth| ≤ 20)".into());
    }
    let res = if null(a, "resolution") { 0.6 } else { num(a.get("resolution")) };
    if !(res >= 0.1 && res <= 10.0) {
        return Err("resolution must be 0.1…10 mm".into());
    }
    let size_u = if !null(a, "size_u") { num(a.get("size_u")) } else if !null(a, "size") { num(a.get("size")) } else { 6.0 };
    let size_v = if !null(a, "size_v") { num(a.get("size_v")) } else { size_u };
    if !(size_u > 0.2 && size_v > 0.2) {
        return Err("size must be more than 0.2 mm".into());
    }
    let proj = match a.get("projection") {
        None | Some(Json::Null) => "triplanar".to_string(),
        Some(Json::Str(s)) => s.clone(),
        Some(x) => x.dump(),
    };
    const PROJ: [&str; 7] = ["triplanar", "cubic", "cylindrical", "spherical", "planar_xy", "planar_xz", "planar_yz"];
    if !PROJ.contains(&proj.as_str()) {
        return Err(format!("projection must be one of {}", PROJ.join(", ")));
    }
    let rot = num0(a.get("rotation")) * PI / 180.0;
    let (cr, sr) = (js_cos(rot), js_sin(rot));
    let (off_u, off_v) = (num0(a.get("offset_u")), num0(a.get("offset_v")));
    let (invert, symmetric) = (truthy(a.get("invert")), truthy(a.get("symmetric")));
    let trans = if null(a, "transition") { 1.0 } else { mx(0.0, num(a.get("transition"))) };
    let (mask_bottom, mask_top) = (num0(a.get("mask_bottom_deg")), num0(a.get("mask_top_deg")));
    let max_tris = crate::jsnum::js_round({
        let m = num(a.get("max_triangles"));
        if m.is_nan() || m == 0.0 { 3e6 } else { m }
    });

    // индексированная сетка
    let nt0 = pos.len() / 9;
    let mut vv: Vec<f64> = Vec::new();
    let mut key2v: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut tt: Vec<[usize; 3]> = Vec::new();
    for t in 0..nt0 {
        let mut tri = [0usize; 3];
        for j in 0..3 {
            let o = t * 9 + j * 3;
            let k = key_of(pos[o] as f64, pos[o + 1] as f64, pos[o + 2] as f64);
            let id = *key2v.entry(k).or_insert_with(|| {
                vv.extend_from_slice(&[pos[o] as f64, pos[o + 1] as f64, pos[o + 2] as f64]);
                vv.len() / 3 - 1
            });
            tri[j] = id;
        }
        if tri[0] != tri[1] && tri[1] != tri[2] && tri[0] != tri[2] {
            tt.push(tri);
        }
    }
    let mut region = vec![1u8; tt.len()];
    if !null(a, "point") {
        let sel = crate::pattern::smooth_region_at(pos, v3(a, "point")?)?;
        region.iter_mut().for_each(|r| *r = 0);
        let mut ti = 0;
        for t in 0..nt0 {
            let o = t * 9;
            let ks: Vec<usize> = (0..3).map(|j| key2v[&key_of(pos[o + j * 3] as f64, pos[o + j * 3 + 1] as f64, pos[o + j * 3 + 2] as f64)]).collect();
            if ks[0] == ks[1] || ks[1] == ks[2] || ks[0] == ks[2] {
                continue;
            }
            if sel.contains(&t) {
                region[ti] = 1;
            }
            ti += 1;
        }
    }
    let p3 = |vv: &[f64], i: usize| [vv[i * 3], vv[i * 3 + 1], vv[i * 3 + 2]];
    let face_n = |vv: &[f64], tri: &[usize; 3]| {
        let (p, q, r) = (p3(vv, tri[0]), p3(vv, tri[1]), p3(vv, tri[2]));
        cross(sub(q, p), sub(r, p))
    };
    if mask_bottom > 0.0 || mask_top > 0.0 {
        let cb = js_cos(mask_bottom * PI / 180.0);
        let ct = js_cos(mask_top * PI / 180.0);
        for (i, tri) in tt.iter().enumerate() {
            let n = normalize(face_n(&vv, tri));
            if (mask_bottom > 0.0 && -n[2] >= cb) || (mask_top > 0.0 && n[2] >= ct) {
                region[i] = 0;
            }
        }
    }
    if !region.iter().any(|&x| x != 0) {
        return Err("nothing to texture: the mask leaves no faces".into());
    }
    let ek = |p: usize, q: usize| if p < q { p as u64 * K + q as u64 } else { q as u64 * K + p as u64 };
    let len = |vv: &[f64], p: usize, q: usize| js_hypot3(vv[p * 3] - vv[q * 3], vv[p * 3 + 1] - vv[q * 3 + 1], vv[p * 3 + 2] - vv[q * 3 + 2]);
    let mut tris = tt;
    let mut reg = region;

    // перевороты Делоне в плоских парах области
    let delaunay = |tris: &mut Vec<[usize; 3]>, reg: &[u8], vv: &[f64], max_passes: usize| {
        let nrm = |tri: &[usize; 3]| {
            let (p, q, r) = (p3(vv, tri[0]), p3(vv, tri[1]), p3(vv, tri[2]));
            cross(sub(q, p), sub(r, p))
        };
        let ang_at = |c: usize, a: usize, b: usize| {
            let u = sub(p3(vv, a), p3(vv, c));
            let w = sub(p3(vv, b), p3(vv, c));
            let cw = cross(u, w);
            js_atan2(js_hypot3(cw[0], cw[1], cw[2]), dot(u, w))
        };
        for _ in 0..max_passes {
            let mut half: HashMap<u64, usize> = HashMap::new();
            for (i, tri) in tris.iter().enumerate() {
                if reg[i] != 0 {
                    for e in 0..3 {
                        half.insert(tri[e] as u64 * K + tri[(e + 1) % 3] as u64, i);
                    }
                }
            }
            let mut used = vec![false; tris.len()];
            let mut flips = 0;
            for t in 0..tris.len() {
                if reg[t] == 0 || used[t] {
                    continue;
                }
                for e in 0..3 {
                    let tri = tris[t];
                    let (a0, b0, c0) = (tri[e], tri[(e + 1) % 3], tri[(e + 2) % 3]);
                    let Some(&u) = half.get(&(b0 as u64 * K + a0 as u64)) else { continue };
                    if used[u] {
                        continue;
                    }
                    let tu = tris[u];
                    let Some(&d0) = tu.iter().find(|&&x| x != a0 && x != b0) else { continue };
                    let (n1, n2) = (nrm(&tri), nrm(&tu));
                    let (l1, l2) = (js_hypot3(n1[0], n1[1], n1[2]), js_hypot3(n2[0], n2[1], n2[2]));
                    if !(l1 > 1e-12 && l2 > 1e-12) || dot(n1, n2) / (l1 * l2) < 0.99999 {
                        continue;
                    }
                    if ang_at(c0, a0, b0) + ang_at(d0, b0, a0) <= PI + 1e-9 {
                        continue;
                    }
                    if half.contains_key(&(c0 as u64 * K + d0 as u64)) || half.contains_key(&(d0 as u64 * K + c0 as u64)) {
                        continue;
                    }
                    let (t1, t2) = ([c0, a0, d0], [d0, b0, c0]);
                    let (m1, m2) = (nrm(&t1), nrm(&t2));
                    if dot(m1, n1) <= 0.0 || dot(m2, n1) <= 0.0 {
                        continue;
                    }
                    tris[t] = t1;
                    tris[u] = t2;
                    used[t] = true;
                    used[u] = true;
                    flips += 1;
                    half.remove(&(a0 as u64 * K + b0 as u64));
                    half.remove(&(b0 as u64 * K + a0 as u64));
                    for (q, tr) in [(t, t1), (u, t2)] {
                        for k in 0..3 {
                            half.insert(tr[k] as u64 * K + tr[(k + 1) % 3] as u64, q);
                        }
                    }
                    break;
                }
            }
            if flips == 0 {
                break;
            }
        }
    };
    for _pass in 0..200 {
        let mut split: HashMap<u64, i64> = HashMap::new();
        let mut split_order: Vec<u64> = Vec::new();
        for (i, tri) in tris.iter().enumerate() {
            if reg[i] == 0 {
                continue;
            }
            let (mut be, mut bl) = (-1i64, res);
            for e in 0..3 {
                let l = len(&vv, tri[e], tri[(e + 1) % 3]);
                if l > bl {
                    bl = l;
                    be = e as i64;
                }
            }
            if be >= 0 {
                let be = be as usize;
                let k = ek(tri[be], tri[(be + 1) % 3]);
                if split.insert(k, -1).is_none() {
                    split_order.push(k);
                }
            }
        }
        if split.is_empty() {
            break;
        }
        let longest = |vv: &[f64], tri: &[usize; 3]| {
            let (mut be, mut bl) = (0usize, -1.0);
            for e in 0..3 {
                let l = len(vv, tri[e], tri[(e + 1) % 3]);
                if l > bl {
                    bl = l;
                    be = e;
                }
            }
            be
        };
        {
            let mut by_edge: HashMap<u64, Vec<usize>> = HashMap::new();
            for (i, tri) in tris.iter().enumerate() {
                for e in 0..3 {
                    by_edge.entry(ek(tri[e], tri[(e + 1) % 3])).or_default().push(i);
                }
            }
            let mut queue: Vec<usize> = Vec::new();
            for k in &split_order {
                if let Some(l) = by_edge.get(k) {
                    queue.extend_from_slice(l);
                }
            }
            while let Some(t) = queue.pop() {
                let tri = tris[t];
                let be = longest(&vv, &tri);
                let k = ek(tri[be], tri[(be + 1) % 3]);
                if split.contains_key(&k) {
                    continue;
                }
                split.insert(k, -1);
                if let Some(l) = by_edge.get(&k) {
                    queue.extend_from_slice(l);
                }
            }
        }
        let mid = |split: &mut HashMap<u64, i64>, vv: &mut Vec<f64>, p: usize, q: usize| -> i64 {
            let k = ek(p, q);
            let Some(&m) = split.get(&k) else { return -1 };
            if m >= 0 {
                return m;
            }
            let m = (vv.len() / 3) as i64;
            let (x, y, z) = ((vv[p * 3] + vv[q * 3]) / 2.0, (vv[p * 3 + 1] + vv[q * 3 + 1]) / 2.0, (vv[p * 3 + 2] + vv[q * 3 + 2]) / 2.0);
            vv.extend_from_slice(&[x, y, z]);
            split.insert(k, m);
            m
        };
        let (mut nt, mut nr): (Vec<[usize; 3]>, Vec<u8>) = (Vec::new(), Vec::new());
        for (i, tri) in tris.iter().enumerate() {
            let r = reg[i];
            let any = (0..3).any(|e| split.contains_key(&ek(tri[e], tri[(e + 1) % 3])));
            if !any {
                nt.push(*tri);
                nr.push(r);
                continue;
            }
            let be = longest(&vv, tri);
            let (a0, b0, c0) = (tri[be], tri[(be + 1) % 3], tri[(be + 2) % 3]);
            let m_l = mid(&mut split, &mut vv, a0, b0) as usize;
            let m_bc = mid(&mut split, &mut vv, b0, c0);
            let m_ca = mid(&mut split, &mut vv, c0, a0);
            if m_ca >= 0 {
                let m_ca = m_ca as usize;
                nt.push([a0, m_l, m_ca]);
                nt.push([m_ca, m_l, c0]);
                nr.extend([r, r]);
            } else {
                nt.push([a0, m_l, c0]);
                nr.push(r);
            }
            if m_bc >= 0 {
                let m_bc = m_bc as usize;
                nt.push([m_l, b0, m_bc]);
                nt.push([m_l, m_bc, c0]);
                nr.extend([r, r]);
            } else {
                nt.push([m_l, b0, c0]);
                nr.push(r);
            }
        }
        tris = nt;
        reg = nr;
        delaunay(&mut tris, &reg, &vv, 3);
        if tris.len() as f64 > max_tris {
            return Err(format!("too many triangles ({}) — raise resolution (now {} mm) or mask more", tris.len(), crate::export::js_num_str(res)));
        }
    }
    delaunay(&mut tris, &reg, &vv, 30);
    // вершины в одной точке — одна вершина
    {
        let mut by_key: HashMap<(i64, i64, i64), usize> = HashMap::new();
        let nv = vv.len() / 3;
        let mut remap = vec![0usize; nv];
        for v in 0..nv {
            let k = key_of(vv[v * 3], vv[v * 3 + 1], vv[v * 3 + 2]);
            remap[v] = *by_key.entry(k).or_insert(v);
        }
        let (mut nt, mut nr) = (Vec::new(), Vec::new());
        for (i, tri) in tris.iter().enumerate() {
            let t = tri.map(|v| remap[v]);
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                nt.push(t);
                nr.push(reg[i]);
            }
        }
        tris = nt;
        reg = nr;
    }
    let nv = vv.len() / 3;
    let mut nn = vec![0.0f64; nv * 3];
    let (mut in_reg, mut out_reg) = (vec![false; nv], vec![false; nv]);
    for (i, tri) in tris.iter().enumerate() {
        let n = face_n(&vv, tri);
        for &v in tri {
            nn[v * 3] += n[0];
            nn[v * 3 + 1] += n[1];
            nn[v * 3 + 2] += n[2];
            if reg[i] != 0 {
                in_reg[v] = true;
            } else {
                out_reg[v] = true;
            }
        }
    }
    let len_or1 = |x: f64, y: f64, z: f64| {
        let l = js_hypot3(x, y, z);
        if l == 0.0 || l.is_nan() { 1.0 } else { l }
    };
    for v in 0..nv {
        let l = len_or1(nn[v * 3], nn[v * 3 + 1], nn[v * 3 + 2]);
        nn[v * 3] /= l;
        nn[v * 3 + 1] /= l;
        nn[v * 3 + 2] /= l;
    }
    let c30 = js_cos(30.0 * PI / 180.0);
    {
        let mut nb: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for tri in &tris {
            for e in 0..3 {
                let (p, q) = (tri[e], tri[(e + 1) % 3]);
                nb[p].push(q);
                nb[q].push(p);
            }
        }
        let n0 = nn.clone();
        for _ in 0..8 {
            let m = nn.clone();
            for v in 0..nv {
                if !in_reg[v] || nb[v].is_empty() {
                    continue;
                }
                let (mut x, mut y, mut z) = (m[v * 3], m[v * 3 + 1], m[v * 3 + 2]);
                for &u in &nb[v] {
                    if n0[v * 3] * n0[u * 3] + n0[v * 3 + 1] * n0[u * 3 + 1] + n0[v * 3 + 2] * n0[u * 3 + 2] < c30 {
                        continue;
                    }
                    x += m[u * 3];
                    y += m[u * 3 + 1];
                    z += m[u * 3 + 2];
                }
                let l = len_or1(x, y, z);
                nn[v * 3] = x / l;
                nn[v * 3 + 1] = y / l;
                nn[v * 3 + 2] = z / l;
            }
        }
    }
    let mut w: Vec<f64> = (0..nv).map(|v| if in_reg[v] && !out_reg[v] { 1.0 } else { 0.0 }).collect();
    let mut sharp = vec![false; nv];
    {
        let fnr: Vec<V3> = tris.iter().map(|t| normalize(face_n(&vv, t))).collect();
        let mut he: HashMap<u64, usize> = HashMap::new();
        for (i, tri) in tris.iter().enumerate() {
            for e in 0..3 {
                he.insert(tri[e] as u64 * K + tri[(e + 1) % 3] as u64, i);
            }
        }
        for (i, tri) in tris.iter().enumerate() {
            for e in 0..3 {
                let (p, q) = (tri[e], tri[(e + 1) % 3]);
                if let Some(&j) = he.get(&(q as u64 * K + p as u64)) {
                    if dot(fnr[i], fnr[j]) < c30 {
                        sharp[p] = true;
                        sharp[q] = true;
                    }
                }
            }
        }
        for v in 0..nv {
            if sharp[v] {
                w[v] = 0.0;
            }
        }
    }
    if trans > 0.0 {
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nv];
        for tri in &tris {
            for e in 0..3 {
                let (p, q) = (tri[e], tri[(e + 1) % 3]);
                adj[p].push(q);
                adj[q].push(p);
            }
        }
        let mut dd = vec![f64::INFINITY; nv];
        let mut queue: Vec<usize> = Vec::new();
        for v in 0..nv {
            if in_reg[v] && (out_reg[v] || sharp[v]) {
                dd[v] = 0.0;
                queue.push(v);
            }
        }
        let mut head = 0;
        while head < queue.len() {
            let p = queue[head];
            head += 1;
            for &q in &adj[p] {
                if !in_reg[q] {
                    continue;
                }
                let d = dd[p] + len(&vv, p, q);
                if d < dd[q] && d < trans {
                    dd[q] = d;
                    queue.push(q);
                }
            }
        }
        for v in 0..nv {
            if w[v] != 0.0 && dd[v] < trans {
                w[v] = tex_smooth(dd[v] / trans);
            }
        }
        for v in 0..nv {
            if sharp[v] {
                w[v] = 0.0;
            }
        }
    }
    // проекция: центр — габарит области
    let mut bx = crate::xform::Bx::empty();
    for v in 0..nv {
        if in_reg[v] {
            bx.add(p3(&vv, v));
        }
    }
    let cn = if !null(a, "center") { v3(a, "center")? } else { bx.center() };
    let axis = if !null(a, "axis") { normalize(v3(a, "axis")?) } else { [0.0, 0.0, 1.0] };
    let e1 = if axis[2].abs() < 0.9 { normalize(cross([0.0, 0.0, 1.0], axis)) } else { normalize(cross([1.0, 0.0, 0.0], axis)) };
    let e2 = cross(axis, e1);
    let (mut r_ref, mut nr0) = (0.0, 0.0);
    for v in 0..nv {
        if !in_reg[v] {
            continue;
        }
        let (dx, dy, dz) = (vv[v * 3] - cn[0], vv[v * 3 + 1] - cn[1], vv[v * 3 + 2] - cn[2]);
        let h = dx * axis[0] + dy * axis[1] + dz * axis[2];
        r_ref += if proj == "spherical" { js_hypot3(dx, dy, dz) } else { js_hypot3(dx - h * axis[0], dy - h * axis[1], dz - h * axis[2]) };
        nr0 += 1.0;
    }
    r_ref = mx(1.0, r_ref / mx(1.0, nr0));
    let turn_u = 2.0 * PI * r_ref;
    let su = if proj == "cylindrical" || proj == "spherical" { turn_u / mx(1.0, crate::jsnum::js_round(turn_u / size_u)) } else { size_u };
    let tex = |x: f64, y: f64| {
        let u = x * cr + y * sr;
        let wv = -x * sr + y * cr;
        let mut h = sample(&kind, u / su + off_u, wv / size_v + off_v, seed);
        if invert {
            h = 1.0 - h;
        }
        if symmetric { 2.0 * h - 1.0 } else { h }
    };
    let tex_at = |px: f64, py: f64, pz: f64, nx: f64, ny: f64, nz: f64| -> f64 {
        let (dx, dy, dz) = (px - cn[0], py - cn[1], pz - cn[2]);
        match proj.as_str() {
            "planar_xy" => tex(dx, dy),
            "planar_xz" => tex(dx, dz),
            "planar_yz" => tex(dy, dz),
            "cylindrical" | "spherical" => {
                let h = dx * axis[0] + dy * axis[1] + dz * axis[2];
                let x1 = dx * e1[0] + dy * e1[1] + dz * e1[2];
                let x2 = dx * e2[0] + dy * e2[1] + dz * e2[2];
                if proj == "cylindrical" {
                    tex(js_atan2(x2, x1) * r_ref, h)
                } else {
                    tex(js_atan2(x2, x1) * r_ref, js_atan2(h, js_hypot2(x1, x2)) * r_ref)
                }
            }
            _ => {
                let (ax, ay, az) = (nx.abs(), ny.abs(), nz.abs());
                if proj == "cubic" {
                    return if az >= ax && az >= ay { tex(dx, dy) } else if ax >= ay { tex(dy, dz) } else { tex(dx, dz) };
                }
                let (wx, wy, wz) = (js_pow_int(ax, 4), js_pow_int(ay, 4), js_pow_int(az, 4));
                let s = {
                    let s = wx + wy + wz;
                    if s == 0.0 || s.is_nan() { 1.0 } else { s }
                };
                (wx * tex(dy, dz) + wy * tex(dx, dz) + wz * tex(dx, dy)) / s
            }
        }
    };
    let mut out = vec![0f32; nv * 3];
    let mut moved = 0;
    for v in 0..nv {
        let (mut px, mut py, mut pz) = (vv[v * 3], vv[v * 3 + 1], vv[v * 3 + 2]);
        if w[v] > 0.0 {
            let l = len_or1(nn[v * 3], nn[v * 3 + 1], nn[v * 3 + 2]);
            let (nx, ny, nz) = (nn[v * 3] / l, nn[v * 3 + 1] / l, nn[v * 3 + 2] / l);
            let d = depth * w[v] * tex_at(px, py, pz, nx, ny, nz);
            px += nx * d;
            py += ny * d;
            pz += nz * d;
            moved += 1;
        }
        out[v * 3] = px as f32;
        out[v * 3 + 1] = py as f32;
        out[v * 3 + 2] = pz as f32;
    }
    let mut mesh = Vec::with_capacity(tris.len() * 9);
    for tri in &tris {
        for &v in tri {
            mesh.extend_from_slice(&out[v * 3..v * 3 + 3]);
        }
    }
    let info = vec![
        ("texture", Json::Str(kind.clone())),
        ("projection", Json::Str(proj.clone())),
        ("resolution_mm", Json::Num(res)),
        ("tile_u_mm", Json::Num(crate::jsnum::fixed(su, 4))),
        ("tile_v_mm", Json::Num(size_v)),
        ("displaced_vertices", Json::Num(moved as f64)),
    ];
    Ok(Out { mesh, info })
}
