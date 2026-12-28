//! Stage 2: what a shock does to every industry of every economy, by input-output tables.
//!
//! The way from a shock to a report: [`sources`] has the table, the trade data and the elasticities from the store,
//! [`measure`] says what a measure does to trade, [`cuts`] what that takes out of the table, [`spread`] how it goes on from
//! there, and [`report`] puts it together. How it is computed and why stands in docs/method.md.

pub mod baci;
pub mod cuts;
pub mod dense;
pub mod figaro;
pub mod icio;
mod lines;
pub mod market;
pub mod measure;
pub mod prices;
pub mod protee;
pub mod rates;
pub mod report;
mod sector;
pub mod sources;
pub mod spread;
pub mod table;
#[cfg(test)]
mod testing;
pub mod watch;

pub use sector::Covers;
