//! Numbers that say how much they know.

use serde::{Deserialize, Serialize};

/// A value, or the reason why there is none. In JSON the value itself, or `{"unknown": "why"}`.
///
/// Not an `Option`: whoever reads a result learns what is missing, and nobody turns it into a 0 by accident.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Maybe<T> {
    /// It stands first, so that JSON is tried as a gap before a `T` that would take anything.
    Unknown(Gap),
    Known(T),
}

/// The JSON of an unknown value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Gap {
    pub unknown: String,
}

impl<T> Maybe<T> {
    pub fn unknown(why: impl Into<String>) -> Maybe<T> {
        Maybe::Unknown(Gap { unknown: why.into() })
    }

    pub fn known(&self) -> Option<&T> {
        match self {
            Maybe::Known(v) => Some(v),
            Maybe::Unknown(_) => None,
        }
    }

    pub fn into_known(self) -> Option<T> {
        match self {
            Maybe::Known(v) => Some(v),
            Maybe::Unknown(_) => None,
        }
    }

    /// Why there is no value.
    pub fn why(&self) -> Option<&str> {
        match self {
            Maybe::Known(_) => None,
            Maybe::Unknown(g) => Some(&g.unknown),
        }
    }

    pub fn map<U>(self, f: impl FnOnce(T) -> U) -> Maybe<U> {
        match self {
            Maybe::Known(v) => Maybe::Known(f(v)),
            Maybe::Unknown(g) => Maybe::Unknown(g),
        }
    }
}

impl Maybe<f64> {
    /// A result of a computation. What is infinite or not a number is no result.
    pub fn finite(value: f64, otherwise: &str) -> Maybe<f64> {
        if value.is_finite() { Maybe::Known(value) } else { Maybe::unknown(otherwise) }
    }
}

/// A number that is only known to lie between two others. `central` is the best single guess, not always the middle.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, try_from = "RawRange")]
pub struct Range {
    pub low: f64,
    pub central: f64,
    pub high: f64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRange {
    low: f64,
    central: f64,
    high: f64,
}

impl TryFrom<RawRange> for Range {
    type Error = String;
    fn try_from(r: RawRange) -> Result<Range, String> {
        Range::new(r.low, r.central, r.high)
            .ok_or_else(|| "a range has to be finite, with low <= central <= high".into())
    }
}

impl Range {
    /// `None` if the three are not finite or not in this order.
    pub fn new(low: f64, central: f64, high: f64) -> Option<Range> {
        (low.is_finite() && high.is_finite() && low <= central && central <= high).then_some(Range {
            low,
            central,
            high,
        })
    }

    /// An exact number as a range of no width.
    pub fn exact(value: f64) -> Option<Range> {
        Range::new(value, value, value)
    }

    /// The range of three results that may come in any order: the smallest, the one for the central value, the largest.
    pub fn around(central: f64, a: f64, b: f64) -> Option<Range> {
        Range::new(central.min(a).min(b), central, central.max(a).max(b))
    }

    pub fn scale(self, by: f64) -> Option<Range> {
        Range::around(self.central * by, self.low * by, self.high * by)
    }

    pub fn contains(&self, value: f64) -> bool {
        self.low <= value && value <= self.high
    }

    /// Whether it cannot be told from nothing.
    pub fn includes_zero(&self) -> bool {
        self.contains(0.0)
    }

    pub fn width(&self) -> f64 {
        self.high - self.low
    }
}

impl std::ops::Add for Range {
    type Output = Range;
    /// For the case that both are low together and high together, which is the widest.
    fn add(self, o: Range) -> Range {
        Range { low: self.low + o.low, central: self.central + o.central, high: self.high + o.high }
    }
}

/// The beginning of a text from outside, for an error message.
pub(crate) fn short(s: &str) -> String {
    if s.chars().count() <= 40 { s.to_string() } else { s.chars().take(39).chain(['…']).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_number_is_not_a_number() {
        let v: Vec<Maybe<f64>> = vec![Maybe::Known(0.0), Maybe::unknown("no report")];
        let text = serde_json::to_string(&v).unwrap();
        assert_eq!(text, r#"[0.0,{"unknown":"no report"}]"#);
        assert_eq!(serde_json::from_str::<Vec<Maybe<f64>>>(&text).unwrap(), v);
        assert!(serde_json::from_str::<Maybe<f64>>("null").is_err());
        assert!(serde_json::from_str::<Maybe<f64>>(r#"{"unknown":"x","value":1}"#).is_err());
        assert_eq!(v[1].known(), None);
        assert_eq!(v[1].why(), Some("no report"));
        assert_eq!(Maybe::finite(f64::NAN, "0 / 0"), Maybe::unknown("0 / 0"));
        assert_eq!(Maybe::finite(1.0 / 0.0, "by 0"), Maybe::unknown("by 0"));
    }

    #[test]
    fn a_number_comes_back_with_every_digit() {
        let mut x = 0.1f64;
        for _ in 0..10_000 {
            x = (x * 1.618_033_988_749_895).fract() + 1e-3;
            for v in [x, x * 1e9, -x * 1e-7] {
                let text = serde_json::to_string(&v).unwrap();
                assert_eq!(serde_json::from_str::<f64>(&text).unwrap().to_bits(), v.to_bits(), "{text}");
            }
        }
    }

    #[test]
    fn ranges_keep_their_order() {
        assert_eq!(Range::new(1.0, 0.0, 2.0), None);
        assert_eq!(Range::new(f64::NAN, 0.0, 2.0), None);
        assert_eq!(Range::new(0.0, f64::NAN, 2.0), None);
        assert_eq!(Range::new(0.0, 1.0, f64::INFINITY), None);
        let r = Range::new(-3.0, -2.0, -1.0).unwrap();
        assert_eq!(r.scale(-2.0), Range::new(2.0, 4.0, 6.0));
        assert!(!r.includes_zero() && r.contains(-3.0));
        assert_eq!(r + r, Range::new(-6.0, -4.0, -2.0).unwrap());
        assert!(serde_json::from_str::<Range>(r#"{"low":2,"central":1,"high":3}"#).is_err());
        let m: Maybe<Range> = serde_json::from_str(r#"{"low":1,"central":1.5,"high":3}"#).unwrap();
        assert_eq!(m.known().unwrap().central, 1.5);
        let m: Maybe<Range> = serde_json::from_str(r#"{"unknown":"not in the table"}"#).unwrap();
        assert!(m.known().is_none());
    }
}
