//! How a loss of deliveries spreads through a table: forwards to whoever used them, or backwards to whoever helped to make
//! them. Each time computed in two ways.
//!
//! The first way is the formula `dx = L df` with the inverse of the table as it is. It counts some losses twice when the lost
//! deliveries are inputs of other industries: they are taken out of what the seller sells, and then, when the buyers make
//! less because of the shock, a part of the same deliveries is taken out again. The second way takes the deliveries out of
//! the table and solves it again, which is called a partial hypothetical extraction. Nothing counts twice in it.
//!
//! Both have the same form. If `g` are the lost deliveries, `A` the coefficients and `A'` those that are left:
//!
//! ```text
//! before      (1 - A ) x  = f
//! after       (1 - A') x' = f - (lost final deliveries)
//! so          (1 - A') (x' - x) = -g,   and   x' - x = -L' g
//! ```
//!
//! `L'` is the inverse of the smaller table. It needs no new inversion: only some rows of `A` are different, so `L' g` follows
//! from `L` and a small system with one equation for each of these rows (Sherman, Morrison and Woodbury).

use dragonfly_core::Failure;

use crate::dense::{Matrix, Triangles, dot, larger};
use crate::table::{FinalUse, Solved};

/// Which part of what an industry delivers to an economy is lost. Shares from 0 to 1; below 0 if the trade grows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Taken {
    /// The row of the industry that sells.
    pub row: usize,
    /// The economy that buys.
    pub to: usize,
    /// Of what its industries use up.
    pub inputs: f64,
    pub consumption: f64,
    pub investment: f64,
    /// Of what goes into its warehouses.
    pub stocks: f64,
}

/// The change of the output of every industry, in the unit of the table. Losses are negative.
#[derive(Clone, Debug, PartialEq)]
pub struct Spread {
    /// The steps of the first way. Added up in this order they are its result.
    pub first: Vec<f64>,
    pub second: Vec<f64>,
    pub later: Vec<f64>,
    /// The result of the second way.
    pub once: Vec<f64>,
}

impl Spread {
    /// The result of the first way.
    pub fn total(&self, row: usize) -> f64 {
        self.first[row] + self.second[row] + self.later[row]
    }
}

/// What is taken out of a table: for each row that loses something, by whom it was bought.
struct Cut {
    /// Each row once, in the order of the table.
    rows: Vec<usize>,
    /// For each of them the lost inputs of every industry, and the lost final deliveries together.
    inputs: Vec<Vec<f64>>,
    finals: Vec<f64>,
}

impl Cut {
    fn of(s: &Solved, taken: &[Taken]) -> Result<Cut, Failure> {
        let t = &s.table;
        let (sectors, uses) = (t.names.sectors.len(), t.names.final_uses.len());
        let mut rows: Vec<usize> = taken.iter().map(|k| k.row).collect();
        rows.sort_unstable();
        rows.dedup();
        let mut inputs = vec![vec![0.0; t.names.len()]; rows.len()];
        let mut finals = vec![0.0; rows.len()];
        let mut seen = Vec::with_capacity(taken.len());
        for k in taken {
            if k.row >= t.names.len() || k.to >= t.names.economies.len() {
                return Err(Failure(
                    "the shock takes something out of a row or column that the table does not have".into(),
                ));
            }
            if t.names.of_row(k.row).0 == k.to {
                let who = &t.names.economies[k.to];
                return Err(Failure(format!("the shock would cut trade of {who} with itself, which is no trade")));
            }
            let shares = [k.inputs, k.consumption, k.investment, k.stocks];
            // Below -1 trade more than doubles, which may be; above 1 more is lost than there was.
            if shares.iter().any(|s| s.is_nan() || *s > 1.0 || s.is_infinite()) {
                return Err(Failure(format!(
                    "{} cannot lose more than all it sells: {shares:?}",
                    t.names.label(k.row)
                )));
            }
            if seen.contains(&(k.row, k.to)) {
                return Err(Failure(format!("{} is cut twice on the same way", t.names.label(k.row))));
            }
            seen.push((k.row, k.to));
            let at = rows.binary_search(&k.row).expect("it is one of them");
            for j in k.to * sectors..(k.to + 1) * sectors {
                inputs[at][j] = lost(t.inputs[(k.row, j)], k.inputs);
            }
            for (u, (_, kind)) in t.names.final_uses.iter().enumerate() {
                let share = match kind {
                    FinalUse::Consumption => k.consumption,
                    FinalUse::Investment => k.investment,
                    FinalUse::Stocks => k.stocks,
                };
                finals[at] += lost(t.finals[(k.row, k.to * uses + u)], share);
            }
        }
        Ok(Cut { rows, inputs, finals })
    }

