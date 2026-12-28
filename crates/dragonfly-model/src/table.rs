//! An input-output table: what every industry of every economy delivers to every other, and to those who use it up. And the
//! one large computation on it, which is done once and kept in a file.

use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use dragonfly_core::{ContentHash, Economy, Failure, Provenance, Sector, TableRef};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::dense::{Matrix, Singular, Triangles, larger, residual};

/// Who uses up a final delivery.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinalUse {
    /// Households, governments and those who serve them.
    Consumption,
    /// Machines, buildings and whatever else is bought to be used for years.
    Investment,
    /// Into the warehouse, or out of it: this may be negative.
    Stocks,
}

/// The names of the rows and columns. Rows are the industries of the first economy, then those of the second and so on; the
/// final uses are ordered in the same way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Names {
    /// Such as `Eurostat FIGARO, industry by industry`.
    pub name: String,
    pub year: i16,
    /// Such as `MIO_EUR`.
    pub unit: String,
    pub economies: Vec<Economy>,
    pub sectors: Vec<Sector>,
    pub final_uses: Vec<(String, FinalUse)>,
    /// What an industry pays beside its inputs, and whether that counts as value added.
    pub primary: Vec<(String, bool)>,
}

impl Names {
    /// The number of industries, all economies together.
    pub fn len(&self) -> usize {
        self.economies.len() * self.sectors.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn economy(&self, e: &Economy) -> Option<usize> {
        self.economies.iter().position(|x| x == e)
    }

    /// The row of an industry.
    pub fn row(&self, economy: usize, sector: usize) -> usize {
        economy * self.sectors.len() + sector
    }

    /// The economy and the sector of a row.
    pub fn of_row(&self, row: usize) -> (usize, usize) {
        (row / self.sectors.len(), row % self.sectors.len())
    }

    /// Such as `DEU_C26`.
    pub fn label(&self, row: usize) -> String {
        let (e, s) = self.of_row(row);
        format!("{}_{}", self.economies[e], self.sectors[s])
    }

    /// More than any table that is published has: the OECD's of 2026 has 4,800 rows. What claims more is refused before any
    /// memory is taken for it.
    pub const MAX_ROWS: usize = 6_000;
    const MAX_USES: usize = 40;

    fn check(&self) -> Result<(), Failure> {
        let (e, s) = (self.economies.len(), self.sectors.len());
        if e == 0 || s == 0 || e.saturating_mul(s) > Names::MAX_ROWS {
            return Err(Failure(format!(
                "a table of {e} economies with {s} industries each: at most {} rows are read",
                Names::MAX_ROWS
            )));
        }
        if self.final_uses.is_empty() || self.final_uses.len() > Names::MAX_USES {
            return Err(Failure(format!("a table with {} final uses", self.final_uses.len())));
        }
        if self.primary.is_empty() || self.primary.len() > Names::MAX_USES {
            return Err(Failure(format!("a table with {} rows of primary inputs", self.primary.len())));
        }
        let twice = |mut names: Vec<String>| {
            names.sort_unstable();
            names.windows(2).find(|w| w[0] == w[1]).map(|w| w[0].clone())
        };
        for names in [
            self.economies.iter().map(|e| e.to_string()).collect(),
            self.sectors.iter().map(|s| s.to_string()).collect(),
            self.final_uses.iter().map(|u| u.0.clone()).collect(),
            self.primary.iter().map(|u| u.0.clone()).collect(),
        ] {
            if let Some(name) = twice(names) {
                return Err(Failure(format!("the table has {name} twice")));
            }
        }
        Ok(())
    }
}

/// A table that adds up. All its numbers are finite, and every industry sells for as much as it pays.
#[derive(Clone, Debug, PartialEq)]
pub struct Table {
    pub names: Names,
    /// From each industry (row) to each industry (column).
    pub inputs: Matrix,
    /// From each industry to each final use of each economy.
    pub finals: Matrix,
    /// What each industry (column) pays beside its inputs.
    pub primary: Matrix,
    /// The gross output of each industry: the sum of its row.
    pub output: Vec<f64>,
    pub sources: Vec<Provenance>,
    /// The largest difference between what an industry sells and what it pays, for one unit of its output.
    pub balance: f64,
}

impl Table {
    /// `tolerance` is the largest `balance` that is accepted: how well the publisher says that the table adds up.
    pub fn new(
        names: Names,
        inputs: Matrix,
        finals: Matrix,
        primary: Matrix,
        sources: Vec<Provenance>,
        tolerance: f64,
    ) -> Result<Table, Failure> {
        names.check()?;
        let n = names.len();
        let right = (inputs.rows(), inputs.cols()) == (n, n)
            && (finals.rows(), finals.cols()) == (n, names.economies.len() * names.final_uses.len())
            && (primary.rows(), primary.cols()) == (names.primary.len(), n);
        if !right {
            return Err(Failure(format!(
                "a table of {n} rows needs {n} x {n} deliveries, not {} x {}, and as many rows and columns of the rest",
                inputs.rows(),
                inputs.cols()
            )));
        }
        for (part, m) in [("deliveries to industries", &inputs), ("final uses", &finals), ("primary inputs", &primary)]
        {
            if let Some(at) = m.data().iter().position(|v| !v.is_finite()) {
                return Err(Failure(format!("the {part} have a value that is no number, the {}th", at + 1)));
            }
        }
        let output: Vec<f64> = inputs.row_sums().iter().zip(finals.row_sums()).map(|(a, b)| a + b).collect();
        let paid: Vec<f64> = inputs.col_sums().iter().zip(primary.col_sums()).map(|(a, b)| a + b).collect();
        let least = small(&output);
        let mut balance: f64 = 0.0;
        for (i, (sold, paid)) in output.iter().zip(&paid).enumerate() {
            if *sold < -least {
                return Err(Failure(format!("{} has a negative output: {sold}", names.label(i))));
            }
            // An industry that makes nothing cannot use anything: its coefficients would be divided by 0.
            if *sold <= 0.0 && (inputs.col(i).iter().chain(primary.col(i)).any(|v| *v != 0.0)) {
                return Err(Failure(format!("{} has inputs and no output", names.label(i))));
            }
            let off = (sold - paid).abs() / sold.max(least);
            if off > tolerance {
                return Err(Failure(format!(
                    "the table does not add up: {} sells for {sold} and pays {paid}",
                    names.label(i)
                )));
            }
            balance = larger(balance, off);
        }
        let output = output.iter().map(|x| x.max(0.0)).collect();
        Ok(Table { names, inputs, finals, primary, output, sources, balance })
    }

