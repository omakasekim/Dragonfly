//! Numbers in sentences.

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
    format!("{n:.digits$} {unit}")
}

/// `3.4 tons`, `120 kg`.
pub fn weight(kg: f64) -> String {
    match kg.abs() {
        a if a >= 999.5e6 => format!("{:.1} million tons", kg / 1e9),
        a if a >= 99_950.0 => format!("{:.0} tons", kg / 1e3),
        a if a >= 999.5 => format!("{:.1} tons", kg / 1e3),
        _ => format!("{kg:.0} kg"),
    }
}

/// A number of standard deviations. Beyond a thousand nobody needs to know.
pub fn deviations(z: f64) -> String {
    if z.abs() > 1000.0 {
        format!("more than {} standard deviations", if z < 0.0 { -1000 } else { 1000 })
    } else {
        format!("{z:.1} standard deviations")
    }
}

/// A share as `12 %`, with one digit more where it is small.
pub fn percent(share: f64) -> String {
    let p = share * 100.0;
    if p.abs() >= 9.95 || p == 0.0 { format!("{p:.0} %") } else { format!("{p:.1} %") }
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
        assert_eq!(
            [0.4, 999.6, 99_949.0, 99_951.0, 2.5e9].map(weight),
            ["0 kg", "1.0 tons", "99.9 tons", "100 tons", "2.5 million tons"]
        );
        assert_eq!([4.249, 1e9].map(deviations), ["4.2 standard deviations", "more than 1000 standard deviations"]);
        assert_eq!(count(1, "month", "months"), "1 month");
        assert_eq!((list::<u8>(&[], 3), list(&[1], 3), list(&[1, 2], 3)), ("".into(), "1".into(), "1 and 2".into()));
        assert_eq!(list(&[1, 2, 3, 4], 2), "1, 2 and 2 more");
    }
}
