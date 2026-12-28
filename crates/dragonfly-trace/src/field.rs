//! One origin, one destination, and every third country through which the goods could go. The search for a watchlist and the
//! measurement of its false alarms both run through here, so that what was measured is what is used.

use dragonfly_core::{Country, Hs6, HsRevision, Month, Period, Range, Side, Strength, TradeSeries};

use crate::surge::{self, Change, Checks, Half, Legs};
use crate::table::Table;

/// The way through one third country.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub country: Country,
    /// Origin to third country.
    pub first: TradeSeries,
    /// Third country to destination: by its own report, and by the one of the destination.
    pub second: [TradeSeries; 2],
    /// The first leg as the other side reports it.
    pub first_mirrored: TradeSeries,
}

impl Way {
    /// What is found on this way. `None` if the first leg is not flagged. `others` is what all other third countries got in
    /// a month, before and after.
    pub fn judge(
        &self,
        direct: &Change,
        first: Change,
        others: (f64, f64),
        baseline: Period,
        judged: Period,
    ) -> Option<Finding> {
        if !surge::is_flagged(direct, &first) {
            return None;
        }
        let [own, theirs] = [0, 1].map(|n| Change::of_usd(&self.second[n], baseline, judged));
        let (side, second) = match (own, theirs) {
            (Ok(c), _) => (Some(Side::Exporter), Ok(c)),
            (Err(_), Ok(c)) => (Some(Side::Importer), Ok(c)),
            (Err(e), Err(_)) => (None, Err(e)),
        };
        let legs = Legs { first, weight: Change::of_kg(&self.first, baseline, judged), second };
        let mut checks = surge::check(direct, &legs, Some(others));
        // What is not declared at a border can be missing in the report. What is in it did cross.
        if checks.second_leg == Some(false) && surge::is_open(self.country, self.second[0].partner) {
            checks.second_leg = None;
        }
        let absorption = surge::absorption(direct, &legs)?;
        Some(Finding { way: 0, country: self.country, legs, second: side, checks, absorption })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub good: Hs6,
    pub revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// Who reports the direct trade and the first legs.
    pub seen_by: Side,
    pub direct: TradeSeries,
    /// The same as the other side reports it.
    pub direct_mirrored: TradeSeries,
    /// What whoever reports the direct trade says about the rest of its heading and chapter, if that can be asked.
    pub rest: Option<TradeSeries>,
    pub ways: Vec<Way>,
}

/// A third country above the threshold.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    /// Its place in `Field::ways`.
    pub way: usize,
    pub country: Country,
    pub legs: Legs,
    /// Which of the two reports of the second leg was used.
    pub second: Option<Side>,
    pub checks: Checks,
    pub absorption: Range,
}

impl Finding {
    pub fn strength(&self) -> Strength {
        self.checks.strength()
    }
}

/// If more of what the direct trade has lost than this can have gone through countries that do not publish what they got, nobody
/// knows how much came back. Less would change little: chance alone gives several percent.
pub const HIDDEN: f64 = 0.1;

/// Whether a part of the good may only have become a secret when the direct trade fell. What the reporter trades with the same
/// partner in the same chapter without saying what it is has then grown: by more than it goes up and down all the time, and by
/// so much that nobody knows how much of the trade is lost.
fn became_secret(direct: &Change, rest: &Change) -> bool {
    direct.rise() < 0.0 && rest.rise() > rest.usual() && rest.rise() > HIDDEN * -direct.rise()
}

/// Countries of which it is known what they sold to the destination, and not what they got from the origin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sellers {
    /// How many could have been flagged, because they sold something in the baseline, and how many had sold nothing.
    pub tested: usize,
    pub without_trade: usize,
    /// Those above the threshold, with their places among all that were judged.
    pub found: Vec<(usize, Half)>,
}

impl Sellers {
    /// `sales` is what the destination says it bought from each of them.
    pub fn judge<'s>(
        direct: &Change,
        sales: impl IntoIterator<Item = &'s TradeSeries>,
        baseline: Period,
        judged: Period,
    ) -> Sellers {
        let mut out = Sellers::default();
        for (i, series) in sales.into_iter().enumerate() {
            let Ok(bought) = Change::of_usd(series, baseline, judged) else { continue };
            *(if bought.highest > 0.0 { &mut out.tested } else { &mut out.without_trade }) += 1;
            let half = surge::half(direct, bought, || Change::of_kg(series, baseline, judged));
            out.found.extend(half.map(|h| (i, h)));
        }
        out
    }

    /// Those that pass every question that can be put to them.
    pub fn half_seen(&self) -> impl Iterator<Item = &(usize, Half)> {
        self.found.iter().filter(|(_, h)| h.passed)
    }

    /// The most that can have gone through all that are above the threshold, as a share of what the direct trade has lost.
    pub fn most(&self) -> f64 {
        self.found.iter().fold(0.0, |all, (_, h)| all + h.share.high)
    }

    /// Whether so much can have gone through those that are half seen that nobody knows how much came back.
    pub fn hide_the_ratio(&self) -> bool {
        self.half_seen().fold(0.0, |all, (_, h)| all + h.share.high) > HIDDEN
    }
}

