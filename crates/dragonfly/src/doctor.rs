//! `dragonfly doctor`: what is here, what is missing, what it is needed for, and how to get it. It asks no server.

use dragonfly_core::{Failure, Store, now};
use dragonfly_model::{icio, market};
use dragonfly_sense::gdelt::{self, Stream};
use serde::{Deserialize, Serialize};

use crate::agents::{Agent, FILE};
use crate::sync::{self, SOURCES};
use crate::text::{count, size};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Ok,
    /// Missing, but a part of Dragonfly works without it.
    Optional,
    /// Nothing works before this is right.
    Wrong,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub state: State,
    pub what: String,
    pub detail: String,
}

/// Less than this is too little for the sources and the tables made of them.
const ROOM: u64 = 3 << 30;

/// Looks at everything. `opened` is the store, or why it does not open.
pub fn look(opened: &Result<Store, String>, agents: &Result<Vec<Agent>, Failure>, runs: usize) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut add = |state, what: &str, detail: String| out.push(Finding { state, what: what.into(), detail });
    let store = match opened {
        Ok(s) => s,
        Err(e) => {
            add(State::Wrong, "data", e.clone());
            return out;
        }
    };
    let root = store.root().display();
    match rustix::fs::statvfs(store.root()) {
        Ok(s) => {
            let free = s.f_bavail.saturating_mul(s.f_frsize);
            let state = if free < ROOM { State::Optional } else { State::Ok };
            let small =
                if free < ROOM { ", which is little: the sources and their tables take some gigabytes" } else { "" };
            add(state, "data", format!("{root}, {} free{small}", size(free)));
        }
        Err(e) => {
            add(State::Optional, "data", format!("{root}, and the system does not say how much room there is: {e}"))
        }
    }
    match store.audit_log(i64::MAX, 0).and_then(|_| store.moment()) {
        Ok(m) => add(State::Ok, "log", {
            let many = |n: i64, what| count(usize::try_from(n).unwrap_or(0), what);
            format!("whole, with {} and {} so far", many(m.documents, "document"), many(m.records, "record"))
        }),
        Err(e) => add(State::Wrong, "log", e.0),
    }
    match store.tables() {
        Ok(_) => add(State::Ok, "tables", "DuckDB opens them".into()),
        Err(e) => add(State::Wrong, "tables", e.0),
    }
    for s in &SOURCES {
        let get = format!("run dragonfly sync {}", s.name);
        let state = State::Optional;
        let what = format!("source {}", s.name);
        let stream = match s.name {
            "gdelt" => Some(Stream::English),
            "gdelt_translated" => Some(Stream::Translated),
            _ => None,
        };
        if let Some(stream) = stream {
            match gdelt::last_day(store, stream) {
                Ok(Some(day)) => add(State::Ok, &what, format!("events up to {day}")),
                Ok(None) => add(state, &what, format!("not here: {}. To get it, {get}", s.about)),
                Err(e) => add(State::Wrong, &what, e.0),
            }
            continue;
        }
        match sync::stored(store, s.name) {
            Ok(None) => add(state, &what, format!("not here: {}. To get it, {get}", s.about)),
            Ok(Some((has, fetched))) => {
                let days = (now().as_second() - fetched.as_second()) / 86_400;
                let age = match days {
                    ..=0 => "today".to_string(),
                    1 => "yesterday".into(),
                    n => format!("{n} days ago"),
                };
                add(State::Ok, &what, format!("{has}, fetched {age}"));
            }
            Err(e) => add(State::Wrong, &what, format!("{}. To get it again, {get}", e.0.trim_end_matches('.'))),
        }
    }
    // Files of one's own are nothing that anybody misses.
    for (source, what) in [(icio::SOURCE, "tables of the OECD"), (market::OWN, "series of your own")] {
        match store.documents_of(source) {
            Ok(d) if d.is_empty() => {}
            Ok(d) => add(State::Ok, what, count(d.len(), "file")),
            Err(e) => add(State::Wrong, what, e.0),
        }
    }
    match agents {
        Ok(all) if all.is_empty() => {
            let detail =
                format!("none is named, and only dragonfly investigate needs one: see docs/agents.md for {FILE}");
            add(State::Optional, "agents", detail);
        }
        Ok(all) => {
            for a in all {
                let what = format!("agent {}", a.name);
                match (a.program(), a.protection()) {
                    (None, _) => add(State::Wrong, &what, format!("its program {:?} is not there", a.command[0])),
                    (Some(p), Ok(by)) => {
                        add(State::Ok, &what, format!("{}, kept from writing into the store by {by}", p.display()));
                    }
                    (Some(p), Err(why)) => {
                        let detail =
                            format!("{}, and nothing keeps it from writing into the store: {why}", p.display());
                        add(State::Optional, &what, detail);
                    }
                }
            }
        }
        Err(e) => add(State::Wrong, "agents", e.0.clone()),
    }
    add(State::Ok, "runs", if runs == 0 { "none yet: try dragonfly demo".into() } else { count(runs, "run") });
    out
}

