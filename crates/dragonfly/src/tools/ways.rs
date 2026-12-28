//! The search for ways around a shock, as a step of a run.

use dragonfly_core::{ContentHash, Hs6, Maybe, Period, Range, ShockId, WatchItem};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Call, parse, shock, stage};
use crate::engine::Answer;

/// The kind of the records that say what a search has measured, by the id of the shock.
pub const MEASURED: &str = "measured";

/// How much of the lost trade came back through third countries. Only [`trace_flows`] writes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Measured {
    pub shock_id: ShockId,
    /// Of all the goods together.
    pub absorption: Maybe<Range>,
    pub goods: Vec<Hs6>,
    /// Of the whole result that it stands in.
    pub result: ContentHash,
}

/// More lines would ask UN Comtrade for days.
const ITEMS: usize = 100;

pub fn trace_flows(c: &Call, arguments: Value) -> Result<Answer, String> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Ask {
        shock_id: ShockId,
        watchlist: Vec<WatchItem>,
        period: Option<Period>,
    }
    let a: Ask = parse(arguments)?;
    if a.watchlist.len() > ITEMS {
        return Err(format!("watchlist: at most {ITEMS} lines"));
    }
    let s = shock(c.store, &a.shock_id)?;
    let traced = stage(c)?.watch(&s, &a.watchlist, a.period).map_err(|e| e.0)?;
    let answer = Answer::of(&traced);
    let measured = Measured {
        shock_id: a.shock_id,
        absorption: traced.absorption_range,
        goods: traced.searches.iter().map(|s| s.hs_code).collect(),
        result: ContentHash::of(&answer.json),
    };
    c.store.put(MEASURED, measured.shock_id.as_str(), &measured).map_err(|e| e.0)?;
    Ok(answer)
}
