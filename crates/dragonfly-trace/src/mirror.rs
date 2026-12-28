//! The same goods, reported twice: what one country says it has sent, and what the other says has arrived.
//!
//! The two never agree. The importer counts freight and insurance, the goods arrive a month or two later, and the two
//! customs may disagree about value, origin and code. So the gap is a range, it has to last, it has to remain if the goods
//! were on their way for two months, and it has to be another gap than the one that these two countries always had.

use dragonfly_core::{Maybe, Month, Period, Range, Strength, TradeSeries, Valuation};

use crate::surge::THRESHOLD;

/// So many months in a row the whole range has to lie on the same side of zero.
const RUN: usize = 3;
/// How many months goods may be on their way.
const LAG: usize = 2;
/// The part of the trade that has to be missing on one side: less is usual between honest customs.
const SIZE: f64 = 0.1;
/// Less than this in a month, in dollars, is no gap. The statistics do not count everything: members of the EU may leave out
/// goods up to 1,000 euros that were declared orally (Regulation (EU) 2020/1197, Annex V).
pub(crate) const LEAST: f64 = 1000.0;
/// Of the twelve months of the baseline so many have to show trade on one of the two sides.
const KNOWN_BEFORE: usize = 6;

/// One month as both sides report it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pair {
    pub month: Month,
    pub sent: f64,
    pub arrived: f64,
    pub sent_kg: Option<f64>,
    pub arrived_kg: Option<f64>,
}

/// What was sent less what arrived, without freight.
fn gap(sent: f64, arrived: f64, freight: Range) -> Range {
    let without = |margin: f64| sent - arrived / (1.0 + margin);
    Range { low: without(freight.low), central: without(freight.central), high: without(freight.high) }
}

/// The gap as a part of all that both report: 1 if nothing arrived, -1 if nothing was sent. `None` without any trade.
fn share(sent: f64, arrived: f64, freight: f64) -> Option<f64> {
    let arrived = arrived / (1.0 + freight);
    (sent + arrived > 0.0).then_some((sent - arrived) / (sent + arrived))
}

/// 1 if more was sent than arrived, -1 if more arrived, 0 if freight can explain the difference.
fn sign(gap: Range) -> i8 {
    match (gap.low > 0.0, gap.high < 0.0) {
        (true, _) => 1,
        (_, true) => -1,
        _ => 0,
    }
}

/// Two mirrored series, compared.
#[derive(Clone, Debug, PartialEq)]
pub struct Mirror {
    /// The judged months that both sides have published.
    pub pairs: Vec<Pair>,
    pub freight: Range,
    /// Over all of them. Positive: more was sent than arrived.
    pub gap: Range,
    /// The longest run of months in which the whole range lies on the side of `gap`.
    pub run: usize,
    /// Whether the gap stays on its side if the goods were one or two months on their way. `None` with fewer months than
    /// that takes.
    pub lag: Option<bool>,
    /// The gap as a part of the larger of the two reports.
    pub size: f64,
    /// The same in kilograms, which have no freight, no prices and no exchange rate in them.
    pub weight: Option<f64>,
    /// How far the gap is from the one that these two always had, in standard deviations.
    pub z: Maybe<f64>,
    /// Whether that is more than usual, on the side of the gap.
    pub unusual: Option<bool>,
}

/// The answers to the questions that are put to a gap. `None`: the numbers for it are missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checks {
    /// For three months in a row outside of what freight explains.
    pub lasting: bool,
    pub lag: Option<bool>,
    pub size: bool,
    pub weight: Option<bool>,
    pub unusual: Option<bool>,
}

impl Checks {
    pub fn strength(&self) -> Strength {
        let all = [Some(self.lasting), self.lag, Some(self.size), self.weight, self.unusual];
        if all.contains(&Some(false)) {
            Strength::Weak
        } else if all.contains(&None) {
            Strength::Moderate
        } else {
            Strength::Strong
        }
    }
}

