//--- Copyright (C) 2025 Saki Komikado <komietty@gmail.com>,
//--- This Source Code Form is subject to the terms of the Mozilla Public License v.2.0.
//--- Изменено для ZeroCAD (2026): `winding03` пускает луч из одной вершины
//--- на кусок поверхности, остальным раздаёт номер по рёбрам без пересечений.

use super::kernel02::Kernel02;
use crate::bounds::{BPos, Query};
use crate::{Real, Vec2, Manifold};

/// Номер обмотки вершин `ma` относительно `mb`. Прежде — луч из каждой
/// вершины через все треугольники над ней и под ней (полка 113 тыс.
/// треугольников: 5.7 млн проверок, 2–3 с на сторону). Номер меняется только
/// на ребре, которое пересекает другое тело (`crossed` — рёбра из
/// `intersect12`, у которых x12 ≠ 0), поэтому вершины, связанные рёбрами без
/// пересечений, имеют один номер: луч — из одной вершины такого куска (с
/// наименьшим номером), остальным — его ответ. Числа целые, результат тот же.
pub fn winding03<S>(
    mp: &Manifold<S>,
    mq: &Manifold<S>,
    expand: Real,
    fwd: bool,
    crossed: &[[usize; 2]],
) -> Vec<i32> {
    let ma = if fwd { mp } else { mq };
    let nv = ma.nv;
    // куски: система непересекающихся множеств по рёбрам без пересечений
    let mut cut = vec![false; ma.hs.len()];
    for c in crossed {
        cut[if fwd { c[0] } else { c[1] }] = true;
    }
    let mut par: Vec<usize> = (0..nv).collect();
    fn find(par: &mut [usize], mut x: usize) -> usize {
        while par[x] != x {
            par[x] = par[par[x]];
            x = par[x];
        }
        x
    }
    for (i, h) in ma.hs.iter().enumerate() {
        if !h.is_fwd() || cut[i] || h.tail >= nv || h.head >= nv {
            continue;
        }
        let (a, b) = (find(&mut par, h.tail), find(&mut par, h.head));
        if a != b {
            // корень — меньший номер: луч из первой вершины куска
            if a < b { par[b] = a; } else { par[a] = b; }
        }
    }
    let mut roots: Vec<usize> = Vec::new();
    for v in 0..nv {
        if find(&mut par, v) == v {
            roots.push(v);
        }
    }
    let w_roots = winding_of(mp, mq, expand, fwd, &roots);
    let mut w = vec![0; nv];
    for (k, &r) in roots.iter().enumerate() {
        w[r] = w_roots[k];
    }
    for v in 0..nv {
        let r = find(&mut par, v);
        w[v] = w[r];
    }
    #[cfg(debug_assertions)]
    if std::env::var_os("ZC_BOOL_CHECK").is_some() {
        let all: Vec<usize> = (0..nv).collect();
        assert_eq!(w, winding_of(mp, mq, expand, fwd, &all), "winding03: flood fill differs from per-vertex rays");
    }
    w
}

/// Прежний расчёт — луч из каждой вершины `verts` (ответ — в их порядке)
fn winding_of<S>(
    mp: &Manifold<S>,
    mq: &Manifold<S>,
    expand: Real,
    fwd: bool,
    verts: &[usize],
) -> Vec<i32> {
    let ma = if fwd { mp } else { mq };
    let mb = if fwd { mq } else { mp };

    let mut w03 = vec![0; verts.len()];
    let k02 = Kernel02 {
        ps_p: &ma.ps,
        ps_q: &mb.ps,
        hs_q: &mb.hs,
        ns: &mp.vns,
        expand,
        fwd,
    };

    mb.collider.collision(
        &verts.iter().enumerate()
            .map(|(k, &i)| { let p = ma.ps[i]; Query::Pt(BPos{id: Some(k), pos: Vec2::new(p.x, p.y)}) })
            .collect::<Vec<_>>(),
        &mut |a, b| if let Some((s, _)) = k02.op(verts[a], b) { w03[a] += s * if fwd { 1 } else { -1 }; }
    );

    w03
}
