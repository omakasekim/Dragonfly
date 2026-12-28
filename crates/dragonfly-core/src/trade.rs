//! What countries report about their trade, month by month.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{Country, Hs6, Maybe, Month, Period};

/// On which side of the trade the reporter stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Side {
    Exporter,
    Importer,
}

/// What is in the value of the goods.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Valuation {
    /// Up to the border of the country that sells.
    Fob,
    /// With freight and insurance up to the border of the country that buys.
    Cif,
}

/// One month of a [`TradeSeries`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeMonth {
    pub month: Month,
    /// 0 means that the reporter has published this month and shows nothing here: there was no trade, or nothing tells that it
    /// is kept secret. A month that the reporter has not published is unknown, and so is one in which this may be a secret.
    pub usd: Maybe<f64>,
    /// Net weight.
    pub kg: Maybe<f64>,
    /// Whether the publisher has worked the weight out from the value. Then it says nothing that the value does not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub kg_estimated: bool,
}

/// What one country reports about its trade with another in one good. What the other one reports about the same trade is
/// another series.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TradeSeries {
    pub reporter: Country,
    pub side: Side,
    pub partner: Country,
    pub hs_code: Hs6,
    /// `Cif` if freight is in the value of any month.
    pub valuation: Valuation,
    /// Who publishes it, such as `UN Comtrade`.
    pub publisher: String,
    /// Every month once, in their order, without a gap.
    pub months: Vec<TradeMonth>,
}

impl TradeSeries {
    /// From the first to the last month. `None` if there is none.
    pub fn period(&self) -> Option<Period> {
        Period::new(self.months.first()?.month, self.months.last()?.month)
    }

    pub fn at(&self, month: Month) -> Option<&TradeMonth> {
        let place = month.since(self.months.first()?.month);
        self.months.get(usize::try_from(place).ok()?).filter(|m| m.month == month)
    }

    /// Whether the months are complete and in order, and no number is negative or infinite.
    pub fn is_sound(&self) -> bool {
        let fine = |v: &Maybe<f64>| v.known().is_none_or(|v| v.is_finite() && *v >= 0.0);
        self.months.windows(2).all(|w| w[1].month.since(w[0].month) == 1)
            && self.months.iter().all(|m| fine(&m.usd) && fine(&m.kg))
    }
}

/// Such as `DEU exports to KGZ, 870324`.
impl fmt::Display for TradeSeries {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let how = match self.side {
            Side::Exporter => "exports to",
            Side::Importer => "imports from",
        };
        write!(f, "{} {how} {}, {}", self.reporter, self.partner, self.hs_code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn series() -> TradeSeries {
        let month = |month: &str, usd: Maybe<f64>, kg: Maybe<f64>| TradeMonth {
            month: month.parse().unwrap(),
            usd,
            kg,
            kg_estimated: false,
        };
        TradeSeries {
            reporter: "KAZ".parse().unwrap(),
            side: Side::Exporter,
            partner: "RUS".parse().unwrap(),
            hs_code: "870324".parse().unwrap(),
            valuation: Valuation::Fob,
            publisher: "UN Comtrade".into(),
            months: vec![
                month("2023-12", Maybe::Known(5.0), Maybe::Known(1.0)),
                month("2024-01", Maybe::Known(0.0), Maybe::Known(0.0)),
                month("2024-02", Maybe::unknown("not published"), Maybe::unknown("not published")),
            ],
        }
    }

    #[test]
    fn months_are_found_by_their_name() {
        let s = series();
        assert_eq!(s.period().unwrap().to_string(), "2023-12..2024-02");
        assert_eq!(s.at("2024-01".parse().unwrap()).unwrap().usd, Maybe::Known(0.0));
        assert_eq!(s.at("2024-02".parse().unwrap()).unwrap().usd.known(), None);
        for outside in ["2023-11", "2024-03"] {
            assert!(s.at(outside.parse().unwrap()).is_none());
        }
        assert_eq!(s.to_string(), "KAZ exports to RUS, 870324");
        assert_eq!(serde_json::from_str::<TradeSeries>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn a_gap_or_a_negative_value_is_noticed() {
        assert!(series().is_sound());
        let mut s = series();
        s.months.remove(1);
        assert!(!s.is_sound() && s.at("2024-02".parse().unwrap()).is_none());
        for bad in [-1.0, f64::NAN, f64::INFINITY] {
            let mut s = series();
            s.months[0].usd = Maybe::Known(bad);
            assert!(!s.is_sound(), "{bad}");
        }
    }
}
