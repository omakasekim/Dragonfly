//! Fetching over the network: one question at a time per host, within limits, and into the store.
//!
//! The program calls itself `dragonfly/VERSION` and tells nothing about the user or the computer. It waits as long as a
//! server asks for, goes on where a download stopped, asks for what it has already only whether it has changed, and takes a
//! refusal for an answer. Addresses can come from hostile pages, so only public hosts are asked, and only over https.
//!
//! Several Dragonflies can share a store. Locked files keep two of them from asking the same host at once, and from fetching
//! the same document: the second one waits, and then takes what the first one has got.

use std::cell::Cell;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jiff::fmt::rfc2822;
use serde::{Deserialize, Serialize};
use ureq::http::{HeaderMap, Response, Uri};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::{Agent, Body};

use crate::{
    ContentHash, Document, Failure, Fetch, FetchError, Maybe, Provenance, Request, Store, Stored, Timestamp, now,
};

/// How Dragonfly calls itself.
pub const USER_AGENT: &str = concat!("dragonfly/", env!("CARGO_PKG_VERSION"));

const REDIRECTS: usize = 5;
/// Without a new byte in between.
const TRIES: u32 = 4;
/// How often it looks whether another Dragonfly is done.
const LOOK: Duration = Duration::from_millis(50);

/// What is going on, for whoever waits for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress<'p> {
    Received {
        url: &'p str,
        bytes: u64,
        of: Option<u64>,
    },
    Waiting {
        url: &'p str,
        time: Duration,
        why: &'p str,
    },
    /// Another Dragonfly is asking this server or fetching this document, as `what` says. Nobody knows for how long.
    Queued {
        url: &'p str,
        what: &'static str,
    },
}

type Watch<'s> = Box<dyn Fn(Progress) + 's>;

pub struct Web<'s> {
    store: &'s Store,
    agent: Agent,
    offline: bool,
    patience: Duration,
    /// The unit of the time to wait after a failure.
    step: Duration,
    watch: Option<Watch<'s>>,
    /// Asks 127.0.0.1 without encryption. Only the tests here can set it.
    local: bool,
}

/// Why a try did not give a document.
enum Stop {
    Final(FetchError),
    /// Worth another try, after this time if the server has said one.
    Again {
        why: String,
        wait: Option<Duration>,
        busy: bool,
        /// How much of the document is there.
        got: u64,
    },
}

impl<'s> Web<'s> {
    pub fn new(store: &'s Store) -> Web<'s> {
        Web::make(store, false)
    }

    fn make(store: &'s Store, local: bool) -> Web<'s> {
        let config = Agent::config_builder()
            .user_agent(USER_AGENT)
            .https_only(!local)
            .http_status_as_error(false)
            // They are followed here, each one checked like the first address.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_resolve(Some(Duration::from_secs(20)))
            .timeout_connect(Some(Duration::from_secs(20)))
            .build();
        let agent =
            Agent::with_parts(config, DefaultConnector::default(), Public { local, usual: DefaultResolver::default() });
        let step = if local { Duration::from_millis(5) } else { Duration::from_secs(1) };
        Web { store, agent, offline: false, patience: Duration::from_secs(300), step, watch: None, local }
    }

    /// Takes everything from the store, however old it is, and never asks the network.
    pub fn offline(mut self) -> Web<'s> {
        self.offline = true;
        self
    }

    /// How long to wait in all for one document, because a server asks for it or another Dragonfly is not done. Five minutes,
    /// unless it is set.
    pub fn patience(mut self, time: Duration) -> Web<'s> {
        self.patience = time;
        self
    }

