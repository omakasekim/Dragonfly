//! How the stages get documents: behind a small trait, so that tests can hand them files.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::{ContentHash, Failure, Provenance, Timestamp};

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
    /// The header `Accept`, for servers that can answer in several forms.
    pub accept: Option<String>,
    /// A stored answer that is younger than this is taken instead of asking again. Zero: always ask.
    pub fresh_for: Duration,
}

impl Request {
    /// With a limit of 64 MiB, and a stored answer is good for a day.
    pub fn new(source: &str, url: impl Into<String>, licence: &str) -> Request {
        Request {
            source: source.into(),
            url: url.into(),
            licence: licence.into(),
            max_bytes: 64 << 20,
            accept: None,
            fresh_for: Duration::from_secs(24 * 3600),
        }
    }

    pub fn max_bytes(mut self, max: u64) -> Request {
        self.max_bytes = max;
        self
    }

    pub fn accept(mut self, kind: &str) -> Request {
        self.accept = Some(kind.into());
        self
    }

    pub fn fresh_for(mut self, time: Duration) -> Request {
        self.fresh_for = time;
        self
    }
}

/// A document on the disk. It can be large: read it as a stream unless it has to be small.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub provenance: Provenance,
    pub path: PathBuf,
}

impl Document {
    /// For reading as a stream. Whether the content is still the one with this hash is not checked: see `bytes`.
    pub fn open(&self) -> Result<File, FetchError> {
        File::open(&self.path).map_err(|e| self.broken(e))
    }

    /// All of it, if it has at most `max` bytes and is still what was fetched.
    pub fn bytes(&self, max: u64) -> Result<Vec<u8>, FetchError> {
        let mut out = Vec::new();
        self.open()?.take(max.saturating_add(1)).read_to_end(&mut out).map_err(|e| self.broken(e))?;
        if out.len() as u64 > max {
            return Err(FetchError::TooLarge { url: self.provenance.url.clone(), limit: max });
        }
        if ContentHash::of(&out) != self.provenance.sha256 {
            return Err(self.broken("the stored file was changed after it was fetched"));
        }
        Ok(out)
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

/// Why there is no document. None of these means that there is nothing to know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchError {
    /// The server says no (401, 403, 451). Nobody goes around that.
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

pub trait Fetch {
    fn fetch(&self, request: &Request) -> Result<Document, FetchError>;
}

/// Documents from files, for tests and for the made-up world. It knows only the addresses that it was told.
#[derive(Clone, Debug, Default)]
pub struct Folder {
    files: BTreeMap<String, (PathBuf, Timestamp)>,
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
}

impl Fetch for Folder {
    fn fetch(&self, request: &Request) -> Result<Document, FetchError> {
        let url = || request.url.clone();
        let (path, at) = self.files.get(&request.url).ok_or_else(|| FetchError::Offline { url: url() })?;
        let broken = |e: std::io::Error| FetchError::Broken { url: url(), why: format!("{}: {e}", path.display()) };
        let (sha256, bytes) = ContentHash::of_reader(File::open(path).map_err(broken)?).map_err(broken)?;
        if bytes > request.max_bytes {
            return Err(FetchError::TooLarge { url: url(), limit: request.max_bytes });
        }
        Ok(Document {
            provenance: Provenance {
                source: request.source.clone(),
                url: url(),
                fetched_at: *at,
                last_modified: None,
                sha256,
                bytes,
                licence: request.licence.clone(),
            },
            path: path.clone(),
        })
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
        let changed =
            Document { provenance: Provenance { sha256: ContentHash::of(b"x"), ..d.provenance }, path: d.path };
        assert!(changed.bytes(1 << 20).unwrap_err().to_string().contains("changed"));
    }
}
