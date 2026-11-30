//! `THREE.ShapeUtils.triangulateShape` (three.js 2021, внутри — mapbox earcut
//! 2.2) бит в бит: тот же обход, те же проверки, z-порядок через ToInt32 и
//! сдвиги int32, «истинность» чисел как в JS (0 и NaN — ложь). Узлы — в
//! массиве, связи — номера (NIL — нет узла).

type P2 = [f64; 2];
const NIL: usize = usize::MAX;

struct N {
    i: usize,
    x: f64,
    y: f64,
    prev: usize,
    next: usize,
    z: Option<i32>,
    prev_z: usize,
    next_z: usize,
    steiner: bool,
}

struct E {
    n: Vec<N>,
}

// ToInt32 из JS
fn to_i32(f: f64) -> i32 {
    if !f.is_finite() {
        return 0;
    }
    let t = f.trunc();
    let m = t.rem_euclid(4294967296.0);
    (m as u64 as u32) as i32
}

#[inline]
fn truthy(x: f64) -> bool {
    x != 0.0 && !x.is_nan()
}
#[inline]
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a > b { a } else { b }
}
#[inline]
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else if a < b { a } else { b }
}

// z-порядок (Ka)
fn z_order(x0: f64, y0: f64, min_x: f64, min_y: f64, inv: f64) -> i32 {
    let mut x = to_i32(32767.0 * (x0 - min_x) * inv);
    let mut y = to_i32(32767.0 * (y0 - min_y) * inv);
    x = (x | x.wrapping_shl(8)) & 16711935;
    x = (x | x.wrapping_shl(4)) & 252645135;
    x = (x | x.wrapping_shl(2)) & 858993459;
    x = (x | x.wrapping_shl(1)) & 1431655765;
    y = (y | y.wrapping_shl(8)) & 16711935;
    y = (y | y.wrapping_shl(4)) & 252645135;
    y = (y | y.wrapping_shl(2)) & 858993459;
    y = (y | y.wrapping_shl(1)) & 1431655765;
    x | y.wrapping_shl(1)
}

#[inline]
fn point_in_triangle(ax: f64, ay: f64, bx: f64, by: f64, cx: f64, cy: f64, px: f64, py: f64) -> bool {
    (cx - px) * (ay - py) - (ax - px) * (cy - py) >= 0.0
        && (ax - px) * (by - py) - (bx - px) * (ay - py) >= 0.0
        && (bx - px) * (cy - py) - (cx - px) * (by - py) >= 0.0
}
#[inline]
fn sign(v: f64) -> i32 {
    if v > 0.0 { 1 } else if v < 0.0 { -1 } else { 0 }
}