/// What was seen when some months were compared with others.
#[derive(Clone, Debug, PartialEq)]
pub struct Judgement {
    pub baseline: Period,
    pub judged: Period,
    pub direct: Change,
    /// How the trade of which nobody says what it is has grown between the same two countries, if so much that a part of the
    /// good may have become a secret.
    pub secret: Option<Change>,
    /// What all third countries together got in a month, before and after.
    pub all: (f64, f64),
    /// The strongest first.
    pub findings: Vec<Finding>,
    /// How many third countries could have been flagged: those that got something in the baseline.
    pub tested: usize,
    /// Those that got nothing in the baseline.
    pub without_trade: usize,
    /// Those whose reports are not known, with the reason.
    pub untested: Vec<(Country, String)>,
    /// The smallest rise a month that would have been flagged, for every tested country that was not.
    pub blind: Vec<(Country, f64)>,
}

impl Field {
    /// Everything that a table has about these goods on their way from `origin` to `destination`.
    pub fn of(table: &Table, origin: Country, destination: Country, seen_by: Side, period: Period) -> Field {
        let flow = |from, to, side| table.flow(from, to, side, period);
        let (other, reporter, partner) = match seen_by {
            Side::Exporter => (Side::Importer, origin, destination),
            Side::Importer => (Side::Exporter, destination, origin),
        };
        let thirds = table.receivers(origin, seen_by, period).into_iter().filter(|c| *c != destination);
        Field {
            good: table.good(),
            revision: table.revision(),
            origin,
            destination,
            seen_by,
            direct: flow(origin, destination, seen_by),
            direct_mirrored: flow(origin, destination, other),
            rest: table.rest(reporter, seen_by, partner, period),
            ways: thirds
                .map(|country| Way {
                    country,
                    first: flow(origin, country, seen_by),
                    second: [flow(country, destination, Side::Exporter), flow(country, destination, Side::Importer)],
                    first_mirrored: flow(origin, country, other),
                })
                .collect(),
        }
    }

    /// Compares the judged months with the baseline. An error if the direct trade is not known.
    pub fn judge(&self, baseline: Period, judged: Period) -> Result<Judgement, String> {
        let direct = Change::of_usd(&self.direct, baseline, judged).map_err(|e| format!("{}: {e}", self.direct))?;
        let rest = self.rest.as_ref().and_then(|s| Change::of_usd(s, baseline, judged).ok());
        let mut out = Judgement {
            baseline,
            judged,
            direct,
            secret: rest.filter(|rest| became_secret(&direct, rest)),
            all: (0.0, 0.0),
            findings: vec![],
            tested: 0,
            without_trade: 0,
            untested: vec![],
            blind: vec![],
        };
        let firsts: Vec<_> = self.ways.iter().map(|w| Change::of_usd(&w.first, baseline, judged)).collect();
        out.all = firsts.iter().flatten().fold((0.0, 0.0), |(b, a), c| (b + c.before, a + c.after));
        for (i, (way, first)) in self.ways.iter().zip(firsts).enumerate() {
            let first = match first {
                Ok(c) => c,
                Err(why) => {
                    out.untested.push((way.country, why));
                    continue;
                }
            };
            let traded = first.highest > 0.0;
            if traded {
                out.tested += 1;
            } else {
                out.without_trade += 1;
            }
            let others = (out.all.0 - first.before, out.all.1 - first.after);
            match way.judge(&direct, first, others, baseline, judged) {
                Some(f) => out.findings.push(Finding { way: i, ..f }),
                None if traded => out.blind.push((way.country, surge::smallest_visible(&first))),
                None => {}
            }
        }
        out.findings.sort_by(|a, b| {
            let size = |f: &Finding| f.legs.first.rise();
            (b.strength(), size(b)).partial_cmp(&(a.strength(), size(a))).unwrap_or(std::cmp::Ordering::Equal)
        });
        out.blind.sort_by(|a, b| b.1.total_cmp(&a.1));
        Ok(out)
    }