fn pairs(sent: &TradeSeries, arrived: &TradeSeries, period: Period) -> Vec<Pair> {
    period
        .months()
        .filter_map(|month| {
            let (s, a) = (sent.at(month)?, arrived.at(month)?);
            Some(Pair {
                month,
                sent: *s.usd.known()?,
                arrived: *a.usd.known()?,
                sent_kg: s.kg.known().copied().filter(|_| !s.kg_estimated),
                arrived_kg: a.kg.known().copied().filter(|_| !a.kg_estimated),
            })
        })
        .collect()
}

impl Mirror {
    /// `sent` is the report of the exporter, `arrived` the one of the importer. An error if there is nothing to compare.
    pub fn of(
        sent: &TradeSeries,
        arrived: &TradeSeries,
        baseline: Period,
        judged: Period,
        freight: Range,
    ) -> Result<Mirror, String> {
        // An importer that leaves freight out has no margin.
        let freight =
            if arrived.valuation == Valuation::Fob { Range { low: 0.0, central: 0.0, high: 0.0 } } else { freight };
        let now = pairs(sent, arrived, judged);
        if now.is_empty() {
            let why = |s: &TradeSeries| {
                s.months.iter().filter(|m| judged.contains(m.month)).find_map(|m| m.usd.why().map(str::to_string))
            };
            let why = why(sent).or(why(arrived)).unwrap_or_else(|| "the two have no month in common".into());
            return Err(format!("no month is known from both sides: {why}"));
        }
        let sum = |p: &[Pair]| p.iter().fold((0.0, 0.0), |(s, a), p| (s + p.sent, a + p.arrived));
        let (all_sent, all_arrived) = sum(&now);
        if all_sent + all_arrived == 0.0 {
            return Err("neither side reports any trade".into());
        }
        let whole = gap(all_sent, all_arrived, freight);
        let side = if whole.central >= 0.0 { 1 } else { -1 };
        let (mut run, mut longest, mut last) = (0, 0, None::<Month>);
        for p in &now {
            let next = last.is_none_or(|l| p.month.since(l) == 1);
            let outside = sign(gap(p.sent, p.arrived, freight)) == side;
            run = match (outside, next) {
                (false, _) => 0,
                (true, true) => run + 1,
                (true, false) => 1,
            };
            longest = longest.max(run);
            last = Some(p.month);
        }
        // What left in the first months against what arrived in the last ones, both spans equally long.
        let lag = (now.len() >= RUN + LAG).then(|| {
            (0..=LAG).all(|l| {
                let (left, came) = (sum(&now[..now.len() - l]).0, sum(&now[l..]).1);
                sign(gap(left, came, freight)) == side
            })
        });
        let kg = now.iter().try_fold((0.0, 0.0), |(s, a), p| Some((s + p.sent_kg?, a + p.arrived_kg?)));
        let part = |s: f64, a: f64| if s.max(a) > 0.0 { (s - a) / s.max(a) } else { 0.0 };
        let shares =
            |p: &[Pair]| -> Vec<f64> { p.iter().filter_map(|p| share(p.sent, p.arrived, freight.central)).collect() };
        let (z, unusual) = deviation(&shares(&pairs(sent, arrived, baseline)), &shares(&now), f64::from(side));
        Ok(Mirror {
            freight,
            gap: whole,
            run: longest,
            lag,
            size: part(all_sent, all_arrived / (1.0 + freight.central)),
            weight: kg.map(|(s, a)| part(s, a)),
            z,
            unusual,
            pairs: now,
        })
    }

    pub fn checks(&self) -> Checks {
        let side = if self.gap.central >= 0.0 { 1.0 } else { -1.0 };
        Checks {
            lasting: self.run >= RUN,
            lag: self.lag,
            size: self.size * side >= SIZE && self.is_large(),
            weight: self.weight.map(|w| w * side >= SIZE),
            unusual: self.unusual,
        }
    }

    /// Whether the end of the range that is nearer to zero is worth mentioning.
    fn is_large(&self) -> bool {
        self.gap.low.abs().min(self.gap.high.abs()) >= LEAST * self.pairs.len() as f64
    }

    /// The whole range lies outside for several months, and by more than a trifle: the least that an alert needs.
    pub fn is_flagged(&self) -> bool {
        sign(self.gap) != 0 && self.run >= RUN && self.is_large()
    }
}

