//! Stage 3: what trade really did.

pub mod comext;
pub mod comtrade;
pub mod field;
pub mod gather;
pub mod mirror;
pub mod rates;
pub mod say;
pub mod surge;
pub mod table;

use dragonfly_core::{Failure, FetchError};

/// Why there is no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stop {
    /// The network, the disk or a source has failed, or somebody has cancelled: nothing more is asked.
    Broken(Failure),
    /// This one thing cannot be known. Something else can.
    Unknown(String),
}

impl From<FetchError> for Stop {
    fn from(e: FetchError) -> Stop {
        Stop::Broken(e.into())
    }
}

impl From<Failure> for Stop {
    fn from(e: Failure) -> Stop {
        Stop::Broken(e)
    }
}

impl From<Stop> for Failure {
    fn from(s: Stop) -> Failure {
        match s {
            Stop::Broken(e) => e,
            Stop::Unknown(why) => Failure(why),
        }
    }
}

#[cfg(test)]
mod tests {
    use dragonfly_core::{ContentHash, Provenance};

    pub fn provenance(url: &str, bytes: &[u8]) -> Provenance {
        Provenance {
            source: "test".into(),
            url: url.into(),
            fetched_at: "2026-12-28T00:00:00Z".parse().unwrap(),
            last_modified: None,
            sha256: ContentHash::of(bytes),
            bytes: bytes.len() as u64,
            licence: "made up".into(),
        }
    }
}
