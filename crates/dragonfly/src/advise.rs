//! What an agent adds to a run: where else to look for ways around, and what the numbers mean.
//!
//! It can add and not take away. What the program searches for by itself is searched for in any case, what the agent names
//! beside it is put to the same tests, and its sentences have to pass [`crate::prose`], which lets in no number and no name
//! of its own. If it gives nothing that can be used, the run is complete without it and says so.

use std::collections::BTreeSet;

use dragonfly_core::{
    ContagionReport, ContentHash, Country, Failure, Hs6, Impact, Maybe, PolicyShock, Range, WatchItem,
};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::doc::{Block, Span, Table, Text, t};
use crate::facts::{Fact, Facts};
use crate::format::{maybe, money, number, percent};
use crate::goods::Goods;
use crate::prose::{self, Known, NUMBERS_AT_ONCE, WORDS};
use crate::runs::Run;
use crate::talk::{Answers, Talk, fenced, object};
use crate::text::{and, count, line};
use crate::words::{self, the};

/// The file of a run with the part of the agent, and the folder with everything that was asked and answered.
pub const FILE: &str = "agent.json";
const FOLDER: &str = "agent";

/// So many goods the model lists for an agent to choose from.
pub const LIST: usize = 20;
/// So many of them it may add to those that are searched for in any case. Each takes UN Comtrade some minutes.
const MORE: usize = 2;
/// So many countries it may name for one good beside those that the model names. All others are tested, too.
const THROUGH: usize = 3;
const PARAGRAPHS: usize = 3;
const FURTHER: usize = 3;
/// So often it may answer one question, until something can be used.
const TRIES: u32 = 4;
/// Of a prompt, in bytes. Linux takes at most 128 KiB in one argument of a program.
const MOST_PROMPT: usize = 100_000;

/// What the agent has given, as it is kept with the run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Part {
    /// The name that the user has given to it.
    pub agent: String,
    pub also: Vec<Also>,
    /// Numbers stand in them as `{{name}}`.
    pub paragraphs: Vec<String>,
    pub further: Vec<Further>,
    /// What it should have given and has not, with the reason.
    pub missing: Vec<String>,
    pub asked: u32,
    /// The hash of the last line of the journal, which stands for all that was asked and answered.
    pub journal: ContentHash,
}

/// What was searched for because the agent wanted it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Also {
    pub hs_code: Hs6,
    pub origin: Country,
    pub destination: Country,
    /// Without the agent this good would not have been searched for at all.
    pub added: bool,
    pub through: Vec<Country>,
}

/// An industry that is hit by the later steps of the chain more than by the first one, and what the agent says about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Further {
    /// Such as `demand.TWN_C26`.
    pub industry: String,
    pub text: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    watch: Vec<Line>,
    /// It stands in the journal, and nothing depends on it.
    #[serde(default, rename = "why")]
    _why: IgnoredAny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Line {
    line: usize,
    #[serde(default)]
    through: Vec<Country>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    paragraphs: Vec<String>,
    #[serde(default)]
    further: Vec<Further>,
}

pub struct Adviser<'a> {
    talk: Talk<'a>,
    told: &'a dyn Fn(&str),
    also: Vec<Also>,
    missing: Vec<String>,
}