    /// What the origin says it has sent, and what the other side says has arrived: directly, or on the first leg of a way.
    pub fn mirrored<'f>(&'f self, way: Option<&'f Way>) -> [&'f TradeSeries; 2] {
        let (seen, mirrored) = way.map_or((&self.direct, &self.direct_mirrored), |w| (&w.first, &w.first_mirrored));
        match self.seen_by {
            Side::Exporter => [seen, mirrored],
            Side::Importer => [mirrored, seen],
        }
    }

    /// The first month up to which the numbers had to be known to find this country with at least this strength, and to find
    /// it again with every month that followed. Every time the last months since `first` are judged, at most as many as in
    /// `judged`.
    pub fn since_when(
        &self,
        country: Country,
        strength: Strength,
        baseline: Period,
        first: Month,
        judged: Period,
    ) -> Option<Month> {
        let mut since = None;
        for n in (0..judged.last().since(first) + 1).rev() {
            let last = first.plus(n)?;
            let from = last.plus(1 - judged.len() as i32)?.max(first);
            let found = self.judge(baseline, Period::new(from, last)?).ok()?;
            if !found.findings.iter().any(|f| f.country == country && f.strength() >= strength) {
                break;
            }
            since = Some(last);
        }
        since
    }
}

#[cfg(test)]
mod tests {
    use dragonfly_core::{Maybe, TradeMonth, Valuation};

    use super::*;

    /// A year at one level and half a year at another, with small ups and downs.
    fn flow(from: &str, to: &str, side: Side, before: f64, after: f64) -> TradeSeries {
        let first: Month = "2021-03".parse().unwrap();
        let months = (0..18).map(|i| {
            let usd = if i < 12 { before } else { after } * (1.0 + 0.05 * f64::from(i % 3));
            TradeMonth {
                month: first.plus(i).unwrap(),
                usd: Maybe::Known(usd),
                kg: Maybe::Known(usd / 20.0),
                kg_estimated: false,
            }
        });
        let (reporter, partner) = if side == Side::Exporter { (from, to) } else { (to, from) };
        TradeSeries {
            reporter: reporter.parse().unwrap(),
            side,
            partner: partner.parse().unwrap(),
            hs_code: "870324".parse().unwrap(),
            valuation: if side == Side::Exporter { Valuation::Fob } else { Valuation::Cif },
            publisher: "nobody".into(),
            months: months.collect(),
        }
    }

    /// Germany no longer sells to Russia, and a third country buys more. It sends on what is given here.
    fn through(third: &str, onward: f64) -> Finding {
        let way = Way {
            country: third.parse().unwrap(),
            first: flow("DEU", third, Side::Exporter, 1e5, 5e6),
            second: [
                flow(third, "RUS", Side::Exporter, 1e4, onward),
                TradeSeries { months: vec![], ..flow(third, "RUS", Side::Importer, 0.0, 0.0) },
            ],
            first_mirrored: flow("DEU", third, Side::Importer, 1e5, 5e6),
        };
        let other = Way {
            country: "CHE".parse().unwrap(),
            first: flow("DEU", "CHE", Side::Exporter, 1e7, 1e7),
            second: [Side::Exporter, Side::Importer].map(|s| flow("CHE", "RUS", s, 1e3, 1e3)),
            first_mirrored: flow("DEU", "CHE", Side::Importer, 1e7, 1e7),
        };
        let field = Field {
            good: "870324".parse().unwrap(),
            revision: HsRevision::Hs2022,
            origin: "DEU".parse().unwrap(),
            destination: "RUS".parse().unwrap(),
            seen_by: Side::Exporter,
            direct: flow("DEU", "RUS", Side::Exporter, 2e7, 1e5),
            direct_mirrored: flow("DEU", "RUS", Side::Importer, 2e7, 1e5),
            rest: None,
            ways: vec![way, other],
        };
        let j = field.judge("2021-03..2022-02".parse().unwrap(), "2022-03..2022-08".parse().unwrap()).unwrap();
        assert_eq!(j.findings.len(), 1);
        j.findings[0].clone()
    }

    #[test]
    fn where_nothing_is_declared_silence_is_no_evidence() {
        // The Kyrgyz Republic reports next to nothing that goes on to Russia. Turkey would have had to declare it.
        assert_eq!(
            (through("KGZ", 1.1e4).checks.second_leg, through("KGZ", 1.1e4).strength()),
            (None, Strength::Moderate)
        );
        assert_eq!(
            (through("TUR", 1.1e4).checks.second_leg, through("TUR", 1.1e4).strength()),
            (Some(false), Strength::Weak)
        );
        // What is reported counts in both, and the ratio takes no more than that.
        for third in ["KGZ", "TUR"] {
            let f = through(third, 2e6);
            assert_eq!((f.checks.second_leg, f.strength()), (Some(true), Strength::Strong));
            assert!((f.absorption.central - 0.1).abs() < 0.001, "{:?}", f.absorption);
            assert!(through(third, 1.1e4).absorption.central < 1e-3);
        }
    }
}
