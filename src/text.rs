//! Плоский текст для документа без вкладки (doc.rs), бит в бит с app.js:
//! раскладка строки (`textLayout`), клетки шрифта 5×7 на мелкой сетке с
//! мостиками (`textCellsOf`, `textCellsFine`), контур букв отрезками
//! (`outlineSegs` в `placeTextAt`) и тело букв по клеткам (`buildTextSolid`).
//! Таблица шрифта и имена знаков — в конце файла (из app.js).

use crate::solids::V3;
use std::collections::{HashMap, HashSet};

pub struct Item {
    pub ch: Option<char>,
    pub sym: Option<String>,
    pub x: i64,
}

/// textLayout(str): буквы и знаки по колонкам; adv — ширина в колонках.
/// {prop} включает пропорциональный шаг (буква занимает свою ширину + 1
/// колонка просвета, пробел — 3), {mono} возвращает ровный шаг 6; сами
/// переключатели ничего не печатают
pub fn layout(s: &str) -> Result<(Vec<Item>, i64), String> {
    let ch: Vec<char> = s.chars().collect();
    let (mut items, mut x) = (Vec::new(), 0i64);
    let mut prop = false;
    let mut i = 0;
    while i < ch.len() {
        if ch[i] == '{' {
            // ch.indexOf('}', i)
            if let Some(j) = (i..ch.len()).find(|&j| ch[j] == '}').filter(|&j| j > i) {
                let name: String = ch[i + 1..j].iter().collect::<String>().to_lowercase();
                if name == "prop" || name == "mono" {
                    prop = name == "prop";
                    i = j + 1;
                    continue;
                }
                if !SYMBOLS.contains(&name.as_str()) {
                    let known: Vec<String> = SYMBOLS.iter().map(|k| format!("{{{k}}}")).collect();
                    return Err(format!("unknown symbol {{{name}}} — known: {}", known.join(", ")));
                }
                items.push(Item { ch: None, sym: Some(name), x });
                x += 8;
                i = j + 1;
                continue;
            }
        }
        let c = ch[i];
        if prop {
            if let Some((lo, hi)) = ink_cols(c) {
                items.push(Item { ch: Some(c), sym: None, x: x - lo });
                x += hi - lo + 2;
            } else {
                items.push(Item { ch: Some(c), sym: None, x });
                x += if c == ' ' { 3 } else { 6 };
            }
        } else {
            items.push(Item { ch: Some(c), sym: None, x });
            x += 6;
        }
        i += 1;
    }
    Ok((items, x))
}

/// крайние закрашенные колонки буквы (0 — левая), None — пустая или нет в шрифте
fn ink_cols(c: char) -> Option<(i64, i64)> {
    let g = glyph(c)?;
    let m = g.iter().fold(0u8, |a, &r| a | r) & 0x1f;
    if m == 0 || c == ' ' {
        return None;
    }
    let lo = (0..5).find(|&col| m & (1 << (4 - col)) != 0)? as i64;
    let hi = (0..5).rev().find(|&col| m & (1 << (4 - col)) != 0)? as i64;
    Some((lo, hi))
}

fn glyph(c: char) -> Option<&'static [u8; 7]> {
    FONT57.iter().find(|(k, _)| *k == c).map(|(_, g)| g)
}

pub fn has_ink(s: &str) -> bool {
    layout(s).map(|(it, _)| it.iter().any(|i| i.sym.is_some() || i.ch.is_some_and(|c| glyph(c).is_some() && c != ' '))).unwrap_or(false)
}
pub fn has_symbols(s: &str) -> bool {
    layout(s).map(|(it, _)| it.iter().any(|i| i.sym.is_some())).unwrap_or(false)
}

/// множество клеток в порядке добавления (Set JS)
#[derive(Default)]
pub struct Cells {
    pub list: Vec<(i64, i64)>,
    has: HashSet<(i64, i64)>,
}
impl Cells {
    pub fn add(&mut self, c: (i64, i64)) {
        if self.has.insert(c) {
            self.list.push(c);
        }
    }
    pub fn has(&self, x: i64, y: i64) -> bool {
        self.has.contains(&(x, y))
    }
    pub fn len(&self) -> usize {
        self.list.len()
    }
}

