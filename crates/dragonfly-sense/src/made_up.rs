//! A small world that does not exist, for tests and for trying Dragonfly without the network: the United States put a duty
//! on chips from Tokelau, an atoll with 1,500 people.
//!
//! Its files have the form of the real ones and are read by the same code. Everything in them is made up.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{ContentHash, Date, Failure, Folder, Registry, Timestamp};
use md5::{Digest, Md5};

use crate::gdelt::{ExportFile, Stream};
use crate::{cameo, notices, registry};

/// The first and the last day of the events. They are news of the day after.
pub const FIRST_DAY: Date = Date::constant(2025, 5, 22);
pub const LAST_DAY: Date = Date::constant(2025, 6, 30);
/// When the notice comes out, and with it the spike.
pub const NOTICE_DAY: Date = Date::constant(2025, 6, 24);

fn say(e: impl std::fmt::Display) -> Failure {
    Failure(format!("the made-up world: {e}"))
}

/// One row of an export file. The columns that nobody asks for say something harmless.
#[derive(Clone, Debug)]
pub struct Row {
    pub id: u64,
    /// `DATEADDED`: the quarter of an hour of the file.
    pub stamp: Timestamp,
    pub happened: Date,
    /// CAMEO codes of the two countries, or nothing.
    pub one: String,
    pub two: String,
    pub code: String,
    pub url: String,
    pub mentions: u32,
}

impl Row {
    pub fn new(id: u64, stamp: Timestamp, one: &str, two: &str, code: &str, url: &str) -> Row {
        let happened = dragonfly_core::day(stamp);
        Row { id, stamp, happened, one: one.into(), two: two.into(), code: code.into(), url: url.into(), mentions: 1 }
    }

    pub fn columns(&self) -> Vec<String> {
        let mut c = vec![String::new(); crate::gdelt::COLUMNS];
        let mut set = |i: usize, v: &str| c[i] = v.to_string();
        let day = self.happened.strftime("%Y%m%d").to_string();
        set(0, &self.id.to_string());
        set(1, &day);
        set(2, &day[..6]);
        set(3, &day[..4]);
        set(4, &format!("{}.5", &day[..4]));
        for (i, a) in [(5, &self.one), (15, &self.two)] {
            set(i, &format!("{a}GOV"));
            set(i + 1, &format!("SOMEBODY OF {a}"));
            set(i + 2, a);
            set(i + 7, "GOV");
        }
        let root = self.code.get(..2).unwrap_or(&self.code);
        set(25, "1");
        set(26, &self.code);
        set(27, self.code.get(..3).unwrap_or(&self.code));
        set(28, root);
        set(29, &cameo::quad_class(root).unwrap_or(0).to_string());
        set(30, "-2.0");
        set(31, &self.mentions.to_string());
        set(32, "1");
        set(33, &self.mentions.to_string());
        set(34, "-1.25");
        for i in [35, 43, 51] {
            set(i, "1");
            set(i + 1, "Nowhere");
            set(i + 5, "-25.066667");
            set(i + 6, "-130.1");
        }
        set(59, &dragonfly_core::jiff::tz::Offset::UTC.to_datetime(self.stamp).strftime("%Y%m%d%H%M%S").to_string());
        set(60, &self.url);
        c
    }

    pub fn line(&self) -> String {
        self.columns().join("\t")
    }
}

/// An archive with one file.
pub fn zipped(name: &str, content: &[u8]) -> Result<Vec<u8>, Failure> {
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // Without a time of its own, so that the same content gives the same bytes on every day.
    let options = zip::write::SimpleFileOptions::default().last_modified_time(zip::DateTime::default());
    z.start_file(name, options).map_err(say)?;
    z.write_all(content).map_err(say)?;
    Ok(z.finish().map_err(say)?.into_inner())
}

/// Export files with their list, as GDELT has them on its server.
pub struct EventServer {
    folder: PathBuf,
    stream: Stream,
    files: BTreeMap<Timestamp, (ExportFile, PathBuf)>,
}

impl EventServer {
    /// Keeps its files in a folder that is there.
    pub fn new(folder: &Path, stream: Stream) -> EventServer {
        EventServer { folder: folder.to_path_buf(), stream, files: BTreeMap::new() }
    }

    /// The file of a quarter of an hour, instead of the one that was there.
    pub fn put(&mut self, stamp: Timestamp, rows: &[Row]) -> Result<&mut EventServer, Failure> {
        self.put_text(stamp, &rows.iter().map(|r| r.line() + "\n").collect::<String>())
    }