    /// `1 - A`, where `A = Z / x` is what one unit of output needs from each industry. An industry without output needs
    /// nothing.
    fn system(&self) -> Matrix {
        let mut m = self.inputs.clone();
        for (j, x) in self.output.iter().enumerate() {
            m.col_mut(j).iter_mut().for_each(|v| *v = if *x > 0.0 { -*v / x } else { 0.0 });
            m[(j, j)] += 1.0;
        }
        m
    }

    fn per_unit(&self, v: &[f64]) -> Vec<f64> {
        v.iter().zip(&self.output).map(|(v, x)| if *x > 0.0 { v / x } else { 0.0 }).collect()
    }

    /// `A v`: what has to be bought from each industry to make `v` more.
    pub fn needed_for(&self, v: &[f64]) -> Vec<f64> {
        self.inputs.times(&self.per_unit(v))
    }

    /// `v' A`: what each industry pays more for its inputs, for one unit of output, if they become dearer by `v`.
    pub fn passed_on(&self, v: &[f64]) -> Vec<f64> {
        self.per_unit(&self.inputs.times_left(v))
    }

    /// The part of its output that an industry pays as value added.
    pub fn value_added(&self, row: usize) -> f64 {
        let x = self.output[row];
        let paid: f64 = self.names.primary.iter().zip(self.primary.col(row)).filter(|(p, _)| p.1).map(|(_, v)| v).sum();
        if x > 0.0 { paid / x } else { 0.0 }
    }