    /// `1 + dA L`, as far as it is not the identity: for each pair of the rows.
    fn small_system(&self, s: &Solved, per_unit: &[Vec<f64>]) -> Matrix {
        let mut k = Matrix::identity(self.rows.len());
        for (b, row) in self.rows.iter().enumerate() {
            let column = s.inverse.col(*row);
            for (a, inputs) in per_unit.iter().enumerate() {
                k[(a, b)] += dot(inputs, column);
            }
        }
        k
    }

    /// The lost inputs for one unit of output of the industry that used them.
    fn per_unit(&self, s: &Solved) -> Vec<Vec<f64>> {
        let of = |row: &Vec<f64>| {
            row.iter().zip(&s.table.output).map(|(v, x)| if *x > 0.0 { v / x } else { 0.0 }).collect::<Vec<f64>>()
        };
        self.inputs.iter().map(of).collect()
    }
}

/// A negative number is no delivery: goods come back out of a warehouse. The shock leaves it alone.
fn lost(delivery: f64, share: f64) -> f64 {
    if delivery > 0.0 { delivery * share } else { 0.0 }
}

fn no_solution(_: crate::dense::Singular) -> Failure {
    Failure("the table without these deliveries has no solution".into())
}

/// The equation of the second way has to hold to within this, for one unit of the largest loss.
const EXACT: f64 = 1e-9;

fn holds(left: impl Iterator<Item = f64>, scale: f64) -> Result<(), Failure> {
    let off = left.map(f64::abs).fold(0.0, larger);
    if off <= EXACT * scale {
        Ok(())
    } else {
        Err(Failure(format!("the table without these deliveries was not solved well: it is off by {off:e}")))
    }
}

fn split(first: Vec<f64>, second: Vec<f64>, all: Vec<f64>, once: Vec<f64>) -> Spread {
    let later = all.iter().zip(&first).zip(&second).map(|((all, a), b)| all - a - b).collect();
    Spread { first, second, later, once }
}

/// Backwards along the chain: who sells less, because the deliveries are lost, and because those who lose them buy less.
pub fn demand(s: &Solved, taken: &[Taken]) -> Result<Spread, Failure> {
    let cut = Cut::of(s, taken)?;
    let n = s.table.names.len();
    let mut lost = vec![0.0; n];
    for (row, (inputs, finals)) in cut.rows.iter().zip(cut.inputs.iter().zip(&cut.finals)) {
        lost[*row] = inputs.iter().sum::<f64>() + finals;
    }
    let minus = |v: Vec<f64>| v.into_iter().map(|v| 0.0 - v).collect::<Vec<f64>>();
    let per_unit = cut.per_unit(s);
    let right: Vec<f64> = cut.rows.iter().map(|r| lost[*r]).collect();
    let left = Triangles::of(cut.small_system(s, &per_unit), 1).map_err(no_solution)?.solve(&right);
    let mut fewer = vec![0.0; n];
    cut.rows.iter().zip(&left).for_each(|(r, v)| fewer[*r] = *v);
    let once = s.inverse.times(&fewer);

    // (1 - A') y = g, where y is the loss.
    let needed = s.table.needed_for(&once);
    let mut rest: Vec<f64> = (0..n).map(|i| once[i] - needed[i] - lost[i]).collect();
    cut.rows.iter().zip(&per_unit).for_each(|(r, inputs)| rest[*r] += dot(inputs, &once));
    holds(rest.into_iter(), lost.iter().map(|v| v.abs()).fold(0.0, larger))?;

    let (second, all) = (s.table.needed_for(&lost), s.inverse.times(&lost));
    Ok(split(minus(lost), minus(second), minus(all), minus(once)))
}