impl<'a> Adviser<'a> {
    /// Begins to ask an agent about a run, or goes on with it if the run was broken off.
    pub fn of(run: &Run, agent: &'a dyn Answers, told: &'a dyn Fn(&str)) -> Result<Adviser<'a>, Failure> {
        let about = json!({"run": run.manifest.shock_id, "begun": run.manifest.begun});
        let folder = run.path.join(FOLDER);
        let talk = Talk::open(&folder, &about, agent, told)?;
        let talk = talk.ok_or_else(|| Failure(format!("{} belongs to another run", folder.display())))?;
        Ok(Adviser { talk, told, also: vec![], missing: vec![] })
    }

    /// Asks until an answer can be used, and at most [`TRIES`] times. `None`: there is none, and the reason stands in `missing`.
    fn ask<T>(
        &mut self,
        what: &str,
        prompt: &str,
        key: &str,
        read: impl Fn(Value) -> Result<T, Vec<String>>,
    ) -> Result<Option<T>, Failure> {
        let mut last = vec![];
        for _ in 0..TRIES {
            let mut prompt = prompt.to_string();
            if !last.is_empty() {
                let all: Vec<String> = last.iter().map(|w: &String| format!("- {}\n", line(w, 600))).collect();
                prompt.push_str(&format!(
                    "\n# Your last answer was sent back\n\n{}\nAnswer anew, whole, as one JSON object.\n",
                    all.concat()
                ));
            }
            (self.told)(&format!("asking {} {what}", self.talk.name()));
            let answer = match self.talk.ask(&prompt)? {
                Ok(a) => a,
                Err(why) => {
                    self.missing.push(format!("it gave no answer when it was asked {what}: {}", line(&why, 300)));
                    return Ok(None);
                }
            };
            match object(&answer, &[key]).map_err(|e| vec![e]).and_then(|o| read(Value::Object(o))) {
                Ok(v) => return Ok(Some(v)),
                Err(why) => {
                    self.talk.send_back(&why)?;
                    last = why;
                }
            }
        }
        let first = last.first().map_or("", String::as_str);
        self.missing.push(format!(
            "none of {} could be used when it was asked {what}. What was wrong with the last one: {}",
            count(TRIES as usize, "answer"),
            line(first, 300)
        ));
        Ok(None)
    }

    /// The goods to search for: the first ones of the list, and those that the agent wants beside them.
    pub fn choose(
        &mut self,
        shock: &PolicyShock,
        r: &ContagionReport,
        first: usize,
        goods: &Goods,
    ) -> Result<Vec<WatchItem>, Failure> {
        let mut items: Vec<WatchItem> = r.watchlist.iter().take(first).cloned().collect();
        if r.watchlist.len() <= first {
            return Ok(items);
        }
        let list = &r.watchlist;
        let prompt = choice(shock, r, first, goods);
        let choice = self.ask("where else to look", &prompt, "watch", |v| {
            let c: Choice = parse(v)?;
            let mut wrong = vec![];
            let mut seen = BTreeSet::new();
            for l in &c.watch {
                let Some(item) = l.line.checked_sub(1).and_then(|i| list.get(i)) else {
                    wrong.push(format!("there is no line {}, only 1 to {}", l.line, list.len()));
                    continue;
                };
                if !seen.insert(l.line) {
                    wrong.push(format!("line {} is there twice", l.line));
                }
                if l.through.len() > THROUGH {
                    wrong.push(format!("line {}: at most {} in through", l.line, count(THROUGH, "more country")));
                }
                if l.through.contains(&item.origin) || l.through.contains(&item.destination) {
                    wrong.push(format!("line {}: the goods come from there or go there anyway", l.line));
                }
            }
            if c.watch.iter().filter(|l| l.line > first).count() > MORE {
                wrong.push(format!("at most {MORE} lines beside the first {first}"));
            }
            if wrong.is_empty() { Ok(c) } else { Err(wrong) }
        })?;
        let mut chosen = choice.map(|c| c.watch).unwrap_or_default();
        chosen.sort_by_key(|l| l.line);
        for l in chosen {
            let added = l.line > first;
            if added {
                items.push(list[l.line - 1].clone());
            }
            let Some(item) = (if added { items.last_mut() } else { items.get_mut(l.line - 1) }) else { continue };
            let known: BTreeSet<Country> = item.likely_intermediaries.iter().copied().collect();
            let new: BTreeSet<Country> = l.through.iter().copied().filter(|c| !known.contains(c)).collect();
            let through: Vec<Country> = new.into_iter().collect();
            item.likely_intermediaries.extend(&through);
            if added || !through.is_empty() {
                let (hs_code, origin, destination) = (item.hs_code, item.origin, item.destination);
                self.also.push(Also { hs_code, origin, destination, added, through });
            }
        }
        Ok(items)
    }

    /// The sentences of the agent about a run whose steps are all done. `brief` is what the program itself says about it.
    pub fn write(mut self, facts: &Facts, demand: Option<&ContagionReport>, brief: &str) -> Result<Part, Failure> {
        let known = Known::new(facts, [brief]);
        let deep = demand.map(further_down).unwrap_or_default();
        let prompt = question(facts, &deep, brief);
        let written = self.ask("what the numbers mean", &prompt, "paragraphs", |v| {
            let w: Written = parse(v)?;
            let mut wrong = vec![];
            if !(1..=PARAGRAPHS).contains(&w.paragraphs.len()) || w.further.len() > FURTHER {
                wrong.push(format!("1 to {PARAGRAPHS} paragraphs, and at most {FURTHER} in further"));
            }
            for (i, p) in w.paragraphs.iter().enumerate() {
                wrong.extend(
                    prose::read(p, &known).err().into_iter().flatten().map(|e| format!("paragraph {}: {e}", i + 1)),
                );
            }
            let mut seen = BTreeSet::new();
            for f in &w.further {
                let id = line(&f.industry, 80);
                if !deep.iter().any(|(i, _)| *i == f.industry) {
                    wrong.push(format!(
                        "further: {id:?} is not on the list of industries that are hit further down the chain"
                    ));
                    continue;
                }
                if !seen.insert(&f.industry) {
                    wrong.push(format!("further: {id} is there twice"));
                }
                if !f.text.contains(&format!("{{{{{}.", f.industry)) {
                    wrong.push(format!(
                        "further: the text on {id} has no number of this industry, such as {{{{{id}.output}}}}"
                    ));
                }
                wrong.extend(
                    prose::read(&f.text, &known).err().into_iter().flatten().map(|e| format!("further, {id}: {e}")),
                );
            }
            if wrong.is_empty() { Ok(w) } else { Err(wrong) }
        })?;
        let (paragraphs, further) = written.map(|w| (w.paragraphs, w.further)).unwrap_or_default();
        Ok(Part {
            agent: self.talk.name().into(),
            also: self.also,
            paragraphs,
            further,
            missing: self.missing,
            asked: self.talk.asked,
            journal: self.talk.head(),
        })
    }
}

