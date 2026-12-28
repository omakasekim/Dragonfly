//! What happened between Dragonfly and an agent: a file of events that only grows, and the texts they speak of beside it.
//!
//! An event is on the disk before anything is done that depends on it, and a text before the event that names it. So whenever
//! Dragonfly is killed, the file tells how far it was; at worst its last line is incomplete. Each line has the hash of the one
//! before it. That shows damage. It does not stop somebody who writes the whole file anew, and nothing is believed because it
//! stands here: the check of evidence and the check of sentences happen again whenever something depends on them.

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use dragonfly_core::{ContentHash, Failure, Timestamp, now};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::text;

pub const FILE: &str = "journal.jsonl";
/// Of a journal that is read again, and of one text.
const MAX: u64 = 64 << 20;

#[derive(Serialize, Deserialize)]
struct Line<E> {
    n: u64,
    at: Timestamp,
    /// The hash of the line before without its end, and of nothing for the first one.
    prev: ContentHash,
    event: E,
}

pub struct Journal {
    file: File,
    n: u64,
    prev: ContentHash,
    texts: Texts,
}

/// The events of a journal with their times, and how many bytes are whole lines.
type Events<E> = (Vec<(Timestamp, E)>, usize, ContentHash);

fn events<E: DeserializeOwned>(text: &[u8]) -> Result<Events<E>, String> {
    let mut out = Vec::new();
    let (mut from, mut prev) = (0, ContentHash::of(b""));
    while let Some(len) = text[from..].iter().position(|b| *b == b'\n') {
        let raw = &text[from..from + len];
        let n = out.len() as u64;
        let l: Line<E> = serde_json::from_slice(raw).map_err(|e| format!("line {}: {e}", n + 1))?;
        if l.n != n || l.prev != prev {
            return Err(format!("line {} does not follow the one before it: the file was changed", n + 1));
        }
        prev = ContentHash::of(raw);
        out.push((l.at, l.event));
        from += len + 1;
    }
    Ok((out, from, prev))
}

/// The events of a journal that somebody else may be writing.
pub fn read<E: DeserializeOwned>(folder: &Path) -> Result<Vec<(Timestamp, E)>, Failure> {
    let path = folder.join(FILE);
    let (out, ..) = events(&text::read(&path, MAX)?).map_err(|e| Failure(format!("{}: {e}", path.display())))?;
    Ok(out)
}

impl Journal {
    /// Opens the journal in `folder`, or begins one. It stays locked until this value is dropped or the process ends, however
    /// it ends.
    pub fn open<E: DeserializeOwned>(folder: &Path) -> Result<(Journal, Vec<(Timestamp, E)>), Failure> {
        let path = folder.join(FILE);
        let say = |e: std::io::Error| Failure(format!("{}: {e}", path.display()));
        std::fs::create_dir_all(folder).map_err(say)?;
        let mut file = OpenOptions::new().read(true).append(true).create(true).open(&path).map_err(say)?;
        // A process that is just being started holds the lock for a moment, too: hence more than one try.
        let mut tries = 0;
        while let Err(e) = file.try_lock() {
            match e {
                TryLockError::WouldBlock if tries < 20 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(25));
                }
                TryLockError::WouldBlock => {
                    return Err(Failure(format!("{}: another Dragonfly is at work on it", folder.display())));
                }
                TryLockError::Error(e) => return Err(say(e)),
            }
        }
        let mut text = Vec::new();
        (&file).take(MAX).read_to_end(&mut text).map_err(say)?;
        if text.len() as u64 == MAX {
            // What follows would be taken for a torn line and cut off.
            return Err(Failure(format!("{}: too long for a journal", path.display())));
        }
        let (all, whole, prev) = events(&text).map_err(|e| Failure(format!("{}: {e}", path.display())))?;
        if whole < text.len() {
            // The line that was being written when Dragonfly was killed.
            file.set_len(whole as u64).map_err(say)?;
        }
        file.flush().map_err(say)?;
        let texts = Texts(folder.join("texts"));
        Ok((Journal { file, n: all.len() as u64, prev, texts }, all))
    }

    /// Writes an event down. When this comes back, it is on the disk.
    pub fn write<E: Serialize>(&mut self, event: &E) -> Result<Timestamp, Failure> {
        let at = now();
        let line = Line { n: self.n, at, prev: self.prev, event };
        let mut bytes = serde_json::to_vec(&line).expect("plain data");
        let hash = ContentHash::of(&bytes);
        bytes.push(b'\n');
        let written = self.file.write_all(&bytes).and_then(|()| self.file.sync_data());
        written.map_err(|e| Failure(format!("cannot write the journal: {e}")))?;
        (self.n, self.prev) = (self.n + 1, hash);
        crash_point();
        Ok(at)
    }

    pub fn texts(&self) -> &Texts {
        &self.texts
    }

    /// The hash of the last line. Whoever has written it down can tell later whether anything before it was changed.
    pub fn head(&self) -> ContentHash {
        self.prev
    }
}

