//! Математика JS как в V8 (src/base/ieee754.cc — порт fdlibm/FreeBSD), бит
//! в бит и на любой платформе. Системные `f64::cbrt`/`atan2` — другие
//! реализации: libm Rust в wasm считает cbrt по CORE-MATH, CRT Windows даёт
//! другой atan2 (на 200 тыс. случайных пар расходится 17%). Для сверки с
//! geom.js нужен ровно V8.

/// Math.cbrt из V8 (base/ieee754.cc, порт FreeBSD s_cbrt.c). f64::cbrt в
/// libm Rust — другой алгоритм (CORE-MATH, правильное округление) и может
/// разойтись в последнем бите, а от cbrt зависит размер ячейки сетки и с
/// ним порядок обхода пар.
pub fn js_cbrt(x: f64) -> f64 {
    const B1: u32 = 715094163;
    const B2: u32 = 696219795;
    const P0: f64 = 1.87595182427177009643;
    const P1: f64 = -1.88497979543377169875;
    const P2: f64 = 1.621429720105354466140;
    const P3: f64 = -0.758397934778766047437;
    const P4: f64 = 0.145996192886612446982;
    let bits = x.to_bits();
    let mut hx = (bits >> 32) as u32;
    let low = bits as u32;
    let sign = hx & 0x8000_0000;
    hx &= 0x7fff_ffff;
    if hx >= 0x7ff0_0000 {
        return x + x;
    }
    let mut t: f64;
    if hx < 0x0010_0000 {
        if (hx | low) == 0 {
            return x;
        }
        t = f64::from_bits(0x4350_0000u64 << 32); // 2**54
        t *= x;
        let high = (t.to_bits() >> 32) as u32;
        t = f64::from_bits(((sign | ((high & 0x7fff_ffff) / 3 + B2)) as u64) << 32);
    } else {
        t = f64::from_bits(((sign | (hx / 3 + B1)) as u64) << 32);
    }
    let mut r = (t * t) * (t / x);
    t = t * ((P0 + r * (P1 + r * P2)) + ((r * r) * r) * (P3 + r * P4));
    t = f64::from_bits((t.to_bits().wrapping_add(0x8000_0000)) & 0xffff_ffff_c000_0000);
    let s = t * t;
    r = x / s;
    let w = t + t;
    r = (r - t) / (w + r);
    t + t * r
}

const ATANHI: [f64; 4] = [4.63647609000806093515e-01, 7.85398163397448278999e-01, 9.82793723247329054082e-01, 1.57079632679489655800e+00];
const ATANLO: [f64; 4] = [2.26987774529616870924e-17, 3.06161699786838301793e-17, 1.39033110312309984516e-17, 6.12323399573676603587e-17];
const AT: [f64; 11] = [
    3.33333333333329318027e-01, -1.99999999998764832476e-01, 1.42857142725034663711e-01,
    -1.11111104054623557880e-01, 9.09088713343650656196e-02, -7.69187620504482999495e-02,
    6.66107313738753120669e-02, -5.83357013379057348645e-02, 4.97687799461593236017e-02,
    -3.65315727442169155270e-02, 1.62858201153657823623e-02,
];

