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

/// How the numbers of a report are to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reading {
    /// What is lost.
    Loss,
    /// All that hangs on the trade that the measure could stop. How much of it will stop is not known.
    Exposure,
}

/// What a shock does to one industry of one economy. Losses are negative, so `low` in a [`Range`] is the largest loss.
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
    /// `total_output_delta` taken apart. Not in the specification, like everything below.
    pub orders: Orders,
    /// The same, but the lost deliveries are taken out of the table and it is solved again, so that none counts twice.
    pub without_double_counting: Range,
    /// What is left of both numbers after the trade that went around. Unknown as long as nobody has looked for it.
    pub dampened: Maybe<Dampened>,
}

/// The steps in which a loss spreads, in the unit of the table. They add up to `total_output_delta`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Orders {
    /// The lost deliveries themselves.
    pub first: Range,
    /// What those who lost them buy less from others, or in the supply mode deliver less to them.
    pub second: Range,
    /// Everything behind that.
    pub later: Range,
}

/// The losses that are left if a part of the lost trade finds another way.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dampened {
    pub total_output_delta: Range,
    pub without_double_counting: Range,
}

/// The losses of all industries together, in the unit of the table.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Total {
    pub output_delta: Range,
    pub without_double_counting: Range,
    /// The value added in the output that is lost without counting twice: wages, profits and taxes on production.
    pub value_added_delta: Range,
}

/// The losses of an economy as a whole, with the industries that are too small for the ranking.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EconomyImpact {
    pub economy: Economy,
    pub output_delta: Range,
    pub without_double_counting: Range,
    /// As in [`Total`].
    pub value_added_delta: Range,
    /// In percent of all value added of this economy.
    pub value_added_pct: Maybe<Range>,
}

/// What the shock does to the trade in one kind of goods on one way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeChange {
    pub shock_id: ShockId,
    pub hs_code: Hs6,
    pub hs_revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// What was traded in the base year, free on board.
    pub base_usd: Maybe<f64>,
    /// In percent of it. Unknown if the shock does not say how strong it is.
    pub change_pct: Maybe<Range>,
    /// The trade elasticity behind it, if it is a duty.
    pub elasticity: Option<f64>,
    /// One sentence: where the change comes from.
    pub how: String,
}

/// Deliveries of an industry that the shock takes out of the table.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cut {
    pub origin: Economy,
    pub sector: Sector,
    pub destination: Economy,
    /// All that it delivers there in the year of the table, in the unit of the table.
    pub deliveries: f64,
    /// The part of it that is lost.
    pub lost: Range,
    /// The same trade in the customs statistics, for one unit of `deliveries`. Far from 1, the two sources do not speak of
    /// the same goods.
    pub customs_ratio: Maybe<f64>,
}

/// What the table shows only as part of a group of countries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hidden {
    /// The part of all losses that falls on such groups, in percent.
    pub share_pct: Maybe<f64>,
    /// Countries that trade these goods with either side and that the table does not name, the largest trader first.
    pub countries: Vec<Country>,
}

/// Something that an industry buys and that becomes scarce.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bottleneck {
    /// Who buys it.
    pub economy: Economy,
    pub sector: Sector,
    /// The industry that makes it, in all economies together.
    pub input: Sector,
    /// In percent of all that this buyer gets from `input`, its own country included.
    pub lost_pct: Range,
    /// In the unit of the table.
    pub lost: Range,
}

/// How much dearer the products of an industry become if everybody passes the higher cost on in full.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceImpact {
    pub economy: Economy,
    pub sector: Sector,
    pub pct: Range,
}

/// What a market did around the day of the shock, to be looked at beside the model. Many things move a price: this proves
/// nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Benchmark {
    /// Such as `Copper` or `CNY for one EUR`.
    pub name: String,
    pub unit: String,
    /// The last value before the shock, with its day or month.
    pub before: Quote,
    pub after: Quote,
    pub change_pct: f64,
    /// How much it moves in the same time in ordinary times: one standard deviation, in percent.
    pub usual_pct: Maybe<f64>,
    /// One sentence: what it has to do with the shock.
    pub why: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    /// `2026-12-28` or `2026-12`.
    pub at: String,
    pub value: f64,
}

/// Goods whose way should be looked at in the real trade flows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WatchItem {
    pub hs_code: Hs6,
    pub hs_revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// The likeliest first.
    pub likely_intermediaries: Vec<Country>,
    /// What went the direct way in the base year, free on board. Not in the specification.
    pub direct_usd: Maybe<f64>,
    /// One sentence: why it is on the list.
    pub why: String,
}

/// Everything from `reading` on is not in the specification.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContagionReport {
    pub shock_id: ShockId,
    pub mode: Mode,
    pub table: TableRef,
    /// The largest loss first.
    pub ranking: Vec<Impact>,
    /// The largest direct trade first.
    pub watchlist: Vec<WatchItem>,
    /// The part of the direct drop that was seen to go around, with which the losses are dampened. Unknown until stage 3
    /// has looked, and then nothing is dampened.
    pub absorption_ratio: Maybe<f64>,
    /// What this result does not know or takes for granted, one plain sentence each.
    pub notes: Vec<String>,
    pub sources: Vec<Provenance>,
    pub reading: Reading,
    /// Other shocks that were computed together with this one.
    pub together_with: Vec<ShockId>,
    pub total: Total,
    /// The largest loss of value added first.
    pub economies: Vec<EconomyImpact>,
    /// The year of the trade data behind `base_usd` and the shares of the goods in an industry.
    pub trade_year: i16,
    /// The largest loss first.
    pub trade: Vec<TradeChange>,
    pub cuts: Vec<Cut>,
    pub hidden: Hidden,
    /// The largest loss of an input first.
    pub bottlenecks: Vec<Bottleneck>,
    /// Only for duties: what else a measure does to prices is not in the table. The largest rise first.
    pub prices: Vec<PriceImpact>,
    pub benchmarks: Vec<Benchmark>,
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
            orders: Orders {
                first: Range::exact(-4.0).unwrap(),
                second: Range::exact(-2.0).unwrap(),
                later: Range::exact(-1.0).unwrap(),
            },
            without_double_counting: Range::exact(-6.5).unwrap(),
            dampened: Maybe::unknown("nobody has looked"),
        };
        let v = serde_json::to_value(&i).unwrap();
        for key in ["economy", "sector", "direct_impact_pct", "indirect_impact_pct", "total_output_delta"] {
            assert!(v.get(key).is_some(), "{key}");
        }
        assert_eq!(serde_json::from_value::<Impact>(v).unwrap(), i);
        assert_eq!(serde_json::to_string(&Mode::Supply).unwrap(), "\"supply\"");
    }
}