fn parse<T: DeserializeOwned>(v: Value) -> Result<T, Vec<String>> {
    serde_json::from_value(v).map_err(|e| vec![line(&e.to_string(), 300)])
}

/// The industries of the ranking that lose more by the later steps than by the first one, with the name of their numbers.
fn further_down(r: &ContagionReport) -> Vec<(String, &Impact)> {
    let share = |v: &Maybe<Range>| v.known().map(|r| r.central.abs());
    let deep = |x: &&Impact| match (share(&x.direct_impact_pct), share(&x.indirect_impact_pct)) {
        (Some(first), Some(later)) => later > first,
        _ => false,
    };
    let id = |x: &Impact| format!("{}.{}_{}", r.mode.as_str(), x.economy, x.sector.code().replace('-', "_"));
    r.ranking.iter().take(crate::story::ROWS).filter(deep).map(|x| (id(x), x)).collect()
}

fn choice(shock: &PolicyShock, r: &ContagionReport, first: usize, goods: &Goods) -> String {
    let share = |v: &Maybe<Range>| maybe(v, |v| percent(v.central));
    let hit: Vec<String> = r
        .ranking
        .iter()
        .take(crate::story::ROWS)
        .map(|x| {
            format!(
                "- {}: {} of its output by the first step, {} by all further ones\n",
                words::who(&x.economy, &x.sector),
                share(&x.direct_impact_pct),
                share(&x.indirect_impact_pct)
            )
        })
        .collect();
    let lines: Vec<String> = r
        .watchlist
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let names: Vec<&str> = w.likely_intermediaries.iter().map(|c| c.iso3()).collect();
            format!(
                "{}. {} from {} to {}, {} in {}. Likely ways, by a formula: {}\n",
                i + 1,
                goods.called(w.hs_code),
                the(w.origin),
                the(w.destination),
                maybe(&w.direct_usd, |v| money(*v, "USD")),
                r.trade_year,
                if names.is_empty() { "none".into() } else { names.join(", ") },
            )
        })
        .collect();
    format!(
        "You help Dragonfly, a program that follows what a trade measure does. It computes everything itself. You choose where \
         else it is worth looking for ways around the measure.\n\n\
         # The measure\n\n{}.\n\n\
         # Whom the model finds hit\n\n{}\n\
         # The goods that could go another way\n\n{}\n\
         Dragonfly searches the trade statistics for the first {first} of these lines in any case, and puts every country in \
         the world to the test. You can add up to {MORE} further lines, because it does not see what makes a good special: that \
         it is small and easy to send, that few firms make it, that another good can be declared in its place. For each line, \
         also for the first ones, you can name up to {THROUGH} more countries that it should look at closely. Whether \
         anything went there the program finds out, and not you.\n\n\
         # How to answer\n\n\
         With exactly one JSON object, and nothing before or after it:\n\
         {{\"watch\": [{{\"line\": 5, \"through\": [\"VNM\", \"MEX\"]}}], \"why\": \"one sentence\"}}\n\
         Countries stand as three letters of ISO 3166. If the first lines are enough: {{\"watch\": [], \"why\": \"...\"}}\n",
        words::headline(shock),
        fenced(&hit.concat()),
        fenced(&lines.concat()),
    )
}

