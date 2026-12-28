//! The commands.

use std::io::BufReader;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};
use dragonfly_core::{Country, Date, Failure, Hs6, Maybe, Mode, Period, Registry, ShockId, Store};
use dragonfly_model::report::By;
use dragonfly_model::sources::Kind;
use dragonfly_sense::gdelt::Stream;
use dragonfly_sense::tension::{self, Party, Tension, TensionQuery};
use serde_json::{Value, json};

use crate::doc::{Block, Table, t};
use crate::doctor::{self, State};
use crate::engine::{Engine, Origin, definitions};
use crate::look::{Limits, MOST_WORDS, Question};
use crate::runs::Run;
use crate::sync::{self, SOURCES, Wish};
use crate::text::line;
use crate::{agents, demo, flow, home, mcp, replay, story, tools};

mod agent;
mod chain;
mod example;
mod find;
mod get;
mod out;
mod views;

use out::{print, print_json, say, show, with_ticker};

/// What was asked for is done.
const YES: u8 = 0;
/// It is done, and the answer is no: a shock is refused, or a replay gives something else.
const NO: u8 = 1;
/// It could not be done: a mistake in the call, a missing source, no network.
const CANNOT: u8 = 2;

#[derive(Parser)]
#[command(
    name = "dragonfly",
    version,
    about = "From a trade measure in the news over input-output tables to what trade really did, with numbers that anybody can \
             compute again",
    after_help = "Begin with `dragonfly demo`, which needs no network. Exit status: 0 done, 1 the answer is no, 2 it could not \
                  be done."
)]
struct Cli {
    /// The folder with documents, tables and the audit log [default: DRAGONFLY_HOME, or the usual place of the system]
    #[arg(long, global = true, value_name = "DIR")]
    data: Option<PathBuf>,
    /// The folder with the runs
    #[arg(long, global = true, value_name = "DIR", default_value = "runs")]
    runs: PathBuf,
    /// Never ask a server: only what is stored counts
    #[arg(long, global = true)]
    offline: bool,
    /// Work in the made-up world of `dragonfly demo` instead of the real one
    #[arg(long, global = true)]
    made_up: bool,
    /// Print JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show everything once in a made-up world, in seconds and without the network
    Demo,
    /// Say what is here, what is missing and how to get it
    Doctor,
    /// Fetch sources, after saying from whom, how much and under which licence
    #[command(after_help = sources_help())]
    Sync {
        /// Which sources, see below [default: the usual ones]
        sources: Vec<String>,
        /// How many days of events
        #[arg(long, default_value_t = 38, value_name = "N")]
        days: u16,
        /// The last day of events [default: yesterday]
        #[arg(long, value_name = "DAY")]
        until: Option<Date>,
        /// The year of the input-output table [default: the last one]
        #[arg(long)]
        year: Option<i16>,
        /// Do not ask before fetching
        #[arg(long, short)]
        yes: bool,
    },
    /// Take in a file of your own: a table of the OECD, or series to hold beside the model
    Import {
        what: Own,
        /// It is copied, and stays where it is
        file: PathBuf,
    },
    /// Show the tension between two countries, or all spikes of a day
    Sense {
        /// Three letters of ISO 3166, or EU
        #[arg(requires = "country_b")]
        country_a: Option<Party>,
        country_b: Option<Party>,
        /// How many days before the judged one say what is usual
        #[arg(long, default_value_t = tension::WINDOW, value_name = "DAYS")]
        window: u16,
        /// The day to judge [default: the last whole one]
        #[arg(long)]
        day: Option<Date>,
        /// Use the articles in other languages, translated by a machine
        #[arg(long)]
        translated: bool,
    },
    /// Look for a notice, a code of goods or a name in the official journals and lists, and show the measures that it proves
    Find {
        /// A number such as 2024-21217, "90 FR 9121" or 2024/2754, a code of goods such as 854231, or the name of a firm or
        /// a ship
        what: String,
        /// Only measures on this country: three letters of ISO 3166, or EU
        #[arg(long, value_name = "COUNTRY")]
        country: Option<dragonfly_core::Party>,
        /// Only notices of this day or later
        #[arg(long, value_name = "DAY")]
        since: Option<Date>,
        /// Only notices of this day or earlier
        #[arg(long, value_name = "DAY")]
        until: Option<Date>,
        /// Look only here, such as federal_register or eu_sanctions [default: wherever it can be]
        #[arg(long = "in", value_name = "REGISTRY", value_parser = registry)]
        within: Vec<Registry>,
    },
    /// Check the evidence of a proposed shock and keep it if it holds, or list those that were kept
    Shock {
        /// The id of a measure that `find` has shown, a file with a shock as JSON, or - for standard input [default: list the
        /// accepted ones]
        shock: Option<String>,
    },
    /// Compute how the loss by a shock spreads over the world's industries
    Simulate {
        /// Its id, such as shk_2026_001
        shock: ShockId,
        /// Who sells less, or who lacks the goods
        #[arg(long, value_enum, default_value = "demand")]
        mode: Way,
        /// Other shocks to compute together with this one
        #[arg(long = "with", value_name = "SHOCK")]
        together_with: Vec<ShockId>,
        /// How long each list is
        #[arg(long, default_value_t = 20, value_name = "N")]
        top: usize,
        /// Rank the industries by the share that they lose, and not by the amount
        #[arg(long)]
        percent: bool,
        /// Leave out what was seen to go around
        #[arg(long)]
        undamped: bool,
        #[command(flatten)]
        table: Whose,
    },
    /// Search the real trade for ways around a shock, and take what went around off its loss
    Trace {
        /// The id of the shock
        shock: ShockId,
        #[command(flatten)]
        search: Search,
        #[command(flatten)]
        table: Whose,
    },
    /// Show the monthly trade in one good between two countries, as both report it
    Corridor {
        /// Six digits of the Harmonized System
        good: Hs6,
        /// Three letters of ISO 3166
        reporter: Country,
        partner: Country,
        /// Such as 2025, 2025-07 or 2025-01..2025-06
        period: Period,
    },
    /// Compare what one country says it has sent to another with what that one says has arrived
    Mirror {
        /// Six digits of the Harmonized System
        good: Hs6,
        /// The country that sends
        from: Country,
        /// The country that receives
        to: Country,
        /// Such as 2025, or 2025-01..2025-06
        period: Period,
    },
    /// Do all of it for one shock, from the evidence to the brief
    Run {
        /// The id of an accepted shock or of a measure that `find` has shown, a file with a new one as JSON, or - for standard
        /// input
        shock: String,
        /// Ask an agent of agents.toml where else to look, and what the numbers mean [without NAME: the first one]
        #[arg(long, value_name = "NAME", num_args = 0..=1, default_missing_value = "")]
        agent: Option<String>,
        #[command(flatten)]
        search: Search,
        #[command(flatten)]
        table: Whose,
    },
    /// Let an agent look for the official measure behind the news about two countries, and follow it to the brief
    Investigate {
        /// Three letters of ISO 3166, or EU
        country_a: dragonfly_core::Party,
        country_b: dragonfly_core::Party,
        /// The day around which it happened [default: the last whole one of which the news are here]
        #[arg(long)]
        day: Option<Date>,
        /// What else the agent should know, in your words
        #[arg(long, value_name = "TEXT", value_parser = words)]
        about: Option<String>,
        /// Which agent of agents.toml [default: the first one]
        #[arg(long, value_name = "NAME")]
        agent: Option<String>,
        /// How often it is asked at most until a measure is found
        #[arg(long, default_value_t = Limits::default().questions, value_name = "N")]
        questions: u32,
        #[command(flatten)]
        search: Search,
        #[command(flatten)]
        table: Whose,
    },
    /// Find a case again that economists have documented: cars and parts that went to Russia through its neighbours in 2022
    Example {
        /// Where to write the page about it, and the list of all answers that it was made from
        folder: PathBuf,
        /// Do not ask before fetching. The first time it takes an hour, and it can be stopped at any moment
        #[arg(long, short)]
        yes: bool,
    },
    /// Write the brief of a run anew from its files and print it, or list the runs and the searches of agents
    Report {
        /// Its name, such as shk_2026_001, or its folder [default: list them]
        run: Option<String>,
    },
    /// Compute a run again from the stored documents and compare every byte
    Replay {
        /// Its name, such as shk_2026_001, or its folder
        run: String,
    },
    /// Call one of the seven tools with JSON and print its answer
    Tool {
        /// Which one [default: list them]
        name: Option<String>,
        /// The arguments as a JSON object, or - to read them from standard input
        #[arg(default_value = "{}")]
        arguments: String,
    },
    /// Serve the seven tools to an agent over MCP, on standard input and output
    Mcp,
    /// Print the audit log
    Log {
        /// How many of the last lines
        #[arg(long, default_value_t = 20, value_name = "N")]
        last: usize,
    },
    /// Print the completion script for a shell
    Completions { shell: clap_complete::Shell },
}

