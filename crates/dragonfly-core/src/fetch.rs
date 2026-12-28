//! How the stages get documents: behind a small trait, so that tests can hand them files.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{ContentHash, Failure, Maybe, Provenance, Timestamp};

/// Something that must not be shown or stored, such as a key. It has no JSON, and its `Debug` tells nothing.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("(secret)")
    }
}

/// What is wanted, and from whom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The short name of the source, such as `ofac_sdn`.
    pub source: String,
    /// `https` only.
    pub url: String,
    /// The licence with its attribution, as it goes into the [`Provenance`].
    pub licence: String,
    /// More than this is refused, whatever the server says about the size.
    pub max_bytes: u64,
    /// Only the bytes from the first to the last of these, both included. A server that sends something else is refused.
    pub range: Option<(u64, u64)>,
    /// The header `Accept`, for servers that can answer in several forms.
    pub accept: Option<String>,
    /// A header with a key. It is sent to the host of `url` only, and stands in no provenance, message or log.
    pub secret_header: Option<(String, Secret)>,
    /// A stored answer that is younger than this is taken instead of asking again. Zero: always ask.
    pub fresh_for: Duration,
    /// How long the server may take to begin its answer, and then to send the next piece of it.
    pub timeout: Duration,
    /// The least time between the end of an answer and the next question to the same host.
    pub pause: Duration,
    /// Whether an answer in HTML is what is wanted. Otherwise it is refused: files that have moved and checks for robots
    /// come as a web page with status 200.
    pub web_page: bool,
    /// The hash that the publisher gives for it.
    pub sha256: Option<ContentHash>,
}

impl Request {
    /// With a limit of 64 MiB, a minute of patience and a second between two questions; a stored answer is good for a day.
    pub fn new(source: &str, url: impl Into<String>, licence: &str) -> Request {
        Request {
            source: source.into(),
            url: url.into(),
            licence: licence.into(),
            max_bytes: 64 << 20,
            range: None,
            accept: None,
            secret_header: None,
            fresh_for: Duration::from_secs(24 * 3600),
            timeout: Duration::from_secs(60),
            pause: Duration::from_secs(1),
            web_page: false,
            sha256: None,
        }
    }

    pub fn max_bytes(mut self, max: u64) -> Request {
        self.max_bytes = max;
        self
    }

    pub fn range(mut self, first: u64, last: u64) -> Request {
        self.range = Some((first, last));
        self
    }

    pub fn accept(mut self, kind: &str) -> Request {
        self.accept = Some(kind.into());
        self
    }

    pub fn secret_header(mut self, name: &str, value: &str) -> Request {
        self.secret_header = Some((name.into(), Secret(value.into())));
        self
    }

    pub fn fresh_for(mut self, time: Duration) -> Request {
        self.fresh_for = time;
        self
    }

    /// For a document that never changes once it is there.
    pub fn never_changes(self) -> Request {
        self.fresh_for(Duration::MAX)
    }

    pub fn timeout(mut self, time: Duration) -> Request {
        self.timeout = time;
        self
    }

    pub fn pause(mut self, time: Duration) -> Request {
        self.pause = time;
        self
    }

    pub fn web_page(mut self) -> Request {
        self.web_page = true;
        self
    }

    pub fn sha256(mut self, hash: ContentHash) -> Request {
        self.sha256 = Some(hash);
        self
    }

    /// Whether an answer that was last looked at then is still as good as a new one. A time in the future is no reason to
    /// believe in it.
    pub fn is_fresh(&self, checked_at: Timestamp, now: Timestamp) -> bool {
        let age = now.duration_since(checked_at);
        self.fresh_for == Duration::MAX || (!age.is_negative() && age.unsigned_abs() < self.fresh_for)
    }

    /// The address under which the answer is stored: a part of a document has `#bytes=FIRST-LAST` behind it.
    pub fn name(&self) -> String {
        match self.range {
            None => self.url.clone(),
            Some((first, last)) => format!("{}#bytes={first}-{last}", self.url),
        }
    }
}

/// A document on the disk. It can be large: read it as a stream unless it has to be small.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub provenance: Provenance,
    pub path: PathBuf,
    /// How large the whole is, if this is a part of it and the server has said so.
    pub total: Option<u64>,
}

impl Document {
    /// For reading as a stream. Whether the content is still the one with this hash is not looked at: see `check`.
    pub fn open(&self) -> Result<File, FetchError> {
        File::open(&self.path).map_err(|e| self.broken(e))
    }

    /// Whether the content is still what was fetched.
    pub fn check(&self) -> Result<(), FetchError> {
        let (hash, _) = ContentHash::of_reader(self.open()?).map_err(|e| self.broken(e))?;
        if hash == self.provenance.sha256 { Ok(()) } else { Err(self.broken(CHANGED)) }
    }

