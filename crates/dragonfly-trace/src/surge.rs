//! A third country suddenly gets much more of the goods while the direct trade falls: when is that worth an alert?
//!
//! The rule is the one of the specification: the mean of the judged months lies more than three standard deviations above
//! the mean of the twelve months of the baseline. Trade is lumpy, and this rule alone finds something at most dates where
//! nothing has happened (docs/calibration.md). So every country that it flags is put to seven more questions, and an alert
//! says which of them it has passed.

use dragonfly_core::{Maybe, Period, Range, Strength, TradeMonth, TradeSeries};

/// From how many standard deviations on a rise counts. The word of the specification.
pub const THRESHOLD: f64 = 3.0;
/// Of twelve months of the baseline so many have to be known.
const KNOWN_BEFORE: usize = 9;
/// So many judged months have to lie above all of the baseline: two of three.
const LASTING: (usize, usize) = (2, 3);
/// Fewer judged months cannot show whether something lasts.
const LASTING_FROM: usize = 3;
/// A rise that is less than this share of what the direct trade has lost cannot matter.
const SIZE: f64 = 0.01;
/// The second leg follows the first with a delay, and carries the goods of other origins too. So it is enough if it rises by
/// two standard deviations, and by a tenth of what the first leg brought.
const SECOND_THRESHOLD: f64 = 2.0;
const SECOND_SHARE: f64 = 0.1;
/// Of the normal distribution: 5 % lie above it.
const ONE_SIDED: f64 = 1.645;

/// Two spans of months of one series, compared. All values are means of a month.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub before: f64,
    pub after: f64,
    /// The standard deviation of a month of the baseline, with n - 1.
    pub spread: f64,
    /// The standard error of the difference between the two means.
    pub error: f64,
    /// The highest month of the baseline.
    pub highest: f64,
    /// The mean of the same calendar months in the baseline.
    pub season: Option<f64>,
    /// Judged months: known ones, those with any trade, and those above `highest`.
    pub judged: usize,
    pub active: usize,
    pub above: usize,
}

fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}

/// With n - 1. Exactly 0 if all are alike.
fn spread(v: &[f64]) -> f64 {
    if v.len() < 2 || v.iter().all(|x| *x == v[0]) {
        return 0.0;
    }
    let m = mean(v);
    (v.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (v.len() - 1) as f64).sqrt()
}

impl Change {
    /// `value` gives the number of a month, or why there is none. An error if too few months are known.
    fn of(
        s: &TradeSeries,
        baseline: Period,
        judged: Period,
        value: impl Fn(&TradeMonth) -> &Maybe<f64>,
    ) -> Result<Change, String> {
        let known = |p: Period, what: &str, enough: &dyn Fn(usize) -> bool| -> Result<Vec<(i8, f64)>, String> {
            let months = || s.months.iter().filter(|m| p.contains(m.month));
            let v: Vec<_> = months().filter_map(|m| Some((m.month.month(), *value(m).known()?))).collect();
            if enough(v.len()) {
                return Ok(v);
            }
            let why = months().find_map(|m| value(m).why()).unwrap_or("the series is too short");
            Err(format!("only {} of {} months of {what} are known: {why}", v.len(), p.len()))
        };
        let b = known(baseline, "the baseline", &|n| n >= 3 && n * 12 >= KNOWN_BEFORE * baseline.len())?;
        let j = known(judged, "the judged time", &|n| n >= 1 && n * 2 >= judged.len())?;
        let same_months: Vec<f64> = j
            .iter()
            .filter_map(|(month, _)| {
                let same: Vec<f64> = b.iter().filter(|(m, _)| m == month).map(|(_, v)| *v).collect();
                (!same.is_empty()).then(|| mean(&same))
            })
            .collect();
        let season = (same_months.len() == j.len()).then(|| mean(&same_months));
        let (b, j): (Vec<f64>, Vec<f64>) = (b.iter().map(|x| x.1).collect(), j.iter().map(|x| x.1).collect());
        let highest = b.iter().copied().fold(0.0, f64::max);
        let spread_after = if j.len() > 1 { spread(&j) } else { spread(&b) };
        Ok(Change {
            before: mean(&b),
            after: mean(&j),
            spread: spread(&b),
            error: (spread(&b).powi(2) / b.len() as f64 + spread_after.powi(2) / j.len() as f64).sqrt(),
            highest,
            season,
            judged: j.len(),
            active: j.iter().filter(|v| **v > 0.0).count(),
            above: j.iter().filter(|v| **v > highest).count(),
        })
    }

    pub fn of_usd(s: &TradeSeries, baseline: Period, judged: Period) -> Result<Change, String> {
        Change::of(s, baseline, judged, |m| &m.usd)
    }

    /// An error too if the publisher has worked out the weights from the values: they would only confirm themselves.
    pub fn of_kg(s: &TradeSeries, baseline: Period, judged: Period) -> Result<Change, String> {
        let used = || s.months.iter().filter(|m| baseline.contains(m.month) || judged.contains(m.month));
        let estimated = used().filter(|m| m.kg_estimated).count();
        if estimated > 0 {
            return Err(format!("the weight of {estimated} of {} months is estimated from the value", used().count()));
        }
        Change::of(s, baseline, judged, |m| &m.kg)
    }

    pub fn rise(&self) -> f64 {
        self.after - self.before
    }

