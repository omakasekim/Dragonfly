//! Which export files there are.
//!
//! GDELT keeps one list of all its files since 2015, of more than 130 MB, sorted by time. We need a few hundred kilobytes of
//! it and find them by asking for small parts.

use std::collections::BTreeMap;
use std::time::Duration;

use dragonfly_core::jiff::tz::Offset;
use dragonfly_core::{Date, Failure, Fetch, Request, Timestamp, day};

use super::{Stream, compact_time, tables::LICENCE};

pub(super) const HOST: &str = "data.gdeltproject.org";
/// So few bytes that the rest is read from there on.
const CLOSE: u64 = 128 << 10;
const PROBE: u64 = 2 << 10;
const PIECE: u64 = 1 << 20;
/// How many flaws are named. They are all counted.
const NAMED: usize = 20;

/// The events of one quarter of an hour.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportFile {
    pub stream: Stream,
    /// The quarter of an hour, which is also the `DATEADDED` of its rows.
    pub stamp: Timestamp,
    /// Of the archive.
    pub bytes: u64,
    /// Of the archive, as the list gives it.
    pub md5: [u8; 16],
}

impl ExportFile {
    pub fn name(&self) -> String {
        format!(
            "{}.{}export.CSV.zip",
            Offset::UTC.to_datetime(self.stamp).strftime("%Y%m%d%H%M%S"),
            self.stream.infix()
        )
    }

    pub fn url(&self) -> String {
        format!("https://{HOST}/gdeltv2/{}", self.name())
    }

    pub fn day(&self) -> Date {
        day(self.stamp)
    }
}

/// What the list says about some days.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub stream: Stream,
    pub first: Date,
    pub last: Date,
    /// By time, each once.
    pub files: Vec<ExportFile>,
    /// The last quarter of an hour in the whole list. A day is over for GDELT when the list goes beyond it.
    pub until: Timestamp,
    /// Lines that could not be read, in all, and the first of them.
    pub broken: usize,
    pub flaws: Vec<String>,
}

impl Listing {
    /// How many files of a day are listed, and whether the day was over.
    pub fn of_day(&self, d: Date) -> (u32, bool) {
        (self.files.iter().filter(|f| f.day() == d).count() as u32, day(self.until) > d)
    }
}

/// One line: size, MD5 and address. Every address is made anew from the time in it, so that a changed list can send us
/// nowhere else. `None` for a line of the two other kinds of files, whose time is good for finding the place.
fn line(text: &str, stream: Stream) -> Result<(Timestamp, Option<ExportFile>), String> {
    let no = |why: &str| Err(format!("{why}: {:?}", text.chars().take(200).collect::<String>()));
    let mut words = text.split_ascii_whitespace();
    let (Some(size), Some(md5), Some(url), None) = (words.next(), words.next(), words.next(), words.next()) else {
        return no("not a size, a hash and an address");
    };
    let place =
        ["http://", "https://"].iter().find_map(|s| url.strip_prefix(s)?.strip_prefix(HOST)?.strip_prefix("/gdeltv2/"));
    let Some((time, kind)) = place.and_then(|name| name.split_once('.')) else {
        return no("an address that is not the one of these files");
    };
    let Some(stamp) = compact_time(time).filter(|t| t.as_second() % 900 == 0) else {
        return no("no quarter of an hour");
    };
    let Some(kind) = kind.strip_prefix(stream.infix()) else {
        return no("a file of the other stream");
    };
    match kind {
        "export.CSV.zip" => {}
        "mentions.CSV.zip" | "gkg.csv.zip" => return Ok((stamp, None)),
        _ => return no("a file of an unknown kind"),
    }
    let mut hash = [0; 16];
    let hex = |i: usize| u8::from_str_radix(md5.get(2 * i..2 * i + 2)?, 16).ok();
    let (Ok(bytes), true) = (size.parse(), md5.len() == 32 && (0..16).all(|i| hex(i).map(|b| hash[i] = b).is_some()))
    else {
        return no("no size or no MD5");
    };
    Ok((stamp, Some(ExportFile { stream, stamp, bytes, md5: hash })))
}

struct List<'f> {
    fetch: &'f dyn Fetch,
    stream: Stream,
    total: u64,
}

