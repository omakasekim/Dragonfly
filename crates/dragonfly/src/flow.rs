//! The whole chain for one shock, without anybody who decides anything on the way: the evidence is checked, the loss is
//! computed, the real trade is searched for ways around, and what went around is taken off the loss.
//!
//! Every step is written down with its arguments before the next one begins. A run that was broken off goes on where it
//! was, and a step that cannot be done says why in the place of its result.
//!
//! If the user wants it, an agent is asked at two places: where else to look for ways around, and what the numbers mean. All
//! that it can do is add something, see [`crate::advise`].

use std::path::Path;

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{ContagionReport, Date, Evidence, Failure, Maybe, Month, Period, PolicyShock, ShockId, WatchItem};
use dragonfly_sense::gate::Verdict;
use dragonfly_trace::trace::{self, Traced};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::advise::{self, Adviser};
use crate::brief;
use crate::engine::{Engine, Origin};
use crate::goods::Goods;
use crate::mcp::Job;
use crate::runs::{Held, Run, pretty, sources};
use crate::talk::Answers;
use crate::text::{count, line};
use crate::tools::{SHOCKS, Table};
use crate::words;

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

/// A shock as somebody proposes it: what the program has written into it is left out, because nobody may propose that.
pub fn proposal(s: &PolicyShock) -> Result<Value, Failure> {
    let mut v = serde_json::to_value(s).map_err(|e| Failure(e.to_string()))?;
    if let Some(o) = v.as_object_mut() {
        o.remove("conditions");
    }
    Ok(v)
}

/// Months in which the measure was not in force yet say nothing about it. Whoever asks for them hears that before the work.
pub fn check_period(s: &PolicyShock, period: Option<Period>) -> Result<(), Failure> {
    let first = Month::first_whole(dragonfly_core::day(s.timestamp_utc));
    match (period, first) {
        (Some(p), Some(first)) if p.first() < first => Err(Failure(format!(
            "the period {p} begins before {}, the first whole month with the measure",
            words::month(first)
        ))),
        _ => Ok(()),
    }
}

/// Runs the chain for a proposed shock, and writes the brief. `told` hears of each step.
pub fn run(
    e: &mut Engine,
    runs: &Path,
    proposal: &Value,
    wish: &Wish,
    agent: Option<&dyn Answers>,
    told: &dyn Fn(&str),
    job: &Job,
) -> Result<Ended, Failure> {
    let id: ShockId = proposal
        .get("shock_id")
        .and_then(Value::as_str)
        .ok_or("the shock has no shock_id")?
        .parse()
        .map_err(|e| Failure(format!("shock_id: {e}")))?;
    let mut asked = json!({"shock": proposal, "how": wish});
    if let Some(a) = agent {
        asked["agent"] = json!(a.name());
    }
    // Another one that computes the same shock would write into the same folder.
    let held = Held::take(runs, id.as_str())?;
    let run = match Run::broken_off(&held, &e.store, &id, &asked)? {
        Some(run) if still_kept(&run, e, &id)? => run,
        _ => {
            told("checking the evidence");
            let answer = e.step("emit_policy_shock", proposal.clone(), job)?;
            let accepted: Option<PolicyShock> = read::<Verdict>(&answer.json)?.shock;
            let Some(shock) = accepted else { return Ok(Ended::Refused(answer.value())) };
            check_period(&shock, wish.period)?;
            let made_up = matches!(e.origin, Origin::MadeUp(_));
            let mut run = Run::begin(&held, &e.store, &id, made_up, asked)?;
            run.add(SHOCK, "emit_policy_shock", proposal.clone(), e.store.moment()?, &answer.json)?;
            run
        }
    };
    let adviser = agent.map(|a| Adviser::of(&run, a, told)).transpose()?;
    let mut chain = Chain { engine: e, run, adviser, told, job };
    chain.all(&id, wish)?;
    let Chain { mut run, engine, adviser, .. } = chain;
    told("writing the brief");
    let results = run.manifest.steps.iter().map(|s| read(&run.result(s)?)).collect::<Result<Vec<Value>, _>>()?;
    let mut inputs = sources(&results);
    // The notice or the list is named in the shock, by its hash and its address only.
    for proof in results.iter().filter_map(|r| r["shock"]["evidence"].as_array()).flatten() {
        let proof: Evidence = serde_json::from_value(proof.clone()).map_err(|e| Failure(e.to_string()))?;
        let kept = engine.store.document_from(&proof.sha256(), proof.url())?.map(|d| d.provenance);
        inputs.extend(kept.filter(|p| !inputs.contains(p)));
    }
    run.manifest.inputs = inputs;
    let found = brief::write(&mut run, &engine.store)?;
    if let Some(a) = adviser {
        let part = a.write(&found.facts, found.demand.known(), &found.own_text(&run))?;
        run.write(advise::FILE, &pretty(&part))?;
        brief::write(&mut run, &engine.store)?;
    }
    let inputs = run.manifest.inputs.clone();
    run.end(inputs)?;
    Ok(Ended::Done(Box::new(run)))
}

