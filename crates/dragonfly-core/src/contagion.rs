//! What stage 2 hands to stage 3: whom a shock reaches, and where to look for ways around it.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{ContentHash, Country, Economy, Failure, Hs6, HsRevision, Maybe, Provenance, Range, ShockId, as_text};

/// An industry as an input-output table names it, such as `C26` or `C10T12`: a capital letter of ISIC Rev. 4 and up to 15
/// more capital letters, digits, `_` or `-`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sector(String);

impl Sector {
    pub fn code(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Sector {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&self.0)
    }
}

impl FromStr for Sector {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Sector, Failure> {
        let plain = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
        if (1..=16).contains(&s.len()) && s.as_bytes()[0].is_ascii_uppercase() && s.bytes().all(plain) {
            Ok(Sector(s.to_string()))
        } else {
            Err(Failure(format!("{:?} is no code of an industry", crate::number::short(s))))
        }
    }
}

as_text!(Sector);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Leontief: who sells less because the buyers buy less.
    Demand,
    /// Ghosh: who is exposed along the forward links because an input is missing. An exposure, no forecast.
    Supply,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        ["demand", "supply"][self as usize]
    }
}

/// The input-output table that a result was computed with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableRef {
    /// Such as `Eurostat FIGARO, industry by industry`.
    pub name: String,
    /// The year that it describes.
    pub year: i16,
    pub economies: usize,
    pub sectors: usize,
    /// Of its flows, such as `MIO_EUR`.
    pub unit: String,
    /// Of the table in the form in which it is stored.
    pub sha256: ContentHash,
}

/// What a shock does to one industry of one economy. Losses are negative.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Impact {
    pub economy: Economy,
    pub sector: Sector,
    /// The 1st order, in percent of the gross output of this industry.
    pub direct_impact_pct: Maybe<Range>,
    /// All further orders, in percent of the gross output of this industry.
    pub indirect_impact_pct: Maybe<Range>,
    /// All orders together, in the unit of the table.
    pub total_output_delta: Range,
}

/// Goods whose way should be looked at in the real trade flows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchItem {
    pub hs_code: Hs6,
    pub hs_revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// The likeliest first.
    pub likely_intermediaries: Vec<Country>,
    /// One sentence: why it is on the list.
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContagionReport {
    pub shock_id: ShockId,
    pub mode: Mode,
    pub table: TableRef,
    /// The largest loss first.
    pub ranking: Vec<Impact>,
    pub watchlist: Vec<WatchItem>,
    /// The part of the direct drop that was seen to go around, with which the ranking is dampened. Unknown until stage 3
    /// has looked, and then nothing is dampened.
    pub absorption_ratio: Maybe<f64>,
    /// What this result does not know or takes for granted, one plain sentence each.
    pub notes: Vec<String>,
    pub sources: Vec<Provenance>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sectors() {
        for good in ["C26", "C10T12", "C10-12", "A01", "L", "C31_32"] {
            assert_eq!(good.parse::<Sector>().unwrap().code(), good);
        }
        for bad in ["", "c26", "26", "C26 ", "C".repeat(17).as_str(), "C/26", "Ç"] {
            assert!(bad.parse::<Sector>().is_err(), "{bad}");
        }
    }

    #[test]
    fn the_names_of_the_specification() {
        let i = Impact {
            economy: Economy::rest_of_world(),
            sector: "C26".parse().unwrap(),
            direct_impact_pct: Maybe::Known(Range::new(-2.0, -1.0, -0.5).unwrap()),
            indirect_impact_pct: Maybe::unknown("no output in the table"),
            total_output_delta: Range::exact(-7.0).unwrap(),
        };
        let v = serde_json::to_value(&i).unwrap();
        for key in ["economy", "sector", "direct_impact_pct", "indirect_impact_pct", "total_output_delta"] {
            assert!(v.get(key).is_some(), "{key}");
        }
        assert_eq!(serde_json::from_value::<Impact>(v).unwrap(), i);
        assert_eq!(serde_json::to_string(&Mode::Supply).unwrap(), "\"supply\"");
    }
}
