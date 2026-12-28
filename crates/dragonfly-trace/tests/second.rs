//! The detector against a second computation: `second.py` shares nothing with the program but the description of the method.

use dragonfly_core::{
    Basis, BeforeAfter, Check, HsRevision, Maybe, Month, Period, Provenance, Range, Side, Strength, TradeMonth,
    TradeSeries, Valuation,
};
use dragonfly_trace::alerts::{self, Context, differences};
use dragonfly_trace::mirror::Mirror;
use serde_json::Value;

const CASES: &str = include_str!("second.json");

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn number(v: &Value) -> Maybe<f64> {
    v.as_f64().map_or_else(|| Maybe::unknown("made up"), Maybe::Known)
}

/// `kg` is taken if it is there.
fn series(side: Side, usd: &Value, kg: Option<&Value>, estimated: bool, judged: &[Month]) -> TradeSeries {
    let start: Month = "2023-01".parse().unwrap();
    let end = *judged.last().unwrap();
    let value = |v: &Value, m: Month| match judged.iter().position(|j| *j == m) {
        Some(i) => number(&v[1][i]),
        None if m.year() == 2023 => number(&v[0][m.month() as usize - 1]),
        None => Maybe::unknown("between the baseline and the judged months"),
    };
    TradeSeries {
        reporter: "TKL".parse().unwrap(),
        side,
        partner: "NIU".parse().unwrap(),
        hs_code: "854231".parse().unwrap(),
        valuation: if side == Side::Importer { Valuation::Cif } else { Valuation::Fob },
        publisher: "nobody".into(),
        months: Period::new(start, end)
            .unwrap()
            .months()
            .map(|m| TradeMonth {
                month: m,
                usd: value(usd, m),
                kg: kg.map_or_else(|| Maybe::unknown("not made up"), |kg| value(kg, m)),
                kg_estimated: estimated,
            })
            .collect(),
    }
}

fn context() -> Context {
    Context {
        shock_id: None,
        revision: HsRevision::Hs2022,
        origin: "TKL".parse().unwrap(),
        destination: "USA".parse().unwrap(),
        intermediary: Some("NIU".parse().unwrap()),
        tested: 1,
        by_chance: Maybe::unknown("not measured"),
        first_seen: Maybe::unknown("not looked at"),
        notes: vec![],
        sources: Vec::<Provenance>::new(),
    }
}

fn strength(v: &Value) -> Strength {
    serde_json::from_value(v.clone()).unwrap()
}

/// Whether a month of the made-up list is not known.
fn has_hole(v: &Value) -> bool {
    v.as_array().unwrap().iter().any(|part| part.as_array().unwrap().iter().any(Value::is_null))
}

/// How many notes of an alert name months that were left out.
fn holes_named(notes: &[String]) -> usize {
    notes.iter().filter(|n| n.contains("not known. This was computed without")).count()
}

fn same_checks(checks: &[Check], expected: &Value, what: &str) {
    assert_eq!(checks.len(), expected.as_object().unwrap().len(), "{what}");
    for c in checks {
        assert_eq!(c.passed.known().copied(), expected[&c.name].as_bool(), "{what}: {c:?}");
    }
}