/// Whether the store still has the shock that a broken-off run was computed for: by now somebody can have put another one there
/// under the same id.
fn still_kept(run: &Run, e: &Engine, id: &ShockId) -> Result<bool, Failure> {
    let Some(gate) = run.read::<Value>(SHOCK)? else { return Ok(false) };
    let kept: Option<PolicyShock> = e.store.get(SHOCKS, id.as_str())?;
    Ok(kept.is_some_and(|s| serde_json::to_value(s).is_ok_and(|s| s == gate["shock"])))
}

fn read<T: DeserializeOwned>(json: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(json).map_err(|e| Failure(e.to_string()))
}

struct Chain<'e, 'j> {
    engine: &'e mut Engine,
    run: Run,
    adviser: Option<Adviser<'e>>,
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
        // An agent gets a longer list to choose from.
        let watch = if self.adviser.is_some() { wish.watch.max(advise::LIST) } else { wish.watch };
        let model = |mode: &str| {
            let mut q = json!({"shock_id": id, "mode": mode, "dampened": false, "watch": watch});
            with_table(&mut q, &wish.table);
            q
        };
        let demand = self.step(DEMAND, "run_icio_contagion", model("demand"), "computing who sells less")?;
        self.step(SUPPLY, "run_icio_contagion", model("supply"), "computing who lacks the goods")?;
        let demand: Maybe<ContagionReport> = parsed(demand)?;
        let traced = match &demand {
            Maybe::Known(r) => {
                let items = match &mut self.adviser {
                    Some(a) => {
                        let codes: Vec<_> = r.watchlist.iter().map(|w| (w.hs_code, w.hs_revision)).collect();
                        a.choose(&shock, r, wish.watch, &Goods::of(&self.engine.store, &codes)?)?
                    }
                    None => r.watchlist.clone(),
                };
                let doing = searching(self.engine, &shock, &items, wish.period);
                self.step(TRACE, "trace_flows", search(id, &items, wish.period), &doing)?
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
                    let why = format!("it needs the share that went around, and that is not known: {}", why.unknown);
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
    use crate::demo;
    use crate::engine::tests::{made_up_engine, with_job};

    #[test]
    fn a_period_before_the_measure_is_refused_before_the_work() {
        let d = tempfile::tempdir().unwrap();
        let runs = d.path().join("runs");
        let mut e = made_up_engine(d.path());
        let proposal = with_job(|job| demo::proposal(&mut e, job)).unwrap();
        let wish = Wish { period: Some("2025-06..2025-12".parse().unwrap()), ..Wish::default() };
        let ended = with_job(|job| run(&mut e, &runs, &proposal, &wish, None, &|_| {}, job));
        let why = ended.err().expect("the measure began in July").0;
        assert_eq!(why, "the period 2025-06..2025-12 begins before July 2025, the first whole month with the measure");
        assert!(!runs.exists(), "there is no run");
    }

    fn done(e: &mut Engine, runs: &Path, proposal: &Value, wish: &Wish) -> Run {
        match with_job(|job| run(e, runs, proposal, wish, None, &|_| {}, job)).unwrap() {
            Ended::Done(r) => *r,
            Ended::Refused(why) => panic!("{why}"),
        }
    }

    fn expected() -> Value {
        serde_json::from_str(dragonfly_core::world::EXPECTED).unwrap()
    }

    fn number(v: &Value) -> f64 {
        let text = v.as_str().unwrap_or_else(|| panic!("{v} is no number"));
        let (a, b) = text.split_once('/').unwrap_or((text, "1"));
        a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap()
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * b.abs().max(1e-3)
    }

    /// Compares a report of the program with what `make.py` has worked out: `story` holds the three cases, and the way to a
    /// number inside of each goes through `path`, with the name of the industry at its end.
    fn compare(r: &ContagionReport, mode: &str, story: &Value) {
        let of = |case: &str, path: &str, cell: &str| number(&story[case][mode].pointer(path).unwrap()[cell]);
        let whole = |path: &str| {
            let sum = |case: &str| {
                let cells = story[case][mode].pointer(path).unwrap().as_object().unwrap();
                cells.values().map(number).sum::<f64>()
            };
            [sum("most"), sum("likely"), sum("least")]
        };
        let same = |r: &Range, right: [f64; 3]| [r.low, r.central, r.high].iter().zip(right).all(|(a, b)| near(*a, b));
        assert!(same(&r.total.output_delta, whole("/orders/all")), "{mode}: {:?}", r.total);
        assert!(same(&r.total.without_double_counting, whole("/once")), "{mode}: {:?}", r.total);
        let cells = story["likely"][mode]["once"].as_object().unwrap();
        for cell in cells.keys() {
            let three = |path: &str| ["most", "likely", "least"].map(|case| of(case, path, cell));
            let there = r.ranking.iter().find(|i| format!("{}_{}", i.economy, i.sector) == *cell);
            let Some(i) = there else {
                assert_eq!(three("/orders/all"), [0.0; 3], "{mode}: {cell} is missing");
                continue;
            };
            let o = &i.orders;
            for (what, got, path) in [
                ("first", &o.first, "/orders/first"),
                ("second", &o.second, "/orders/second"),
                ("later", &o.later, "/orders/rest"),
                ("all", &i.total_output_delta, "/orders/all"),
                ("once", &i.without_double_counting, "/once"),
            ] {
                assert!(same(got, three(path)), "{mode}, {cell}, {what}: {got:?}, and not {:?}", three(path));
            }
        }
    }

    #[test]
    fn the_whole_story_in_the_made_up_world() {
        let d = tempfile::tempdir().unwrap();
        let runs = d.path().join("runs");
        let mut e = made_up_engine(d.path());
        let wish = Wish::default();
        // Stage 1: the measure as its notice bears it out. The run gives it to the check of the evidence, as any other.
        let proposal = with_job(|job| demo::proposal(&mut e, job)).unwrap();
        let r = done(&mut e, &runs, &proposal, &wish);
        let expected = expected();
        let story = &expected["story"];

        // Stage 2: what the tariff takes away, and how that spreads in both directions.
        for (step, mode) in [(DEMAND, "demand"), (SUPPLY, "supply")] {
            let c: ContagionReport = r.read(step).unwrap().unwrap();
            compare(&c, mode, story);
            let codes: Vec<String> = c.watchlist.iter().map(|w| w.hs_code.to_string()).collect();
            assert_eq!(codes, ["854231", "854232"], "the larger trade first");
            for t in &c.trade {
                let part = |case: &str| -100.0 * number(&story[case]["lost_parts"][t.hs_code.as_str()]);
                let got = t.change_pct.known().unwrap();
                let right = [part("most"), part("likely"), part("least")];
                assert!(
                    [got.low, got.central, got.high].iter().zip(right).all(|(a, b)| near(*a, b)),
                    "{t:?}, {right:?}"
                );
            }
            assert!(!c.prices.is_empty(), "a duty makes things dearer");
            for p in &c.prices {
                let cell = format!("{}_{}", p.economy, p.sector);
                // The larger the loss, the less of the dear goods is left to buy, so the cases need not be in this order.
                let mut right =
                    ["least", "likely", "most"].map(|k| 100.0 * number(&story[k]["dearer_products"][&cell]));
                assert!(near(p.pct.central, right[1]), "{p:?}, {right:?}");
                right.sort_by(f64::total_cmp);
                assert!(near(p.pct.low, right[0]) && near(p.pct.high, right[2]), "{p:?}, {right:?}");
            }
        }

        // Stage 3: the chips go through NIU, the memories do not go anywhere.
        let traced: Traced = r.read(TRACE).unwrap().unwrap();
        let absorbed = traced.absorption_range.known().copied().unwrap();
        assert!(near(absorbed.central, number(&story["absorbed"])), "{absorbed:?}");
        assert!(near(*traced.absorption_ratio.known().unwrap(), 4.0 / 13.0));
        for s in &traced.searches {
            let right = &expected["trade"][s.hs_code.as_str()]["2026-01..2026-06"];
            assert_eq!(s.judged.to_string(), "2026-01..2026-06");
            assert!(
                near(s.direct.before_usd - s.direct.after_usd, 1000.0 * number(&right["drop_kusd"])),
                "{:?}",
                s.direct
            );
            let through: Vec<(&str, dragonfly_core::Strength)> =
                s.alerts.iter().filter_map(|a| a.intermediary_country.map(|c| (c.iso3(), a.strength))).collect();
            if s.hs_code.as_str() == "854231" {
                assert!(through.iter().all(|t| *t == ("NIU", dragonfly_core::Strength::Strong)), "{through:?}");
                assert!(near(*s.rerouting_absorption_ratio.known().unwrap(), number(&expected["absorption"])));
                let gap = s.alerts.iter().find(|a| a.kind == dragonfly_core::AlertKind::MirrorGap).expect("a gap");
                assert!(gap.mirror_gap_usd.known().is_some_and(|g| g.low > 0.0), "{gap:?}");
            } else {
                assert!(through.is_empty(), "{through:?}");
                assert_eq!(s.rerouting_absorption_ratio.known(), Some(&0.0));
            }
        }

        // Back to stage 2: what is left of the loss after the ways around.
        for (step, mode) in [(FEEDBACK, "demand"), (FEEDBACK_SUPPLY, "supply")] {
            let f: Feedback = r.read(step).unwrap().unwrap();
            assert_eq!(f.absorption_ratio, absorbed);
            compare(&f.report, mode, story);
            for i in &f.report.ranking {
                let cell = format!("{}_{}", i.economy, i.sector);
                let left = i.dampened.known().unwrap();
                let right = &story["after"][mode];
                assert!(
                    near(left.total_output_delta.central, number(&right["orders"]["all"][&cell])),
                    "{cell}: {left:?}"
                );
                assert!(near(left.without_double_counting.central, number(&right["once"][&cell])), "{cell}: {left:?}");
                // The first way is in proportion to the loss. The least loss goes with the most that came back.
                let part = |loss: f64, back: f64| loss * (1.0 - back);
                assert!(near(left.total_output_delta.low, part(i.total_output_delta.low, absorbed.low)), "{cell}");
                assert!(near(left.total_output_delta.high, part(i.total_output_delta.high, absorbed.high)), "{cell}");
            }
            let left = f.after.output_delta.central / f.before.output_delta.central;
            assert!(near(left, 9.0 / 13.0), "{left}");
        }

        // The brief names what it rests on: the notice, and the people behind the news.
        let notice = &r.manifest.inputs.iter().find(|p| p.url.contains("2025-99001")).expect("the notice is a source");
        let shock: Verdict = r.read(SHOCK).unwrap().unwrap();
        assert_eq!(notice.sha256, shock.shock.unwrap().evidence[0].sha256());
        let text = |f: &brief::Findings| format!("{:?}", f.in_short());
        let mut found = brief::Findings::of(&r).unwrap();
        let md = String::from_utf8(r.file(brief::BRIEF).unwrap().unwrap()).unwrap();
        assert!(
            md.contains("[The GDELT Project]") && md.contains("articles in English from 25 May 2025 to 25 June 2025"),
            "{md}"
        );
        assert!(text(&found).contains("Without what came back, the loss is "), "{}", text(&found));
        // A share from nothing to all is no finding, and neither is what would be left then.
        let mut wide = traced.clone();
        wide.absorption_range = Maybe::Known(dragonfly_core::Range { low: 0.0, central: 0.0, high: 1.0 });
        found.traced = Maybe::Known(wide);
        let said = text(&found);
        assert!(said.contains("cannot be told") && !said.contains("Without what came back"), "{said}");

        // The same from the stored documents alone.
        let again =
            with_job(|job| crate::replay::replay(&r, &e.store, &mut |s, step| Engine::again(s, step, job))).unwrap();
        assert!(again.same(), "{again:?}");
        if let Some(to) = std::env::var_os("DRAGONFLY_SHOW") {
            for p in brief::paths(&r) {
                let name = format!("whole-{}", p.file_name().unwrap().display());
                std::fs::copy(&p, Path::new(&to).join(name)).unwrap();
            }
        }
    }
}