    /// Of everything that was read, so that two computers that have read the same release have the same hash. When and from
    /// where it came is not in it.
    pub fn hash(&self) -> ContentHash {
        let mut h = Sha256::new();
        h.update(serde_json::to_vec(&self.names).expect("names have a JSON"));
        for m in [&self.inputs, &self.finals, &self.primary] {
            for some in m.data().chunks(4096) {
                some.iter().for_each(|v| h.update(v.to_le_bytes()));
            }
        }
        to_hash(h)
    }
}

/// Outputs smaller than this do not count when differences are compared with them.
fn small(output: &[f64]) -> f64 {
    output.iter().map(|x| x.abs()).sum::<f64>() * 1e-9
}

fn to_hash(h: Sha256) -> ContentHash {
    let bytes = h.finalize();
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    hex.parse().expect("a hash of 32 bytes")
}

/// What came out when a solved table was checked. A table that fails a check is refused, so every one of these is within its
/// limit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    /// The largest difference between what an industry sells and what it pays, for one unit of its output.
    pub balance: f64,
    /// The largest number in `1 - (1 - A) L`, all of which should be 0.
    pub residual: f64,
    /// `L f` against the output that the table gives, for one unit of it.
    pub output: f64,
    /// Primary inputs and `L` have to give a price of 1 for every product: the largest difference.
    pub price: f64,
    /// The smallest number in `L`. No industry can need less than nothing.
    pub smallest: f64,
    /// By how much a small error in the table can grow in the result, at worst.
    pub condition: f64,
    /// `1 + A + A A + ...` against `L`: after how many rounds nothing more came, and the largest difference in a row sum.
    pub rounds: u32,
    pub series: f64,
    /// By how much each round of deliveries is smaller than the one before.
    pub decay: f64,
    /// Industries that make nothing.
    pub without_output: Vec<String>,
    /// Industries whose inputs cost more than their output brings in.
    pub negative_value_added: Vec<String>,
}

impl Checks {
    const RESIDUAL: f64 = 1e-9;
    const OUTPUT: f64 = 1e-9;
    const SMALLEST: f64 = -1e-12;
    const SERIES: f64 = 1e-7;
    /// Ordinary tables have about 10. With a million, the fourth digit of the table decides about the result.
    const CONDITION: f64 = 1e6;
    /// In ordinary tables each round is about 0.6 of the one before, and 60 are enough.
    const ROUNDS: u32 = 1000;

    /// Every check that failed, one sentence each.
    fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        // Written so that something that is no number fails.
        let mut must = |holds: bool, what: String| {
            if !holds {
                out.push(what);
            }
        };
        must(
            self.condition <= Checks::CONDITION,
            format!(
                "its condition is {:.1e}: small errors in it would become large ones in every result",
                self.condition
            ),
        );
        must(self.residual <= Checks::RESIDUAL, format!("(1 - A) L is off from 1 by {:.1e}", self.residual));
        must(self.output <= Checks::OUTPUT, format!("L f is off from the output by {:.1e}", self.output));
        must(self.smallest >= Checks::SMALLEST, format!("L has a negative number: {:.1e}", self.smallest));
        must(
            self.rounds < Checks::ROUNDS && self.series <= Checks::SERIES,
            format!("the sum over {} rounds of deliveries is off from L by {:.1e}", self.rounds, self.series),
        );
        out
    }
}

/// A table with its inverse `L = (1 - A)^-1`: what has to be made anywhere so that one more unit can be delivered.
#[derive(Clone, Debug, PartialEq)]
pub struct Solved {
    pub table: Table,
    /// `L`
    pub inverse: Matrix,
    pub checks: Checks,
    /// See [`Table::hash`].
    pub sha256: ContentHash,
}

impl Table {
    /// Inverts the table and checks the result. A table that fails a check is refused.
    pub fn solve(self, threads: usize) -> Result<Solved, Failure> {
        let system = self.system();
        let name = |j: usize| self.names.label(j);
        let triangles = Triangles::of(system.clone(), threads).map_err(|e| {
            Failure(match e {
                Singular::Column(j) => format!(
                    "the table cannot be solved: {} and the industries before it feed each other without any input from outside",
                    name(j)
                ),
                Singular::NotFinite(j) => format!("the table cannot be solved: {} has a number without bounds", name(j)),
            })
        })?;
        let inverse = triangles.inverse(threads);
        drop(triangles);
        let found = residual(&system, &inverse, threads);
        let condition = system.norm_1() * inverse.norm_1();
        drop(system);
        let checks = self.check(&inverse, found.largest, condition)?;
        let sha256 = self.hash();
        Ok(Solved { table: self, inverse, checks, sha256 })
    }

