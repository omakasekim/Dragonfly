//! The whole chain for one shock, without anybody who decides anything on the way: the evidence is checked, the loss is
//! computed, the real trade is searched for ways around, and what went around is taken off the loss.
//!
//! Every step is written down with its arguments before the next one begins. A run that was broken off goes on where it
//! was, and a step that cannot be done says why in the place of its result.

use std::path::Path;

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{ContagionReport, Date, Failure, Maybe, Period, PolicyShock, ShockId, WatchItem};
use dragonfly_trace::trace::{self, Traced};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::brief;
use crate::engine::{Engine, Origin};
use crate::mcp::Job;
use crate::runs::{Run, pretty, sources};
use crate::text::{count, line};
use crate::tools::{SHOCKS, Table};

/// The names of the steps, in their order.
pub const SHOCK: &str = "shock";
pub const NEWS: [&str; 2] = ["news", "news_next_day"];
pub const DEMAND: &str = "demand";
pub const SUPPLY: &str = "supply";
pub const TRACE: &str = "trace";
pub const FEEDBACK: &str = "feedback";
pub const FEEDBACK_SUPPLY: &str = "feedback_supply";

/// How many goods a run searches for, if nobody says otherwise. Each takes UN Comtrade some minutes.
pub const WATCH: usize = 3;

/// How a run is to be computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Wish {
    pub table: Table,
    /// The months to judge. `None`: the last ones that are reported.
    pub period: Option<Period>,
    /// How many goods are searched for in the real trade.
    pub watch: usize,
}

impl Default for Wish {
    fn default() -> Wish {
        Wish { table: Table::default(), period: None, watch: WATCH }
    }
}

pub enum Ended {
    Done(Box<Run>),
    /// The shock was not accepted. The answer of the check says why.
    Refused(Value),
}

/// Runs the chain for a proposed shock, and writes the brief. `told` hears of each step.
pub fn run(
    e: &mut Engine,
    runs: &Path,
    proposal: &Value,
    wish: &Wish,
    told: &dyn Fn(&str),
    job: &Job,
) -> Result<Ended, Failure> {
    let id: ShockId = proposal
        .get("shock_id")
        .and_then(Value::as_str)
        .ok_or("the shock has no shock_id")?
        .parse()
        .map_err(|e| Failure(format!("shock_id: {e}")))?;
    let asked = json!({"shock": proposal, "how": wish});
    let run = match Run::broken_off(runs, &e.store, &id, &asked)? {
        Some(run) if run.step(SHOCK).is_some() => run,
        _ => {
            told("checking the evidence");
            let answer = e.step("emit_policy_shock", proposal.clone(), job)?;
            if answer.value()["shock"].is_null() {
                return Ok(Ended::Refused(answer.value()));
            }
            let made_up = matches!(e.origin, Origin::MadeUp(_));
            let mut run = Run::begin(runs, &e.store, &id, made_up, asked)?;
            run.add(SHOCK, "emit_policy_shock", proposal.clone(), e.store.moment()?, &answer.json)?;
            run
        }
    };
    let mut chain = Chain { engine: e, run, told, job };
    chain.all(&id, wish)?;
    let Chain { mut run, engine, .. } = chain;
    told("writing the brief");
    let results = run.manifest.steps.iter().map(|s| read(&run.result(s)?)).collect::<Result<Vec<Value>, _>>()?;
    run.manifest.inputs = sources(&results);
    brief::write(&mut run, &engine.store)?;
    let inputs = run.manifest.inputs.clone();
    run.end(inputs)?;
    Ok(Ended::Done(Box::new(run)))
}

fn read<T: DeserializeOwned>(json: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(json).map_err(|e| Failure(e.to_string()))
}

struct Chain<'e, 'j> {
    engine: &'e mut Engine,
    run: Run,
    told: &'e dyn Fn(&str),
    job: &'e Job<'j>,
}