/// Forwards along the chain (Ghosh): who makes less, because an input is missing, and who then misses the products of those.
///
/// It takes every input to be as good as another one of the same price, and every buyer to take what is left. Nobody works
/// like that, so this is no forecast: it says who hangs on the lost deliveries, and how much.
pub fn supply(s: &Solved, taken: &[Taken]) -> Result<Spread, Failure> {
    let cut = Cut::of(s, taken)?;
    let n = s.table.names.len();
    let per_unit = cut.per_unit(s);
    // For one unit of output of each industry: what it misses, and what is missing in its products after all.
    let mut missing = vec![0.0; n];
    for inputs in &per_unit {
        missing.iter_mut().zip(inputs).for_each(|(m, v)| *m += v);
    }
    let all = s.inverse.times_left(&missing);
    let system = cut.small_system(s, &per_unit);
    let turned = {
        let mut t = Matrix::zeros(system.cols(), system.rows());
        for i in 0..system.rows() {
            for j in 0..system.cols() {
                t[(j, i)] = system[(i, j)];
            }
        }
        t
    };
    let right: Vec<f64> = cut.rows.iter().map(|r| all[*r]).collect();
    let left = Triangles::of(turned, 1).map_err(no_solution)?.solve(&right);
    let mut fewer = missing.clone();
    for (inputs, by) in per_unit.iter().zip(&left) {
        fewer.iter_mut().zip(inputs).for_each(|(m, v)| *m -= v * by);
    }
    let once = s.inverse.times_left(&fewer);

    // y' (1 - A') = m'
    let passed = s.table.passed_on(&once);
    let mut rest: Vec<f64> = (0..n).map(|j| once[j] - passed[j] - missing[j]).collect();
    for (row, inputs) in cut.rows.iter().zip(&per_unit) {
        rest.iter_mut().zip(inputs).for_each(|(r, v)| *r += once[*row] * v);
    }
    holds(rest.into_iter(), missing.iter().map(|v| v.abs()).fold(0.0, larger))?;

    let second = s.table.passed_on(&missing);
    let money = |v: Vec<f64>| v.iter().zip(&s.table.output).map(|(v, x)| 0.0 - v * x).collect::<Vec<f64>>();
    Ok(split(money(missing), money(second), money(all), money(once)))
}

/// Something that the industries of an economy buy from another industry and that becomes dearer for them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dearer {
    pub row: usize,
    pub to: usize,
    /// 0.1 is by a tenth.
    pub by: f64,
}

