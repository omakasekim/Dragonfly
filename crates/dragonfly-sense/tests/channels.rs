//! `docs/channels.md` is the table of the program, and not a copy that somebody has to keep in step.
//!
//! `DRAGONFLY_WRITE=1 cargo test -p dragonfly-sense --test channels` writes it anew.

use std::fmt::Write as _;

use dragonfly_core::Channel;
use dragonfly_sense::cameo::{self, Code};

const INTRO: &str = "\
# Which news counts in which channel

GDELT files every event under a code of CAMEO, a scheme from the early 2000s with 20 groups of codes. Dragonfly counts some of
them as tension, in four channels. Here is every base code of the scheme (three digits), its channel, and why. A code of four
digits goes with its base code; the few that do not stand under it.

The words are ours, because the codebook is not free for every use. This page is written by a test from the table that the
program uses (`crates/dragonfly-sense/data/cameo.csv`), so the two cannot drift apart.

Three things decided:

- **A step, and not a mood.** Criticism, accusations and demands go on between many countries every day. They would drown the
  few steps that matter, so they count nowhere.
- **Only what goes against the other side.** Relief from a sanction is news about sanctions, and still no blow.
- **One exception, and it has its price.** CAMEO does not know the word tariff. GDELT files most articles about duties under
  \"works together in the economy\", where trade deals are too. So 061 and 0311 count in `economic_trade`, and the answer of the
  program says how many of the articles come from there. [The trial](tension-trial/README.md) tells how that was found.
";

fn channel(c: &Code) -> &'static str {
    c.channel.map_or("none", Channel::as_str)
}

fn page() -> String {
    let mut out = INTRO.to_string();
    let base = || cameo::all().iter().filter(|c| c.code.len() == 3);
    let _ =
        write!(out, "\n| Channel | Base codes | Details that leave their base code for it |\n| --- | --- | --- |\n");
    for ch in Channel::ALL {
        let own = |c: &&Code| c.channel == Some(ch);
        let moved =
            |c: &&Code| c.code.len() == 4 && own(c) && cameo::exactly(&c.code[..3]).unwrap().channel != Some(ch);
        let list = |all: Vec<&str>| if all.is_empty() { "none".to_string() } else { all.join(", ") };
        let bases = list(base().filter(own).map(|c| c.code).collect());
        let _ = writeln!(
            out,
            "| `{}` | {bases} | {} |",
            ch.as_str(),
            list(cameo::all().iter().filter(moved).map(|c| c.code).collect())
        );
    }
    let nowhere = base().filter(|c| c.channel.is_none()).count();
    let _ = write!(out, "\n{nowhere} of the {} base codes count in no channel.\n", base().count());
    for c in cameo::all() {
        match c.code.len() {
            2 => {
                let _ = write!(
                    out,
                    "\n## {}: {}\n\n| Code | What happens | Channel | Why |\n| --- | --- | --- | --- |\n",
                    c.code, c.meaning
                );
            }
            4 if c.why.is_empty() => {}
            _ => {
                let _ = writeln!(out, "| {} | {} | {} | {} |", c.code, c.meaning, channel(c), c.why);
            }
        }
    }
    out
}

#[test]
fn the_page_about_the_channels_is_the_table_of_the_program() {
    let file = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/channels.md");
    if std::env::var_os("DRAGONFLY_WRITE").is_some() {
        std::fs::write(file, page()).unwrap();
    }
    let there = std::fs::read_to_string(file).unwrap_or_default();
    assert!(
        there == page(),
        "docs/channels.md is not what the table says: the first line of this file says how to write it"
    );
}