    fn check(&self, l: &Matrix, residual: f64, condition: f64) -> Result<Checks, Failure> {
        let x = &self.output;
        let least = small(x);
        let off =
            |got: &[f64], x: &[f64]| got.iter().zip(x).map(|(g, x)| (g - x).abs() / x.max(least)).fold(0.0, larger);
        let output = off(&l.times(&self.finals.row_sums()), x);

        // What an industry pays beside its inputs for one unit of output, as published, and how far the published rows are
        // from what the table leaves over. The price can only be as good as that.
        let paid = self.per_unit(&self.primary.col_sums());
        let inputs = self.per_unit(&self.inputs.col_sums());
        let gap: Vec<f64> = paid.iter().zip(&inputs).map(|(a, b)| (1.0 - a - b).abs()).collect();
        let (prices, allowed) = (l.times_left(&paid), l.times_left(&gap));
        let made = |j: &usize| x[*j] > 0.0;
        let price = (0..x.len()).filter(made).map(|j| (prices[j] - 1.0).abs()).fold(0.0, larger);
        let beyond = (0..x.len()).filter(made).map(|j| (prices[j] - 1.0).abs() - allowed[j]).fold(0.0, larger);

        // One more unit of everything, round by round.
        let mut round = vec![1.0; x.len()];
        let mut sum = round.clone();
        let (mut rounds, mut decay) = (0, 0.0);
        while rounds < Checks::ROUNDS {
            let next = self.needed_for(&round);
            let (before, now) = (round.iter().sum::<f64>(), next.iter().sum::<f64>());
            sum.iter_mut().zip(&next).for_each(|(s, n)| *s += n);
            rounds += 1;
            decay = now / before;
            round = next;
            if now.is_nan() || now <= 1e-12 * x.len() as f64 {
                break;
            }
        }
        let series = l.row_sums().iter().zip(&sum).map(|(l, s)| (l - s).abs() / l.abs().max(1.0)).fold(0.0, larger);
        let which = |f: &dyn Fn(usize) -> bool| (0..x.len()).filter(|i| f(*i)).map(|i| self.names.label(i)).collect();
        let checks = Checks {
            balance: self.balance,
            residual,
            output,
            price,
            smallest: -l.data().iter().fold(f64::NEG_INFINITY, |a, b| larger(a, -b)),
            condition,
            rounds,
            series,
            decay,
            without_output: which(&|i| x[i] <= 0.0),
            negative_value_added: which(&|i| self.value_added(i) < 0.0),
        };
        let mut problems = checks.problems();
        if beyond.is_nan() || beyond > 1e-9 {
            problems.push(format!("a price is off from 1 by {price:.1e}, more than the table itself"));
        }
        if problems.is_empty() { Ok(checks) } else { Err(refused(&self.names, &problems)) }
    }
}

fn refused(names: &Names, problems: &[String]) -> Failure {
    Failure(format!("{}, {}: the table is refused, because {}", names.name, names.year, problems.join("; ")))
}

impl Solved {
    pub fn reference(&self) -> TableRef {
        let n = &self.table.names;
        TableRef {
            name: n.name.clone(),
            year: n.year,
            economies: n.economies.len(),
            sectors: n.sectors.len(),
            unit: n.unit.clone(),
            sha256: self.sha256,
        }
    }
}

// --- The file ----------------------------------------------------------------------------------------------------------

const MAGIC: &[u8; 24] = b"dragonfly solved table 1";
const MAX_HEADER: u32 = 4 << 20;

/// What stands before the numbers.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    names: Names,
    checks: Checks,
    sha256: ContentHash,
    sources: Vec<Provenance>,
}

/// Counts and hashes what passes through it.
struct Through<T> {
    inner: T,
    hash: Sha256,
}

impl<W: Write> Through<W> {
    fn put(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.hash.update(bytes);
        self.inner.write_all(bytes)
    }

    fn put_numbers(&mut self, numbers: &[f64]) -> std::io::Result<()> {
        let mut bytes = Vec::with_capacity(8 * 4096);
        for some in numbers.chunks(4096) {
            bytes.clear();
            some.iter().for_each(|v| bytes.extend_from_slice(&v.to_le_bytes()));
            self.put(&bytes)?;
        }
        Ok(())
    }
}

impl<R: Read> Through<R> {
    fn take(&mut self, n: usize) -> std::io::Result<Vec<u8>> {
        let mut out = vec![0; n];
        self.inner.read_exact(&mut out)?;
        self.hash.update(&out);
        Ok(out)
    }

    fn take_numbers(&mut self, rows: usize, cols: usize) -> std::io::Result<Matrix> {
        let mut out = Vec::with_capacity(rows * cols);
        while out.len() < rows * cols {
            let some = (rows * cols - out.len()).min(1 << 16);
            let bytes = self.take(some * 8)?;
            out.extend(bytes.as_chunks::<8>().0.iter().map(|b| f64::from_le_bytes(*b)));
        }
        Ok(Matrix::from_columns(rows, cols, out).expect("as many as were asked for"))
    }
}

