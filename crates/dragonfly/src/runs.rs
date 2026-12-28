//! A run: the folder `runs/<shock_id>/` with every result, and with what somebody needs to compute it again.
//!
//! `run.json` names the steps in their order: which tool was called with which arguments, how far the store was then, and
//! the hash of the result. It is written after every step, so a run that was killed can go on where it was.
//!
//! Only one Dragonfly at a time writes into it, and that one holds a locked file beside the folder.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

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

/// The right to write into the folder of a run. Nobody else has it until the last copy of this is dropped or the process ends,
/// however it ends.
#[derive(Clone, Debug)]
pub struct Held(Arc<Lock>);

#[derive(Debug)]
struct Lock {
    /// That of the run.
    folder: PathBuf,
    /// It lies beside the folder and not in it: an earlier run is moved away with all that is in it.
    path: PathBuf,
    /// Whether the folder of all runs was made for it.
    made: bool,
    _file: File,
}

impl Held {
    /// Takes `runs/<name>`, whether there is a run or not.
    pub fn take(runs: &Path, name: &str) -> Result<Held, Failure> {
        Held::of(runs.join(name))
    }

    fn of(folder: PathBuf) -> Result<Held, Failure> {
        let say = |e: std::io::Error| Failure(format!("{}: {e}", folder.display()));
        let folder = match folder.file_name() {
            Some(_) => folder,
            // Such as `.`, which does not say beside what the file has to lie.
            None => folder.canonicalize().map_err(say)?,
        };
        let say = |e: std::io::Error| Failure(format!("{}: {e}", folder.display()));
        let name = folder.file_name().unwrap_or_default().to_string_lossy();
        let path = folder.with_file_name(format!(".{name}.lock"));
        let runs = path.parent().unwrap_or(Path::new(""));
        let busy = || std::io::Error::other("another Dragonfly is at work on it");
        let (mut made, mut why) = (false, busy());
        // A process that is just being started holds the lock for a moment, too: hence more than one try. And whoever else had
        // made the folder of all runs may just be removing it, for which each system has other errors.
        for tries in 0..=20 {
            if tries > 0 {
                std::thread::sleep(Duration::from_millis(25));
            }
            made |= !runs.as_os_str().is_empty() && !runs.exists();
            match lock(&path) {
                Ok(Some(file)) => return Ok(Held(Arc::new(Lock { folder, path, made, _file: file }))),
                Ok(None) => why = busy(),
                Err(e) => why = e,
            }
        }
        Err(say(why))
    }
}

/// Locks a file that is only there as long as somebody has it. `None` if somebody else does.
fn lock(path: &Path) -> std::io::Result<Option<File>> {
    fs::create_dir_all(path.parent().unwrap_or(Path::new("")))?;
    let file = OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(None),
        Err(TryLockError::Error(e)) => return Err(e),
    }
    // Whoever had it has removed it in the end, and by now somebody else may have locked a new one.
    let ours = file.metadata()?;
    let same = fs::metadata(path).is_ok_and(|now| (now.dev(), now.ino()) == (ours.dev(), ours.ino()));
    Ok(same.then_some(file))
}

impl Drop for Lock {
    fn drop(&mut self) {
        // It is still locked. Whoever waits for it sees that it is gone, and takes a new one.
        let _ = fs::remove_file(&self.path);
        if self.made {
            // This works only if the folder is empty: nothing has come of the run, and nobody else is just beginning one.
            let _ = self.path.parent().map(fs::remove_dir);
        }
    }
}

#[derive(Debug)]
pub struct Run {
    pub path: PathBuf,
    pub manifest: Manifest,
    /// `None`: it was opened to be read, and nothing can be written into it.
    held: Option<Held>,
}

impl Run {
    /// The run that was broken off in the place that we hold, if it was asked for in the same way and can go on.
    pub fn broken_off(held: &Held, store: &Store, shock_id: &ShockId, asked: &Value) -> Result<Option<Run>, Failure> {
        let Ok(run) = Run::at(held.0.folder.clone(), Some(held.clone())) else { return Ok(None) };
        let m = &run.manifest;
        let same = m.ended.is_none()
            && m.dragonfly == env!("CARGO_PKG_VERSION")
            && m.store == store.id()?
            && m.shock_id == *shock_id
            && m.asked == *asked;
        Ok(same.then_some(run))
    }

