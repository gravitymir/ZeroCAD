//! Запасная булева BSP вкладки (app.js: csgPlane … csgSubtractOne, «по
//! мотивам csg.js») — бит в бит: тот же порядок стека, те же допуски, та же
//! локальность по габариту и кластеры второго тела. Документ берёт её там,
//! где точная булева отказала (`exactBool` → null), как вкладка.
use crate::solids::{cross, dot, length, scale, sub, V3};
use crate::xform::Bx;
use std::collections::HashMap;

pub type Tri = [V3; 3];

const CSG_EPS: f64 = 1e-5;
const COP: u8 = 0;
const FRONT: u8 = 1;
const BACK: u8 = 2;
const SPAN: u8 = 3;

#[derive(Clone, Copy)]
struct Plane {
    n: V3,
    w: f64,
}

#[derive(Clone)]
struct Poly {
    v: Vec<V3>,
    p: Plane,
    a: f64,
}

/// csgPlane(a, b, c)
fn plane_of(a: V3, b: V3, c: V3) -> Option<Plane> {
    let n = cross(sub(b, a), sub(c, a));
    let l = length(n);
    if l < 1e-12 {
        return None;
    }
    let n = scale(n, 1.0 / l);
    Some(Plane { n, w: dot(n, a) })
}

/// csgPoly(verts)
fn poly_of(v: Vec<V3>) -> Option<Poly> {
    let p = plane_of(v[0], v[1], v[2])?;
    let a = length(cross(sub(v[1], v[0]), sub(v[2], v[0])));
    Some(Poly { v, p, a })
}

/// v.lerp(w, t)
fn lerp(a: V3, b: V3, t: f64) -> V3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// куда кладёт csgSplit: cofront и coback — номера списков (0…3)
fn split(plane: &Plane, poly: Poly, out: &mut [&mut Vec<Poly>; 4], cofront: usize, coback: usize, front: usize, back: usize) {
    let mut ty_all = 0u8;
    let mut types = Vec::with_capacity(poly.v.len());
    for v in &poly.v {
        let t = dot(plane.n, *v) - plane.w;
        let ty = if t < -CSG_EPS { BACK } else if t > CSG_EPS { FRONT } else { COP };
        ty_all |= ty;
        types.push(ty);
    }
    match ty_all {
        COP => {
            let i = if dot(plane.n, poly.p.n) > 0.0 { cofront } else { coback };
            out[i].push(poly);
        }
        FRONT => out[front].push(poly),
        BACK => out[back].push(poly),
        _ => {
            let (mut f, mut b) = (Vec::new(), Vec::new());
            let n = poly.v.len();
            for i in 0..n {
                let j = (i + 1) % n;
                let (ti, tj, vi, vj) = (types[i], types[j], poly.v[i], poly.v[j]);
                if ti != BACK {
                    f.push(vi);
                }
                if ti != FRONT {
                    b.push(vi);
                }
                if (ti | tj) == SPAN {
                    let t = (plane.w - dot(plane.n, vi)) / dot(plane.n, sub(vj, vi));
                    let v = lerp(vi, vj, t);
                    f.push(v);
                    b.push(v);
                }
            }
            // куски наследуют плоскость родителя
            if f.len() >= 3 {
                out[front].push(Poly { v: f, p: poly.p, a: poly.a });
            }
            if b.len() >= 3 {
                out[back].push(Poly { v: b, p: poly.p, a: poly.a });
            }
        }
    }
}

/// узел дерева; узлы — в арене, ссылки — номера
struct Node {
    plane: Option<Plane>,
    front: Option<usize>,
    back: Option<usize>,
    polys: Vec<Poly>,
}

struct Tree {
    nodes: Vec<Node>,
}

impl Tree {
    fn new_node(&mut self) -> usize {
        self.nodes.push(Node { plane: None, front: None, back: None, polys: Vec::new() });
        self.nodes.len() - 1
    }

    /// csgNode(polys)
    fn build_new(polys: Vec<Poly>) -> Tree {
        let mut t = Tree { nodes: Vec::new() };
        let root = t.new_node();
        if !polys.is_empty() {
            t.build(root, polys);
        }
        t
    }