impl Chain<'_, '_> {
    fn all(&mut self, id: &ShockId, wish: &Wish) -> Result<(), Failure> {
        let gate: Value = self.run.read(SHOCK)?.ok_or("this run has no shock")?;
        // The step before has put it there. In a run that goes on it is there since then.
        let shock: PolicyShock =
            self.engine.store.get(SHOCKS, id.as_str())?.ok_or_else(|| Failure(format!("{id} is not in the store")))?;
        let first = gate["published"].as_str().and_then(|d| d.parse::<Date>().ok());
        let first = first.unwrap_or_else(|| dragonfly_core::day(shock.timestamp_utc));
        for (name, after) in NEWS.into_iter().zip(0..) {
            let day = first.checked_add(i64::from(after).days()).map_err(|e| Failure(e.to_string()))?;
            let q = json!({"country_a": shock.source_country, "country_b": shock.target_country, "day": day});
            self.step(name, "query_bilateral_tension", q, "reading the news of these days")?;
        }
        // What an earlier run has seen going around must not get into this one: it finds out itself.
        let model = |mode: &str, watch: usize| {
            let mut q = json!({"shock_id": id, "mode": mode, "dampened": false, "watch": watch});
            with_table(&mut q, &wish.table);
            q
        };
        let demand =
            self.step(DEMAND, "run_icio_contagion", model("demand", wish.watch), "computing who sells less")?;
        self.step(SUPPLY, "run_icio_contagion", model("supply", 0), "computing who lacks the goods")?;
        let demand: Maybe<ContagionReport> = parsed(demand)?;
        let traced = match &demand {
            Maybe::Known(r) => {
                let doing = searching(self.engine, &shock, &r.watchlist, wish.period);
                self.step(TRACE, "trace_flows", search(id, &r.watchlist, wish.period), &doing)?
            }
            Maybe::Unknown(_) => {
                let why = "without the goods that the model names nothing could be searched for";
                self.cannot(TRACE, "trace_flows", why)?
            }
        };
        let traced: Maybe<Traced> = parsed(traced)?;
        let ratio = match traced {
            Maybe::Known(r) => r.absorption_ratio,
            Maybe::Unknown(why) => Maybe::Unknown(why),
        };
        for (name, mode) in [(FEEDBACK, "demand"), (FEEDBACK_SUPPLY, "supply")] {
            match &ratio {
                Maybe::Known(r) => {
                    let mut q = json!({"shock_id": id, "absorption_ratio": r, "mode": mode});
                    with_table(&mut q, &wish.table);
                    self.step(name, "update_elasticity_feedback", q, "taking off what went around")?;
                }
                Maybe::Unknown(why) => {
                    let why = format!("it is not known how much went around: {}", why.unknown);
                    self.cannot(name, "update_elasticity_feedback", &why)?;
                }
            }
        }
        Ok(())
    }

    /// Does a step, unless this run has done the same already.
    fn step(&mut self, name: &str, tool: &str, arguments: Value, doing: &str) -> Result<Value, Failure> {
        if let Some(s) = self.run.step(name) {
            let result: Value = read(&self.run.result(s)?)?;
            // What was not known then may be known now.
            if s.tool == tool && s.arguments == arguments && result.get("unknown").is_none() {
                return Ok(result);
            }
            self.run.forget_from(name)?;
        }
        (self.told)(doing);
        let result = self.engine.step(tool, arguments.clone(), self.job);
        if self.job.stopped() {
            return Err(Failure(format!("stopped during the step {name}. The same command goes on from here")));
        }
        let json = match result {
            Ok(a) => a.json,
            Err(why) => pretty(&json!({"unknown": line(&why, 2000)})),
        };
        self.run.add(name, tool, arguments, self.engine.store.moment()?, &json)?;
        read(&json)
    }

    /// Writes down that a step could not even be tried.
    fn cannot(&mut self, name: &str, tool: &str, why: &str) -> Result<Value, Failure> {
        self.run.forget_from(name)?;
        let result = json!({"unknown": line(why, 2000)});
        self.run.add(name, tool, Value::Null, self.engine.store.moment()?, &pretty(&result))?;
        Ok(result)
    }
}

/// The arguments of a search for ways around.
pub fn search(id: &ShockId, items: &[WatchItem], period: Option<Period>) -> Value {
    let mut q = json!({"shock_id": id, "watchlist": items});
    if let Some(p) = period {
        q["period"] = json!(p);
    }
    q
}

