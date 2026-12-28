//! What is kept of the events, in DuckDB.
//!
//! The export files themselves stay in the store, and which of them belong to a day stands in its records. The tables are
//! only made from these two and can be made again at any time.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Write as _;
use std::time::Duration;

use dragonfly_core::duckdb::types::{TimeUnit, Value, ValueRef};
use dragonfly_core::duckdb::{self, Connection, params};
use dragonfly_core::{
    ContentHash, Country, Date, Failure, Fetch, FetchError, Maybe, Planned, Request, Store, Timestamp,
};
use md5::Digest;
use serde::{Deserialize, Serialize};

use super::{ExportFile, Listing, Stream, article, files::HOST, rows, unzip};

pub const SOURCE: &str = "gdelt";
/// The site itself no longer has a page with its terms (looked up in December 2026), so this is what it said for years.
pub(super) const LICENCE: &str = "The GDELT Project, https://www.gdeltproject.org/: open for any use, with a citation of the project and a link to it";
/// Of a day. Usually it is 96.
pub const QUARTERS: u32 = 96;
/// A day with fewer files than this has gaps through which a crisis can fall.
pub const ENOUGH_QUARTERS: u32 = 72;
/// An event that GDELT dates further back than this is a memory ("a year ago"), not news.
pub const OLD_DAYS: i32 = 31;
/// The layout of the tables. When it changes, they are made again from the stored files.
const LAYOUT: i32 = 1;
/// The kind of the records in the store that say which files belong to a day. Together with the stored files they are the
/// input of everything here.
pub const RECORD: &str = "gdelt_day";
const NAMED: usize = 20;

const TABLES: &str = r#"
create table if not exists sense_gdelt_layout (layout integer);
create table if not exists sense_gdelt_file (
    stream varchar not null, stamp timestamp not null, day date not null, sha256 varchar not null, md5 varchar not null,
    first_id ubigint, last_id ubigint, rows uinteger not null, broken uinteger not null, repeated uinteger not null,
    primary key (stream, stamp)
);
create table if not exists sense_gdelt_day (
    stream varchar not null, day date not null, listed uinteger not null, over boolean not null,
    primary key (stream, day)
);
create table if not exists sense_gdelt_flaw (stream varchar, stamp timestamp, line uinteger, what varchar);
create table if not exists sense_gdelt_article (stream varchar, day date, stamp timestamp, article ubigint);
create table if not exists sense_gdelt_event (
    stream varchar, day date, stamp timestamp, article ubigint, country1 varchar, country2 varchar,
    "GLOBALEVENTID" ubigint, "SQLDATE" date, "Actor1Code" varchar, "Actor1Name" varchar, "Actor1CountryCode" varchar,
    "Actor2Code" varchar, "Actor2Name" varchar, "Actor2CountryCode" varchar, "IsRootEvent" boolean, "EventCode" varchar,
    "EventBaseCode" varchar, "EventRootCode" varchar, "QuadClass" utinyint, "GoldsteinScale" double,
    "NumMentions" uinteger, "NumSources" uinteger, "NumArticles" uinteger, "AvgTone" double, "SOURCEURL" varchar
);
"#;

fn say(e: duckdb::Error) -> Failure {
    Failure(format!("the tables of events: {e}"))
}

const EPOCH: Date = Date::constant(1970, 1, 1);

fn number(d: Date) -> i32 {
    d.since(EPOCH).map(|s| s.get_days()).unwrap_or(i32::MIN)
}

fn on(d: Date) -> Value {
    Value::Date32(number(d))
}

fn at(t: Timestamp) -> Value {
    Value::Timestamp(TimeUnit::Microsecond, t.as_microsecond())
}

fn to_date(v: ValueRef) -> Option<Date> {
    match v {
        ValueRef::Date32(n) => EPOCH.checked_add(dragonfly_core::jiff::Span::new().try_days(n).ok()?).ok(),
        _ => None,
    }
}

/// What the list said about a day, and what came of it. From this and the stored files the tables can be made again.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct DayRecord {
    stream: Stream,
    day: Date,
    /// Whether the list went beyond the day when it was read.
    over: bool,
    files: Vec<FileRecord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct FileRecord {
    stamp: Timestamp,
    bytes: u64,
    md5: String,
    /// The stored file with this MD5. Missing if there is none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sha256: Option<ContentHash>,
}

/// What came of a download.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct LoadReport {
    /// Files that are in the tables now and were not before.
    pub files: u32,
    pub rows: u64,
    /// Rows that could not be read, and rows whose number was there already. Both are left out.
    pub broken: u64,
    pub repeated: u64,
    /// The first broken and repeated rows, lines of the list and files, with what is wrong.
    pub flaws: Vec<String>,
    /// Files that the list names and that could not be had. Their days are incomplete, and the next try asks again.
    pub missing: u32,
    /// Why it ended early, if it did. What is there stays, and the next try goes on from there.
    pub stopped: Option<String>,
}

impl LoadReport {
    fn name(&mut self, flaw: String) {
        if self.flaws.len() < NAMED {
            self.flaws.push(flaw);
        }
    }
}