    /// csgBuild(node, polys)
    fn build(&mut self, node: usize, polys: Vec<Poly>) {
        let mut stack = vec![(node, polys)];
        while let Some((nd, ps)) = stack.pop() {
            if ps.is_empty() {
                continue;
            }
            if self.nodes[nd].plane.is_none() {
                // секущая плоскость — от самого крупного многоугольника
                let mut best = 0;
                for (i, q) in ps.iter().enumerate() {
                    if q.a > ps[best].a {
                        best = i;
                    }
                }
                self.nodes[nd].plane = Some(ps[best].p);
            }
            let plane = self.nodes[nd].plane.unwrap();
            let mut co = std::mem::take(&mut self.nodes[nd].polys);
            let (mut front, mut back, mut unused) = (Vec::new(), Vec::new(), Vec::new());
            for p in ps {
                let mut out: [&mut Vec<Poly>; 4] = [&mut co, &mut front, &mut back, &mut unused];
                split(&plane, p, &mut out, 0, 0, 1, 2);
            }
            self.nodes[nd].polys = co;
            if !front.is_empty() {
                let f = match self.nodes[nd].front {
                    Some(f) => f,
                    None => {
                        let f = self.new_node();
                        self.nodes[nd].front = Some(f);
                        f
                    }
                };
                stack.push((f, front));
            }
            if !back.is_empty() {
                let b = match self.nodes[nd].back {
                    Some(b) => b,
                    None => {
                        let b = self.new_node();
                        self.nodes[nd].back = Some(b);
                        b
                    }
                };
                stack.push((b, back));
            }
        }
    }

    /// csgClipPolys(node, polys) от корня
    fn clip_polys(&self, polys: Vec<Poly>) -> Vec<Poly> {
        let mut out = Vec::new();
        let mut stack = vec![(0usize, polys)];
        while let Some((nd, ps)) = stack.pop() {
            if ps.is_empty() {
                continue;
            }
            let node = &self.nodes[nd];
            let Some(plane) = node.plane else {
                out.extend(ps);
                continue;
            };
            let (mut front, mut back, mut unused) = (Vec::new(), Vec::new(), Vec::new());
            for p in ps {
                let mut o: [&mut Vec<Poly>; 4] = [&mut front, &mut back, &mut unused, &mut Vec::new()];
                split(&plane, p, &mut o, 0, 1, 0, 1);
            }
            match node.front {
                Some(f) => stack.push((f, front)),
                None => out.extend(front),
            }
            if let Some(b) = node.back {
                stack.push((b, back)); // без задней ветви всё отсекается
            }
        }
        out
    }

    /// csgClipTo(node, bsp)
    fn clip_to(&mut self, bsp: &Tree) {
        let mut stack = vec![0usize];
        while let Some(nd) = stack.pop() {
            let ps = std::mem::take(&mut self.nodes[nd].polys);
            self.nodes[nd].polys = bsp.clip_polys(ps);
            if let Some(f) = self.nodes[nd].front {
                stack.push(f);
            }
            if let Some(b) = self.nodes[nd].back {
                stack.push(b);
            }
        }
    }

    /// csgAllPolys(node, out)
    fn all_polys(&self, out: &mut Vec<Poly>) {
        let mut stack = vec![0usize];
        while let Some(nd) = stack.pop() {
            let node = &self.nodes[nd];
            out.extend(node.polys.iter().cloned());
            if let Some(f) = node.front {
                stack.push(f);
            }
            if let Some(b) = node.back {
                stack.push(b);
            }
        }
    }

    /// csgInvert(node)
    fn invert(&mut self) {
        let mut stack = vec![0usize];
        while let Some(nd) = stack.pop() {
            let node = &mut self.nodes[nd];
            for p in &mut node.polys {
                p.v.reverse();
                p.p.n = [-p.p.n[0], -p.p.n[1], -p.p.n[2]];
                p.p.w = -p.p.w;
            }
            if let Some(pl) = &mut node.plane {
                pl.n = [-pl.n[0], -pl.n[1], -pl.n[2]];
                pl.w = -pl.w;
            }
            std::mem::swap(&mut node.front, &mut node.back);
            if let Some(f) = node.front {
                stack.push(f);
            }
            if let Some(b) = node.back {
                stack.push(b);
            }
        }
    }
}