fn question(facts: &Facts, deep: &[(String, &Impact)], brief: &str) -> String {
    let numbers: Vec<String> =
        facts.all().iter().map(|f| format!("{{{{{}}}}} = {} ({})\n", f.id, f.text, line(&f.what, 200))).collect();
    let share = |v: &Maybe<Range>| maybe(v, |v| number(v.central, 3));
    let industries: Vec<String> = deep
        .iter()
        .map(|(id, x)| {
            format!(
                "- {id}: {}, {} % of its output by the first step, {} % by all further ones\n",
                words::who(&x.economy, &x.sector),
                share(&x.direct_impact_pct),
                share(&x.indirect_impact_pct)
            )
        })
        .collect();
    let (further, industries) = if deep.is_empty() {
        (
            "Leave further empty: no industry is hit by the later steps more than by the first one.".to_string(),
            String::new(),
        )
    } else {
        (
            format!(
                "In further you take up to {FURTHER} of the industries below that hardly anybody would think of: they lose \
                 less by what they sell than by what others no longer buy from them. Say how the loss gets there. Each text \
                 has at least one number of its industry."
            ),
            format!("# Industries that are hit further down the chain\n\n{}\n", fenced(&industries.concat())),
        )
    };
    let head = format!(
        "You write for Dragonfly, a program that follows what a trade measure does. It has computed everything and written the \
         brief below. You add what the numbers mean, for somebody who reads the news, has never seen an input-output table, and \
         has two minutes.\n\n\
         # How to answer\n\n\
         With exactly one JSON object, and nothing before or after it:\n\
         {{\"paragraphs\": [\"...\"], \"further\": [{{\"industry\": \"demand.XXX_YYY\", \"text\": \"...\"}}]}}\n\n\
         1 to {PARAGRAPHS} paragraphs of 2 to 4 sentences: what is surprising, how the parts hang together, what one should \
         not read into the numbers. Do not repeat the brief. {further}\n\n\
         Write as you would tell it to a friend: who buys less from whom, who notices it next, and why. One thought in a \
         sentence, everyday words, and only the numbers that carry the thought. Not like this: the forward link exposure \
         embeds less domestic value added relative to gross output.\n\n\
         # What a program checks in every text\n\n\
         - Numbers stand only as {{{{name}}}}, with a name from the list below. The program puts the number there, with its unit \
         and its range. Write: The suppliers lose {{{{demand.total}}}} of output a year.\n\
         - A sentence has at most {WORDS} words and {NUMBERS_AT_ONCE} numbers, with a word between the two.\n\
         - Every text has at least one number. No digit, no number in words (three, half, twice, doubled), no percent, \
         no sign such as % or $, no date in words (in May, last year).\n\
         - A number is what it is. No unit after it. Not more than, over, nearly, up to, at least, another, minus or as much as \
         before it, and not or more after it. Say a year or a month only if the name of the number says so.\n\
         - Countries and industries stand as in the brief. No other names: no firms, no persons, no other countries, no sources.\n\
         - Plain English sentences without any markup, quotes from elsewhere, addresses or abbreviations with points.\n\
         - Nobody is accused: an unusual flow is no proof that anybody broke a law. No advice on investments.\n\
         - What the brief calls not known, you do not call small or absent.\n\
         If something is wrong, you get the text back with the reasons. After {TRIES} answers the brief goes out without you.\n\n\
         {industries}\
         # The numbers\n\n{}\n\n# The brief\n\n",
        fenced(&numbers.concat()),
    );
    let room = MOST_PROMPT.saturating_sub(head.len() + 8000);
    let mut end = brief.len().min(room);
    while !brief.is_char_boundary(end) {
        end -= 1;
    }
    let rest = if end < brief.len() { "\nThe rest of the brief is left out here, for want of room.\n" } else { "" };
    format!("{head}{}\n{rest}", fenced(&brief[..end]))
}