/// A day, as far as it is there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Day {
    pub day: Date,
    /// How many files GDELT lists for it: 96, unless it had a gap itself.
    pub listed: u32,
    pub loaded: u32,
    /// Whether the day was over when the list was read.
    pub over: bool,
    /// Different articles in which GDELT found any event at all.
    pub articles: u32,
    pub rows: u64,
    /// Rows that could not be read. They are missing in all counts.
    pub broken: u64,
}

/// One broken row in so many is an accident. More of them mean that the files are not what this program takes them for, and
/// then no count can be trusted.
const ACCIDENTS: u64 = 200;

impl Day {
    /// Why its numbers cannot be used, if they cannot.
    pub fn problem(&self) -> Option<String> {
        let d = self.day;
        if !self.over {
            Some(format!("{d} was not over yet when the events were fetched"))
        } else if self.loaded < self.listed {
            Some(format!("{d}: {} of {} files are missing here", self.listed - self.loaded, self.listed))
        } else if self.listed < ENOUGH_QUARTERS {
            Some(format!("{d}: GDELT has only {} of {QUARTERS} quarters of an hour", self.listed))
        } else if self.articles == 0 {
            Some(format!("{d}: GDELT has no articles"))
        } else if self.broken * ACCIDENTS > self.rows + self.broken {
            Some(format!("{d}: {} of {} rows cannot be read", self.broken, self.rows + self.broken))
        } else {
            None
        }
    }
}

/// An event between two countries or regions, as it is kept.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairEvent {
    pub id: u64,
    pub day: Date,
    /// When it is said to have happened.
    pub happened: Date,
    pub article: u64,
    pub actor1: String,
    pub actor2: String,
    /// Whether it goes from the first to the second of the two that were asked for.
    pub forward: bool,
    pub code: String,
    pub goldstein: Option<f64>,
    pub mentions: u32,
    pub articles: u32,
    pub tone: f64,
    pub url: String,
}

fn open(store: &Store) -> Result<&Connection, Failure> {
    let c = store.tables()?;
    c.execute_batch(TABLES).map_err(say)?;
    let layout: Option<i32> =
        c.query_row("select max(layout) from sense_gdelt_layout", [], |r| r.get(0)).map_err(say)?;
    if layout == Some(LAYOUT) {
        return Ok(c);
    }
    // Tables of an older program, or none although the store knows of events: somebody has taken the file away, or this is a
    // copy of the store without it.
    if layout.is_some() || !store.ids(RECORD)?.is_empty() {
        make_again(store, c)?;
    } else {
        c.execute("insert into sense_gdelt_layout values (?)", [LAYOUT]).map_err(say)?;
    }
    Ok(c)
}

/// Makes the tables again from the stored files. Nothing is fetched.
pub fn rebuild(store: &Store) -> Result<LoadReport, Failure> {
    let c = store.tables()?;
    c.execute_batch(TABLES).map_err(say)?;
    make_again(store, c)
}