fn cells_of(s: &str) -> Cells {
    let mut cells = Cells::default();
    let Ok((items, _)) = layout(s) else { return cells };
    for it in items {
        let Some(c) = it.ch else { continue };
        let Some(g) = glyph(c) else { continue };
        if c == ' ' {
            continue;
        }
        for r in 0..7 {
            for col in 0..5 {
                if g[r] & (1 << (4 - col)) != 0 {
                    cells.add((it.x + col as i64, 6 - r as i64));
                }
            }
        }
    }
    cells
}

/// textCellsFine: клетки вдвое мельче, в угловых стыках — мостики
pub fn cells_fine(s: &str) -> Cells {
    let cells = cells_of(s);
    let mut fine = Cells::default();
    for &(x, y) in &cells.list {
        for a in 0..2 {
            for b in 0..2 {
                fine.add((2 * x + a, 2 * y + b));
            }
        }
    }
    for &(x, y) in &cells.list {
        if cells.has(x + 1, y + 1) && !cells.has(x + 1, y) && !cells.has(x, y + 1) {
            fine.add((2 * x + 2, 2 * y + 1));
        }
        if cells.has(x - 1, y + 1) && !cells.has(x - 1, y) && !cells.has(x, y + 1) {
            fine.add((2 * x - 1, 2 * y + 1));
        }
    }
    fine
}

/// базис текста на грани: u — вдоль строки, v — «вверх»
pub fn basis(n: V3) -> (V3, V3) {
    use crate::solids::{cross, normalize};
    let u = if n[2].abs() > 0.9 { [1.0, 0.0, 0.0] } else { normalize(cross([0.0, 0.0, 1.0], n)) };
    (u, normalize(cross(n, u)))
}

/// P + u·(gx·s) + v·(gy·s) (+ n·h), как цепочка addScaledVector
#[allow(clippy::too_many_arguments)]
fn at(p: V3, u: V3, v: V3, n: V3, s: f64, gx: i64, gy: i64, h: Option<f64>) -> V3 {
    let (a, b) = (gx as f64 * s, gy as f64 * s);
    let mut q = [p[0] + u[0] * a, p[1] + u[1] * a, p[2] + u[2] * a];
    q = [q[0] + v[0] * b, q[1] + v[1] * b, q[2] + v[2] * b];
    if let Some(h) = h {
        q = [q[0] + n[0] * h, q[1] + n[1] * h, q[2] + n[2] * h];
    }
    q
}

/// textCellRuns: граничные рёбра клеток, слитые в отрезки по строкам и
/// столбцам, в клетках сетки [x0, y0, x1, y1]
pub fn cell_runs(cells: &Cells) -> Vec<(i64, i64, i64, i64)> {
    // Map и Set в порядке добавления
    let mut hk: Vec<i64> = Vec::new();
    let mut hm: HashMap<i64, Vec<i64>> = HashMap::new();
    let mut vk: Vec<i64> = Vec::new();
    let mut vm: HashMap<i64, Vec<i64>> = HashMap::new();
    let put = |keys: &mut Vec<i64>, m: &mut HashMap<i64, Vec<i64>>, k: i64, x: i64| {
        let e = m.entry(k).or_insert_with(|| {
            keys.push(k);
            Vec::new()
        });
        if !e.contains(&x) {
            e.push(x);
        }
    };
    for &(gx, gy) in &cells.list {
        if !cells.has(gx, gy - 1) {
            put(&mut hk, &mut hm, gy, gx);
        }
        if !cells.has(gx, gy + 1) {
            put(&mut hk, &mut hm, gy + 1, gx);
        }
        if !cells.has(gx - 1, gy) {
            put(&mut vk, &mut vm, gx, gy);
        }
        if !cells.has(gx + 1, gy) {
            put(&mut vk, &mut vm, gx + 1, gy);
        }
    }
    let runs = |set: &[i64]| {
        let mut a = set.to_vec();
        a.sort();
        let mut r = Vec::new();
        let (mut s0, mut prev) = (a[0], a[0]);
        for i in 1..=a.len() {
            if i < a.len() && a[i] == prev + 1 {
                prev = a[i];
                continue;
            }
            r.push((s0, prev + 1));
            if i < a.len() {
                s0 = a[i];
                prev = a[i];
            }
        }
        r
    };
    let mut out = Vec::new();
    for gy in &hk {
        for (x0, x1) in runs(&hm[gy]) {
            out.push((x0, *gy, x1, *gy));
        }
    }
    for gx in &vk {
        for (y0, y1) in runs(&vm[gx]) {
            out.push((*gx, y0, *gx, y1));
        }
    }
    out
}