/// What such a search is going to do, with whom it has to ask how often: it can take an hour.
pub fn searching(e: &Engine, shock: &PolicyShock, items: &[WatchItem], period: Option<Period>) -> String {
    let doing = "searching the trade statistics for ways around";
    if !matches!(e.origin, Origin::Net) {
        return doing.into();
    }
    let Ok(planned) = trace::plan(&e.store, shock, items, period) else { return doing.into() };
    let asked: Vec<String> = planned
        .iter()
        .filter(|p| p.questions > 0)
        .map(|p| format!("{} to {} ({})", count(p.questions as usize, "question"), p.host, p.what))
        .collect();
    if asked.is_empty() { doing.into() } else { format!("{doing}: {}", asked.join("; ")) }
}

pub fn with_table(q: &mut Value, table: &Table) {
    q["table"] = json!(table.table);
    if let Some(y) = table.year {
        q["year"] = json!(y);
    }
}

fn parsed<T: DeserializeOwned>(v: Value) -> Result<Maybe<T>, Failure> {
    if let Some(why) = v.get("unknown").and_then(Value::as_str) {
        return Ok(Maybe::unknown(why));
    }
    serde_json::from_value(v).map(Maybe::Known).map_err(|e| Failure(e.to_string()))
}

#[cfg(test)]
pub mod tests {
    use dragonfly_core::Range;
    use dragonfly_model::report::Feedback;

    use super::*;
    use crate::engine::tests::{made_up_engine, with_job};
    use crate::story;

    /// A run in the made-up world that was broken off when the evidence had been checked.
    pub fn checked(e: &Engine, runs: &Path, wish: &Wish) -> Value {
        let shock = story::tests::shock();
        e.store.put(SHOCKS, shock.shock_id.as_str(), &shock).unwrap();
        let proposal = serde_json::to_value(&shock).unwrap();
        let asked = json!({"shock": proposal, "how": wish});
        let mut run = Run::begin(runs, &e.store, &shock.shock_id, true, asked).unwrap();
        let answer = pretty(&json!({"shock": shock, "published": "2025-06-24", "notes": []}));
        run.add(SHOCK, "emit_policy_shock", proposal.clone(), e.store.moment().unwrap(), &answer).unwrap();
        proposal
    }

    fn done(e: &mut Engine, runs: &Path, proposal: &Value, wish: &Wish) -> Run {
        match with_job(|job| run(e, runs, proposal, wish, &|_| {}, job)).unwrap() {
            Ended::Done(r) => *r,
            Ended::Refused(why) => panic!("{why}"),
        }
    }

    #[test]
    fn the_whole_story_in_the_made_up_world() {
        let d = tempfile::tempdir().unwrap();
        let runs = d.path().join("runs");
        let mut e = made_up_engine(d.path());
        let wish = Wish::default();
        let proposal = checked(&e, &runs, &wish);
        let r = done(&mut e, &runs, &proposal, &wish);
        for s in &r.manifest.steps {
            let v: Value = r.read(&s.name).unwrap().unwrap();
            println!("{} {}", s.name, line(&v.to_string(), 300));
        }
        let left: Feedback = r.read(FEEDBACK).unwrap().unwrap();
        let near = |r: &Range, v: f64| (r.central - v).abs() < 1e-9;
        println!(
            "{:?} {:?} {:?} {}",
            left.absorption_ratio,
            left.before,
            left.after,
            near(&left.absorption_ratio, 0.0)
        );
        let again = with_job(|job| {
            crate::replay::replay(&r, &e.store, &mut |s, step| {
                if step.name == SHOCK {
                    let v: Value = r.read(SHOCK).unwrap().unwrap();
                    s.put(SHOCKS, "shk_2025_islands", &v["shock"]).unwrap();
                    return Ok(r.result(step).unwrap());
                }
                let begin = std::time::Instant::now();
                let out = Engine::again(s, step, job);
                println!("{} again in {:?}", step.name, begin.elapsed());
                out
            })
        })
        .unwrap();
        println!("{again:?}");
        assert!(again.same());
        if let Some(to) = std::env::var_os("DRAGONFLY_SHOW") {
            for p in brief::paths(&r) {
                std::fs::copy(
                    &p,
                    std::path::Path::new(&to).join(format!("whole-{}", p.file_name().unwrap().display())),
                )
                .unwrap();
            }
        }
    }
}