impl E {
    #[inline]
    fn area(&self, p: usize, q: usize, r: usize) -> f64 {
        let (p, q, r) = (&self.n[p], &self.n[q], &self.n[r]);
        (q.y - p.y) * (r.x - q.x) - (q.x - p.x) * (r.y - q.y)
    }
    #[inline]
    fn equals(&self, a: usize, b: usize) -> bool {
        self.n[a].x == self.n[b].x && self.n[a].y == self.n[b].y
    }
    fn insert(&mut self, i: usize, x: f64, y: f64, last: usize) -> usize {
        let p = self.n.len();
        self.n.push(N { i, x, y, prev: NIL, next: NIL, z: None, prev_z: NIL, next_z: NIL, steiner: false });
        if last == NIL {
            self.n[p].prev = p;
            self.n[p].next = p;
        } else {
            let ln = self.n[last].next;
            self.n[p].next = ln;
            self.n[p].prev = last;
            self.n[ln].prev = p;
            self.n[last].next = p;
        }
        p
    }
    fn remove(&mut self, p: usize) {
        let (pr, nx) = (self.n[p].prev, self.n[p].next);
        self.n[nx].prev = pr;
        self.n[pr].next = nx;
        let (pz, nz) = (self.n[p].prev_z, self.n[p].next_z);
        if pz != NIL {
            self.n[pz].next_z = nz;
        }
        if nz != NIL {
            self.n[nz].prev_z = pz;
        }
    }
    fn linked_list(&mut self, data: &[f64], start: usize, end: usize, clockwise: bool) -> usize {
        let mut last = NIL;
        // signedArea
        let mut sum = 0.0;
        let mut j = end - 2;
        let mut i = start;
        while i < end {
            sum += (data[j] - data[i]) * (data[i + 1] + data[j + 1]);
            j = i;
            i += 2;
        }
        if clockwise == (sum > 0.0) {
            let mut i = start;
            while i < end {
                last = self.insert(i, data[i], data[i + 1], last);
                i += 2;
            }
        } else {
            let mut i = end as isize - 2;
            while i >= start as isize {
                let u = i as usize;
                last = self.insert(u, data[u], data[u + 1], last);
                i -= 2;
            }
        }
        if last != NIL && self.equals(last, self.n[last].next) {
            self.remove(last);
            last = self.n[last].next;
        }
        last
    }
    fn filter_points(&mut self, start: usize, end0: usize) -> usize {
        if start == NIL {
            return start;
        }
        let mut end = if end0 == NIL { start } else { end0 };
        let mut p = start;
        loop {
            let mut again = false;
            let pn = self.n[p].next;
            if self.n[p].steiner || (!self.equals(p, pn) && self.area(self.n[p].prev, p, pn) != 0.0) {
                p = pn;
            } else {
                self.remove(p);
                p = self.n[p].prev;
                end = p;
                if p == self.n[p].next {
                    break;
                }
                again = true;
            }
            if !(again || p != end) {
                break;
            }
        }
        end
    }
    fn index_curve(&mut self, start: usize, min_x: f64, min_y: f64, inv: f64) {
        let mut p = start;
        loop {
            if self.n[p].z.is_none() {
                self.n[p].z = Some(z_order(self.n[p].x, self.n[p].y, min_x, min_y, inv));
            }
            self.n[p].prev_z = self.n[p].prev;
            self.n[p].next_z = self.n[p].next;
            p = self.n[p].next;
            if p == start {
                break;
            }
        }
        let pz = self.n[p].prev_z;
        self.n[pz].next_z = NIL;
        self.n[p].prev_z = NIL;
        self.sort_linked(p);
    }
    fn zv(&self, p: usize) -> i32 {
        self.n[p].z.unwrap_or(0)
    }
    fn sort_linked(&mut self, list0: usize) {
        let mut list = list0;
        let mut in_size = 1usize;
        loop {
            let mut p = list;
            list = NIL;
            let mut tail = NIL;
            let mut num_merges = 0;
            while p != NIL {
                num_merges += 1;
                let mut q = p;
                let mut p_size = 0usize;
                for _ in 0..in_size {
                    p_size += 1;
                    q = self.n[q].next_z;
                    if q == NIL {
                        break;
                    }
                }
                let mut q_size = in_size;
                while p_size > 0 || (q_size > 0 && q != NIL) {
                    let e;
                    if p_size != 0 && (q_size == 0 || q == NIL || self.zv(p) <= self.zv(q)) {
                        e = p;
                        p = self.n[p].next_z;
                        p_size -= 1;
                    } else {
                        e = q;
                        q = self.n[q].next_z;
                        q_size -= 1;
                    }
                    if tail != NIL {
                        self.n[tail].next_z = e;
                    } else {
                        list = e;
                    }
                    self.n[e].prev_z = tail;
                    tail = e;
                }
                p = q;
            }
            self.n[tail].next_z = NIL;
            in_size *= 2;
            if num_merges <= 1 {
                break;
            }
        }
    }
    fn is_ear(&self, ear: usize) -> bool {
        let (a, b, c) = (self.n[ear].prev, ear, self.n[ear].next);
        if self.area(a, b, c) >= 0.0 {
            return false;
        }
        let (na, nb, nc) = (&self.n[a], &self.n[b], &self.n[c]);
        let mut p = self.n[c].next;
        while p != a {
            let np = &self.n[p];
            if point_in_triangle(na.x, na.y, nb.x, nb.y, nc.x, nc.y, np.x, np.y) && self.area(np.prev, p, np.next) >= 0.0 {
                return false;
            }
            p = np.next;
        }
        true
    }
    fn is_ear_hashed(&self, ear: usize, min_x: f64, min_y: f64, inv: f64) -> bool {
        let (a, b, c) = (self.n[ear].prev, ear, self.n[ear].next);
        if self.area(a, b, c) >= 0.0 {
            return false;
        }
        let (r, s, t) = (&self.n[a], &self.n[b], &self.n[c]);
        let o = if r.x < s.x { if r.x < t.x { r.x } else { t.x } } else if s.x < t.x { s.x } else { t.x };
        let l = if r.y < s.y { if r.y < t.y { r.y } else { t.y } } else if s.y < t.y { s.y } else { t.y };
        let cmax = if r.x > s.x { if r.x > t.x { r.x } else { t.x } } else if s.x > t.x { s.x } else { t.x };
        let h = if r.y > s.y { if r.y > t.y { r.y } else { t.y } } else if s.y > t.y { s.y } else { t.y };
        let u = z_order(o, l, min_x, min_y, inv);
        let d = z_order(cmax, h, min_x, min_y, inv);
        let mut p = self.n[ear].prev_z;
        let mut m = self.n[ear].next_z;
        let bad = |q: usize| -> bool {
            let nq = &self.n[q];
            q != a && q != c && point_in_triangle(r.x, r.y, s.x, s.y, t.x, t.y, nq.x, nq.y) && self.area(nq.prev, q, nq.next) >= 0.0
        };
        while p != NIL && self.zv(p) >= u && m != NIL && self.zv(m) <= d {
            if bad(p) {
                return false;
            }
            p = self.n[p].prev_z;
            if bad(m) {
                return false;
            }
            m = self.n[m].next_z;
        }
        while p != NIL && self.zv(p) >= u {
            if bad(p) {
                return false;
            }
            p = self.n[p].prev_z;
        }
        while m != NIL && self.zv(m) <= d {
            if bad(m) {
                return false;
            }
            m = self.n[m].next_z;
        }
        true
    }
    fn on_segment(&self, p: usize, q: usize, r: usize) -> bool {
        let (p, q, r) = (&self.n[p], &self.n[q], &self.n[r]);
        q.x <= js_max(p.x, r.x) && q.x >= js_min(p.x, r.x) && q.y <= js_max(p.y, r.y) && q.y >= js_min(p.y, r.y)
    }
    fn intersects(&self, p1: usize, q1: usize, p2: usize, q2: usize) -> bool {
        let o1 = sign(self.area(p1, q1, p2));
        let o2 = sign(self.area(p1, q1, q2));
        let o3 = sign(self.area(p2, q2, p1));
        let o4 = sign(self.area(p2, q2, q1));
        if o1 != o2 && o3 != o4 {
            return true;
        }
        (o1 == 0 && self.on_segment(p1, p2, q1))
            || (o2 == 0 && self.on_segment(p1, q2, q1))
            || (o3 == 0 && self.on_segment(p2, p1, q2))
            || (o4 == 0 && self.on_segment(p2, q1, q2))
    }
    fn locally_inside(&self, a: usize, b: usize) -> bool {
        let (ap, an) = (self.n[a].prev, self.n[a].next);
        if self.area(ap, a, an) < 0.0 {
            self.area(a, b, an) >= 0.0 && self.area(a, ap, b) >= 0.0
        } else {
            self.area(a, b, ap) < 0.0 || self.area(a, an, b) < 0.0
        }
    }
    fn intersects_polygon(&self, a: usize, b: usize) -> bool {
        let mut p = a;
        loop {
            let pn = self.n[p].next;
            let (pi, pni, ai, bi) = (self.n[p].i, self.n[pn].i, self.n[a].i, self.n[b].i);
            if pi != ai && pni != ai && pi != bi && pni != bi && self.intersects(p, pn, a, b) {
                return true;
            }
            p = pn;
            if p == a {
                break;
            }
        }
        false
    }
    fn middle_inside(&self, a: usize, b: usize) -> bool {
        let mut p = a;
        let mut inside = false;
        let px = (self.n[a].x + self.n[b].x) / 2.0;
        let py = (self.n[a].y + self.n[b].y) / 2.0;
        loop {
            let (np, nn) = (&self.n[p], &self.n[self.n[p].next]);
            if (np.y > py) != (nn.y > py) && nn.y != np.y && px < (nn.x - np.x) * (py - np.y) / (nn.y - np.y) + np.x {
                inside = !inside;
            }
            p = np.next;
            if p == a {
                break;
            }
        }
        inside
    }
    fn is_valid_diagonal(&self, a: usize, b: usize) -> bool {
        let (an, ap, bp, bn) = (self.n[a].next, self.n[a].prev, self.n[b].prev, self.n[b].next);
        self.n[an].i != self.n[b].i
            && self.n[ap].i != self.n[b].i
            && !self.intersects_polygon(a, b)
            && ((self.locally_inside(a, b)
                && self.locally_inside(b, a)
                && self.middle_inside(a, b)
                && (truthy(self.area(ap, a, bp)) || truthy(self.area(a, bp, b))))
                || (self.equals(a, b) && self.area(ap, a, an) > 0.0 && self.area(bp, b, bn) > 0.0))
    }
    fn split_polygon(&mut self, a: usize, b: usize) -> usize {
        let (ai, ax, ay) = (self.n[a].i, self.n[a].x, self.n[a].y);
        let (bi, bx, by) = (self.n[b].i, self.n[b].x, self.n[b].y);
        let a2 = self.n.len();
        self.n.push(N { i: ai, x: ax, y: ay, prev: NIL, next: NIL, z: None, prev_z: NIL, next_z: NIL, steiner: false });
        let b2 = self.n.len();
        self.n.push(N { i: bi, x: bx, y: by, prev: NIL, next: NIL, z: None, prev_z: NIL, next_z: NIL, steiner: false });
        let an = self.n[a].next;
        let bp = self.n[b].prev;
        self.n[a].next = b;
        self.n[b].prev = a;
        self.n[a2].next = an;
        self.n[an].prev = a2;
        self.n[b2].next = a2;
        self.n[a2].prev = b2;
        self.n[bp].next = b2;
        self.n[b2].prev = bp;
        b2
    }
    fn cure_local_intersections(&mut self, start0: usize, tris: &mut Vec<usize>) -> usize {
        let mut start = start0;
        let mut p = start;
        loop {
            let a = self.n[p].prev;
            let b = self.n[self.n[p].next].next;
            if !self.equals(a, b) && self.intersects(a, p, self.n[p].next, b) && self.locally_inside(a, b) && self.locally_inside(b, a) {
                tris.push(self.n[a].i / 2);
                tris.push(self.n[p].i / 2);
                tris.push(self.n[b].i / 2);
                let pn = self.n[p].next;
                self.remove(p);
                self.remove(pn);
                p = b;
                start = b;
            }
            p = self.n[p].next;
            if p == start {
                break;
            }
        }
        self.filter_points(p, NIL)
    }
    fn split_earcut(&mut self, start: usize, tris: &mut Vec<usize>, min_x: f64, min_y: f64, inv: f64) {
        let mut a = start;
        loop {
            let mut b = self.n[self.n[a].next].next;
            while b != self.n[a].prev {
                if self.n[a].i != self.n[b].i && self.is_valid_diagonal(a, b) {
                    let mut c = self.split_polygon(a, b);
                    let an = self.n[a].next;
                    a = self.filter_points(a, an);
                    let cn = self.n[c].next;
                    c = self.filter_points(c, cn);
                    self.earcut_linked(a, tris, min_x, min_y, inv, 0);
                    self.earcut_linked(c, tris, min_x, min_y, inv, 0);
                    return;
                }
                b = self.n[b].next;
            }
            a = self.n[a].next;
            if a == start {
                break;
            }
        }
    }
    fn earcut_linked(&mut self, ear0: usize, tris: &mut Vec<usize>, min_x: f64, min_y: f64, inv: f64, pass: u8) {
        if ear0 == NIL {
            return;
        }
        let hashed = truthy(inv);
        if pass == 0 && hashed {
            self.index_curve(ear0, min_x, min_y, inv);
        }
        let mut ear = ear0;
        let mut stop = ear;
        while self.n[ear].prev != self.n[ear].next {
            let prev = self.n[ear].prev;
            let next = self.n[ear].next;
            let ok = if hashed { self.is_ear_hashed(ear, min_x, min_y, inv) } else { self.is_ear(ear) };
            if ok {
                tris.push(self.n[prev].i / 2);
                tris.push(self.n[ear].i / 2);
                tris.push(self.n[next].i / 2);
                self.remove(ear);
                ear = self.n[next].next;
                stop = self.n[next].next;
                continue;
            }
            ear = next;
            if ear == stop {
                match pass {
                    0 => {
                        let f = self.filter_points(ear, NIL);
                        self.earcut_linked(f, tris, min_x, min_y, inv, 1);
                    }
                    1 => {
                        let f = self.filter_points(ear, NIL);
                        let c = self.cure_local_intersections(f, tris);
                        self.earcut_linked(c, tris, min_x, min_y, inv, 2);
                    }
                    _ => self.split_earcut(ear, tris, min_x, min_y, inv),
                }
                break;
            }
        }
    }
    fn leftmost(&self, start: usize) -> usize {
        let mut p = start;
        let mut l = start;
        loop {
            if self.n[p].x < self.n[l].x || (self.n[p].x == self.n[l].x && self.n[p].y < self.n[l].y) {
                l = p;
            }
            p = self.n[p].next;
            if p == start {
                break;
            }
        }
        l
    }
    fn sector_contains_sector(&self, m: usize, p: usize) -> bool {
        self.area(self.n[m].prev, m, self.n[p].prev) < 0.0 && self.area(self.n[p].next, m, self.n[m].next) < 0.0
    }
    fn find_hole_bridge(&self, hole: usize, outer: usize) -> usize {
        let mut p = outer;
        let (hx, hy) = (self.n[hole].x, self.n[hole].y);
        let mut qx = f64::NEG_INFINITY;
        let mut m = NIL;
        loop {
            let (np, nn) = (&self.n[p], &self.n[self.n[p].next]);
            if hy <= np.y && hy >= nn.y && nn.y != np.y {
                let x = np.x + (hy - np.y) * (nn.x - np.x) / (nn.y - np.y);
                if x <= hx && x > qx {
                    qx = x;
                    if x == hx {
                        if hy == np.y {
                            return p;
                        }
                        if hy == nn.y {
                            return np.next;
                        }
                    }
                    m = if np.x < nn.x { p } else { np.next };
                }
            }
            p = np.next;
            if p == outer {
                break;
            }
        }
        if m == NIL {
            return NIL;
        }
        if hx == qx {
            return m;
        }
        let stop = m;
        let (mx, my) = (self.n[m].x, self.n[m].y);
        let mut tan_min = f64::INFINITY;
        p = m;
        loop {
            let np = &self.n[p];
            if hx >= np.x && np.x >= mx && hx != np.x
                && point_in_triangle(if hy < my { hx } else { qx }, hy, mx, my, if hy < my { qx } else { hx }, hy, np.x, np.y)
            {
                let tan = (hy - np.y).abs() / (hx - np.x);
                if self.locally_inside(p, hole)
                    && (tan < tan_min
                        || (tan == tan_min && (np.x > self.n[m].x || (np.x == self.n[m].x && self.sector_contains_sector(m, p)))))
                {
                    m = p;
                    tan_min = tan;
                }
            }
            p = np.next;
            if p == stop {
                break;
            }
        }
        m
    }
    fn eliminate_hole(&mut self, hole: usize, outer: usize) {
        let b = self.find_hole_bridge(hole, outer);
        if b != NIL {
            let c = self.split_polygon(b, hole);
            let bn = self.n[b].next;
            self.filter_points(b, bn);
            let cn = self.n[c].next;
            self.filter_points(c, cn);
        }
    }
}

