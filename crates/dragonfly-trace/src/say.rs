//! Numbers in sentences.

/// What is rounded to nothing has no sign.
fn rounded(v: f64, digits: usize) -> String {
    let s = format!("{v:.digits$}");
    match s.strip_prefix('-') {
        Some(rest) if rest.bytes().all(|b| matches!(b, b'0' | b'.')) => rest.into(),
        _ => s,
    }
}

/// `3.4 million USD`.
pub fn usd(v: f64) -> String {
    let a = v.abs();
    let (by, unit) = match a {
        _ if a >= 999.5e6 => (1e9, "billion USD"),
        _ if a >= 999.5e3 => (1e6, "million USD"),
        _ if a >= 9995.0 => (1e3, "thousand USD"),
        _ => (1.0, "USD"),
    };
    let n = v / by;
    let digits = if by == 1.0 || n.abs() >= 99.95 { 0 } else { 1 };
    format!("{} {unit}", rounded(n, digits))
}

/// `3.4 tons`, `120 kg`.
pub fn weight(kg: f64) -> String {
    match kg.abs() {
        a if a >= 999.5e6 => format!("{:.1} million tons", kg / 1e9),
        a if a >= 99_950.0 => format!("{:.0} tons", kg / 1e3),
        a if a >= 999.5 => format!("{:.1} tons", kg / 1e3),
        _ => format!("{} kg", rounded(kg, 0)),
    }
}

/// A number of standard deviations. Beyond a thousand nobody needs to know.
pub fn deviations(z: f64) -> String {
    if z.abs() > 1000.0 {
        format!("more than {} standard deviations", if z < 0.0 { -1000 } else { 1000 })
    } else {
        format!("{} standard deviations", rounded(z, 1))
    }
}

/// A share as `12 %`, with one digit more where it is small. Next to nothing is not nothing.
pub fn percent(share: f64) -> String {
    match share * 100.0 {
        p if p > 0.0 && p < 0.05 => "less than 0.1 %".into(),
        p if p.abs() >= 9.95 || p == 0.0 => format!("{} %", rounded(p, 0)),
        p => format!("{} %", rounded(p, 1)),
    }
}

/// A number that is expected in the mean: `2.4`, `0.09`. Next to nothing is not nothing.
pub fn expected(n: f64) -> String {
    match n {
        n if n > 0.0 && n < 0.005 => "less than 0.01".into(),
        n if n > 0.0 && n < 0.995 => rounded(n, 2),
        n => rounded(n, if n == 0.0 { 0 } else { 1 }),
    }
}

/// `1 month`, `2 months`.
pub fn count(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

/// `A`, `A and B`, `A, B and C`; after `most` of them only how many more there are.
pub fn list<T: std::fmt::Display>(items: &[T], most: usize) -> String {
    let mut names: Vec<String> = items.iter().take(most).map(T::to_string).collect();
    if items.len() > most {
        names.push(format!("{} more", items.len() - most));
    }
    match names.pop() {
        None => String::new(),
        Some(last) if names.is_empty() => last,
        Some(last) => format!("{} and {last}", names.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for (v, says) in [
            (0.0, "0 USD"),
            (-1234.4, "-1234 USD"),
            (12_345.0, "12.3 thousand USD"),
            (999_499.0, "999 thousand USD"),
            (999_999.0, "1.0 million USD"),
            (286e6, "286 million USD"),
            (-3.44e6, "-3.4 million USD"),
            (999_999_999.0, "1.0 billion USD"),
        ] {
            assert_eq!(usd(v), says);
        }
        assert_eq!([0.0, 0.004, 0.0996, 0.6, -1.0].map(percent), ["0 %", "0.4 %", "10 %", "60 %", "-100 %"]);
        // Nothing has no sign, and next to nothing is not nothing.
        assert_eq!([-0.0, -0.0001, 0.0004].map(percent), ["0 %", "0.0 %", "less than 0.1 %"]);
        assert_eq!(
            (usd(-0.3), weight(-0.2), deviations(-0.04)),
            ("0 USD".into(), "0 kg".into(), "0.0 standard deviations".into())
        );
        assert_eq!(
            [0.4, 999.6, 99_949.0, 99_951.0, 2.5e9].map(weight),
            ["0 kg", "1.0 tons", "99.9 tons", "100 tons", "2.5 million tons"]
        );
        assert_eq!([4.249, 1e9].map(deviations), ["4.2 standard deviations", "more than 1000 standard deviations"]);
        assert_eq!(
            [0.0, 0.0001, 0.094, 0.994, 0.996, 12.34].map(expected),
            ["0", "less than 0.01", "0.09", "0.99", "1.0", "12.3"]
        );
        assert_eq!(count(1, "month", "months"), "1 month");
        assert_eq!((list::<u8>(&[], 3), list(&[1], 3), list(&[1, 2], 3)), ("".into(), "1".into(), "1 and 2".into()));
        assert_eq!(list(&[1, 2, 3, 4], 2), "1, 2 and 2 more");
    }
}