    pub fn watch(mut self, by: impl Fn(Progress) + 's) -> Web<'s> {
        self.watch = Some(Box::new(by));
        self
    }

    fn tell(&self, p: Progress) {
        if let Some(w) = &self.watch {
            w(p);
        }
    }

    /// How large the server says a document is, without fetching it.
    pub fn size_of(&self, r: &Request) -> Maybe<u64> {
        if self.offline {
            return Maybe::unknown("the network was not asked");
        }
        let name = r.name();
        match self.ask(r, &name, true, &[], &Cell::new(Duration::ZERO)) {
            Ok((answer, _turn)) if answer.status() == 200 && !encoded(answer.headers()) => {
                match length(answer.headers()) {
                    Some(n) => Maybe::Known(n),
                    None => Maybe::unknown("the server does not say"),
                }
            }
            Ok((answer, _turn)) => {
                Maybe::unknown(format!("the server answered with status {}", answer.status().as_u16()))
            }
            Err(Stop::Final(e)) => Maybe::unknown(e.to_string()),
            Err(Stop::Again { why, .. }) => Maybe::unknown(why),
        }
    }

    /// Locks a file. If another Dragonfly has it, this one waits as long as it has patience.
    fn lock(&self, file: &File, name: &str, what: &'static str, waited: &Cell<Duration>) -> Result<(), FetchError> {
        let (begun, before) = (Instant::now(), waited.get());
        let mut told = false;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(()),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(e)) => {
                    return Err(FetchError::Broken { url: name.into(), why: format!("the store: {e}") });
                }
            }
            if waited.get() >= self.patience {
                return Err(FetchError::Taken { url: name.into(), what });
            }
            if !told && begun.elapsed() >= self.step {
                self.tell(Progress::Queued { url: name, what });
                told = true;
            }
            std::thread::sleep(LOOK.min(self.step));
            waited.set(before + begun.elapsed());
        }
    }

    /// Keeps everybody else from fetching this document until it is in the store: two would write into the same file. It is
    /// taken before the turn at the host and never the other way round, so that no two wait for each other.
    fn alone(&self, name: &str, waited: &Cell<Duration>) -> Result<Alone, FetchError> {
        let broken = |e: std::io::Error| FetchError::Broken { url: name.into(), why: format!("the store: {e}") };
        let path = Part::of(self.store, name).lock;
        loop {
            let file = OpenOptions::new().write(true).create(true).truncate(false).open(&path).map_err(broken)?;
            self.lock(&file, name, "fetching this document", waited)?;
            // Whoever had it has removed it in the end, and by now somebody else may have locked a new one.
            let ours = file.metadata().map_err(broken)?;
            if fs::metadata(&path).is_ok_and(|now| (now.dev(), now.ino()) == (ours.dev(), ours.ino())) {
                return Ok(Alone { _file: file, path });
            }
        }
    }

    /// Waits until this host may be asked, and keeps everybody else from asking it.
    fn turn(&self, name: &str, host: &str, pause: Duration, waited: &Cell<Duration>) -> Result<Turn, Stop> {
        let broken =
            |e: std::io::Error| Stop::Final(FetchError::Broken { url: name.into(), why: format!("the store: {e}") });
        let folder = self.store.root().join("hosts");
        fs::create_dir_all(&folder).map_err(broken)?;
        let plain = |c: char| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' };
        let path = folder.join(host.chars().map(plain).collect::<String>());
        let mut file =
            OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path).map_err(broken)?;
        loop {
            self.lock(&file, name, "asking this server", waited).map_err(Stop::Final)?;
            let mut text = String::new();
            // Whatever stands there, it is not worth failing for.
            let _ = file.seek(SeekFrom::Start(0)).and_then(|_| (&file).take(64).read_to_string(&mut text));
            let wait = text.trim().parse::<u64>().map_or(0, |until| until.saturating_sub(millis()));
            // The clock was set back, if it is more than a day.
            let wait = Duration::from_millis(if wait > 24 * 3600 * 1000 { 0 } else { wait });
            if wait.is_zero() {
                return Ok(Turn { file, next: pause });
            }
            if waited.get() + wait > self.patience {
                return Err(Stop::Final(FetchError::Busy { url: name.into(), retry_after: Some(wait) }));
            }
            if wait > pause.max(self.step) {
                self.tell(Progress::Waiting { url: name, time: wait, why: "the server asked for it" });
            }
            // The others wait for the same time, and not for this one.
            file.unlock().map_err(broken)?;
            std::thread::sleep(wait);
            waited.set(waited.get() + wait);
        }
    }

    /// What is stored of it and can be used. What was damaged on the disk comes anew; without the network, whoever reads it
    /// hears of the damage.
    fn here(&self, r: &Request, name: &str) -> Result<Option<Stored>, FetchError> {
        let last = self.store.latest(name).map_err(|e| FetchError::Broken { url: name.into(), why: e.0 })?;
        Ok(last.filter(|s| {
            r.sha256.is_none_or(|h| h == s.document.provenance.sha256) && (self.offline || s.document.check().is_ok())
        }))
    }

    /// Sends one question and follows redirections. The answer comes with the turn, which lasts until it is read.
    fn ask(
        &self,
        r: &Request,
        name: &str,
        head: bool,
        headers: &[(&str, String)],
        waited: &Cell<Duration>,
    ) -> Result<(Response<Body>, Turn), Stop> {
        // Never the address of a redirection: there can be a token in it.
        let broken = |why: String| Stop::Final(FetchError::Broken { url: name.into(), why });
        let mut at = Address::read(&r.url, self.local).map_err(broken)?;
        let first = at.host.clone();
        for _ in 0..=REDIRECTS {
            let turn = self.turn(name, &at.host, r.pause, waited)?;
            let mut q = if head { self.agent.head(at.uri.clone()) } else { self.agent.get(at.uri.clone()) };
            for (key, value) in headers {
                q = q.header(*key, value);
            }
            if let Some(kind) = &r.accept {
                q = q.header("accept", kind);
            }
            if let Some((key, value)) = r.secret_header.as_ref().filter(|_| at.host == first) {
                q = q.header(key, &value.0);
            }
            let answer = q
                .config()
                .timeout_recv_response(Some(r.timeout))
                .timeout_per_read(Some(r.timeout))
                .build()
                .call()
                .map_err(|e| trouble(e, name, r.timeout))?;
            if !matches!(answer.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
                return Ok((answer, turn));
            }
            let to = text(answer.headers(), "location").ok_or_else(|| broken("a redirection to nowhere".into()))?;
            at = Address::read(&at.join(&to, self.local), self.local).map_err(|why| {
                broken(format!("the server leads to another address, and that is not followed: {why}"))
            })?;
        }
        Err(broken(format!("more than {REDIRECTS} redirections")))
    }

    fn once(
        &self,
        r: &Request,
        name: &str,
        stored: Option<&Stored>,
        waited: &Cell<Duration>,
    ) -> Result<Document, Stop> {
        let broken = |why: &str| Stop::Final(FetchError::Broken { url: name.into(), why: why.into() });
        let disk =
            |e: std::io::Error| Stop::Final(FetchError::Broken { url: name.into(), why: format!("the store: {e}") });
        let keep = |e: Failure| Stop::Final(FetchError::Broken { url: name.into(), why: e.0 });
        let part = Part::of(self.store, name);
        let begun = if r.range.is_none() { part.begun() } else { None };
        let mut headers: Vec<(&str, String)> = Vec::new();
        match (&begun, r.range) {
            (Some((size, validator)), _) => {
                headers.push(("range", format!("bytes={size}-")));
                headers.push(("if-range", validator.clone()));
            }
            (None, Some((first, last))) => headers.push(("range", format!("bytes={first}-{last}"))),
            (None, None) => {}
        }
        if headers.is_empty() {
            if let Some(s) = stored {
                headers.extend(s.etag.iter().map(|e| ("if-none-match", e.clone())));
                let date = s
                    .document
                    .provenance
                    .last_modified
                    .and_then(|t| rfc2822::DateTimePrinter::new().timestamp_to_rfc9110_string(&t).ok());
                headers.extend(date.map(|d| ("if-modified-since", d)));
            }
        } else {
            // Bytes are counted in the document, not in a packed form of it.
            headers.push(("accept-encoding", "identity".into()));
        }
        let asked_whether_changed = headers.iter().any(|h| h.0.starts_with("if-n") || h.0.starts_with("if-m"));
        let (mut answer, mut turn) = self.ask(r, name, false, &headers, waited)?;

        let status = answer.status().as_u16();
        let url = || name.to_string();
        match (status, stored) {
            (200 | 206, _) => {}
            (304, Some(s)) if asked_whether_changed => {
                self.store.still_valid(name, now()).map_err(keep)?;
                return Ok(s.document.clone());
            }
            (401 | 403 | 407 | 451, _) => return Err(Stop::Final(FetchError::Refused { url: url(), status })),
            (404 | 410, _) => return Err(Stop::Final(FetchError::NotFound { url: url() })),
            (416, _) if begun.is_some() => {
                part.remove();
                return Err(Stop::Again { why: "what was begun does not fit".into(), wait: None, busy: false, got: 0 });
            }
            (408 | 425 | 429 | 500 | 502 | 503 | 504, _) => {
                let wait = text(answer.headers(), "retry-after").and_then(|t| retry_after(&t));
                if let Some(t) = wait {
                    turn.next = turn.next.max(t);
                }
                let got = begun.map_or(0, |b| b.0);
                return Err(Stop::Again {
                    why: format!("the server answered with status {status}"),
                    wait,
                    busy: true,
                    got,
                });
            }
            _ => return Err(Stop::Final(FetchError::Status { url: url(), status })),
        }

        let kind = text(answer.headers(), "content-type").unwrap_or_default().to_ascii_lowercase();
        if !r.web_page && (kind.starts_with("text/html") || kind.starts_with("application/xhtml")) {
            return Err(broken("the server answered with a web page instead of the document"));
        }
        let given =
            (status == 206).then(|| text(answer.headers(), "content-range").and_then(|t| content_range(&t))).flatten();
        let (mut from, mut total) = (0, None);
        match (status, r.range, &begun) {
            (200, None, _) => {}
            (200, Some(_), _) => return Err(broken("the server sent the whole document instead of a part of it")),
            (_, Some((first, last)), _) => match given {
                Some((a, b, of)) if a == first && b <= last && !encoded(answer.headers()) => total = of,
                _ => return Err(broken("the server sent another part than the one that was asked for")),
            },
            (_, None, Some((size, _))) => match given {
                Some((a, _, _)) if a == *size && !encoded(answer.headers()) => from = *size,
                _ => {
                    part.remove();
                    let why = "the server went on at another place".into();
                    return Err(Stop::Again { why, wait: None, busy: false, got: 0 });
                }
            },
            (_, None, None) => return Err(broken("the server sent a part of the document, and nobody asked for one")),
        }

        let too_large = || Stop::Final(FetchError::TooLarge { url: url(), limit: r.max_bytes });
        // Of the packed form, if it is packed.
        let expected = length(answer.headers()).filter(|_| !encoded(answer.headers())).map(|n| from.saturating_add(n));
        if expected.is_some_and(|n| n > r.max_bytes) || from > r.max_bytes {
            part.remove();
            return Err(too_large());
        }
        let etag = text(answer.headers(), "etag");
        let modified = text(answer.headers(), "last-modified");
        let mut file = if from > 0 {
            let mut f = OpenOptions::new().write(true).open(&part.file).map_err(disk)?;
            f.seek(SeekFrom::Start(from)).map_err(disk)?;
            f
        } else {
            part.remove();
            File::create(&part.file).map_err(disk)?
        };
        if from == 0 && r.range.is_none() && !encoded(answer.headers()) {
            // A weak tag does not promise the same bytes.
            let validator = etag.clone().filter(|e| !e.starts_with("W/")).or(modified.clone());
            part.mark(validator).map_err(disk)?;
        }

        let mut body = answer.body_mut().with_config().limit(u64::MAX).reader();
        let mut buf = vec![0; 1 << 16];
        let mut size = from;
        let end = loop {
            match body.read(&mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    size += n as u64;
                    if size > r.max_bytes {
                        part.remove();
                        return Err(too_large());
                    }
                    file.write_all(&buf[..n]).map_err(disk)?;
                    self.tell(Progress::Received { url: name, bytes: size, of: expected });
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => break Err(e.to_string()),
            }
        };
        drop(turn);
        let end = match (end, expected) {
            (Ok(()), Some(n)) if n != size => Err(format!("the connection ended after {size} of {n} bytes")),
            (end, _) => end,
        };
        if let Err(why) = end {
            if !part.resumable() {
                part.remove();
            }
            return Err(Stop::Again { why, wait: None, busy: false, got: size });
        }
        drop(file);
        if size == 0 {
            part.remove();
            return Err(broken("the server sent an empty answer"));
        }
        let (sha256, bytes) = File::open(&part.file).and_then(ContentHash::of_reader).map_err(disk)?;
        if let Some(wanted) = r.sha256.filter(|w| *w != sha256) {
            part.remove();
            return Err(broken(&format!("its SHA-256 is {sha256}, and its publisher says {wanted}")));
        }
        let provenance = Provenance {
            source: r.source.clone(),
            url: url(),
            fetched_at: now(),
            last_modified: modified.as_deref().and_then(http_date),
            sha256,
            bytes,
            licence: r.licence.clone(),
        };
        let kept = self.store.keep(&part.file, &provenance, etag.as_deref(), total).map_err(keep)?;
        part.remove();
        Ok(kept)
    }
}

