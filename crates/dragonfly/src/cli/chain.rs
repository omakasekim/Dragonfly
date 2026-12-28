//! The commands that follow a shock: from the evidence to the brief.

use std::path::Path;
use std::sync::atomic::AtomicBool;

use dragonfly_core::{ContagionReport, Failure, Maybe, PolicyShock, ShockId, Store};
use dragonfly_model::report::Feedback;
use dragonfly_trace::trace::{Corridor, Discrepancy, Traced};
use serde_json::{Value, json};

use super::out::{self, Ticker, print, print_json, say, show, with_ticker};
use super::{Here, NO, YES, agent, find, views};
use crate::brief::{self, Findings};
use crate::doc::{Block, t};
use crate::engine::{Answer, Engine};
use crate::facts::Facts;
use crate::flow::{self, Ended, Wish};
use crate::goods::Goods;
use crate::mcp::Job;
use crate::runs::Run;
use crate::talk::Answers;
use crate::tools::{self, SHOCKS, Table};
use crate::{demo, story, words};

/// What the user names: a measure that `dragonfly find` has shown, a file, or `-`. An id can be no path, because it has neither
/// a point nor a slash; if there is a file of that name, the id wins.
fn from(store: &Store, what: &str) -> Result<Value, Failure> {
    if what == "-" {
        return out::stdin();
    }
    let id = what.parse::<ShockId>().ok();
    if let Some(s) = id.as_ref().map(|id| find::offer(store, id)).transpose()?.flatten() {
        return flow::proposal(&s);
    }
    match id {
        Some(id) if !Path::new(what).is_file() => Err(Failure(match tools::shock(store, &id) {
            Ok(_) => format!("{id} was accepted before: dragonfly run {id} goes on from there"),
            Err(why) => why,
        })),
        _ => out::file(Path::new(what)),
    }
}

pub fn shock(here: &Here, what: &str) -> Result<u8, Failure> {
    let mut e = here.engine("user")?;
    let proposed = from(&e.store, what)?;
    let answer = with_ticker(|job| e.call("emit_policy_shock", proposed, job))?;
    let v = answer.value();
    if here.json {
        print(&String::from_utf8_lossy(&answer.json));
    } else {
        show(&views::judged(&v));
    }
    Ok(if v["shock"].is_null() { NO } else { YES })
}

pub fn shocks(here: &Here) -> Result<u8, Failure> {
    let store = here.store()?;
    let all: Vec<PolicyShock> =
        store.ids(SHOCKS)?.iter().filter_map(|id| store.get(SHOCKS, id).transpose()).collect::<Result<_, _>>()?;
    if here.json {
        print_json(&all);
    } else {
        show(&views::shocks(&all));
    }
    Ok(YES)
}

/// The names of the goods of a report.
fn goods(store: &Store, r: &ContagionReport) -> Result<Goods, Failure> {
    let trade = r.trade.iter().map(|t| (t.hs_code, t.hs_revision));
    Goods::of(store, &trade.chain(r.watchlist.iter().map(|w| (w.hs_code, w.hs_revision))).collect::<Vec<_>>())
}

pub fn simulate(here: &Here, mut q: Value, table: Table) -> Result<u8, Failure> {
    flow::with_table(&mut q, &table);
    let mut e = here.engine("user")?;
    let answer = with_ticker(|job| e.call("run_icio_contagion", q, job))?;
    if here.json {
        print(&String::from_utf8_lossy(&answer.json));
        return Ok(YES);
    }
    let r: ContagionReport = answer.read()?;
    let shock = tools::shock(&e.store, &r.shock_id)?;
    let (mut facts, goods) = (Facts::default(), goods(&e.store, &r)?);
    story::report_facts(&mut facts, r.mode.as_str(), &r, ("", &answer.value()));
    let mut b = vec![Block::Paragraph(t(format!("{}.", words::headline(&shock))))];
    b.extend(story::conditions(&shock));
    b.extend(match r.mode {
        dragonfly_core::Mode::Demand => story::demand(&r, &facts, &goods),
        dragonfly_core::Mode::Supply => story::supply(&r, &facts),
    });
    b.extend(story::dampened(&r));
    b.extend(story::prices(&r));
    b.extend(story::markets(&r));
    b.extend(story::unknowns(&[("", r.notes.iter().map(String::as_str).collect())]));
    show(&b);
    Ok(YES)
}

pub fn trace(here: &Here, id: &ShockId, wish: &Wish) -> Result<u8, Failure> {
    let mut e = here.engine("user")?;
    let shock = tools::shock(&e.store, id)?;
    flow::check_period(&shock, wish.period)?;
    let mut q = json!({"shock_id": id, "mode": "demand", "watch": wish.watch});
    flow::with_table(&mut q, &wish.table);
    let r: ContagionReport = with_ticker(|job| e.call("run_icio_contagion", q, job))?.read()?;
    say(&flow::searching(&e, &shock, &r.watchlist, wish.period));
    let q = flow::search(id, &r.watchlist, wish.period);
    let answer = with_ticker(|job| e.step("trace_flows", q, job))?;
    let traced: Traced = answer.read()?;
    // What was measured goes back to stage 2 at once.
    let mut left = None;
    if let Maybe::Known(ratio) = &traced.absorption_ratio {
        let mut q = json!({"shock_id": id, "absorption_ratio": ratio});
        flow::with_table(&mut q, &wish.table);
        left = Some(with_ticker(|job| e.call("update_elasticity_feedback", q, job))?);
    }
    if here.json {
        print_json(&json!({"trace": answer.value(), "feedback": left.map(|l| l.value())}));
        return Ok(YES);
    }
    let (mut facts, goods) = (Facts::default(), goods(&e.store, &r)?);
    story::trace_facts(&mut facts, &traced, ("", &answer.value()));
    let mut b = story::conditions(&shock);
    b.extend(story::traced(&traced, &facts, &goods));
    if let Some(l) = left {
        let f: Feedback = l.read()?;
        story::report_facts(&mut facts, "demand", &f.report, ("", &l.value()["report"]));
        story::feedback_facts(&mut facts, "demand", &f, ("", &l.value()));
        b.extend(story::feedback(Some(&f), None, &facts));
    }
    let notes = traced.notes.iter().chain(traced.searches.iter().flat_map(|s| &s.notes));
    b.extend(story::unknowns(&[("", notes.map(String::as_str).collect())]));
    show(&b);
    Ok(YES)
}

