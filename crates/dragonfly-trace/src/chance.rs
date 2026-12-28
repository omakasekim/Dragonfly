//! How often the detector finds something where nothing is known to have happened.
//!
//! `examples/calibrate.rs` has let it judge eighty goods drawn by lot, at many dates before 2022, as if a measure had come
//! into force there. It uses the code that searches, and writes the two tables that are read here. docs/calibration.md
//! explains the numbers.

use std::sync::LazyLock;

use dragonfly_core::{Maybe, Month, Period};
use serde::{Deserialize, Serialize};

const SURGES: &str = include_str!("chance.csv");
const GAPS: &str = include_str!("chance_gaps.csv");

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
    /// The ratio of absorption that comes out if all that is flagged is believed, as the specification has it.
    pub absorption_ratio: f64,
    /// The same if only those are believed that pass every check about the first leg: what a search gives where no second
    /// leg is known.
    pub absorption_ratio_moderate: f64,
    /// And only those that pass the check about the second leg too: what a search gives where all of them are known.
    pub absorption_ratio_strong: f64,
}

/// How often something was found: of all countries that got the good in the baseline, and of all that got nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rates {
    traded: f64,
    new: f64,
}

impl Rates {
    fn expect(self, traded: usize, new: usize) -> f64 {
        self.traded * traded as f64 + self.new * new as f64
    }
}

struct Line {
    flagged: Rates,
    passed: Rates,
    both: Rates,
    /// Of all that was flagged, of what passed the first leg, and of what passed both.
    ratios: [f64; 3],
}

/// A table with names above its columns. It is built into the program, so what is wrong with it is found by the tests.
fn rows(table: &'static str) -> impl Iterator<Item = impl Fn(&str) -> f64> {
    let mut lines = table.lines();
    let names: Vec<&str> = lines.next().unwrap_or_default().split(',').collect();
    lines.map(move |line| {
        let names = names.clone();
        let values: Vec<f64> = line.split(',').map(|v| v.parse().expect("a number in a table of chance")).collect();
        move |name: &str| {
            let place = names.iter().position(|n| *n == name).expect("a column of a table of chance");
            values[place]
        }
    })
}