/// Math.atan из V8 (fdlibm s_atan.c).
pub fn js_atan(x0: f64) -> f64 {
    let bits = x0.to_bits();
    let hx = (bits >> 32) as u32 as i32;
    let ix = hx & 0x7fff_ffff;
    let mut x = x0;
    if ix >= 0x4410_0000 {
        let low = bits as u32;
        if ix > 0x7ff0_0000 || (ix == 0x7ff0_0000 && low != 0) {
            return x + x; // NaN
        }
        return if hx > 0 { ATANHI[3] + ATANLO[3] } else { -ATANHI[3] - ATANLO[3] };
    }
    let id: i32;
    if ix < 0x3fdc_0000 {
        if ix < 0x3e40_0000 {
            return x; // |x| < 2^-27
        }
        id = -1;
    } else {
        x = x.abs();
        if ix < 0x3ff3_0000 {
            if ix < 0x3fe6_0000 {
                id = 0;
                x = (2.0 * x - 1.0) / (2.0 + x);
            } else {
                id = 1;
                x = (x - 1.0) / (x + 1.0);
            }
        } else if ix < 0x4003_8000 {
            id = 2;
            x = (x - 1.5) / (1.0 + 1.5 * x);
        } else {
            id = 3;
            x = -1.0 / x;
        }
    }
    let z = x * x;
    let w = z * z;
    let s1 = z * (AT[0] + w * (AT[2] + w * (AT[4] + w * (AT[6] + w * (AT[8] + w * AT[10])))));
    let s2 = w * (AT[1] + w * (AT[3] + w * (AT[5] + w * (AT[7] + w * AT[9]))));
    if id < 0 {
        return x - x * (s1 + s2);
    }
    let i = id as usize;
    let z = ATANHI[i] - ((x * (s1 + s2) - ATANLO[i]) - x);
    if hx < 0 { -z } else { z }
}

/// Math.atan2 из V8 (fdlibm e_atan2.c).
pub fn js_atan2(y: f64, x: f64) -> f64 {
    const TINY: f64 = 1.0e-300;
    const PI_O_4: f64 = 7.8539816339744827900e-01;
    const PI_O_2: f64 = 1.5707963267948965580e+00;
    const PI: f64 = 3.1415926535897931160e+00;
    const PI_LO: f64 = 1.2246467991473531772e-16;
    let (bx, by) = (x.to_bits(), y.to_bits());
    let (hx, lx) = ((bx >> 32) as u32 as i32, bx as u32);
    let (hy, ly) = ((by >> 32) as u32 as i32, by as u32);
    let ix = hx & 0x7fff_ffff;
    let iy = hy & 0x7fff_ffff;
    let nan = |i: i32, l: u32| ((i as u32) | ((l | l.wrapping_neg()) >> 31)) > 0x7ff0_0000;
    if nan(ix, lx) || nan(iy, ly) {
        return x + y;
    }
    if ((hx.wrapping_sub(0x3ff0_0000) as u32) | lx) == 0 {
        return js_atan(y); // x = 1.0
    }
    let mut m = ((hy >> 31) & 1) | ((hx >> 30) & 2);
    if ((iy as u32) | ly) == 0 {
        return match m {
            0 | 1 => y,
            2 => PI + TINY,
            _ => -PI - TINY,
        };
    }
    if ((ix as u32) | lx) == 0 {
        return if hy < 0 { -PI_O_2 - TINY } else { PI_O_2 + TINY };
    }
    if ix == 0x7ff0_0000 {
        if iy == 0x7ff0_0000 {
            return match m {
                0 => PI_O_4 + TINY,
                1 => -PI_O_4 - TINY,
                2 => 3.0 * PI_O_4 + TINY,
                _ => -3.0 * PI_O_4 - TINY,
            };
        }
        return match m {
            0 => 0.0,
            1 => -0.0,
            2 => PI + TINY,
            _ => -PI - TINY,
        };
    }
    if iy == 0x7ff0_0000 {
        return if hy < 0 { -PI_O_2 - TINY } else { PI_O_2 + TINY };
    }
    let k = (iy - ix) >> 20;
    let z;
    if k > 60 {
        z = PI_O_2 + 0.5 * PI_LO;
        m &= 1;
    } else if hx < 0 && k < -60 {
        z = 0.0;
    } else {
        z = js_atan((y / x).abs());
    }
    match m {
        0 => z,
        1 => -z,
        2 => PI - (z - PI_LO),
        _ => (z - PI_LO) - PI,
    }
}

