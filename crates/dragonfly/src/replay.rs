//! Computes a run again and compares every byte.
//!
//! It happens in a fresh store that has the documents which the first one had at that time, and none of its results and
//! tables. The network is not asked. What comes out the same did not depend on anything that is not stored.

use serde::Serialize;
use serde_json::Value;

use dragonfly_core::{Failure, Store};

use crate::runs::{Run, Step};
use crate::text::{count, line};

/// Records that stages made from what they fetched, and that are no results: without them the tables cannot be made again.
pub const INPUTS: &[&str] = &[dragonfly_sense::gdelt::RECORD];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Same,
    /// The step had no result then, for this reason, so there is nothing to compare.
    HadNone(String),
    /// Where the first difference is, or why it could not be computed again.
    Different(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Compared {
    pub step: String,
    pub tool: String,
    pub outcome: Outcome,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Replay {
    pub steps: Vec<Compared>,
    /// If the run was made by another version of the program, its number: then a difference can be an improvement.
    pub other_version: Option<String>,
}

impl Replay {
    pub fn same(&self) -> bool {
        self.steps.iter().all(|s| !matches!(s.outcome, Outcome::Different(_)))
    }
}

/// Does one step in the store that it is given and returns the bytes of the result.
pub type Compute<'c> = dyn FnMut(&Store, &Step) -> Result<Vec<u8>, String> + 'c;

pub fn replay(run: &Run, store: &Store, compute: &mut Compute) -> Result<Replay, Failure> {
    let m = &run.manifest;
    if m.store != store.id()? {
        return Err(Failure(format!(
            "this run was computed with another folder of data than {}: name that one with --data",
            store.root().display()
        )));
    }
    let gone: Vec<&str> = {
        let mut out = vec![];
        for i in &m.inputs {
            let there = store.document_from(&i.sha256, &i.url)?;
            if there.is_none_or(|d| d.check().is_err()) {
                out.push(i.url.as_str());
            }
        }
        out
    };
    if let Some(first) = gone.first() {
        let n = count(gone.len(), "document");
        return Err(Failure(format!("{n} of this run are gone or were changed, the first is {first}")));
    }
    let mut out =
        Replay { steps: vec![], other_version: Some(m.dragonfly.clone()).filter(|v| v != env!("CARGO_PKG_VERSION")) };
    let Some(first) = m.steps.first() else { return Ok(out) };
    let fresh = store.as_of(first.moment, INPUTS)?;
    for step in &m.steps {
        fresh.go_on_to(step.moment, INPUTS)?;
        let then = run.result(step)?;
        let had: Value = serde_json::from_slice(&then).unwrap_or(Value::Null);
        let outcome = match had.get("unknown").and_then(Value::as_str) {
            Some(why) => Outcome::HadNone(why.into()),
            None => match compute(&fresh, step) {
                Ok(again) if again == then => Outcome::Same,
                Ok(again) => {
                    let again: Value = serde_json::from_slice(&again).unwrap_or(Value::Null);
                    let where_ = difference(&had, &again, "").unwrap_or_else(|| "only the way it is written".into());
                    Outcome::Different(where_)
                }
                Err(why) => Outcome::Different(format!("it could not be computed again: {why}")),
            },
        };
        out.steps.push(Compared { step: step.name.clone(), tool: step.tool.clone(), outcome });
    }
    Ok(out)
}

/// The first place at which two results differ, as a JSON pointer with both values.
fn difference(then: &Value, now: &Value, at: &str) -> Option<String> {
    let into = |key: &str| format!("{at}/{}", key.replace('~', "~0").replace('/', "~1"));
    match (then, now) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: std::collections::BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            keys.into_iter()
                .find_map(|k| difference(a.get(k).unwrap_or(&Value::Null), b.get(k).unwrap_or(&Value::Null), &into(k)))
        }
        (Value::Array(a), Value::Array(b)) => {
            let first = a.iter().zip(b).enumerate().find_map(|(i, (a, b))| difference(a, b, &into(&i.to_string())));
            first.or_else(|| (a.len() != b.len()).then(|| format!("{at}: {} entries became {}", a.len(), b.len())))
        }
        _ if then == now => None,
        _ => {
            let short = |v: &Value| line(&v.to_string(), 100);
            Some(format!("{}: {} became {}", if at.is_empty() { "/" } else { at }, short(then), short(now)))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::runs::pretty;

    #[test]
    fn differences_are_named() {
        let a = json!({"a/b": [1, {"x": 1.5}], "c": 1});
        assert_eq!(difference(&a, &a, ""), None);
        let not = |b: Value| difference(&a, &b, "").unwrap();
        assert_eq!(not(json!({"a/b": [1, {"x": 1.25}], "c": 1})), "/a~1b/1/x: 1.5 became 1.25");
        assert_eq!(not(json!({"a/b": [1], "c": 1})), "/a~1b: 2 entries became 1");
        assert_eq!(not(json!({"a/b": [1, {"x": 1.5}]})), "/c: 1 became null");
        assert_eq!(not(json!([])).matches("became").count(), 1);
    }

    /// Steps that read a document, and one that remembers what it has seen.
    fn read(store: &Store, step: &Step) -> Result<Vec<u8>, String> {
        let url = step.arguments["url"].as_str().ok_or("no url")?;
        let d = store.latest(url).map_err(|e| e.0)?.ok_or("it is not there")?.document;
        let text = d.text(100).map_err(|e| e.to_string())?;
        Ok(pretty(&json!({"text": text, "sources": [d.provenance]})))
    }

    #[test]
    fn a_step_sees_what_was_there_at_its_time_and_nothing_later() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(&d.path().join("data")).unwrap();
        let (a, id) = ("https://example.org/a", "shk_1".parse().unwrap());
        let held = crate::runs::Held::take(d.path(), "shk_1").unwrap();
        let mut run = Run::begin(&held, &store, &id, false, json!({})).unwrap();
        let mut results = vec![];
        for (name, text) in [("one", "first"), ("two", "second")] {
            store.keep_bytes(text.as_bytes(), "test", a, "CC0").unwrap();
            let moment = store.moment().unwrap();
            let mut step = Step {
                name: name.into(),
                tool: "read".into(),
                arguments: json!({"url": a}),
                moment,
                file: String::new(),
                sha256: dragonfly_core::ContentHash::of(b""),
            };
            let json = read(&store, &step).unwrap();
            step.arguments = json!({"url": a});
            run.add(name, "read", step.arguments, moment, &json).unwrap();
            results.push(serde_json::from_slice(&json).unwrap());
        }
        run.add(
            "three",
            "read",
            json!({"url": "https://example.org/b"}),
            store.moment().unwrap(),
            b"{\"unknown\": \"no\"}",
        )
        .unwrap();
        run.end(crate::runs::sources(&results)).unwrap();
        store.keep_bytes(b"third", "test", a, "CC0").unwrap();
        let outcomes = |r: &Replay| r.steps.iter().map(|s| s.outcome.clone()).collect::<Vec<_>>();
        let r = replay(&run, &store, &mut read).unwrap();
        assert_eq!(outcomes(&r), [Outcome::Same, Outcome::Same, Outcome::HadNone("no".into())]);
        assert!(r.same() && r.other_version.is_none());

        // Something that depends on more than the documents is found.
        let mut calls = 0;
        let r = replay(&run, &store, &mut |s, step| {
            calls += 1;
            let mut v: Value = serde_json::from_slice(&read(s, step)?).unwrap();
            v["calls"] = json!(calls);
            Ok(pretty(&v))
        });
        let r = r.unwrap();
        assert!(!r.same());
        assert_eq!(r.steps[1].outcome, Outcome::Different("/calls: null became 2".into()));

        let other = Store::open(&d.path().join("other")).unwrap();
        assert!(replay(&run, &other, &mut read).unwrap_err().0.contains("another folder of data"));
        let path = store.latest(a).unwrap().unwrap().document.path;
        assert!(path.exists());
        let first = store.document(&dragonfly_core::ContentHash::of(b"first")).unwrap().unwrap().path;
        std::fs::remove_file(&first).unwrap();
        std::fs::write(&first, "fir5t").unwrap();
        assert!(replay(&run, &store, &mut read).unwrap_err().0.contains("were changed"));
    }
}
