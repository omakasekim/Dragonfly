//! The commands in which an agent has a say.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use dragonfly_core::{Failure, now};
use serde_json::json;

use super::out::{Ticker, print_json, say, show};
use super::{Here, NO, chain};
use crate::doc::{self, Block, t};
use crate::engine::Engine;
use crate::flow::Wish;
use crate::look::{self, End, Limits, Question};
use crate::mcp::Job;
use crate::talk::{Answers, Outline, Program, Talk, outline};
use crate::{agents, text};

/// The text about a search that has proven nothing.
pub const RESULT: &str = "RESULT.md";
/// How the names of the folders of searches begin. No shock is called like this: the ids have no capital letters.
const SEARCH: &str = "search_";

/// The program that the user has named, with what it must not write into. Says so if nothing keeps it from that.
pub fn program<'a>(here: &Here, name: Option<&str>, stop: &'a AtomicBool) -> Result<Program<'a>, Failure> {
    let agent = agents::find(&here.data, name)?;
    // They have to be there before anybody can be kept out of them.
    std::fs::create_dir_all(&here.runs).map_err(|e| Failure(format!("{}: {e}", here.runs.display())))?;
    if let Err(why) = agent.protection() {
        say(&format!("nothing keeps the program of {} from writing into the store: {why}", agent.name));
    }
    Ok(Program { agent, folders: vec![here.data.clone(), here.runs.clone()], stop })
}

/// All searches in the folder of the runs with their names, the last one first.
pub fn searches(runs: &Path) -> Vec<(String, Outline)> {
    let there = std::fs::read_dir(runs).into_iter().flatten().flatten();
    let names = there.filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.starts_with(SEARCH));
    let mut out: Vec<_> = names.filter_map(|n| Some((n.clone(), outline(&runs.join(n))?))).collect();
    out.sort_by(|a, b| (b.1.begun, &b.0).cmp(&(a.1.begun, &a.0)));
    out
}

/// The text of a search. `None` if this is no search, or if it has not ended with a text.
pub fn result(runs: &Path, name: &str) -> Result<Option<String>, Failure> {
    let file = runs.join(name).join(RESULT);
    if !name.starts_with(SEARCH) || !file.is_file() {
        return Ok(None);
    }
    Ok(Some(String::from_utf8_lossy(&text::read(&file, 16 << 20)?).into_owned()))
}

/// The folder of a search for the same that was broken off, or a new one.
fn folder(runs: &Path, about: &serde_json::Value, agent: &str, question: &Question) -> PathBuf {
    let same = |o: &Outline| o.ended.is_none() && o.about == *about && o.agent == agent;
    if let Some((last, _)) = searches(runs).into_iter().find(|(_, o)| same(o)) {
        return runs.join(last);
    }
    let when = now().strftime("%Y%m%dT%H%M%SZ");
    let name = format!("{SEARCH}{when}_{}_{}", question.country_a, question.country_b);
    (1..)
        .map(|n| runs.join(if n == 1 { name.clone() } else { format!("{name}_{n}") }))
        .find(|p| !p.exists())
        .unwrap_or_else(|| runs.join(name.clone()))
}

/// Looks for the measure behind what the news say about two countries, and if one is proven, follows it to the end.
pub fn investigate(
    here: &Here,
    question: &Question,
    limits: &Limits,
    name: Option<&str>,
    wish: &Wish,
) -> Result<u8, Failure> {
    let (ticker, never) = (Ticker::new(), AtomicBool::new(false));
    let program = program(here, name, &never)?;
    let mut e = here.engine(&format!("agent {}", program.name()))?;
    let tell = |what: &str| ticker.tell(what);
    let job = Job::new(&never, &tell);
    let told = |step: &str| {
        ticker.clear();
        say(step);
    };
    let about = json!({"question": question});
    let folder = folder(&here.runs, &about, program.name(), question);
    let talk = Talk::open(&folder, &about, &program, &told)?;
    let mut talk = talk.ok_or_else(|| Failure(format!("{} belongs to another search", folder.display())))?;
    say(&format!("everything that is asked and answered stands in {}", folder.display()));
    let looked = look::look(&mut talk, &mut e, question, limits, &told, &job)?;
    ticker.clear();
    if let End::Accepted(shock) = &looked.end {
        let proposal = serde_json::to_value(shock).map_err(|e| Failure(e.to_string()))?;
        let code = chain::all_of_it(here, &mut e, &proposal, wish, Some(&program))?;
        talk.end(true, shock.shock_id.as_str())?;
        return Ok(code);
    }
    let blocks = looked.blocks(program.name());
    let file = folder.join(RESULT);
    text::write(&file, doc::markdown(&looked.headline(), &blocks).as_bytes())?;
    if !looked.end.is_a_pause() {
        talk.end(false, &serde_json::to_string(&looked.end).map_err(|e| Failure(e.to_string()))?)?;
    }
    if here.json {
        print_json(&looked);
    } else {
        let mut all = vec![Block::Heading(looked.headline())];
        all.extend(blocks);
        all.push(Block::Paragraph(t(format!("Written to {}", file.display()))));
        show(&all);
    }
    Ok(NO)
}

/// An engine for a run in which an agent has a say, or for one without.
pub fn engine(here: &Here, agent: Option<&Program>) -> Result<Engine, Failure> {
    match agent {
        Some(a) => here.engine(&format!("agent {}", a.name())),
        None => here.engine("user"),
    }
}