/// By the months between the baseline and the judged ones, and the number of the judged ones.
static TABLE: LazyLock<Vec<((usize, usize), Line)>> = LazyLock::new(|| {
    let read = |v: &dyn Fn(&str) -> f64| {
        let share = |n: &str, of: &str| if v(of) > 0.0 { v(n) / v(of) } else { 0.0 };
        let line = Line {
            flagged: Rates { traded: share("flagged", "tested"), new: share("new_flagged", "new_tested") },
            passed: Rates { traded: share("passed", "tested"), new: share("new_passed", "new_tested") },
            both: Rates {
                traded: share("both_passed", "both_tested"),
                new: share("both_new_passed", "both_new_tested"),
            },
            ratios: [v("ratio_flagged"), v("ratio_passed"), v("both_ratio")],
        };
        ((v("gap") as usize, v("months") as usize), line)
    };
    rows(SURGES).map(|v| read(&v)).collect()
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
    Maybe::Known(ByChance {
        flagged: line.flagged.expect(traded, new),
        moderate: line.passed.expect(traded, new),
        strong: line.both.expect(traded, new),
        absorption_ratio: line.ratios[0],
        absorption_ratio_moderate: line.ratios[1],
        absorption_ratio_strong: line.ratios[2],
    })
}

/// How many of so many pairs of countries report the same trade so differently that there is an alert of this strength or a
/// greater one, although nothing is known to have happened: weak, moderate, strong.
pub fn gaps(pairs: usize, judged: Period) -> Maybe<[f64; 3]> {
    let row = rows(GAPS).find(|v| v("months") as usize == judged.len() && v("pairs") > 0.0);
    match row {
        Some(v) => Maybe::Known(["flagged", "moderate", "strong"].map(|n| v(n) / v("pairs") * pairs as f64)),
        None => Maybe::unknown(format!(
            "how often chance finds a gap was measured for 1 to 12 months, and not for {judged}"
        )),
    }
}

/// The months that the calibration takes for a baseline of twelve months that ends here.
pub fn spans(end: Month, gap: usize, months: usize) -> Option<(Period, Period)> {
    let baseline = Period::new(end.plus(-11)?, end)?;
    let first = end.plus(i32::try_from(gap).ok()? + 1)?;
    Some((baseline, Period::new(first, first.plus(i32::try_from(months).ok()? - 1)?)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = include_str!("../../../docs/calibration.md");
    const FOUND: &str = include_str!("../../../docs/calibration-found.csv");

    fn span(gap: usize, months: usize) -> (Period, Period) {
        spans("2021-12".parse().unwrap(), gap, months).unwrap()
    }

    #[test]
    fn the_tables_are_whole_and_make_sense() {
        let places: Vec<(usize, usize)> = TABLE.iter().map(|(p, _)| *p).collect();
        let all: Vec<(usize, usize)> = (0..=12).flat_map(|gap| (1..=12).map(move |months| (gap, months))).collect();
        assert_eq!(places, all);
        for v in rows(SURGES) {
            let at = (v("gap"), v("months"));
            for [more, less] in [
                ["tested", "flagged"],
                ["flagged", "passed"],
                ["new_tested", "new_flagged"],
                ["new_flagged", "new_passed"],
                ["both_tested", "both_passed"],
                ["both_new_tested", "both_new_passed"],
            ] {
                assert!(v(more) >= v(less) && v(more) > 0.0, "{at:?}: {less} of {more}");
            }
            assert!(v("dates") > 1000.0 && v("both_dates") > 1000.0, "{at:?}: too few to say anything");
            assert!(v("ratio_flagged") >= v("ratio_passed") && v("ratio_flagged") <= 1.0, "{at:?}");
            assert!(v("both_ratio") >= 0.0 && v("both_ratio") <= v("ratio_flagged"), "{at:?}");
        }
        let months: Vec<f64> = rows(GAPS).map(|v| v("months")).collect();
        assert_eq!(months, (1..=12).map(f64::from).collect::<Vec<_>>());
        for v in rows(GAPS) {
            assert!(v("pairs") > 1000.0 && v("pairs") >= v("flagged"));
            assert!(v("flagged") >= v("moderate") && v("moderate") >= v("strong"));
            assert!(v("months") >= 3.0 || v("flagged") == 0.0, "nothing lasts for three months in two");
        }
    }

    #[test]
    fn what_is_expected_grows_with_the_search() {
        let (baseline, judged) = span(0, 6);
        let of = |traded, new| *expected(traded, new, baseline, judged).known().unwrap();
        let (one, ten) = (of(100, 50), of(1000, 500));
        assert!(one.flagged > one.moderate && one.moderate > one.strong && one.strong > 0.0, "{one:?}");
        assert!((ten.flagged - 10.0 * one.flagged).abs() < 1e-9 && (ten.strong - 10.0 * one.strong).abs() < 1e-9);
        assert_eq!(ten.absorption_ratio, one.absorption_ratio, "it is about a search and not about a country");
        assert_eq!(of(0, 0).flagged, 0.0);
        let gap = gaps(200, judged).known().copied().unwrap();
        assert!((gap[0] - 2.0 * gaps(100, judged).known().unwrap()[0]).abs() < 1e-9 && gap[0] >= gap[1]);
        // What was not measured is not known.
        for (gap, months) in [(13, 6), (0, 13)] {
            let (b, j) = span(gap, months);
            assert!(expected(100, 0, b, j).why().unwrap().contains("at most 12"), "{gap} {months}");
        }
        assert!(expected(100, 0, judged, baseline).known().is_none(), "judged before the baseline");
        assert!(gaps(100, span(0, 13).1).known().is_none());
    }

    /// The page is written by hand around tables that come from the program.
    #[test]
    fn the_page_shows_the_numbers_of_the_tables() {
        let share = |a: f64, b: f64| 100.0 * a / b;
        let whole = |v: f64| {
            let digits = format!("{v:.0}");
            let parts: Vec<&str> =
                digits.as_bytes().rchunks(3).rev().map(|c| std::str::from_utf8(c).unwrap()).collect();
            parts.join(",")
        };
        let has = |cells: &[String]| {
            let line = format!("| {} |", cells.join(" | "));
            assert!(PAGE.lines().any(|l| l == line), "the page has no line {line}");
        };
        for v in rows(SURGES) {
            let (gap, months) = (v("gap"), v("months"));
            if gap == 0.0 && [1.0, 3.0, 6.0, 12.0].contains(&months) {
                has(&[
                    format!("{months}"),
                    whole(v("dates")),
                    whole(v("tested")),
                    format!("{:.2}", share(v("flagged"), v("tested"))),
                    format!("{:.2}", share(v("passed"), v("tested"))),
                    format!("{:.1}", (v("flagged") + v("new_flagged")) / v("dates")),
                    format!("{:.2}", (v("passed") + v("new_passed")) / v("dates")),
                    format!("{:.2}", v("ratio_flagged")),
                    format!("{:.2}", v("ratio_passed")),
                ]);
                has(&[
                    format!("{months}"),
                    whole(v("both_dates")),
                    whole(v("both_tested")),
                    whole(v("both_passed")),
                    format!("{:.3}", share(v("both_passed"), v("both_tested"))),
                    format!("{:.4}", v("both_ratio")),
                ]);
            }
        }
        for v in rows(GAPS).filter(|v| [3.0, 6.0, 12.0].contains(&v("months"))) {
            has(&[
                format!("{}", v("months")),
                whole(v("pairs")),
                format!("{:.1}", share(v("flagged"), v("pairs"))),
                format!("{:.2}", share(v("moderate"), v("pairs"))),
                format!("{:.2}", share(v("strong"), v("pairs"))),
            ]);
        }
        let found: Vec<_> = rows(FOUND).collect();
        for part in [0.05, 0.1, 0.2, 0.5, 1.0] {
            let mut cells = vec![format!("{:.0} %", part * 100.0)];
            for months in [1.0, 3.0, 6.0, 12.0] {
                let v = found.iter().find(|v| v("months") == months && v("share") == part).unwrap();
                let [a, b, c] = ["flagged", "passed", "both"].map(|n| share(v(n), v("ways")));
                cells.push(format!("{a:.0} / {b:.0} / {c:.0}"));
            }
            has(&cells);
        }
    }
}