/// Math.acos из V8 (fdlibm e_acos.c)
pub fn js_acos(x: f64) -> f64 {
    const PI: f64 = 3.14159265358979311600e+00;
    const PIO2_HI: f64 = 1.57079632679489655800e+00;
    const PIO2_LO: f64 = 6.12323399573676603587e-17;
    const PS0: f64 = 1.66666666666666657415e-01;
    const PS1: f64 = -3.25565818622400915405e-01;
    const PS2: f64 = 2.01212532134862925881e-01;
    const PS3: f64 = -4.00555345006794114027e-02;
    const PS4: f64 = 7.91534994289814532176e-04;
    const PS5: f64 = 3.47933107596021167570e-05;
    const QS1: f64 = -2.40339491173441421878e+00;
    const QS2: f64 = 2.02094576023350569471e+00;
    const QS3: f64 = -6.88283971605453293030e-01;
    const QS4: f64 = 7.70381505559019352791e-02;
    let bits = x.to_bits();
    let hx = (bits >> 32) as u32 as i32;
    let ix = hx & 0x7fff_ffff;
    let pq = |z: f64| -> f64 {
        let p = z * (PS0 + z * (PS1 + z * (PS2 + z * (PS3 + z * (PS4 + z * PS5)))));
        let q = 1.0 + z * (QS1 + z * (QS2 + z * (QS3 + z * QS4)));
        p / q
    };
    if ix >= 0x3ff0_0000 {
        let lx = bits as u32;
        if ((ix - 0x3ff0_0000) as u32 | lx) == 0 {
            return if hx > 0 { 0.0 } else { PI + 2.0 * PIO2_LO };
        }
        return (x - x) / (x - x);
    }
    if ix < 0x3fe0_0000 {
        if ix <= 0x3c60_0000 {
            return PIO2_HI + PIO2_LO;
        }
        let z = x * x;
        let r = pq(z);
        return PIO2_HI - (x - (PIO2_LO - x * r));
    }
    if hx < 0 {
        let z = (1.0 + x) * 0.5;
        let s = z.sqrt();
        let r = pq(z);
        let w = r * s - PIO2_LO;
        return PI - 2.0 * (s + w);
    }
    let z = (1.0 - x) * 0.5;
    let s = z.sqrt();
    let df = f64::from_bits(s.to_bits() & 0xffff_ffff_0000_0000);
    let c = (z - df * df) / (s + df);
    let r = pq(z);
    let w = r * s + c;
    2.0 * (df + w)
}

/// Math.asin из V8 (fdlibm e_asin.c)
pub fn js_asin(x: f64) -> f64 {
    const PIO2_HI: f64 = 1.57079632679489655800e+00;
    const PIO2_LO: f64 = 6.12323399573676603587e-17;
    const PIO4_HI: f64 = 7.85398163397448278999e-01;
    const PS0: f64 = 1.66666666666666657415e-01;
    const PS1: f64 = -3.25565818622400915405e-01;
    const PS2: f64 = 2.01212532134862925881e-01;
    const PS3: f64 = -4.00555345006794114027e-02;
    const PS4: f64 = 7.91534994289814532176e-04;
    const PS5: f64 = 3.47933107596021167570e-05;
    const QS1: f64 = -2.40339491173441421878e+00;
    const QS2: f64 = 2.02094576023350569471e+00;
    const QS3: f64 = -6.88283971605453293030e-01;
    const QS4: f64 = 7.70381505559019352791e-02;
    let bits = x.to_bits();
    let hx = (bits >> 32) as u32 as i32;
    let ix = hx & 0x7fff_ffff;
    let pq = |t: f64| -> (f64, f64) {
        (t * (PS0 + t * (PS1 + t * (PS2 + t * (PS3 + t * (PS4 + t * PS5))))), 1.0 + t * (QS1 + t * (QS2 + t * (QS3 + t * QS4))))
    };
    if ix >= 0x3ff0_0000 {
        let lx = bits as u32;
        if ((ix - 0x3ff0_0000) as u32 | lx) == 0 {
            return x * PIO2_HI + x * PIO2_LO;
        }
        return (x - x) / (x - x);
    }
    if ix < 0x3fe0_0000 {
        if ix < 0x3e40_0000 {
            return x;
        }
        let t = x * x;
        let (p, q) = pq(t);
        let w = p / q;
        return x + x * w;
    }
    let w = 1.0 - x.abs();
    let t = w * 0.5;
    let (p, q) = pq(t);
    let s = t.sqrt();
    let t = if ix >= 0x3FEF_3333 {
        let w = p / q;
        PIO2_HI - (2.0 * (s + s * w) - PIO2_LO)
    } else {
        let w = f64::from_bits(s.to_bits() & 0xffff_ffff_0000_0000);
        let c = (t - w * w) / (s + w);
        let r = p / q;
        let p = 2.0 * s * r - (PIO2_LO - 2.0 * c);
        let q = PIO4_HI - 2.0 * w;
        PIO4_HI - (p - q)
    };
    if hx > 0 { t } else { -t }
}

