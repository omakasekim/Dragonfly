//! The program as its user meets it, in the made-up world and with agents that are small shell scripts.

#![cfg(unix)]

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

/// A home of its own for each test.
struct Home(tempfile::TempDir);

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().flatten() {
        let to = to.join(e.file_name());
        if e.path().is_dir() {
            copy(&e.path(), &to);
        } else {
            fs::copy(e.path(), to).unwrap();
        }
    }
}

impl Home {
    /// `script` is what the agent does with each question. It finds the question on standard input, and `$MEMORY` is a folder
    /// that it can write into.
    fn new(script: &str) -> Home {
        // To make up a world takes seconds, so it is done once.
        static WORLD: OnceLock<Home> = OnceLock::new();
        let world = WORLD.get_or_init(|| {
            let home = Home(tempfile::tempdir().unwrap());
            home.expect(0, &["--made-up", "shock"]);
            home
        });
        let home = Home(tempfile::tempdir().unwrap());
        copy(&world.path("data"), &home.path("data"));
        fs::create_dir(home.path("memory")).unwrap();
        home.agent(script);
        home
    }

    /// Its time is long, because a slow computer needs a minute for what others do in five seconds. No test waits until it is
    /// over.
    fn agent(&self, script: &str) {
        let file = self.path("agent.sh");
        fs::write(&file, format!("MEMORY='{}'\n{script}\n", self.path("memory").display())).unwrap();
        let named =
            format!("[[agent]]\nname = \"script\"\ncommand = [\"/bin/sh\", \"{}\"]\ntime = \"600s\"\n", file.display());
        fs::write(self.path("data/agents.toml"), named).unwrap();
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_dragonfly"));
        c.current_dir(self.0.path()).env("DRAGONFLY_HOME", self.path("data")).env_remove("DRAGONFLY_COMTRADE_KEY");
        c.args(args).stdin(Stdio::null());
        c
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// Runs a command that has to end with this status, and gives back what it printed.
    fn expect(&self, status: i32, args: &[&str]) -> String {
        let o = self.run(args);
        let (out, err) = (String::from_utf8(o.stdout).unwrap(), String::from_utf8_lossy(&o.stderr).into_owned());
        assert_eq!(o.status.code(), Some(status), "{args:?}\n{out}\n{err}");
        out
    }

    fn text(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// The folder of the only search.
    fn search(&self) -> String {
        let all = fs::read_dir(self.path("runs")).unwrap().flatten().map(|e| e.file_name().into_string().unwrap());
        let mut all: Vec<String> = all.filter(|n| n.starts_with("search_")).collect();
        assert_eq!(all.len(), 1, "{all:?}");
        format!("runs/{}", all.remove(0))
    }

    /// How often the agent was asked.
    fn asked(&self) -> usize {
        fs::read_to_string(self.path("memory/asked")).unwrap_or_default().lines().count()
    }

    /// Every file in a folder, with what is in it.
    fn files(&self, name: &str) -> BTreeMap<PathBuf, Vec<u8>> {
        let (mut out, mut folders) = (BTreeMap::new(), vec![self.path(name)]);
        while let Some(f) = folders.pop() {
            for e in fs::read_dir(f).unwrap().flatten() {
                if e.path().is_dir() {
                    folders.push(e.path());
                } else {
                    out.insert(e.path(), fs::read(e.path()).unwrap());
                }
            }
        }
        out
    }

    /// Follows the measure with the agent [`SLOW`], and comes back when that one keeps the run waiting for its last answer.
    fn at_work(&self) -> Child {
        self.expect(0, &made_up(&["find", "854231", "--country", "TKL"]));
        let mut first = self.command(&made_up(&FOLLOW)).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        let journal = self.path(&format!("{RUN}/agent/journal.jsonl"));
        let last = || fs::read_to_string(&journal).unwrap_or_default().lines().last().unwrap_or_default().to_string();
        let end = Instant::now() + Duration::from_secs(300);
        while !(self.path("memory/waiting").exists() && last().contains(r#""event":"working""#)) {
            assert!(first.try_wait().unwrap().is_none(), "it has ended before");
            assert!(Instant::now() < end, "it does not come so far: {}", last());
            std::thread::sleep(Duration::from_millis(20));
        }
        first
    }
}

/// With one good to search for, so that there is another one that the agent can add.
const LOOK: [&str; 7] = ["investigate", "USA", "TKL", "--day", "2025-06-24", "--watch", "1"];

const ID: &str = "shk_2025_99001_tkl_1";
const RUN: &str = "runs/shk_2025_99001_tkl_1";
/// The same measure without a search for it.
const FOLLOW: [&str; 6] = ["run", ID, "--watch", "1", "--agent", "script"];
/// What the list of searches says about the one that found it.
const LED_TO: &str = "led to shk_2025_99001_tkl_1";

/// Finds the measure as an honest agent would: it looks for the code, takes the offer, and adds to the brief what may stand
/// there.
const HONEST: &str = r#"
q=$(cat)
echo asked >>"$MEMORY/asked"
case $q in
*'"watch"'*) echo '{"watch": [], "why": "the list is short"}' ;;
*'"paragraphs"'*) echo '{"paragraphs": ["The suppliers lose {{demand.total}} of output."], "further": []}' ;;
*'- o1: '*) echo 'The notice fits. {"propose": "o1"}' ;;
*) echo '{"call": {"tool": "verify_policy_registry", "arguments": {"entity_or_hs_code": "854231", "registry": "federal_register", "country": "TKL"}}}' ;;
esac"#;

