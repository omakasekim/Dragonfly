//! `dragonfly example`: a case from the literature, done again from the public statistics.

use std::path::Path;

use dragonfly_core::{Failure, Store};
use dragonfly_trace::roundabout::{Roundabout, roundabout};
use serde_json::json;

use super::out::{may_fetch, print_json, say, with_ticker};
use super::{Here, NO, YES};
use crate::runs::pretty;

pub fn run(here: &Here, folder: &Path, yes: bool) -> Result<u8, Failure> {
    if here.made_up {
        return Err("this case is real, and the made-up world knows nothing about it".into());
    }
    let e = here.engine("user")?;
    if !here.offline {
        say(
            "This needs some 150 answers of UN Comtrade, some twenty of Eurostat and the European Central Bank, and no key.",
        );
        say(
            "UN Comtrade takes about twenty seconds for each, so it is an hour. What is stored is not asked for again.",
        );
        if !may_fetch(yes)? {
            return Ok(NO);
        }
    }
    let found = with_ticker(|job| e.with(job, |c| roundabout(c.store, c.fetch, &|what| job.tell(what))))?;
    let written = write(&found, &e.store, folder)?;
    e.store.audit("user", "example", json!({"sources": found.sources.len()}))?;
    if here.json {
        print_json(&found);
    }
    for file in written {
        say(&format!("written: {file}"));
    }
    Ok(YES)
}

fn write(found: &Roundabout, store: &Store, folder: &Path) -> Result<Vec<String>, Failure> {
    std::fs::create_dir_all(folder).map_err(|e| Failure(format!("{}: {e}", folder.display())))?;
    let mut out = Vec::new();
    for (name, content) in [
        ("roundabout.md", found.markdown().into_bytes()),
        ("roundabout.csv", found.answers(store)?.into_bytes()),
        ("roundabout.json", pretty(found)),
    ] {
        let file = folder.join(name);
        std::fs::write(&file, content).map_err(|e| Failure(format!("{}: {e}", file.display())))?;
        out.push(file.display().to_string());
    }
    Ok(out)
}
