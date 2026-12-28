//! How often the detector finds something where nothing is known to have happened.
//!
//! `examples/calibrate.rs` has let it judge eighty goods drawn by lot, at many dates before 2022, as if a measure had come
//! into force there. It uses the code that searches, and writes the four tables that are read here. docs/calibration.md
//! explains the numbers.

use std::sync::LazyLock;

use dragonfly_core::{Maybe, Month, Period, Side};
use serde::{Deserialize, Serialize};

const SURGES: &str = include_str!("chance.csv");
const SIDES: &str = include_str!("chance_sides.csv");
const HALVES: &str = include_str!("chance_halves.csv");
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
    /// Of countries of which only the sales to the destination are known.
    half_seen: Rates,
    /// Of all that was flagged, of what passed the first leg, and of what passed both.
    ratios: [f64; 3],
    buyers: Buyers,
}

/// How many times as much is found by chance if not the seller but the buyers report the same ways.
struct Buyers {
    flagged: f64,
    passed: f64,
    ratio_flagged: f64,
    ratio_passed: f64,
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
    let read = |v: &dyn Fn(&str) -> f64, h: &dyn Fn(&str) -> f64, s: &dyn Fn(&str) -> f64| {
        let rates = |v: &dyn Fn(&str) -> f64, [n, of, new, of_new]: [&str; 4]| {
            let share = |n: &str, of: &str| if v(of) > 0.0 { v(n) / v(of) } else { 0.0 };
            Rates { traded: share(n, of), new: share(new, of_new) }
        };
        let passed = ["passed", "tested", "new_passed", "new_tested"];
        let line = Line {
            flagged: rates(v, ["flagged", "tested", "new_flagged", "new_tested"]),
            passed: rates(v, passed),
            both: rates(v, ["both_passed", "both_tested", "both_new_passed", "both_new_tested"]),
            half_seen: rates(h, passed),
            ratios: [v("ratio_flagged"), v("ratio_passed"), v("both_ratio")],
            buyers: buyers(s),
        };
        ((v("gap") as usize, v("months") as usize), line)
    };
    rows(SURGES).zip(rows(HALVES)).zip(rows(SIDES)).map(|((v, h), s)| read(&v, &h, &s)).collect()
});

/// Countries with and without trade in the baseline are taken together here, because few of the latter pass.
fn buyers(s: &dyn Fn(&str) -> f64) -> Buyers {
    let often = |side: &str, what: &str| {
        let sum = |n: &str| s(&format!("{side}{n}")) + s(&format!("{side}new_{n}"));
        sum(what) / sum("tested")
    };
    Buyers {
        flagged: often("buyers_", "flagged") / often("", "flagged"),
        passed: often("buyers_", "passed") / often("", "passed"),
        ratio_flagged: s("buyers_ratio_flagged") / s("ratio_flagged"),
        ratio_passed: s("buyers_ratio_passed") / s("ratio_passed"),
    }
}

fn line(baseline: Period, judged: Period) -> Result<&'static Line, String> {
    let gap = usize::try_from(judged.first().since(baseline.last()) - 1).unwrap_or(usize::MAX);
    TABLE.iter().find(|(place, _)| *place == (gap, judged.len())).map(|(_, line)| line).ok_or_else(|| {
        format!(
            "how often chance finds something was measured for at most 12 judged months, at most 12 months after the \
             baseline, and not for {judged}"
        )
    })
}

/// For a search among `traded` countries that got the good in the baseline and `new` ones that got nothing.
///
/// Ways through all countries were judged by what the seller reports. Where the buyers do, more is found by chance: so much
/// more as was found on ways through member states of the EU, of which both sides report.
pub fn expected(traded: usize, new: usize, baseline: Period, judged: Period, seen_by: Side) -> Maybe<ByChance> {
    line(baseline, judged).map_or_else(Maybe::unknown, |line| {
        let times = |of: fn(&Buyers) -> f64| if seen_by == Side::Importer { of(&line.buyers) } else { 1.0 };
        let (passed, ratio_passed) = (times(|b| b.passed), times(|b| b.ratio_passed));
        Maybe::Known(ByChance {
            flagged: line.flagged.expect(traded, new) * times(|b| b.flagged),
            moderate: line.passed.expect(traded, new) * passed,
            strong: line.both.expect(traded, new) * passed,
            absorption_ratio: (line.ratios[0] * times(|b| b.ratio_flagged)).min(1.0),
            absorption_ratio_moderate: (line.ratios[1] * ratio_passed).min(1.0),
            absorption_ratio_strong: (line.ratios[2] * ratio_passed).min(1.0),
        })
    })
}

