//! `run_icio_contagion` and `update_elasticity_feedback`: whom a shock reaches, and what is left of it when goods go around.

use std::collections::BTreeSet;

use dragonfly_core::{Mode, Range, ShockId};
use dragonfly_model::cuts::Hit;
use dragonfly_model::report::{self, ABSORPTION, By, Inputs, Options};
use dragonfly_model::sources::{Choice, Kind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Call, MEASURED, Measured, parse, shock};
use crate::engine::Answer;
use crate::format::{number, range};
use crate::schema;

/// The most entries of a list, the most lines of a watchlist, and the most further shocks.
pub const TOP: usize = 100;
pub const WATCH: usize = 30;
pub const TOGETHER: usize = 10;

/// Which table a caller wants. The last year that is stored if none is named.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Table {
    pub table: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i16>,
}

pub fn table_schema() -> Value {
    schema::one_of(
        "Whose input-output table: Eurostat's, or the OECD's if its file has been imported. figaro if it is missing",
        &["figaro", "icio"],
    )
}

pub fn year_schema() -> Value {
    json!({"type": "integer", "minimum": 1995, "maximum": 2100,
        "description": "The year of the table. The last one that is stored if it is missing"})
}

fn year(y: Option<i16>) -> Result<Option<i16>, String> {
    match y {
        Some(y) if !(1995..=2100).contains(&y) => Err("year: it has to be 1995 to 2100".into()),
        _ => Ok(y),
    }
}

pub fn simulate(c: &Call, arguments: Value) -> Result<Answer, String> {
    fn yes() -> bool {
        true
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Ask {
        shock_id: ShockId,
        mode: Mode,
        #[serde(default)]
        together_with: Vec<ShockId>,
        #[serde(default)]
        table: Kind,
        year: Option<i16>,
        top: Option<usize>,
        #[serde(default)]
        by: By,
        watch: Option<usize>,
        #[serde(default = "yes")]
        dampened: bool,
    }
    let a: Ask = parse(arguments)?;
    let usual = Options::default();
    let options = Options {
        table: Choice { table: a.table, year: year(a.year)? },
        top: a.top.unwrap_or(usual.top),
        watch: a.watch.unwrap_or(usual.watch),
        by: a.by,
    };
    if !(1..=TOP).contains(&options.top) || options.watch > WATCH {
        return Err(format!("top has to be 1 to {TOP}, and watch 0 to {WATCH}"));
    }
    let ids: Vec<&ShockId> = std::iter::once(&a.shock_id).chain(&a.together_with).collect();
    if a.together_with.len() > TOGETHER || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        return Err(format!("together_with: at most {TOGETHER} other shocks, each once"));
    }
    let shocks = ids.into_iter().map(|id| shock(c.store, id)).collect::<Result<Vec<_>, _>>()?;
    let mut hits = Vec::new();
    for s in &shocks {
        let absorbed: Option<Range> = match a.dampened {
            true => c.store.get(ABSORPTION, s.shock_id.as_str()).map_err(|e| e.0)?,
            false => None,
        };
        hits.push(Hit { shock: s, absorbed });
    }
    c.job.tell("solving the table");
    let inputs = Inputs::open(c.store, &options.table).map_err(|e| e.0)?;
    report::report(&inputs, &hits, a.mode, &options).map(|r| Answer::of(&r)).map_err(|e| e.0)
}

/// How far a ratio may be from the measured one that it means: whoever quotes `30.8 %` shall be understood.
const CLOSE: f64 = 0.0051;

pub fn feedback(c: &Call, arguments: Value) -> Result<Answer, String> {
    fn demand() -> Mode {
        Mode::Demand
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Ask {
        shock_id: ShockId,
        absorption_ratio: f64,
        #[serde(default = "demand")]
        mode: Mode,
        #[serde(default)]
        table: Kind,
        year: Option<i16>,
    }
    let a: Ask = parse(arguments)?;
    if !(0.0..=1.0).contains(&a.absorption_ratio) {
        return Err("absorption_ratio: it has to be from 0 to 1".into());
    }
    let s = shock(c.store, &a.shock_id)?;
    let id = a.shock_id.as_str();
    let Some(m) = c.store.get::<Measured>(MEASURED, id).map_err(|e| e.0)? else {
        return Err(format!(
            "nobody has measured yet how much of the trade went around {id}, and a share that nobody has measured is not \
             taken. dragonfly trace {id} measures it"
        ));
    };
    let measured = match m.absorption {
        dragonfly_core::Maybe::Known(r) => r,
        dragonfly_core::Maybe::Unknown(why) => {
            return Err(format!("how much of the trade went around {id} is not known: {}", why.unknown));
        }
    };
    if (a.absorption_ratio - measured.central).abs() > CLOSE {
        return Err(format!(
            "absorption_ratio: {} is not what was measured for {id}. That is {}",
            a.absorption_ratio,
            range(&measured, |v| number(v, 4)),
        ));
    }
    let options = Options { table: Choice { table: a.table, year: year(a.year)? }, ..Options::default() };
    c.job.tell("solving the table");
    let f = report::update_elasticity_feedback(c.store, &s, measured, a.mode, &options).map_err(|e| e.0)?;
    Ok(Answer::of(&f))
}
