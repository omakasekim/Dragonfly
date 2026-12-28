//! Large full matrices, and the one computation here that takes time: the inverse of 3,200 x 3,200 numbers.
//!
//! Every element is computed by the same sequence of plain additions and multiplications, however many threads there are and
//! whatever the processor can do at once. So the same table gives the same inverse on every computer, bit for bit, and a
//! result can be computed again elsewhere and compared by its hash. A library that picks the fastest instructions of the
//! processor would not do that.

use std::fmt;
use std::sync::Mutex;

/// Stored column by column.
#[derive(Clone, PartialEq)]
pub struct Matrix {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}

impl Matrix {
    pub fn zeros(rows: usize, cols: usize) -> Matrix {
        Matrix { rows, cols, data: vec![0.0; rows * cols] }
    }

    pub fn identity(n: usize) -> Matrix {
        let mut m = Matrix::zeros(n, n);
        (0..n).for_each(|i| m[(i, i)] = 1.0);
        m
    }

    /// From numbers that stand column by column. `None` if there are not `rows * cols` of them.
    pub fn from_columns(rows: usize, cols: usize, data: Vec<f64>) -> Option<Matrix> {
        (rows.checked_mul(cols) == Some(data.len())).then_some(Matrix { rows, cols, data })
    }

    /// For small matrices in tests and examples, as one writes them.
    pub fn from_rows<const C: usize>(rows: &[[f64; C]]) -> Matrix {
        let mut m = Matrix::zeros(rows.len(), C);
        for (i, row) in rows.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                m[(i, j)] = *v;
            }
        }
        m
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn cols(&self) -> usize {
        self.cols
    }

    pub fn col(&self, j: usize) -> &[f64] {
        &self.data[j * self.rows..(j + 1) * self.rows]
    }

    pub fn col_mut(&mut self, j: usize) -> &mut [f64] {
        &mut self.data[j * self.rows..(j + 1) * self.rows]
    }

    /// All columns, one after the other. Of a matrix without rows, none.
    pub fn columns(&self) -> impl Iterator<Item = &[f64]> {
        self.data.chunks_exact(self.rows.max(1))
    }

    /// All numbers, column by column.
    pub fn data(&self) -> &[f64] {
        &self.data
    }

    pub fn data_mut(&mut self) -> &mut [f64] {
        &mut self.data
    }

    /// `M v`.
    pub fn times(&self, v: &[f64]) -> Vec<f64> {
        assert_eq!(v.len(), self.cols);
        let mut out = vec![0.0; self.rows];
        for (column, by) in self.columns().zip(v) {
            // Most vectors here are nearly empty.
            if *by != 0.0 {
                add_scaled(&mut out, column, *by);
            }
        }
        out
    }

    /// `v' M`.
    pub fn times_left(&self, v: &[f64]) -> Vec<f64> {
        assert_eq!(v.len(), self.rows);
        (0..self.cols).map(|j| dot(v, self.col(j))).collect()
    }

    pub fn row_sums(&self) -> Vec<f64> {
        let mut out = vec![0.0; self.rows];
        self.columns().for_each(|c| add_scaled(&mut out, c, 1.0));
        out
    }

    pub fn col_sums(&self) -> Vec<f64> {
        (0..self.cols).map(|j| self.col(j).iter().sum()).collect()
    }

    /// The largest sum of absolute values in a column.
    pub fn norm_1(&self) -> f64 {
        (0..self.cols).map(|j| self.col(j).iter().map(|v| v.abs()).sum()).fold(0.0, larger)
    }
}

impl std::ops::Index<(usize, usize)> for Matrix {
    type Output = f64;
    fn index(&self, (i, j): (usize, usize)) -> &f64 {
        assert!(i < self.rows && j < self.cols, "({i}, {j}) of {} x {}", self.rows, self.cols);
        &self.data[j * self.rows + i]
    }
}

impl std::ops::IndexMut<(usize, usize)> for Matrix {
    fn index_mut(&mut self, (i, j): (usize, usize)) -> &mut f64 {
        assert!(i < self.rows && j < self.cols, "({i}, {j}) of {} x {}", self.rows, self.cols);
        &mut self.data[j * self.rows + i]
    }
}

impl fmt::Debug for Matrix {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Matrix {} x {}", self.rows, self.cols)?;
        if self.data.len() <= 100 {
            for i in 0..self.rows {
                write!(f, "\n  {:?}", (0..self.cols).map(|j| self[(i, j)]).collect::<Vec<_>>())?;
            }
        }
        Ok(())
    }
}