    /// How many standard deviations the judged months lie above the baseline. `None` if all months of the baseline are alike.
    pub fn z(&self) -> Option<f64> {
        (self.spread > 0.0).then(|| self.rise() / self.spread)
    }

    /// Any rise from a baseline that never moved is above every threshold.
    pub fn exceeds(&self, threshold: f64) -> bool {
        self.z().map_or(self.rise() > 0.0, |z| z > threshold)
    }

    /// So much the two means may differ although nothing has changed.
    pub fn usual(&self) -> f64 {
        ONE_SIDED * self.error
    }

    /// Whether two of three judged months lie above everything in the baseline.
    fn lasts(&self) -> bool {
        self.above * LASTING.1 >= self.judged * LASTING.0
    }

    /// Whether there was nothing in the baseline, and something in two of three judged months.
    pub fn is_new(&self) -> bool {
        self.highest == 0.0 && self.active * LASTING.1 >= self.judged * LASTING.0
    }
}

/// The numbers of one third country.
#[derive(Clone, Debug, PartialEq)]
pub struct Legs {
    /// Origin to third country, in dollars.
    pub first: Change,
    /// The same in kilograms, or why that is not known.
    pub weight: Result<Change, String>,
    /// Third country to destination, in dollars.
    pub second: Result<Change, String>,
}

/// The answers to the seven questions. `None`: the numbers for it are missing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checks {
    /// The direct trade has lost more than it loses and gains all the time.
    pub direct_drop: Option<bool>,
    /// Not a single large delivery.
    pub lasting: Option<bool>,
    /// Not only the time of the year.
    pub season: Option<bool>,
    /// More goods, not only dearer ones.
    pub weight: Option<bool>,
    /// Enough to matter for what the direct trade has lost.
    pub size: Option<bool>,
    /// More than the trade with all other third countries has grown.
    pub others: Option<bool>,
    /// The third country sends more on to the destination.
    pub second_leg: Option<bool>,
}

impl Checks {
    /// All that can be said without the second leg.
    pub fn first_leg(&self) -> [Option<bool>; 6] {
        [self.direct_drop, self.lasting, self.season, self.weight, self.size, self.others]
    }

    pub fn strength(&self) -> Strength {
        if self.first_leg().contains(&Some(false)) || self.second_leg == Some(false) {
            Strength::Weak
        } else if self.second_leg == Some(true) {
            Strength::Strong
        } else {
            Strength::Moderate
        }
    }
}

/// Whether the rule of the specification flags a country, or there is trade where there was none at all.
pub fn is_flagged(direct: &Change, first: &Change) -> bool {
    let drop = -direct.rise();
    let new = first.is_new() && first.rise() >= SIZE * drop;
    drop > 0.0 && (new || (first.highest > 0.0 && first.exceeds(THRESHOLD)))
}

/// Puts the seven questions. `others` is what all third countries but this one got in a month, before and after.
pub fn check(direct: &Change, legs: &Legs, others: Option<(f64, f64)>) -> Checks {
    let first = &legs.first;
    let growth = others.filter(|(before, _)| *before > 0.0).map(|(before, after)| after / before);
    Checks {
        direct_drop: Some(-direct.rise() > direct.usual()),
        lasting: (first.judged >= LASTING_FROM).then(|| first.lasts()),
        season: first.season.map(|s| Change { before: s, ..*first }.exceeds(THRESHOLD)),
        weight: legs.weight.as_ref().ok().map(|w| w.exceeds(THRESHOLD)),
        size: Some(first.rise() >= SIZE * -direct.rise()),
        // As if this country had grown like all the others.
        others: growth
            .map(|g| Change { before: first.before * g, spread: first.spread * g, ..*first }.exceeds(THRESHOLD)),
        second_leg: legs
            .second
            .as_ref()
            .ok()
            .map(|s| s.exceeds(SECOND_THRESHOLD) && s.rise() >= SECOND_SHARE * first.rise()),
    }
}

/// `rerouting_absorption_ratio`: how much of the direct drop came back through this country, with the range in which it
/// lies. `None` if nothing dropped.
///
/// The ratio of the specification is the rise into the country over the drop of the direct trade. No more can have been
/// rerouted than the country really sent on, so its own rise towards the destination is the limit where it is known.
/// The range goes from what both legs show for certain to all that the first leg allows: a country may not report all that
/// it sends on.
pub fn absorption(direct: &Change, legs: &Legs) -> Option<Range> {
    let drop = -direct.rise();
    if drop <= 0.0 {
        return None;
    }
    let share = |part: f64, of: f64| if of > 0.0 { (part / of).clamp(0.0, 1.0) } else { 1.0 };
    let certain = |c: &Change| (c.rise() - c.usual()).max(0.0);
    let first = legs.first.rise().max(0.0);
    let central = legs.second.as_ref().map_or(first, |s| first.min(s.rise().max(0.0)));
    let low = legs.second.as_ref().map_or(0.0, |s| certain(&legs.first).min(certain(s)));
    let high = first + legs.first.usual();
    let (small_drop, large_drop) = (drop - direct.usual(), drop + direct.usual());
    Range::around(share(central, drop), share(low, large_drop), share(high, small_drop))
}

/// The smallest rise a month that would be flagged.
pub fn smallest_visible(first: &Change) -> f64 {
    THRESHOLD * first.spread
}