/// earcut(data, holeIndices) — номера вершин по три. `None` — там, где JS
/// упал бы (пустое кольцо дыры: `null.next`)
fn earcut(data: &[f64], holes: &[usize]) -> Option<Vec<usize>> {
    let mut e = E { n: Vec::new() };
    let has_holes = !holes.is_empty();
    let outer_len = if has_holes { holes[0] * 2 } else { data.len() };
    let mut outer = e.linked_list(data, 0, outer_len, true);
    let mut tris = Vec::new();
    if outer == NIL || e.n[outer].next == e.n[outer].prev {
        return Some(tris);
    }
    if has_holes {
        let mut queue: Vec<usize> = Vec::new();
        for s in 0..holes.len() {
            let start = holes[s] * 2;
            let end = if s < holes.len() - 1 { holes[s + 1] * 2 } else { data.len() };
            if end <= start {
                return None;
            }
            let list = e.linked_list(data, start, end, false);
            if list == NIL {
                return None;
            }
            if list == e.n[list].next {
                e.n[list].steiner = true;
            }
            queue.push(e.leftmost(list));
        }
        {
            let en = &e;
            crate::boolean::js_sort(&mut queue, &mut |a: &usize, b: &usize| en.n[*a].x - en.n[*b].x);
        }
        for &h in &queue {
            e.eliminate_hole(h, outer);
            let on = e.n[outer].next;
            outer = e.filter_points(outer, on);
        }
    }
    let (mut min_x, mut min_y, mut inv) = (0.0, 0.0, 0.0);
    if data.len() > 80 * 2 {
        min_x = data[0];
        min_y = data[1];
        let (mut max_x, mut max_y) = (min_x, min_y);
        let mut i = 2;
        while i < outer_len {
            let (x, y) = (data[i], data[i + 1]);
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if x > max_x {
                max_x = x;
            }
            if y > max_y {
                max_y = y;
            }
            i += 2;
        }
        inv = js_max(max_x - min_x, max_y - min_y);
        inv = if inv != 0.0 { 1.0 / inv } else { 0.0 };
    }
    e.earcut_linked(outer, &mut tris, min_x, min_y, inv, 0);
    Some(tris)
}