/// The larger of two numbers, or "not a number" if one of them is: `f64::max` would hide it.
pub fn larger(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

fn add_scaled(to: &mut [f64], from: &[f64], by: f64) {
    for (t, f) in to.iter_mut().zip(from) {
        *t += f * by;
    }
}

pub fn dot(a: &[f64], b: &[f64]) -> f64 {
    // Eight sums side by side, always the same eight: one alone could not be computed faster than one step at a time.
    let mut sums = [0.0; 8];
    let ((a8, a_rest), (b8, b_rest)) = (a.as_chunks::<8>(), b.as_chunks::<8>());
    for (a, b) in a8.iter().zip(b8) {
        for ((s, a), b) in sums.iter_mut().zip(a).zip(b) {
            *s += a * b;
        }
    }
    let rest: f64 = a_rest.iter().zip(b_rest).map(|(a, b)| a * b).sum();
    sums.iter().sum::<f64>() + rest
}

/// The size of the tile that the innermost loop fills: what fits into the registers of the processor. It has no influence on
/// the result.
#[cfg(target_arch = "aarch64")]
const TILE: (usize, usize) = (8, 6);
#[cfg(not(target_arch = "aarch64"))]
const TILE: (usize, usize) = (4, 3);
const DOWN: usize = TILE.0;
const ACROSS: usize = TILE.1;

/// How many columns are eliminated at once. This one does influence the last bits.
const BLOCK: usize = 128;

/// So many rows of a packed block stay in the fast memory of one core.
const SLICE: usize = 32 * DOWN;

/// Some rows of up to `BLOCK` columns, laid out for the innermost loop: strips of `DOWN` rows.
struct Packed {
    rows: usize,
    cols: usize,
    data: Vec<f64>,
}

impl Packed {
    fn new(m: &Matrix, rows: std::ops::Range<usize>, cols: std::ops::Range<usize>) -> Packed {
        let height = rows.len();
        let mut data = vec![0.0; height.next_multiple_of(DOWN) * cols.len()];
        for (k, j) in cols.clone().enumerate() {
            let column = &m.col(j)[rows.clone()];
            for (strip, part) in column.chunks(DOWN).enumerate() {
                let at = (strip * cols.len() + k) * DOWN;
                data[at..at + part.len()].copy_from_slice(part);
            }
        }
        Packed { rows: height, cols: cols.len(), data }
    }
}

/// Some rows of columns, laid out for the innermost loop: groups of `ACROSS` columns, row by row.
struct Factor {
    rows: usize,
    data: Vec<[f64; ACROSS]>,
}

impl Factor {
    /// From columns of the height `height` that stand one after the other.
    fn new(columns: &[f64], height: usize, rows: std::ops::Range<usize>) -> Factor {
        let k = rows.len();
        let mut data = vec![[0.0; ACROSS]; (columns.len() / height).div_ceil(ACROSS) * k];
        for (j, column) in columns.chunks_exact(height).enumerate() {
            for (row, v) in data[j / ACROSS * k..][..k].iter_mut().zip(&column[rows.clone()]) {
                row[j % ACROSS] = *v;
            }
        }
        Factor { rows: k, data }
    }
}

/// `to -= a * b` for columns of the height `height`, in their rows from `first_row` on.
fn subtract_product(to: &mut [f64], height: usize, first_row: usize, a: &Packed, b: &Factor) {
    let k = a.cols;
    assert_eq!(k, b.rows);
    if k == 0 || a.rows == 0 {
        return;
    }
    let strips = a.rows.div_ceil(DOWN);
    for slice in (0..strips).step_by(SLICE / DOWN) {
        let some = slice..(slice + SLICE / DOWN).min(strips);
        for (group, to) in b.data.chunks_exact(k).zip(to.chunks_mut(ACROSS * height)) {
            for strip in some.clone() {
                let sums = tile(&a.data[strip * k * DOWN..][..k * DOWN], group);
                let first = strip * DOWN;
                let rows = DOWN.min(a.rows - first);
                for (column, sums) in to.chunks_exact_mut(height).zip(&sums) {
                    let part = &mut column[first_row + first..][..rows];
                    part.iter_mut().zip(sums).for_each(|(t, s)| *t -= s);
                }
            }
        }
    }
}

#[inline]
fn tile(a: &[f64], b: &[[f64; ACROSS]]) -> [[f64; DOWN]; ACROSS] {
    let mut sums = [[0.0; DOWN]; ACROSS];
    for (a, b) in a.as_chunks::<DOWN>().0.iter().zip(b) {
        for (sums, b) in sums.iter_mut().zip(b) {
            for (s, a) in sums.iter_mut().zip(a) {
                *s += a * b;
            }
        }
    }
    sums
}

/// Hands every item to one of some threads. Which one does not matter.
fn in_parallel<T: Send>(threads: usize, items: impl Iterator<Item = T> + Send, work: impl Fn(T) + Sync) {
    let queue = Mutex::new(items);
    std::thread::scope(|scope| {
        for _ in 0..threads.max(1) {
            scope.spawn(|| {
                loop {
                    let next = queue.lock().unwrap_or_else(|e| e.into_inner()).next();
                    let Some(item) = next else { break };
                    work(item);
                }
            });
        }
    });
}

/// How many threads to use: half of the processors, at most 8, so that a computer stays usable meanwhile.
pub fn threads() -> usize {
    let there = std::thread::available_parallelism().map_or(1, |n| n.get());
    (there / 2).clamp(1, 8)
}

/// Why a matrix has no inverse that one could trust.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Singular {
    /// In this column nothing is left after the ones before it were eliminated.
    Column(usize),
    /// A number is infinite or none at all.
    NotFinite(usize),
}