// ---- sin/cos: fdlibm (FreeBSD k_sin.c, k_cos.c, e_rem_pio2.c, средняя ветка) ----
// V8 13 считает Math.sin/cos иначе (libm из glibc): на 333 тыс. значений
// расходится в 0.8% случаев, не больше чем на один последний бит. Команды
// округляют координаты тел до 0.001 мм (или пишут в float32) — после этого
// не разошлось ни одно значение. Здесь — fdlibm: одинаково на всех
// платформах (wasm и нативно). Аргументы больше 2^20·π/2 средняя ветка
// сводит неточно — построителям тел такие углы не нужны.
fn k_sin(x: f64, y: f64, iy: i32) -> f64 {
    const S1: f64 = -1.66666666666666324348e-01; const S2: f64 = 8.33333333332248946124e-03;
    const S3: f64 = -1.98412698298579493134e-04; const S4: f64 = 2.75573137070700676789e-06;
    const S5: f64 = -2.50507602534068634195e-08; const S6: f64 = 1.58969099521155010221e-10;
    let z = x * x; let w = z * z;
    let r = S2 + z * (S3 + z * S4) + z * w * (S5 + z * S6);
    let v = z * x;
    if iy == 0 { x + v * (S1 + z * r) } else { x - ((z * (0.5 * y - v * r) - y) - v * S1) }
}
fn k_cos(x: f64, y: f64) -> f64 {
    const C1: f64 = 4.16666666666666019037e-02; const C2: f64 = -1.38888888888741095749e-03;
    const C3: f64 = 2.48015872894767294178e-05; const C4: f64 = -2.75573143513906633035e-07;
    const C5: f64 = 2.08757232129817482790e-09; const C6: f64 = -1.13596475577881948265e-11;
    let z = x * x; let w = z * z;
    let r = z * (C1 + z * (C2 + z * C3)) + w * w * (C4 + z * (C5 + z * C6));
    let hz = 0.5 * z; let w = 1.0 - hz;
    w + (((1.0 - w) - hz) + (z * r - x * y))
}
fn rem_pio2(x: f64) -> (i32, f64, f64) {
    const INVPIO2: f64 = 6.36619772367581382433e-01; const PIO2_1: f64 = 1.57079632673412561417e+00;
    const PIO2_1T: f64 = 6.07710050650619224932e-11; const PIO2_2: f64 = 6.07710050630396597660e-11;
    const PIO2_2T: f64 = 2.02226624879595063154e-21; const PIO2_3: f64 = 2.02226624871116645580e-21;
    const PIO2_3T: f64 = 8.47842766036889956997e-32;
    let hx = (x.to_bits() >> 32) as u32 as i32; let ix = hx & 0x7fffffff;
    let n = (x * INVPIO2 + 6755399441055744.0) - 6755399441055744.0; // rint (FreeBSD medium)
    let n_i = n as i32;
    let mut r = x - n * PIO2_1; let mut w = n * PIO2_1T;
    let mut y0 = r - w;
    let j = ix >> 20;
    let i = j - (((y0.to_bits() >> 52) as i32) & 0x7ff);
    if i > 16 { let t = r; w = n * PIO2_2; r = t - w; w = n * PIO2_2T - ((t - r) - w); y0 = r - w;
        let i = j - (((y0.to_bits() >> 52) as i32) & 0x7ff);
        if i > 49 { let t = r; w = n * PIO2_3; r = t - w; w = n * PIO2_3T - ((t - r) - w); y0 = r - w; } }
    let y1 = (r - y0) - w;
    (n_i, y0, y1)
}
pub fn js_sin(x: f64) -> f64 {
    let ix = ((x.to_bits() >> 32) as u32 as i32) & 0x7fffffff;
    if ix <= 0x3fe921fb { if ix < 0x3e500000 { return x; } return k_sin(x, 0.0, 0); }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 { 0 => k_sin(y0, y1, 1), 1 => k_cos(y0, y1), 2 => -k_sin(y0, y1, 1), _ => -k_cos(y0, y1) }
}
pub fn js_cos(x: f64) -> f64 {
    let ix = ((x.to_bits() >> 32) as u32 as i32) & 0x7fffffff;
    if ix <= 0x3fe921fb { if ix < 0x3e46a09e { return 1.0; } return k_cos(x, 0.0); }
    let (n, y0, y1) = rem_pio2(x);
    match n & 3 { 0 => k_cos(y0, y1), 1 => -k_sin(y0, y1, 1), 2 => -k_cos(y0, y1), _ => k_sin(y0, y1, 1) }
}