/// How far the mean share of the judged months is from the one of the baseline, and whether that is unusual.
fn deviation(before: &[f64], now: &[f64], side: f64) -> (Maybe<f64>, Option<bool>) {
    if before.len() < KNOWN_BEFORE {
        let why = format!(
            "in only {} months of the baseline trade is known from both sides, so nobody can say which gap is usual",
            before.len()
        );
        return (Maybe::unknown(why), None);
    }
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let (b, n) = (mean(before), mean(now));
    let spread = (before.iter().map(|x| (x - b).powi(2)).sum::<f64>() / (before.len() - 1) as f64).sqrt();
    // These are shares from -1 to 1: so little is only what the sums on a computer leave over.
    if spread < 1e-9 {
        // Where the two always agreed, every gap is unusual.
        let why = "the gap was the same in every month of the baseline, so there is no deviation to measure with";
        return (Maybe::unknown(why), Some((n - b) * side > 1e-9));
    }
    let z = (n - b) / spread;
    (Maybe::finite(z, "the deviation of the baseline is too small"), Some(z * side > THRESHOLD))
}

#[cfg(test)]
mod tests {
    use dragonfly_core::Side;

    use super::*;
    use crate::tests::{BASELINE, months, series};

    const FREIGHT: Range = Range { low: 0.02, central: 0.06, high: 0.12 };
    const JUDGED: &str = "2022-01..2022-06";

    /// Two reports of about a million a month, which differ by the usual freight, a little more or less every month.
    fn usual(i: usize) -> f64 {
        1e6 * [1.05, 1.06, 1.07][i % 3]
    }

    /// What is found if so much was sent and so much arrived, by value and with a price for a kilogram on arrival.
    fn mirror(sent: &[f64], arrived: &[f64], before: impl Fn(usize) -> f64, price: impl Fn(usize) -> f64) -> Mirror {
        let s = series(Side::Exporter, |_| 1e6, sent, |_| 10.0);
        let a = series(Side::Importer, before, arrived, price);
        Mirror::of(&s, &a, months(BASELINE), months(JUDGED), FREIGHT).unwrap()
    }

