//! What has to hold for any trade at all, tried on some thousand made-up series.

use dragonfly_core::{Maybe, Month, Period, Range, Side, Strength, TradeMonth, TradeSeries, Valuation};
use dragonfly_trace::field::{Field, Way};
use dragonfly_trace::mirror::Mirror;
use dragonfly_trace::surge::Change;

/// Numbers that look random and are the same on every computer (xorshift).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }

    /// A whole number of dollars, sometimes none.
    fn lumpy(&mut self, level: f64, often: f64) -> f64 {
        if self.next() < often { (level * (0.4 + 1.6 * self.next() * self.next())).round() } else { 0.0 }
    }
}

const FIRST: &str = "2023-01";

fn period() -> (Period, Period) {
    ("2023".parse().unwrap(), "2024-01..2024-06".parse().unwrap())
}

fn series(reporter: &str, side: Side, partner: &str, usd: Vec<Maybe<f64>>) -> TradeSeries {
    let first: Month = FIRST.parse().unwrap();
    let months = usd.into_iter().enumerate().map(|(i, usd)| TradeMonth {
        month: first.plus(i as i32).unwrap(),
        // A dollar for each hundred grams.
        kg: usd.clone().map(|v| v / 10.0),
        usd,
        kg_estimated: false,
    });
    TradeSeries {
        reporter: reporter.parse().unwrap(),
        side,
        partner: partner.parse().unwrap(),
        hs_code: "854231".parse().unwrap(),
        valuation: if side == Side::Importer { Valuation::Cif } else { Valuation::Fob },
        publisher: "nobody".into(),
        months: months.collect(),
    }
}

const WAYS: [&str; 5] = ["NIU", "NFK", "SPM", "TKL", "PCN"];

/// Trade from NRU to USA that falls, and five third countries of which the first may get more.
fn field(d: &mut Dice) -> Field {
    let mut flow = |a: &str, b: &str, side: Side, before: f64, after: f64, often: f64| {
        let usd = (0..18).map(|i| Maybe::Known(d.lumpy(if i < 12 { before } else { after }, often))).collect();
        if side == Side::Exporter { series(a, side, b, usd) } else { series(b, side, a, usd) }
    };
    let mut pick = Dice(77);
    let direct = flow("NRU", "USA", Side::Exporter, 1e7, 5e6, 1.0);
    let ways = WAYS
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let level = 10f64.powf(3.0 + 3.0 * pick.next());
            let more = if i == 0 { 2e6 } else { 0.0 };
            Way {
                country: w.parse().unwrap(),
                first: flow("NRU", w, Side::Exporter, level, level + more, 0.8),
                second: [
                    flow(w, "USA", Side::Exporter, level, level + more, 0.8),
                    flow(w, "USA", Side::Importer, level, level + more, 0.8),
                ],
                first_mirrored: flow("NRU", w, Side::Importer, level, level + more, 0.8),
            }
        })
        .collect();
    Field {
        good: "854231".parse().unwrap(),
        revision: dragonfly_core::HsRevision::Hs2022,
        origin: "NRU".parse().unwrap(),
        destination: "USA".parse().unwrap(),
        seen_by: Side::Exporter,
        direct_mirrored: flow("NRU", "USA", Side::Importer, 1e7, 5e6, 1.0),
        rest: Some(flow("NRU", "USA", Side::Exporter, 1e6, 1.5e6, 1.0)),
        direct,
        ways,
    }
}