impl Solved {
    /// The table, its inverse and what was found when it was checked, with a checksum over all of it.
    pub fn write(&self, to: impl Write) -> std::io::Result<()> {
        let header = Header {
            names: self.table.names.clone(),
            checks: self.checks.clone(),
            sha256: self.sha256,
            sources: self.table.sources.clone(),
        };
        let header = serde_json::to_vec(&header)?;
        let mut out = Through { inner: BufWriter::new(to), hash: Sha256::new() };
        out.put(MAGIC)?;
        out.put(&(header.len() as u32).to_le_bytes())?;
        out.put(&header)?;
        for m in [&self.table.inputs, &self.table.finals, &self.table.primary, &self.inverse] {
            out.put_numbers(m.data())?;
        }
        let sum = out.hash.finalize();
        out.inner.write_all(&sum)?;
        out.inner.flush()
    }

    /// Reads what [`Solved::write`] has written, and checks it again: the checksum, and that the inverse still belongs to the
    /// table.
    pub fn open(path: &Path) -> Result<Solved, Failure> {
        let fail = |e: &dyn std::fmt::Display| Failure(format!("{}: {e}", path.display()));
        let file = File::open(path).map_err(|e| fail(&e))?;
        let size = file.metadata().map_err(|e| fail(&e))?.len();
        let broken = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::UnexpectedEof => fail(&"the file ends too early"),
            _ => fail(&e),
        };
        let mut from = Through { inner: BufReader::with_capacity(1 << 20, file), hash: Sha256::new() };
        if from.take(MAGIC.len()).map_err(broken)? != MAGIC {
            return Err(fail(&"this is no solved table, or one of another version of Dragonfly"));
        }
        let length = from.take(4).map_err(broken)?;
        let length = u32::from_le_bytes([length[0], length[1], length[2], length[3]]);
        if length > MAX_HEADER {
            return Err(fail(&"the file is damaged: its header has no end"));
        }
        let header = from.take(length as usize).map_err(broken)?;
        let h: Header = serde_json::from_slice(&header).map_err(|e| fail(&format!("the header is damaged: {e}")))?;
        h.names.check().map_err(|e| fail(&e))?;
        let n = h.names.len();
        let finals = h.names.economies.len() * h.names.final_uses.len();
        let numbers = 2 * n * n + n * finals + n * h.names.primary.len();
        // Before any memory is taken: a file that says it is large has to be large.
        let expected = (MAGIC.len() + 4 + header.len() + 8 * numbers + 32) as u64;
        if size != expected {
            return Err(fail(&format!("the file has {size} bytes and should have {expected}")));
        }
        let inputs = from.take_numbers(n, n).map_err(broken)?;
        let finals = from.take_numbers(n, finals).map_err(broken)?;
        let primary = from.take_numbers(h.names.primary.len(), n).map_err(broken)?;
        let inverse = from.take_numbers(n, n).map_err(broken)?;
        let mut sum = [0; 32];
        from.inner.read_exact(&mut sum).map_err(broken)?;
        if from.hash.finalize()[..] != sum {
            return Err(fail(&"the file was damaged or changed: its checksum is wrong. Build the table again"));
        }
        // What is below holds for every file that was written by `write`. It is checked nevertheless: it costs little, and
        // every number that Dragonfly gives out depends on it.
        let table = Table::new(h.names, inputs, finals, primary, h.sources, h.checks.balance).map_err(|e| fail(&e))?;
        let again = table.check(&inverse, h.checks.residual, h.checks.condition).map_err(|e| fail(&e))?;
        if again != h.checks {
            return Err(fail(&"the checks of the table come out differently than when it was written. Build it again"));
        }
        Ok(Solved { table, inverse, checks: h.checks, sha256: h.sha256 })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub fn names(economies: &[&str], sectors: &[&str]) -> Names {
        Names {
            name: "made up".into(),
            year: 2024,
            unit: "MIO_EUR".into(),
            economies: economies.iter().map(|e| e.parse().unwrap()).collect(),
            sectors: sectors.iter().map(|s| s.parse().unwrap()).collect(),
            final_uses: vec![
                ("C".into(), FinalUse::Consumption),
                ("I".into(), FinalUse::Investment),
                ("S".into(), FinalUse::Stocks),
            ],
            primary: vec![("VA".into(), true)],
        }
    }

