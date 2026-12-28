//! The commands.

use std::io::{BufReader, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

use clap::{CommandFactory, Parser, Subcommand};
use dragonfly_core::{Date, Failure, Maybe, Store, Web};
use dragonfly_sense::gdelt::Stream;
use dragonfly_sense::tension::{self, Party, Tension, TensionQuery};
use serde::Serialize;
use serde_json::{Value, json};

use crate::doc::{Block, Table, t};
use crate::doctor::{self, State};
use crate::engine::{Engine, Origin, definitions};
use crate::format::{maybe, number};
use crate::mcp::Job;
use crate::runs::Run;
use crate::sync::{self, Offer, SOURCES, Wish};
use crate::terminal::Terminal;
use crate::text::{line, size};
use crate::{home, mcp, replay, story, words};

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
    /// Print JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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
        /// The year of the input-output table
        #[arg(long, default_value_t = 2023)]
        year: i16,
        /// Do not ask before fetching
        #[arg(long, short)]
        yes: bool,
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

fn sources_help() -> String {
    let widest = SOURCES.iter().map(|s| s.name.len()).max().unwrap_or(0);
    let one = |s: &sync::Source| {
        format!("  {:widest$}  {}{}", s.name, s.about, if s.usual { "" } else { " (only if it is named)" })
    };
    format!("Sources:\n{}", SOURCES.iter().map(one).collect::<Vec<_>>().join("\n"))
}

pub fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "dragonfly: {}", line(&e.0, 4000));
            ExitCode::from(CANNOT)
        }
    }
}

/// Prints to standard output. Whoever reads it may have seen enough and gone, as `head` does: then there is no more to do.
fn print(s: &str) {
    if std::io::stdout().write_all(s.as_bytes()).and_then(|()| std::io::stdout().flush()).is_err() {
        std::process::exit(i32::from(YES));
    }
}

fn print_json<T: Serialize>(v: &T) {
    print(&String::from_utf8_lossy(&crate::runs::pretty(v)));
}

fn show(blocks: &[Block]) {
    print(&Terminal::of_stdout().show(blocks));
}

/// One line on standard error that is written over and over, if somebody looks at it.
struct Ticker(std::cell::Cell<Option<std::time::Instant>>);

impl Ticker {
    fn new() -> Ticker {
        Ticker(std::cell::Cell::new(None))
    }

    fn tell(&self, what: &str) {
        let soon = self.0.get().is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(100));
        if std::io::stderr().is_terminal() && !soon {
            self.0.set(Some(std::time::Instant::now()));
            let _ = write!(std::io::stderr(), "\r\x1b[K{}", line(what, 100));
        }
    }

    fn clear(&self) {
        if self.0.take().is_some() {
            let _ = write!(std::io::stderr(), "\r\x1b[K");
        }
    }
}

/// Runs something with a line that tells what is going on.
fn with_ticker<T>(f: impl FnOnce(&Job) -> T) -> T {
    let (ticker, never) = (Ticker::new(), AtomicBool::new(false));
    let done = f(&Job::new(&never, &|what| ticker.tell(what)));
    ticker.clear();
    done
}