fn box_of_tri(t: &Tri) -> Bx {
    let mut b = Bx::empty();
    for v in t {
        b.add(*v);
    }
    b
}

/// csgSplitByBox(aTris, bTris): треугольники A у габарита B и вдали от него
fn split_by_box(a: &[Tri], b: &[Tri]) -> (Vec<Tri>, Vec<Tri>) {
    let mut bx = Bx::empty();
    for t in b {
        for v in t {
            bx.add(*v);
        }
    }
    bx.expand(0.05);
    let (mut near, mut far) = (Vec::new(), Vec::new());
    for t in a {
        if box_of_tri(t).intersects(&bx) {
            near.push(*t);
        } else {
            far.push(*t);
        }
    }
    (near, far)
}

/// csgMk
fn mk(ts: &[Tri]) -> Vec<Poly> {
    ts.iter().filter_map(|t| poly_of(t.to_vec())).collect()
}

/// csgFan: многоугольник — веером треугольников
fn fan(polys: &[Poly], out: &mut Vec<Tri>) {
    for p in polys {
        for i in 2..p.v.len() {
            out.push([p.v[0], p.v[i - 1], p.v[i]]);
        }
    }
}

/// csgClusters(tris): куски второго тела с непересекающимися габаритами
fn clusters(tris: &[Tri]) -> Vec<Vec<Tri>> {
    let n = tris.len();
    let mut par: Vec<usize> = (0..n).collect();
    fn root(par: &mut [usize], mut i: usize) -> usize {
        while par[i] != i {
            par[i] = par[par[i]];
            i = par[i];
        }
        i
    }
    let mut by_key: HashMap<(i64, i64, i64), usize> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for v in t {
            let k = zc_core::key_of(v[0], v[1], v[2]);
            match by_key.get(&k) {
                None => {
                    by_key.insert(k, i);
                }
                Some(&j) => {
                    let (a, b) = (root(&mut par, i), root(&mut par, j));
                    if a != b {
                        par[a] = b;
                    }
                }
            }
        }
    }
    // Map в порядке первого появления корня
    let mut order: Vec<usize> = Vec::new();
    let mut comps: HashMap<usize, Vec<Tri>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        let r = root(&mut par, i);
        comps.entry(r).or_insert_with(|| {
            order.push(r);
            Vec::new()
        }).push(*t);
    }
    let mut groups: Vec<(Vec<Tri>, Bx)> = order
        .into_iter()
        .map(|r| {
            let ts = comps.remove(&r).unwrap();
            let mut b = Bx::empty();
            for t in &ts {
                for v in t {
                    b.add(*v);
                }
            }
            b.expand(0.5);
            (ts, b)
        })
        .collect();
    let mut merged = true;
    while merged && groups.len() > 1 {
        merged = false;
        'outer: for i in 0..groups.len() {
            for j in i + 1..groups.len() {
                if groups[i].1.intersects(&groups[j].1) {
                    let (ts, bj) = groups.remove(j);
                    groups[i].0.extend(ts);
                    // Box3.union: min.min, max.max
                    let bi = &mut groups[i].1;
                    for k in 0..3 {
                        bi.min[k] = jmin(bi.min[k], bj.min[k]);
                        bi.max[k] = jmax(bi.max[k], bj.max[k]);
                    }
                    merged = true;
                    break 'outer;
                }
            }
        }
    }
    groups.into_iter().map(|g| g.0).collect()
}

/// Math.min / Math.max (NaN заразен)
fn jmin(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if b < a { b } else { a }
}
fn jmax(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if b > a { b } else { a }
}