    /// All of it, if it has at most `max` bytes and is still what was fetched.
    pub fn bytes(&self, max: u64) -> Result<Vec<u8>, FetchError> {
        let mut out = Vec::new();
        self.open()?.take(max.saturating_add(1)).read_to_end(&mut out).map_err(|e| self.broken(e))?;
        if out.len() as u64 > max {
            return Err(FetchError::TooLarge { url: self.provenance.url.clone(), limit: max });
        }
        if ContentHash::of(&out) == self.provenance.sha256 { Ok(out) } else { Err(self.broken(CHANGED)) }
    }

    /// Like `bytes`, as text. What is not UTF-8 becomes the replacement character.
    pub fn text(&self, max: u64) -> Result<String, FetchError> {
        let bytes = self.bytes(max)?;
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn broken(&self, e: impl fmt::Display) -> FetchError {
        FetchError::Broken { url: self.provenance.url.clone(), why: e.to_string() }
    }
}

const CHANGED: &str = "the stored file was changed after it was fetched";

/// Why there is no document. None of these means that there is nothing to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server says no (401, 403, 407, 451). Nobody goes around that.
    Refused {
        url: String,
        status: u16,
    },
    NotFound {
        url: String,
    },
    /// Any other answer that is no document.
    Status {
        url: String,
        status: u16,
    },
    /// The server asked to wait, for longer or more often than we do.
    Busy {
        url: String,
        retry_after: Option<Duration>,
    },
    /// Another Dragonfly is asking this server or fetching this document, for longer than we wait. `what` says which of them.
    Taken {
        url: String,
        what: &'static str,
    },
    TooLarge {
        url: String,
        limit: u64,
    },
    /// It is not in the store, and asking the network was not allowed.
    Offline {
        url: String,
    },
    /// The network, the disk or the content broke down.
    Broken {
        url: String,
        why: String,
    },
}

impl FetchError {
    pub fn url(&self) -> &str {
        match self {
            FetchError::Refused { url, .. }
            | FetchError::NotFound { url }
            | FetchError::Status { url, .. }
            | FetchError::Busy { url, .. }
            | FetchError::Taken { url, .. }
            | FetchError::TooLarge { url, .. }
            | FetchError::Offline { url }
            | FetchError::Broken { url, .. } => url,
        }
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FetchError::Refused { url, status } => write!(f, "{url}: the server refuses it (status {status})"),
            FetchError::NotFound { url } => write!(f, "{url}: it is not there (status 404 or 410)"),
            FetchError::Status { url, status } => write!(f, "{url}: the server answered with status {status}"),
            FetchError::Busy { url, retry_after: Some(d) } => {
                write!(f, "{url}: the server asks to wait {} seconds", d.as_secs())
            }
            FetchError::Busy { url, retry_after: None } => write!(f, "{url}: the server is busy, try again later"),
            FetchError::Taken { url, what } => {
                write!(f, "{url}: another Dragonfly is {what}, and that takes long: try again when it is done")
            }
            FetchError::TooLarge { url, limit } => write!(f, "{url}: it is larger than {limit} bytes"),
            FetchError::Offline { url } => write!(f, "{url}: it is not stored here, and the network was not asked"),
            FetchError::Broken { url, why } => write!(f, "{url}: {why}"),
        }
    }
}

impl std::error::Error for FetchError {}

impl From<FetchError> for Failure {
    fn from(e: FetchError) -> Failure {
        Failure(e.to_string())
    }
}

/// What a stage would download for one source. `dragonfly sync` shows it and asks before anything is fetched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Planned {
    /// The short name by which the user can choose or leave it, such as `gdelt`.
    pub source: String,
    /// In a few words, such as `events of the last 30 days`.
    pub what: String,
    /// The host that is asked.
    pub host: String,
    /// The licence with its attribution.
    pub licence: String,
    /// How much would come over the network now. 0 if all of it is stored and fresh.
    pub bytes: Maybe<u64>,
    /// How many questions that takes.
    pub questions: u64,
    /// The age of what is stored, if there is something.
    pub stored: Option<Timestamp>,
}

pub trait Fetch {
    fn fetch(&self, request: &Request) -> Result<Document, FetchError>;
}

impl<F: Fetch + ?Sized> Fetch for &F {
    fn fetch(&self, request: &Request) -> Result<Document, FetchError> {
        (**self).fetch(request)
    }
}

/// Documents from files, for tests and for the made-up world. It knows only the addresses that it was told.
#[derive(Debug, Default)]
pub struct Folder {
    files: BTreeMap<String, (PathBuf, Timestamp)>,
    /// The parts of files that were asked for, for as long as this value lives.
    parts: OnceLock<tempfile::TempDir>,
}