impl Part {
    /// The part of the brief that comes from the agent. `brief` is the rest of it: what does not pass the check beside that is
    /// left out, whoever has put it into the file.
    pub fn blocks(&self, facts: &Facts, brief: &str) -> Vec<Block> {
        let known = Known::new(facts, [brief]);
        let agent = line(&self.agent, 40);
        let (mut left_out, mut shown) = (0, Vec::<String>::new());
        let mut check = |raw: &str| -> Option<Text> {
            let read = prose::read(raw, &known).ok();
            left_out += usize::from(read.is_none());
            if read.is_some() {
                for id in prose::numbers_in(raw) {
                    if !shown.iter().any(|s| s == id) {
                        shown.push(id.into());
                    }
                }
            }
            read
        };
        let paragraphs: Vec<Text> = self.paragraphs.iter().filter_map(|p| check(p)).collect();
        let further: Vec<Text> = self
            .further
            .iter()
            .filter_map(|f| {
                let mut out = vec![Span::Strong(format!("{}. ", industry(&f.industry, facts)))];
                out.extend(check(&f.text)?);
                Some(out)
            })
            .collect();
        let mut out = vec![Block::Heading("What an agent makes of it".into())];
        if !(paragraphs.is_empty() && further.is_empty()) {
            out.push(Block::Note(t(format!(
                "A language model that the user calls {agent} has written this part, and no other. Dragonfly has put in every \
                 number and let in no name that the run does not have. Whether the sentences draw the right conclusions no \
                 program can check."
            ))));
        }
        out.extend(paragraphs.into_iter().map(Block::Paragraph));
        if !further.is_empty() {
            out.push(Block::Smaller("Further down the chain".into()));
            out.push(Block::List(further));
        }
        for a in &self.also {
            let way = format!("{} from {} to {}", a.hs_code, the(a.origin), the(a.destination));
            let through = and(&a.through.iter().map(|c| the(*c)).collect::<Vec<_>>());
            out.push(Block::Paragraph(t(match (a.added, a.through.is_empty()) {
                (true, true) => format!("At the wish of {agent}, the trade in {way} was searched as well."),
                (true, false) => {
                    format!("At the wish of {agent}, the trade in {way} was searched as well, with a closer look at {through}.")
                }
                (false, _) => format!("At the wish of {agent}, the search for {way} took a closer look at {through}."),
            })));
        }
        for why in &self.missing {
            out.push(Block::Paragraph(t(format!(
                "Something of {agent} is missing here: {}.",
                line(why, 700).trim_end_matches('.')
            ))));
        }
        if left_out > 0 {
            let n = count(left_out, "text");
            out.push(Block::Paragraph(t(format!("Left out: {n} of {agent} that did not pass the check."))));
        }
        let named: Vec<&Fact> = shown.iter().filter_map(|id| facts.get(id)).collect();
        if !named.is_empty() {
            // Whoever has written the sentences could have taken a number for something else.
            out.push(Block::Smaller("What Dragonfly calls the numbers in it".into()));
            out.push(Block::Table(Table {
                head: ["What it is", "Number"].map(String::from).to_vec(),
                rows: named.iter().map(|f| vec![words::capital(&f.what), f.text.clone()]).collect(),
                left: 1,
            }));
        }
        out
    }
}

