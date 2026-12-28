//! How often the detector finds something where nothing is known to have happened.
//!
//! `examples/calibrate.rs` has let it judge eighty goods drawn by lot, at many dates before 2022, as if a measure had come
//! into force there. It uses the code that searches, and writes the table that is read here. docs/calibration.md explains
//! the numbers.

use std::sync::LazyLock;

use dragonfly_core::{Maybe, Month, Period, Strength};
use serde::{Deserialize, Serialize};

/// What the same search finds in the mean where nothing is known to have happened.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ByChance {
    /// Countries above the threshold of the specification.
    pub flagged: f64,
    /// Those that pass every check about the first leg, so that they would be moderate if the second one were not known.
    pub moderate: f64,
    /// Those that pass the check about the second leg too.
    pub strong: f64,
    /// The ratio of absorption that comes out if all that is flagged is believed.
    pub absorption_ratio: f64,
}

impl ByChance {
    /// How many countries would get this strength or a greater one.
    pub fn with(&self, strength: Strength) -> f64 {
        match strength {
            Strength::Weak => self.flagged,
            Strength::Moderate => self.moderate,
            Strength::Strong => self.strong,
        }
    }
}

/// How often something was found: of all countries that got the good in the baseline, and of all that got nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Rates {
    traded: f64,
    new: f64,
}

struct Line {
    flagged: Rates,
    passed: Rates,
    both: Rates,
    ratio: f64,
}

/// By the months between the baseline and the judged ones, and the number of the judged ones.
static TABLE: LazyLock<Vec<((usize, usize), Line)>> = LazyLock::new(|| {
    let read = |line: &str| {
        let v: Vec<f64> = line.split(',').map(|n| n.parse().expect("chance.csv: a number")).collect();
        let [gap, months, _, tested, flagged, passed, both, new_tested, new_flagged, new_passed, new_both, ratio, ..] =
            v[..]
        else {
            panic!("chance.csv: {line}")
        };
        let rates = |traded: f64, new: f64| Rates { traded: traded / tested, new: new / new_tested };
        let line = Line {
            flagged: rates(flagged, new_flagged),
            passed: rates(passed, new_passed),
            both: rates(both, new_both),
            ratio,
        };
        ((gap as usize, months as usize), line)
    };
    include_str!("chance.csv").lines().skip(1).map(read).collect()
});

/// For a search among `traded` countries that got the good in the baseline and `new` ones that got nothing.
pub fn expected(traded: usize, new: usize, baseline: Period, judged: Period) -> Maybe<ByChance> {
    let gap = usize::try_from(judged.first().since(baseline.last()) - 1).unwrap_or(usize::MAX);
    let Some((_, line)) = TABLE.iter().find(|(place, _)| *place == (gap, judged.len())) else {
        return Maybe::unknown(format!(
            "how often chance finds something was measured for at most 12 judged months, at most 12 months after the \
             baseline, and not for {judged}"
        ));
    };
    let number = |r: Rates| r.traded * traded as f64 + r.new * new as f64;
    Maybe::Known(ByChance {
        flagged: number(line.flagged),
        moderate: number(line.passed),
        strong: number(line.both),
        absorption_ratio: line.ratio,
    })
}

/// The months that the calibration takes for a baseline of twelve months that ends here.
pub fn spans(end: Month, gap: usize, months: usize) -> Option<(Period, Period)> {
    let baseline = Period::new(end.plus(-11)?, end)?;
    let first = end.plus(i32::try_from(gap).ok()? + 1)?;
    Some((baseline, Period::new(first, first.plus(i32::try_from(months).ok()? - 1)?)?))
}