/// A square matrix taken apart into two triangles, with which equations are solved.
pub struct Triangles {
    n: usize,
    /// Row `i` of the triangles is row `order[i]` of the matrix.
    order: Vec<usize>,
    blocks: Vec<Block>,
}

struct Block {
    first: usize,
    /// Both triangles on the diagonal. The lower one has ones there, which are not stored.
    corner: Matrix,
    above: Packed,
    below: Packed,
}

impl Triangles {
    /// Elimination with the largest number of each column as the pivot. `m` is used up.
    pub fn of(mut m: Matrix, threads: usize) -> Result<Triangles, Singular> {
        let n = m.rows;
        assert_eq!(n, m.cols, "only a square matrix has an inverse");
        // Smaller than this, a pivot is only rounding: it says that the column depends on the ones before it.
        let nothing = m.norm_1() * f64::EPSILON;
        let mut order: Vec<usize> = (0..n).collect();
        for first in (0..n).step_by(BLOCK) {
            let last = (first + BLOCK).min(n);
            let (left, rest) = m.data.split_at_mut(first * n);
            let (panel, right) = rest.split_at_mut((last - first) * n);
            let mut swaps = Vec::with_capacity(last - first);
            for j in first..last {
                let (before, after) = panel.split_at_mut((j + 1 - first) * n);
                let column = &mut before[(j - first) * n..];
                let mut pivot = j;
                for i in j..n {
                    if !column[i].is_finite() {
                        return Err(Singular::NotFinite(j));
                    }
                    if column[i].abs() > column[pivot].abs() {
                        pivot = i;
                    }
                }
                if column[pivot].abs() <= nothing {
                    return Err(Singular::Column(j));
                }
                swaps.push(pivot);
                order.swap(j, pivot);
                before.chunks_exact_mut(n).chain(after.chunks_exact_mut(n)).for_each(|c| c.swap(j, pivot));
                let column = &mut before[(j - first) * n..];
                let by = column[j];
                column[j + 1..].iter_mut().for_each(|v| *v /= by);
                let column = &*column;
                for other in after.chunks_exact_mut(n) {
                    let by = -other[j];
                    add_scaled(&mut other[j + 1..], &column[j + 1..], by);
                }
            }
            let swap = |c: &mut [f64]| swaps.iter().enumerate().for_each(|(k, pivot)| c.swap(first + k, *pivot));
            left.chunks_exact_mut(n).for_each(swap);
            let panel = Matrix { rows: n, cols: last - first, data: panel.to_vec() };
            let below = Packed::new(&panel, last..n, 0..last - first);
            in_parallel(threads, right.chunks_mut(BLOCK * n), |some| {
                for column in some.chunks_exact_mut(n) {
                    swap(column);
                    forward(&panel, first, &mut column[first..last]);
                }
                let above = Factor::new(some, n, first..last);
                subtract_product(some, n, last, &below, &above);
            });
        }
        let blocks = (0..n)
            .step_by(BLOCK)
            .map(|first| {
                let cols = first..(first + BLOCK).min(n);
                let mut corner = Matrix::zeros(cols.len(), cols.len());
                for j in cols.clone() {
                    corner.col_mut(j - first).copy_from_slice(&m.col(j)[cols.clone()]);
                }
                Block {
                    first,
                    corner,
                    above: Packed::new(&m, 0..first, cols.clone()),
                    below: Packed::new(&m, cols.end..n, cols),
                }
            })
            .collect();
        Ok(Triangles { n, order, blocks })
    }

