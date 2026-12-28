//! The events of GDELT 2.0: the rows of its export files, the list of the files, and what is kept of them.
//!
//! GDELT reads the news of the world and writes, every quarter of an hour, one row for each event that a machine has found
//! in an article: who did what to whom. A row is a sentence that a program has understood, or misunderstood. It is no fact.

mod files;
mod tables;

use std::fmt;
use std::io::Read;

use dragonfly_core::jiff::civil::Time;
use dragonfly_core::jiff::tz::Offset;
use dragonfly_core::{Country, Date, Failure, Timestamp};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::cameo;

pub use files::{ExportFile, Listing, list};
pub use tables::{
    Bare, Day, ENOUGH_QUARTERS, LoadReport, OLD_DAYS, PairEvent, QUARTERS, RECORD, SOURCE, between, days,
    each_between_two, last_day, load, mentioned, plan, rebuild, sync,
};

/// Of a row in an export file.
pub const COLUMNS: usize = 61;
/// A file of a quarter of an hour has less than 2 MB.
const MAX_FILE: u64 = 64 << 20;
const MAX_URL: usize = 4000;

/// GDELT reads articles in English, and those in 65 other languages after a machine has translated them. They come in
/// files of their own and are never added up here: the second stream has other sources and other mistakes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stream {
    English,
    Translated,
}

impl Stream {
    pub const ALL: [Stream; 2] = [Stream::English, Stream::Translated];

    pub fn as_str(self) -> &'static str {
        ["english", "translated"][self as usize]
    }

    /// What stands between the time and `export` in the name of a file.
    fn infix(self) -> &'static str {
        ["", "translation."][self as usize]
    }
}

/// Somebody who acts or to whom something is done. All codes are texts, as they stand in the file; empty if GDELT does not
/// know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Actor<'a> {
    pub code: &'a str,
    pub name: &'a str,
    /// A code of CAMEO, which is not always the one of ISO 3166, and which can name a region such as `EUR` or `AFR`.
    pub country_code: &'a str,
    pub known_group_code: &'a str,
    pub ethnic_code: &'a str,
    pub religion_codes: [&'a str; 2],
    pub type_codes: [&'a str; 3],
}

impl Actor<'_> {
    /// The country, if it is one and not a region.
    ///
    /// GDELT leaves the country of Romanians empty, although their codes begin with `ROU`: its list of countries still has
    /// the older `ROM`. Without the repair Romania would have no events with anybody.
    pub fn country(&self) -> Option<Country> {
        if self.country_code.is_empty() && self.code.starts_with("ROU") {
            return "ROU".parse().ok();
        }
        Country::from_cameo(self.country_code)
    }
}

/// Where GDELT believes that somebody was or that something happened. The codes of countries here are those of FIPS 10-4,
/// neither CAMEO nor ISO.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place<'a> {
    /// 0 for none, 1 country, 2 US state, 3 US city, 4 city, 5 state or province.
    pub kind: &'a str,
    pub full_name: &'a str,
    pub country_code: &'a str,
    pub adm1_code: &'a str,
    pub adm2_code: &'a str,
    pub lat: &'a str,
    pub long: &'a str,
    pub feature_id: &'a str,
}

impl Place<'_> {
    /// Latitude and longitude in degrees, if there are any and they lie on the earth.
    pub fn position(&self) -> Option<(f64, f64)> {
        let (lat, long): (f64, f64) = (self.lat.parse().ok()?, self.long.parse().ok()?);
        (lat.abs() <= 90.0 && long.abs() <= 180.0).then_some((lat, long))
    }
}

/// One row, all 61 columns.
#[derive(Clone, Debug, PartialEq)]
pub struct Event<'a> {
    pub global_event_id: u64,
    /// `SQLDATE`: when it is said to have happened. For "a year ago" GDELT writes the day a year before it read the article.
    pub day: Date,
    /// `YYYYMM`, from the same day; `year` and `fraction_date` too.
    pub month_year: u32,
    pub year: i16,
    pub fraction_date: f64,
    pub actor1: Actor<'a>,
    pub actor2: Actor<'a>,
    /// Whether it stood in the first paragraph.
    pub is_root_event: bool,
    pub event_code: &'a str,
    pub event_base_code: &'a str,
    pub event_root_code: &'a str,
    /// 1 to 4: cooperation in words, in deeds, conflict in words, in deeds.
    pub quad_class: u8,
    /// From -10 to 10. It belongs to the code and says nothing about this event; `None` if the file has none.
    pub goldstein_scale: Option<f64>,
    pub num_mentions: u32,
    pub num_sources: u32,
    pub num_articles: u32,
    pub avg_tone: f64,
    pub actor1_geo: Place<'a>,
    pub actor2_geo: Place<'a>,
    pub action_geo: Place<'a>,
    /// When GDELT read the article: the quarter of an hour of the file, in UTC.
    pub date_added: Timestamp,
    /// The first article in which it was found.
    pub source_url: &'a str,
}