fn ask(question: &str) -> bool {
    if !std::io::stdin().is_terminal() {
        return false;
    }
    let _ = write!(std::io::stderr(), "{question} [y/N] ");
    let mut answer = String::new();
    std::io::stdin().read_line(&mut answer).is_ok() && matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

fn run(cli: Cli) -> Result<u8, Failure> {
    let Cli { data, runs, offline, json, command } = cli;
    let open = || Store::open(&home::data(data.clone())?);
    let engine = |actor: &str| {
        let origin = if offline { Origin::Stored } else { Origin::Net };
        open().map(|s| Engine::new(s, origin, actor))
    };
    match command {
        Command::Doctor => {
            let found = doctor::look(&open().map_err(|e| e.0), Run::all(&runs).len());
            if json {
                print_json(&found);
            } else {
                let mark = |s| ["ok", "missing", "WRONG"][s as usize];
                let row = |f: &doctor::Finding| vec![mark(f.state).to_string(), f.what.clone(), f.detail.clone()];
                show(&[Block::Table(Table { head: vec![], rows: found.iter().map(row).collect(), left: 3 })]);
            }
            Ok(if found.iter().any(|f| f.state == State::Wrong) { NO } else { YES })
        }
        Command::Sync { sources, days, until, year, yes } => {
            if offline {
                return Err("sync asks servers, and --offline forbids it".into());
            }
            let store = open()?;
            fetch(&store, &Wish { sources, days, until, year }, yes, json)
        }
        Command::Sense { country_a, country_b, window, day, translated } => {
            let mut e = engine("user")?;
            let stream = if translated { Stream::Translated } else { Stream::English };
            let (Some(a), Some(b)) = (country_a, country_b) else {
                let all = tension::alarms(&e.store, stream, day, window)?;
                if json {
                    print_json(&all)
                } else {
                    show(&spikes(&all))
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
                blocks.extend(story::unknowns(t.notes.iter().map(String::as_str)));
                show(&blocks);
            }
            Ok(YES)
        }
        Command::Replay { run } => {
            let run = Run::open(&runs, &run)?;
            let store = open()?;
            let r = with_ticker(|job| {
                replay::replay(&run, &store, &mut |s, step| {
                    job.tell(&format!("computing {} again", step.name));
                    Engine::again(s, step, job)
                })
            })?;
            if json {
                print_json(&r);
            } else {
                show(&replayed(&run, &r));
            }
            Ok(if r.same() { YES } else { NO })
        }
        Command::Tool { name, arguments } => {
            let Some(name) = name else {
                let all = definitions();
                if json {
                    print_json(&all);
                } else {
                    let row =
                        |t: &Value| ["name", "title"].map(|k| t[k].as_str().unwrap_or_default().to_string()).to_vec();
                    let rows = all.iter().map(row).collect();
                    show(&[
                        Block::Table(Table { head: vec![], rows, left: 2 }),
                        Block::Paragraph(t("dragonfly tool --json prints what each takes and gives.")),
                    ]);
                }
                return Ok(YES);
            };
            let text = if arguments == "-" {
                String::from_utf8(crate::text::read_all(std::io::stdin().lock(), mcp::MAX_LINE as u64)?)
                    .map_err(|_| "standard input is not UTF-8")?
            } else {
                arguments
            };
            let arguments =
                serde_json::from_str(&text).map_err(|e| Failure(format!("the arguments are no JSON: {e}")))?;
            let mut e = engine("user")?;
            match with_ticker(|job| e.call(&name, arguments, job)) {
                Ok(a) => {
                    print(&String::from_utf8_lossy(&a.json));
                    Ok(YES)
                }
                Err(why) => Err(Failure(why)),
            }
        }
        Command::Mcp => {
            mcp::serve(BufReader::new(std::io::stdin()), std::io::stdout(), engine("mcp")?)?;
            // A call that nobody waits for any more may still be at work.
            std::process::exit(i32::from(YES))
        }
        Command::Log { last } => {
            let store = open()?;
            let all = store.audit_log(1, usize::MAX)?;
            let some = &all[all.len().saturating_sub(last)..];
            if json {
                print_json(&some);
            } else {
                let row = |a: &dragonfly_core::Audit| {
                    vec![a.n.to_string(), a.at.to_string(), a.actor.clone(), a.action.clone(), a.detail.to_string()]
                };
                let head = ["", "Time", "Who", "What", "Detail"].map(String::from).to_vec();
                show(&[Block::Table(Table { head, rows: some.iter().map(row).collect(), left: 5 })]);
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

fn spikes(all: &[tension::Alarm]) -> Vec<Block> {
    let Some(first) = all.first() else {
        return vec![Block::Paragraph(t(
            "No pair of countries was in the news as opponents much more than usual on that day. That does not mean that \
             nothing happened.",
        ))];
    };
    let score = |v: &Maybe<f64>| maybe(v, |v| number(*v, 3));
    let row = |a: &tension::Alarm| {
        vec![
            format!("{}, {}", a.country_a.name(), a.country_b.name()),
            words::channel(a.channel).into(),
            a.score.articles.to_string(),
            score(&a.score.usual_articles),
            score(&a.score.z_count),
            score(&a.score.z_share),
        ]
    };
    vec![
        Block::Heading(format!("Spikes on {}", words::day(first.day))),
        Block::Table(Table {
            head: ["Between", "Channel", "Articles", "On a usual day", "z by number", "z by share"]
                .map(String::from)
                .to_vec(),
            rows: all.iter().map(row).collect(),
            left: 2,
        }),
        Block::Paragraph(t(
            "A spike says that more was written than usual, and proves no measure. Look at two of them with dragonfly sense A B.",
        )),
    ]
}

fn replayed(run: &Run, r: &replay::Replay) -> Vec<Block> {
    let row = |c: &replay::Compared| {
        let (mark, detail) = match &c.outcome {
            replay::Outcome::Same => ("same", String::new()),
            replay::Outcome::HadNone(why) => ("had none", why.clone()),
            replay::Outcome::Different(what) => ("DIFFERENT", what.clone()),
        };
        vec![c.step.clone(), c.tool.clone(), mark.into(), detail]
    };
    let mut out = vec![
        Block::Heading(format!("Replay of {}", run.manifest.shock_id)),
        Block::Table(Table { head: vec![], rows: r.steps.iter().map(row).collect(), left: 4 }),
    ];
    out.push(Block::Paragraph(t(if r.same() {
        "Every step gives the same bytes again."
    } else {
        "Not every step gives the same bytes again. Do not rely on this run before you know why."
    })));
    if let Some(v) = &r.other_version {
        out.push(Block::Note(t(format!("The run was made by version {v} of Dragonfly, and this is another."))));
    }
    out
}

/// Says what would come, asks, and fetches it.
fn fetch(store: &Store, wish: &Wish, yes: bool, json: bool) -> Result<u8, Failure> {
    let ticker = Ticker::new();
    let web = Web::new(store).watch(|p| {
        if let dragonfly_core::Progress::Waiting { url, time, why } = p {
            ticker.tell(&format!("waiting {} s for {url}: {why}", time.as_secs().max(1)));
        }
    });
    ticker.tell("asking what there is and how large it is");
    let all = sync::offers(store, &web, &|r| web.size_of(r), wish)?;
    ticker.clear();
    let mut code = if all.iter().any(|(_, o)| o.is_err()) { CANNOT } else { YES };
    if json {
        let one = |(s, o): &sync::Offered| match o {
            Ok(o) => serde_json::to_value(&o.planned).unwrap_or_default(),
            Err(e) => json!({"source": s.name, "error": e.0}),
        };
        print_json(&all.iter().map(one).collect::<Vec<_>>());
    } else {
        show(&offered(&all));
    }
    let new: Vec<&Offer> = all.iter().filter_map(|(_, o)| o.as_ref().ok()).filter(|o| !o.is_here()).collect();
    if new.is_empty() {
        return Ok(code);
    }
    if !yes && !ask("Fetch this?") {
        if !std::io::stdin().is_terminal() {
            return Err("nothing was fetched: nobody is here to say yes. With --yes it does not ask".into());
        }
        return Ok(NO);
    }
    for o in new {
        let name = &o.planned.source;
        let from = |url: &str| line(url.split('/').nth(2).unwrap_or(url), 60);
        let web = Web::new(store).watch(|p| match p {
            dragonfly_core::Progress::Received { url, bytes, of } => {
                let of = of.map_or(String::new(), |n| format!(" of {}", size(n)));
                ticker.tell(&format!("{name}: {}{of} from {}", size(bytes), from(url)));
            }
            dragonfly_core::Progress::Waiting { url, time, why } => {
                ticker.tell(&format!("{name}: waiting {} s for {}: {why}", time.as_secs().max(1), from(url)));
            }
        });
        let came = o.take(store, &web, &|what| ticker.tell(&format!("{name}: {what}")));
        ticker.clear();
        let said = match came {
            Ok(said) => {
                store.audit("user", "sync", json!({"source": name, "came": said}))?;
                format!("{name}: {said}")
            }
            // The others can still be had.
            Err(e) => {
                store.audit("user", "sync", json!({"source": name, "error": e.0}))?;
                code = CANNOT;
                format!("{name}: {}", e.0)
            }
        };
        let _ = writeln!(std::io::stderr(), "{}", line(&said, 2000));
    }
    Ok(code)
}

fn offered(all: &[sync::Offered]) -> Vec<Block> {
    let much = |o: &Offer| match (&o.planned.bytes, o.is_here()) {
        (_, true) => "nothing new".into(),
        (Maybe::Known(b), _) => size(*b),
        (Maybe::Unknown(_), _) => format!("not said, at most {}", size(o.at_most())),
    };
    let row = |(s, o): &sync::Offered| match o {
        Ok(o) => vec![s.name.into(), much(o), o.planned.host.clone(), o.planned.what.clone()],
        Err(e) => vec![s.name.into(), "no answer".into(), String::new(), e.0.clone()],
    };
    let there = || all.iter().filter_map(|(_, o)| o.as_ref().ok());
    let known: u64 = there().filter(|o| !o.is_here()).filter_map(|o| o.planned.bytes.known()).sum();
    let mut out = vec![Block::Table(Table {
        head: ["Source", "Size", "From", "What"].map(String::from).to_vec(),
        rows: all.iter().map(row).collect(),
        left: 4,
    })];
    if known > 0 {
        let and = if there().any(|o| !o.is_here() && o.planned.bytes.known().is_none()) {
            ", and what is not said"
        } else {
            ""
        };
        out.push(Block::Paragraph(t(format!("Together {}{and}.", size(known)))));
    }
    out.push(Block::List(there().map(|o| t(format!("{}: {}", o.planned.source, o.planned.licence))).collect()));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_line_is_sound() {
        Cli::command().debug_assert();
        assert!(sources_help().contains("figaro"));
    }
}