    /// Solves `M x = b` for each column of `b`, which has its rows already in the order of the triangles. Above the row
    /// `from` it is empty.
    fn solve_ordered(&self, b: &mut [f64], from: usize) {
        let n = self.n;
        for block in self.blocks.iter().filter(|x| x.first + x.corner.rows > from) {
            let rows = block.first..block.first + block.corner.rows;
            for column in b.chunks_exact_mut(n) {
                forward(&block.corner, 0, &mut column[rows.clone()]);
            }
            let solved = Factor::new(b, n, rows.clone());
            subtract_product(b, n, rows.end, &block.below, &solved);
        }
        for block in self.blocks.iter().rev() {
            let rows = block.first..block.first + block.corner.rows;
            for column in b.chunks_exact_mut(n) {
                backward(&block.corner, &mut column[rows.clone()]);
            }
            let solved = Factor::new(b, n, rows);
            subtract_product(b, n, 0, &block.above, &solved);
        }
    }

    /// Solves `M x = b`.
    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        let mut x: Vec<f64> = self.order.iter().map(|i| b[*i]).collect();
        self.solve_ordered(&mut x, 0);
        x
    }

    pub fn inverse(&self, threads: usize) -> Matrix {
        let n = self.n;
        let mut out = Matrix::zeros(n, n);
        let mut place = vec![0; n];
        self.order.iter().enumerate().for_each(|(i, row)| place[*row] = i);
        const WIDE: usize = 48;
        in_parallel(threads, out.data.chunks_mut(WIDE * n.max(1)).enumerate(), |(k, columns)| {
            let places = &place[k * WIDE..][..columns.len() / n];
            for (column, i) in columns.chunks_exact_mut(n).zip(places) {
                column[*i] = 1.0;
            }
            self.solve_ordered(columns, *places.iter().min().expect("a column"));
        });
        out
    }
}

/// Solves with the lower triangle of `m` that begins in the row `row`: it has ones on the diagonal.
fn forward(m: &Matrix, row: usize, x: &mut [f64]) {
    for k in 0..x.len() {
        let (done, rest) = x.split_at_mut(k + 1);
        let by = -done[k];
        if by != 0.0 {
            add_scaled(rest, &m.col(k)[row + k + 1..], by);
        }
    }
}

/// Solves with the upper triangle of `m`.
fn backward(m: &Matrix, x: &mut [f64]) {
    for k in (0..x.len()).rev() {
        let column = m.col(k);
        x[k] /= column[k];
        let by = -x[k];
        add_scaled(&mut x[..k], &column[..k], by);
    }
}

/// What is left of a matrix that should be 0 everywhere.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Residual {
    /// The largest absolute value.
    pub largest: f64,
    /// The largest sum of absolute values in a column.
    pub norm_1: f64,
}

