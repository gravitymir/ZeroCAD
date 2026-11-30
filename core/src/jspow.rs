//! `x ** n` (Math.pow) для небольших целых n ≥ 0 — как в V8: точное
//! значение, округлённое один раз к ближайшему (чётному). Сверено со
//! значениями вкладки (tests/core/fixtures/pow_v8.json): V8 на целых
//! степенях округляет точно, а простые произведения x·x·x·x и порт fdlibm
//! расходятся с ним в последнем бите.

/// большое целое: слова по 64 бита, младшее первым
fn mul(a: &[u64], b: &[u64]) -> Vec<u64> {
    let mut out = vec![0u64; a.len() + b.len()];
    for (i, &x) in a.iter().enumerate() {
        let mut carry: u128 = 0;
        for (j, &y) in b.iter().enumerate() {
            let t = out[i + j] as u128 + x as u128 * y as u128 + carry;
            out[i + j] = t as u64;
            carry = t >> 64;
        }
        let mut k = i + b.len();
        while carry > 0 {
            let t = out[k] as u128 + carry;
            out[k] = t as u64;
            carry = t >> 64;
            k += 1;
        }
    }
    while out.len() > 1 && *out.last().unwrap() == 0 {
        out.pop();
    }
    out
}

fn bit_len(a: &[u64]) -> i64 {
    for i in (0..a.len()).rev() {
        if a[i] != 0 {
            return i as i64 * 64 + (64 - a[i].leading_zeros() as i64);
        }
    }
    0
}
fn bit(a: &[u64], k: i64) -> bool {
    if k < 0 {
        return false;
    }
    let (w, b) = ((k / 64) as usize, k % 64);
    w < a.len() && (a[w] >> b) & 1 == 1
}
/// биты [lo, lo + 64) как число
fn bits_from(a: &[u64], lo: i64, n: i64) -> u64 {
    let mut r = 0u64;
    for k in (0..n).rev() {
        r = (r << 1) | bit(a, lo + k) as u64;
    }
    r
}

/// m · 2^e, округлённое к ближайшему f64 (чётному при равенстве)
fn round_big(m: &[u64], e: i64) -> f64 {
    let l = bit_len(m);
    if l == 0 {
        return 0.0;
    }
    // младший бит результата: обычное число — 53 бита, у субнормальных — 2^-1074
    let mut s = l - 53;
    if e + s < -1074 {
        s = -1074 - e;
    }
    let (mant, exp) = if s <= 0 {
        (bits_from(m, 0, l), e)
    } else {
        let top = bits_from(m, s, l - s);
        let half = bit(m, s - 1);
        let mut rest = false;
        for k in 0..s - 1 {
            if bit(m, k) {
                rest = true;
                break;
            }
        }
        let up = half && (rest || top & 1 == 1);
        (top + up as u64, e + s)
    };
    // mant · 2^exp: mant < 2^54, умножение на степень двойки — точное
    let mut x = mant as f64;
    let mut ex = exp;
    if mant == 0 {
        return 0.0;
    }
    while ex > 0 {
        let k = ex.min(1000);
        x *= f64::from_bits(((1023 + k) as u64) << 52);
        ex -= k;
    }
    while ex < 0 {
        // в два шага: 2^-k может сам быть субнормальным
        let k = (-ex).min(1000);
        if x * f64::from_bits(((1023 - k) as u64) << 52) == 0.0 && k > 0 && mant != 0 {
            let h = k / 2;
            x *= f64::from_bits(((1023 - h) as u64) << 52);
            x *= f64::from_bits(((1023 - (k - h)) as u64) << 52);
        } else {
            x *= f64::from_bits(((1023 - k) as u64) << 52);
        }
        ex += k;
    }
    x
}

/// x ** n для целого 0 ≤ n ≤ 16 (Math.pow V8)
pub fn js_pow_int(x: f64, n: u32) -> f64 {
    if n == 0 {
        return 1.0;
    }
    if x.is_nan() {
        return f64::NAN;
    }
    let neg = x < 0.0 && n % 2 == 1;
    let ax = x.abs();
    if ax.is_infinite() {
        return if neg { f64::NEG_INFINITY } else { f64::INFINITY };
    }
    if ax == 0.0 {
        return if x.is_sign_negative() && n % 2 == 1 { -0.0 } else { 0.0 };
    }
    // ax = m · 2^e, m — целое
    let b = ax.to_bits();
    let (be, frac) = ((b >> 52) as i64, b & ((1u64 << 52) - 1));
    let (m, e) = if be == 0 { (frac, -1074i64) } else { (frac | (1u64 << 52), be - 1075) };
    let mut acc = vec![1u64];
    for _ in 0..n {
        acc = mul(&acc, &[m]);
    }
    let r = round_big(&acc, e * n as i64);
    if neg { -r } else { r }
}

#[cfg(test)]
mod tests {
    /// значения Math.pow / ** из V8 (вкладка): [x, y, x ** y], целые y ≥ 0
    #[test]
    fn pow_int_matches_v8() {
        let raw = include_str!("../../tests/core/fixtures/pow_v8.json");
        let mut n = 0;
        for row in raw.trim().trim_start_matches('[').trim_end_matches(']').split("],[") {
            let f: Vec<&str> = row.trim_matches(|c| c == '[' || c == ']').split(',').collect();
            if f[2] == "null" {
                continue;
            }
            let (x, y, z): (f64, f64, f64) = (f[0].parse().unwrap(), f[1].parse().unwrap(), f[2].parse().unwrap());
            if y != y.trunc() || y < 0.0 {
                continue;
            }
            assert_eq!(super::js_pow_int(x, y as u32).to_bits(), z.to_bits(), "{x} ** {y}");
            n += 1;
        }
        assert!(n > 1500, "{n}");
    }
}