/// точка клетки P + u·(gx·s) + v·(gy·s)
pub fn cell_pt(p: V3, u: V3, v: V3, s: f64, gx: i64, gy: i64) -> V3 {
    at(p, u, v, [0.0; 3], s, gx, gy, None)
}

/// outlineSegs: контур букв отрезками
pub fn outline_segs(cells: &Cells, p: V3, u: V3, v: V3, s: f64) -> Vec<(V3, V3)> {
    cell_runs(cells).into_iter().map(|(x0, y0, x1, y1)| (cell_pt(p, u, v, s, x0, y0), cell_pt(p, u, v, s, x1, y1))).collect()
}

/// textLetterGroups(cells): связные группы клеток (4-соседство), клетки
/// каждой — в порядке обхода, как Set во вкладке
pub fn letter_group_list(cells: &Cells) -> Vec<Cells> {
    let mut seen: HashSet<(i64, i64)> = HashSet::new();
    let mut groups = Vec::new();
    for &k in &cells.list {
        if !seen.insert(k) {
            continue;
        }
        let mut g = Cells::default();
        g.add(k);
        let mut st = vec![k];
        while let Some((x, y)) = st.pop() {
            for q in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if cells.has(q.0, q.1) && seen.insert(q) {
                    g.add(q);
                    st.push(q);
                }
            }
        }
        groups.push(g);
    }
    groups
}
pub fn letter_groups(cells: &Cells) -> usize {
    letter_group_list(cells).len()
}

/// buildTextSolid: крышка и дно по клеткам, стенки — на границе с пустыми
#[allow(clippy::too_many_arguments)]
pub fn build_solid(p: V3, u: V3, v: V3, n: V3, cells: &Cells, s: f64, above: f64, below: f64) -> Vec<[V3; 3]> {
    let a = |gx, gy, h| at(p, u, v, n, s, gx, gy, Some(h));
    let mut tris = Vec::new();
    for &(gx, gy) in &cells.list {
        let (t00, t10, t11, t01) = (a(gx, gy, above), a(gx + 1, gy, above), a(gx + 1, gy + 1, above), a(gx, gy + 1, above));
        let (b00, b10, b11, b01) = (a(gx, gy, -below), a(gx + 1, gy, -below), a(gx + 1, gy + 1, -below), a(gx, gy + 1, -below));
        tris.push([t00, t10, t11]);
        tris.push([t00, t11, t01]);
        tris.push([b00, b11, b10]);
        tris.push([b00, b01, b11]);
        if !cells.has(gx, gy - 1) {
            tris.push([b00, b10, t10]);
            tris.push([b00, t10, t00]);
        }
        if !cells.has(gx + 1, gy) {
            tris.push([b10, b11, t11]);
            tris.push([b10, t11, t10]);
        }
        if !cells.has(gx, gy + 1) {
            tris.push([b11, b01, t01]);
            tris.push([b11, t01, t11]);
        }
        if !cells.has(gx - 1, gy) {
            tris.push([b01, b00, t00]);
            tris.push([b01, t00, t01]);
        }
    }
    tris
}

/// FONT57 из app.js: бит 4 — левая колонка
pub const FONT57: [(char, [u8; 7]); 39] = [
    ('0', [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E]),
    ('1', [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E]),
    ('2', [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F]),
    ('3', [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E]),
    ('4', [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02]),
    ('5', [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E]),
    ('6', [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E]),
    ('7', [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08]),
    ('8', [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E]),
    ('9', [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C]),
    ('A', [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11]),
    ('B', [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E]),
    ('C', [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E]),
    ('D', [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E]),
    ('E', [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F]),
    ('F', [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10]),
    ('G', [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F]),
    ('H', [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11]),
    ('I', [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E]),
    ('J', [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C]),
    ('K', [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11]),
    ('L', [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F]),
    ('M', [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11]),
    ('N', [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11]),
    ('O', [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E]),
    ('P', [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10]),
    ('Q', [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D]),
    ('R', [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11]),
    ('S', [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E]),
    ('T', [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04]),
    ('U', [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E]),
    ('V', [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04]),
    ('W', [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A]),
    ('X', [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11]),
    ('Y', [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04]),
    ('Z', [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F]),
    ('-', [0x00, 0x00, 0x00, 0x0E, 0x00, 0x00, 0x00]),
    ('.', [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C]),
    (' ', [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00]),
];
/// имена знаков SYMBOLS в порядке объявления
pub const SYMBOLS: [&str; 3] = ["triskele", "spiral", "swirl"];