/// Whose input-output table.
#[derive(Args, Clone, Copy)]
struct Whose {
    /// Whose input-output table: Eurostat's, or the OECD's from a file that you have downloaded
    #[arg(long, value_enum, default_value = "figaro")]
    table: Publisher,
    /// The year of the table [default: the last one that is stored]
    #[arg(long)]
    year: Option<i16>,
}

impl Whose {
    fn table(self) -> tools::Table {
        let table = match self.table {
            Publisher::Figaro => Kind::Figaro,
            Publisher::Icio => Kind::Icio,
        };
        tools::Table { table, year: self.year }
    }
}

#[derive(Args, Clone, Copy)]
struct Search {
    /// The months to judge, such as 2025-07..2025-12 [default: the last ones that are reported]
    #[arg(long)]
    period: Option<Period>,
    /// How many of the goods to look for, those with the most trade first
    #[arg(long, default_value_t = flow::WATCH, value_name = "N")]
    watch: usize,
}

#[derive(Clone, Copy, ValueEnum)]
enum Own {
    /// An inter-country input-output table that you have downloaded from the OECD: a CSV file or the archive
    Icio,
    /// Prices or other series: a CSV file with a column `date` and one for each series
    Series,
}

#[derive(Clone, Copy, ValueEnum)]
enum Publisher {
    Figaro,
    Icio,
}

