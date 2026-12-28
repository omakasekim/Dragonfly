//! Stage 3: what trade really did.

pub mod alerts;
pub mod baseline;
pub mod chance;
pub mod comext;
pub mod comtrade;
pub mod field;
pub mod freight;
pub mod gather;
pub mod mirror;
pub mod rates;
pub mod roundabout;
pub mod say;
pub mod search;
pub mod surge;
pub mod table;
pub mod trace;

use dragonfly_core::{Failure, FetchError};

/// Why there is no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The network, the disk or somebody who has cancelled: nothing more is asked.
    Fetch(FetchError),
    /// This one thing cannot be known. Another one can.
    Unknown(String),
}

impl From<FetchError> for Stop {
    fn from(e: FetchError) -> Stop {
        Stop::Fetch(e)
    }
}

/// An answer that cannot be read spoils only what needs it.
impl From<Failure> for Stop {
    fn from(e: Failure) -> Stop {
        Stop::Unknown(e.0)
    }
}

impl From<Stop> for Failure {
    fn from(s: Stop) -> Failure {
        match s {
            Stop::Fetch(e) => e.into(),
            Stop::Unknown(why) => Failure(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use dragonfly_core::{
        ContentHash, Document, Maybe, Month, Period, Provenance, Side, Store, Timestamp, TradeMonth, TradeSeries,
        Valuation,
    };

    pub fn day(day: &str) -> Timestamp {
        format!("{day}T00:00:00Z").parse().unwrap()
    }

    pub fn provenance(url: &str, bytes: &[u8]) -> Provenance {
        Provenance {
            source: "test".into(),
            url: url.into(),
            fetched_at: day("2026-12-28"),
            last_modified: None,
            sha256: ContentHash::of(bytes),
            bytes: bytes.len() as u64,
            licence: "made up".into(),
        }
    }

    pub const BASELINE: &str = "2021-01..2021-12";

    pub fn months(period: &str) -> Period {
        period.parse().unwrap()
    }

    /// A year and some months after it: dollars, and dollars for a kilogram.
    pub fn series(
        side: Side,
        before: impl Fn(usize) -> f64,
        after: &[f64],
        price: impl Fn(usize) -> f64,
    ) -> TradeSeries {
        let first: Month = "2021-01".parse().unwrap();
        let usd = (0..12).map(before).chain(after.iter().copied());
        let months = usd.enumerate().map(|(i, usd)| TradeMonth {
            month: first.plus(i as i32).unwrap(),
            usd: Maybe::Known(usd),
            kg: Maybe::Known(usd / price(i)),
            kg_estimated: false,
        });
        let (reporter, partner) = if side == Side::Exporter { ("DEU", "ARM") } else { ("ARM", "DEU") };
        TradeSeries {
            reporter: reporter.parse().unwrap(),
            side,
            partner: partner.parse().unwrap(),
            hs_code: "870324".parse().unwrap(),
            valuation: if side == Side::Exporter { Valuation::Fob } else { Valuation::Cif },
            publisher: "nobody".into(),
            months: months.collect(),
        }
    }

    /// A store that lives as long as the test.
    pub struct Kept {
        _folder: tempfile::TempDir,
        pub store: Store,
    }

    pub fn store() -> Kept {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path()).unwrap();
        Kept { _folder: folder, store }
    }

    /// Puts an answer into a store as if it had come over the network.
    pub fn keep(store: &Store, bytes: &[u8], provenance: Provenance) -> Document {
        let mut file = tempfile::NamedTempFile::new_in(store.partial()).unwrap();
        file.write_all(bytes).unwrap();
        let (_, path) = file.keep().unwrap();
        store.keep(&path, &provenance, None, None).unwrap()
    }
}