/// What the numbers of an industry call it: `Taiwan: electronics`.
fn industry(id: &str, facts: &Facts) -> String {
    let what = facts.get(&format!("{id}.output")).map(|f| f.what.as_str());
    let name = what.and_then(|w| w.split_once(", ")).map_or(id, |(_, name)| name);
    words::capital(&line(name, 200))
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::engine::Engine;
    use crate::engine::tests::{made_up_engine, with_job};
    use crate::flow::{self, Ended, Wish};
    use crate::talk::outline;
    use crate::talk::tests::Script;
    use crate::{brief, demo};

    const WISH: Wish = Wish {
        table: crate::tools::Table { table: dragonfly_model::sources::Kind::Figaro, year: None },
        period: None,
        watch: 1,
    };

    fn proposal(e: &mut Engine) -> Value {
        with_job(|job| demo::proposal(e, job)).unwrap()
    }

    /// Goes through a run in the made-up world.
    fn run(e: &mut Engine, at: &Path, script: &Script) -> Result<Run, Failure> {
        let runs = at.join("runs");
        let proposal = match Run::open(&runs, "shk_2025_islands") {
            Ok(r) => r.manifest.asked["shock"].clone(),
            Err(_) => proposal(e),
        };
        match with_job(|job| flow::run(e, &runs, &proposal, &WISH, Some(script), &|_| {}, job))? {
            Ended::Done(r) => Ok(*r),
            Ended::Refused(why) => panic!("{why}"),
        }
    }

    fn text(r: &Run, file: &str) -> String {
        String::from_utf8(r.file(file).unwrap().unwrap()).unwrap()
    }

    const CHOICE: &str = r#"{"watch": [{"line": 2, "through": ["KIR"]}], "why": "memories are small"}"#;
    const WORDS: &str = r#"{"paragraphs": ["The duty costs the suppliers {{demand.total}} of output, and {{trace.absorption}} of the lost trade came back."],
        "further": []}"#;

    #[test]
    fn an_agent_adds_to_a_run() {
        let d = tempfile::tempdir().unwrap();
        let mut e = made_up_engine(d.path());
        let wrong = r#"{"paragraphs": ["The duty costs the suppliers 5 billion, {{demand.total}}."], "further": []}"#;
        let script = Script::new([CHOICE, "I think it is fine.", wrong, WORDS]);
        let r = run(&mut e, d.path(), &script).unwrap();
        // The first good is searched for in any case, the second one because the agent wanted it.
        let traced = r.step(flow::TRACE).unwrap();
        let codes: Vec<&str> =
            traced.arguments["watchlist"].as_array().unwrap().iter().map(|w| w["hs_code"].as_str().unwrap()).collect();
        assert_eq!(codes, ["854231", "854232"]);
        assert!(traced.arguments["watchlist"][1]["likely_intermediaries"].as_array().unwrap().contains(&json!("KIR")));
        let part: Part = serde_json::from_str(&text(&r, FILE)).unwrap();
        assert_eq!((part.also.len(), part.also[0].added, part.asked), (1, true, 4));
        assert_eq!(part.missing, Vec::<String>::new());
        let md = text(&r, brief::BRIEF);
        let (found, says) = md.split_once("## What an agent makes of it").expect("the agent has its part");
        assert!(found.contains("## What is left of the loss"), "after everything that was found");
        assert!(
            says.contains(
                "| Lost output of all industries of the suppliers together, a year | 118 million EUR (82.1 to 280) |"
            ),
            "{says}"
        );
        let said = md.lines().find(|l| l.starts_with("The duty costs the suppliers")).unwrap();
        assert!(said.contains("million EUR") && said.contains('%'), "the program has put in the numbers: {said}");
        assert!(md.contains("At the wish of script, the trade in 854232"), "{md}");
        // It was told what was wrong.
        let asked = script.prompts.borrow();
        assert!(asked[2].contains("the answer has to be one JSON object with \"paragraphs\""), "{}", asked[2]);
        assert!(asked[3].contains("it has the digit '5'"), "{}", asked[3]);
        assert!(asked.iter().all(|p| p.len() < MOST_PROMPT));
        assert!(!asked[1].contains("What an agent makes of it"));
        // The same command again: the run is done, so it begins anew.
        assert!(r.manifest.ended.is_some());
        // The text can be made again from the files alone.
        drop(r);
        let mut again = Run::take(&d.path().join("runs"), "shk_2025_islands").unwrap();
        brief::write(&mut again, &e.store).unwrap();
        assert_eq!(text(&again, brief::BRIEF), md);
    }

    #[test]
    fn an_agent_that_is_of_no_use_does_no_harm() {
        let d = tempfile::tempdir().unwrap();
        let mut e = made_up_engine(d.path());
        let wrong = [
            r#"{"watch": [{"line": 9}]}"#,
            r#"{"watch": [{"line": 2}, {"line": 2}]}"#,
            r#"{"watch": [{"line": 1, "through": ["USA"]}]}"#,
            r#"{"watch": [{"line": 1, "through": ["XXX"]}]}"#,
        ];
        let script = Script::new(wrong);
        let r = run(&mut e, d.path(), &script).unwrap();
        assert_eq!(r.step(flow::TRACE).unwrap().arguments["watchlist"].as_array().unwrap().len(), 1);
        let part: Part = serde_json::from_str(&text(&r, FILE)).unwrap();
        assert_eq!(part.missing.len(), 2, "{part:?}");
        assert!(part.missing[0].contains("none of 4 answers") && part.missing[1].contains("no answer"), "{part:?}");
        let asked = script.prompts.borrow();
        for (n, why) in [(1, "there is no line 9"), (2, "line 2 is there twice"), (3, "come from there or go there")] {
            assert!(asked[n].contains(why), "{}", asked[n]);
        }
        let md = text(&r, brief::BRIEF);
        assert!(md.contains("Something of script is missing here") && md.contains("## In short"), "{md}");
    }

    #[test]
    fn a_run_goes_on_without_asking_again() {
        let d = tempfile::tempdir().unwrap();
        let mut e = made_up_engine(d.path());
        // The program of the agent does not answer the second question, as if Dragonfly had been killed there.
        struct Dies(Script);
        impl Answers for Dies {
            fn name(&self) -> &str {
                self.0.name()
            }
            fn protection(&self) -> Result<&'static str, String> {
                self.0.protection()
            }
            fn answer(&self, prompt: &str, started: &mut dyn FnMut(u32)) -> Result<String, String> {
                if self.0.answers.borrow().is_empty() {
                    panic!("killed");
                }
                self.0.answer(prompt, started)
            }
        }
        let runs = d.path().join("runs");
        let proposal = proposal(&mut e);
        let first = Dies(Script::new([CHOICE]));
        let go = |e: &mut Engine, a: &dyn Answers| {
            with_job(|job| flow::run(e, &runs, &proposal, &WISH, Some(a), &|_| {}, job)).map(|_| ())
        };
        let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| go(&mut e, &first)));
        assert!(died.is_err());
        let before = Run::open(&runs, "shk_2025_islands").unwrap();
        assert!(before.manifest.ended.is_none() && before.step(flow::TRACE).is_some());
        let second = Script::new([WORDS]);
        go(&mut e, &second).unwrap();
        assert_eq!(second.prompts.borrow().len(), 1, "only what was open");
        let after = Run::open(&runs, "shk_2025_islands").unwrap();
        assert_eq!(before.manifest.steps, after.manifest.steps);
        assert!(after.manifest.ended.is_some());
        assert_eq!(outline(&after.path.join(FOLDER)).unwrap().asked, 3);
    }

    #[test]
    fn sentences_that_no_longer_pass_are_left_out() {
        let mut facts = Facts::default();
        let v = json!({"x": 5.0});
        facts.add("demand.total", "lost output", ("a.json", &v), "/x", &crate::facts::Show::Usd);
        let part = Part {
            agent: "a".into(),
            also: vec![],
            paragraphs: vec!["It loses 7, {{demand.total}}.".into(), "It loses {{demand.total}}.".into()],
            further: vec![Further { industry: "demand.X".into(), text: "Smuggling, {{demand.total}}.".into() }],
            missing: vec![],
            asked: 1,
            journal: ContentHash::of(b""),
        };
        let md = crate::doc::markdown("", &part.blocks(&facts, "It loses."));
        assert!(!md.contains('7') && !md.contains("Smuggling") && md.contains("It loses **5 USD**"), "{md}");
        assert!(md.contains("Left out: 2 texts of a that did not pass the check."), "{md}");
    }
}