/// How much dearer the products of every industry become if everybody passes a higher cost on in full and goes on buying as
/// much of everything: the price model that belongs to the same table. 0.1 is by a tenth.
pub fn prices(s: &Solved, dearer: &[Dearer]) -> Vec<f64> {
    let sectors = s.table.names.sectors.len();
    let mut cost = vec![0.0; s.table.names.len()];
    for d in dearer {
        for j in d.to * sectors..(d.to + 1) * sectors {
            if s.table.output[j] > 0.0 {
                cost[j] += d.by * s.table.inputs[(d.row, j)] / s.table.output[j];
            }
        }
    }
    s.inverse.times_left(&cost)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::table::tests::{names, table};
    use crate::testing::document;
    use crate::{figaro, table::Table};
    use dragonfly_core::world;
    use serde_json::Value;

    fn made_up() -> Solved {
        figaro::read(&[document(world::FIGARO.as_bytes())], 2024).unwrap().solve(2).unwrap()
    }

    fn fraction(v: &Value) -> f64 {
        let text = v.as_str().unwrap();
        let (a, b) = text.split_once('/').unwrap_or((text, "1"));
        a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap()
    }

    fn row(s: &Solved, label: &str) -> usize {
        (0..s.table.names.len()).find(|i| s.table.names.label(*i) == label).unwrap()
    }

    fn only_inputs(row: usize, to: usize, inputs: f64) -> Taken {
        Taken { row, to, inputs, consumption: 0.0, investment: 0.0, stocks: 0.0 }
    }

    #[test]
    fn the_story_of_the_made_up_world() {
        let s = made_up();
        let expected: Value = serde_json::from_str(world::EXPECTED).unwrap();
        let lost = -fraction(&expected["lost_demand"]);
        let (chips, usa) = (row(&s, "TKL_C26"), s.table.names.economy(&"USA".parse().unwrap()).unwrap());
        let spread = demand(&s, &[only_inputs(chips, usa, lost / 360.0)]).unwrap();
        for i in 0..s.table.names.len() {
            let label = s.table.names.label(i);
            for (what, got) in [("first", &spread.first), ("second", &spread.second), ("rest", &spread.later)] {
                let right = fraction(&expected["orders"][what][&label]);
                assert!((got[i] - right).abs() < 1e-11, "{label}, {what}: {} and not {right}", got[i]);
            }
            let right = fraction(&expected["extraction"][&label]);
            assert!((spread.once[i] - right).abs() < 1e-11, "{label}, extraction: {} and not {right}", spread.once[i]);
        }
    }

    #[test]
    fn the_loss_without_counting_twice_lies_between_the_first_step_and_the_formula() {
        let s = made_up();
        let to = 4;
        let cut = Taken { row: 7, to, inputs: 1.0, consumption: 0.5, investment: 1.0, stocks: 1.0 };
        for spread in [demand(&s, &[cut]).unwrap(), supply(&s, &[cut]).unwrap()] {
            for i in 0..10 {
                let (all, once, first) = (spread.total(i), spread.once[i], spread.first[i]);
                assert!(all <= once + 1e-12 && once <= first + 1e-12, "{i}: {all} {once} {first}");
            }
        }
    }

    #[test]
    fn nothing_lost_nothing_changes() {
        let s = made_up();
        for spread in [demand(&s, &[]).unwrap(), supply(&s, &[only_inputs(7, 4, 0.0)]).unwrap()] {
            assert!((0..10).all(|i| spread.total(i) == 0.0 && spread.once[i] == 0.0));
            assert!(spread.first.iter().all(|v| v.is_sign_positive()), "no -0 in a report");
        }
    }

    #[test]
    fn shocks_that_cannot_be() {
        let s = made_up();
        let why = |cut: &[Taken]| demand(&s, cut).unwrap_err().0;
        assert!(why(&[only_inputs(7, 4, 1.01)]).contains("TKL_C26 cannot lose more than all it sells"));
        assert!(why(&[only_inputs(7, 4, f64::NAN)]).contains("cannot lose"));
        assert!(why(&[only_inputs(7, 4, f64::NEG_INFINITY)]).contains("cannot lose"));
        assert!(why(&[only_inputs(7, 3, 0.5)]).contains("cut trade of TKL with itself"));
        assert!(why(&[only_inputs(7, 4, 0.5), only_inputs(7, 4, 0.5)]).contains("cut twice"));
        assert!(why(&[only_inputs(70, 4, 0.5)]).contains("does not have"));
        assert!(why(&[only_inputs(7, 40, 0.5)]).contains("does not have"));
    }

    #[test]
    fn an_industry_without_output_loses_nothing() {
        let s = made_up();
        let idle = row(&s, "NIU_C24");
        let cut = Taken { row: idle, to: 4, inputs: 1.0, consumption: 1.0, investment: 1.0, stocks: 1.0 };
        let spread = demand(&s, &[cut]).unwrap();
        assert!((0..10).all(|i| spread.total(i) == 0.0));
    }

    /// Everything that is made in A goes to B, and everything that B uses comes from A: the formula counts the most.
    #[test]
    fn two_countries_that_live_from_each_other() {
        let z = Matrix::from_rows(&[[0.0, 60.0], [60.0, 0.0]]);
        let t: Table = table(names(&["TKL", "NIU"], &["C26"]), z, &[100.0, 100.0]).unwrap();
        let s = t.solve(1).unwrap();
        let spread = demand(&s, &[only_inputs(0, 1, 1.0)]).unwrap();
        // Without these deliveries A sells its 40 at home, for which it needs 24 from B.
        assert!((spread.once[0] + 60.0).abs() < 1e-12 && (spread.once[1] + 36.0).abs() < 1e-12, "{spread:?}");
        // L = 1 / 0.64 of [1, 0.6; 0.6, 1]: the formula takes away 93.75 of 100, and 56.25.
        assert!((spread.total(0) + 93.75).abs() < 1e-12 && (spread.total(1) + 56.25).abs() < 1e-12, "{spread:?}");
    }

    #[test]
    fn prices_rise_by_what_the_inputs_cost() {
        // The USA pay a tenth more for the chips of Tokelau: 0.45 of each unit, and again for what it buys from itself.
        let s = made_up();
        let up = prices(&s, &[Dearer { row: 7, to: 4, by: 0.1 }]);
        let expected = s.inverse.col(9)[9] * 0.045;
        assert!((up[9] - expected).abs() < 1e-15, "{up:?}");
        // Whoever buys nothing from them pays nothing more.
        let usa = row(&s, "USA_C24");
        assert_eq!(up[usa], s.inverse[(9, usa)] * 0.045);
    }
}