impl Fetch for Web<'_> {
    fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
        let name = r.name();
        let give = |s: &Stored| match s.document.provenance.bytes > r.max_bytes {
            true => Err(FetchError::TooLarge { url: name.clone(), limit: r.max_bytes }),
            false => Ok(s.document.clone()),
        };
        let before = self.here(r, &name)?;
        if let Some(s) = before.as_ref().filter(|s| self.offline || r.is_fresh(s.checked_at, now())) {
            return give(s);
        }
        if self.offline {
            return Err(FetchError::Offline { url: name });
        }
        let waited = Cell::new(Duration::ZERO);
        let _alone = self.alone(&name, &waited)?;
        let stored = self.here(r, &name)?;
        // What another Dragonfly has got since we began to ask is an answer to our question too.
        if let Some(s) = stored.as_ref().filter(|s| before.as_ref() != Some(s)) {
            return give(s);
        }
        let (mut tries, mut most) = (0, 0);
        // A server that sends a byte each time would keep us for ever.
        for _ in 0..50 {
            let (why, wait, busy, got) = match self.once(r, &name, stored.as_ref(), &waited) {
                Ok(d) => return Ok(d),
                Err(Stop::Final(e)) => return Err(e),
                Err(Stop::Again { why, wait, busy, got }) => (why, wait, busy, got),
            };
            tries = if got > most { 1 } else { tries + 1 };
            most = most.max(got);
            // If the server has said a time, the next turn waits for it.
            let pause =
                if wait.is_some() { Duration::ZERO } else { self.step * [1, 4, 15, 30][tries.min(4) as usize - 1] };
            if tries >= TRIES || waited.get() + pause > self.patience {
                return Err(match busy {
                    true => FetchError::Busy { url: name, retry_after: wait },
                    false => FetchError::Broken { url: name, why },
                });
            }
            if !pause.is_zero() {
                self.tell(Progress::Waiting { url: &name, time: pause, why: &why });
                std::thread::sleep(pause);
                waited.set(waited.get() + pause);
            }
        }
        Err(FetchError::Broken { url: name, why: "it came in too many small pieces".into() })
    }
}

/// The right to fetch a document.
struct Alone {
    _file: File,
    path: PathBuf,
}

impl Drop for Alone {
    fn drop(&mut self) {
        // It is still locked. Whoever waits for it sees that it is gone, and takes a new one.
        let _ = fs::remove_file(&self.path);
    }
}