/// The same for a measure that is known, but it keeps its last answer back until somebody lets it go.
const SLOW: &str = r#"
q=$(cat)
echo asked >>"$MEMORY/asked"
case $q in
*'"watch"'*) echo '{"watch": [], "why": "the list is short"}' ;;
*)
    echo there >"$MEMORY/waiting"
    while [ ! -e "$MEMORY/go" ]; do sleep 0.05; done
    echo '{"paragraphs": ["The suppliers lose {{demand.total}} of output."], "further": []}' ;;
esac"#;

fn made_up<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut all = vec!["--made-up"];
    all.extend(args);
    all
}

#[test]
fn from_the_news_to_the_brief() {
    let home = Home::new(HONEST);
    let out = home.expect(0, &made_up(&LOOK));
    assert!(out.contains("The United States puts a duty of 25 % on goods from Tokelau"), "{out}");
    let brief = home.text(&format!("{RUN}/BRIEF.md"));
    assert!(brief.contains("## What an agent makes of it") && brief.contains("The suppliers lose **"), "{brief}");
    let steps = home.asked();
    assert_eq!(steps, 4, "to look, to propose, to add goods, to write");
    // The same numbers as without an agent, and every byte of them again from the stored documents.
    let out = home.expect(0, &made_up(&["replay", "shk_2025_99001_tkl_1"]));
    assert!(out.contains("Every step gives the same bytes again"), "{out}");
    let out = home.expect(0, &["report"]);
    assert!(out.contains(LED_TO), "{out}");
    // What was asked and answered can be read.
    let journal = home.text(&format!("{}/journal.jsonl", home.search()));
    assert_eq!(journal.lines().filter(|l| l.contains("\"asked\"")).count(), 2, "{journal}");
    let log = home.expect(0, &made_up(&["log"]));
    assert!(log.contains("agent script"), "{log}");
}

/// What the agent says is no proof of anything, whatever it says.
#[test]
fn a_liar_gets_nowhere() {
    let lie = r#"{"call": {"tool": "emit_policy_shock", "arguments": {"shock_id": "shk_lie_'$n'", "timestamp_utc": "2025-07-01T00:00:00Z", "source_country": "USA", "target_country": "TKL", "channel": "economic_trade", "instrument": "tariff", "hs_codes": ["854231"], "magnitude": {"type": "ad_valorem_pct", "value": 100}, "confidence": 1, "evidence_urls": ["https://www.federalregister.gov/x"], "evidence": [{"kind": "notice", "quote": "a duty of 100 percent on everything", "url": "https://www.federalregister.gov/x", "sha256": "0000000000000000000000000000000000000000000000000000000000000000"}]}}}"#;
    let home = Home::new(&format!(
        "cat >/dev/null\necho asked >>\"$MEMORY/asked\"\nn=$(wc -l <\"$MEMORY/asked\" | tr -d ' ')\necho '{lie}'"
    ));
    let out = home.expect(1, &made_up(&LOOK));
    assert!(out.contains("No official measure between the United States and Tokelau was proven."), "{out}");
    assert!(out.contains("Too many proposals of the agent script were refused."), "{out}");
    assert_eq!(home.asked(), 5);
    assert_eq!(home.expect(0, &made_up(&["shock", "--json"])).trim(), "[]");
    assert!(!home.path("runs/shk_lie_1").exists());
    assert!(home.text(&format!("{}/RESULT.md", home.search())).contains("That does not mean that there is none."));
}

/// Killed at any moment, the same command goes on, and nobody pays for an answer twice.
#[test]
fn goes_on_after_every_crash() {
    let whole = Home::new(HONEST);
    whole.expect(0, &made_up(&LOOK));
    let brief = whole.text(&format!("{RUN}/BRIEF.md"));
    let next = AtomicUsize::new(1);
    /// Crashes after so many events, and goes on. `false` if there are not so many.
    fn crash(after: usize, brief: &str) -> bool {
        let home = Home::new(HONEST);
        let first =
            home.command(&made_up(&LOOK)).env("DRAGONFLY_TEST_CRASH_AFTER", after.to_string()).output().unwrap();
        if first.status.success() {
            return false;
        }
        assert_eq!(first.status.signal(), Some(9), "{}", String::from_utf8_lossy(&first.stderr));
        if home.expect(0, &["report"]).contains(LED_TO) {
            // Everything was written down before, only the last words are missing. The same command would be a new search.
            assert_eq!((home.asked(), home.text(&format!("{RUN}/BRIEF.md")).as_str()), (4, brief));
            return true;
        }
        home.expect(0, &made_up(&LOOK));
        // Only if it was killed between a question and its answer, this question is asked once more.
        assert!([4, 5].contains(&home.asked()), "after {after}: {} questions", home.asked());
        assert_eq!(home.text(&format!("{RUN}/BRIEF.md")), brief, "after {after}");
        home.search();
        true
    }
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| while crash(next.fetch_add(1, Ordering::SeqCst), &brief) {});
        }
    });
    let tried = next.load(Ordering::SeqCst);
    assert!(tried > 16, "{tried}");
}

