//! What the three stages share: countries, goods, shocks, alerts, where every number came from, and the store.
//!
//! The stages hand each other three things: a [`PolicyShock`] (stage 1 to stage 2), a [`ContagionReport`] with its
//! [`WatchItem`]s (stage 2 to stage 3) and an [`EvasionAlert`] (stage 3 back to stage 2). Their names in JSON are the ones
//! of the specification. What is added to it is said at each field.
//!
//! Two habits hold everywhere. A number that is not known is [`Maybe::Unknown`] with the reason, never 0. And whatever comes
//! from outside is a stored document with a [`Provenance`], so that a result can be computed again from the same bytes.

mod alert;
mod concordance;
mod contagion;
mod country;
mod fetch;
mod goods;
mod industry;
mod number;
mod party;
mod provenance;
mod shock;
mod store;
mod time;
mod trade;
mod web;
pub mod world;

pub use alert::{AlertKind, Basis, BeforeAfter, Check, EvasionAlert, Strength};
pub use concordance::{Goods, InEdition, Uses};
pub use contagion::{
    Benchmark, Bottleneck, ContagionReport, Cut, Dampened, EconomyImpact, Hidden, Impact, Mode, Orders, PriceImpact,
    Quote, Reading, TableRef, Total, TradeChange, WatchItem,
};
pub use country::{Country, Economy, Region};
pub use fetch::{Document, Fetch, FetchError, Folder, Planned, Request, Secret};
pub use goods::{Hs6, HsRevision};
pub use industry::Sector;
pub use jiff::{Timestamp, civil::Date};
pub use number::{Maybe, Range};
pub use party::Party;
pub use provenance::{ContentHash, Provenance};
pub use shock::{
    Channel, Evidence, Flow, Instrument, Magnitude, PolicyShock, Registry, ShockId, TradeDirection, safe_name,
};
pub use store::{Audit, Moment, Store, Stored, now};
pub use time::{Month, Period, day};
pub use trade::{Side, TradeMonth, TradeSeries, Valuation};
pub use web::{Progress, USER_AGENT, Web};
// So that every stage speaks to the same version of them.
pub use {duckdb, jiff, rusqlite};

/// Why something could not be done, in words for the person who asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure(pub String);

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Failure {}

impl From<String> for Failure {
    fn from(s: String) -> Failure {
        Failure(s)
    }
}

impl From<&str> for Failure {
    fn from(s: &str) -> Failure {
        Failure(s.to_string())
    }
}

/// For a type whose JSON is the text of its `Display`, read back with its `FromStr`.
macro_rules! as_text {
    ($t:ty) => {
        impl serde::Serialize for $t {
            fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> serde::Deserialize<'de> for $t {
            fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<$t, D::Error> {
                let text = <std::borrow::Cow<'de, str> as serde::Deserialize>::deserialize(d)?;
                text.parse().map_err(serde::de::Error::custom)
            }
        }
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                std::fmt::Display::fmt(self, f)
            }
        }
    };
}
pub(crate) use as_text;
