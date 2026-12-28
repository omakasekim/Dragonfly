//! Months and spans of months, as trade statistics have them.

use std::fmt;
use std::str::FromStr;

use crate::{Date, Failure, Timestamp, as_text};

/// The day of a moment in UTC.
pub fn day(at: Timestamp) -> Date {
    jiff::tz::Offset::UTC.to_datetime(at).date()
}

/// A calendar month, written `2026-12`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Month {
    year: i16,
    month: i8,
}

impl Month {
    /// `None` outside of 1 to 12 and of the years 1900 to 2199.
    pub fn new(year: i16, month: i8) -> Option<Month> {
        ((1900..2200).contains(&year) && (1..=12).contains(&month)).then_some(Month { year, month })
    }

    pub fn of(day: Date) -> Option<Month> {
        Month::new(day.year(), day.month())
    }

    /// The first month that lies whole after the beginning of this day. One with days before and after a measure says
    /// nothing about either.
    pub fn first_whole(since: Date) -> Option<Month> {
        let month = Month::of(since)?;
        if since.day() == 1 { Some(month) } else { month.plus(1) }
    }

    pub fn year(self) -> i16 {
        self.year
    }

    /// 1 to 12.
    pub fn month(self) -> i8 {
        self.month
    }

    pub fn first_day(self) -> Date {
        Date::constant(self.year, self.month, 1)
    }

    /// Months since the beginning of the year 0, for distances.
    fn number(self) -> i32 {
        i32::from(self.year) * 12 + i32::from(self.month) - 1
    }

    /// So many months later, or earlier if negative.
    pub fn plus(self, months: i32) -> Option<Month> {
        let n = self.number().checked_add(months)?;
        Month::new(i16::try_from(n.div_euclid(12)).ok()?, n.rem_euclid(12) as i8 + 1)
    }

    /// How many months later than `other`.
    pub fn since(self, other: Month) -> i32 {
        self.number() - other.number()
    }

    /// `202612`, as UN Comtrade writes it.
    pub fn compact(self) -> String {
        format!("{:04}{:02}", self.year, self.month)
    }
}

impl fmt::Display for Month {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

/// `2026-12` or `202612`.
impl FromStr for Month {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Month, Failure> {
        let digits = match s.as_bytes() {
            [_, _, _, _, b'-', _, _] => format!("{}{}", s.get(..4).unwrap_or(""), s.get(5..).unwrap_or("")),
            _ => s.to_string(),
        };
        let ok = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit());
        ok.then(|| Month::new(digits[..4].parse().ok()?, digits[4..].parse().ok()?))
            .flatten()
            .ok_or_else(|| Failure(format!("{:?} is no month: write it as 2026-12 or 202612", crate::number::short(s))))
    }
}

as_text!(Month);

/// A span of whole months, both ends included. Written `2026` for a year, `2026-12` for a month and `2026-01..2026-12`
/// for any other.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Period {
    first: Month,
    last: Month,
}

impl Period {
    /// `None` if it would end before it begins.
    pub fn new(first: Month, last: Month) -> Option<Period> {
        (first <= last).then_some(Period { first, last })
    }

    pub fn year(year: i16) -> Option<Period> {
        Period::new(Month::new(year, 1)?, Month::new(year, 12)?)
    }

    pub fn first(self) -> Month {
        self.first
    }

    pub fn last(self) -> Month {
        self.last
    }

    /// How many months it has: at least one.
    pub fn len(self) -> usize {
        (self.last.since(self.first) + 1) as usize
    }

    /// Never: a period has at least one month.
    pub fn is_empty(self) -> bool {
        false
    }

    pub fn contains(self, m: Month) -> bool {
        self.first <= m && m <= self.last
    }

    pub fn months(self) -> impl Iterator<Item = Month> {
        (0..self.len() as i32).filter_map(move |i| self.first.plus(i))
    }
}

impl From<Month> for Period {
    fn from(m: Month) -> Period {
        Period { first: m, last: m }
    }
}

impl fmt::Display for Period {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.first == self.last {
            self.first.fmt(f)
        } else if self.first.year == self.last.year && self.len() == 12 {
            write!(f, "{:04}", self.first.year)
        } else {
            write!(f, "{}..{}", self.first, self.last)
        }
    }
}

/// `2026`, `2026-12`, `202612`, or two of these with `..` between them.
impl FromStr for Period {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Period, Failure> {
        let bad = || {
            let s = crate::number::short(s);
            Failure(format!("{s:?} is no period: write it as 2026, 2026-12 or 2026-01..2026-12"))
        };
        let one = |s: &str| {
            if s.len() == 4 && s.bytes().all(|b| b.is_ascii_digit()) {
                return s.parse().ok().and_then(Period::year);
            }
            s.parse().ok().map(|m: Month| m.into())
        };
        match s.split_once("..") {
            None => one(s).ok_or_else(bad),
            Some((a, b)) => {
                let (a, b): (Period, Period) = (one(a).ok_or_else(bad)?, one(b).ok_or_else(bad)?);
                Period::new(a.first, b.last).ok_or_else(bad)
            }
        }
    }
}

as_text!(Period);

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Month {
        s.parse().unwrap()
    }

    #[test]
    fn months() {
        assert_eq!(m("202612"), m("2026-12"));
        assert_eq!(m("2026-12").compact(), "202612");
        assert_eq!(m("2026-12").plus(1), Some(m("2027-01")));
        assert_eq!(m("2026-01").plus(-13), Some(m("2024-12")));
        assert_eq!(m("2027-01").since(m("2026-11")), 2);
        assert_eq!(m("2026-02").first_day().to_string(), "2026-02-01");
        for bad in ["", "2026", "202613", "2026-00", "2026-1", "20261", "+02612", "2026/12", "２０２６12", "202612 "]
        {
            assert!(bad.parse::<Month>().is_err(), "{bad}");
        }
        assert!(m("2199-12").plus(1).is_none() && m("1900-01").plus(i32::MIN).is_none());
        let whole = |d: &str| Month::first_whole(d.parse().unwrap());
        assert_eq!((whole("2025-02-01"), whole("2025-02-02")), (Some(m("2025-02")), Some(m("2025-03"))));
        assert_eq!((whole("2025-12-31"), whole("1899-12-31")), (Some(m("2026-01")), None));
    }

    #[test]
    fn periods() {
        for (text, months) in [("2026", 12), ("2026-12", 1), ("2025-12..2026-02", 3), ("2024..2026", 36)] {
            let p: Period = text.parse().unwrap();
            assert_eq!(p.len(), months, "{text}");
            assert_eq!(p.months().count(), months);
            assert_eq!(p.to_string().parse::<Period>().unwrap(), p);
        }
        assert_eq!("2024..2026".parse::<Period>().unwrap().to_string(), "2024-01..2026-12");
        for bad in ["", "..", "2026..", "2026-03..2026-01", "26", "2026...2027", "2026..2027..2028"] {
            assert!(bad.parse::<Period>().is_err(), "{bad}");
        }
    }
}
