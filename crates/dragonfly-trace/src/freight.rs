//! What freight and insurance cost. Exports are valued without them and imports mostly with them, so that the same goods are
//! worth more on arrival. How much more, nobody knows for a single trade; but about one importer in three reports both
//! values, so the margin can be measured for the very good that is looked at.

use std::collections::BTreeMap;

use dragonfly_core::{Country, Range};

use crate::say::percent;

/// The working paper 18/16 of the IMF (Marini, Dippelsman and Stanger, 2018) puts the margin at 6 % for all goods together,
/// where 10 % were taken before. For single goods it is far wider: of eighty goods drawn by lot 62 had enough importers in
/// June 2022, and in the middle one of these the dearest tenth of the importers paid 21 % or more (docs/calibration.md).
/// Some importers leave freight out without saying so.
const NOT_MEASURED: Range = Range { low: 0.0, central: 0.06, high: 0.21 };
/// So many importers have to report both values.
const ENOUGH: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Freight {
    /// As a share of the value without freight.
    pub range: Range,
    /// How many importers it was measured from. 0: it was not.
    pub importers: usize,
    /// Whether the middle is what this importer itself reports.
    pub own: bool,
}

impl Freight {
    /// `by_importer` has a margin for everyone who reports this good with and without freight.
    pub fn of(by_importer: &BTreeMap<Country, f64>, importer: Country) -> Freight {
        // Whoever pays more than the goods are worth has made a mistake.
        let sane = |m: &f64| *m > 0.0 && *m < 1.0;
        let own = by_importer.get(&importer).copied().filter(sane);
        let mut all: Vec<f64> = by_importer.values().copied().filter(sane).collect();
        all.sort_by(f64::total_cmp);
        let measured = all.len() >= ENOUGH;
        let at = |share: f64| all[((all.len() - 1) as f64 * share).round() as usize];
        let range = if measured { Range { low: at(0.1), central: at(0.5), high: at(0.9) } } else { NOT_MEASURED };
        let central = own.unwrap_or(range.central);
        Freight {
            range: Range { low: range.low.min(central), central, high: range.high.max(central) },
            importers: if measured { all.len() } else { 0 },
            own: own.is_some(),
        }
    }

    /// Where the range comes from, in one sentence.
    pub fn says(&self) -> String {
        let r = self.range;
        let source = match self.importers {
            0 => "which is wide, because too few importers report this good with and without them".to_string(),
            n => format!("as {n} importers report them for this good, without the highest and the lowest tenth"),
        };
        let middle = if self.own { ", what the importer itself reports," } else { "" };
        format!(
            "Freight and insurance are taken as {} to {} of the value, with {}{middle} in the middle, {source}.",
            percent(r.low),
            percent(r.high),
            percent(r.central)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn margins(of: &[f64]) -> BTreeMap<Country, f64> {
        Country::all().zip(of.iter().copied()).collect()
    }

    #[test]
    fn it_is_measured_where_enough_importers_tell() {
        let all: Vec<f64> = (1..=11).map(|n| f64::from(n) / 100.0).collect();
        let nobody: Country = "TKL".parse().unwrap();
        let f = Freight::of(&margins(&all), nobody);
        assert_eq!(f, Freight { range: Range::new(0.02, 0.06, 0.1).unwrap(), importers: 11, own: false });
        let first = Country::all().next().unwrap();
        let f = Freight::of(&margins(&all), first);
        assert_eq!(f.range, Range::new(0.01, 0.01, 0.1).unwrap(), "its own margin is below all others");
        assert!(f.own && f.says().contains("what the importer itself reports"), "{}", f.says());
        let few = Freight::of(&margins(&all[..7]), nobody);
        assert_eq!((few.range, few.importers), (NOT_MEASURED, 0));
        assert!(few.says().contains("too few importers"), "{}", few.says());
    }

    #[test]
    fn nonsense_does_not_count() {
        let nobody: Country = "TKL".parse().unwrap();
        let nonsense = [f64::INFINITY, f64::NAN, -0.5, 0.0, 1.0, 7.0, 3.0, 2.0, 5.0];
        assert_eq!(Freight::of(&margins(&nonsense), nobody).range, NOT_MEASURED);
        assert_eq!(Freight::of(&BTreeMap::from([(nobody, 12.0)]), nobody).range, NOT_MEASURED);
        // One that is sane is taken, although the rest was not measured.
        assert_eq!(Freight::of(&BTreeMap::from([(nobody, 0.3)]), nobody).range, Range::new(0.0, 0.3, 0.3).unwrap());
    }
}