/// силуэт знака {swirl} (SYMBOLS.swirl.outline из app.js)
pub const SWIRL: [&[[f64; 2]]; 1] = [
    &[[0.043, 0.9889], [0.1227, 0.9881], [0.1631, 0.9815], [0.2138, 0.9618], [0.2424, 0.9421], [0.2647, 0.9156], [0.2712, 0.8842], [0.2704, 0.8523], [0.2669, 0.8368], [0.2612, 0.8218], [0.2504, 0.8063], [0.223, 0.7822], [0.1729, 0.7573], [0.1373, 0.7543], [-0.0105, 0.7531], [-0.1101, 0.7436], [-0.179, 0.7305], [-0.2276, 0.7172], [-0.2751, 0.6992], [-0.321, 0.6769], [-0.3649, 0.6508], [-0.4063, 0.6213], [-0.4597, 0.5755], [-0.5117, 0.5213], [-0.5578, 0.4595], [-0.5767, 0.4265], [-0.6287, 0.3032], [-0.6516, 0.2283], [-0.6736, 0.1147], [-0.6758, -0.0219], [-0.6721, -0.0782], [-0.646, -0.1902], [-0.633, -0.2283], [-0.5648, -0.3846], [-0.542, -0.4243], [-0.5153, -0.4619], [-0.4532, -0.5299], [-0.4057, -0.5712], [-0.3242, -0.6279], [-0.2363, -0.6711], [-0.1434, -0.7019], [-0.0471, -0.7209], [0.0512, -0.7291], [0.1499, -0.7272], [0.2247, -0.715], [0.3005, -0.6936], [0.3745, -0.6633], [0.4444, -0.6247], [0.5073, -0.5781], [0.5608, -0.5239], [0.5975, -0.4741], [0.6306, -0.422], [0.6785, -0.3198], [0.6986, -0.2431], [0.7014, -0.1151], [0.6971, -0.0502], [0.6875, 0.0138], [0.6714, 0.0758], [0.642, 0.146], [0.606, 0.2084], [0.5631, 0.2625], [0.4995, 0.3184], [0.4995, 0.3286], [0.3656, 0.3785], [0.302, 0.3901], [0.2377, 0.3925], [0.1732, 0.3867], [0.1092, 0.374], [0.0389, 0.3524], [-0.0322, 0.3171], [-0.0787, 0.2879], [-0.1184, 0.258], [-0.1549, 0.2241], [-0.1874, 0.1866], [-0.2148, 0.1454], [-0.2363, 0.1009], [-0.2508, 0.0529], [-0.2527, -0.0139], [-0.2513, -0.038], [-0.2414, -0.0824], [-0.2051, -0.158], [-0.1635, -0.2166], [-0.0967, -0.2861], [-0.0655, -0.313], [-0.0323, -0.3362], [0.0033, -0.3547], [0.0415, -0.3672], [0.0826, -0.3727], [0.1368, -0.3682], [0.161, -0.3614], [0.2064, -0.3374], [0.2367, -0.3107], [0.2538, -0.2855], [0.2596, -0.2686], [0.2698, -0.2686], [0.2762, -0.2162], [0.2673, -0.1653], [0.2359, -0.1372], [0.2112, -0.1265], [0.1963, -0.1237], [0.102, -0.1237], [0.0609, -0.1188], [0.0231, -0.1033], [0.0044, -0.09], [-0.0135, -0.0695], [-0.016, -0.0543], [-0.0262, -0.0543], [-0.0361, -0.0147], [-0.0368, 0.0249], [-0.026, 0.0642], [0.0001, 0.0986], [0.0338, 0.1244], [0.072, 0.1456], [0.1138, 0.1524], [0.1985, 0.1527], [0.2445, 0.1455], [0.2877, 0.1323], [0.3288, 0.1133], [0.3686, 0.0885], [0.4077, 0.058], [0.4483, 0.0099], [0.4637, -0.0168], [0.4755, -0.0452], [0.4834, -0.0752], [0.4869, -0.1068], [0.4822, -0.1707], [0.4675, -0.2359], [0.4442, -0.3003], [0.4136, -0.3618], [0.3772, -0.4183], [0.3362, -0.4677], [0.3059, -0.4913], [0.2728, -0.5105], [0.2376, -0.526], [0.1154, -0.5627], [0.0734, -0.5696], [0.0309, -0.5711], [-0.0451, -0.5676], [-0.0786, -0.5627], [-0.1109, -0.5543], [-0.14, -0.5417], [-0.164, -0.5239], [-0.1991, -0.5079], [-0.2247, -0.4908], [-0.2973, -0.4251], [-0.3436, -0.3655], [-0.3811, -0.2999], [-0.4101, -0.2297], [-0.4309, -0.1563], [-0.4438, -0.0813], [-0.4471, -0.0033], [-0.4415, 0.074], [-0.4244, 0.1499], [-0.4061, 0.2008], [-0.3887, 0.2379], [-0.3456, 0.3064], [-0.2809, 0.3809], [-0.2171, 0.439], [-0.1455, 0.4869], [-0.1071, 0.5064], [-0.0569, 0.5263], [0.0442, 0.5559], [0.1494, 0.5734], [0.2566, 0.5784], [0.3635, 0.5705], [0.4678, 0.5491], [0.5672, 0.5139], [0.6221, 0.485], [0.6736, 0.4518], [0.7213, 0.4139], [0.7646, 0.3713], [0.8031, 0.3239], [0.8559, 0.2375], [0.862, 0.2061], [0.8722, 0.2061], [0.891, 0.1388], [0.9107, 0.0456], [0.9211, -0.0376], [0.9176, -0.121], [0.9024, -0.2037], [0.8779, -0.2847], [0.8466, -0.3631], [0.7882, -0.4807], [0.7549, -0.5326], [0.6864, -0.6249], [0.6303, -0.6889], [0.5685, -0.7473], [0.4931, -0.8071], [0.4267, -0.8511], [0.3568, -0.8894], [0.2464, -0.9386], [0.148, -0.9679], [0.0737, -0.98], [-0.0206, -0.9889], [-0.0941, -0.9878], [-0.198, -0.9766], [-0.2745, -0.9616], [-0.3482, -0.9346], [-0.4193, -0.9016], [-0.4193, -0.8914], [-0.4506, -0.8829], [-0.4891, -0.8608], [-0.5907, -0.7799], [-0.6245, -0.747], [-0.6849, -0.6755], [-0.7384, -0.597], [-0.7716, -0.5421], [-0.8364, -0.3843], [-0.8563, -0.3222], [-0.8977, -0.1266], [-0.9122, -0.0399], [-0.9195, 0.0478], [-0.9196, 0.1623], [-0.907, 0.2288], [-0.8836, 0.2927], [-0.8439, 0.3764], [-0.7887, 0.4652], [-0.7347, 0.5441], [-0.6734, 0.6238], [-0.5883, 0.7203], [-0.5255, 0.7768], [-0.4291, 0.8522], [-0.3778, 0.8847], [-0.3242, 0.9132], [-0.2683, 0.9372], [-0.193, 0.9615], [-0.1254, 0.9775], [-0.0586, 0.9855]],
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mono_step_is_six() {
        let (it, adv) = layout("IAI").unwrap();
        assert_eq!(it.iter().map(|i| i.x).collect::<Vec<_>>(), vec![0, 6, 12]);
        assert_eq!(adv, 18);
    }

    #[test]
    fn prop_gives_each_letter_its_width() {
        // I — 3 колонки (1..3), A — 5: просвет между буквами всегда 1 колонка
        let (it, adv) = layout("{prop}IAI").unwrap();
        assert_eq!(it.len(), 3);
        assert_eq!(it.iter().map(|i| i.x).collect::<Vec<_>>(), vec![-1, 4, 9]);
        assert_eq!(adv, 4 + 6 + 4);
        let c = cells_of("{prop}IAI");
        let xs: Vec<i64> = c.list.iter().map(|p| p.0).collect();
        assert_eq!(*xs.iter().min().unwrap(), 0);
        assert_eq!(*xs.iter().max().unwrap(), adv - 2);
        // пробел — 3 колонки, {mono} возвращает шаг 6
        assert_eq!(layout("{prop}A A").unwrap().1, 6 + 3 + 6);
        assert_eq!(layout("{prop}A{mono}A").unwrap().1, 6 + 6);
        assert!(layout("{nope}").is_err());
    }
}