fn each(f: &mut Field, change: &mut dyn FnMut(&mut TradeMonth)) {
    let direct = [&mut f.direct, &mut f.direct_mirrored].into_iter().chain(&mut f.rest);
    let all = direct.chain(f.ways.iter_mut().flat_map(|w| {
        let [a, b] = &mut w.second;
        [&mut w.first, a, b, &mut w.first_mirrored]
    }));
    all.flat_map(|s| s.months.iter_mut()).for_each(change);
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn the_unit_of_money_changes_nothing() {
    let (baseline, judged) = period();
    let (mut d, mut found, mut secrets) = (Dice(1), 0, 0);
    for _ in 0..500 {
        let f = field(&mut d);
        let one = f.judge(baseline, judged).unwrap();
        secrets += usize::from(one.secret.is_some());
        for by in [2.0, 1000.0, 0.125] {
            let mut g = f.clone();
            each(&mut g, &mut |m| m.usd = m.usd.clone().map(|v| v * by));
            let other = g.judge(baseline, judged).unwrap();
            assert_eq!(one.findings.len(), other.findings.len());
            assert_eq!(one.secret.is_some(), other.secret.is_some());
            for (a, b) in one.findings.iter().zip(&other.findings) {
                assert_eq!((a.country, a.checks), (b.country, b.checks));
                match (a.legs.first.z(), b.legs.first.z()) {
                    (Some(x), Some(y)) => assert!(close(x, y), "{x} {y}"),
                    (x, y) => assert_eq!(x, y),
                }
                for (x, y) in [
                    (a.absorption.low, b.absorption.low),
                    (a.absorption.central, b.absorption.central),
                    (a.absorption.high, b.absorption.high),
                ] {
                    assert!(close(x, y), "{x} {y}");
                }
            }
            found += one.findings.len();
        }
    }
    assert!(found > 500, "{found}");
    assert!((50..450).contains(&secrets), "{secrets}");
}

#[test]
fn goods_that_only_get_another_name_are_noticed() {
    let (baseline, judged) = period();
    let mut d = Dice(7);
    let mut fell = 0;
    for _ in 0..1000 {
        // The same is sold as before, but from the measure on two thirds of it under the rest of the chapter.
        let sold: Vec<f64> = (0..18).map(|_| d.lumpy(1e7, 1.0)).collect();
        let left: Vec<f64> = (0..18).map(|_| d.lumpy(1e6, 1.0)).collect();
        let hidden = |i: usize| if i < 12 { 0.0 } else { sold[i] * 2.0 / 3.0 };
        let make = |v: &dyn Fn(usize) -> f64| {
            series("NRU", Side::Exporter, "USA", (0..18).map(|i| Maybe::Known(v(i))).collect())
        };
        let shown = make(&|i| sold[i] - hidden(i));
        let f = Field { direct: shown.clone(), rest: Some(make(&|i| left[i] + hidden(i))), ..field(&mut d) };
        let j = f.judge(baseline, judged).unwrap();
        if -j.direct.rise() > j.direct.usual() {
            fell += 1;
            assert!(j.secret.is_some(), "{:?}", j.direct);
        }
        // Where the rest stays as it was, or falls as well, or nobody tells of it, the good was not given another name.
        let as_before = |i: usize| left[i % 12];
        for rest in [Some(make(&|_| 1e6)), Some(make(&|i| if i < 12 { as_before(i) } else { 0.0 })), None] {
            assert!(Field { rest, ..f.clone() }.judge(baseline, judged).unwrap().secret.is_none());
        }
        // Nor if the direct trade has not fallen.
        let more = Field { direct: make(&|i| sold[i] + if i < 12 { 0.0 } else { 1e8 }), ..f };
        assert!(more.judge(baseline, judged).unwrap().secret.is_none());
    }
    assert!(fell > 900, "{fell}");
}

#[test]
fn a_ratio_is_a_share_and_never_more_than_was_sent_on() {
    let (baseline, judged) = period();
    let mut d = Dice(2);
    for _ in 0..2000 {
        let f = field(&mut d);
        let j = f.judge(baseline, judged).unwrap();
        let drop = -j.direct.rise();
        for x in &j.findings {
            let r = x.absorption;
            assert!(0.0 <= r.low && r.low <= r.central && r.central <= r.high && r.high <= 1.0, "{r:?}");
            let onward = x.legs.second.as_ref().unwrap().rise().max(0.0);
            assert!(r.central <= onward / drop * (1.0 + 1e-12), "{r:?} {onward} {drop}");
            assert!(r.central <= x.legs.first.rise() / drop * (1.0 + 1e-12));
            if x.strength() == Strength::Strong {
                assert!(onward > 0.0);
            }
        }
        if drop <= 0.0 {
            assert!(j.findings.is_empty(), "nothing dropped");
        }
    }
}

#[test]
fn a_missing_month_is_left_out_and_never_a_zero() {
    let (baseline, judged) = period();
    let mut d = Dice(3);
    let mut errors = 0;
    for _ in 0..3000 {
        // Nothing happens: the same level before and after, never below two fifths of it.
        let full: Vec<f64> = (0..18).map(|_| d.lumpy(1e6, 1.0)).collect();
        let share = d.next();
        let holes: Vec<Maybe<f64>> = full
            .iter()
            .map(|v| if d.next() < share { Maybe::unknown("not published") } else { Maybe::Known(*v) })
            .collect();
        let s = series("NRU", Side::Exporter, "NIU", holes.clone());
        let known =
            |r: std::ops::Range<usize>| holes[r].iter().filter_map(|m| m.known()).copied().collect::<Vec<f64>>();
        let (before, after) = (known(0..12), known(12..18));
        match Change::of_usd(&s, baseline, judged) {
            Ok(c) => {
                assert!(before.len() >= 9 && after.len() >= 3);
                let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
                assert!(close(c.before, mean(&before)) && close(c.after, mean(&after)));
                assert!(c.before >= 4e5 && c.after >= 4e5, "a zero would pull it down: {c:?}");
            }
            Err(why) => {
                errors += 1;
                assert!(before.len() < 9 || after.len() < 3, "{why}");
                assert!(why.contains("not published"), "{why}");
            }
        }
    }
    assert!(errors > 1000, "{errors}");
}

#[test]
fn the_order_of_the_baseline_matters_only_for_the_season() {
    let (baseline, judged) = period();
    let mut d = Dice(4);
    for _ in 0..500 {
        let f = field(&mut d);
        let mut g = f.clone();
        for w in &mut g.ways {
            let mut usd: Vec<_> = w.first.months[..12].iter().map(|m| (m.usd.clone(), m.kg.clone())).collect();
            usd.reverse();
            usd.rotate_left(5);
            for (m, (v, kg)) in w.first.months.iter_mut().zip(usd) {
                (m.usd, m.kg) = (v, kg);
            }
        }
        let (a, b) = (f.judge(baseline, judged).unwrap(), g.judge(baseline, judged).unwrap());
        let flagged = |j: &dragonfly_trace::field::Judgement| {
            let mut all: Vec<_> = j
                .findings
                .iter()
                .map(|f| (f.country, f.checks.lasting, f.checks.weight, f.checks.size, f.checks.second_leg))
                .collect();
            all.sort_by_key(|x| x.0);
            all
        };
        assert_eq!(flagged(&a), flagged(&b));
    }
}

#[test]
fn more_that_is_sent_on_never_makes_an_alert_weaker() {
    let (baseline, judged) = period();
    let (mut d, mut stronger) = (Dice(5), 0);
    for _ in 0..1000 {
        let mut f = field(&mut d);
        for w in &mut f.ways {
            // Nothing more than before is sent on.
            for i in 12..18 {
                w.second[0].months[i].usd = w.second[0].months[i - 12].usd.clone();
            }
        }
        let mut g = f.clone();
        for w in &mut g.ways {
            for m in &mut w.second[0].months[12..] {
                m.usd = m.usd.clone().map(|v| v + 3e6);
            }
        }
        let (a, b) = (f.judge(baseline, judged).unwrap(), g.judge(baseline, judged).unwrap());
        assert_eq!(a.findings.len(), b.findings.len());
        for x in &a.findings {
            let y = b.findings.iter().find(|y| y.country == x.country).unwrap();
            assert!(y.strength() >= x.strength() && y.absorption.central >= x.absorption.central);
            stronger += usize::from(y.strength() > x.strength());
        }
    }
    assert!(stronger > 0);
}

#[test]
fn a_gap_has_two_sides() {
    let (baseline, judged) = period();
    let mut d = Dice(6);
    let none = Range::exact(0.0).unwrap();
    for _ in 0..1000 {
        let mut make = |side, level: f64| {
            let usd = (0..18).map(|_| Maybe::Known(d.lumpy(level, 0.9))).collect();
            if side == Side::Exporter { series("NRU", side, "NIU", usd) } else { series("NIU", side, "NRU", usd) }
        };
        let (sent, arrived) = (make(Side::Exporter, 1e6), make(Side::Importer, 5e5));
        let (Ok(a), Ok(b)) =
            (Mirror::of(&sent, &arrived, baseline, judged, none), Mirror::of(&arrived, &sent, baseline, judged, none))
        else {
            continue;
        };
        assert!(close(a.gap.central, -b.gap.central) && close(a.size, -b.size));
        assert_eq!((a.run, a.is_flagged()), (b.run, b.is_flagged()));
        // Freight makes the range wide, and a wider one never flags more.
        let wide = Mirror::of(&sent, &arrived, baseline, judged, Range::new(0.0, 0.06, 0.21).unwrap()).unwrap();
        assert!(wide.gap.low <= wide.gap.central && wide.gap.central <= wide.gap.high);
        assert!(wide.run <= a.run.max(b.run) || wide.gap.central.signum() != a.gap.central.signum());
        // A country never differs from itself.
        let same = Mirror::of(&sent, &sent, baseline, judged, none).unwrap();
        assert!(same.gap.central == 0.0 && !same.is_flagged());
    }
}