fn make_again(store: &Store, c: &Connection) -> Result<LoadReport, Failure> {
    let mut names = Vec::new();
    {
        let mut q = c
            .prepare("select table_name from information_schema.tables where starts_with(table_name, 'sense_gdelt_')")
            .map_err(say)?;
        for n in q.query_map([], |r| r.get::<_, String>(0)).map_err(say)? {
            names.push(n.map_err(say)?);
        }
    }
    let t = c.unchecked_transaction().map_err(say)?;
    for n in names {
        c.execute_batch(&format!("drop table \"{n}\"")).map_err(say)?;
    }
    c.execute_batch(TABLES).map_err(say)?;
    c.execute("insert into sense_gdelt_layout values (?)", [LAYOUT]).map_err(say)?;
    t.commit().map_err(say)?;
    let mut report = LoadReport::default();
    for id in store.ids(RECORD)? {
        let Some(day) = store.get::<DayRecord>(RECORD, &id)? else { continue };
        for f in &day.files {
            let Some(d) = f.sha256.map(|h| store.document(&h)).transpose()?.flatten() else {
                report.missing += 1;
                continue;
            };
            let file = ExportFile { stream: day.stream, stamp: f.stamp, bytes: f.bytes, md5: from_hex(&f.md5)? };
            insert(c, &file, &d.bytes(f.bytes)?, d.provenance.sha256, &mut report)?;
        }
        keep_day(c, &day)?;
    }
    Ok(report)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

fn from_hex(s: &str) -> Result<[u8; 16], Failure> {
    let mut out = [0; 16];
    for (i, b) in out.iter_mut().enumerate() {
        let part = s.get(2 * i..2 * i + 2).and_then(|p| u8::from_str_radix(p, 16).ok());
        *b = part.ok_or_else(|| Failure(format!("{s:?} is no MD5 in the records of the store")))?;
    }
    Ok(out)
}

fn keep_day(c: &Connection, day: &DayRecord) -> Result<(), Failure> {
    c.execute(
        "insert or replace into sense_gdelt_day values (?, ?, ?, ?)",
        params![day.stream.as_str(), on(day.day), day.files.len() as u32, day.over],
    )
    .map(drop)
    .map_err(say)
}

/// Puts one file into the tables, whole or not at all. One that is there already is replaced.
pub fn load(store: &Store, file: &ExportFile, archive: &[u8]) -> Result<LoadReport, Failure> {
    let mut report = LoadReport::default();
    insert(open(store)?, file, archive, ContentHash::of(archive), &mut report)?;
    Ok(report)
}

fn insert(
    c: &Connection,
    file: &ExportFile,
    archive: &[u8],
    sha256: ContentHash,
    report: &mut LoadReport,
) -> Result<(), Failure> {
    let named = |e: Failure| Failure(format!("{}: {e}", file.name()));
    let text = unzip(archive).map_err(named)?;
    let (stream, stamp, day) = (file.stream.as_str(), at(file.stamp), on(file.day()));
    let t = c.unchecked_transaction().map_err(say)?;
    for table in ["file", "flaw", "article", "event"] {
        c.execute(&format!("delete from sense_gdelt_{table} where stream = ? and stamp = ?"), params![stream, stamp])
            .map_err(say)?;
    }
    // GDELT counts its events, so the numbers of a file lie together. Only a file that breaks into the numbers of another
    // one can repeat its rows, and then the ones that are there are looked at one by one.
    let mut there: HashSet<u64> = HashSet::new();
    let mut seen: HashSet<u64> = HashSet::new();
    let mut articles: BTreeSet<u64> = BTreeSet::new();
    let ids: Vec<u64> = rows(&text).filter_map(|(_, r)| Some(r.ok()?.global_event_id)).collect();
    let (low, high) = (ids.iter().min().copied(), ids.iter().max().copied());
    let mut q = c.prepare("select count(*) from sense_gdelt_file where first_id <= ? and last_id >= ?").map_err(say)?;
    let overlaps: i64 = q.query_row(params![high, low], |r| r.get(0)).map_err(say)?;
    if overlaps > 0 {
        let mut q = c
            .prepare(r#"select "GLOBALEVENTID" from sense_gdelt_event where "GLOBALEVENTID" between ? and ?"#)
            .map_err(say)?;
        for id in q.query_map(params![low, high], |r| r.get::<_, u64>(0)).map_err(say)? {
            there.insert(id.map_err(say)?);
        }
    }
    let (mut good, mut broken, mut repeated) = (0u32, 0u32, 0u32);
    let mut events = c.appender("sense_gdelt_event").map_err(say)?;
    let mut flaws = c.appender("sense_gdelt_flaw").map_err(say)?;
    for (line, row) in rows(&text) {
        let flaw = match row {
            Ok(e) if e.date_added != file.stamp => super::Flaw::OtherFile.to_string(),
            Ok(e) if there.contains(&e.global_event_id) || !seen.insert(e.global_event_id) => {
                repeated += 1;
                let what = format!("event {} is there already", e.global_event_id);
                flaws.append_row(params![stream, stamp, line as u32, what]).map_err(say)?;
                report.name(format!("{}, line {line}: {what}", file.name()));
                continue;
            }
            Ok(e) => {
                good += 1;
                let article = article(e.source_url).expect("its address was looked at when the row was read");
                articles.insert(article);
                let code = |a: super::Actor| match a.country() {
                    Some(_) if a.country_code.is_empty() => a.code.get(..3).unwrap_or_default().to_string(),
                    _ => a.country_code.to_string(),
                };
                let (one, two) = (code(e.actor1), code(e.actor2));
                if one.is_empty() || two.is_empty() || one == two {
                    continue;
                }
                let iso = |a: super::Actor| a.country().map(Country::iso3);
                events
                    .append_row(params![
                        stream,
                        day,
                        stamp,
                        article,
                        iso(e.actor1),
                        iso(e.actor2),
                        e.global_event_id,
                        on(e.day),
                        e.actor1.code,
                        e.actor1.name,
                        one,
                        e.actor2.code,
                        e.actor2.name,
                        two,
                        e.is_root_event,
                        e.event_code,
                        e.event_base_code,
                        e.event_root_code,
                        e.quad_class,
                        e.goldstein_scale,
                        e.num_mentions,
                        e.num_sources,
                        e.num_articles,
                        e.avg_tone,
                        e.source_url
                    ])
                    .map_err(say)?;
                continue;
            }
            Err(flaw) => flaw.to_string(),
        };
        broken += 1;
        flaws.append_row(params![stream, stamp, line as u32, flaw]).map_err(say)?;
        report.name(format!("{}, line {line}: {flaw}", file.name()));
    }
    drop(events);
    drop(flaws);
    let mut a = c.appender("sense_gdelt_article").map_err(say)?;
    for x in &articles {
        a.append_row(params![stream, day, stamp, *x]).map_err(say)?;
    }
    drop(a);
    c.execute(
        "insert into sense_gdelt_file values (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![stream, stamp, day, sha256.to_string(), hex(&file.md5), low, high, good, broken, repeated],
    )
    .map_err(say)?;
    t.commit().map_err(say)?;
    report.files += 1;
    report.rows += u64::from(good);
    report.broken += u64::from(broken);
    report.repeated += u64::from(repeated);
    Ok(())
}

fn request(f: &ExportFile) -> Request {
    // The size stands in the list, so a longer answer is not the file.
    Request::new(SOURCE, f.url(), LICENCE).max_bytes(f.bytes).never_changes().pause(Duration::ZERO)
}

/// The files of a listing that are not in the tables yet, or there with another content.
fn wanted<'l>(c: &Connection, listing: &'l Listing) -> Result<Vec<&'l ExportFile>, Failure> {
    let mut q = c
        .prepare("select epoch_us(stamp), md5 from sense_gdelt_file where stream = ? and day between ? and ?")
        .map_err(say)?;
    let there = q
        .query_map(params![listing.stream.as_str(), on(listing.first), on(listing.last)], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(say)?;
    let there: BTreeMap<i64, String> = there.collect::<Result<_, _>>().map_err(say)?;
    let new = |f: &&ExportFile| there.get(&f.stamp.as_microsecond()).is_none_or(|m| *m != hex(&f.md5));
    Ok(listing.files.iter().filter(new).collect())
}

/// How much would come over the network for these days.
pub fn plan(store: &Store, listing: &Listing) -> Result<Planned, Failure> {
    let (mut bytes, mut questions) = (0, 0);
    let mut stored = None;
    for f in wanted(open(store)?, listing)? {
        match store.latest(&f.url())? {
            Some(s) => stored = stored.max(Some(s.checked_at)),
            None => (bytes, questions) = (bytes + f.bytes, questions + 1),
        }
    }
    let days = (number(listing.last) - number(listing.first)) + 1;
    let kind = ["in English", "translated by machine from 65 languages"][listing.stream as usize];
    Ok(Planned {
        source: [SOURCE, "gdelt_translated"][listing.stream as usize].into(),
        what: format!("events in news articles {kind}, {days} days from {} to {}", listing.first, listing.last),
        host: HOST.into(),
        licence: LICENCE.into(),
        bytes: Maybe::Known(bytes),
        questions,
        stored,
    })
}

/// Fetches the files of a listing that are not there yet, one after the other, and puts them into the tables. A file that
/// is damaged or gone is named and left for the next time; if the server refuses or the network breaks, it ends there.
/// `told` hears the bytes that are done and those of all.
pub fn sync(
    store: &Store,
    fetch: &dyn Fetch,
    listing: &Listing,
    told: &mut dyn FnMut(u64, u64),
) -> Result<LoadReport, Failure> {
    let c = open(store)?;
    let mut report = LoadReport::default();
    for f in &listing.flaws {
        report.name(format!("the list of files: {f}"));
    }
    let all = wanted(c, listing)?;
    let new: HashSet<Timestamp> = all.iter().map(|f| f.stamp).collect();
    let (total, mut done) = (all.iter().map(|f| f.bytes).sum(), 0);
    let mut days: BTreeMap<Date, Vec<&ExportFile>> = BTreeMap::new();
    for f in &listing.files {
        days.entry(f.day()).or_default().push(f);
    }
    for (day, files) in days {
        for f in files.iter().filter(|f| new.contains(&f.stamp)) {
            match store_one(c, fetch, f, &mut report) {
                Ok(()) => {}
                Err(Trouble::File(why)) => {
                    report.missing += 1;
                    report.name(why);
                }
                Err(Trouble::Server(why)) => report.stopped = Some(why),
                Err(Trouble::Here(e)) => return Err(e),
            }
            if report.stopped.is_some() {
                break;
            }
            done += f.bytes;
            told(done, total);
        }
        let mut record = DayRecord { stream: listing.stream, day, over: listing.of_day(day).1, files: Vec::new() };
        for f in &files {
            let sha256 = there(c, f)?;
            record.files.push(FileRecord { stamp: f.stamp, bytes: f.bytes, md5: hex(&f.md5), sha256 });
        }
        let id = format!("{}_{}", listing.stream.as_str(), day.strftime("%Y%m%d"));
        if store.get::<DayRecord>(RECORD, &id)?.as_ref() != Some(&record) {
            store.put(RECORD, &id, &record)?;
        }
        keep_day(c, &record)?;
        if report.stopped.is_some() {
            break;
        }
    }
    Ok(report)
}

/// The file that is in the tables for this quarter of an hour, if it is the one that the list means.
fn there(c: &Connection, f: &ExportFile) -> Result<Option<ContentHash>, Failure> {
    let mut q =
        c.prepare("select sha256 from sense_gdelt_file where stream = ? and stamp = ? and md5 = ?").map_err(say)?;
    let mut rows = q.query(params![f.stream.as_str(), at(f.stamp), hex(&f.md5)]).map_err(say)?;
    let hash: Option<String> = rows.next().map_err(say)?.map(|r| r.get(0)).transpose().map_err(say)?;
    hash.map(|h| h.parse()).transpose()
}

enum Trouble {
    /// Only this file.
    File(String),
    /// The others would go the same way.
    Server(String),
    Here(Failure),
}

fn store_one(c: &Connection, fetch: &dyn Fetch, f: &ExportFile, report: &mut LoadReport) -> Result<(), Trouble> {
    let d = fetch.fetch(&request(f)).map_err(|e| match e {
        FetchError::NotFound { .. } => Trouble::File(format!("{}: the list names it, but it is not there", f.name())),
        FetchError::TooLarge { .. } => Trouble::File(format!("{}: it is larger than the list says", f.name())),
        e => Trouble::Server(e.to_string()),
    })?;
    let bytes = d.bytes(f.bytes).map_err(|e| Trouble::Server(e.to_string()))?;
    if bytes.len() as u64 != f.bytes || md5::Md5::digest(&bytes)[..] != f.md5 {
        return Err(Trouble::File(format!("{}: size or MD5 are not those in the list", f.name())));
    }
    if let Err(e) = unzip(&bytes) {
        return Err(Trouble::File(format!("{}: {e}", f.name())));
    }
    insert(c, f, &bytes, d.provenance.sha256, report).map_err(Trouble::Here)
}

/// What is there of some days, both included. A day of which nothing is there is missing in the answer.
pub fn days(store: &Store, stream: Stream, first: Date, last: Date) -> Result<Vec<Day>, Failure> {
    let c = open(store)?;
    let mut q = c
        .prepare(
            "select d.day, d.listed, d.over,
                (select count(*) from sense_gdelt_file f where f.stream = d.stream and f.day = d.day),
                (select coalesce(sum(rows), 0)::bigint from sense_gdelt_file f where f.stream = d.stream and f.day = d.day),
                (select coalesce(sum(broken), 0)::bigint from sense_gdelt_file f where f.stream = d.stream and f.day = d.day),
                (select count(distinct article) from sense_gdelt_article a where a.stream = d.stream and a.day = d.day)
             from sense_gdelt_day d where d.stream = ? and d.day between ? and ? order by d.day",
        )
        .map_err(say)?;
    let rows = q
        .query_map(params![stream.as_str(), on(first), on(last)], |r| {
            let day = to_date(r.get_ref(0)?).expect("a column of days");
            Ok(Day {
                day,
                listed: r.get(1)?,
                over: r.get(2)?,
                loaded: r.get::<_, i64>(3)? as u32,
                rows: r.get::<_, i64>(4)? as u64,
                broken: r.get::<_, i64>(5)? as u64,
                articles: r.get::<_, i64>(6)? as u32,
            })
        })
        .map_err(say)?;
    rows.collect::<Result<_, _>>().map_err(say)
}

/// The last day in the tables.
pub fn last_day(store: &Store, stream: Stream) -> Result<Option<Date>, Failure> {
    let sql = "select max(day) from sense_gdelt_day where stream = ?";
    open(store)?.query_row(sql, [stream.as_str()], |r| Ok(to_date(r.get_ref(0)?))).map_err(say)
}

/// In how many events of these days a country or region acts or is acted upon, with whomever, by its CAMEO code.
pub fn mentioned(store: &Store, stream: Stream, code: &str, first: Date, last: Date) -> Result<u64, Failure> {
    let sql = r#"select count(*) from sense_gdelt_event where stream = ? and day between ? and ?
                 and ("Actor1CountryCode" = ? or "Actor2CountryCode" = ?)"#;
    let n: i64 = open(store)?
        .query_row(sql, params![stream.as_str(), on(first), on(last), code, code], |r| r.get(0))
        .map_err(say)?;
    Ok(n as u64)
}

const EVENT: &str = r#""GLOBALEVENTID", day, "SQLDATE", article, "Actor1Name", "Actor2Name", "Actor1CountryCode",
    "EventCode", "GoldsteinScale", "NumMentions", "NumArticles", "AvgTone", "SOURCEURL""#;

fn read_event(r: &duckdb::Row, one: &str) -> duckdb::Result<PairEvent> {
    Ok(PairEvent {
        id: r.get(0)?,
        day: to_date(r.get_ref(1)?).expect("a column of days"),
        happened: to_date(r.get_ref(2)?).expect("a column of days"),
        article: r.get(3)?,
        actor1: r.get(4)?,
        actor2: r.get(5)?,
        forward: r.get::<_, String>(6)? == one,
        code: r.get(7)?,
        goldstein: r.get(8)?,
        mentions: r.get(9)?,
        articles: r.get(10)?,
        tone: r.get(11)?,
        url: r.get(12)?,
    })
}

/// The events of some days between two countries or regions, in both directions, by their CAMEO codes. Without the memories
/// of [`OLD_DAYS`].
pub fn between(
    store: &Store,
    stream: Stream,
    one: &str,
    two: &str,
    first: Date,
    last: Date,
) -> Result<Vec<PairEvent>, Failure> {
    let sql = format!(
        r#"select {EVENT} from sense_gdelt_event where stream = ? and day between ? and ?
           and (("Actor1CountryCode" = ? and "Actor2CountryCode" = ?) or ("Actor1CountryCode" = ? and "Actor2CountryCode" = ?))
           and "SQLDATE" >= day - {OLD_DAYS} order by day, "GLOBALEVENTID""#
    );
    let mut q = open(store)?.prepare(&sql).map_err(say)?;
    let rows = q
        .query_map(params![stream.as_str(), on(first), on(last), one, two, two, one], |r| read_event(r, one))
        .map_err(say)?;
    rows.collect::<Result<_, _>>().map_err(say)
}

/// The little that is needed to count an event between any two.
#[derive(Clone, Copy, Debug)]
pub struct Bare<'r> {
    pub day: Date,
    /// CAMEO codes of the two.
    pub one: &'r str,
    pub two: &'r str,
    pub code: &'r str,
    pub article: u64,
}

