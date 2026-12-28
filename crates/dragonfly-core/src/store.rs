//! What Dragonfly keeps on the disk, in one folder:
//!
//! - `documents/`: every document that was fetched, by its hash, unchanged.
//! - `dragonfly.duckdb`: tables of numbers. Each stage makes its own, with names that begin with `sense_`, `model_`, `trace_`.
//! - `state.sqlite`: where each document came from, the shocks, reports and alerts, and the audit log.
//!
//! A document or a record is on the disk before anything speaks of it. A process that is killed at any moment leaves a store
//! that opens.

use std::cell::{Cell, OnceCell};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{ContentHash, Document, Failure, Provenance, Timestamp};

/// The layout of `state.sqlite`. One of a later program is not opened.
const LAYOUT: i64 = 1;
/// Marks the file as ours: "DfLy".
const APPLICATION: i64 = 0x4466_4c79;

const TABLES: &str = "
create table document (
    id integer primary key,
    source text not null,
    url text not null,
    fetched_at text not null,
    last_modified text,
    sha256 text not null,
    bytes integer not null,
    licence text not null,
    etag text,
    -- of the whole, if this is a part of a document
    total integer,
    -- when the server last said that this is still its answer
    checked_at text not null
);
create index document_by_url on document (url, id);
create index document_by_hash on document (sha256);
create table record (
    n integer primary key,
    kind text not null,
    id text not null,
    at text not null,
    json text not null
);
create index record_by_id on record (kind, id, n);
create table audit (
    n integer primary key,
    at text not null,
    actor text not null,
    action text not null,
    detail text not null,
    hash text not null
);
create trigger audit_is_not_changed before update on audit
    begin select raise(abort, 'the audit log is only appended to'); end;
create trigger audit_is_not_shortened before delete on audit
    begin select raise(abort, 'the audit log is only appended to'); end;
create trigger records_are_not_changed before update on record
    begin select raise(abort, 'records are only appended to'); end;
create trigger records_are_not_deleted before delete on record
    begin select raise(abort, 'records are only appended to'); end;
";

pub struct Store {
    root: PathBuf,
    state: Connection,
    tables: OnceCell<duckdb::Connection>,
    /// Whether what is kept is on the disk before anything speaks of it.
    lasting: bool,
    /// The other store, if this one is made by `as_of`, and how far it follows it.
    behind: Option<(PathBuf, Cell<Moment>)>,
    /// The folder of a store that is only there for a while.
    _passing: Option<tempfile::TempDir>,
}

/// How far a store was at some time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Moment {
    pub documents: i64,
    pub records: i64,
}

/// A line of the audit log.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Audit {
    pub n: i64,
    pub at: Timestamp,
    /// Who did it: `sense`, `mcp`, `agent claude`, `user`.
    pub actor: String,
    pub action: String,
    pub detail: serde_json::Value,
    /// Over this line and the hash of the one before it. That shows damage and later changes; it does not stop somebody who
    /// writes the whole log anew.
    pub hash: ContentHash,
}

fn say(e: impl std::fmt::Display) -> Failure {
    Failure(format!("the store: {e}"))
}

fn at(path: &Path) -> impl Fn(std::io::Error) -> Failure + '_ {
    move |e| Failure(format!("{}: {e}", path.display()))
}

fn document_in(root: &Path, hash: &ContentHash) -> PathBuf {
    let h = hash.to_string();
    root.join("documents").join(&h[..2]).join(&h[2..])
}

impl Store {
    /// Opens the store in a folder, or makes one.
    pub fn open(root: &Path) -> Result<Store, Failure> {
        Store::make(root, true)
    }

    /// The same for a store that can be made again, such as that of the made-up world. It does not wait for the disk, which
    /// is many times faster with thousands of small documents. If the power fails, it can be damaged.
    pub fn open_scratch(root: &Path) -> Result<Store, Failure> {
        Store::make(root, false)
    }