/// How many countries are half seen where nothing is known to have happened: among `traded` ones that sold the good to the
/// destination in the baseline and `new` ones that sold none, all of which do not say what they got.
pub fn half_seen(traded: usize, new: usize, baseline: Period, judged: Period) -> Maybe<f64> {
    line(baseline, judged).map_or_else(Maybe::unknown, |line| Maybe::Known(line.half_seen.expect(traded, new)))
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
            assert!(v("secret") > 0.0 && v("secret") < v("dates"), "{at:?}");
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

    /// Of the countries that keep silent the second half of the way is judged, and it passes one question fewer.
    #[test]
    fn the_table_of_what_is_half_seen_is_whole_too() {
        for (v, h) in rows(SURGES).zip(rows(HALVES)) {
            let at = (h("gap"), h("months"));
            assert_eq!((v("gap"), v("months")), at);
            for [more, less] in [
                ["tested", "flagged"],
                ["flagged", "passed"],
                ["new_tested", "new_flagged"],
                ["new_flagged", "new_passed"],
            ] {
                assert!(h(more) >= h(less) && h(more) > 0.0, "{at:?}: {less} of {more}");
            }
            assert!(h("dates") > 1000.0 && h("hidden") > 0.0 && h("hidden") < h("dates"), "{at:?}");
            // Where one is half seen the ratio is not always hidden, but it is never hidden without one.
            assert!(h("hidden") <= h("passed") + h("new_passed"), "{at:?}");
        }
        assert_eq!(rows(SURGES).count(), rows(HALVES).count());
        let (baseline, judged) = span(0, 6);
        let of = |traded, new| *half_seen(traded, new, baseline, judged).known().unwrap();
        assert!(of(100, 0) > 0.0 && (of(200, 0) - 2.0 * of(100, 0)).abs() < 1e-12 && of(100, 50) > of(100, 0));
        assert_eq!(of(0, 0), 0.0);
        let (baseline, late) = span(13, 6);
        assert!(half_seen(100, 0, baseline, late).why().unwrap().contains("at most 12"));
    }

    /// The buyers' reports of the same ways go up and down more, so by chance more is found in them. A search that has to
    /// rely on them would call its alerts rarer than they are if it took the numbers of the seller's reports.
    #[test]
    fn by_what_the_buyers_report_more_is_found_by_chance() {
        assert_eq!(rows(SIDES).count(), rows(SURGES).count());
        for (v, s) in rows(SURGES).zip(rows(SIDES)) {
            let at = (v("gap") as usize, v("months") as usize);
            assert_eq!(at, (s("gap") as usize, s("months") as usize));
            assert!(s("dates") > 1000.0 && s("buyers_dates") > 1000.0, "{at:?}: too few to say anything");
            let (baseline, judged) = span(at.0, at.1);
            let by = |side| *expected(150, 80, baseline, judged, side).known().unwrap();
            let (seller, buyers) = (by(Side::Exporter), by(Side::Importer));
            for (what, a, b) in [
                ("flagged", seller.flagged, buyers.flagged),
                ("moderate", seller.moderate, buyers.moderate),
                ("strong", seller.strong, buyers.strong),
                ("ratio", seller.absorption_ratio, buyers.absorption_ratio),
                ("ratio of moderate ones", seller.absorption_ratio_moderate, buyers.absorption_ratio_moderate),
            ] {
                assert!(b >= a && b <= 3.0 * a && b.is_finite(), "{at:?}, {what}: {a} and {b}");
            }
            assert!(buyers.absorption_ratio <= 1.0, "{at:?}");
        }
    }

    #[test]
    fn what_is_expected_grows_with_the_search() {
        let (baseline, judged) = span(0, 6);
        let of = |traded, new| *expected(traded, new, baseline, judged, Side::Exporter).known().unwrap();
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
            assert!(expected(100, 0, b, j, Side::Exporter).why().unwrap().contains("at most 12"), "{gap} {months}");
        }
        assert!(expected(100, 0, judged, baseline, Side::Exporter).known().is_none(), "judged before the baseline");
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
        let text = PAGE.split_whitespace().collect::<Vec<_>>().join(" ");
        let says = |sentence: String| assert!(text.contains(&sentence), "the page does not say: {sentence}");
        let secret =
            rows(SURGES).filter(|v| v("gap") == 0.0).map(|v| share(v("secret"), v("dates"))).collect::<Vec<_>>();
        says(format!(
            "in {:.1} of 100 searches with one judged month, in {:.1} with three, in {:.1} with six and in {:.1} with twelve.",
            secret[0], secret[2], secret[5], secret[11]
        ));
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
        for s in rows(SIDES).filter(|s| s("gap") == 0.0 && [1.0, 3.0, 6.0, 12.0].contains(&s("months"))) {
            for (who, side) in [("the seller", ""), ("the buyers", "buyers_")] {
                let v = |n: &str| s(&format!("{side}{n}"));
                has(&[
                    format!("{}", s("months")),
                    who.into(),
                    whole(v("dates")),
                    whole(v("tested")),
                    format!("{:.2}", share(v("flagged"), v("tested"))),
                    format!("{:.2}", share(v("passed"), v("tested"))),
                    format!("{:.2}", v("ratio_flagged")),
                    format!("{:.3}", v("ratio_passed")),
                ]);
            }
        }
        for h in rows(HALVES).filter(|h| h("gap") == 0.0 && [1.0, 3.0, 6.0, 12.0].contains(&h("months"))) {
            has(&[
                format!("{}", h("months")),
                whole(h("dates")),
                whole(h("tested")),
                format!("{:.2}", share(h("flagged"), h("tested"))),
                format!("{:.2}", share(h("passed"), h("tested"))),
                format!("{:.2}", (h("passed") + h("new_passed")) / h("dates")),
                format!("{:.1}", share(h("hidden"), h("dates"))),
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
