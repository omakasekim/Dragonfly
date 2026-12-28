//! What every command needs to talk to whoever has called it.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::atomic::AtomicBool;

use dragonfly_core::Failure;
use serde::Serialize;
use serde_json::Value;

use super::YES;
use crate::doc::Block;
use crate::mcp::{Job, MAX_LINE};
use crate::terminal::Terminal;
use crate::text::line;

/// Prints to standard output. Whoever reads it may have seen enough and gone, as `head` does: then there is no more to do.
pub fn print(s: &str) {
    if std::io::stdout().write_all(s.as_bytes()).and_then(|()| std::io::stdout().flush()).is_err() {
        std::process::exit(i32::from(YES));
    }
}

pub fn print_json<T: Serialize>(v: &T) {
    print(&String::from_utf8_lossy(&crate::runs::pretty(v)));
}

pub fn show(blocks: &[Block]) {
    print(&Terminal::of_stdout().show(blocks));
}

/// One line on standard error that is written over and over, if somebody looks at it.
pub struct Ticker(std::cell::Cell<Option<std::time::Instant>>);

impl Ticker {
    pub fn new() -> Ticker {
        Ticker(std::cell::Cell::new(None))
    }

    pub fn tell(&self, what: &str) {
        let soon = self.0.get().is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(100));
        if std::io::stderr().is_terminal() && !soon {
            self.0.set(Some(std::time::Instant::now()));
            let _ = write!(std::io::stderr(), "\r\x1b[K{}", line(what, 100));
        }
    }

    pub fn clear(&self) {
        if self.0.take().is_some() {
            let _ = write!(std::io::stderr(), "\r\x1b[K");
        }
    }
}

/// Runs something with a line that tells what is going on.
pub fn with_ticker<T>(f: impl FnOnce(&Job) -> T) -> T {
    let (ticker, never) = (Ticker::new(), AtomicBool::new(false));
    let done = f(&Job::new(&never, &|what| ticker.tell(what)));
    ticker.clear();
    done
}

/// Whether something may be fetched: `yes` if that was said with the command, or else whoever sits at the terminal is asked.
pub fn may_fetch(yes: bool) -> Result<bool, Failure> {
    if yes {
        return Ok(true);
    }
    if !std::io::stdin().is_terminal() {
        return Err("nothing was fetched: nobody is here to say yes. With --yes it does not ask".into());
    }
    let _ = write!(std::io::stderr(), "Fetch this? [y/N] ");
    let mut answer = String::new();
    let read = std::io::stdin().read_line(&mut answer).is_ok();
    let may = read && matches!(answer.trim().to_lowercase().as_str(), "y" | "yes");
    if !may {
        say("Nothing was fetched.");
    }
    Ok(may)
}

/// A line on standard error that stays.
pub fn say(what: &str) {
    let _ = writeln!(std::io::stderr(), "{}", line(what, 2000));
}

/// JSON that somebody has typed.
pub fn parse(what: &str, text: &str) -> Result<Value, Failure> {
    serde_json::from_str(text).map_err(|e| Failure(format!("{what}: this is no JSON: {e}")))
}

fn utf8(what: &str, bytes: Vec<u8>) -> Result<String, Failure> {
    String::from_utf8(bytes).map_err(|_| Failure(format!("{what} is not UTF-8")))
}

/// JSON from standard input.
pub fn stdin() -> Result<Value, Failure> {
    let what = "standard input";
    parse(what, &utf8(what, crate::text::read_all(std::io::stdin().lock(), MAX_LINE as u64)?)?)
}

/// JSON from a file.
pub fn file(path: &Path) -> Result<Value, Failure> {
    let what = path.display().to_string();
    parse(&what, &utf8(&what, crate::text::read(path, MAX_LINE as u64)?)?)
}