fn union_one(a: &[Tri], b: &[Tri]) -> Vec<Tri> {
    let (near, far) = split_by_box(a, b);
    let a_all = Tree::build_new(mk(a));
    let mut a_n = Tree::build_new(mk(&near));
    let mut bt = Tree::build_new(mk(b));
    a_n.clip_to(&bt);
    bt.clip_to(&a_all);
    bt.invert();
    bt.clip_to(&a_all);
    bt.invert();
    let mut out = far;
    let mut ps = Vec::new();
    a_n.all_polys(&mut ps);
    fan(&ps, &mut out);
    ps.clear();
    bt.all_polys(&mut ps);
    fan(&ps, &mut out);
    out
}

fn subtract_one(a: &[Tri], b: &[Tri]) -> Vec<Tri> {
    let (near, far) = split_by_box(a, b);
    let mut a_all = Tree::build_new(mk(a));
    let mut a_n = Tree::build_new(mk(&near));
    let mut bt = Tree::build_new(mk(b));
    a_all.invert();
    a_n.invert();
    a_n.clip_to(&bt);
    bt.clip_to(&a_all);
    bt.invert();
    bt.clip_to(&a_all);
    bt.invert();
    a_n.invert(); // A — обратно наружу; B — вывернуть: стенки выреза смотрят внутрь выреза
    bt.invert();
    let mut out = far;
    let mut ps = Vec::new();
    a_n.all_polys(&mut ps);
    fan(&ps, &mut out);
    ps.clear();
    bt.all_polys(&mut ps);
    fan(&ps, &mut out);
    out
}

/// запасной путь csgUnion/csgSubtract (после отказа точной булевой)
pub fn bsp(a: &[Tri], b: &[Tri], op: zc_core::Op) -> Vec<Tri> {
    let one = |a: &[Tri], b: &[Tri]| match op {
        zc_core::Op::Union => union_one(a, b),
        _ => subtract_one(a, b),
    };
    let groups = clusters(b);
    if groups.len() > 1 {
        let mut cur = a.to_vec();
        for g in &groups {
            cur = one(&cur, g);
        }
        return cur;
    }
    one(a, b)
}

/// csgUnion / csgSubtract: точная булева, отказала — BSP. Второе — путь
/// ('exact' | 'bsp'), как lastBoolPath
pub fn csg(a: &[Tri], b: &[Tri], op: zc_core::Op) -> (Vec<Tri>, &'static str) {
    match crate::face::exact_bool(a, b, op) {
        Some(t) => (t, zc_core::last_bool_engine()),
        None => (bsp(a, b, op), "bsp"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(o: V3, s: f64) -> Vec<Tri> {
        let p = |x: f64, y: f64, z: f64| [o[0] + x * s, o[1] + y * s, o[2] + z * s];
        let q = [p(0., 0., 0.), p(1., 0., 0.), p(1., 1., 0.), p(0., 1., 0.), p(0., 0., 1.), p(1., 0., 1.), p(1., 1., 1.), p(0., 1., 1.)];
        let f = [[0, 3, 2, 1], [4, 5, 6, 7], [0, 1, 5, 4], [2, 3, 7, 6], [1, 2, 6, 5], [0, 4, 7, 3]];
        f.iter().flat_map(|r| [[q[r[0]], q[r[1]], q[r[2]]], [q[r[0]], q[r[2]], q[r[3]]]]).collect()
    }
    fn vol(t: &[Tri]) -> f64 {
        t.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum()
    }

    #[test]
    fn bsp_subtract_and_union_volume() {
        let a = cube([0.0; 3], 10.0);
        let b = cube([5.0, 5.0, 5.0], 10.0);
        assert!((vol(&bsp(&a, &b, zc_core::Op::Subtract)) - 875.0).abs() < 1e-6);
        assert!((vol(&bsp(&a, &b, zc_core::Op::Union)) - 1875.0).abs() < 1e-6);
        // два далёких куска второго тела — по очереди
        let mut two = cube([-2.0, -2.0, 8.0], 4.0);
        two.extend(cube([8.0, 8.0, 8.0], 4.0));
        assert_eq!(clusters(&two).len(), 2);
        assert!((vol(&bsp(&a, &two, zc_core::Op::Subtract)) - (1000.0 - 8.0 - 8.0)).abs() < 1e-6);
    }
}
