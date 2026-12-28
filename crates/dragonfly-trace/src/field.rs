//! One origin, one destination, and every third country through which the goods could go. The search for a watchlist and the
//! measurement of its false alarms both run through here, so that what was measured is what is used.

use dragonfly_core::{Country, Hs6, HsRevision, Month, Period, Range, Side, Strength, TradeSeries};

use crate::surge::{self, Change, Checks, Legs};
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
        let checks = surge::check(direct, &legs, Some(others));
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

/// What was seen when some months were compared with others.
#[derive(Clone, Debug, PartialEq)]
pub struct Judgement {
    pub baseline: Period,
    pub judged: Period,
    pub direct: Change,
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
        let other = if seen_by == Side::Exporter { Side::Importer } else { Side::Exporter };
        let thirds = table.receivers(origin, seen_by, period).into_iter().filter(|c| *c != destination);
        Field {
            good: table.good(),
            revision: table.revision(),
            origin,
            destination,
            seen_by,
            direct: flow(origin, destination, seen_by),
            direct_mirrored: flow(origin, destination, other),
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
        let mut out = Judgement {
            baseline,
            judged,
            direct,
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