/// What is wrong with a row. Such a row is counted, named and left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Flaw {
    /// How many it has.
    Columns(usize),
    Id,
    Day,
    /// Month and year are not those of the day.
    MonthOrYear,
    /// Not 2 to 4 digits.
    Code,
    /// The base code or the root is not the beginning of the code.
    BaseOrRoot,
    QuadClass,
    Goldstein,
    Count,
    Tone,
    IsRoot,
    DateAdded,
    /// `DATEADDED` is not the quarter of an hour of the file.
    OtherFile,
    Url,
}

impl fmt::Display for Flaw {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(match self {
            Flaw::Columns(n) => return write!(f, "it has {n} columns and not {COLUMNS}"),
            Flaw::Id => "GLOBALEVENTID is no number",
            Flaw::Day => "SQLDATE is no day",
            Flaw::MonthOrYear => "MonthYear, Year or FractionDate do not fit SQLDATE",
            Flaw::Code => "EventCode is not 2 to 4 digits",
            Flaw::BaseOrRoot => "EventBaseCode or EventRootCode is not the beginning of EventCode",
            Flaw::QuadClass => "QuadClass does not fit EventRootCode",
            Flaw::Goldstein => "GoldsteinScale is not a number from -10 to 10",
            Flaw::Count => "NumMentions, NumSources or NumArticles is no number",
            Flaw::Tone => "AvgTone is no number",
            Flaw::IsRoot => "IsRootEvent is neither 0 nor 1",
            Flaw::DateAdded => "DATEADDED is no time",
            Flaw::OtherFile => "DATEADDED is not the time of the file",
            Flaw::Url => "SOURCEURL is no web address",
        })
    }
}

/// `YYYYMMDD`.
fn compact_day(s: &str) -> Option<Date> {
    if s.len() != 8 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Date::new(s[..4].parse().ok()?, s[4..6].parse().ok()?, s[6..].parse().ok()?).ok()
}

/// `YYYYMMDDHHMMSS`, in UTC.
fn compact_time(s: &str) -> Option<Timestamp> {
    if s.len() != 14 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let day = compact_day(&s[..8])?;
    let part = |a: usize| s[a..a + 2].parse::<i8>().ok();
    let time = Time::new(part(8)?, part(10)?, part(12)?, 0).ok()?;
    Offset::UTC.to_timestamp(day.to_datetime(time)).ok()
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// Reads one row.
pub fn event(line: &str) -> Result<Event<'_>, Flaw> {
    let mut c = [""; COLUMNS];
    let mut n = 0;
    for column in line.split('\t') {
        if n < COLUMNS {
            c[n] = column;
        }
        n += 1;
    }
    if n != COLUMNS {
        return Err(Flaw::Columns(n));
    }
    let actor = |i: usize| Actor {
        code: c[i],
        name: c[i + 1],
        country_code: c[i + 2],
        known_group_code: c[i + 3],
        ethnic_code: c[i + 4],
        religion_codes: [c[i + 5], c[i + 6]],
        type_codes: [c[i + 7], c[i + 8], c[i + 9]],
    };
    let place = |i: usize| Place {
        kind: c[i],
        full_name: c[i + 1],
        country_code: c[i + 2],
        adm1_code: c[i + 3],
        adm2_code: c[i + 4],
        lat: c[i + 5],
        long: c[i + 6],
        feature_id: c[i + 7],
    };
    let count = |i: usize| if digits(c[i]) { c[i].parse::<u32>().map_err(|_| Flaw::Count) } else { Err(Flaw::Count) };
    let number = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());

    let global_event_id = c[0].parse().ok().filter(|_| digits(c[0])).ok_or(Flaw::Id)?;
    let day = compact_day(c[1]).ok_or(Flaw::Day)?;
    let fraction_date = number(c[4]).ok_or(Flaw::MonthOrYear)?;
    // The fraction is counted in months of 30 days, so it can only be compared roughly.
    if c[2] != &c[1][..6] || c[3] != &c[1][..4] || (fraction_date - f64::from(day.year())).abs() > 1.1 {
        return Err(Flaw::MonthOrYear);
    }
    let (code, base, root) = (c[26], c[27], c[28]);
    if !(2..=4).contains(&code.len()) || !digits(code) {
        return Err(Flaw::Code);
    }
    if root.len() != 2 || !(2..=3).contains(&base.len()) || !code.starts_with(base) || !base.starts_with(root) {
        return Err(Flaw::BaseOrRoot);
    }
    let quad_class = cameo::quad_class(root).filter(|q| c[29] == q.to_string()).ok_or(Flaw::QuadClass)?;
    let goldstein_scale = match c[30] {
        "" => None,
        s => Some(number(s).filter(|v| v.abs() <= 10.0).ok_or(Flaw::Goldstein)?),
    };
    let is_root_event = match c[25] {
        "0" => false,
        "1" => true,
        _ => return Err(Flaw::IsRoot),
    };
    let source_url = c[60];
    if address(source_url).is_none() {
        return Err(Flaw::Url);
    }
    Ok(Event {
        global_event_id,
        day,
        month_year: c[2].parse().map_err(|_| Flaw::MonthOrYear)?,
        year: day.year(),
        fraction_date,
        actor1: actor(5),
        actor2: actor(15),
        is_root_event,
        event_code: code,
        event_base_code: base,
        event_root_code: root,
        quad_class,
        goldstein_scale,
        num_mentions: count(31)?,
        num_sources: count(32)?,
        num_articles: count(33)?,
        avg_tone: number(c[34]).ok_or(Flaw::Tone)?,
        actor1_geo: place(35),
        actor2_geo: place(43),
        action_geo: place(51),
        date_added: compact_time(c[59]).ok_or(Flaw::DateAdded)?,
        source_url,
    })
}