/// How far `m * inverse` is from the matrix with ones on the diagonal.
pub fn residual(m: &Matrix, inverse: &Matrix, threads: usize) -> Residual {
    let n = m.rows;
    assert!(m.cols == n && inverse.rows == n && inverse.cols == n);
    let blocks: Vec<(usize, Packed)> = (0..n)
        .step_by(BLOCK)
        .map(|first| (first, Packed::new(m, 0..n, first..(first + BLOCK).min(n))))
        .collect();
    let found = Mutex::new((0.0, 0.0));
    const WIDE: usize = 48;
    in_parallel(threads, inverse.data.chunks(WIDE * n.max(1)).enumerate(), |(k, columns)| {
        let mut rest = vec![0.0; columns.len()];
        rest.chunks_exact_mut(n).enumerate().for_each(|(j, column)| column[k * WIDE + j] = 1.0);
        for (first, block) in &blocks {
            let part = Factor::new(columns, n, *first..first + block.cols);
            subtract_product(&mut rest, n, 0, block, &part);
        }
        let largest = rest.iter().map(|v| v.abs()).fold(0.0, larger);
        let norm = rest.chunks_exact(n).map(|c| c.iter().map(|v| v.abs()).sum()).fold(0.0, larger);
        let mut all = found.lock().unwrap_or_else(|e| e.into_inner());
        *all = (larger(all.0, largest), larger(all.1, norm));
    });
    let (largest, norm_1) = found.into_inner().unwrap_or_else(|e| e.into_inner());
    Residual { largest, norm_1 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers that look random and are the same everywhere.
    pub struct Dice(pub u64);

    impl Dice {
        /// From 0 up to 1.
        pub fn roll(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    fn some(n: usize, seed: u64) -> Matrix {
        let mut dice = Dice(seed);
        let mut m = Matrix::zeros(n, n);
        m.data_mut().iter_mut().for_each(|v| *v = dice.roll() - 0.5);
        m
    }

    fn inverse(m: &Matrix, threads: usize) -> Matrix {
        Triangles::of(m.clone(), threads).unwrap().inverse(threads)
    }

    #[test]
    fn by_hand() {
        let m = Matrix::from_rows(&[[0.0, 2.0], [4.0, 0.0]]);
        assert_eq!(inverse(&m, 1), Matrix::from_rows(&[[0.0, 0.25], [0.5, 0.0]]), "the pivots are not on the diagonal");
        // 7 * 7 - 5 * 9 = 4
        let m = Matrix::from_rows(&[[7.0, 5.0], [9.0, 7.0]]);
        let right = Matrix::from_rows(&[[1.75, -1.25], [-2.25, 1.75]]);
        let found = inverse(&m, 1);
        assert!(found.data().iter().zip(right.data()).all(|(a, b)| (a - b).abs() < 1e-14), "{found:?}");
        assert_eq!(m.times(&[1.0, 2.0]), [17.0, 23.0]);
        assert_eq!(m.times_left(&[1.0, 2.0]), [25.0, 19.0]);
        assert_eq!((m.row_sums(), m.col_sums(), m.norm_1()), (vec![12.0, 16.0], vec![16.0, 12.0], 16.0));
        let x = Triangles::of(m, 1).unwrap().solve(&[17.0, 23.0]);
        assert!((x[0] - 1.0).abs() < 1e-13 && (x[1] - 2.0).abs() < 1e-13, "{x:?}");
        let empty = Triangles::of(Matrix::zeros(0, 0), 3).unwrap().inverse(3);
        assert_eq!((empty.rows(), empty.cols()), (0, 0));
    }

    #[test]
    fn every_size_around_the_blocks_and_tiles() {
        for n in [1, 2, 3, 5, 7, 8, 9, 47, 48, 49, 127, 128, 129, 130, 255, 256, 257, 300] {
            let m = some(n, 7 + n as u64);
            let inv = inverse(&m, 3);
            let r = residual(&m, &inv, 3);
            assert!(r.largest < 1e-9, "{n}: {r:?}");
            // The same question asked in the simplest way.
            let mut worst: f64 = 0.0;
            for j in 0..n {
                for (i, v) in m.times(inv.col(j)).iter().enumerate() {
                    worst = larger(worst, (v - f64::from(i == j)).abs());
                }
            }
            assert!(worst < 1e-9, "{n}: {worst}");
        }
    }

    #[test]
    fn the_number_of_threads_changes_no_bit() {
        let m = some(333, 99);
        let one = inverse(&m, 1);
        for threads in [2, 3, 7] {
            assert!(inverse(&m, threads) == one, "{threads}");
        }
    }

    #[test]
    fn a_wrong_inverse_is_noticed() {
        let m = some(150, 5);
        let mut inv = inverse(&m, 2);
        inv[(77, 149)] += 1e-3;
        assert!(residual(&m, &inv, 2).largest > 1e-5);
        inv[(77, 149)] = f64::NAN;
        let r = residual(&m, &inv, 2);
        assert!(r.largest.is_nan() && r.norm_1.is_nan(), "{r:?}");
    }

    #[test]
    fn singular_matrices_are_refused() {
        let of = |m: Matrix| Triangles::of(m, 2).err();
        assert_eq!(of(Matrix::from_rows(&[[1.0, 2.0], [2.0, 4.0]])), Some(Singular::Column(1)));
        assert_eq!(of(Matrix::zeros(3, 3)), Some(Singular::Column(0)));
        assert_eq!(of(Matrix::from_rows(&[[1.0, f64::NAN], [2.0, 4.0]])), Some(Singular::NotFinite(1)));
        assert_eq!(of(Matrix::from_rows(&[[f64::INFINITY, 1.0], [2.0, 4.0]])), Some(Singular::NotFinite(0)));
        // The last column is the sum of two others: in rounded numbers something is always left over.
        let mut m = some(200, 3);
        let sum: Vec<f64> = m.col(3).iter().zip(m.col(150)).map(|(a, b)| a + b).collect();
        m.col_mut(199).copy_from_slice(&sum);
        assert_eq!(of(m), Some(Singular::Column(199)));
    }

    #[test]
    fn not_a_number_is_never_the_smaller_one() {
        assert!(larger(1.0, f64::NAN).is_nan() && larger(f64::NAN, 1.0).is_nan());
        assert_eq!(larger(1.0, 2.0), 2.0);
        let mut m = Matrix::zeros(2, 2);
        m[(1, 0)] = f64::NAN;
        assert!(m.norm_1().is_nan());
    }
}