    fn failed(m: &Mirror) -> Vec<&'static str> {
        let c = m.checks();
        let all = [
            ("lasting", Some(c.lasting)),
            ("lag", c.lag),
            ("size", Some(c.size)),
            ("weight", c.weight),
            ("unusual", c.unusual),
        ];
        all.into_iter().filter(|(_, a)| *a == Some(false)).map(|(n, _)| n).collect()
    }

    #[test]
    fn every_check_catches_its_own_trick_and_no_other_does() {
        let price = |_: usize| 10.6;
        let gone = mirror(&[1e6; 6], &[4e5; 6], usual, price);
        assert!(gone.is_flagged() && failed(&gone).is_empty(), "{gone:?}");
        assert_eq!(gone.checks().strength(), Strength::Strong);
        assert!((gone.gap.central - 6.0 * (1e6 - 4e5 / 1.06)).abs() < 1e-6 && gone.run == 6);

        // More and more is sent, and all of it arrives two months later.
        let sent = [1e6, 1e6, 4e6, 5e6, 6e6, 7e6];
        let later = mirror(&sent, &[1.06e6, 1.06e6, 1.06e6, 1.06e6, 4.24e6, 5.3e6], usual, price);
        assert!(later.is_flagged());
        assert_eq!(failed(&later), ["lag"], "it is still on its way: {later:?}");
        let little = mirror(&[1e6; 6], &[0.97e6; 6], |i| 1e6 * [1.0599, 1.06, 1.0601][i % 3], price);
        assert!(little.is_flagged());
        assert_eq!(failed(&little), ["size", "weight"], "less than a tenth, in dollars and in kilograms: {little:?}");
        let cheap = mirror(&[1e6; 6], &[4e5; 6], usual, |i| if i < 12 { 10.6 } else { 4.0 });
        assert_eq!(failed(&cheap), ["weight"], "all of it arrives, and is declared at less than half of its value");
        let always = mirror(&[1e6; 6], &[4e5; 6], |i| 1e6 * [0.35, 0.4, 0.45][i % 3], price);
        assert!(always.is_flagged());
        assert_eq!(failed(&always), ["unusual"], "these two never agreed");
    }

    #[test]
    fn what_freight_can_explain_is_no_gap() {
        let price = |_: usize| 10.6;
        for arrived in [1.02e6, 1.06e6, 1.12e6] {
            assert!(!mirror(&[1e6; 6], &[arrived; 6], usual, price).is_flagged(), "{arrived}");
        }
        let two = mirror(&[1e6; 6], &[4e5, 4e5, 1.06e6, 4e5, 4e5, 1.06e6], usual, price);
        assert!(!two.is_flagged() && two.run == 2, "never three months in a row");
        // More arrives than was sent: a gap to the other side.
        let more = mirror(&[1e6; 6], &[3e6; 6], usual, price);
        assert!(more.is_flagged() && more.gap.high < 0.0 && failed(&more).is_empty(), "{more:?}");
        // Whoever counts without freight has no margin that could explain anything.
        let s = series(Side::Exporter, |_| 1e6, &[1e6; 6], |_| 10.0);
        let mut a = series(Side::Importer, |_| 1e6, &[0.95e6; 6], |_| 10.0);
        a.valuation = Valuation::Fob;
        let m = Mirror::of(&s, &a, months(BASELINE), months(JUDGED), FREIGHT).unwrap();
        assert_eq!((m.gap.low, m.gap.high), (m.gap.central, m.gap.central));
        assert!((m.gap.central - 3e5).abs() < 1e-6);
    }

    #[test]
    fn a_trifle_is_no_gap() {
        let of = |usd: f64| {
            let s = series(Side::Exporter, |_| usd, &[usd; 6], |_| 10.0);
            let a = series(Side::Importer, |i| usd * [1.05, 1.06, 1.07][i % 3], &[0.0; 6], |_| 10.0);
            Mirror::of(&s, &a, months(BASELINE), months(JUDGED), FREIGHT).unwrap()
        };
        assert!(of(1000.0).is_flagged() && of(1000.0).checks().size);
        assert!(
            !of(999.0).is_flagged() && !of(999.0).checks().size,
            "nothing of it arrived, but it was hardly anything"
        );
    }

    #[test]
    fn a_month_that_one_side_has_not_published_is_left_out() {
        let sent = series(Side::Exporter, |_| 1e6, &[1e6; 6], |_| 10.0);
        let mut arrived = series(Side::Importer, usual, &[4e5; 6], |_| 10.6);
        for at in [13, 15] {
            arrived.months[at].usd = Maybe::unknown("not published");
        }
        let m = Mirror::of(&sent, &arrived, months(BASELINE), months(JUDGED), FREIGHT).unwrap();
        assert_eq!((m.pairs.len(), m.run, m.lag), (4, 2, None), "January, March, May and June");
        assert!(!m.is_flagged());
        arrived.months.iter_mut().for_each(|m| m.usd = Maybe::unknown("not published"));
        let why = Mirror::of(&sent, &arrived, months(BASELINE), months(JUDGED), FREIGHT).unwrap_err();
        assert_eq!(why, "no month is known from both sides: not published");
    }

    #[test]
    fn where_two_always_agreed_every_gap_is_unusual() {
        let flat = mirror(&[1e6; 6], &[4e5; 6], |_| 1.06e6, |_| 10.6);
        assert_eq!((flat.unusual, flat.z.known()), (Some(true), None));
        let gaps = mirror(&[1e6; 6], &[4e5; 6], |i| if i < 7 { 0.0 } else { 1.06e6 }, |_| 10.6);
        assert_eq!(gaps.unusual, Some(false), "in seven months of the year before nothing had arrived at all");
        let sent = series(Side::Exporter, |_| 1e6, &[1e6; 6], |_| 10.0);
        let mut arrived = series(Side::Importer, usual, &[4e5; 6], |_| 10.6);
        arrived.months.iter_mut().take(7).for_each(|m| m.usd = Maybe::unknown("not published"));
        let m = Mirror::of(&sent, &arrived, months(BASELINE), months(JUDGED), FREIGHT).unwrap();
        assert_eq!((m.unusual, m.checks().strength()), (None, Strength::Moderate), "five months tell nothing");
    }
}