#[test]
fn surges() {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let (mut flagged, mut usual, mut with_holes) = (0, 0, 0);
    for (n, case) in cases["surges"].as_array().unwrap().iter().enumerate() {
        let judged: Vec<Month> = serde_json::from_value(case["months"].clone()).unwrap();
        let of = |name: &str, kg| series(Side::Exporter, &case[name], kg, case["estimated"] == true, &judged);
        let second = of("second", None);
        let basis = Basis {
            baseline: "2023".parse().unwrap(),
            judged: Period::new(judged[0], judged[judged.len() - 1]).unwrap(),
            threshold: 3.0,
            freight: Maybe::Known(Range::new(0.0, 0.06, 0.21).unwrap()),
            others: Maybe::Known(BeforeAfter {
                before: case["others"][0].as_f64().unwrap(),
                after: case["others"][1].as_f64().unwrap(),
            }),
            series: vec![of("direct", None), of("first", Some(&case["kg"])), second.clone(), second, of("first", None)],
        };
        let expected = &case["expected"];
        let alert = alerts::surge(context(), basis);
        if expected.is_null() {
            usual += 1;
            assert!(alert.is_err(), "case {n}: {alert:?}");
            continue;
        }
        flagged += 1;
        let a = alert.unwrap_or_else(|e| panic!("case {n}: {e}"));
        assert_eq!(a.strength, strength(&expected["strength"]), "case {n}: {:?}", a.checks);
        same_checks(&a.checks, &expected["checks"], &format!("case {n}"));
        match (a.z_score_vs_baseline.known(), expected["z"].as_f64()) {
            (Some(a), Some(b)) => assert!(close(*a, b), "case {n}: {a} {b}"),
            (a, b) => assert!(a.is_none() && b.is_none(), "case {n}: {a:?} {b:?}"),
        }
        let r = a.absorption_range.known().unwrap();
        for (i, v) in [r.low, r.central, r.high].into_iter().enumerate() {
            assert!(close(v, expected["ratio"][i].as_f64().unwrap()), "case {n}: {r:?} {}", expected["ratio"]);
        }
        // What was computed with, and has a hole, is named. The second leg is not used if too little of it is known.
        let used = [true, true, !expected["checks"]["second_leg"].is_null()];
        let holes =
            ["direct", "first", "second"].iter().zip(used).filter(|(name, used)| *used && has_hole(&case[**name]));
        let holes = holes.count();
        assert_eq!(holes_named(&a.notes), holes, "case {n}: {:?}", a.notes);
        with_holes += usize::from(holes > 0);
        let read = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
        assert_eq!(differences(&read), Vec::<String>::new(), "case {n}: computed again from its own JSON");
    }
    assert!(flagged >= 80 && usual >= 50 && with_holes >= 10, "{flagged} {usual} {with_holes}");
}

#[test]
fn gaps() {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let mut seen = 0;
    for (n, case) in cases["gaps"].as_array().unwrap().iter().enumerate() {
        let k = case["sent"][1].as_array().unwrap().len();
        let judged: Vec<Month> = (0..k as i32).map(|i| "2024-01".parse::<Month>().unwrap().plus(i).unwrap()).collect();
        let with_kg = |name: &str| serde_json::json!([vec![Value::Null; 12], case[name]]);
        let sent = series(Side::Exporter, &case["sent"], Some(&with_kg("sent_kg")), false, &judged);
        let arrived = series(Side::Importer, &case["arrived"], Some(&with_kg("arrived_kg")), false, &judged);
        let margins: Vec<f64> = case["freight"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let m = m.as_str().unwrap();
                let (a, b) = m.split_once('/').unwrap_or((m, "1"));
                a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap()
            })
            .collect();
        let freight = Range::new(margins[0], margins[1], margins[2]).unwrap();
        let (baseline, judged) = ("2023".parse().unwrap(), Period::new(judged[0], judged[k - 1]).unwrap());
        let expected = &case["expected"];
        let m = Mirror::of(&sent, &arrived, baseline, judged, freight);
        if expected.is_null() {
            assert!(m.is_err(), "case {n}: {m:?}");
            continue;
        }
        seen += 1;
        let m = m.unwrap_or_else(|e| panic!("case {n}: {e}"));
        for (i, v) in [m.gap.low, m.gap.central, m.gap.high].into_iter().enumerate() {
            assert!(close(v, expected["gap"][i].as_f64().unwrap()), "case {n}: {:?} {}", m.gap, expected["gap"]);
        }
        assert_eq!(m.run as u64, expected["run"], "case {n}");
        assert!(close(m.size, expected["size"].as_f64().unwrap()), "case {n}");
        assert_eq!(m.weight.is_some(), expected["weight"].is_number(), "case {n}");
        match (m.z.known(), expected["z"].as_f64()) {
            (Some(a), Some(b)) => assert!(close(*a, b), "case {n}: {a} {b}"),
            (a, b) => assert!(a.is_none() && b.is_none(), "case {n}: {a:?} {b:?}"),
        }
        same_checks(&alerts::gap_checks(&m, &sent, &arrived), &expected["checks"], &format!("case {n}"));
        assert_eq!(m.checks().strength(), strength(&expected["strength"]), "case {n}");
        assert_eq!(m.is_flagged(), expected["flagged"], "case {n}: {m:?}");
        let basis = Basis {
            baseline,
            judged,
            threshold: 3.0,
            freight: Maybe::Known(freight),
            others: Maybe::unknown("not compared"),
            series: vec![sent, arrived],
        };
        if let Ok(a) = alerts::gap(context(), basis) {
            assert_eq!(differences(&a), Vec::<String>::new(), "case {n}");
            let holes = ["sent", "arrived"].iter().filter(|name| has_hole(&case[**name])).count();
            assert_eq!(holes_named(&a.notes), holes, "case {n}: {:?}", a.notes);
        }
    }
    assert!(seen > 100, "{seen}");
}
