//! Сбой «шва»: брусок, вычитаемый из полки поперёк шва по середине передней
//! стенки (y = 136), съедал почти всё тело (объём 2282 вместо ~134 000)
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
fn volume(p: &[f32]) -> f64 {
    let mut v = 0.0;
    for t in p.chunks_exact(9) {
        let (a, b, c) = ([t[0] as f64, t[1] as f64, t[2] as f64], [t[3] as f64, t[4] as f64, t[5] as f64], [t[6] as f64, t[7] as f64, t[8] as f64]);
        v += a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    v / 6.0
}

#[test]
fn subtract_across_the_seam_keeps_the_body() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let a = stl(&format!("{dir}/tests/fixtures_seam/body.stl"));
    let b = stl(&format!("{dir}/tests/fixtures_seam/tool_long.stl"));
    let a32: Vec<f32> = a.iter().map(|&x| x as f32).collect();
    let v0 = volume(&a32);
    let out = zc_core::mesh_boolean(&a, &b, zc_core::Op::Subtract).expect("boolean");
    let v1 = volume(&out);
    // брусок 1.5 × 160.4 × 23.4, в теле — 1 мм глубины: ~3753 мм³
    eprintln!("v0 {v0:.3} v1 {v1:.3} removed {:.3}", v0 - v1);
    assert!((v0 - v1 - 3753.4).abs() < 5.0, "removed {:.3}", v0 - v1);
}

/// То же на движке по умолчанию: boolmesh (Manifold на Rust). У тела полки
/// один вывернутый почти вырожденный треугольник — без переворота boolmesh
/// отказывался («не многообразный вход»)
#[test]
fn seam_on_boolmesh_is_closed_and_keeps_the_volume() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let a = stl(&format!("{dir}/tests/fixtures_seam/body.stl"));
    let b = stl(&format!("{dir}/tests/fixtures_seam/tool_long.stl"));
    let (out, engine) = zc_core::bool_auto(&a, &b, zc_core::Op::Subtract).expect("boolean");
    assert_eq!(engine, "boolmesh");
    assert_eq!(zc_core::open_edge_count(&out), 0, "open edges");
    assert_eq!(zc_core::non_manifold_edge_count(&out), 0, "edges on 3+ faces");
    let exact = zc_core::mesh_boolean(&a, &b, zc_core::Op::Subtract).unwrap();
    let (vb, ve) = (volume(&out), volume(&exact));
    assert!((vb - ve).abs() < 0.1, "boolmesh {vb} vs exact {ve}");
}
