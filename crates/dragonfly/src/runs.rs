//! A run: the folder `runs/<shock_id>/` with every result, and with what somebody needs to compute it again.
//!
//! `run.json` names the steps in their order: which tool was called with which arguments, how far the store was then, and
//! the hash of the result. It is written after every step, so a run that was killed can go on where it was.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use dragonfly_core::{ContentHash, Failure, Moment, Provenance, ShockId, Store, Timestamp, now};

use crate::text;

pub const MANIFEST: &str = "run.json";
/// Of one file of a run.
const MAX: u64 = 256 << 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Step {
    /// Such as `demand`. No two steps of a run have the same.
    pub name: String,
    pub tool: String,
    pub arguments: Value,
    /// How far the store was when it was done: whoever computes it again must not see anything later.
    pub moment: Moment,
    pub file: String,
    pub sha256: ContentHash,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    /// The version of the program.
    pub dragonfly: String,
    pub shock_id: ShockId,
    /// Whether all of it happened in the made-up world.
    pub made_up: bool,
    /// [`Store::id`] of the store in which it was computed.
    pub store: String,
    /// What was asked for: the proposed shock, and how to compute it.
    pub asked: Value,
    pub begun: Timestamp,
    /// Missing as long as it goes on, or if it was killed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended: Option<Timestamp>,
    pub steps: Vec<Step>,
    /// Everything that the results name as a source, once.
    pub inputs: Vec<Provenance>,
    /// The other files, which are only made from the steps.
    pub files: BTreeMap<String, ContentHash>,
}

#[derive(Debug)]
pub struct Run {
    pub path: PathBuf,
    pub manifest: Manifest,
}

impl Run {
    /// The run in `runs/<shock_id>` that was broken off, if it was asked for in the same way and can go on.
    pub fn broken_off(runs: &Path, store: &Store, shock_id: &ShockId, asked: &Value) -> Result<Option<Run>, Failure> {
        let Ok(run) = Run::open(runs, shock_id.as_str()) else { return Ok(None) };
        let m = &run.manifest;
        let same = m.ended.is_none()
            && m.dragonfly == env!("CARGO_PKG_VERSION")
            && m.store == store.id()?
            && m.shock_id == *shock_id
            && m.asked == *asked;
        Ok(same.then_some(run))
    }

    /// Begins a run in `runs/<shock_id>`. One that is there already is kept under the name `<shock_id>.<time of its begin>`.
    pub fn begin(runs: &Path, store: &Store, shock_id: &ShockId, made_up: bool, asked: Value) -> Result<Run, Failure> {
        let path = runs.join(shock_id.as_str());
        let say = |e: std::io::Error| Failure(format!("{}: {e}", path.display()));
        if path.exists() && fs::read_dir(&path).map_err(say)?.next().is_some() {
            let old = read_manifest(&path).map_err(|e| {
                Failure(format!("{} is there already, and it is no run of Dragonfly: {e}", path.display()))
            })?;
            let when = old.begun.strftime("%Y%m%dT%H%M%SZ");
            let mut to = runs.join(format!("{shock_id}.{when}"));
            for n in 2.. {
                if !to.exists() {
                    break;
                }
                to = runs.join(format!("{shock_id}.{when}.{n}"));
            }
            fs::rename(&path, &to).map_err(say)?;
        }
        let manifest = Manifest {
            dragonfly: env!("CARGO_PKG_VERSION").into(),
            shock_id: shock_id.clone(),
            made_up,
            store: store.id()?,
            asked,
            begun: now(),
            ended: None,
            steps: vec![],
            inputs: vec![],
            files: BTreeMap::new(),
        };
        let run = Run { path, manifest };
        run.save()?;
        Ok(run)
    }

    /// Reads a run, by its folder or by its name in `runs`, and looks whether its files are still what they were.
    pub fn open(runs: &Path, name: &str) -> Result<Run, Failure> {
        let given = PathBuf::from(name);
        let path = if given.join(MANIFEST).is_file() { given } else { runs.join(name) };
        let run = Run { manifest: read_manifest(&path)?, path };
        for s in &run.manifest.steps {
            run.bytes(&s.file, &s.sha256)?;
        }
        Ok(run)
    }

    /// The names of the runs in a folder, the last one first.
    pub fn all(runs: &Path) -> Vec<(String, Manifest)> {
        let Ok(there) = fs::read_dir(runs) else { return vec![] };
        let names = there.flatten().filter_map(|e| e.file_name().into_string().ok());
        let mut out: Vec<_> = names.filter_map(|n| Some((n.clone(), read_manifest(&runs.join(n)).ok()?))).collect();
        out.sort_by(|a, b| (b.1.begun, &b.0).cmp(&(a.1.begun, &a.0)));
        out
    }