/// For the tests of going on: ends the process, as hard as a loss of power, after so many events.
fn crash_point() {
    #[cfg(debug_assertions)]
    {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEEN: AtomicU64 = AtomicU64::new(0);
        let after = std::env::var("DRAGONFLY_TEST_CRASH_AFTER").ok().and_then(|v| v.parse::<u64>().ok());
        if after.is_some_and(|n| SEEN.fetch_add(1, Ordering::SeqCst) + 1 == n) {
            let _ = rustix::process::kill_process(rustix::process::getpid(), rustix::process::Signal::KILL);
        }
    }
}

/// Texts by their hash.
#[derive(Clone, Debug)]
pub struct Texts(PathBuf);

impl Texts {
    pub fn put(&self, text: &str) -> Result<ContentHash, Failure> {
        let hash = ContentHash::of(text.as_bytes());
        let path = self.0.join(hash.to_string());
        if !path.exists() {
            text::write(&path, text.as_bytes())?;
        }
        Ok(hash)
    }

    pub fn get(&self, hash: &ContentHash) -> Result<String, Failure> {
        let path = self.0.join(hash.to_string());
        let bytes = text::read(&path, MAX)?;
        if ContentHash::of(&bytes) != *hash {
            return Err(Failure(format!("{} is no longer what was written there", path.display())));
        }
        String::from_utf8(bytes).map_err(|_| Failure(format!("{} is not UTF-8", path.display())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened(folder: &Path) -> Result<(Journal, Vec<String>), String> {
        let (j, all) = Journal::open::<String>(folder).map_err(|e| e.0)?;
        Ok((j, all.into_iter().map(|e| e.1).collect()))
    }

    #[test]
    fn goes_on_after_a_torn_line_and_finds_changes() {
        let d = tempfile::tempdir().unwrap();
        let (mut j, all) = opened(d.path()).unwrap();
        assert!(all.is_empty());
        j.write(&"one").unwrap();
        j.write(&"two").unwrap();
        assert!(opened(d.path()).err().unwrap().contains("another Dragonfly"));
        assert_eq!(read::<String>(d.path()).unwrap().len(), 2, "but anybody can look");
        let head = j.head();
        drop(j);
        assert_eq!(opened(d.path()).unwrap().0.head(), head);
        let path = d.path().join(FILE);
        let whole = std::fs::read(&path).unwrap();
        for cut in 1..60 {
            std::fs::write(&path, &whole[..whole.len() - cut]).unwrap();
            let (mut j, all) = opened(d.path()).unwrap();
            assert_eq!(all, ["one"]);
            j.write(&"three").unwrap();
            drop(j);
            assert_eq!(opened(d.path()).unwrap().1, ["one", "three"]);
        }
        let changed = String::from_utf8(whole).unwrap().replacen("one", "ten", 1);
        std::fs::write(&path, changed).unwrap();
        assert!(opened(d.path()).err().unwrap().contains("changed"));
        assert!(read::<String>(d.path()).is_err());
    }

    #[test]
    fn texts_are_what_they_were() {
        let d = tempfile::tempdir().unwrap();
        let (j, _) = opened(d.path()).unwrap();
        let h = j.texts().put("what?").unwrap();
        assert_eq!(j.texts().put("what?").unwrap(), h);
        assert_eq!(j.texts().get(&h).unwrap(), "what?");
        std::fs::write(d.path().join("texts").join(h.to_string()), "What!").unwrap();
        assert!(j.texts().get(&h).unwrap_err().0.contains("no longer"));
        assert!(j.texts().get(&ContentHash::of(b"never")).is_err());
    }
}