/// The right to ask a host. When it ends, the next one has to wait for `next`.
struct Turn {
    file: File,
    next: Duration,
}

impl Drop for Turn {
    fn drop(&mut self) {
        let until = millis() + self.next.as_millis() as u64;
        // If it cannot be written, the next one does not wait, and that is all.
        let _ = self
            .file
            .set_len(0)
            .and_then(|()| self.file.seek(SeekFrom::Start(0)))
            .and_then(|_| self.file.write_all(until.to_string().as_bytes()));
    }
}

fn millis() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A download that is not finished.
struct Part {
    file: PathBuf,
    /// What tells the server which version of the document it was.
    mark: PathBuf,
    /// Locked by whoever is fetching it.
    lock: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Mark {
    validator: String,
}

impl Part {
    fn of(store: &Store, name: &str) -> Part {
        let hash = ContentHash::of(name.as_bytes());
        let path = |end: &str| store.partial().join(format!("{hash}.{end}"));
        Part { file: path("part"), mark: path("json"), lock: path("lock") }
    }

    fn mark(&self, validator: Option<String>) -> std::io::Result<()> {
        match validator {
            Some(validator) => fs::write(&self.mark, serde_json::to_vec(&Mark { validator }).expect("plain data")),
            None => Ok(()),
        }
    }

    fn resumable(&self) -> bool {
        self.mark.is_file()
    }

    /// How much there is, and of what.
    fn begun(&self) -> Option<(u64, String)> {
        let size = fs::metadata(&self.file).ok()?.len();
        let mark: Mark = serde_json::from_slice(&fs::read(&self.mark).ok()?).ok()?;
        (size > 0).then_some((size, mark.validator))
    }