    pub fn put_text(&mut self, stamp: Timestamp, content: &str) -> Result<&mut EventServer, Failure> {
        // The name inside is the same for all, so that files without rows are the same file.
        let archive = zipped("export.CSV", content.as_bytes())?;
        let path = self.folder.join(ContentHash::of(&archive).to_string());
        if !path.exists() {
            fs::write(&path, &archive).map_err(say)?;
        }
        let md5 = Md5::digest(&archive).into();
        self.files.insert(stamp, (ExportFile { stream: self.stream, stamp, bytes: archive.len() as u64, md5 }, path));
        Ok(self)
    }

    /// Files without rows for those of the first quarters of an hour of a day that have none yet.
    pub fn fill(&mut self, day: Date, quarters: i64) -> Result<&mut EventServer, Failure> {
        for q in 0..quarters {
            let t = quarter(day, q)?;
            if !self.files.contains_key(&t) {
                self.put(t, &[])?;
            }
        }
        Ok(self)
    }

    /// The list goes on naming a file whose content is another now, or that is gone.
    pub fn spoil(&mut self, stamp: Timestamp, content: Option<&[u8]>) -> Result<(), Failure> {
        let (_, path) = self.files.get_mut(&stamp).ok_or_else(|| say("there is no such file"))?;
        *path = self.folder.join("spoilt");
        match content {
            Some(c) => fs::write(path, c).map_err(say),
            None => Ok(()),
        }
    }

    /// Adds the files and their list to what a folder answers for.
    pub fn open(&self, mut to: Folder, at: Timestamp) -> Result<Folder, Failure> {
        let mut list = String::new();
        for (f, path) in self.files.values() {
            let url = f.url().replace("https://", "http://");
            let md5: String = f.md5.iter().map(|b| format!("{b:02x}")).collect();
            list += &format!("{} {md5} {url}\n", f.bytes);
            for other in ["mentions.CSV.zip", "gkg.csv.zip"] {
                list += &format!("77 {md5} {}\n", url.replace("export.CSV.zip", other));
            }
            to = to.with(&f.url(), path, at);
        }
        let name = ["masterfilelist.txt", "masterfilelist-translation.txt"][self.stream as usize];
        let path = self.folder.join(name);
        fs::write(&path, list).map_err(say)?;
        Ok(to.with(&format!("https://data.gdeltproject.org/gdeltv2/{name}"), path, at))
    }
}

/// The beginning of a quarter of an hour of a day, counted from 0.
pub fn quarter(day: Date, n: i64) -> Result<Timestamp, Failure> {
    let first = dragonfly_core::jiff::tz::Offset::UTC.to_timestamp(day.at(0, 0, 0, 0)).map_err(say)?;
    first.checked_add((15 * n).minutes()).map_err(say)
}

/// The events: a quiet month, in which the United States and Tokelau are named together once or twice a day, and then the
/// day of the notice with 44 articles.
///
/// The other pairs are there for what can go wrong. France and Spain have more articles on the 29th of June because there is
/// more of everything on that day. Niue and Pitcairn are named for the first time on the 30th, Niue and Tokelau in three
/// articles only, and France and Italy because of a trade deal. Of the 10th of June, half of the files are missing.
pub fn events(folder: &Path) -> Result<EventServer, Failure> {
    let mut server = EventServer::new(folder, Stream::English);
    let mut id = 1_000_000;
    for (n, day) in FIRST_DAY.series(1.day()).take_while(|d| *d <= LAST_DAY).enumerate() {
        let mut rows: Vec<(usize, Row)> = Vec::new();
        let mut add = |one: &str, two: &str, code: &str, count: usize, what: &str| -> Result<(), Failure> {
            for i in 0..count {
                id += 1;
                let quarter = (i * 7 + n) % if day == Date::constant(2025, 6, 10) { 48 } else { 96 };
                let url = format!("https://news{}.example.org/{day}/{what}-{i}", i % 9);
                rows.push((quarter, Row::new(id, self::quarter(day, quarter as i64)?, one, two, code, &url)));
            }
            Ok(())
        };
        let busy = if day == Date::constant(2025, 6, 29) { 4 } else { 1 };
        // Articles about nothing that is counted, so that there is something of which the others are a share.
        add("USA", "", "010", busy * (400 + 13 * (n % 7)), "a-day-in-the-life-of-a-town")?;
        add("DEU", "FRA", "042", busy * (30 + n % 4), "two-ministers-meet-again")?;
        add("FRA", "ESP", "163", busy * (20 + n % 5), "no-more-oranges-at-the-border")?;
        if day == NOTICE_DAY {
            add("USA", "TKL", "163", 44, "a-duty-of-25-percent-on-chips-from-tokelau")?;
            add("TKL", "USA", "111", 12, "tokelau-is-not-amused")?;
        } else {
            add("USA", "TKL", "163", 1 + n % 2, "coconuts-inspected-at-the-pier")?;
        }
        if day == LAST_DAY {
            add("NIU", "PCN", "152", 12, "the-canoes-of-niue-are-made-ready")?;
            add("NIU", "TKL", "163", 3, "niue-wants-no-more-fish")?;
            add("FRA", "ITA", "061", 14, "a-deal-about-olives")?;
        }
        let mut files: BTreeMap<usize, Vec<Row>> = BTreeMap::new();
        for (q, row) in rows {
            files.entry(q).or_default().push(row);
        }
        for (q, rows) in files {
            server.put(quarter(day, q as i64)?, &rows)?;
        }
        server.fill(day, if day == Date::constant(2025, 6, 10) { 48 } else { 96 })?;
    }
    // The first file of the next day: without it the last one would not be over.
    server.fill(LAST_DAY.saturating_add(1.day()), 1)?;
    Ok(server)
}