/// Calls a tool of stage 3 and shows its answer.
fn ask(
    here: &Here,
    tool: &str,
    q: Value,
    show_it: impl Fn(&Engine, &Answer) -> Result<Vec<Block>, Failure>,
) -> Result<u8, Failure> {
    let mut e = here.engine("user")?;
    let answer = with_ticker(|job| e.call(tool, q, job))?;
    if here.json {
        print(&String::from_utf8_lossy(&answer.json));
    } else {
        show(&show_it(&e, &answer)?);
    }
    Ok(YES)
}

pub fn corridor(here: &Here, q: Value) -> Result<u8, Failure> {
    ask(here, "fetch_comtrade_corridor", q, |e, a| {
        let c: Corridor = a.read()?;
        let mut b = story::corridor(&c, &Goods::of(&e.store, &[(c.hs_code, c.hs_revision)])?);
        b.extend(story::unknowns(&[("", c.notes.iter().map(String::as_str).collect())]));
        Ok(b)
    })
}

pub fn mirror(here: &Here, q: Value) -> Result<u8, Failure> {
    ask(here, "detect_mirror_discrepancy", q, |e, a| {
        let d: Discrepancy = a.read()?;
        let mut b = story::discrepancy(&d, &Goods::of(&e.store, &[(d.hs_code, d.hs_revision)])?);
        b.extend(story::unknowns(&[("", d.notes.iter().map(String::as_str).collect())]));
        Ok(b)
    })
}

pub fn run(here: &Here, what: &str, wish: &Wish, agent: Option<&str>) -> Result<u8, Failure> {
    let never = AtomicBool::new(false);
    let program = agent.map(|name| agent::program(here, Some(name).filter(|n| !n.is_empty()), &never)).transpose()?;
    let mut e = agent::engine(here, program.as_ref())?;
    let known = what.parse::<ShockId>().ok().and_then(|id| tools::shock(&e.store, &id).ok());
    let proposed = match known {
        Some(s) => flow::proposal(&s)?,
        None => from(&e.store, what)?,
    };
    all_of_it(here, &mut e, &proposed, wish, program.as_ref().map(|p| p as &dyn Answers))
}

/// The whole chain in the made-up world.
pub fn demo(here: &Here) -> Result<u8, Failure> {
    let here =
        Here { data: here.data.clone(), runs: here.runs.clone(), offline: false, made_up: true, json: here.json };
    say("This happens in a made-up world: the countries exist, but not this measure and not these numbers.");
    let mut e = here.engine("user")?;
    let proposed = with_ticker(|job| demo::proposal(&mut e, job))?;
    all_of_it(&here, &mut e, &proposed, &Wish::default(), None)
}

/// Follows a proposed shock to the end and shows what came of it.
pub fn all_of_it(
    here: &Here,
    e: &mut Engine,
    proposed: &Value,
    wish: &Wish,
    agent: Option<&dyn Answers>,
) -> Result<u8, Failure> {
    let (ticker, never) = (Ticker::new(), AtomicBool::new(false));
    let tell = |what: &str| ticker.tell(what);
    let job = Job::new(&never, &tell);
    let last = std::cell::RefCell::new(String::new());
    let told = |step: &str| {
        // Two steps in a row can do the same for two days, or for both directions.
        if last.replace(step.into()) != step {
            ticker.clear();
            say(step);
        }
    };
    let ended = flow::run(e, &here.runs, proposed, wish, agent, &told, &job)?;
    ticker.clear();
    let run = match ended {
        Ended::Refused(why) => {
            if here.json {
                print_json(&why)
            } else {
                show(&views::judged(&why))
            }
            return Ok(NO);
        }
        Ended::Done(run) => run,
    };
    if here.json {
        print_json(&run.manifest);
        return Ok(YES);
    }
    let found = Findings::of(&run)?;
    let mut b = vec![Block::Heading(words::headline(&found.shock))];
    b.extend(story::conditions(&found.shock));
    b.push(Block::List(found.in_short()));
    let [md, html] = brief::paths(&run);
    b.push(Block::Paragraph(t(format!("The whole story: {} and {}", md.display(), html.display()))));
    b.push(Block::Paragraph(t(format!(
        "dragonfly replay {} computes it again and compares every byte.",
        found.shock.shock_id
    ))));
    show(&b);
    Ok(YES)
}

pub fn report(here: &Here, name: &str) -> Result<u8, Failure> {
    let mut run = Run::open(&here.runs, name)?;
    let made_up = demo::folder(&here.data, &run.manifest.dragonfly).join("data");
    let store = if run.manifest.made_up { Store::open_scratch(&made_up)? } else { here.store()? };
    let found = brief::write(&mut run, &store)?;
    if here.json {
        print_json(&found.facts.all());
        return Ok(YES);
    }
    let mut b = vec![Block::Heading(words::headline(&found.shock))];
    b.extend(found.blocks(&run));
    show(&b);
    let [md, html] = brief::paths(&run);
    say(&format!("written: {} and {}", md.display(), html.display()));
    Ok(YES)
}