    fn remove(&self) {
        // Not there is as good as removed.
        let _ = fs::remove_file(&self.file);
        let _ = fs::remove_file(&self.mark);
    }
}

fn text(h: &HeaderMap, name: &str) -> Option<String> {
    h.get(name).and_then(|v| v.to_str().ok()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn length(h: &HeaderMap) -> Option<u64> {
    text(h, "content-length").and_then(|t| t.parse().ok())
}

fn encoded(h: &HeaderMap) -> bool {
    text(h, "content-encoding").is_some_and(|e| !e.eq_ignore_ascii_case("identity"))
}

/// `bytes 10-19/100`: from, to, of how many.
fn content_range(t: &str) -> Option<(u64, u64, Option<u64>)> {
    let (span, of) = t.strip_prefix("bytes ")?.split_once('/')?;
    let (a, b) = span.split_once('-')?;
    let (a, b) = (a.trim().parse().ok()?, b.trim().parse().ok()?);
    let of = of.trim().parse().ok();
    (a <= b && of.is_none_or(|n| b < n)).then_some((a, b, of))
}

fn http_date(t: &str) -> Option<Timestamp> {
    rfc2822::DateTimeParser::new().parse_timestamp(t).ok()
}

/// Seconds, or a date.
fn retry_after(t: &str) -> Option<Duration> {
    if let Ok(s) = t.parse::<u32>() {
        return Some(Duration::from_secs(s.into()));
    }
    let left = http_date(t)?.duration_since(Timestamp::now());
    Some(if left.is_negative() { Duration::ZERO } else { left.unsigned_abs() })
}

fn trouble(e: ureq::Error, name: &str, timeout: Duration) -> Stop {
    let last = |why: String| Stop::Final(FetchError::Broken { url: name.into(), why });
    let again = |why: String| Stop::Again { why, wait: None, busy: false, got: 0 };
    match e {
        ureq::Error::Io(e) if e.kind() == ErrorKind::PermissionDenied => last(e.to_string()),
        ureq::Error::Io(e) => again(format!("the connection failed: {e}")),
        ureq::Error::Timeout(_) => again(format!("no answer within {} seconds", timeout.as_secs())),
        ureq::Error::HostNotFound => again("this host is not known; is there a network?".into()),
        ureq::Error::ConnectionFailed => again("the connection failed".into()),
        e => last(e.to_string()),
    }
}

/// An address that may be asked.
#[derive(Clone, Debug)]
struct Address {
    uri: Uri,
    host: String,
}

impl Address {
    fn read(text: &str, local: bool) -> Result<Address, String> {
        let uri: Uri = text.parse().map_err(|e| format!("it is no address: {e}"))?;
        let authority = uri.authority().ok_or("it has no host")?;
        let host = authority.host().to_ascii_lowercase();
        if local && host == "127.0.0.1" {
            return Ok(Address { host: authority.as_str().to_string(), uri });
        }
        if uri.scheme_str() != Some("https") {
            return Err("only https is fetched".into());
        }
        if authority.as_str().contains('@') {
            return Err("there is a name or a password in it".into());
        }
        if authority.port_u16().is_some_and(|p| p != 443) {
            return Err("it has an unusual port".into());
        }
        let inner = [".local", ".localhost", ".internal", ".home.arpa", ".lan"];
        let number = host.parse::<IpAddr>().is_ok() || host.starts_with('[');
        if number || !host.contains('.') || host.ends_with('.') || inner.iter().any(|end| host.ends_with(end)) {
            return Err("it names no public host".into());
        }
        Ok(Address { uri, host })
    }

    /// Where a redirection leads. `http` becomes `https`: some servers forget the s, and nothing is fetched without it.
    fn join(&self, to: &str, local: bool) -> String {
        let to = to.split('#').next().unwrap_or_default();
        let starts = |with: &str| to.get(..with.len()).is_some_and(|t| t.eq_ignore_ascii_case(with));
        let origin =
            || format!("{}://{}", self.uri.scheme_str().unwrap_or("https"), self.uri.authority().expect("checked"));
        let path = self.uri.path();
        if starts("https://") || (local && starts("http://127.0.0.1")) {
            to.to_string()
        } else if starts("http://") {
            let rest = &to[7..];
            let (host, path) = rest.split_at(rest.find(['/', '?']).unwrap_or(rest.len()));
            format!("https://{}{path}", host.strip_suffix(":80").unwrap_or(host))
        } else if starts("//") {
            format!("https:{to}")
        } else if starts("/") {
            origin() + to
        } else if starts("?") {
            format!("{}{path}{to}", origin())
        } else {
            format!("{}{}{to}", origin(), &path[..path.rfind('/').map_or(0, |i| i + 1)])
        }
    }
}

/// Finds hosts, but no private ones: a page could name one to have something in the user's own network asked.
#[derive(Debug)]
struct Public {
    local: bool,
    usual: DefaultResolver,
}

impl Resolver for Public {
    fn resolve(
        &self,
        uri: &Uri,
        config: &ureq::config::Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.usual.resolve(uri, config, timeout)?;
        // With a proxy it is the address of the proxy, which the user has chosen.
        if self.local || config.proxy().is_some() || found.iter().all(|a| public(a.ip())) {
            return Ok(found);
        }
        Err(ureq::Error::Io(std::io::Error::new(ErrorKind::PermissionDenied, "the host is in a private network")))
    }
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => public4(a),
        IpAddr::V6(a) => public6(a),
    }
}

fn public4(a: Ipv4Addr) -> bool {
    let o = a.octets();
    // 198.18.0.0/15 is left out of this list: programs for tunnels answer every name with an address from there.
    !(a.is_loopback()
        || a.is_private()
        || a.is_link_local()
        || a.is_multicast()
        || a.is_documentation()
        || o[0] == 0
        || o[0] >= 240
        || (o[0] == 100 && o[1] & 0xc0 == 64)
        || o[..3] == [192, 0, 0])
}

fn public6(a: Ipv6Addr) -> bool {
    let s = a.segments();
    let inside = |hi: u16, lo: u16| public4(Ipv4Addr::from(u32::from(hi) << 16 | u32::from(lo)));
    if let Some(v4) = a.to_ipv4_mapped() {
        return public4(v4);
    }
    match s {
        // Translated from IPv4.
        [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] => inside(hi, lo),
        [0x2002, hi, lo, ..] => inside(hi, lo),
        // Only 2000::/3 is given out, and 2001:db8::/32 only for examples.
        _ => s[0] & 0xe000 == 0x2000 && !(s[0] == 0x2001 && s[1] == 0xdb8),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    /// A server that gives these answers in their order, and keeps the questions.
    struct Server {
        at: String,
        asked: Arc<Mutex<Vec<String>>>,
    }

    impl Server {
        fn new(answers: Vec<Vec<u8>>) -> Server {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            let at = format!("http://{}", l.local_addr().unwrap());
            let asked = Arc::new(Mutex::new(Vec::new()));
            let seen = asked.clone();
            std::thread::spawn(move || {
                for a in answers {
                    let (mut s, _) = l.accept().unwrap();
                    let mut head = String::new();
                    let mut lines = BufReader::new(s.try_clone().unwrap());
                    while lines.read_line(&mut head).unwrap() > 2 {}
                    seen.lock().unwrap().push(head.to_ascii_lowercase());
                    let _ = s.write_all(&a);
                }
            });
            Server { at, asked }
        }

        fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    fn ok(headers: &str, body: &str) -> Vec<u8> {
        format!("HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: {}\r\n{headers}\r\n{body}", body.len()).into()
    }

    fn status(s: &str, headers: &str) -> Vec<u8> {
        format!("HTTP/1.1 {s}\r\nconnection: close\r\ncontent-length: 0\r\n{headers}\r\n").into()
    }

    fn store() -> (tempfile::TempDir, Store) {
        let d = tempfile::tempdir().unwrap();
        let s = Store::open(d.path()).unwrap();
        (d, s)
    }

    fn want(server: &Server) -> Request {
        Request::new("test", format!("{}/doc", server.at), "CC0").pause(Duration::ZERO).fresh_for(Duration::ZERO)
    }

    /// A server that has one document. It sends it slowly, and a part of it to whoever has the rest already.
    fn slow(body: Vec<u8>, tag: Option<&'static str>) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let seen = asked.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut head = String::new();
                let mut lines = BufReader::new(s.try_clone().unwrap());
                while lines.read_line(&mut head).unwrap() > 2 {}
                let head = head.to_ascii_lowercase();
                let from = head.split_once("range: bytes=").and_then(|(_, r)| r.split('-').next()?.parse().ok());
                seen.lock().unwrap().push(head);
                let (from, n) = (from.filter(|_| tag.is_some()), body.len());
                let first = from.unwrap_or(0);
                let mut answer = match from {
                    None => "HTTP/1.1 200 OK\r\n".to_string(),
                    Some(a) => format!("HTTP/1.1 206 Partial Content\r\ncontent-range: bytes {a}-{}/{n}\r\n", n - 1),
                };
                answer.extend(tag.map(|t| format!("etag: \"{t}\"\r\n")));
                answer.push_str(&format!("connection: close\r\ncontent-length: {}\r\n\r\n", n - first));
                let _ = s.write_all(answer.as_bytes());
                for piece in body[first..].chunks(20_000) {
                    std::thread::sleep(Duration::from_millis(10));
                    if s.write_all(piece).is_err() {
                        break;
                    }
                }
            }
        });
        Server { at, asked }
    }

    fn large() -> Vec<u8> {
        (0..600_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect()
    }

    /// Several that want the same at the same time, each like a process of its own.
    #[test]
    fn the_same_document_for_many_at_once() {
        let server = slow(large(), Some("v1"));
        let (d, s) = store();
        let queued = Mutex::new(0);
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    let own = Store::open(d.path()).unwrap();
                    let web = Web::make(&own, true).watch(|p| {
                        if matches!(p, Progress::Queued { what: "fetching this document", .. }) {
                            *queued.lock().unwrap() += 1;
                        }
                    });
                    start.wait();
                    let got = web.fetch(&want(&server)).unwrap();
                    assert!(got.bytes(1 << 20).unwrap() == large(), "the same and whole");
                });
            }
        });
        assert_eq!(server.asked().len(), 1, "one asks for all of them");
        assert!(*queued.lock().unwrap() >= 3, "the others are told what they wait for");
        s.latest(&want(&server).name()).unwrap().unwrap().document.check().unwrap();
        assert_eq!(fs::read_dir(s.partial()).unwrap().count(), 0, "no lock stays behind");
        // Whoever asks later asks the server.
        Web::make(&s, true).fetch(&want(&server)).unwrap();
        assert_eq!(server.asked().len(), 2);
    }

    #[test]
    fn one_that_dies_in_the_middle_leaves_the_rest_to_the_next() {
        for tag in [Some("v1"), None] {
            let server = slow(large(), tag);
            let (d, s) = store();
            // One that was killed long ago has left its file behind. Nobody has locked it.
            fs::write(Part::of(&s, &want(&server).name()).lock, "").unwrap();
            let begun = std::sync::Barrier::new(2);
            std::thread::scope(|scope| {
                let first = scope.spawn(|| {
                    let own = Store::open(d.path()).unwrap();
                    let met = Cell::new(false);
                    let web = Web::make(&own, true).watch(|p| {
                        let Progress::Received { bytes, .. } = p else { return };
                        if !met.replace(true) {
                            begun.wait();
                        }
                        if bytes > 200_000 {
                            std::panic::resume_unwind(Box::new("killed"));
                        }
                    });
                    web.fetch(&want(&server))
                });
                begun.wait();
                let got = Web::make(&s, true).fetch(&want(&server)).unwrap();
                assert!(first.join().is_err(), "it was killed");
                assert!(got.bytes(1 << 20).unwrap() == large(), "the same and whole");
            });
            let asked = server.asked();
            assert_eq!(asked.len(), 2);
            assert_eq!(asked[1].contains("range: bytes="), tag.is_some(), "{}", asked[1]);
            assert_eq!(fs::read_dir(s.partial()).unwrap().count(), 0);
        }
    }

    #[test]
    fn nobody_waits_for_another_one_for_ever() {
        let server = Server::new(vec![ok("", "before"), ok("", "now")]);
        let (_d, s) = store();
        let part = Part::of(&s, &want(&server).name());
        Web::make(&s, true).fetch(&want(&server)).unwrap();
        let hosts: Vec<PathBuf> = fs::read_dir(s.root().join("hosts")).unwrap().map(|e| e.unwrap().path()).collect();
        assert_eq!(hosts.len(), 1);
        for (path, wanted) in [(part.lock, "fetching this document"), (hosts[0].clone(), "asking this server")] {
            let other = File::create(&path).unwrap();
            other.lock().unwrap();
            let told = Cell::new(0);
            let web = Web::make(&s, true).patience(Duration::from_millis(100)).watch(|p| {
                assert!(matches!(p, Progress::Queued { what, .. } if what == wanted), "{p:?}");
                told.set(told.get() + 1);
            });
            let begun = Instant::now();
            let e = web.fetch(&want(&server)).unwrap_err();
            assert!(matches!(e, FetchError::Taken { what, .. } if what == wanted), "{e}");
            assert!(e.to_string().contains(&format!("another Dragonfly is {wanted}")), "{e}");
            assert!((100..5000).contains(&begun.elapsed().as_millis()), "{:?}", begun.elapsed());
            assert_eq!(told.get(), 1, "once is enough");
        }
        assert_eq!(server.asked().len(), 1, "nobody has asked in the meantime");
        assert_eq!(Web::make(&s, true).fetch(&want(&server)).unwrap().bytes(10).unwrap(), b"now");
    }

    /// The server would say that nothing has changed, and nothing has, but for our own file.
    #[test]
    fn what_was_damaged_on_the_disk_comes_anew() {
        let answer = || ok("etag: \"v1\"\r\n", "25 percent");
        let server = Server::new(vec![answer(), answer(), answer()]);
        let (_d, s) = store();
        let hour = want(&server).fresh_for(Duration::from_secs(3600));
        let web = Web::make(&s, true);
        let path = web.fetch(&hour).unwrap().path;
        for (n, damaged) in ["25 per", "52 percent"].into_iter().enumerate() {
            fs::remove_file(&path).unwrap();
            fs::write(&path, damaged).unwrap();
            let read = Web::make(&s, true).offline().fetch(&hour).and_then(|d| d.bytes(100));
            assert!(read.is_err(), "without the network it is not used");
            assert_eq!(web.fetch(&hour).unwrap().bytes(100).unwrap(), b"25 percent");
            let asked = server.asked();
            assert_eq!(asked.len(), n + 2);
            assert!(!asked[n + 1].contains("if-none-match"), "{}", asked[n + 1]);
        }
        assert_eq!(web.fetch(&hour).unwrap().path, path);
        assert_eq!(server.asked().len(), 3, "and then it is fresh again");
    }

    #[test]
    fn a_document_goes_into_the_store_and_is_asked_for_only_once() {
        let server = Server::new(vec![
            ok("etag: \"v1\"\r\nlast-modified: Sun, 27 Dec 2026 00:00:00 GMT\r\n", "hello"),
            status("304 Not Modified", ""),
        ]);
        let (_d, s) = store();
        let web = Web::make(&s, true);
        let d = web.fetch(&want(&server)).unwrap();
        assert_eq!(d.bytes(10).unwrap(), b"hello");
        assert_eq!(d.provenance.last_modified, Some("2026-12-27T00:00:00Z".parse().unwrap()));
        assert_eq!(web.fetch(&want(&server).fresh_for(Duration::from_secs(60))).unwrap(), d);
        assert_eq!(server.asked().len(), 1, "it was fresh");
        assert_eq!(web.fetch(&want(&server)).unwrap(), d);
        let asked = server.asked();
        assert!(asked[0].contains(&format!("user-agent: {USER_AGENT}\r\n")), "{}", asked[0]);
        assert!(asked[1].contains("if-none-match: \"v1\"\r\n"), "{}", asked[1]);
        assert!(asked[1].contains("if-modified-since: sun, 27 dec 2026 00:00:00 gmt\r\n"), "{}", asked[1]);
        let offline = Web::make(&s, true).offline();
        assert_eq!(offline.fetch(&want(&server)).unwrap(), d);
        assert!(matches!(
            offline.fetch(&Request::new("t", "https://example.org/x", "")),
            Err(FetchError::Offline { .. })
        ));
    }

    #[test]
    fn nothing_about_the_user_is_sent() {
        let server = Server::new(vec![ok("", "x")]);
        let (_d, s) = store();
        Web::make(&s, true).fetch(&want(&server)).unwrap();
        let asked = server.asked().remove(0);
        let mut names: Vec<&str> =
            asked.lines().skip(1).filter_map(|l| l.split(':').next()).filter(|n| !n.is_empty()).collect();
        names.sort();
        assert_eq!(names, ["accept", "accept-encoding", "host", "user-agent"], "{asked}");
    }

    #[test]
    fn goes_on_where_it_stopped() {
        let cut = b"HTTP/1.1 200 OK\r\nconnection: close\r\ncontent-length: 10\r\netag: \"v1\"\r\n\r\n01234".to_vec();
        let rest = b"HTTP/1.1 206 Partial Content\r\nconnection: close\r\ncontent-length: 5\r\ncontent-range: bytes 5-9/10\r\n\r\n56789";
        let server = Server::new(vec![cut.clone(), rest.to_vec()]);
        let (_d, s) = store();
        let d = Web::make(&s, true).fetch(&want(&server)).unwrap();
        assert_eq!(d.bytes(100).unwrap(), b"0123456789");
        let asked = server.asked();
        assert!(asked[1].contains("range: bytes=5-\r\n") && asked[1].contains("if-range: \"v1\"\r\n"), "{}", asked[1]);
        assert_eq!(fs::read_dir(s.partial()).unwrap().count(), 0);

        // It has changed in the meantime: from the beginning again.
        let server = Server::new(vec![cut.clone(), ok("etag: \"v2\"\r\n", "abcdef")]);
        assert_eq!(Web::make(&s, true).fetch(&want(&server)).unwrap().bytes(100).unwrap(), b"abcdef");

        // Another part than the one that is missing must not be glued to it.
        let wrong = b"HTTP/1.1 206 Partial Content\r\nconnection: close\r\ncontent-length: 5\r\ncontent-range: bytes 4-8/10\r\n\r\nxxxxx";
        let server = Server::new(vec![cut, wrong.to_vec(), ok("", "whole")]);
        assert_eq!(Web::make(&s, true).fetch(&want(&server)).unwrap().bytes(100).unwrap(), b"whole");
    }

    #[test]
    fn a_part_of_a_document() {
        let part = |range: &str, body: &str| -> Vec<u8> {
            let n = body.len();
            format!("HTTP/1.1 206 Partial Content\r\nconnection: close\r\ncontent-length: {n}\r\ncontent-range: {range}\r\n\r\n{body}")
                .into()
        };
        let server = Server::new(vec![
            part("bytes 2-4/99", "abc"),
            part("bytes 3-5/99", "abc"),
            ok("", "the whole document"),
            part("bytes 90-98/99", "123456789"),
        ]);
        let (_d, s) = store();
        let web = Web::make(&s, true);
        let d = web.fetch(&want(&server).range(2, 4)).unwrap();
        assert_eq!((d.bytes(9).unwrap().as_slice(), d.total), (b"abc".as_slice(), Some(99)));
        assert!(d.provenance.url.ends_with("/doc#bytes=2-4"));
        assert!(server.asked()[0].contains("range: bytes=2-4\r\n"));
        assert!(web.fetch(&want(&server).range(2, 4)).unwrap_err().to_string().contains("another part"));
        assert!(web.fetch(&want(&server).range(2, 4)).unwrap_err().to_string().contains("whole document"));
        assert_eq!(web.fetch(&want(&server).range(90, 200)).unwrap().bytes(99).unwrap(), b"123456789");
        assert_eq!(s.latest(&format!("{}/doc#bytes=2-4", server.at)).unwrap().unwrap().document.total, Some(99));
    }

    #[test]
    fn waits_as_the_server_says() {
        let server = Server::new(vec![status("429 Too Many Requests", "retry-after: 1\r\n"), ok("", "now")]);
        let (_d, s) = store();
        let begun = Instant::now();
        assert_eq!(Web::make(&s, true).fetch(&want(&server)).unwrap().bytes(10).unwrap(), b"now");
        assert!(begun.elapsed() >= Duration::from_secs(1));

        // Longer than we wait. The next one does not even ask.
        let server = Server::new(vec![status("503 Service Unavailable", "retry-after: 3600\r\n")]);
        for _ in 0..2 {
            let e = Web::make(&s, true).fetch(&want(&server)).unwrap_err();
            let FetchError::Busy { retry_after: Some(t), .. } = e else { panic!("{e}") };
            assert!(t > Duration::from_secs(3500), "{t:?}");
        }
        assert_eq!(server.asked().len(), 1);
    }

    #[test]
    fn a_pause_between_two_questions() {
        let server = Server::new(vec![ok("", "1"), ok("", "2")]);
        let (_d, s) = store();
        let r = want(&server).pause(Duration::from_millis(300));
        Web::make(&s, true).fetch(&r).unwrap();
        let begun = Instant::now();
        Web::make(&s, true).fetch(&r).unwrap();
        assert!(begun.elapsed() >= Duration::from_millis(250), "{:?}", begun.elapsed());
    }

    #[test]
    fn a_refusal_is_an_answer() {
        for (line, expected) in [("403 Forbidden", 403), ("401 Unauthorized", 401), ("451 Unavailable", 451)] {
            let server = Server::new(vec![status(line, "")]);
            let (_d, s) = store();
            let e = Web::make(&s, true).fetch(&want(&server)).unwrap_err();
            assert!(matches!(e, FetchError::Refused { status, .. } if status == expected), "{e}");
            assert_eq!(server.asked().len(), 1);
        }
        let server = Server::new(vec![status("404 Not Found", ""), status("418 Teapot", "")]);
        let (_d, s) = store();
        assert!(matches!(Web::make(&s, true).fetch(&want(&server)), Err(FetchError::NotFound { .. })));
        assert!(matches!(Web::make(&s, true).fetch(&want(&server)), Err(FetchError::Status { status: 418, .. })));
    }

    #[test]
    fn gives_up_in_the_end() {
        let server = Server::new(vec![status("500 Oops", ""); 9]);
        let (_d, s) = store();
        assert!(matches!(Web::make(&s, true).fetch(&want(&server)), Err(FetchError::Busy { retry_after: None, .. })));
        assert_eq!(server.asked().len(), TRIES as usize);
    }

    #[test]
    fn limits() {
        let (_d, s) = store();
        let chunks = b"HTTP/1.1 200 OK\r\nconnection: close\r\ntransfer-encoding: chunked\r\n\r\n5\r\n01234\r\n5\r\n56789\r\n0\r\n\r\n";
        let server = Server::new(vec![ok("", "0123456789"), chunks.to_vec(), chunks.to_vec(), ok("", "")]);
        let web = Web::make(&s, true);
        for _ in 0..2 {
            let e = web.fetch(&want(&server).max_bytes(9)).unwrap_err();
            assert!(matches!(e, FetchError::TooLarge { limit: 9, .. }), "{e}");
            assert_eq!(fs::read_dir(s.partial()).unwrap().count(), 0);
        }
        assert_eq!(web.fetch(&want(&server).max_bytes(10)).unwrap().bytes(10).unwrap(), b"0123456789");
        assert!(web.fetch(&want(&server)).unwrap_err().to_string().contains("empty"));
    }

    #[test]
    fn a_web_page_is_not_the_document() {
        let page = ok("content-type: text/html; charset=UTF-8\r\n", "<html>We have moved</html>");
        let server = Server::new(vec![page.clone(), page]);
        let (_d, s) = store();
        let web = Web::make(&s, true);
        assert!(web.fetch(&want(&server)).unwrap_err().to_string().contains("web page"));
        assert!(web.fetch(&want(&server).web_page()).is_ok());
    }

    #[test]
    fn a_wrong_hash_is_not_stored() {
        let server = Server::new(vec![ok("", "tampered"), ok("", "genuine")]);
        let (_d, s) = store();
        let web = Web::make(&s, true);
        let r = want(&server).sha256(ContentHash::of(b"genuine"));
        assert!(web.fetch(&r).unwrap_err().to_string().contains("SHA-256"));
        assert!(s.latest(&r.url).unwrap().is_none());
        assert!(web.fetch(&r).is_ok());
    }

    #[test]
    fn redirections() {
        let (_d, s) = store();
        let other = Server::new(vec![ok("", "there")]);
        let first = Server::new(vec![
            status("302 Found", &format!("location: {}/x?token=abc\r\n", other.at)),
            status("302 Found", "location: https://10.0.0.1/admin?token=abc\r\n"),
            status("302 Found", "location: /again\r\n"),
            status("302 Found", "location: /again\r\n"),
            status("302 Found", "location: /again\r\n"),
            status("302 Found", "location: /again\r\n"),
            status("302 Found", "location: /again\r\n"),
            status("302 Found", "location: /again\r\n"),
        ]);
        let web = Web::make(&s, true);
        let r = want(&first).secret_header("x-key", "hunter2");
        let d = web.fetch(&r).unwrap();
        assert_eq!(d.provenance.url, r.url, "the address that was asked for");
        assert!(first.asked()[0].contains("x-key: hunter2"));
        assert!(!other.asked()[0].contains("hunter2"), "a key is for one host");
        let e = web.fetch(&r).unwrap_err().to_string();
        assert!(e.contains("no public host") && !e.contains("token"), "{e}");
        assert!(web.fetch(&r).unwrap_err().to_string().contains("more than 5"));
        for f in fs::read_dir(s.root()).unwrap() {
            let f = f.unwrap().path();
            if f.is_file() {
                let bytes = fs::read(&f).unwrap();
                assert!(!bytes.windows(7).any(|w| w == b"hunter2"), "{}", f.display());
            }
        }
    }

    #[test]
    fn where_a_redirection_leads() {
        let at = Address::read("https://example.org/a/b?c=d", false).unwrap();
        for (to, there) in [
            ("https://example.com/x", "https://example.com/x"),
            ("http://example.org/x?y", "https://example.org/x?y"),
            ("HTTP://example.org:80/x", "https://example.org/x"),
            ("http://example.org", "https://example.org"),
            ("//example.com/x", "https://example.com/x"),
            ("/x#y", "https://example.org/x"),
            ("x", "https://example.org/a/x"),
            ("?e=f", "https://example.org/a/b?e=f"),
        ] {
            assert_eq!(at.join(to, false), there, "{to}");
        }
    }

    #[test]
    fn only_public_addresses() {
        for good in ["https://example.org/", "https://example.org:443/x?y=z", "https://EXAMPLE.org"] {
            assert_eq!(Address::read(good, false).unwrap().host, "example.org");
        }
        for bad in [
            "http://example.org/",
            "ftp://example.org/",
            "file:///etc/passwd",
            "/etc/passwd",
            "",
            "https://",
            "https://localhost/",
            "https://printer/",
            "https://printer.local/",
            "https://127.0.0.1/",
            "https://[::1]/",
            "https://example.org./",
            "https://example.org:8080/",
            "https://user:pass@example.org/",
        ] {
            assert!(Address::read(bad, false).is_err(), "{bad}");
        }
        assert!(Address::read("https://10.0.0.1/", true).is_err());
        for (ip, is) in [
            ("93.184.216.34", true),
            ("198.18.0.7", true),
            ("127.0.0.1", false),
            ("10.1.2.3", false),
            ("192.168.1.1", false),
            ("172.16.0.1", false),
            ("169.254.169.254", false),
            ("100.64.0.1", false),
            ("0.0.0.0", false),
            ("255.255.255.255", false),
            ("2606:2800:220:1::1", true),
            ("::1", false),
            ("::ffff:127.0.0.1", false),
            ("::ffff:93.184.216.34", true),
            ("fd00::1", false),
            ("fe80::1", false),
            ("64:ff9b::a00:1", false),
            ("2002:a00:1::", false),
        ] {
            assert_eq!(public(ip.parse().unwrap()), is, "{ip}");
        }
        let (_d, s) = store();
        // A public name for a private address: localhost.direct and the like. Without a network it is not found either.
        assert!(Web::new(&s).patience(Duration::ZERO).fetch(&Request::new("t", "https://localtest.me/", "")).is_err());
    }

    #[test]
    fn times_and_ranges() {
        assert_eq!(retry_after("120"), Some(Duration::from_secs(120)));
        assert_eq!(retry_after("Sun, 06 Nov 1994 08:49:37 GMT"), Some(Duration::ZERO));
        assert_eq!(retry_after("soon"), None);
        assert_eq!(content_range("bytes 0-9/100"), Some((0, 9, Some(100))));
        assert_eq!(content_range("bytes 0-9/*"), Some((0, 9, None)));
        for bad in ["bytes */100", "bytes 9-0/100", "bytes 0-100/100", "items 0-9/100", "bytes 0-9"] {
            assert_eq!(content_range(bad), None, "{bad}");
        }
    }

    #[test]
    fn how_large_it_is() {
        let server = Server::new(vec![status("200 OK", "").to_vec(), status("405 Method Not Allowed", "")]);
        let (_d, s) = store();
        let web = Web::make(&s, true);
        assert_eq!(web.size_of(&want(&server)), Maybe::Known(0));
        assert!(server.asked()[0].starts_with("head /doc"));
        assert!(web.size_of(&want(&server)).known().is_none());
    }
    /// `cargo test -p dragonfly-core -- --ignored real_servers`
    #[test]
    #[ignore = "asks real servers"]
    fn real_servers() {
        let (_d, s) = store();
        let web = Web::new(&s).watch(|p| eprintln!("{p:?}"));
        let ask = |url: &str| web.fetch(&Request::new("test", url, "none"));
        // Redirects to another host, with a token.
        let sdn = ask("https://www.treasury.gov/ofac/downloads/sdn.csv").unwrap();
        assert!(sdn.provenance.bytes > 1 << 20, "{sdn:?}");
        let last = ask("https://data.gdeltproject.org/gdeltv2/lastupdate.txt").unwrap();
        assert!(last.text(1000).unwrap().contains(".export.CSV.zip"));
        let list = Request::new("test", "https://data.gdeltproject.org/gdeltv2/masterfilelist.txt", "none");
        assert!(web.size_of(&list).known().is_some_and(|n| *n > 100 << 20));
        let part = web.fetch(&list.range(0, 99)).unwrap();
        assert!(part.total.is_some_and(|n| n > 100 << 20) && part.provenance.bytes == 100, "{part:?}");
    }
}