/// `THREE.ShapeUtils.triangulateShape(contour, holes)`. Как в three, у
/// контуров выбрасывается последняя точка, совпавшая с первой (вызывающий
/// видит это по длинам — см. `popped`).
pub fn triangulate_shape(contour: &[P2], holes: &[Vec<P2>]) -> Option<Vec<[usize; 3]>> {
    let trim = |c: &[P2]| -> usize {
        let n = c.len();
        if n > 2 && c[n - 1][0] == c[0][0] && c[n - 1][1] == c[0][1] { n - 1 } else { n }
    };
    let mut data: Vec<f64> = Vec::new();
    let nc = trim(contour);
    for p in &contour[..nc] {
        data.push(p[0]);
        data.push(p[1]);
    }
    let mut idx = Vec::new();
    let mut s = nc;
    for h in holes {
        let nh = trim(h);
        idx.push(s);
        s += nh;
        for p in &h[..nh] {
            data.push(p[0]);
            data.push(p[1]);
        }
    }
    let t = earcut(&data, &idx)?;
    Some(t.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_with_hole() {
        let outer = [[0., 0.], [10., 0.], [10., 10.], [0., 10.]];
        let hole = vec![[3., 3.], [3., 7.], [7., 7.], [7., 3.]];
        let t = triangulate_shape(&outer, &[hole.clone()]).unwrap();
        let all: Vec<P2> = outer.iter().copied().chain(hole).collect();
        let mut a = 0.0;
        for f in &t {
            let (p, q, r) = (all[f[0]], all[f[1]], all[f[2]]);
            a += ((q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0])).abs() / 2.0;
        }
        assert!((a - 84.0).abs() < 1e-9, "{a}");
        assert_eq!(t.len(), 8);
    }

    #[test]
    fn to_int32_like_js() {
        assert_eq!(to_i32(3.9), 3);
        assert_eq!(to_i32(-3.9), -3);
        assert_eq!(to_i32(4294967296.0 + 5.0), 5);
        assert_eq!(to_i32(2147483648.0), -2147483648);
        assert_eq!(to_i32(f64::NAN), 0);
    }
}
