//! Stage 2: what a shock does to every industry of every economy, by input-output tables.

pub mod baci;
pub mod dense;
pub mod figaro;
pub mod icio;
mod lines;
pub mod protee;
mod sector;
pub mod spread;
pub mod table;
#[cfg(test)]
mod testing;

pub use sector::Covers;