/// Goes through the events of some days between whichever two, without the memories of [`OLD_DAYS`].
pub fn each_between_two(
    store: &Store,
    stream: Stream,
    first: Date,
    last: Date,
    mut each: impl FnMut(Bare),
) -> Result<(), Failure> {
    let sql = format!(
        r#"select day, "Actor1CountryCode", "Actor2CountryCode", "EventCode", article from sense_gdelt_event
           where stream = ? and day between ? and ? and "SQLDATE" >= day - {OLD_DAYS}"#
    );
    let mut q = open(store)?.prepare(&sql).map_err(say)?;
    let mut rows = q.query(params![stream.as_str(), on(first), on(last)]).map_err(say)?;
    while let Some(r) = rows.next().map_err(say)? {
        let text =
            |i: usize| r.get_ref(i).map_err(say)?.as_str().map_err(|e| Failure(format!("the tables of events: {e}")));
        each(Bare {
            day: to_date(r.get_ref(0).map_err(say)?).expect("a column of days"),
            one: text(1)?,
            two: text(2)?,
            code: text(3)?,
            article: r.get(4).map_err(say)?,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::list;
    use super::*;
    use crate::made_up::{EventServer, Row};
    use dragonfly_core::{Document, Folder};
    use std::cell::RefCell;

    const DAY: &str = "2025-05-22";

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn store() -> (tempfile::TempDir, Store) {
        let t = tempfile::tempdir().unwrap();
        let s = Store::open(t.path()).unwrap();
        (t, s)
    }

    fn at(quarter: i64) -> Timestamp {
        crate::made_up::quarter(d(DAY), quarter).unwrap()
    }

    fn row(id: u64, quarter: i64, one: &str, two: &str, url: &str) -> Row {
        Row::new(id, at(quarter), one, two, "163", url)
    }

    /// A server with its folder.
    struct Server(#[expect(dead_code, reason = "it holds the files")] tempfile::TempDir, EventServer);

    impl Server {
        fn new() -> Server {
            let t = tempfile::tempdir().unwrap();
            let s = EventServer::new(t.path(), Stream::English);
            Server(t, s)
        }

        fn put(&mut self, quarter: i64, rows: &[Row]) {
            self.1.put(at(quarter), rows).unwrap();
        }

        fn open(&self) -> Folder {
            self.1.open(Folder::new(), "2030-01-01T00:00:00Z".parse().unwrap()).unwrap()
        }
    }

    fn server() -> Server {
        let mut s = Server::new();
        s.put(
            0,
            &[
                row(1, 0, "USA", "TKL", "https://example.org/1"),
                row(2, 0, "TKL", "USA", "http://www.example.org/1/"),
                row(3, 0, "USA", "", "https://example.org/2"),
                row(4, 0, "USA", "USA", "https://example.org/3"),
                row(5, 0, "EUR", "USA", "https://example.org/4"),
            ],
        );
        // The first article turns up again a quarter of an hour later, as it does in reality.
        s.put(1, &[row(6, 1, "USA", "TKL", "https://example.org/1"), row(7, 1, "FRA", "TKL", "https://example.org/5")]);
        s.1.fill(d(DAY), 96).unwrap().fill(d("2025-05-23"), 1).unwrap();
        s
    }

    fn go(store: &Store, fetch: &dyn Fetch, first: &str, last: &str) -> LoadReport {
        let l = list(fetch, Stream::English, d(first), d(last)).unwrap();
        sync(store, fetch, &l, &mut |done, all| assert!(done <= all)).unwrap()
    }

    fn pair(store: &Store) -> Vec<u64> {
        let all = between(store, Stream::English, "USA", "TKL", d(DAY), d("2025-05-23")).unwrap();
        all.iter().map(|e| e.id).collect()
    }

    #[test]
    fn events_are_kept_once_and_articles_counted_once() {
        let (_t, store) = store();
        let server = server();
        let fetch = server.open();
        let l = list(&fetch, Stream::English, d(DAY), d(DAY)).unwrap();
        let p = plan(&store, &l).unwrap();
        assert_eq!((p.questions, p.source.as_str()), (96, "gdelt"));
        assert_eq!(p.bytes, Maybe::Known(l.files.iter().map(|f| f.bytes).sum()));
        let r = go(&store, &fetch, DAY, DAY);
        assert_eq!((r.files, r.rows, r.broken, r.repeated, r.missing, r.stopped), (96, 7, 0, 0, 0, None));
        // Five addresses, one of them written in three ways.
        let day = Day { day: d(DAY), listed: 96, loaded: 96, over: true, articles: 5, rows: 7, broken: 0 };
        assert_eq!(day.problem(), None);
        assert_eq!(days(&store, Stream::English, d("2025-01-01"), d("2025-12-31")).unwrap(), [day]);
        assert_eq!(pair(&store), [1, 2, 6]);
        let events = between(&store, Stream::English, "TKL", "USA", d(DAY), d(DAY)).unwrap();
        assert_eq!(events.iter().map(|e| e.forward).collect::<Vec<_>>(), [false, true, false]);
        assert!(events.iter().all(|e| e.article == events[0].article && e.code == "163" && e.day == d(DAY)));
        assert_eq!((events[0].actor1.as_str(), events[0].url.as_str()), ("SOMEBODY OF USA", "https://example.org/1"));
        // A region is no country, but its events are there under its code.
        assert_eq!(between(&store, Stream::English, "EUR", "USA", d(DAY), d(DAY)).unwrap().len(), 1);
        assert_eq!(mentioned(&store, Stream::English, "TKL", d(DAY), d(DAY)).unwrap(), 4);
        assert_eq!(mentioned(&store, Stream::English, "NIU", d(DAY), d(DAY)).unwrap(), 0);
        assert_eq!(last_day(&store, Stream::English).unwrap(), Some(d(DAY)));
        // The other stream has nothing of all this.
        assert_eq!(last_day(&store, Stream::Translated).unwrap(), None);
        assert!(days(&store, Stream::Translated, d(DAY), d(DAY)).unwrap().is_empty());
        // Again: nothing is wanted, nothing changes.
        assert_eq!(plan(&store, &l).unwrap().questions, 0);
        assert_eq!(go(&store, &fetch, DAY, DAY), LoadReport::default());
        assert_eq!(pair(&store), [1, 2, 6]);
    }

    #[test]
    fn the_codes_are_texts_in_the_tables() {
        let (_t, store) = store();
        let mut s = Server::new();
        let mut r = row(1, 0, "USA", "TKL", "https://example.org/1");
        r.code = "0211".into();
        s.put(0, &[r]);
        go(&store, &s.open(), DAY, DAY);
        let sql = r#"select "EventCode" || '|' || "EventBaseCode" || '|' || "EventRootCode" || '|' || "QuadClass" || '|' ||
            "GoldsteinScale" || '|' || typeof("EventCode") || typeof("EventBaseCode") || typeof("EventRootCode")
            from sense_gdelt_event"#;
        let all: String = store.tables().unwrap().query_row(sql, [], |r| r.get(0)).unwrap();
        assert_eq!(all, "0211|021|02|1|-2.0|VARCHARVARCHARVARCHAR");
    }

    #[test]
    fn broken_and_repeated_rows_are_counted_and_named() {
        let (_t, store) = store();
        let mut s = Server::new();
        let (a, b) =
            (row(1, 0, "USA", "TKL", "https://example.org/1"), row(2, 0, "USA", "TKL", "https://example.org/2"));
        let other_time = row(3, 1, "USA", "TKL", "https://example.org/3");
        let lines = [a.line(), a.line(), "nonsense".into(), other_time.line(), b.line()].join("\n");
        s.1.put_text(at(0), &lines).unwrap();
        // Rows of the first file, once more in the second.
        s.put(1, &[Row { stamp: at(1), ..a.clone() }, row(4, 1, "USA", "TKL", "https://example.org/4")]);
        let r = go(&store, &s.open(), DAY, DAY);
        assert_eq!((r.files, r.rows, r.broken, r.repeated), (2, 3, 2, 2));
        assert_eq!(
            r.flaws,
            [
                "20250522000000.export.CSV.zip, line 2: event 1 is there already",
                "20250522000000.export.CSV.zip, line 3: it has 1 columns and not 61",
                "20250522000000.export.CSV.zip, line 4: DATEADDED is not the time of the file",
                "20250522001500.export.CSV.zip, line 1: event 1 is there already",
            ]
        );
        assert_eq!(pair(&store), [1, 2, 4]);
        let n: i64 =
            store.tables().unwrap().query_row("select count(*) from sense_gdelt_flaw", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 4);
    }

    #[test]
    fn a_damaged_or_missing_file_makes_the_day_incomplete_until_it_is_there() {
        let (_t, store) = store();
        let mut s = server();
        s.1.spoil(at(1), None).unwrap();
        // Nothing is there: that is the end of the way for a fetcher that only has files.
        let r = go(&store, &s.open(), DAY, DAY);
        assert!(r.stopped.is_some());
        let mut s = server();
        let other = crate::made_up::zipped("x", b"x\n").unwrap();
        s.1.spoil(at(1), Some(&other)).unwrap();
        let r = go(&store, &s.open(), DAY, DAY);
        assert_eq!((r.missing, r.stopped.clone()), (1, None));
        assert!(r.flaws[0].starts_with("20250522001500.export.CSV.zip: "), "{:?}", r.flaws);
        let day = days(&store, Stream::English, d(DAY), d(DAY)).unwrap().remove(0);
        assert_eq!((day.listed, day.loaded), (96, 95));
        assert_eq!(day.problem().unwrap(), "2025-05-22: 1 of 96 files are missing here");
        let r = go(&store, &server().open(), DAY, DAY);
        assert_eq!((r.files, r.missing), (1, 0));
        assert_eq!(days(&store, Stream::English, d(DAY), d(DAY)).unwrap()[0].problem(), None);
        assert_eq!(pair(&store), [1, 2, 6]);
    }

    /// Answers until it has been asked this often, and then refuses.
    struct Tired<'f>(&'f Folder, RefCell<usize>);

    impl Fetch for Tired<'_> {
        fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
            if r.source == SOURCE {
                let mut left = self.1.borrow_mut();
                *left = left.checked_sub(1).ok_or(FetchError::Refused { url: r.url.clone(), status: 403 })?;
            }
            self.0.fetch(r)
        }
    }

    #[test]
    fn it_goes_on_where_it_stopped() {
        let (_t, store) = store();
        let server = server();
        let folder = server.open();
        let r = go(&store, &Tired(&folder, RefCell::new(1)), DAY, "2025-05-23");
        assert_eq!(r.files, 1);
        assert!(r.stopped.unwrap().contains("403"));
        assert!(days(&store, Stream::English, d(DAY), d("2025-05-23")).unwrap()[0].problem().is_some());
        // It asks only for what is not there.
        let r = go(&store, &Tired(&folder, RefCell::new(96)), DAY, "2025-05-23");
        assert_eq!((r.files, r.stopped), (96, None));
        assert_eq!(pair(&store), [1, 2, 6]);
        let last = days(&store, Stream::English, d("2025-05-23"), d("2025-05-23")).unwrap().remove(0);
        assert_eq!(last.problem().unwrap(), "2025-05-23 was not over yet when the events were fetched");
    }

    #[test]
    fn a_day_with_holes_is_no_day() {
        let day = |listed, loaded, over, articles| {
            Day { day: d(DAY), listed, loaded, over, articles, rows: 1990, broken: 10 }.problem()
        };
        assert_eq!(day(96, 96, true, 1), None);
        assert_eq!(day(72, 72, true, 1), None);
        assert!(day(71, 71, true, 1).unwrap().contains("71 of 96"));
        assert!(day(0, 0, true, 0).unwrap().contains("0 of 96"));
        assert!(day(96, 96, true, 0).unwrap().contains("no articles"));
        assert!(day(96, 95, true, 1).unwrap().contains("missing"));
        assert!(day(96, 96, false, 1).unwrap().contains("not over"));
        // If the files change, there is no number, and not one that is a little too small.
        let changed = Day { day: d(DAY), listed: 96, loaded: 96, over: true, articles: 9, rows: 1989, broken: 11 };
        assert_eq!(changed.problem().unwrap(), "2025-05-22: 11 of 2000 rows cannot be read");
    }

    #[test]
    fn a_file_that_gdelt_has_changed_replaces_the_old_one() {
        let (_t, store) = store();
        go(&store, &server().open(), DAY, DAY);
        let mut s = server();
        s.put(1, &[row(8, 1, "USA", "TKL", "https://example.org/9")]);
        let r = go(&store, &s.open(), DAY, DAY);
        assert_eq!((r.files, r.rows), (1, 1));
        assert_eq!(pair(&store), [1, 2, 8]);
        // 1, 2, 3, 4 and 9.
        assert_eq!(days(&store, Stream::English, d(DAY), d(DAY)).unwrap()[0].articles, 5);
    }

    #[test]
    fn memories_are_not_news() {
        let (_t, store) = store();
        let mut s = Server::new();
        let old = |id, day: &str| Row { happened: d(day), ..row(id, 0, "USA", "TKL", "https://example.org/1") };
        s.put(0, &[old(1, "2025-04-21"), old(2, "2025-04-20"), old(3, "2024-05-22"), old(4, "2015-05-22")]);
        go(&store, &s.open(), DAY, DAY);
        assert_eq!(pair(&store), [1]);
    }

    #[test]
    fn the_tables_can_be_made_again_from_what_is_stored() {
        let (t, mut store) = store();
        // Only what went through the store can come out of it again.
        let server = server();
        let folder = server.open();
        struct Keeping<'s>(&'s Store, Folder);
        impl Fetch for Keeping<'_> {
            fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
                let d = self.1.fetch(r)?;
                let bytes = d.bytes(r.max_bytes)?;
                self.0.keep_bytes(&bytes, &r.source, &r.name(), &r.licence).unwrap();
                Ok(d)
            }
        }
        go(&store, &Keeping(&store, folder), DAY, "2025-05-23");
        let state = |s: &Store| (days(s, Stream::English, d(DAY), d("2025-05-23")).unwrap(), pair(s));
        let before = state(&store);
        let r = rebuild(&store).unwrap();
        assert_eq!((r.files, r.rows, r.missing), (97, 7, 0));
        assert_eq!(state(&store), before);
        // Also after an older program, and when the file with the tables is lost.
        store
            .tables()
            .unwrap()
            .execute_batch("update sense_gdelt_layout set layout = 0; delete from sense_gdelt_event")
            .unwrap();
        assert_eq!(state(&store), before);
        store.close_tables();
        std::fs::remove_file(t.path().join("dragonfly.duckdb")).unwrap();
        assert_eq!(state(&store), before);
    }

    #[test]
    fn days_as_numbers_and_back() {
        for s in ["1970-01-01", "1969-12-31", "2000-02-29", "2025-05-22", "2100-01-01"] {
            assert_eq!(to_date(ValueRef::Date32(number(d(s)))), Some(d(s)));
        }
        assert_eq!(number(d("2025-05-22")), 20230);
    }
}