    /// A table with these deliveries between industries and this output. What is left over is consumed at home.
    pub fn table(names: Names, inputs: Matrix, output: &[f64]) -> Result<Table, Failure> {
        let n = names.len();
        let mut finals = Matrix::zeros(n, names.economies.len() * names.final_uses.len());
        let mut primary = Matrix::zeros(1, n);
        for (i, (sold, bought)) in inputs.row_sums().iter().zip(inputs.col_sums()).enumerate() {
            finals[(i, names.of_row(i).0 * names.final_uses.len())] = output[i] - sold;
            primary[(0, i)] = output[i] - bought;
        }
        Table::new(names, inputs, finals, primary, vec![], 1e-9)
    }

    /// Two industries of one country, from the textbook: Miller and Blair, Input-Output Analysis, 2nd edition, section
    /// 2.3. The inverse is given there as 1.254, 0.330, 0.264, 1.122.
    fn textbook() -> Table {
        let z = Matrix::from_rows(&[[150.0, 500.0], [200.0, 100.0]]);
        table(names(&["USA"], &["A01", "C10"]), z, &[1000.0, 2000.0]).unwrap()
    }

    #[test]
    fn the_example_of_the_textbook() {
        let s = textbook().solve(2).unwrap();
        // 1 - A = [0.85, -0.25; -0.20, 0.95], determinant 0.7575.
        let right = [0.95 / 0.7575, 0.20 / 0.7575, 0.25 / 0.7575, 0.85 / 0.7575];
        for (a, b) in s.inverse.data().iter().zip(right) {
            assert!((a - b).abs() < 1e-15, "{a} {b}");
        }
        // Final demand of 600 and 1500 instead of 350 and 1700: the book has 1247.5 and 1841.6 (rounded).
        let x = s.inverse.times(&[600.0, 1500.0]);
        assert!((x[0] - 945.0 / 0.7575).abs() < 1e-9 && (x[1] - 1395.0 / 0.7575).abs() < 1e-9, "{x:?}");
        assert!(s.checks.residual < 1e-15 && s.checks.smallest > 0.26 && s.checks.condition < 3.0, "{:?}", s.checks);
        assert!(s.checks.rounds < 50 && s.checks.decay < 0.4, "{:?}", s.checks);
        assert_eq!(s.table.value_added(0), 0.65);
        assert_eq!(s.table.needed_for(&[1000.0, 0.0]), [150.0, 200.0]);
        assert_eq!(s.table.passed_on(&[1.0, 0.0]), [0.15, 0.25]);
    }

    fn why(t: Result<Table, Failure>) -> String {
        t.and_then(|t| t.solve(2)).unwrap_err().0
    }

    #[test]
    fn tables_that_are_refused() {
        let two = || names(&["USA"], &["A01", "C10"]);
        let with = |z: Matrix, x: &[f64]| why(table(two(), z, x));
        // Each needs all that the other makes.
        let m = with(Matrix::from_rows(&[[0.0, 100.0], [100.0, 0.0]]), &[100.0, 100.0]);
        assert!(m.contains("feed each other"), "{m}");
        // Nearly so: one part in a hundred million comes from outside.
        let m = with(Matrix::from_rows(&[[0.0, 1e8], [1e8, 0.0]]), &[1e8 + 1.0, 1e8 + 1.0]);
        assert!(m.contains("its condition is") && m.contains("rounds"), "{m}");
        // More goes in than comes out, all in all: the inverse exists and has negative numbers.
        let m = with(Matrix::from_rows(&[[0.0, 200.0], [100.0, 0.0]]), &[100.0, 100.0]);
        assert!(m.contains("L has a negative number"), "{m}");
        let m = with(Matrix::from_rows(&[[1.0, f64::NAN], [1.0, 1.0]]), &[10.0, 10.0]);
        assert!(m.contains("no number"), "{m}");
        let m = with(Matrix::from_rows(&[[1.0, 1.0], [1.0, 1.0]]), &[10.0, -10.0]);
        assert!(m.contains("USA_C10 has a negative output"), "{m}");
        let m = with(Matrix::from_rows(&[[1.0, 1.0], [1.0, 1.0]]), &[10.0, 0.0]);
        assert!(m.contains("USA_C10 has inputs and no output"), "{m}");
        assert!(with(Matrix::zeros(2, 2), &[0.0, 0.0]).contains("off"), "a world in which nobody makes anything");
        let wrong = Table::new(two(), Matrix::zeros(3, 3), Matrix::zeros(2, 3), Matrix::zeros(1, 2), vec![], 1e-9);
        assert!(why(wrong).contains("needs 2 x 2 deliveries, not 3 x 3"));
        let twice = table(names(&["USA"], &["A01", "A01"]), Matrix::zeros(2, 2), &[1.0, 1.0]);
        assert_eq!(twice.unwrap_err().0, "the table has A01 twice");
    }