impl Clone for Folder {
    fn clone(&self) -> Folder {
        Folder { files: self.files.clone(), parts: OnceLock::new() }
    }
}

impl Folder {
    pub fn new() -> Folder {
        Folder::default()
    }

    /// The file `path` is the answer to `url`, fetched at `at`.
    pub fn with(mut self, url: &str, path: impl AsRef<Path>, at: Timestamp) -> Folder {
        self.files.insert(url.into(), (path.as_ref().to_path_buf(), at));
        self
    }

    /// The addresses that it knows.
    pub fn urls(&self) -> impl Iterator<Item = &str> {
        self.files.keys().map(String::as_str)
    }

    /// A file with these bytes of `path`, and how large the whole is.
    fn part(&self, path: &Path, name: &str, first: u64, last: u64) -> std::io::Result<(PathBuf, u64)> {
        let mut file = File::open(path)?;
        let total = file.metadata()?.len();
        if first > last || first >= total {
            return Err(std::io::Error::other(format!("it has {total} bytes, and no part from {first} to {last}")));
        }
        file.seek(SeekFrom::Start(first))?;
        let folder = match self.parts.get() {
            Some(d) => d,
            None => {
                let new = tempfile::tempdir()?;
                self.parts.get_or_init(|| new)
            }
        };
        let to = folder.path().join(ContentHash::of(name.as_bytes()).to_string());
        std::io::copy(&mut file.take(last - first + 1), &mut File::create(&to)?)?;
        Ok((to, total))
    }
}

impl Fetch for Folder {
    fn fetch(&self, request: &Request) -> Result<Document, FetchError> {
        let url = || request.name();
        let (path, at) = self.files.get(&request.url).ok_or_else(|| FetchError::Offline { url: url() })?;
        let broken = |e: std::io::Error| FetchError::Broken { url: url(), why: format!("{}: {e}", path.display()) };
        let (path, total) = match request.range {
            None => (path.clone(), None),
            Some((a, b)) => self.part(path, &url(), a, b).map(|(p, n)| (p, Some(n))).map_err(broken)?,
        };
        let (sha256, bytes) = ContentHash::of_reader(File::open(&path).map_err(broken)?).map_err(broken)?;
        if bytes > request.max_bytes {
            return Err(FetchError::TooLarge { url: url(), limit: request.max_bytes });
        }
        let provenance = Provenance {
            source: request.source.clone(),
            url: url(),
            fetched_at: *at,
            last_modified: None,
            sha256,
            bytes,
            licence: request.licence.clone(),
        };
        Ok(Document { provenance, path, total })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_answers_for_its_files_only() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
        let at: Timestamp = "2026-12-28T00:00:00Z".parse().unwrap();
        let folder = Folder::new().with("https://example.org/a", &file, at);
        let ask = |url: &str| folder.fetch(&Request::new("test", url, "none"));
        let d = ask("https://example.org/a").unwrap();
        assert_eq!(d.provenance.fetched_at, at);
        assert_eq!(d.provenance.sha256, ContentHash::of(&std::fs::read(&file).unwrap()));
        assert!(d.text(1 << 20).unwrap().contains("dragonfly-core"));
        assert_eq!(d.bytes(3), Err(FetchError::TooLarge { url: "https://example.org/a".into(), limit: 3 }));
        assert_eq!(ask("https://example.org/b"), Err(FetchError::Offline { url: "https://example.org/b".into() }));
        let small = Request::new("test", "https://example.org/a", "none").max_bytes(1);
        assert!(matches!(folder.fetch(&small), Err(FetchError::TooLarge { .. })));
        let part = folder.fetch(&Request::new("test", "https://example.org/a", "none").range(1, 7)).unwrap();
        assert_eq!(part.bytes(100).unwrap(), b"package");
        assert_eq!(part.total, Some(d.provenance.bytes));
        assert_eq!(part.provenance.url, "https://example.org/a#bytes=1-7");
        let beyond = Request::new("test", "https://example.org/a", "none").range(1 << 30, 1 << 31);
        assert!(folder.fetch(&beyond).is_err());
        assert_eq!(d.check(), Ok(()));
        let provenance = Provenance { sha256: ContentHash::of(b"x"), ..d.provenance };
        let changed = Document { provenance, path: d.path, total: None };
        assert!(changed.bytes(1 << 20).unwrap_err().to_string().contains("changed"));
        assert!(changed.check().is_err());
    }

    #[test]
    fn a_secret_is_not_shown() {
        let r = Request::new("test", "https://example.org/a", "none").secret_header("X-Key", "hunter2");
        assert!(!format!("{r:?}").contains("hunter2"));
    }
}