#[cfg(test)]
mod tests {
    use dragonfly_core::world::World;
    use dragonfly_core::{Fetch, Registry};
    use dragonfly_model::figaro;
    use dragonfly_sense::made_up;

    use super::*;

    #[test]
    fn a_source_is_there_when_it_can_be_read() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(d.path()).unwrap();
        let world = World::new(&store).and(made_up::world(d.path()).unwrap());
        let found = |what: &str| {
            let all = look(&Store::open(d.path()).map_err(|e| e.0), &Ok(vec![]), 0);
            all.into_iter().find(|f| f.what == format!("source {what}")).unwrap()
        };
        // The answer to the question which tables there are is no table.
        let _ = world.fetch(&figaro::release_request(figaro::NEWEST).unwrap());
        assert!(found("figaro").detail.starts_with("not here"), "{:?}", found("figaro"));
        let table = figaro::requests(figaro::NEWEST, figaro::Way::Whole).unwrap().remove(0);
        world.fetch(&table).unwrap();
        assert!(found("figaro").detail.starts_with("the year"), "{:?}", found("figaro"));
        assert!(
            found("ofac_sdn").detail.starts_with("not here") && found("eu_sanctions").detail.starts_with("not here")
        );
        let list = |r| world.fetch(&dragonfly_sense::registry::request(&world, r).unwrap()).unwrap();
        list(Registry::EuSanctions);
        assert!(found("eu_sanctions").detail.starts_with("the edition of "), "{:?}", found("eu_sanctions"));
        // Something has eaten the end of this file.
        let path = list(Registry::OfacSdn).path;
        let half = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, &half[..half.len() / 2]).unwrap();
        let broken = found("ofac_sdn");
        assert_eq!(broken.state, State::Wrong, "{broken:?}");
        assert!(broken.detail.contains("run dragonfly sync ofac_sdn"), "{broken:?}");
    }

    #[test]
    fn an_empty_store_is_fine_and_a_strange_one_is_not() {
        let d = tempfile::tempdir().unwrap();
        let look = |agents: &Result<Vec<Agent>, Failure>| look(&Store::open(d.path()).map_err(|e| e.0), agents, 0);
        let all = look(&Ok(vec![]));
        assert!(all.iter().all(|f| f.state != State::Wrong), "{all:?}");
        let missing: Vec<_> =
            all.iter().filter(|f| f.detail.starts_with("not here")).map(|f| f.what.as_str()).collect();
        assert_eq!(missing.len(), SOURCES.len());
        assert!(all.iter().any(|f| f.detail.contains("run dragonfly sync figaro")));
        let agent = |command: &str| {
            let file = format!("[[agent]]\ncommand = [\"{command}\"]");
            std::fs::write(d.path().join(FILE), file).unwrap();
            let found = look(&crate::agents::all(d.path())).into_iter().find(|f| f.what.starts_with("agent")).unwrap();
            (found.state, found.detail)
        };
        assert!(matches!(agent("sh"), (State::Ok | State::Optional, detail) if detail.contains("/sh, ")));
        assert_eq!(agent("no-such-program").0, State::Wrong);
        assert_eq!(agent("").0, State::Wrong);
        std::fs::write(d.path().join("state.sqlite"), "something else entirely, and long enough to be read").unwrap();
        let all = look(&Ok(vec![]));
        assert_eq!((all.len(), all[0].state), (1, State::Wrong));
    }
}