    #[test]
    fn a_table_that_does_not_add_up_is_refused() {
        let t = textbook();
        let mut primary = t.primary.clone();
        primary[(0, 1)] += 2.0;
        let t = Table::new(t.names, t.inputs, t.finals, primary, vec![], 1e-4);
        assert_eq!(t.unwrap_err().0, "the table does not add up: USA_C10 sells for 2000 and pays 2002");
    }

    #[test]
    fn industries_that_make_nothing_or_too_dearly() {
        // The second makes nothing; the inputs of the third cost more than what it makes.
        let z = Matrix::from_rows(&[[10.0, 0.0, 60.0], [0.0, 0.0, 0.0], [20.0, 0.0, 0.0]]);
        let s = table(names(&["USA"], &["A01", "A02", "A03"]), z, &[100.0, 0.0, 50.0]).unwrap().solve(2).unwrap();
        assert_eq!(s.checks.without_output, ["USA_A02"]);
        assert_eq!(s.checks.negative_value_added, ["USA_A03"]);
        assert_eq!(s.inverse.col(1), [0.0, 1.0, 0.0]);
        assert_eq!(s.table.value_added(1), 0.0);
    }

    #[test]
    fn the_file_comes_back_as_it_was_and_no_damage_is_missed() {
        let s = textbook().solve(2).unwrap();
        let mut bytes = Vec::new();
        s.write(&mut bytes).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("t");
        let read = |bytes: &[u8]| {
            std::fs::write(&path, bytes).unwrap();
            Solved::open(&path)
        };
        assert_eq!(read(&bytes).unwrap(), s);
        // Every byte counts.
        for i in 0..bytes.len() {
            let mut b = bytes.clone();
            b[i] ^= 1;
            assert!(read(&b).is_err(), "byte {i} of {}", bytes.len());
        }
        for n in [0, 10, MAGIC.len(), MAGIC.len() + 4, bytes.len() / 2, bytes.len() - 1] {
            assert!(read(&bytes[..n]).is_err(), "cut after {n}");
        }
        assert!(read(&[bytes.clone(), vec![0]].concat()).unwrap_err().0.contains("should have"));
        // A header that claims a gigantic table takes no memory.
        let at = MAGIC.len() + 4;
        let length = u32::from_le_bytes(bytes[MAGIC.len()..at].try_into().unwrap()) as usize;
        let mut h: Header = serde_json::from_slice(&bytes[at..at + length]).unwrap();
        let all: Vec<String> = ('A'..='S').flat_map(|a| (1..99).map(move |n| format!("{a}{n:02}"))).collect();
        h.names.sectors = all.iter().map(|s| s.parse().unwrap()).collect();
        let header = serde_json::to_vec(&h).unwrap();
        let huge = [&MAGIC[..], &(header.len() as u32).to_le_bytes(), &header, &[0; 64]].concat();
        let m = read(&huge).unwrap_err().0;
        assert!(m.contains("should have"), "{m}");
    }

    #[test]
    fn an_inverse_of_another_table_is_noticed() {
        let mut s = textbook().solve(1).unwrap();
        s.inverse[(0, 1)] += 1e-6;
        let mut bytes = Vec::new();
        s.write(&mut bytes).unwrap();
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("t");
        std::fs::write(&path, &bytes).unwrap();
        let m = Solved::open(&path).unwrap_err().0;
        assert!(m.contains("the table is refused"), "the checksum is right, the content is not: {m}");
    }

    #[test]
    fn the_hash_is_that_of_the_content() {
        let (a, b) = (textbook(), textbook());
        assert_eq!(a.hash(), b.hash());
        let mut c = textbook();
        c.names.year = 2023;
        assert_ne!(a.hash(), c.hash());
        let mut c = textbook();
        c.inputs[(0, 0)] += 1e-9;
        assert_ne!(a.hash(), c.hash());
    }
}
