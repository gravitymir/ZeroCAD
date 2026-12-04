//! Совпадающие грани: вторая пластина-стенка у угла полки (верх — в плоскости
//! ската, где уже лежат верх первой пластины и крыша; низ — в плоскости дна)
//! давала 62 открытых ребра
use std::collections::HashMap;
use std::fs;

fn stl(path: &str) -> Vec<f64> {
    let b = fs::read(path).unwrap();
    let n = u32::from_le_bytes(b[80..84].try_into().unwrap()) as usize;
    let mut out = Vec::with_capacity(n * 9);
    for i in 0..n {
        let o = 84 + i * 50 + 12;
        for k in 0..9 {
            out.push(f32::from_le_bytes(b[o + k * 4..o + k * 4 + 4].try_into().unwrap()) as f64);
        }
    }
    out
}
fn key(p: &[f32]) -> (i64, i64, i64) {
    ((p[0] as f64 * 1000.0).round() as i64, (p[1] as f64 * 1000.0).round() as i64, (p[2] as f64 * 1000.0).round() as i64)
}
/// открытые рёбра по ключу 0.001 мм и их середины
pub fn open_edges(p: &[f32]) -> Vec<[f64; 3]> {
    let mut c: HashMap<((i64, i64, i64), (i64, i64, i64)), (i32, [f64; 3])> = HashMap::new();
    for t in p.chunks_exact(9) {
        let k = [key(&t[0..3]), key(&t[3..6]), key(&t[6..9])];
        if k[0] == k[1] || k[1] == k[2] || k[0] == k[2] {
            continue;
        }
        for e in 0..3 {
            let (a, b) = (k[e], k[(e + 1) % 3]);
            let m = [(t[e * 3] + t[((e + 1) % 3) * 3]) as f64 / 2.0, (t[e * 3 + 1] + t[((e + 1) % 3) * 3 + 1]) as f64 / 2.0, (t[e * 3 + 2] + t[((e + 1) % 3) * 3 + 2]) as f64 / 2.0];
            let ek = if a < b { (a, b) } else { (b, a) };
            c.entry(ek).or_insert((0, m)).0 += 1;
        }
    }
    c.values().filter(|v| v.0 == 1).map(|v| v.1).collect()
}

#[test]
fn union_with_coplanar_top_and_bottom_is_closed() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let a = stl(&format!("{dir}/tests/fixtures_cop/body.stl"));
    let b = stl(&format!("{dir}/tests/fixtures_cop/tool.stl"));
    // движок по умолчанию — boolmesh (Manifold на Rust); exact давал 51 щель
    let (out, engine) = zc_core::bool_auto(&a, &b, zc_core::Op::Union).expect("boolean");
    assert_eq!(engine, "boolmesh");
    let open = open_edges(&out);
    for m in open.iter().take(20) {
        eprintln!("open at {:?}", m.map(|x| (x * 1000.0).round() / 1000.0));
    }
    assert_eq!(open.len(), 0, "raw boolean open edges");
}

#[test]
fn fin_in_body_probe() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let a = stl(&format!("{dir}/tests/fixtures_cop/body.stl"));
    let a32: Vec<f32> = a.iter().map(|&x| x as f32).collect();
    let h = zc_core::heal_coplanar_overlaps(&a32);
    eprintln!("heal_coplanar: {:?}", h.as_ref().map(|v| v.len() / 9));
    if let Some(h) = h {
        let mut up = 0.0; let mut dn = 0.0;
        for t in h.chunks_exact(9) {
            if (0..3).all(|k| (t[k * 3 + 2] - 10.3).abs() < 1e-3) {
                let nz = (t[3] - t[0]) * (t[7] - t[1]) - (t[4] - t[1]) * (t[6] - t[0]);
                if nz > 0.0 { up += nz.abs() / 2.0 } else { dn += nz.abs() / 2.0 }
            }
        }
        eprintln!("after: z=10.3 up {up:.2} down {dn:.2}, open {}", open_edges(&h).len());
    }
}

#[test]
fn fin_heal_all_probe() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let a = stl(&format!("{dir}/tests/fixtures_cop/body.stl"));
    let a32: Vec<f32> = a.iter().map(|&x| x as f32).collect();
    let vol = |p: &[f32]| -> f64 { p.chunks_exact(9).map(|t| { let (a, b, c) = ([t[0] as f64, t[1] as f64, t[2] as f64], [t[3] as f64, t[4] as f64, t[5] as f64], [t[6] as f64, t[7] as f64, t[8] as f64]);
        a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]) }).sum::<f64>() / 6.0 };
    let mut cur = a32.clone();
    for _ in 0..40 {
        let n = cur.len();
        if let Some(c) = zc_core::cleanup_mesh(&cur) { cur = c; }
        if let Some(c) = zc_core::heal_coplanar_overlaps(&cur) { cur = c; }
        if let Some(c) = zc_core::heal_t_junctions(&cur) { cur = c; }
        if cur.len() == n { break; }
    }
    let mut dn = 0.0;
    for t in cur.chunks_exact(9) {
        if (0..3).all(|k| (t[k * 3 + 2] - 10.3).abs() < 1e-3) {
            let nz = (t[3] - t[0]) * (t[7] - t[1]) - (t[4] - t[1]) * (t[6] - t[0]);
            if nz < 0.0 { dn += nz.abs() / 2.0 }
        }
    }
    eprintln!("loop: tris {} open {} down@10.3 {dn:.2} dvol {:.4}", cur.len() / 9, open_edges(&cur).len(), vol(&cur) - vol(&a32));
    let out = zc_core::mesh_boolean(&cur.iter().map(|&x| x as f64).collect::<Vec<_>>(), &stl(&format!("{dir}/tests/fixtures_cop/tool.stl")), zc_core::Op::Union).unwrap();
    eprintln!("union after clean: open {}", open_edges(&out).len());
}