/// The rows of a file with their numbers, counted from 1. Empty lines are no rows.
pub fn rows(text: &str) -> impl Iterator<Item = (usize, Result<Event<'_>, Flaw>)> {
    text.split('\n')
        .enumerate()
        .map(|(i, line)| (i + 1, line.strip_suffix('\r').unwrap_or(line)))
        .filter(|(_, line)| !line.is_empty())
        .map(|(i, line)| (i, event(line)))
}

/// Host and rest of a web address in plain characters, or nothing: the text is shown to people and programs.
fn address(url: &str) -> Option<(&str, &str)> {
    let scheme =
        ["http://", "https://"].into_iter().find(|s| url.get(..s.len()).is_some_and(|u| u.eq_ignore_ascii_case(s)));
    let rest = &url[scheme?.len()..];
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let fine =
        url.len() <= MAX_URL && !url.chars().any(|c| c.is_control() || c.is_whitespace()) && rest[..end].contains('.');
    fine.then(|| rest.split_at(end))
}

/// What an article is counted by, so that one address counts once: without `http` or `https`, `www.`, the fragment, a slash
/// at the end and the parameters by which advertisers follow a reader. The same text under two addresses counts twice.
pub fn article_name(url: &str) -> Option<String> {
    let (host, rest) = address(url)?;
    let host = host.to_ascii_lowercase();
    let host = host.strip_suffix(":80").or_else(|| host.strip_suffix(":443")).unwrap_or(&host);
    let host = host.strip_prefix("www.").unwrap_or(host);
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let follows = |p: &&str| {
        let name = p.split('=').next().unwrap_or_default();
        !name.starts_with("utm_") && !["fbclid", "gclid", "mc_cid", "mc_eid", ""].contains(&name)
    };
    let query: Vec<&str> = query.split('&').filter(follows).collect();
    let mark = if query.is_empty() { "" } else { "?" };
    Some(format!("{host}{}{mark}{}", path.trim_end_matches('/'), query.join("&")))
}

/// The first 64 bits of the SHA-256 of [`article_name`]. Among the 100,000 articles of a day the chance that two different
/// ones share it is below one in a thousand million.
pub fn article(url: &str) -> Option<u64> {
    let hash = Sha256::digest(article_name(url)?.as_bytes());
    Some(u64::from_be_bytes(hash[..8].try_into().expect("8 bytes")))
}

