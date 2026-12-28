//! The model against a second implementation, which shares nothing with it: `second.py` works with exact fractions or with 60
//! digits and without any of the shortcuts, and `second.json` is what it wrote.

use dragonfly_core::Country;
use dragonfly_model::dense::Matrix;
use dragonfly_model::measure::Market;
use dragonfly_model::protee::{Basis, Elasticity};
use dragonfly_model::spread::{Dearer, Spread, Taken, demand, prices, supply};
use dragonfly_model::table::{FinalUse, Names, Solved, Table};
use serde::Deserialize;

#[derive(Deserialize)]
struct Second {
    tables: Vec<Case>,
    markets: Vec<Duties>,
}

#[derive(Deserialize)]
struct Duties {
    exponent: f64,
    sellers: Vec<Seller>,
}

#[derive(Deserialize)]
struct Seller {
    share: f64,
    duties: Vec<f64>,
    left: f64,
    dearer: f64,
}

#[derive(Deserialize)]
struct Case {
    economies: usize,
    sectors: usize,
    inputs: Vec<Vec<f64>>,
    finals: Vec<Vec<f64>>,
    taken: Vec<Cut>,
    demand: Expected,
    supply: Expected,
    prices: Vec<f64>,
}

#[derive(Deserialize)]
struct Cut {
    row: usize,
    to: usize,
    inputs: f64,
    consumption: f64,
    investment: f64,
    stocks: f64,
}

#[derive(Deserialize)]
struct Expected {
    first: Vec<f64>,
    second: Vec<f64>,
    later: Vec<f64>,
    once: Vec<f64>,
}

fn matrix(rows: &[Vec<f64>]) -> Matrix {
    let mut m = Matrix::zeros(rows.len(), rows[0].len());
    for (i, row) in rows.iter().enumerate() {
        row.iter().enumerate().for_each(|(j, v)| m[(i, j)] = *v);
    }
    m
}

fn solved(c: &Case) -> Solved {
    let economies = ["AUS", "BRA", "CHN", "DEU", "EGY"];
    let sectors = ["C24", "C26", "C28"];
    let names = Names {
        name: "made up by chance".into(),
        year: 2024,
        unit: "MIO_EUR".into(),
        economies: economies[..c.economies].iter().map(|e| e.parse().unwrap()).collect(),
        sectors: sectors[..c.sectors].iter().map(|s| s.parse().unwrap()).collect(),
        final_uses: vec![
            ("consumption".into(), FinalUse::Consumption),
            ("investment".into(), FinalUse::Investment),
            ("stocks".into(), FinalUse::Stocks),
        ],
        primary: vec![("value added".into(), true)],
    };
    let (inputs, finals) = (matrix(&c.inputs), matrix(&c.finals));
    let output: Vec<f64> = inputs.row_sums().iter().zip(finals.row_sums()).map(|(a, b)| a + b).collect();
    let mut primary = Matrix::zeros(1, output.len());
    for (j, (x, paid)) in output.iter().zip(inputs.col_sums()).enumerate() {
        primary[(0, j)] = x - paid;
    }
    Table::new(names, inputs, finals, primary, vec![], 1e-12).unwrap().solve(3).unwrap()
}

fn same(case: usize, what: &str, got: &[f64], right: &[f64]) {
    let scale = right.iter().fold(1.0_f64, |a, b| a.max(b.abs()));
    assert_eq!(got.len(), right.len());
    for (i, (g, r)) in got.iter().zip(right).enumerate() {
        assert!((g - r).abs() <= 1e-12 * scale, "case {case}, {what}, row {i}: {g} and not {r}");
    }
}

fn second() -> Second {
    serde_json::from_str(include_str!("second.json")).unwrap()
}

#[test]
fn both_find_the_same_after_duties() {
    let cases = second().markets;
    assert!(cases.len() >= 10);
    for (n, c) in cases.iter().enumerate() {
        let elasticity = Elasticity { value: -5.0, exponents: [c.exponent; 3], basis: Basis::Own };
        let countries: Vec<Country> = Country::all().take(c.sellers.len()).collect();
        let mut market = Market::default();
        for (who, s) in countries.iter().zip(&c.sellers) {
            s.duties.iter().for_each(|d| market.duty(*who, [s.share; 3], *d));
        }
        for (who, s) in countries.iter().zip(&c.sellers) {
            // One duty after the other finds what the ones before it have left.
            let parts: Vec<_> = s.duties.iter().map(|d| market.effect(*who, *d, &elasticity)).collect();
            for k in 0..3 {
                let left: f64 = parts.iter().map(|e| 1.0 - e.lost[k]).product();
                let dearer: f64 = parts.iter().map(|e| e.dearer[k]).sum();
                assert!((left / s.left - 1.0).abs() < 1e-11, "case {n}, {who}: {left} is left and not {}", s.left);
                assert!((dearer - s.dearer).abs() < 1e-11, "case {n}, {who}: dearer by {dearer} and not {}", s.dearer);
            }
        }
    }
}

#[test]
fn both_find_the_same_in_a_table() {
    let cases = second().tables;
    assert!(cases.len() >= 10);
    for (n, c) in cases.iter().enumerate() {
        let s = solved(c);
        let taken: Vec<Taken> = c
            .taken
            .iter()
            .map(|t| Taken {
                row: t.row,
                to: t.to,
                inputs: t.inputs,
                consumption: t.consumption,
                investment: t.investment,
                stocks: t.stocks,
            })
            .collect();
        let check = |mode: &str, got: Spread, right: &Expected| {
            same(n, &format!("{mode}, first"), &got.first, &right.first);
            same(n, &format!("{mode}, second"), &got.second, &right.second);
            same(n, &format!("{mode}, later"), &got.later, &right.later);
            same(n, &format!("{mode}, without counting twice"), &got.once, &right.once);
        };
        check("demand", demand(&s, &taken).unwrap(), &c.demand);
        check("supply", supply(&s, &taken).unwrap(), &c.supply);
        let dearer: Vec<Dearer> = c.taken.iter().map(|t| Dearer { row: t.row, to: t.to, by: 0.1 }).collect();
        same(n, "prices", &prices(&s, &dearer), &c.prices);
    }
}
