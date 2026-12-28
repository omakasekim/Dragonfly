//! Goods by their code in the Harmonized System.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{Date, Failure, Party, as_text};

/// The six digits that all countries share, such as `854231`.
///
/// Only what is international: chapters 01 to 97 without the empty 77. The chapters 98 and 99 belong to each country (the
/// United States put their extra tariffs into 99), so a code from there names no good.
///
/// The same digits can mean something else in another [`HsRevision`]: keep the two together.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Hs6([u8; 6]);

impl Hs6 {
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).expect("digits")
    }

    /// The first two digits, 1 to 97.
    pub fn chapter(&self) -> u8 {
        (self.0[0] - b'0') * 10 + (self.0[1] - b'0')
    }

    /// The first four digits.
    pub fn heading(&self) -> &str {
        &self.as_str()[..4]
    }
}

impl fmt::Display for Hs6 {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(self.as_str())
    }
}

impl FromStr for Hs6 {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Hs6, Failure> {
        let shown = crate::number::short(s);
        let code: [u8; 6] = s
            .as_bytes()
            .try_into()
            .ok()
            .filter(|b: &[u8; 6]| b.iter().all(u8::is_ascii_digit))
            .ok_or_else(|| Failure(format!("{shown:?} is no HS code of six digits")))?;
        let code = Hs6(code);
        match code.chapter() {
            98 | 99 => Err(Failure(format!(
                "{shown:?} is in a chapter that every country fills by itself (98, 99): it says what law applies, not what good it is"
            ))),
            0 | 77 => Err(Failure(format!("{shown:?}: the Harmonized System has no chapter {:02}", code.chapter()))),
            _ => Ok(code),
        }
    }
}

as_text!(Hs6);

/// An edition of the Harmonized System, by the year from which it is in force.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum HsRevision {
    #[serde(rename = "HS1992")]
    Hs1992,
    #[serde(rename = "HS1996")]
    Hs1996,
    #[serde(rename = "HS2002")]
    Hs2002,
    #[serde(rename = "HS2007")]
    Hs2007,
    #[serde(rename = "HS2012")]
    Hs2012,
    #[serde(rename = "HS2017")]
    Hs2017,
    #[serde(rename = "HS2022")]
    Hs2022,
    #[serde(rename = "HS2028")]
    Hs2028,
}

/// From when the tariff of the United States followed an edition, where that was not the 1st of January. By law a change waits for
/// thirty days after it was printed (19 U.S.C. 3006). The days stand in the Federal Register: 68 FR 18319, 72 FR 33246, 77 FR
/// 76300 and 87 FR 4704.
const UNITED_STATES: [(HsRevision, Date); 4] = [
    (HsRevision::Hs2002, Date::constant(2002, 1, 10)),
    (HsRevision::Hs2007, Date::constant(2007, 2, 3)),
    (HsRevision::Hs2012, Date::constant(2012, 2, 3)),
    (HsRevision::Hs2022, Date::constant(2022, 1, 27)),
];

impl HsRevision {
    pub const ALL: [HsRevision; 8] = [
        HsRevision::Hs1992,
        HsRevision::Hs1996,
        HsRevision::Hs2002,
        HsRevision::Hs2007,
        HsRevision::Hs2012,
        HsRevision::Hs2017,
        HsRevision::Hs2022,
        HsRevision::Hs2028,
    ];

    /// The first year.
    pub fn year(self) -> i16 {
        [1992, 1996, 2002, 2007, 2012, 2017, 2022, 2028][self as usize]
    }

    /// The code of the classification at UN Comtrade: `H0` for the first to `H7`.
    pub fn comtrade(self) -> &'static str {
        ["H0", "H1", "H2", "H3", "H4", "H5", "H6", "H7"][self as usize]
    }

    pub fn from_comtrade(code: &str) -> Option<HsRevision> {
        HsRevision::ALL.into_iter().find(|r| r.comtrade() == code)
    }

    /// The edition in force on a day. Some countries bring a new one in later than others.
    pub fn in_force(day: Date) -> HsRevision {
        HsRevision::ALL.into_iter().rev().find(|r| r.year() <= day.year()).unwrap_or(HsRevision::Hs1992)
    }

    /// The edition that the tariff of a country, or of the European Union, followed on a day. Known are the days of the United
    /// States; for all others it is the 1st of January, which is right for the Union.
    pub fn in_tariff_of(who: Party, day: Date) -> HsRevision {
        let edition = HsRevision::in_force(day);
        let late = who.to_string() == "USA" && UNITED_STATES.iter().any(|(e, from)| *e == edition && day < *from);
        if late { HsRevision::ALL[edition as usize - 1] } else { edition }
    }
}

impl fmt::Display for HsRevision {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "HS{}", self.year())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        let c: Hs6 = "010121".parse().unwrap();
        assert_eq!((c.chapter(), c.heading(), c.as_str()), (1, "0101", "010121"));
        for bad in
            ["", "8542", "85423", "8542310", "85423x", "８５４２３１", "990388", "980100", "770000", "001234", " 85423"]
        {
            assert!(bad.parse::<Hs6>().is_err(), "{bad}");
        }
        assert!("990388".parse::<Hs6>().unwrap_err().0.contains("every country"));
        assert!(serde_json::from_str::<Hs6>("854231").is_err(), "a number would lose its leading zero");
    }

    #[test]
    fn revisions() {
        let of = |d: &str| HsRevision::in_force(d.parse().unwrap());
        assert_eq!(of("2021-12-31"), HsRevision::Hs2017);
        assert_eq!(of("2022-01-01"), HsRevision::Hs2022);
        assert_eq!(of("2028-01-01"), HsRevision::Hs2028);
        for r in HsRevision::ALL {
            assert_eq!(HsRevision::from_comtrade(r.comtrade()), Some(r));
            assert_eq!(serde_json::to_string(&r).unwrap(), format!("\"{r}\""));
        }
    }

    #[test]
    fn the_united_states_were_late() {
        let of = |who: &str, d: &str| HsRevision::in_tariff_of(who.parse().unwrap(), d.parse().unwrap()).year();
        for (day, us, others) in [
            ("2002-01-09", 1996, 2002),
            ("2002-01-10", 2002, 2002),
            ("2007-02-02", 2002, 2007),
            ("2007-02-03", 2007, 2007),
            ("2012-02-02", 2007, 2012),
            ("2012-02-03", 2012, 2012),
            ("2016-12-31", 2012, 2012),
            ("2017-01-01", 2017, 2017),
            ("2021-12-31", 2017, 2017),
            ("2022-01-26", 2017, 2022),
            ("2022-01-27", 2022, 2022),
            ("1980-01-01", 1992, 1992),
        ] {
            assert_eq!((of("USA", day), of("EU", day), of("CHN", day)), (us, others, others), "{day}");
        }
    }
}