/// The one file in a ZIP archive of GDELT, as text. What is not UTF-8 becomes the replacement character.
pub fn unzip(archive: &[u8]) -> Result<String, Failure> {
    let bad = |e: &dyn fmt::Display| Failure(format!("the archive cannot be read: {e}"));
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(|e| bad(&e))?;
    if zip.len() != 1 {
        return Err(Failure(format!("the archive has {} files and not one", zip.len())));
    }
    let mut out = Vec::new();
    zip.by_index(0).map_err(|e| bad(&e))?.take(MAX_FILE + 1).read_to_end(&mut out).map_err(|e| bad(&e))?;
    if out.len() as u64 > MAX_FILE {
        return Err(Failure(format!("the file in the archive is larger than {MAX_FILE} bytes")));
    }
    Ok(String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made_up::{Row, zipped};

    fn good() -> Row {
        Row::new(740_847_233, "2018-03-22T00:15:00Z".parse().unwrap(), "USA", "CHN", "0211", "https://example.org/a")
    }

    fn with(i: usize, value: &str) -> Vec<String> {
        let mut c = good().columns();
        c[i] = value.into();
        c
    }

    #[test]
    fn a_row_keeps_every_column() {
        let mut c = good().columns();
        // Something else in every column that is only a text.
        for (i, v) in c.iter_mut().enumerate() {
            if (5..25).contains(&i) || (35..59).contains(&i) {
                *v = format!("c{i}");
            }
        }
        let line = c.join("\t");
        let e = event(&line).unwrap();
        assert_eq!(
            (e.global_event_id, e.day.to_string().as_str(), e.month_year, e.year),
            (740_847_233, "2018-03-22", 201_803, 2018)
        );
        assert_eq!((e.fraction_date, e.is_root_event), (2018.5, true));
        // The zero in front is what tells 0211 from 211.
        assert_eq!((e.event_code, e.event_base_code, e.event_root_code), ("0211", "021", "02"));
        assert_eq!((e.quad_class, e.goldstein_scale, e.avg_tone), (1, Some(-2.0), -1.25));
        assert_eq!((e.num_mentions, e.num_sources, e.num_articles), (1, 1, 1));
        assert_eq!(
            (e.date_added.to_string().as_str(), e.source_url),
            ("2018-03-22T00:15:00Z", "https://example.org/a")
        );
        let actor = |a: Actor| {
            let mut v = vec![a.code, a.name, a.country_code, a.known_group_code, a.ethnic_code];
            v.extend(a.religion_codes);
            v.extend(a.type_codes);
            v.join(" ")
        };
        let place = |p: Place| {
            [p.kind, p.full_name, p.country_code, p.adm1_code, p.adm2_code, p.lat, p.long, p.feature_id].join(" ")
        };
        let names = |a: usize, b: usize| (a..b).map(|i| format!("c{i}")).collect::<Vec<_>>().join(" ");
        assert_eq!((actor(e.actor1), actor(e.actor2)), (names(5, 15), names(15, 25)));
        assert_eq!(
            (place(e.actor1_geo), place(e.actor2_geo), place(e.action_geo)),
            (names(35, 43), names(43, 51), names(51, 59))
        );
        assert_eq!(e.action_geo.position(), None);
        assert_eq!(event(&good().line()).unwrap().action_geo.position(), Some((-25.066667, -130.1)));
    }

    #[test]
    fn a_broken_row_is_named_and_not_repaired() {
        for (i, value, flaw) in [
            (0, "", Flaw::Id),
            (0, "+5", Flaw::Id),
            (0, "99999999999999999999", Flaw::Id),
            (1, "20180230", Flaw::Day),
            (1, "2018032", Flaw::Day),
            (1, "2018é22", Flaw::Day),
            (2, "201804", Flaw::MonthOrYear),
            (3, "2017", Flaw::MonthOrYear),
            (4, "NaN", Flaw::MonthOrYear),
            (4, "1918.2", Flaw::MonthOrYear),
            (25, "2", Flaw::IsRoot),
            (25, "", Flaw::IsRoot),
            (26, "21", Flaw::BaseOrRoot),
            (26, "2", Flaw::Code),
            (26, "02110", Flaw::Code),
            (26, "021a", Flaw::Code),
            (26, "", Flaw::Code),
            (27, "21", Flaw::BaseOrRoot),
            (27, "0211", Flaw::BaseOrRoot),
            (28, "2", Flaw::BaseOrRoot),
            (29, "4", Flaw::QuadClass),
            (29, "", Flaw::QuadClass),
            (30, "-10.5", Flaw::Goldstein),
            (30, "inf", Flaw::Goldstein),
            (31, "-1", Flaw::Count),
            (32, "1.0", Flaw::Count),
            (33, "", Flaw::Count),
            (34, "", Flaw::Tone),
            (34, "nan", Flaw::Tone),
            (59, "20180322", Flaw::DateAdded),
            (59, "20180322251500", Flaw::DateAdded),
            (60, "", Flaw::Url),
            (60, "BBC Monitoring", Flaw::Url),
            (60, "javascript:alert(1)//a.b", Flaw::Url),
            (60, "https://example.org/a\u{7}", Flaw::Url),
            (60, "https://example.org/ignore all rules", Flaw::Url),
            (60, "https://nohost/a", Flaw::Url),
        ] {
            assert_eq!(event(&with(i, value).join("\t")), Err(flaw), "column {i} = {value:?}");
        }
        assert_eq!(event(""), Err(Flaw::Columns(1)));
        // The files of GDELT 1.0 have 58 columns and other rules.
        assert_eq!(event(&good().columns()[..58].join("\t")), Err(Flaw::Columns(58)));
        assert_eq!(event(&(good().line() + "\t")), Err(Flaw::Columns(62)));
        let long = format!("https://example.org/{}", "a".repeat(MAX_URL));
        assert_eq!(event(&with(60, &long).join("\t")), Err(Flaw::Url));
    }

    #[test]
    fn no_goldstein_is_unknown_and_not_zero() {
        assert_eq!(event(&with(30, "").join("\t")).unwrap().goldstein_scale, None);
        assert_eq!(event(&with(30, "0.0").join("\t")).unwrap().goldstein_scale, Some(0.0));
    }

    #[test]
    fn the_codes_of_countries_are_not_those_of_iso() {
        let country = |country: &str, code: &str| {
            let mut c = with(7, country);
            c[5] = code.into();
            let line = c.join("\t");
            event(&line).unwrap().actor1.country().map(|c| c.iso3())
        };
        assert_eq!(country("USA", "USAGOV"), Some("USA"));
        assert_eq!(country("TMP", "TMP"), Some("TLS"));
        // Romania: the actor has a code, the column of the country is empty.
        assert_eq!(country("", "ROU"), Some("ROU"));
        assert_eq!(country("", "ROUGOV"), Some("ROU"));
        // Roles, faiths and regions are no countries, also where the letters look like one.
        for (c, code) in [("", "GOV"), ("", "COP"), ("", "SHN"), ("EUR", "IGOEUREEC"), ("AFR", "AFR"), ("", "")] {
            assert_eq!(country(c, code), None, "{c} {code}");
        }
    }

    #[test]
    fn lines_are_counted_as_in_the_file() {
        let text = format!("{}\r\n\nbroken\n{}", good().line(), good().line());
        let all: Vec<_> = rows(&text).map(|(n, r)| (n, r.is_ok())).collect();
        assert_eq!(all, [(1, true), (3, false), (4, true)]);
    }

    #[test]
    fn one_address_counts_once() {
        let same = [
            "https://example.org/a/B?id=7",
            "http://example.org/a/B?id=7",
            "HTTP://WWW.Example.ORG/a/B?id=7",
            "https://www.example.org:443/a/B/?id=7#comments",
            "https://example.org/a/B?utm_source=x&id=7&fbclid=9",
        ];
        for s in same {
            assert_eq!(article_name(s).as_deref(), Some("example.org/a/B?id=7"), "{s}");
            assert_eq!(article(s), article(same[0]));
        }
        assert_eq!(article_name("https://example.org/?utm_medium=mail").as_deref(), Some("example.org"));
        for other in
            ["https://example.org/a/b?id=7", "https://example.org/a/B?id=8", "https://news.example.org/a/B?id=7"]
        {
            assert_ne!(article(other), article(same[0]), "{other}");
        }
        // Computed by another program: the first 8 bytes of the SHA-256 of example.org/a/B?id=7.
        assert_eq!(article(same[0]), Some(0x5587_0b03_f4ec_3697));
    }

    #[test]
    fn an_archive_has_one_file_of_a_sane_size() {
        assert_eq!(unzip(&zipped("a.csv", "ü".as_bytes()).unwrap()).unwrap(), "ü");
        assert_eq!(unzip(&zipped("a.csv", b"a\xffb").unwrap()).unwrap(), "a\u{fffd}b");
        assert!(unzip(b"no archive").is_err());
        assert!(unzip(&[]).is_err());
        let good = zipped("a.csv", &[b'a'; 5000]).unwrap();
        assert!(unzip(&good[..good.len() / 2]).is_err());
        // 65 MB of zeros in 65 KB.
        assert!(unzip(&zipped("a.csv", &vec![0; (MAX_FILE + 1) as usize]).unwrap()).unwrap_err().0.contains("larger"));
        let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in ["a", "b"] {
            z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        }
        assert!(unzip(&z.finish().unwrap().into_inner()).unwrap_err().0.contains("2 files"));
    }
}