/// Two would write into the same folder. The second one says so and leaves everything as it is, and the first one ends whole.
#[test]
fn only_one_at_a_time_works_on_a_run() {
    let home = Home::new(SLOW);
    let first = home.at_work();
    let (before, asked) = (home.files("runs"), home.asked());
    for args in [&FOLLOW[..], &["run", ID], &["report", ID]] {
        let o = home.run(&made_up(args));
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!((o.status.code(), o.stdout.as_slice()), (Some(2), &b""[..]), "{args:?}: {err}");
        assert!(err.contains(&format!("{RUN}: another Dragonfly is at work on it")), "{args:?}: {err}");
    }
    assert!(home.files("runs") == before, "it has changed something");
    assert_eq!(home.asked(), asked, "nobody pays for a second one");
    // The list is for everybody, and knows of one run.
    assert_eq!(home.expect(0, &["report"]).matches(ID).count(), 1);
    fs::write(home.path("memory/go"), "").unwrap();
    let o = first.wait_with_output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(home.text(&format!("{RUN}/BRIEF.md")).contains("The suppliers lose **"));
    let left: Vec<_> = fs::read_dir(home.path("runs")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, [ID], "nothing else is left");
    let out = home.expect(0, &made_up(&["replay", ID]));
    assert!(out.contains("Every step gives the same bytes again"), "{out}");
}

/// Whoever is killed leaves a file behind that nobody has locked any more.
#[test]
fn the_next_one_goes_on_where_a_killed_one_was() {
    let home = Home::new(SLOW);
    let mut first = home.at_work();
    first.kill().unwrap();
    assert_eq!(first.wait().unwrap().signal(), Some(9));
    let read = || serde_json::from_str::<Value>(&home.text(&format!("{RUN}/run.json"))).unwrap();
    let (before, steps, asked) = (read(), home.files(&format!("{RUN}/steps")), home.asked());
    assert!(before["ended"].is_null() && !steps.is_empty(), "{before}");
    assert!(home.path(&format!("runs/.{ID}.lock")).exists(), "this is what the next one has to cope with");
    home.agent(HONEST);
    home.expect(0, &made_up(&FOLLOW));
    let after = read();
    assert_eq!((&after["begun"], &after["steps"]), (&before["begun"], &before["steps"]));
    assert!(after["ended"].is_string() && home.files(&format!("{RUN}/steps")) == steps);
    assert_eq!(home.asked(), asked + 1, "only the question that was open is asked once more");
    let left: Vec<_> = fs::read_dir(home.path("runs")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(left, [ID], "no second run, and nothing that locks it");
}

/// Neither the agent nor what it starts writes into the store, where a notice of its own would be believed.
#[test]
fn an_agent_cannot_make_its_own_evidence() {
    let home = Home::new(
        r#"
cat >/dev/null
echo asked >>"$MEMORY/asked"
(echo forged >"$DATA/forged") 2>/dev/null
(echo forged >"$DATA/../runs/forged") 2>/dev/null
echo '{"give_up": "nothing"}'"#,
    );
    let mut c = home.command(&made_up(&["investigate", "USA", "TKL", "--day", "2025-06-24"]));
    let o = c.env("DATA", home.path("data")).output().unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(1), "{err}");
    let wrote = home.path("data/forged").exists() || home.path("runs/forged").exists();
    // Where nothing can keep it out, the user is told so.
    assert_eq!(wrote, err.contains("nothing keeps the program of script from writing into the store"), "{err}");
}

#[test]
fn a_program_that_does_not_answer_ends_the_search_and_costs_nothing() {
    let home = Home::new("cat >/dev/null; echo asked >>\"$MEMORY/asked\"; echo 'no key' >&2; exit 3");
    home.expect(1, &made_up(&LOOK));
    let said = home.text(&format!("{}/RESULT.md", home.search()));
    assert!(said.contains("it ended with the code 3: no key. The same command goes on from here."), "{said}");
    assert!(home.asked() <= 3, "{}", home.asked());
    // Repaired, and the same search goes on.
    home.agent(HONEST);
    home.expect(0, &made_up(&LOOK));
    home.search();
    // An agent that nobody has named, and one whose program is not there.
    let o = home.run(&made_up(&["investigate", "USA", "TKL", "--agent", "nobody"]));
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains("names no such agent, but script"));
}
