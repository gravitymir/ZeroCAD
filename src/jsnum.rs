//! Числа как в JS для ответов и файлов, совпадающих с вкладкой:
//! `Number.prototype.toFixed`, `Math.round`, унарный `+` (`Number(x)`).

use crate::agent::Json;

/// `x.toFixed(d)`: ближайшее к x число с d знаками, при ровной половине —
/// большее по модулю (знак отделяется заранее, как в спецификации).
pub fn to_fixed(x: f64, d: usize) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "NaN".into() } else if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let a = x.abs();
    if a >= 1e21 {
        return format!("{x}");
    }
    let mut s = format!("{:.*}", d, a); // Rust: ровная половина — к чётному
    // почти ровная половина — проверить по точной десятичной записи
    let y = a * 10f64.powi(d as i32);
    if (y - y.floor() - 0.5).abs() < 1e-6 {
        let long = format!("{:.1100}", a);
        let dot = long.find('.').unwrap_or(long.len());
        let tail = &long[(dot + 1 + d).min(long.len())..];
        if tail.starts_with('5') && tail[1..].bytes().all(|c| c == b'0') {
            // ровно половина: вверх по модулю
            let mut digits: Vec<u8> = long[..dot + 1 + d].bytes().filter(|c| *c != b'.').collect();
            let mut i = digits.len();
            loop {
                if i == 0 {
                    digits.insert(0, b'1');
                    break;
                }
                i -= 1;
                if digits[i] == b'9' {
                    digits[i] = b'0';
                } else {
                    digits[i] += 1;
                    break;
                }
            }
            let int_len = digits.len() - d;
            let mut r = String::from_utf8(digits[..int_len].to_vec()).unwrap();
            if d > 0 {
                r.push('.');
                r.push_str(std::str::from_utf8(&digits[int_len..]).unwrap());
            }
            s = r;
        }
    }
    if x < 0.0 { format!("-{s}") } else { s }
}

/// `+x.toFixed(d)` — число
pub fn fixed(x: f64, d: usize) -> f64 {
    to_fixed(x, d).parse().unwrap_or(f64::NAN)
}

/// `Math.round`: ближайшее целое, половина — вверх (к +∞); на [-0.5, -0]
/// — минус ноль, как в JS (знак нуля попадает в координаты и в файлы)
pub fn js_round(x: f64) -> f64 {
    if (-0.5..=0.0).contains(&x) && x.is_sign_negative() {
        return -0.0;
    }
    let r = x.floor();
    if x - r >= 0.5 { r + 1.0 } else { r }
}

/// унарный `+` над значением JSON (`Number(x)`): числа как есть, строки —
/// разбор (пустая — 0), true/false — 1/0, null — 0, остальное — NaN
pub fn num(v: Option<&Json>) -> f64 {
    match v {
        None => f64::NAN, // undefined
        Some(Json::Num(n)) => *n,
        Some(Json::Bool(b)) => if *b { 1.0 } else { 0.0 },
        Some(Json::Null) => 0.0,
        Some(Json::Str(s)) => {
            let t = s.trim();
            if t.is_empty() { 0.0 } else { t.parse().unwrap_or(f64::NAN) }
        }
        Some(_) => f64::NAN,
    }
}

/// «истинность» значения JSON, как в JS
pub fn truthy(v: Option<&Json>) -> bool {
    match v {
        None | Some(Json::Null) => false,
        Some(Json::Bool(b)) => *b,
        Some(Json::Num(n)) => *n != 0.0 && !n.is_nan(),
        Some(Json::Str(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fixed_like_js() {
        assert_eq!(to_fixed(0.0625, 3), "0.063"); // ровная половина — вверх
        assert_eq!(to_fixed(-0.0625, 3), "-0.063");
        assert_eq!(to_fixed(1.005, 2), "1.00"); // 1.005 в двоичном чуть меньше
        assert_eq!(to_fixed(2.5, 0), "3");
        assert_eq!(to_fixed(9.9995, 3), "9.999"); // 9.9995 в двоичном чуть меньше
        assert_eq!(to_fixed(0.9995, 3), "1.000"); // а это чуть больше
        assert_eq!(to_fixed(8000.0, 3), "8000.000");
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(2.5), 3.0);
        assert!(js_round(-0.4).is_sign_negative() && js_round(-0.4) == 0.0);
        assert!(js_round(-0.5).is_sign_negative() && js_round(-0.0).is_sign_negative());
        assert!(js_round(0.4).is_sign_positive());
        assert_eq!(js_round(-0.6), -1.0);
    }
}