    /// Begins a run in the place that we hold. One that is there already is kept under the name `<shock_id>.<time of its begin>`.
    pub fn begin(held: &Held, store: &Store, shock_id: &ShockId, made_up: bool, asked: Value) -> Result<Run, Failure> {
        let path = held.0.folder.clone();
        let say = |e: std::io::Error| Failure(format!("{}: {e}", path.display()));
        if path.exists() && fs::read_dir(&path).map_err(say)?.next().is_some() {
            let old = read_manifest(&path).map_err(|e| {
                Failure(format!("{} is there already, and it is no run of Dragonfly: {e}", path.display()))
            })?;
            let when = old.begun.strftime("%Y%m%dT%H%M%SZ");
            let mut to = path.with_file_name(format!("{shock_id}.{when}"));
            for n in 2.. {
                if !to.exists() {
                    break;
                }
                to = path.with_file_name(format!("{shock_id}.{when}.{n}"));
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
        let run = Run { path, manifest, held: Some(held.clone()) };
        run.save()?;
        Ok(run)
    }

    /// Opens a run to read it, by its folder or by its name in `runs`.
    pub fn open(runs: &Path, name: &str) -> Result<Run, Failure> {
        Run::at(folder(runs, name), None)
    }

    /// Opens a run to write into it.
    pub fn take(runs: &Path, name: &str) -> Result<Run, Failure> {
        let path = folder(runs, name);
        // What is not there is not locked either.
        read_manifest(&path)?;
        let held = Held::of(path.clone())?;
        // Read only now: before, somebody else could still write into it.
        Run::at(path, Some(held))
    }

    /// Reads the run in a folder, and looks whether its files are still what they were.
    fn at(path: PathBuf, held: Option<Held>) -> Result<Run, Failure> {
        let run = Run { manifest: read_manifest(&path)?, path, held };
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

    /// Whether we may write into the folder.
    fn ours(&self) -> Result<(), Failure> {
        match self.held {
            Some(_) => Ok(()),
            None => Err(Failure(format!("{}: it was only opened to be read", self.path.display()))),
        }
    }

    /// What to say if the type of a result does not fit to it. Its hash is that of the run, so nobody has changed it.
    pub fn from_another_version(&self, file: &str, why: impl std::fmt::Display) -> Failure {
        let (path, id) = (self.path.join(file), &self.manifest.shock_id);
        Failure(format!(
            "{}: {why}. Another version of Dragonfly has written it: dragonfly run {id} computes it anew",
            path.display()
        ))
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
        self.ours()?;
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
        self.ours()?;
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
        serde_json::from_slice(&bytes).map(Some).map_err(|e| self.from_another_version(&step.file, e))
    }

    /// Writes a file that is only made from the steps, in the place of the one that was there.
    pub fn write(&mut self, file: &str, bytes: &[u8]) -> Result<PathBuf, Failure> {
        self.ours()?;
        let path = self.path.join(file);
        text::write(&path, bytes)?;
        self.manifest.files.insert(file.into(), ContentHash::of(bytes));
        self.save()?;
        Ok(path)
    }

    pub fn end(&mut self, inputs: Vec<Provenance>) -> Result<(), Failure> {
        self.ours()?;
        self.manifest.inputs = inputs;
        self.manifest.ended = Some(now());
        self.save()
    }
}

/// The folder that somebody means by a path or by a name in `runs`.
fn folder(runs: &Path, name: &str) -> PathBuf {
    let given = PathBuf::from(name);
    if given.join(MANIFEST).is_file() { given } else { runs.join(name) }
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

    fn hold(runs: &Path) -> Held {
        Held::take(runs, "shk_1").unwrap()
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut all: Vec<String> =
            fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        all.sort();
        all
    }

    /// Two that write into the same folder would take each other's results for damaged ones.
    #[test]
    fn only_one_at_a_time_writes_into_a_run() {
        let (d, store, id) = place();
        let runs = d.path().join("runs");
        let held = hold(&runs);
        let mut r = Run::begin(&held, &store, &id, true, json!({})).unwrap();
        r.add("demand", "t", json!({}), Moment::default(), b"{}").unwrap();
        let before = fs::read(runs.join("shk_1/run.json")).unwrap();
        // By whatever name somebody calls it.
        let inside = runs.join("shk_1/steps/..");
        let busy = |e: Failure| assert!(e.0.ends_with("shk_1: another Dragonfly is at work on it"), "{}", e.0);
        busy(Held::take(&runs, "shk_1").unwrap_err());
        busy(Run::take(&runs, "shk_1").unwrap_err());
        busy(Run::take(d.path(), inside.to_str().unwrap()).unwrap_err());
        // Everybody can read it, and nobody writes into what was opened for that.
        let mut read = Run::open(&runs, "shk_1").unwrap();
        for wrote in [
            read.add("supply", "t", json!({}), Moment::default(), b"{}"),
            read.write("BRIEF.md", b"text").map(drop),
            read.forget_from("demand"),
            read.end(vec![]),
        ] {
            assert!(wrote.unwrap_err().0.ends_with("it was only opened to be read"));
        }
        assert_eq!(fs::read(runs.join("shk_1/run.json")).unwrap(), before);
        assert_eq!(names(&runs.join("shk_1")), ["run.json", "steps"]);
        // Another shock is nobody's business, and the file is no run.
        drop(Held::take(&runs, "shk_2").unwrap());
        assert_eq!((names(&runs), Run::all(&runs).len()), (vec![".shk_1.lock".to_string(), "shk_1".into()], 1));
        // It ends with the last one who has it, and leaves nothing behind.
        drop(held);
        busy(Run::take(&runs, "shk_1").unwrap_err());
        drop(r);
        assert_eq!(names(&runs), ["shk_1"]);
        // Whoever was killed leaves its file there, and nobody has it.
        fs::write(runs.join(".shk_1.lock"), b"").unwrap();
        let mut r = Run::take(&runs, "shk_1").unwrap();
        r.write("BRIEF.md", b"text").unwrap();
        drop(r);
        assert_eq!(names(&runs), ["shk_1"]);
        assert!(Run::take(&runs, "shk_3").is_err());
        assert_eq!(names(&runs), ["shk_1"], "nothing is locked that is not there");
    }

    #[test]
    fn the_place_of_a_run_is_given_from_hand_to_hand() {
        let d = tempfile::tempdir().unwrap();
        // It is made for one of them, removed under the hands of the others, and nothing comes of any run.
        let runs = d.path().join("runs");
        let inside = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..25 {
                        let held = loop {
                            match Held::take(&runs, "shk_1") {
                                Ok(held) => break held,
                                Err(e) => assert!(e.0.ends_with("another Dragonfly is at work on it"), "{}", e.0),
                            }
                        };
                        assert_eq!(inside.fetch_add(1, std::sync::atomic::Ordering::SeqCst), 0, "two at once");
                        inside.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
                        drop(held);
                    }
                });
            }
        });
        // Whoever made the folder leaves it to somebody who came later, and that one does not know whose it is.
        assert!(!runs.exists() || names(&runs).is_empty(), "{:?}", names(&runs));
        // Alone, there is nothing to leave it to.
        let alone = d.path().join("others/runs");
        fs::create_dir(d.path().join("others")).unwrap();
        drop(Held::take(&alone, "shk_1").unwrap());
        assert!(!alone.exists());
        // One that was there stays, and what is no folder is named as the reason.
        fs::create_dir(&alone).unwrap();
        drop(Held::take(&alone, "shk_1").unwrap());
        assert!(names(&alone).is_empty());
        fs::write(d.path().join("file"), b"").unwrap();
        let why = Held::take(&d.path().join("file"), "shk_1").unwrap_err().0;
        assert!(why.contains("file/shk_1: ") && !why.contains("Dragonfly"), "{why}");
    }

    #[test]
    fn a_run_comes_back_and_changes_are_noticed() {
        let (d, store, id) = place();
        let runs = d.path().join("runs");
        let mut r = Run::begin(&hold(&runs), &store, &id, true, json!({})).unwrap();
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
        // What nobody has changed and this version cannot read is from another one, and there is a way out.
        let why = there.read::<Step>("demand").unwrap_err().0;
        assert!(why.contains("unknown field `loss`") && why.ends_with("dragonfly run shk_1 computes it anew"), "{why}");
        let file = r.path.join("steps/01-demand.json");
        fs::write(&file, fs::read_to_string(&file).unwrap().replace("1.5", "2.5")).unwrap();
        assert!(Run::open(&runs, "shk_1").unwrap_err().0.contains("its hash is another"));
    }

    #[test]
    fn an_earlier_run_is_kept_and_other_folders_are_left_alone() {
        let (d, store, id) = place();
        let runs = d.path().join("runs");
        for _ in 0..3 {
            Run::begin(&hold(&runs), &store, &id, false, json!({})).unwrap();
        }
        assert_eq!(Run::all(&runs).len(), 3);
        assert!(Run::all(&runs).iter().any(|r| r.0 == "shk_1"));
        let other: ShockId = "shk_2".parse().unwrap();
        text::write(&runs.join("shk_2/letters.txt"), b"mine").unwrap();
        let held = Held::take(&runs, "shk_2").unwrap();
        assert!(Run::begin(&held, &store, &other, false, json!({})).unwrap_err().0.contains("no run of Dragonfly"));
        assert_eq!(fs::read(runs.join("shk_2/letters.txt")).unwrap(), b"mine");
    }

    #[test]
    fn what_was_broken_off_goes_on_if_it_is_the_same() {
        let (d, store, id) = place();
        let asked = json!({"watch": 3});
        let held = hold(d.path());
        let there = |asked: &Value| Run::broken_off(&held, &store, &id, asked).unwrap();
        assert!(there(&asked).is_none(), "there is none");
        let mut r = Run::begin(&held, &store, &id, false, asked.clone()).unwrap();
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
        assert!(Run::broken_off(&held, &other, &id, &asked).unwrap().is_none(), "with other data");
        again.end(vec![]).unwrap();
        assert!(there(&asked).is_none(), "it is done");
    }

    #[test]
    fn a_manifest_cannot_name_files_elsewhere() {
        let (d, store, id) = place();
        let mut r = Run::begin(&hold(d.path()), &store, &id, false, json!({})).unwrap();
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