#[derive(Clone, Copy, ValueEnum)]
enum Way {
    Demand,
    Supply,
}

fn registry(s: &str) -> Result<Registry, String> {
    let known = Registry::ALL.into_iter().filter(|r| *r != Registry::GlobalTradeAlert);
    let names: Vec<&str> = known.clone().map(Registry::as_str).collect();
    known.into_iter().find(|r| r.as_str() == s).ok_or_else(|| format!("it is one of {}", names.join(", ")))
}

/// What a user tells an agent.
fn words(s: &str) -> Result<String, String> {
    let s = line(s, usize::MAX);
    match s.chars().count() {
        1..=MOST_WORDS => Ok(s),
        _ => Err(format!("it has to have 1 to {MOST_WORDS} characters")),
    }
}

fn sources_help() -> String {
    let widest = SOURCES.iter().map(|s| s.name.len()).max().unwrap_or(0);
    let one = |s: &sync::Source| {
        format!("  {:widest$}  {}{}", s.name, s.about, if s.usual { "" } else { " (only if it is named)" })
    };
    format!("Sources:\n{}", SOURCES.iter().map(one).collect::<Vec<_>>().join("\n"))
}

pub fn main() -> ExitCode {
    let Cli { data, runs, offline, made_up, json, command } = Cli::parse();
    let done = home::data(data).and_then(|data| run(&Here { data, runs, offline, made_up, json }, command));
    match done {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            say(&format!("dragonfly: {}", line(&e.0, 4000)));
            ExitCode::from(CANNOT)
        }
    }
}

/// Where a command works, and how it answers.
struct Here {
    data: PathBuf,
    runs: PathBuf,
    offline: bool,
    made_up: bool,
    json: bool,
}

impl Here {
    fn engine(&self, actor: &str) -> Result<Engine, Failure> {
        if self.made_up {
            let at = demo::folder(&self.data, env!("CARGO_PKG_VERSION"));
            return with_ticker(|job| demo::open(&at, actor, job));
        }
        let origin = if self.offline { Origin::Stored } else { Origin::Net };
        Store::open(&self.data).map(|s| Engine::new(s, origin, actor))
    }

    fn store(&self) -> Result<Store, Failure> {
        if self.made_up { self.engine("user").map(|e| e.store) } else { Store::open(&self.data) }
    }
}

