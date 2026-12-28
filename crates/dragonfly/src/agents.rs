//! The programs that the user has named for the work that no formula does: `agents.toml` in the folder of the data.
//!
//! Dragonfly has no model and no key of its own. Any program will do that takes a text and gives one back. It is started
//! without a shell in an empty folder, and what it answers is a proposal: nothing in it is believed.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dragonfly_core::Failure;
use serde::Deserialize;
use serde::de::Error;

use crate::guard;
use crate::proc::{self, Job};
use crate::text::{self, clean};

/// Its name in the folder of the data.
pub const FILE: &str = "agents.toml";
/// Of one answer, in bytes.
const MAX_ANSWER: usize = 256 * 1024;
/// In the command these stand for the text, and for a file with it. Without either it comes on standard input.
const PROMPT: &str = "{prompt}";
const PROMPT_FILE: &str = "{file}";

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    #[serde(default = "some_name")]
    pub name: String,
    /// The program and its arguments.
    pub command: Vec<String>,
    /// For one answer.
    #[serde(default = "five_minutes", deserialize_with = "duration")]
    pub time: Duration,
    /// Of the program and all that it starts.
    #[serde(default = "four_gigabytes")]
    pub memory_mb: u64,
    /// Whether it is kept from changing the documents and the runs. Only for a program that does not start in a sandbox.
    #[serde(default = "yes")]
    pub protect: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Named {
    #[serde(default)]
    agent: Vec<Agent>,
}

fn some_name() -> String {
    "agent".into()
}

fn five_minutes() -> Duration {
    Duration::from_secs(300)
}

fn four_gigabytes() -> u64 {
    4096
}

fn yes() -> bool {
    true
}

/// `90s`, `10m` or `1h`.
fn duration<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Duration, D::Error> {
    let s = String::deserialize(d)?;
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    let unit = match s[digits..].trim() {
        "s" => Some(1),
        "m" => Some(60),
        "h" => Some(3600),
        _ => None,
    };
    let seconds = s[..digits].parse::<u64>().ok().zip(unit).and_then(|(n, u)| n.checked_mul(u));
    let allowed = seconds.filter(|s| (1..=24 * 3600).contains(s)).map(Duration::from_secs);
    allowed.ok_or_else(|| D::Error::custom(format!("{s:?} is no time from 1s to 24h; write for example 90s or 10m")))
}

/// All that the user has named. None if there is no such file.
pub fn all(data: &Path) -> Result<Vec<Agent>, Failure> {
    let file = data.join(FILE);
    if !file.exists() {
        return Ok(vec![]);
    }
    let wrong = |why: &str| Failure(format!("{}: {why}", file.display()));
    let bytes = text::read(&file, 1 << 20)?;
    let content = std::str::from_utf8(&bytes).map_err(|_| wrong("it is not UTF-8"))?;
    let named: Named = toml::from_str(content).map_err(|e| wrong(&e.to_string()))?;
    let mut names = BTreeSet::new();
    for a in &named.agent {
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        if a.name.is_empty() || a.name.len() > 40 || !a.name.chars().all(plain) {
            return Err(wrong(&format!("the name {:?} may have 1 to 40 letters, digits and - _ . in it", a.name)));
        }
        if !names.insert(&a.name) {
            return Err(wrong(&format!("two agents are called {:?}", a.name)));
        }
        if a.command.first().is_none_or(|p| p.is_empty()) {
            return Err(wrong(&format!("the agent {:?} has no command", a.name)));
        }
        if a.memory_mb < 16 {
            return Err(wrong(&format!("the agent {:?} cannot work with {} MB of memory", a.name, a.memory_mb)));
        }
    }
    Ok(named.agent)
}

/// The one with this name, or the first one.
pub fn find(data: &Path, name: Option<&str>) -> Result<Agent, Failure> {
    let all = all(data)?;
    let names: Vec<String> = all.iter().map(|a| a.name.clone()).collect();
    let mut some = all.into_iter();
    let found = match name {
        Some(name) => some.find(|a| a.name == name),
        None => some.next(),
    };
    found.ok_or_else(|| {
        let file = data.join(FILE);
        Failure(match names.is_empty() {
            true => format!("no agent is named. docs/agents.md says what to write into {}", file.display()),
            false => format!("{} names no such agent, but {}", file.display(), text::and(&names)),
        })
    })
}