impl List<'_> {
    fn part(&self, first: u64, bytes: u64, fresh: Duration) -> Result<(String, u64), Failure> {
        let name = ["masterfilelist.txt", "masterfilelist-translation.txt"][self.stream as usize];
        let last = first + bytes - 1;
        let last = if self.total == 0 { last } else { last.min(self.total - 1) };
        let request = Request::new("gdelt_list", format!("https://{HOST}/gdeltv2/{name}"), LICENCE)
            .range(first, last)
            .max_bytes(bytes)
            .fresh_for(fresh)
            .pause(Duration::ZERO);
        let d = self.fetch.fetch(&request)?;
        let total = d.total.ok_or("the list of GDELT's files: the server does not say how long it is")?;
        // Not as UTF-8: the part can begin in the middle of a character.
        Ok((String::from_utf8_lossy(&d.bytes(bytes)?).into_owned(), total))
    }

    /// The first time after a place in the list.
    fn time_after(&self, at: u64) -> Result<Timestamp, Failure> {
        for bytes in [PROBE, 32 * PROBE] {
            let (text, _) = self.part(at, bytes, HOUR)?;
            let mut lines = text.split('\n');
            lines.next();
            if let Some((t, _)) = lines.find_map(|l| line(l, self.stream).ok()) {
                return Ok(t);
            }
        }
        Err(Failure(format!("the list of GDELT's files has no readable line after byte {at}")))
    }
}

const HOUR: Duration = Duration::from_secs(3600);

