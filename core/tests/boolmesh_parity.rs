//! boolmesh нативно = boolmesh в zc_core.wasm, бит в бит: здесь считаются
//! хэши результатов (FNV-1a 64 по байтам f32), node-тест
//! tests/core/boolmesh_wasm.test.js считает то же в wasm и сверяет с
//! образцом tests/fixtures_boolmesh.json. Пересоздать образец:
//! ZC_WRITE_FIXTURES=1 cargo test --release --test boolmesh_parity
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
fn fnv(p: &[f32]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for x in p {
        for b in x.to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    format!("{h:016x}")
}

#[test]
fn boolmesh_hashes_match_the_fixture() {
    let dir = env!("CARGO_MANIFEST_DIR");
    let f = |p: &str| stl(&format!("{dir}/tests/{p}"));
    let cases = [
        ("seam_subtract", f("fixtures_seam/body.stl"), f("fixtures_seam/tool_long.stl"), zc_core::Op::Subtract),
        ("seam_union", f("fixtures_seam/body.stl"), f("fixtures_seam/tool_long.stl"), zc_core::Op::Union),
        ("seam_intersect", f("fixtures_seam/body.stl"), f("fixtures_seam/tool_long.stl"), zc_core::Op::Intersect),
        ("coplanar_union", f("fixtures_cop/body.stl"), f("fixtures_cop/tool.stl"), zc_core::Op::Union),
    ];
    let mut got = Vec::new();
    for (name, a, b, op) in &cases {
        let out = zc_core::manifold_boolean(a, b, *op).expect(name);
        got.push(format!("  \"{name}\": {{\"floats\": {}, \"fnv\": \"{}\"}}", out.len(), fnv(&out)));
    }
    let json = format!("{{\n{}\n}}\n", got.join(",\n"));
    let path = format!("{dir}/tests/fixtures_boolmesh.json");
    if std::env::var("ZC_WRITE_FIXTURES").is_ok() {
        fs::write(&path, &json).unwrap();
    }
    let want = fs::read_to_string(&path).expect("tests/fixtures_boolmesh.json (ZC_WRITE_FIXTURES=1 to create)").replace("\r\n", "\n");
    assert_eq!(json, want);
}