fn run(here: &Here, command: Command) -> Result<u8, Failure> {
    let json = here.json;
    match command {
        Command::Demo => chain::demo(here),
        Command::Doctor => {
            let agents = agents::all(&here.data);
            let found = doctor::look(&here.store().map_err(|e| e.0), &agents, Run::all(&here.runs).len());
            if json {
                print_json(&found);
            } else {
                let mark = |s| ["ok", "missing", "WRONG"][s as usize];
                let row = |f: &doctor::Finding| vec![mark(f.state).to_string(), f.what.clone(), f.detail.clone()];
                show(&[Block::Table(Table { head: vec![], rows: found.iter().map(row).collect(), left: 3 })]);
            }
            Ok(if found.iter().any(|f| f.state == State::Wrong) { NO } else { YES })
        }
        Command::Import { what, file } => get::import(&here.store()?, what, &file, json),
        Command::Sync { sources, days, until, year, yes } => {
            if here.offline || here.made_up {
                let why = if here.offline { "--offline forbids it" } else { "the made-up world has none" };
                return Err(Failure(format!("sync asks servers, and {why}")));
            }
            get::fetch(&here.store()?, &Wish { sources, days, until, year }, yes, json)
        }
        Command::Sense { country_a, country_b, window, day, translated } => {
            let mut e = here.engine("user")?;
            let stream = if translated { Stream::Translated } else { Stream::English };
            let (Some(a), Some(b)) = (country_a, country_b) else {
                let all = tension::alarms(&e.store, stream, day, window)?;
                if json {
                    print_json(&all)
                } else {
                    show(&views::spikes(&all))
                }
                return Ok(YES);
            };
            let q = TensionQuery { window_days: window, day, stream, ..TensionQuery::new(a, b) };
            let q = serde_json::to_value(&q).map_err(|e| Failure(e.to_string()))?;
            let answer = with_ticker(|job| e.call("query_bilateral_tension", q, job))?;
            if json {
                print(&String::from_utf8_lossy(&answer.json));
            } else {
                let t: Tension = answer.read()?;
                let mut blocks = story::news(&[Maybe::Known(t.clone())]);
                blocks.extend(story::unknowns(&[("", t.notes.iter().map(String::as_str).collect())]));
                show(&blocks);
            }
            Ok(YES)
        }
        Command::Find { what, country, since, until, within } => {
            find::find(here, &find::Wanted { what, within, country, since, until })
        }
        Command::Shock { shock: Some(shock) } => chain::shock(here, &shock),
        Command::Shock { shock: None } => chain::shocks(here),
        Command::Simulate { shock, mode, together_with, top, percent, undamped, table } => {
            let mode = match mode {
                Way::Demand => Mode::Demand,
                Way::Supply => Mode::Supply,
            };
            let by = if percent { By::Percent } else { By::Money };
            let mut q = json!({"shock_id": shock, "mode": mode, "top": top, "by": by, "dampened": !undamped});
            if !together_with.is_empty() {
                q["together_with"] = json!(together_with);
            }
            chain::simulate(here, q, table.table())
        }
        Command::Trace { shock, search, table } => {
            let wish = flow::Wish { table: table.table(), period: search.period, watch: search.watch };
            chain::trace(here, &shock, &wish)
        }
        Command::Corridor { good, reporter, partner, period } => {
            let q = json!({"hs_code": good, "reporter": reporter, "partner": partner, "period": period});
            chain::corridor(here, q)
        }
        Command::Mirror { good, from, to, period } => {
            let q = json!({"hs_code": good, "country_a": from, "country_b": to, "period": period});
            chain::mirror(here, q)
        }
        Command::Run { shock, agent, search, table } => {
            let wish = flow::Wish { table: table.table(), period: search.period, watch: search.watch };
            chain::run(here, &shock, &wish, agent.as_deref())
        }
        Command::Investigate { country_a, country_b, day, about, agent, questions, search, table } => {
            let wish = flow::Wish { table: table.table(), period: search.period, watch: search.watch };
            let limits = Limits { questions, ..Limits::default() };
            if country_a == country_b {
                return Err("these are not two countries".into());
            }
            let question = Question { country_a, country_b, day, words: about };
            agent::investigate(here, &question, &limits, agent.as_deref(), &wish)
        }
        Command::Example { folder, yes } => example::run(here, &folder, yes),
        Command::Report { run: Some(name) } => match agent::result(&here.runs, &name)? {
            Some(text) => {
                print(&text);
                Ok(YES)
            }
            None => chain::report(here, &name),
        },
        Command::Report { run: None } => {
            let (runs, searches) = (Run::all(&here.runs), agent::searches(&here.runs));
            if json {
                let runs: Vec<Value> = runs.iter().map(|(name, m)| json!({"name": name, "run": m})).collect();
                let searches: Vec<Value> =
                    searches.iter().map(|(name, o)| json!({"name": name, "search": o})).collect();
                print_json(&json!({"runs": runs, "searches": searches}));
            } else {
                show(&views::runs(&runs));
                show(&views::searches(&searches));
            }
            Ok(YES)
        }
        Command::Replay { run } => {
            let run = Run::open(&here.runs, &run)?;
            // A run in the made-up world has its own store, that of the version which made it.
            let made_up = demo::folder(&here.data, &run.manifest.dragonfly).join("data");
            let store = if run.manifest.made_up { Store::open_scratch(&made_up)? } else { here.store()? };
            let r = with_ticker(|job| {
                replay::replay(&run, &store, &mut |s, step| {
                    job.tell(&format!("computing {} again", step.name));
                    Engine::again(s, step, job)
                })
            })?;
            if json {
                print_json(&r);
            } else {
                show(&views::replayed(&run, &r));
            }
            Ok(if r.same() { YES } else { NO })
        }
        Command::Tool { name: None, .. } => {
            let all = definitions();
            if json {
                print_json(&all);
            } else {
                let row = |t: &Value| ["name", "title"].map(|k| t[k].as_str().unwrap_or_default().to_string()).to_vec();
                show(&[
                    Block::Table(Table { head: vec![], rows: all.iter().map(row).collect(), left: 2 }),
                    Block::Paragraph(t("dragonfly tool --json prints what each takes and gives.")),
                ]);
            }
            Ok(YES)
        }
        Command::Tool { name: Some(name), arguments } => {
            let arguments = if arguments == "-" { out::stdin()? } else { out::parse("the arguments", &arguments)? };
            let mut e = here.engine("user")?;
            let a = with_ticker(|job| e.call(&name, arguments, job))?;
            print(&String::from_utf8_lossy(&a.json));
            Ok(YES)
        }
        Command::Mcp => {
            mcp::serve(BufReader::new(std::io::stdin()), std::io::stdout(), here.engine("mcp")?)?;
            // A call that nobody waits for any more may still be at work.
            std::process::exit(i32::from(YES))
        }
        Command::Log { last } => {
            let all = here.store()?.audit_log(1, usize::MAX)?;
            let some = &all[all.len().saturating_sub(last)..];
            if json {
                print_json(&some);
            } else {
                show(&views::log(some));
            }
            Ok(YES)
        }
        Command::Completions { shell } => {
            let mut out = Vec::new();
            clap_complete::generate(shell, &mut Cli::command(), "dragonfly", &mut out);
            print(&String::from_utf8_lossy(&out));
            Ok(YES)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_sound() {
        Cli::command().debug_assert();
        assert!(sources_help().contains("figaro"));
    }

    /// The words of a line for a shell, without what comes after `#`.
    fn words(line: &str) -> Vec<String> {
        let (mut out, mut word, mut quote) = (vec![], None::<String>, None);
        for c in line.chars() {
            match (quote, c) {
                (Some(q), c) if c == q => quote = None,
                (None, '"' | '\'') => {
                    quote = Some(c);
                    word.get_or_insert_default();
                }
                (None, ' ') => out.extend(word.take()),
                (None, '#') if word.is_none() => break,
                (_, c) => word.get_or_insert_default().push(c),
            }
        }
        out.extend(word);
        out
    }

    /// Whoever copies a command out of the documents gets one that is there, with options that are there.
    #[test]
    fn the_commands_of_the_documents_exist() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = vec![root.join("README.md"), root.join("CONTRIBUTING.md"), root.join("CHANGELOG.md")];
        files.extend(std::fs::read_dir(root.join("docs")).unwrap().map(|e| e.unwrap().path()));
        files.retain(|f| f.extension().is_some_and(|e| e == "md"));
        let (mut whole, mut named) = (0, 0);
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            let mut inside = false;
            for one in text.lines() {
                if one.trim_start().starts_with("```") {
                    inside = !inside;
                    continue;
                }
                let command = one.trim_start().trim_start_matches("$ ");
                if inside && command.starts_with("dragonfly ") {
                    let r = Cli::try_parse_from(words(command));
                    let fine = r.err().is_none_or(|e| !e.use_stderr());
                    assert!(fine, "{}: {command}", f.display());
                    whole += 1;
                }
                // In a sentence it can be a command without its arguments, or with a word that stands for one.
                for (i, code) in one.split('`').enumerate().filter(|_| !inside) {
                    let words = words(code);
                    if i % 2 == 0 || words.len() < 2 || words[0] != "dragonfly" {
                        continue;
                    }
                    let mut at = Cli::command();
                    let global: Vec<String> = at.get_opts().filter_map(|o| o.get_long()).map(String::from).collect();
                    for w in &words[1..] {
                        let long = w.strip_prefix("--").map(|l| l.split('=').next().unwrap_or(l).to_string());
                        if let Some(long) = long {
                            let there = global.contains(&long)
                                || at.get_opts().any(|o| o.get_long() == Some(&long))
                                || ["help", "version"].contains(&long.as_str());
                            assert!(there, "{}: {code}: there is no --{long}", f.display());
                        } else if let Some(next) = at.find_subcommand(w).cloned() {
                            at = next;
                        } else if at.has_subcommands() && w != "help" && !w.chars().any(char::is_uppercase) {
                            panic!("{}: {code}: there is no {w}", f.display());
                        }
                    }
                    named += 1;
                }
            }
        }
        assert!(whole >= 4 && named > 20, "the documents were not read as they are written: {whole}, {named}");
    }
}