    fn save(&self) -> Result<(), Failure> {
        text::write(&self.path.join(MANIFEST), &pretty(&self.manifest))
    }

    fn bytes(&self, file: &str, hash: &ContentHash) -> Result<Vec<u8>, Failure> {
        let plain = |p: &str| !p.is_empty() && !p.starts_with('.') && !p.contains(['\\', ':']);
        if !file.split('/').all(plain) {
            return Err(Failure(format!("{}: it names the file {file:?}", self.path.join(MANIFEST).display())));
        }
        let path = self.path.join(file);
        let bytes = text::read(&path, MAX)?;
        if ContentHash::of(&bytes) != *hash {
            return Err(Failure(format!("{} is no longer what this run wrote: its hash is another", path.display())));
        }
        Ok(bytes)
    }

    pub fn step(&self, name: &str) -> Option<&Step> {
        self.manifest.steps.iter().find(|s| s.name == name)
    }

    /// Writes the result of a step and then the manifest that speaks of it.
    pub fn add(
        &mut self,
        name: &str,
        tool: &str,
        arguments: Value,
        moment: Moment,
        json: &[u8],
    ) -> Result<(), Failure> {
        if self.step(name).is_some() {
            return Err(Failure(format!("this run already has a step {name}")));
        }
        let file = format!("steps/{:02}-{name}.json", self.manifest.steps.len() + 1);
        text::write(&self.path.join(&file), json)?;
        let sha256 = ContentHash::of(json);
        self.manifest.steps.push(Step { name: name.into(), tool: tool.into(), arguments, moment, file, sha256 });
        self.save()
    }

    /// Forgets a step and all that came after it, because they are to be done anew.
    pub fn forget_from(&mut self, name: &str) -> Result<(), Failure> {
        let Some(at) = self.manifest.steps.iter().position(|s| s.name == name) else { return Ok(()) };
        let gone = self.manifest.steps.split_off(at);
        self.save()?;
        // Nobody names them any more. If one cannot be removed, it only lies there.
        gone.iter().for_each(|s| drop(fs::remove_file(self.path.join(&s.file))));
        Ok(())
    }

    /// The bytes of the result of a step.
    pub fn result(&self, step: &Step) -> Result<Vec<u8>, Failure> {
        self.bytes(&step.file, &step.sha256)
    }

    /// A file that was made from the steps, if it is there and still what the run wrote.
    pub fn file(&self, file: &str) -> Result<Option<Vec<u8>>, Failure> {
        self.manifest.files.get(file).map(|hash| self.bytes(file, hash)).transpose()
    }

    /// The result of a step. `None` if the run has no such step.
    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>, Failure> {
        let Some(step) = self.step(name) else { return Ok(None) };
        let bytes = self.result(step)?;
        let v = serde_json::from_slice(&bytes);
        v.map(Some).map_err(|e| Failure(format!("{}: {e}", self.path.join(&step.file).display())))
    }

    /// Writes a file that is only made from the steps, in the place of the one that was there.
    pub fn write(&mut self, file: &str, bytes: &[u8]) -> Result<PathBuf, Failure> {
        let path = self.path.join(file);
        text::write(&path, bytes)?;
        self.manifest.files.insert(file.into(), ContentHash::of(bytes));
        self.save()?;
        Ok(path)
    }

    pub fn end(&mut self, inputs: Vec<Provenance>) -> Result<(), Failure> {
        self.manifest.inputs = inputs;
        self.manifest.ended = Some(now());
        self.save()
    }
}

fn read_manifest(path: &Path) -> Result<Manifest, Failure> {
    let path = path.join(MANIFEST);
    serde_json::from_slice(&text::read(&path, MAX)?).map_err(|e| Failure(format!("{}: {e}", path.display())))
}

/// JSON as it stands in the files of a run: the fields in the order of the type, and a line at the end. The hashes are over
/// these bytes.
pub fn pretty<T: Serialize>(v: &T) -> Vec<u8> {
    let mut out = serde_json::to_vec_pretty(v).expect("plain data");
    out.push(b'\n');
    out
}

