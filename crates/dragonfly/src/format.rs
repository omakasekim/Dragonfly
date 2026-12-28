//! Numbers as a person reads them. What is rounded here is only shown: the files of a run have every digit.

use dragonfly_core::{Maybe, Range};

/// With at most so many significant digits, a comma between thousands, and a real minus sign.
pub fn number(v: f64, digits: usize) -> String {
    if !v.is_finite() {
        return "not a number".into();
    }
    let places = if v == 0.0 { 0 } else { (digits as i32 - 1 - v.abs().log10().floor() as i32).clamp(0, 9) as usize };
    // 0.9996 to three digits is 1.00, and that has one place too many.
    let text = format!("{:.places$}", v.abs());
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let mut out = String::new();
    for (i, d) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    if !part.is_empty() {
        out.push('.');
        out.push_str(part);
    }
    if v < 0.0 && text != "0" { format!("\u{2212}{out}") } else { out }
}

/// Such as `3.2 %` or `−0.04 %`.
pub fn percent(v: f64) -> String {
    format!("{} %", number(v, 3))
}

/// The strength of a measure as it was decided, not rounded to what is worth saying about a statistic.
pub fn exact(v: f64) -> String {
    format!("{} %", number(v, 8))
}

/// A large amount in words: `220 million USD`. What a model computes or an office reports is not known to more digits.
pub fn money(v: f64, unit: &str) -> String {
    let (by, word) = match v.abs() {
        a if a >= 1e12 => (1e12, " trillion"),
        a if a >= 1e9 => (1e9, " billion"),
        a if a >= 1e6 => (1e6, " million"),
        _ => (1.0, ""),
    };
    format!("{}{word} {unit}", number(v / by, 3))
}

/// `MIO_EUR` and `USD millions` are in millions, as input-output tables usually are.
pub fn in_millions(v: f64, unit: &str) -> String {
    match unit {
        "MIO_EUR" => money(v * 1e6, "EUR"),
        "MIO_USD" => money(v * 1e6, "USD"),
        other => format!("{} {other}", number(v, 3)),
    }
}

/// The central value with the two ends behind it, if they differ: `−220 million EUR (−260 to −180)`. The ends have a unit
/// only if it is another one.
pub fn range(r: &Range, show: impl Fn(f64) -> String) -> String {
    let (central, low, high) = (show(r.central), show(r.low), show(r.high));
    if low == high {
        return central;
    }
    let unit = |s: &str| s.split_once(' ').map(|p| p.1.to_string());
    let bare = |s: &str| s.split(' ').next().unwrap_or_default().to_string();
    if unit(&central) == unit(&low) && unit(&low) == unit(&high) {
        format!("{central} ({} to {})", bare(&low), bare(&high))
    } else {
        format!("{central} ({low} to {high})")
    }
}

/// The value, or that it is not known. The reason stands elsewhere: it is a sentence.
pub fn maybe<T>(m: &Maybe<T>, show: impl Fn(&T) -> String) -> String {
    m.known().map_or("not known".into(), show)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (v, digits, text) in [
            (0.0, 3, "0"),
            (-0.0, 3, "0"),
            (1234567.0, 4, "1,234,567"),
            (1234.56, 4, "1,235"),
            (999.96, 4, "1,000"),
            (0.9996, 3, "1"),
            (12.3456, 3, "12.3"),
            (-219.9168, 4, "−219.9"),
            (0.000123456, 3, "0.000123"),
            (-1e-12, 3, "0"),
            (f64::NAN, 3, "not a number"),
            (100.0, 3, "100"),
            (1000.0, 3, "1,000"),
        ] {
            assert_eq!(number(v, digits), text, "{v}");
        }
        assert_eq!(money(-219_916_800.0, "EUR"), "−220 million EUR");
        assert_eq!(exact(17.375), "17.375 %");
        assert_eq!(money(5300.0, "USD"), "5,300 USD");
        assert_eq!(in_millions(-1500.0, "MIO_EUR"), "−1.5 billion EUR");
        assert_eq!(in_millions(2.0, "k CHF"), "2 k CHF");
        assert_eq!(percent(-0.0404), "−0.0404 %");
        let r = Range::new(-3.0, -2.0, -1.0).unwrap();
        assert_eq!(range(&r, percent), "−2 % (−3 to −1)");
        let wide = Range::new(5e5, 1e6, 2e6).unwrap();
        assert_eq!(range(&wide, |v| money(v, "USD")), "1 million USD (500,000 USD to 2 million USD)");
        assert_eq!(range(&Range::exact(5.0).unwrap(), percent), "5 %");
        assert_eq!(maybe(&Maybe::<f64>::unknown("why"), |v| percent(*v)), "not known");
    }
}