// fdlibm k_tan.c (FreeBSD): tan на [-π/4, π/4] с поправкой y; iy = 1 — tan, -1 — −1/tan
fn k_tan(x0: f64, y0: f64, iy: i32) -> f64 {
    const T: [f64; 13] = [
        3.33333333333334091986e-01, 1.33333333333201242699e-01, 5.39682539762260521377e-02,
        2.18694882948595424599e-02, 8.86323982359930005737e-03, 3.59207910759131235356e-03,
        1.45620945432529025516e-03, 5.88041240820264096874e-04, 2.46463134818469906812e-04,
        7.81794442939557092300e-05, 7.14072491382608190305e-05, -1.85586374855275456654e-05,
        2.59073051863633712884e-05,
    ];
    const PIO4: f64 = 7.85398163397448278999e-01;
    const PIO4LO: f64 = 3.06161699786838301793e-17;
    let (mut x, mut y) = (x0, y0);
    let hx = (x.to_bits() >> 32) as u32 as i32;
    let ix = hx & 0x7fff_ffff;
    let big = ix >= 0x3FE5_9428;
    if big {
        if hx < 0 {
            x = -x;
            y = -y;
        }
        let z = PIO4 - x;
        let w = PIO4LO - y;
        x = z + w;
        y = 0.0;
    }
    let z = x * x;
    let w = z * z;
    let mut r = T[1] + w * (T[3] + w * (T[5] + w * (T[7] + w * (T[9] + w * T[11]))));
    let v = z * (T[2] + w * (T[4] + w * (T[6] + w * (T[8] + w * (T[10] + w * T[12])))));
    let s = z * x;
    r = y + z * (s * (r + v) + y);
    r += T[0] * s;
    let w = x + r;
    if big {
        let v = iy as f64;
        return (1 - ((hx >> 30) & 2)) as f64 * (v - 2.0 * (x - (w * w / (w + v) - r)));
    }
    if iy == 1 {
        return w;
    }
    let z = f64::from_bits(w.to_bits() & 0xffff_ffff_0000_0000);
    let v = r - (z - x);
    let a = -1.0 / w;
    let t = f64::from_bits(a.to_bits() & 0xffff_ffff_0000_0000);
    let s = 1.0 + t * z;
    t + a * (s + t * v)
}