    fn make(root: &Path, lasting: bool) -> Result<Store, Failure> {
        fs::create_dir_all(root.join("documents")).map_err(at(root))?;
        fs::create_dir_all(root.join("partial")).map_err(at(root))?;
        let path = root.join("state.sqlite");
        let mut state = Connection::open(&path).map_err(say)?;
        state.busy_timeout(Duration::from_secs(20)).map_err(say)?;
        state.pragma_update(None, "journal_mode", "wal").map_err(say)?;
        state.pragma_update(None, "synchronous", if lasting { "full" } else { "off" }).map_err(say)?;
        let t = state.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).map_err(say)?;
        let get = |name: &str| t.pragma_query_value(None, name, |r| r.get::<_, i64>(0)).map_err(say);
        match (get("application_id")?, get("user_version")?) {
            (0, 0) => {
                t.execute_batch(TABLES).map_err(say)?;
                t.execute(
                    "insert into record (kind, id, at, json)
                     values ('store', 'id', ?1, '\"' || lower(hex(randomblob(16))) || '\"')",
                    [now().to_string()],
                )
                .map_err(say)?;
                t.pragma_update(None, "application_id", APPLICATION).map_err(say)?;
                t.pragma_update(None, "user_version", LAYOUT).map_err(say)?;
            }
            (APPLICATION, LAYOUT) => {}
            (APPLICATION, v) if v > LAYOUT => {
                return Err(Failure(format!("{} was made by a later version of Dragonfly", path.display())));
            }
            _ => return Err(Failure(format!("{} is no store of Dragonfly", path.display()))),
        }
        t.commit().map_err(say)?;
        Ok(Store { root: root.to_path_buf(), state, tables: OnceCell::new(), lasting, behind: None, _passing: None })
    }

    /// A random name that tells this store from every other. A [`Moment`] of one says nothing about another.
    pub fn id(&self) -> Result<String, Failure> {
        self.get("store", "id")?.ok_or_else(|| "the store has lost its name".into())
    }

    pub fn moment(&self) -> Result<Moment, Failure> {
        let last = |sql: &str| self.state.query_row(sql, [], |r| r.get(0)).map_err(say);
        Ok(Moment {
            documents: last("select coalesce(max(id), 0) from document")?,
            records: last("select coalesce(max(n), 0) from record")?,
        })
    }

    /// Another store that has the documents of this one from an earlier moment and its records of these kinds, and nothing
    /// else. What is computed there is computed again from them. It is gone when it is dropped, and nothing in it changes
    /// this store.
    pub fn as_of(&self, moment: Moment, kinds: &[&str]) -> Result<Store, Failure> {
        let folder = tempfile::Builder::new().prefix("dragonfly-").tempdir().map_err(say)?;
        let mut store = Store::open_scratch(folder.path())?;
        store.behind = Some((self.root.clone(), Cell::default()));
        store._passing = Some(folder);
        store.go_on_to(moment, kinds)?;
        Ok(store)
    }

    /// Takes over what the other store got until a later moment.
    pub fn go_on_to(&self, moment: Moment, kinds: &[&str]) -> Result<(), Failure> {
        let Some((root, from)) = &self.behind else { return Err("this store follows no other".into()) };
        let path = root.join("state.sqlite");
        let path = path.to_str().ok_or("the path of the store is not UTF-8")?;
        self.state.execute("attach database ?1 as other", [path]).map_err(say)?;
        let copy = || {
            // With new numbers in the old order: this store may have got documents and records of its own.
            let columns = "source, url, fetched_at, last_modified, sha256, bytes, licence, etag, total, checked_at";
            self.state
                .execute(
                    &format!(
                        "insert into main.document ({columns}) select {columns} from other.document
                         where id > ?1 and id <= ?2 order by id"
                    ),
                    [from.get().documents, moment.documents],
                )
                .map_err(say)?;
            for kind in kinds {
                self.state
                    .execute(
                        "insert into main.record (kind, id, at, json) select kind, id, at, json from other.record
                         where kind = ?1 and n > ?2 and n <= ?3 order by n",
                        params![kind, from.get().records, moment.records],
                    )
                    .map_err(say)?;
            }
            Ok(())
        };
        let done = copy();
        self.state.execute_batch("detach database other").map_err(say)?;
        from.set(moment);
        done
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// DuckDB, opened when it is first asked for: only one process at a time can have it. It uses at most 1 GB of memory and
    /// never loads anything from the network.
    pub fn tables(&self) -> Result<&duckdb::Connection, Failure> {
        if let Some(c) = self.tables.get() {
            return Ok(c);
        }
        let path = self.root.join("dragonfly.duckdb");
        let open = || {
            let config = duckdb::Config::default()
                .max_memory("1GB")?
                .threads(4)?
                .enable_autoload_extension(false)?
                .with("autoinstall_known_extensions", "false")?;
            duckdb::Connection::open_with_flags(&path, config)
        };
        // Another Dragonfly may be about to finish.
        let mut tries = 0;
        let c = loop {
            match open() {
                Ok(c) => break c,
                Err(e) if e.to_string().contains("lock") && tries < 20 => {
                    tries += 1;
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(e) if e.to_string().contains("lock") => {
                    return Err(Failure(format!("{}: another Dragonfly is using it", path.display())));
                }
                Err(e) => return Err(Failure(format!("{}: {e}", path.display()))),
            }
        };
        c.execute_batch("set lock_configuration = true").map_err(say)?;
        Ok(self.tables.get_or_init(|| c))
    }

    /// Closes DuckDB, so that another process can open it.
    pub fn close_tables(&mut self) {
        self.tables = OnceCell::new();
    }

    fn document_path(&self, hash: &ContentHash) -> PathBuf {
        let own = document_in(&self.root, hash);
        match &self.behind {
            Some((other, _)) if !own.exists() => document_in(other, hash),
            _ => own,
        }
    }

    /// Where something is written until it is whole.
    pub fn partial(&self) -> PathBuf {
        self.root.join("partial")
    }

    /// Moves a finished file into the store. `provenance` has to be its own; `total` is the size of the whole, if this is a
    /// part of it.
    pub fn keep(
        &self,
        file: &Path,
        provenance: &Provenance,
        etag: Option<&str>,
        total: Option<u64>,
    ) -> Result<Document, Failure> {
        let hash = &provenance.sha256;
        let whole = |p: &Path| File::open(p).and_then(ContentHash::of_reader).is_ok_and(|(h, _)| h == *hash);
        let there = self.document_path(hash);
        let to = if whole(&there) {
            fs::remove_file(file).map_err(at(file))?;
            there
        } else {
            // It is new, or takes the place of one that was damaged. Nothing is written into the store behind this one.
            let to = document_in(&self.root, hash);
            let folder = to.parent().expect("it has one");
            fs::create_dir_all(folder).map_err(at(folder))?;
            let f = File::open(file).map_err(at(file))?;
            if self.lasting {
                f.sync_all().map_err(at(file))?;
            }
            let mut only_read = f.metadata().map_err(at(file))?.permissions();
            only_read.set_readonly(true);
            fs::set_permissions(file, only_read).map_err(at(file))?;
            fs::rename(file, &to).map_err(at(&to))?;
            if self.lasting {
                File::open(folder).and_then(|d| d.sync_all()).map_err(at(folder))?;
            }
            to
        };
        self.state
            .execute(
                "insert into document (source, url, fetched_at, last_modified, sha256, bytes, licence, etag, total, checked_at)
                 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?3)",
                params![
                    provenance.source,
                    provenance.url,
                    provenance.fetched_at.to_string(),
                    provenance.last_modified.map(|t| t.to_string()),
                    provenance.sha256.to_string(),
                    provenance.bytes as i64,
                    provenance.licence,
                    etag,
                    total.map(|n| n as i64),
                ],
            )
            .map_err(say)?;
        Ok(Document { provenance: provenance.clone(), path: to, total })
    }

    /// Keeps bytes that did not come over the network, such as a file that the user has downloaded by hand.
    pub fn keep_bytes(&self, bytes: &[u8], source: &str, url: &str, licence: &str) -> Result<Document, Failure> {
        let mut t = tempfile::NamedTempFile::new_in(self.partial()).map_err(at(&self.root))?;
        std::io::Write::write_all(&mut t, bytes).map_err(at(&self.root))?;
        let provenance = Provenance {
            source: source.into(),
            url: url.into(),
            fetched_at: now(),
            last_modified: None,
            sha256: ContentHash::of(bytes),
            bytes: bytes.len() as u64,
            licence: licence.into(),
        };
        let (_, path) = t.keep().map_err(|e| say(e.error))?;
        self.keep(&path, &provenance, None, None)
    }

    fn read_document(&self, r: &rusqlite::Row) -> rusqlite::Result<Result<Stored, Failure>> {
        let text = |i: usize| r.get::<_, String>(i);
        let (source, url, fetched, sha, licence, checked) =
            (text(0)?, text(1)?, text(2)?, text(4)?, text(6)?, text(8)?);
        let modified: Option<String> = r.get(3)?;
        let bytes: i64 = r.get(5)?;
        let etag: Option<String> = r.get(7)?;
        let total: Option<i64> = r.get(9)?;
        let time = |s: &str| s.parse::<Timestamp>().map_err(say);
        let go = || {
            let provenance = Provenance {
                source,
                url,
                fetched_at: time(&fetched)?,
                last_modified: modified.as_deref().map(time).transpose()?,
                sha256: sha.parse()?,
                bytes: bytes as u64,
                licence,
            };
            let path = self.document_path(&provenance.sha256);
            let total = total.map(|n| n as u64);
            Ok(Stored { document: Document { provenance, path, total }, etag, checked_at: time(&checked)? })
        };
        Ok(go())
    }

    fn documents(&self, rest: &str, with: &str) -> Result<Vec<Stored>, Failure> {
        let sql = format!(
            "select source, url, fetched_at, last_modified, sha256, bytes, licence, etag, checked_at, total from document {rest}"
        );
        let mut q = self.state.prepare(&sql).map_err(say)?;
        let rows = q.query_map([with], |r| self.read_document(r)).map_err(say)?;
        rows.map(|r| r.map_err(say)?).collect()
    }

    /// The last answer to an address, if its file is still there and as large as it was.
    pub fn latest(&self, url: &str) -> Result<Option<Stored>, Failure> {
        let found = self.documents("where url = ?1 order by id desc limit 1", url)?.pop();
        let there = |d: &Document| fs::metadata(&d.path).is_ok_and(|m| m.is_file() && m.len() == d.provenance.bytes);
        Ok(found.filter(|s| there(&s.document)))
    }

    /// The document with this content, if Dragonfly has fetched it: with the address under which it did so first.
    pub fn document(&self, hash: &ContentHash) -> Result<Option<Document>, Failure> {
        let found = self.documents("where sha256 = ?1 order by id limit 1", &hash.to_string())?.pop();
        Ok(found.map(|s| s.document).filter(|d| d.path.is_file()))
    }

    /// The document with this content that came from this address.
    pub fn document_from(&self, hash: &ContentHash, url: &str) -> Result<Option<Document>, Failure> {
        let all = self.documents("where sha256 = ?1 order by id", &hash.to_string())?;
        Ok(all.into_iter().map(|s| s.document).find(|d| d.provenance.url == url && d.path.is_file()))
    }

    /// The last document of every address of a source, by address.
    pub fn documents_of(&self, source: &str) -> Result<Vec<Document>, Failure> {
        let all = self.documents(
            "where source = ?1 and id in (select max(id) from document group by source, url) order by url",
            source,
        )?;
        Ok(all.into_iter().map(|s| s.document).filter(|d| d.path.is_file()).collect())
    }

    /// Everything that was ever fetched of a source, the oldest first: the editions of a list, for example.
    pub fn versions(&self, source: &str) -> Result<Vec<Document>, Failure> {
        let all = self.documents("where source = ?1 order by id", source)?;
        Ok(all.into_iter().map(|s| s.document).filter(|d| d.path.is_file()).collect())
    }

    /// The server says that its last answer to this address still holds.
    pub fn still_valid(&self, url: &str, at: Timestamp) -> Result<(), Failure> {
        self.state
            .execute(
                "update document set checked_at = ?2 where id = (select max(id) from document where url = ?1)",
                params![url, at.to_string()],
            )
            .map(drop)
            .map_err(say)
    }

    /// Keeps a shock, a report, an alert or anything else under a name. What was there under this name stays too.
    pub fn put<T: Serialize>(&self, kind: &str, id: &str, value: &T) -> Result<(), Failure> {
        let json = serde_json::to_string(value).map_err(say)?;
        self.state
            .execute(
                "insert into record (kind, id, at, json) values (?1, ?2, ?3, ?4)",
                params![kind, id, now().to_string(), json],
            )
            .map(drop)
            .map_err(say)
    }

    /// The last value under a name.
    pub fn get<T: DeserializeOwned>(&self, kind: &str, id: &str) -> Result<Option<T>, Failure> {
        let json: Option<String> = self
            .state
            .query_row("select json from record where kind = ?1 and id = ?2 order by n desc limit 1", [kind, id], |r| {
                r.get(0)
            })
            .optional()
            .map_err(say)?;
        json.map(|j| serde_json::from_str(&j).map_err(|e| Failure(format!("{kind} {id} in the store: {e}"))))
            .transpose()
    }

    /// Every value that was kept under a name with its time, the oldest first.
    pub fn history<T: DeserializeOwned>(&self, kind: &str, id: &str) -> Result<Vec<(Timestamp, T)>, Failure> {
        let mut q =
            self.state.prepare("select at, json from record where kind = ?1 and id = ?2 order by n").map_err(say)?;
        let rows = q.query_map([kind, id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(say)?;
        rows.map(|r| {
            let (at, json) = r.map_err(say)?;
            Ok((at.parse().map_err(say)?, serde_json::from_str(&json).map_err(say)?))
        })
        .collect()
    }

    /// The names of one kind, in their order.
    pub fn ids(&self, kind: &str) -> Result<Vec<String>, Failure> {
        let mut q = self.state.prepare("select distinct id from record where kind = ?1 order by id").map_err(say)?;
        let rows = q.query_map([kind], |r| r.get(0)).map_err(say)?;
        rows.map(|r| r.map_err(say)).collect()
    }

    /// Appends a line to the audit log.
    pub fn audit(&self, actor: &str, action: &str, detail: impl Serialize) -> Result<(), Failure> {
        let detail = serde_json::to_string(&detail).map_err(say)?;
        let t =
            rusqlite::Transaction::new_unchecked(&self.state, rusqlite::TransactionBehavior::Immediate).map_err(say)?;
        let last: Option<(i64, String)> = t
            .query_row("select n, hash from audit order by n desc limit 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(say)?;
        let (n, before) = last.map_or((1, String::new()), |(n, h)| (n + 1, h));
        let at = now().to_string();
        let hash = link(&before, n, &at, actor, action, &detail).to_string();
        t.execute(
            "insert into audit (n, at, actor, action, detail, hash) values (?1, ?2, ?3, ?4, ?5, ?6)",
            params![n, at, actor, action, detail, hash],
        )
        .map_err(say)?;
        t.commit().map_err(say)
    }

    /// The audit log from line `from` on, at most `limit` lines. An error if a line of it was changed or is missing.
    pub fn audit_log(&self, from: i64, limit: usize) -> Result<Vec<Audit>, Failure> {
        let mut q =
            self.state.prepare("select n, at, actor, action, detail, hash from audit order by n").map_err(say)?;
        let mut rows = q.query([]).map_err(say)?;
        let (mut before, mut expected, mut out) = (String::new(), 1, Vec::new());
        while let Some(r) = rows.next().map_err(say)? {
            let n: i64 = r.get(0).map_err(say)?;
            let mut text = [const { String::new() }; 5];
            for (i, t) in text.iter_mut().enumerate() {
                *t = r.get(i + 1).map_err(say)?;
            }
            let [at, actor, action, detail, hash] = text;
            if n != expected || link(&before, n, &at, &actor, &action, &detail).to_string() != hash {
                return Err(Failure(format!("line {expected} of the audit log was changed or is missing")));
            }
            if n >= from && out.len() < limit {
                out.push(Audit {
                    n,
                    at: at.parse().map_err(say)?,
                    actor,
                    action,
                    detail: serde_json::from_str(&detail).map_err(say)?,
                    hash: hash.parse()?,
                });
            }
            (before, expected) = (hash, expected + 1);
        }
        Ok(out)
    }
}

/// The hash of a line of the audit log. Each part with its length, so that no two lines have the same.
fn link(before: &str, n: i64, at: &str, actor: &str, action: &str, detail: &str) -> ContentHash {
    let n = n.to_string();
    let all: Vec<String> = [before, &n, at, actor, action, detail].map(|p| format!("{}:{p}", p.len())).into();
    ContentHash::of(all.concat().as_bytes())
}

/// A stored document and what the fetcher has to know about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stored {
    pub document: Document,
    pub etag: Option<String>,
    pub checked_at: Timestamp,
}

/// The time, to the second.
pub fn now() -> Timestamp {
    Timestamp::from_second(Timestamp::now().as_second()).expect("a time of today")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(&d.path().join("store")).unwrap();
        (d, s)
    }

    #[test]
    fn documents_come_back_by_hash_and_address() {
        let (_d, s) = store();
        let a = s.keep_bytes(b"one", "test", "https://example.org/a", "CC0").unwrap();
        assert_eq!(a.bytes(10).unwrap(), b"one");
        let again = s.keep_bytes(b"one", "test", "https://example.org/b", "CC0").unwrap();
        assert_eq!(a.path, again.path);
        s.keep_bytes(b"two", "test", "https://example.org/a", "CC0").unwrap();
        let hash = ContentHash::of(b"one");
        assert_eq!(s.document(&hash).unwrap().unwrap().provenance.url, "https://example.org/a");
        assert!(s.document_from(&hash, "https://example.org/b").unwrap().is_some());
        assert!(s.document_from(&hash, "https://example.org/c").unwrap().is_none());
        assert!(s.document(&ContentHash::of(b"three")).unwrap().is_none());
        assert_eq!(s.latest("https://example.org/a").unwrap().unwrap().document.bytes(10).unwrap(), b"two");
        let of: Vec<_> = s.documents_of("test").unwrap().iter().map(|d| d.provenance.sha256).collect();
        assert_eq!(of, [ContentHash::of(b"two"), hash]);
        let every: Vec<_> = s.versions("test").unwrap().iter().map(|d| d.provenance.sha256).collect();
        assert_eq!((every.first(), every.last()), (Some(&ContentHash::of(b"one")), Some(&ContentHash::of(b"two"))));
        assert!(every.len() > of.len() && s.versions("nobody").unwrap().is_empty());
    }

    #[test]
    fn a_store_as_it_was() {
        let (_d, s) = store();
        let a = "https://example.org/a";
        s.keep_bytes(b"old", "test", a, "CC0").unwrap();
        s.put("day", "d", &1).unwrap();
        s.put("shock", "shk_1", &1).unwrap();
        let then = s.moment().unwrap();
        s.keep_bytes(b"new", "test", a, "CC0").unwrap();
        s.put("day", "d", &2).unwrap();
        let later = s.moment().unwrap();
        s.tables().unwrap().execute_batch("create table test_t (i int)").unwrap();
        let was = s.as_of(then, &["day"]).unwrap();
        let there = |at: &str| was.latest(at).unwrap().unwrap().document.bytes(10).unwrap();
        assert_eq!(there(a), b"old");
        assert!(was.document(&ContentHash::of(b"new")).unwrap().is_none());
        assert_eq!((was.get::<i32>("day", "d").unwrap(), was.get::<i32>("shock", "shk_1").unwrap()), (Some(1), None));
        assert!(was.tables().unwrap().execute_batch("select * from test_t").is_err());
        // It has a life of its own, of which the other learns nothing.
        was.keep_bytes(b"mine", "test", "https://example.org/b", "CC0").unwrap();
        was.put("shock", "shk_1", &7).unwrap();
        assert_eq!(there("https://example.org/b"), b"mine");
        assert_eq!(s.moment().unwrap(), later);
        assert!(was.id().unwrap() != s.id().unwrap() && s.id().unwrap().len() == 32);
        assert!(!s.document_path(&ContentHash::of(b"mine")).exists());
        was.go_on_to(later, &["day"]).unwrap();
        assert_eq!((there(a), was.get::<i32>("day", "d").unwrap()), (b"new".to_vec(), Some(2)));
        assert_eq!((there("https://example.org/b"), was.get("shock", "shk_1").unwrap()), (b"mine".to_vec(), Some(7)));
        assert!(s.go_on_to(later, &[]).is_err());
        let folder = was.root().to_path_buf();
        drop(was);
        assert!(!folder.exists());
        assert_eq!(s.latest(a).unwrap().unwrap().document.bytes(10).unwrap(), b"new");
    }

    #[test]
    fn a_changed_document_is_noticed() {
        let (_d, s) = store();
        let a = s.keep_bytes(b"25 percent", "test", "https://example.org/a", "CC0").unwrap();
        fs::remove_file(&a.path).unwrap();
        fs::write(&a.path, b"52 percent").unwrap();
        assert!(s.document(&a.provenance.sha256).unwrap().unwrap().bytes(100).is_err());
        // The same content comes again. It is not thrown away for the damaged file that lies in its place.
        s.keep_bytes(b"25 percent", "test", "https://example.org/b", "CC0").unwrap();
        assert_eq!(s.latest("https://example.org/a").unwrap().unwrap().document.bytes(100).unwrap(), b"25 percent");
        // Half of a document is none.
        fs::remove_file(&a.path).unwrap();
        fs::write(&a.path, b"25 pe").unwrap();
        assert!(s.latest("https://example.org/a").unwrap().is_none());
        fs::remove_file(&a.path).unwrap();
        assert!(s.document(&a.provenance.sha256).unwrap().is_none());
    }

    #[test]
    fn records_keep_their_history() {
        let (_d, s) = store();
        assert_eq!(s.get::<f64>("feedback", "shk_1").unwrap(), None);
        s.put("feedback", "shk_1", &0.25).unwrap();
        s.put("feedback", "shk_1", &0.5).unwrap();
        s.put("shock", "shk_1", &"x").unwrap();
        assert_eq!(s.get::<f64>("feedback", "shk_1").unwrap(), Some(0.5));
        let all: Vec<f64> = s.history("feedback", "shk_1").unwrap().into_iter().map(|(_, v)| v).collect();
        assert_eq!(all, [0.25, 0.5]);
        assert_eq!(s.ids("feedback").unwrap(), ["shk_1"]);
        assert!(s.get::<f64>("shock", "shk_1").is_err());
        assert!(s.state.execute("delete from record", []).unwrap_err().to_string().contains("only appended"));
    }

    #[test]
    fn the_audit_log_is_only_appended_to() {
        let (d, s) = store();
        for i in 0..5 {
            s.audit("test", "count", serde_json::json!({ "i": i })).unwrap();
        }
        assert_eq!(s.audit_log(1, 100).unwrap().len(), 5);
        assert_eq!(s.audit_log(4, 100).unwrap()[0].detail["i"], 3);
        for sql in [
            "update audit set actor = 'x'",
            "delete from audit where n = 5",
            "insert or replace into audit
             select n, at, 'x', action, detail, hash from audit where n = 2",
        ] {
            let e = s.state.execute(sql, []);
            // Replacing a line does not fire the trigger, and then the hash tells.
            assert!(e.is_err() || s.audit_log(1, 100).is_err(), "{sql}");
        }
        drop(s);
        let other = Connection::open(d.path().join("store/state.sqlite")).unwrap();
        other.execute_batch("drop trigger audit_is_not_shortened; delete from audit where n = 3").unwrap();
        let s = Store::open(&d.path().join("store")).unwrap();
        assert!(s.audit_log(1, 100).unwrap_err().0.contains("line"));
    }

    #[test]
    fn only_a_store_is_opened() {
        let d = tempfile::tempdir().unwrap();
        Connection::open(d.path().join("state.sqlite")).unwrap().execute_batch("create table t (x)").unwrap();
        let c = Connection::open(d.path().join("state.sqlite")).unwrap();
        c.pragma_update(None, "user_version", 7).unwrap();
        assert!(Store::open(d.path()).err().unwrap().0.contains("no store"));
        c.pragma_update(None, "application_id", APPLICATION).unwrap();
        assert!(Store::open(d.path()).err().unwrap().0.contains("later version"));
    }

    #[test]
    fn duckdb_has_its_functions_and_stays_within_its_limits() {
        let (_d, mut s) = store();
        let one = |sql: &str, s: &Store| s.tables().unwrap().query_row(sql, [], |r| r.get::<_, String>(0));
        assert_eq!(one("select version()", &s).unwrap(), "v2.0.1");
        s.tables().unwrap().execute_batch("create table test_t as select range as i from range(1000)").unwrap();
        // The sample variance of 0..n-1 is n (n + 1) / 12.
        assert_eq!(one("select cast(var_samp(i) as varchar) from test_t", &s).unwrap(), "83416.66666666667");
        assert_eq!(one("select current_setting('memory_limit')", &s).unwrap(), "953.6 MiB");
        assert!(one("set memory_limit = '8GB'", &s).is_err());
        assert!(one("install httpfs", &s).is_err());
        s.close_tables();
        assert_eq!(one("select count(*)::varchar from test_t", &s).unwrap(), "1000");
    }

    #[test]
    fn parquet_goes_out_and_in() {
        let (d, s) = store();
        let path = d.path().join("t.parquet");
        let sql =
            format!("copy (select 1.5::double as x union all select null) to '{}' (format parquet)", path.display());
        s.tables().unwrap().execute_batch(&sql).unwrap();
        let sum = format!("select sum(x), count(*) from read_parquet('{}')", path.display());
        let got = s.tables().unwrap().query_row(&sum, [], |r| Ok((r.get::<_, f64>(0)?, r.get::<_, i64>(1)?)));
        assert_eq!(got.unwrap(), (1.5, 2));
    }
}