/// Every source that stands anywhere in a result, once, in the order of their addresses.
pub fn sources(results: &[Value]) -> Vec<Provenance> {
    fn look(v: &Value, out: &mut BTreeMap<(String, ContentHash), Provenance>) {
        match v {
            Value::Object(o) => {
                if o.contains_key("sha256") && o.contains_key("licence") {
                    if let Ok(p) = serde_json::from_value::<Provenance>(v.clone()) {
                        out.insert((p.url.clone(), p.sha256), p);
                    }
                    return;
                }
                o.values().for_each(|v| look(v, out));
            }
            Value::Array(a) => a.iter().for_each(|v| look(v, out)),
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    results.iter().for_each(|r| look(r, &mut out));
    out.into_values().collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn place() -> (tempfile::TempDir, Store, ShockId) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("data")).unwrap();
        (d, s, "shk_1".parse().unwrap())
    }

    #[test]
    fn a_run_comes_back_and_changes_are_noticed() {
        let (d, store, id) = place();
        let runs = d.path().join("runs");
        let mut r = Run::begin(&runs, &store, &id, true, json!({})).unwrap();
        let at = store.moment().unwrap();
        r.add("demand", "run_icio_contagion", json!({"shock_id": "shk_1"}), at, &pretty(&json!({"loss": -1.5})))
            .unwrap();
        assert!(r.add("demand", "x", json!({}), at, b"{}").is_err(), "one name, one step");
        r.write("BRIEF.md", b"text").unwrap();
        let there = Run::open(&runs, "shk_1").unwrap();
        assert!(there.manifest.ended.is_none(), "it can be read while it goes on");
        assert_eq!(there.manifest, r.manifest);
        r.end(vec![]).unwrap();
        assert_eq!(
            Run::open(&runs, runs.join("shk_1").to_str().unwrap()).unwrap().manifest,
            r.manifest,
            "by its folder"
        );
        assert_eq!(there.read::<Value>("demand").unwrap(), Some(json!({"loss": -1.5})));
        assert_eq!(there.read::<Value>("supply").unwrap(), None);
        let file = r.path.join("steps/01-demand.json");
        fs::write(&file, fs::read_to_string(&file).unwrap().replace("1.5", "2.5")).unwrap();
        assert!(Run::open(&runs, "shk_1").unwrap_err().0.contains("its hash is another"));
    }

    #[test]
    fn an_earlier_run_is_kept_and_other_folders_are_left_alone() {
        let (d, store, id) = place();
        let runs = d.path().join("runs");
        for _ in 0..3 {
            Run::begin(&runs, &store, &id, false, json!({})).unwrap();
        }
        assert_eq!(Run::all(&runs).len(), 3);
        assert!(Run::all(&runs).iter().any(|r| r.0 == "shk_1"));
        let other: ShockId = "shk_2".parse().unwrap();
        text::write(&runs.join("shk_2/letters.txt"), b"mine").unwrap();
        assert!(Run::begin(&runs, &store, &other, false, json!({})).unwrap_err().0.contains("no run of Dragonfly"));
        assert_eq!(fs::read(runs.join("shk_2/letters.txt")).unwrap(), b"mine");
    }

    #[test]
    fn what_was_broken_off_goes_on_if_it_is_the_same() {
        let (d, store, id) = place();
        let asked = json!({"watch": 3});
        let there = |asked: &Value| Run::broken_off(d.path(), &store, &id, asked).unwrap();
        assert!(there(&asked).is_none(), "there is none");
        let mut r = Run::begin(d.path(), &store, &id, false, asked.clone()).unwrap();
        for name in ["a", "b", "c"] {
            r.add(name, "t", json!({}), Moment::default(), b"{}").unwrap();
        }
        let mut again = there(&asked).unwrap();
        assert_eq!(again.manifest.steps.len(), 3);
        again.forget_from("b").unwrap();
        again.add("b", "t", json!({"x": 1}), Moment::default(), b"{}").unwrap();
        assert_eq!(
            there(&asked).unwrap().manifest.steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["a", "b"]
        );
        assert!(there(&json!({"watch": 4})).is_none(), "somebody wants another");
        let other = Store::open(&d.path().join("other")).unwrap();
        assert!(Run::broken_off(d.path(), &other, &id, &asked).unwrap().is_none(), "with other data");
        again.end(vec![]).unwrap();
        assert!(there(&asked).is_none(), "it is done");
    }

    #[test]
    fn a_manifest_cannot_name_files_elsewhere() {
        let (d, store, id) = place();
        let mut r = Run::begin(d.path(), &store, &id, false, json!({})).unwrap();
        r.add("a", "t", json!({}), Moment::default(), b"{}").unwrap();
        for bad in ["../data/state.sqlite", "/etc/hosts", "steps/../../x", "", "a//b", ".hidden"] {
            r.manifest.steps[0].file = bad.into();
            r.save().unwrap();
            assert!(Run::open(d.path(), "shk_1").unwrap_err().0.contains("it names the file"), "{bad}");
        }
    }

    #[test]
    fn sources_are_found_wherever_they_stand() {
        let p = |url: &str| Provenance {
            source: "s".into(),
            url: url.into(),
            fetched_at: "2026-12-28T00:00:00Z".parse().unwrap(),
            last_modified: None,
            sha256: ContentHash::of(url.as_bytes()),
            bytes: 1,
            licence: "none".into(),
        };
        let results = [json!({"a": [{"sources": [p("b"), p("a")]}]}), json!({"sources": [p("a")], "sha256": "x"})];
        assert_eq!(sources(&results), [p("a"), p("b")]);
    }
}