impl Agent {
    /// Where its program is. `None` if it is not there.
    pub fn program(&self) -> Option<PathBuf> {
        let program = Path::new(self.command.first()?);
        if program.components().count() > 1 {
            return program.is_file().then(|| program.into());
        }
        let folders = std::env::var_os("PATH")?;
        std::env::split_paths(&folders).map(|f| f.join(program)).find(|p| p.is_file())
    }

    /// What keeps it from changing the documents and the runs, or why nothing does.
    pub fn protection(&self) -> Result<&'static str, String> {
        if self.protect { guard::kind() } else { Err(format!("protect is switched off in {FILE}")) }
    }

    /// Gives the program a text, and waits for its answer. It cannot change what is in `folders`, if anything here can keep it
    /// from that. `stop` ends it early, `started` hears its number.
    pub fn ask(
        &self,
        prompt: &str,
        folders: &[&Path],
        stop: &dyn Fn() -> bool,
        started: impl FnOnce(u32),
    ) -> Result<String, String> {
        // Empty, so that it finds nothing there that it could take for a part of its task.
        let folder = tempfile::Builder::new().prefix("dragonfly-agent-").tempdir().map_err(|e| e.to_string())?;
        let mut argv = self.command.clone();
        let program = self.program().ok_or_else(|| format!("the program {:?} is not there", argv[0]))?;
        // A path counts from where the user is, and not from that folder.
        argv[0] = std::path::absolute(program).map_err(|e| e.to_string())?.display().to_string();
        let mut stdin = prompt.as_bytes().to_vec();
        for a in argv.iter_mut().skip(1) {
            if a.contains(PROMPT) {
                *a = a.replace(PROMPT, prompt);
                stdin.clear();
            } else if a.contains(PROMPT_FILE) {
                let file = folder.path().join("prompt.txt");
                std::fs::write(&file, prompt).map_err(|e| format!("{}: {e}", file.display()))?;
                *a = a.replace(PROMPT_FILE, &file.display().to_string());
                stdin.clear();
            }
        }
        if self.protection().is_ok() {
            argv = guard::read_only(folders, argv)?;
        }
        let job = Job {
            argv: &argv,
            stdin,
            folder: folder.path(),
            env: vec![],
            time: self.time,
            max_out: MAX_ANSWER,
            memory_mb: self.memory_mb,
        };
        let ended = proc::run(&job, stop, started)?;
        if let Some(why) = ended.problem(&job) {
            return Err(why);
        }
        let answer = clean(&String::from_utf8_lossy(&ended.out)).trim().to_string();
        if answer.is_empty() { Err("it has answered nothing".into()) } else { Ok(answer) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(content: &str) -> Result<Vec<Agent>, String> {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join(FILE), content).unwrap();
        all(d.path()).map_err(|e| e.0)
    }

    fn sh(script: &str) -> Agent {
        Agent {
            name: "test".into(),
            command: ["/bin/sh", "-c", script].map(String::from).to_vec(),
            time: Duration::from_secs(20),
            memory_mb: 1000,
            protect: true,
        }
    }

    fn ask(a: &Agent, prompt: &str) -> Result<String, String> {
        a.ask(prompt, &[], &|| false, |_| {})
    }

    #[test]
    fn the_file_of_the_user() {
        let all = named(
            "[[agent]]\ncommand = [\"model\", \"-p\", \"{prompt}\"]\n\n[[agent]]\nname = \"slow\"\ncommand = [\"x\"]\n\
             time = \"10m\"\nmemory_mb = 500\n",
        )
        .unwrap();
        assert_eq!((all[0].name.as_str(), all[0].time.as_secs(), all[0].memory_mb), ("agent", 300, 4096));
        assert_eq!((all[1].name.as_str(), all[1].time.as_secs(), all[1].memory_mb), ("slow", 600, 500));
        assert!(
            all[0].protect && named("[[agent]]\ncommand = [\"x\"]\nprotect = false").unwrap()[0].protection().is_err()
        );
        assert!(named("").unwrap().is_empty());
        for (content, why) in [
            ("[[agent]]\nname = \"x\"", "command"),
            ("[[agent]]\ncommand = []", "has no command"),
            ("[[agent]]\ncommand = [\"\"]", "has no command"),
            ("[[agent]]\ncommand = \"rm -rf\"", "invalid type"),
            ("[[agent]]\nname = \"a b\"\ncommand = [\"x\"]", "may have"),
            ("[[agent]]\ncommand = [\"x\"]\n[[agent]]\ncommand = [\"y\"]", "two agents"),
            ("[[agent]]\ncommand = [\"x\"]\ntime = \"soon\"", "no time"),
            ("[[agent]]\ncommand = [\"x\"]\ntime = \"0s\"", "no time"),
            ("[[agent]]\ncommand = [\"x\"]\ntime = \"9999999999999999999h\"", "no time"),
            ("[[agent]]\ncommand = [\"x\"]\nmemory_mb = 1", "1 MB"),
            ("[[agent]]\ncommand = [\"x\"]\nkey = \"y\"", "unknown field"),
            ("[agent", "agents.toml"),
        ] {
            let e = named(content).unwrap_err();
            assert!(e.contains(why), "{content}: {e}");
        }
    }

    #[test]
    fn one_of_them_by_its_name() {
        let d = tempfile::tempdir().unwrap();
        let name = |n: Option<&str>| find(d.path(), n).map(|a| a.name).map_err(|e| e.0);
        assert!(name(None).unwrap_err().contains("no agent is named"));
        std::fs::write(d.path().join(FILE), "[[agent]]\ncommand = [\"x\"]\n[[agent]]\nname = \"b\"\ncommand = [\"y\"]")
            .unwrap();
        assert_eq!((name(None).unwrap(), name(Some("b")).unwrap()), ("agent".into(), "b".into()));
        assert!(name(Some("c")).unwrap_err().ends_with("names no such agent, but agent and b"));
    }

    #[test]
    fn a_text_goes_in_and_a_text_comes_out() {
        assert_eq!(ask(&sh("cat; printf '\\033[31m '"), "what?").unwrap(), "what?\u{fffd}[31m");
        let mut by_argument = sh("printf '%s|' \"$1\"; cat");
        by_argument.command.extend(["--".into(), "say {prompt}".into()]);
        assert_eq!(ask(&by_argument, "$(id) 'x' \"y\"").unwrap(), "say $(id) 'x' \"y\"|", "no shell reads it");
        let mut by_file = sh("cat \"$1\"; ls");
        by_file.command.extend(["--".into(), "{file}".into()]);
        assert_eq!(ask(&by_file, "what?").unwrap(), "what?prompt.txt");
        assert_eq!(ask(&sh("ls -A; echo done"), "x").unwrap(), "done", "the folder is empty");
    }

    #[test]
    fn a_program_that_fails_gives_a_reason_and_no_answer() {
        assert_eq!(
            ask(&sh("echo half; echo no key >&2; exit 4"), "x").unwrap_err(),
            "it ended with the code 4: no key"
        );
        assert_eq!(ask(&sh("true"), "x").unwrap_err(), "it has answered nothing");
        assert!(ask(&sh("yes"), "x").unwrap_err().starts_with("it wrote more than"));
        let nobody = Agent { command: vec!["no-such-program-here".into()], ..sh("") };
        assert!(nobody.program().is_none() && ask(&nobody, "x").unwrap_err().contains("is not there"));
        assert!(sh("").program().is_some());
        let slow = Agent { time: Duration::from_millis(300), ..sh("sleep 971") };
        assert!(ask(&slow, "x").unwrap_err().starts_with("it took longer"));
    }

    #[test]
    fn it_does_not_write_into_the_store() {
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("notice");
        std::fs::write(&file, "true").unwrap();
        let bad = sh(&format!("echo false > '{}'; echo done", file.display()));
        let answer = bad.ask("x", &[d.path()], &|| false, |_| {}).unwrap();
        let there = std::fs::read_to_string(&file).unwrap();
        assert_eq!((answer.as_str(), there == "true"), ("done", bad.protection().is_ok()));
        let trusted = Agent { protect: false, ..bad };
        trusted.ask("x", &[d.path()], &|| false, |_| {}).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "false\n");
    }
}