/// Math.tan (fdlibm s_tan.c)
pub fn js_tan(x: f64) -> f64 {
    let ix = ((x.to_bits() >> 32) as u32 as i32) & 0x7fff_ffff;
    if ix <= 0x3fe9_21fb {
        if ix < 0x3e40_0000 {
            return x;
        }
        return k_tan(x, 0.0, 1);
    }
    if ix >= 0x7ff0_0000 {
        return x - x;
    }
    let (n, y0, y1) = rem_pio2(x);
    k_tan(y0, y1, 1 - ((n & 1) << 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// js_cbrt = Math.cbrt из Node (V8) бит в бит; значения сняты в Node
    #[test]
    fn cbrt_like_v8() {
        let cases: [(u64, u64); 32] = [
            (0x12688b70e62bu64, 0x2a7a9d1b0b5d7427u64),
            (0x13c4u64, 0x29d12afa9fbb35bau64),
            (0x403b000000000000u64, 0x4008000000000000u64),
            (0x3f50624dd2f1a9fcu64, 0x3fb999999999999au64),
            (0x40934a456d5cfaadu64, 0x4025748fca6927a7u64),
            (0xc020000000089706u64, 0xc00000000002dd02u64),
            (0x4390a741a4627800u64, 0x41246df1e6712b8du64),
            (0x3e5fe56a283ce005u64, 0x3f695ef41802a30eu64),
            (0x42b6094cda37f206u64, 0x40dc42218647024eu64),
            (0x3fd7d1e2cccccccdu64, 0x3fe704a336e21364u64),
            (0x42609609af6319b0u64, 0x40c0316a0154eb62u64),
            (0xc2b480f0f7d5147au64, 0xc0db965efffd85c8u64),
            (0xbda3df29cc7a3d18u64, 0xbf2b4d0e572ac658u64),
            (0x3cff32fafccb448bu64, 0x3ef3fd38923d817du64),
            (0x3c983adcdcaee7cfu64, 0x3ed25facefac16bfu64),
            (0xc0d644299fb68000u64, 0xc03c5b3467db4724u64),
            (0x41c298d85bb8fe00u64, 0x408ab44d9cc993afu64),
            (0x3cf3def67c9a70aau64, 0x3ef132c585c105f1u64),
            (0x3fa049a523d70a3eu64, 0x3fd44761cff639f6u64),
            (0xc201e677f598a6ffu64, 0xc0a09c211b24ac0bu64),
            (0xc1ab8c3663b33800u64, 0xc0832d3fd7ca588au64),
            (0xbca624e62479d524u64, 0xbed67714e9f75599u64),
            (0x414fc6897d7a0c00u64, 0x40641c8ab5dbd2b5u64),
            (0x41c0c8f90bef1400u64, 0x4089cea493e70539u64),
            (0x415470edc4f28000u64, 0x4065dfb3ad8b7c23u64),
            (0xbec6211b60ae9681u64, 0xbf8c4c4afa0ec21fu64),
            (0xc097650b11800000u64, 0xc026e15dfd08f2e1u64),
            (0x3e41d73d940a3894u64, 0x3f609769fb88a22eu64),
            (0x3ea072aa418789cdu64, 0x3f8025ded70820a5u64),
            (0x4016fa5b00000000u64, 0x3ffca7bc851a79b1u64),
            (0xbf504aac083126e9u64, 0xbfb98d44baf4be79u64),
            (0x3f31f5f6113404ebu64, 0x3fb0a0ea75ad0458u64)
        ];
        for (x, want) in cases {
            assert_eq!(js_cbrt(f64::from_bits(x)).to_bits(), want, "cbrt({})", f64::from_bits(x));
        }
    }

    #[test]
    fn sin_cos_basics() {
        assert_eq!(js_sin(0.0), 0.0);
        assert_eq!(js_cos(0.0), 1.0);
        assert!((js_sin(std::f64::consts::FRAC_PI_2) - 1.0).abs() < 1e-16);
        assert!((js_cos(std::f64::consts::PI) + 1.0).abs() < 1e-16);
        assert!((js_sin(1.0) - 0.8414709848078965).abs() < 1e-16);
    }

    /// js_atan2 = Math.atan2 из Node (V8); полная сверка — 200 тыс. пар (README)
    #[test]
    fn atan2_specials() {
        assert_eq!(js_atan2(0.0, -1.0), std::f64::consts::PI);
        assert_eq!(js_atan2(1.0, 0.0), std::f64::consts::FRAC_PI_2);
        assert_eq!(js_atan2(-1.0, -1.0), -3.0 * std::f64::consts::FRAC_PI_4);
        assert!(js_atan2(f64::NAN, 1.0).is_nan());
    }
}