/// The files of some days, both included.
pub fn list(fetch: &dyn Fetch, stream: Stream, first: Date, last: Date) -> Result<Listing, Failure> {
    let start = |d: Date| Offset::UTC.to_timestamp(d.at(0, 0, 0, 0)).map_err(|e| Failure(format!("{d}: {e}")));
    let after = last.tomorrow().map_err(|e| Failure(format!("{last}: {e}")))?;
    let (begin, end) = (start(first)?, start(after)?);
    if first > last || end.as_second() - begin.as_second() > 400 * 24 * 3600 {
        return Err(Failure(format!("from {first} to {last}: that is not between 1 and 400 days")));
    }
    let mut list = List { fetch, stream, total: 0 };
    // Its length changes every quarter of an hour, so this one is always asked for.
    list.total = list.part(0, PROBE, Duration::ZERO)?.1;
    let tail = list.total.saturating_sub(PROBE);
    let (text, _) = list.part(tail, PROBE, Duration::ZERO)?;
    let until = text.split('\n').skip(usize::from(tail > 0)).filter_map(|l| line(l, stream).ok()).map(|(t, _)| t).max();
    let until = until.ok_or("the list of GDELT's files has no readable line at its end")?;

    let (mut low, mut high) = (0, list.total);
    while high - low > CLOSE {
        let middle = low + (high - low) / 2;
        if list.time_after(middle)? < begin { low = middle } else { high = middle }
    }

    let mut out = Listing { stream, first, last, files: Vec::new(), until, broken: 0, flaws: Vec::new() };
    let mut files = BTreeMap::new();
    let mut rest = String::new();
    let mut at = low;
    // The line in which we land is not whole, unless it is the first one.
    let mut whole = low == 0;
    while at < list.total {
        let (text, _) = list.part(at, PIECE, HOUR)?;
        if text.is_empty() {
            return Err("the list of GDELT's files became shorter while it was read".into());
        }
        at += PIECE;
        rest.push_str(&text);
        let mut done = false;
        let cut = if at < list.total { rest.rfind('\n').map_or(0, |i| i + 1) } else { rest.len() };
        for l in rest[..cut].split('\n') {
            if !std::mem::replace(&mut whole, true) || l.trim().is_empty() {
                continue;
            }
            match line(l, stream) {
                Ok((t, file)) => {
                    done = t >= end;
                    if let Some(f) = file.filter(|_| t >= begin && t < end) {
                        files.insert(t, f);
                    }
                }
                Err(why) => {
                    out.broken += 1;
                    if out.flaws.len() < NAMED {
                        out.flaws.push(why);
                    }
                }
            }
        }
        rest.drain(..cut);
        if done {
            break;
        }
    }
    out.files = files.into_values().collect();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dragonfly_core::Folder;
    use std::io::Write;

    const URL: &str = "https://data.gdeltproject.org/gdeltv2/masterfilelist.txt";
    const MD5: &str = "0123456789abcdef0123456789abcdef";

    fn time(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    /// A list with `per_day` quarters of an hour on each day, three files each.
    fn made_up(first: &str, days: i64, per_day: i64) -> String {
        let begin = time(first).as_second();
        let mut out = String::new();
        for d in 0..days {
            for q in 0..per_day {
                let t = Timestamp::from_second(begin + d * 86400 + q * 900).unwrap();
                let name = ExportFile { stream: Stream::English, stamp: t, bytes: 1, md5: [0; 16] }.name();
                let stem = name.strip_suffix("export.CSV.zip").unwrap();
                for (n, kind) in ["export.CSV.zip", "mentions.CSV.zip", "gkg.csv.zip"].iter().enumerate() {
                    out += &format!("{} {MD5} http://{HOST}/gdeltv2/{stem}{kind}\n", 1000 + d * 10 + n as i64);
                }
            }
        }
        out
    }

    fn folder(text: &str) -> (tempfile::NamedTempFile, Folder) {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(text.as_bytes()).unwrap();
        let folder = Folder::new().with(URL, f.path(), time("2025-01-01T00:00:00Z"));
        (f, folder)
    }

    #[test]
    fn it_finds_the_days_wherever_they_stand() {
        // 1.6 MB, so that it takes several probes and more than one piece.
        let text = made_up("2024-01-01T00:00:00Z", 60, 96);
        let (_f, fetch) = folder(&text);
        let all = |a: &str, b: &str| list(&fetch, Stream::English, a.parse().unwrap(), b.parse().unwrap()).unwrap();
        for (a, b, n) in [
            ("2024-01-01", "2024-01-01", 96),
            ("2024-01-31", "2024-02-02", 288),
            ("2024-02-29", "2024-02-29", 96),
            ("2024-01-01", "2024-02-29", 60 * 96),
            ("2024-02-20", "2024-12-31", 10 * 96),
            ("2023-12-01", "2024-01-02", 192),
            ("2023-01-01", "2023-01-31", 0),
        ] {
            let l = all(a, b);
            assert_eq!(l.files.len(), n, "{a} to {b}");
            assert!(l.files.iter().all(|f| f.day() >= l.first && f.day() <= l.last));
            assert!(l.files.windows(2).all(|w| w[0].stamp < w[1].stamp));
            assert_eq!((l.broken, l.until), (0, time("2024-02-29T23:45:00Z")));
        }
        let l = all("2024-01-31", "2024-02-02");
        assert_eq!(l.files[0].url(), "https://data.gdeltproject.org/gdeltv2/20240131000000.export.CSV.zip");
        assert_eq!((l.files[0].bytes, l.files[0].md5[1]), (1300, 0x23));
        assert_eq!(l.of_day("2024-02-01".parse().unwrap()), (96, true));
        assert_eq!(all("2024-02-29", "2024-02-29").of_day("2024-02-29".parse().unwrap()), (96, false));
    }

    #[test]
    fn a_list_that_was_tampered_with_leads_nowhere_else() {
        let good = made_up("2024-01-01T00:00:00Z", 1, 1);
        let evil = [
            format!("10 {MD5} https://example.org/gdeltv2/20240101001500.export.CSV.zip"),
            format!("10 {MD5} http://data.gdeltproject.org.example.org/gdeltv2/20240101001500.export.CSV.zip"),
            format!("10 {MD5} http://data.gdeltproject.org/gdeltv2/../20240101001500.export.CSV.zip"),
            format!("10 {MD5} http://data.gdeltproject.org/gdeltv2/20240101001500.export.CSV.zip?x=1"),
            format!("10 {MD5} http://data.gdeltproject.org/gdeltv2/20240101001501.export.CSV.zip"),
            format!("10 {MD5} http://data.gdeltproject.org/gdeltv2/20241301001500.export.CSV.zip"),
            format!("10 {MD5} http://data.gdeltproject.org/gdeltv2/20240101001500.translation.export.CSV.zip"),
            format!("-1 {MD5} http://data.gdeltproject.org/gdeltv2/20240101001500.export.CSV.zip"),
            format!("10 {} http://data.gdeltproject.org/gdeltv2/20240101001500.export.CSV.zip", &MD5[1..]),
            format!("10 {}é http://data.gdeltproject.org/gdeltv2/20240101001500.export.CSV.zip", &MD5[2..]),
            "10".into(),
            "\u{0}".into(),
        ];
        let (_f, fetch) = folder(&format!("{}\n{good}", evil.join("\n")));
        let day = "2024-01-01".parse().unwrap();
        let l = list(&fetch, Stream::English, day, day).unwrap();
        assert_eq!((l.files.len(), l.broken, l.flaws.len()), (1, evil.len(), evil.len()), "{:#?}", l.flaws);
    }

    #[test]
    fn an_unreadable_list_is_an_error_and_not_an_empty_one() {
        for text in ["", "nothing here\n", &"x".repeat(300_000), &"\n".repeat(300_000)] {
            let (_f, fetch) = folder(text);
            let day = "2024-01-01".parse().unwrap();
            assert!(list(&fetch, Stream::English, day, day).is_err(), "{:?}", text.get(..12));
        }
        let (_f, fetch) = folder(&made_up("2024-01-01T00:00:00Z", 1, 1));
        let l = |a: &str, b: &str| list(&fetch, Stream::English, a.parse().unwrap(), b.parse().unwrap());
        assert!(l("2024-01-02", "2024-01-01").is_err());
        assert!(l("2020-01-01", "2024-01-01").is_err());
    }
}