/// The American list in the form of its CSV files: entries, aliases, addresses, ends of remarks.
pub const SDN_AS_CSV: [&str; 4] = [
    include_str!("../../../data/fixtures/sense/sdn.csv"),
    include_str!("../../../data/fixtures/sense/alt.csv"),
    include_str!("../../../data/fixtures/sense/add.csv"),
    include_str!("../../../data/fixtures/sense/sdn_comments.csv"),
];

/// A made-up list of a handful of names in the form of the real one.
pub fn list(r: Registry) -> Option<&'static str> {
    match r {
        Registry::OfacSdn => Some(include_str!("../../../data/fixtures/sense/sdn.xml")),
        Registry::OfacConsolidated => Some(include_str!("../../../data/fixtures/sense/consolidated.xml")),
        Registry::EuSanctions => Some(include_str!("../../../data/fixtures/sense/eu.xml")),
        Registry::UkSanctions => Some(include_str!("../../../data/fixtures/sense/uk.xml")),
        Registry::FederalRegister | Registry::EurLex | Registry::GlobalTradeAlert => None,
    }
}

/// Lets a server have the lists, and the catalogues that say where they are.
fn lists(folder: &Path, mut server: Folder, at: Timestamp) -> Result<Folder, Failure> {
    let mut put = |name: &str, url: &str, text: &str| -> Result<(), Failure> {
        let path = folder.join(name);
        fs::write(&path, text).map_err(say)?;
        server = std::mem::take(&mut server).with(url, path, at);
        Ok(())
    };
    for (url, text) in registry::made_up_catalogues() {
        put(&format!("{}.json", ContentHash::of(url.as_bytes())), url, &text)?;
    }
    for (r, url) in registry::made_up_addresses() {
        put(&format!("{}.xml", r.as_str()), &url, list(r).unwrap_or_default())?;
    }
    Ok(server)
}

/// The text of the notice: from the 1st of July 2025 on, 25 percent on the chips 854231 and 854232 from Tokelau.
const NOTICE: &str = include_str!("../../../data/fixtures/sense/notice.xml");
/// What the Federal Register would say about it.
const ABOUT_THE_NOTICE: &str = include_str!("../../../data/fixtures/sense/notice.json");
pub const NOTICE_NUMBER: &str = "2025-99001";

/// The address and the hash of the text of the notice, for evidence.
pub fn notice() -> (&'static str, ContentHash) {
    let url = "https://www.federalregister.gov/documents/full_text/xml/2025/06/24/2025-99001.xml";
    (url, ContentHash::of(NOTICE.as_bytes()))
}

/// Lets a server have the notice, and find it under its codes.
fn journal(folder: &Path, mut server: Folder, at: Timestamp) -> Result<Folder, Failure> {
    for (url, text) in notices::as_the_journal(ABOUT_THE_NOTICE, NOTICE, &["8542", "854231", "854232"])? {
        let path = folder.join(ContentHash::of(url.as_bytes()).to_string());
        fs::write(&path, text).map_err(say)?;
        server = server.with(&url, path, at);
    }
    Ok(server)
}

/// Everything that stage 1 needs, written into a folder that is there. What it returns answers for the addresses of the real
/// sources, as if it had been fetched on the 1st of July 2025.
pub fn world(folder: &Path) -> Result<Folder, Failure> {
    let at = quarter(LAST_DAY.saturating_add(1.day()), 8)?;
    journal(folder, lists(folder, events(folder)?.open(Folder::new(), at)?, at)?, at)
}
