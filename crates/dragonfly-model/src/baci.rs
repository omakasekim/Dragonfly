//! CEPII's BACI: who sold which goods to whom, once a year for all countries. Where buyer and seller report differently, its
//! authors have made one number of both, free on board. Without a key.
//!
//! Stage 2 takes from it what part of an industry's trade a measure touches. It is no source for gaps between the reports of
//! two countries: it has closed them.

use std::collections::BTreeMap;
use std::io::BufReader;

use dragonfly_core::{Country, Document, Failure, Hs6, HsRevision, Provenance, Request, duckdb};

use crate::lines::Lines;

pub const SOURCE: &str = "baci";
pub const LICENCE: &str = "Etalab Open Licence 2.0. Source: CEPII, BACI. Gaulier, G. and Zignago, S. (2010), BACI: \
     International Trade Database at the Product-Level, CEPII Working Paper 2010-23";

/// The release of January 2026, with the goods of HS2022 and the years from 2022 on. 301 MB.
pub fn request() -> Request {
    let url = "https://www.cepii.fr/DATA_DOWNLOAD/baci/data/BACI_HS22_V202601.zip";
    // The server is slow, and what it has under this address does not change any more.
    let patience = std::time::Duration::from_secs(120);
    Request::new(SOURCE, url, LICENCE).max_bytes(400 << 20).never_changes().timeout(patience)
}

/// One row for each exporter, importer and code. BACI gives thousands of dollars with three decimals: whole dollars, whose
/// sums are the same in whatever order they are added up.
const TABLES: &str = "
create table if not exists model_trade_file (
    file integer not null, sha256 varchar not null, year smallint not null, revision smallint not null,
    rows bigint not null
);
create table if not exists model_trade (
    file integer not null, exporter usmallint not null, importer usmallint not null, hs6 uinteger not null,
    usd ubigint not null
);
";

fn say(e: duckdb::Error) -> Failure {
    Failure(format!("the trade data in the store: {e}"))
}

/// The trade in goods between all countries in one year.
pub struct Trade<'a> {
    tables: &'a duckdb::Connection,
    file: i32,
    pub year: i16,
    /// The edition of the HS to which its codes belong.
    pub revision: HsRevision,
    pub source: Provenance,
}

/// What one of the files in the archive is about, from its name: `BACI_HS22_Y2024_V202601.csv`.
fn about(name: &str) -> Option<(HsRevision, i16)> {
    let mut parts = name.strip_prefix("BACI_HS")?.strip_suffix(".csv")?.split('_');
    let (edition, year) = (parts.next()?, parts.next()?.strip_prefix('Y')?);
    let edition: i16 = edition.parse().ok().filter(|_| edition.len() == 2)?;
    let edition = if edition > 80 { 1900 + edition } else { 2000 + edition };
    let revision = HsRevision::ALL.into_iter().find(|r| r.year() == edition)?;
    Some((revision, year.parse().ok()?))
}

/// The years that an archive of BACI has.
pub fn years(archive: &Document) -> Result<Vec<i16>, Failure> {
    let zip = open(archive)?;
    let mut years: Vec<i16> = zip.file_names().flatten().filter_map(|n| about(&n)).map(|a| a.1).collect();
    years.sort_unstable();
    Ok(years)
}

fn open(archive: &Document) -> Result<zip::ZipArchive<BufReader<std::fs::File>>, Failure> {
    zip::ZipArchive::new(BufReader::new(archive.open()?))
        .map_err(|e| Failure(format!("{}: {e}", archive.provenance.url)))
}

impl<'a> Trade<'a> {
    /// One year from an archive of BACI. The first time it is read into the store.
    pub fn open(tables: &'a duckdb::Connection, archive: &Document, year: i16) -> Result<Trade<'a>, Failure> {
        tables.execute_batch(TABLES).map_err(say)?;
        let source = archive.provenance.clone();
        let sha256 = source.sha256.to_string();
        let find = || -> Result<Option<(i32, i16)>, Failure> {
            let mut q = tables
                .prepare("select file, revision from model_trade_file where sha256 = ? and year = ?")
                .map_err(say)?;
            let mut rows = q.query(duckdb::params![sha256, year]).map_err(say)?;
            let row = rows.next().map_err(say)?;
            row.map(|r| Ok((r.get(0)?, r.get(1)?))).transpose().map_err(say)
        };
        if find()?.is_none() {
            // All of it or nothing: a year that is half read would look like a year with less trade.
            tables.execute_batch("begin transaction").map_err(say)?;
            let done = load(tables, archive, year);
            tables.execute_batch(if done.is_ok() { "commit" } else { "rollback" }).map_err(say)?;
            done?;
        }
        let (file, revision) = find()?.ok_or("the trade data were not kept in the store")?;
        let revision = HsRevision::ALL.into_iter().find(|r| r.year() == revision);
        Ok(Trade { tables, file, year, revision: revision.ok_or("the trade data have no edition of the HS")?, source })
    }

    /// What some countries sold to some others, by code, in US dollars. The countries have the numbers of UN Comtrade.
    pub fn between(&self, from: &[u16], to: &[u16]) -> Result<BTreeMap<Hs6, u64>, Failure> {
        if from.is_empty() || to.is_empty() {
            return Ok(BTreeMap::new());
        }
        let list = |numbers: &[u16]| numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
        let sql = format!(
            "select hs6, cast(sum(usd) as ubigint) from model_trade
             where file = {} and exporter in ({}) and importer in ({}) and exporter <> importer group by hs6",
            self.file,
            list(from),
            list(to)
        );
        let mut q = self.tables.prepare(&sql).map_err(say)?;
        let rows = q.query_map([], |r| Ok((r.get::<_, u32>(0)?, r.get::<_, u64>(1)?))).map_err(say)?;
        rows.map(|r| r.map_err(say).and_then(|(code, usd)| Ok((six(code)?, usd)))).collect()
    }

    /// Everybody who sold these goods to anybody: seller, buyer, US dollars.
    pub fn of(&self, code: Hs6) -> Result<Vec<(u16, u16, u64)>, Failure> {
        let sql =
            "select exporter, importer, usd from model_trade where file = ? and hs6 = ? order by exporter, importer";
        let mut q = self.tables.prepare_cached(sql).map_err(say)?;
        let code: u32 = code.as_str().parse().expect("six digits");
        let rows = q.query_map(duckdb::params![self.file, code], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)));
        rows.map_err(say)?.map(|r| r.map_err(say)).collect()
    }

    /// The countries that occur in it, with their numbers. What is no country of today, such as `Europe EFTA, nes`, has
    /// none.
    pub fn areas(&self) -> Result<Vec<(u16, Option<Country>)>, Failure> {
        let sql = "select distinct unnest([exporter, importer]) as n from model_trade where file = ? order by n";
        let mut q = self.tables.prepare(sql).map_err(say)?;
        let rows = q.query_map([self.file], |r| r.get::<_, u16>(0)).map_err(say)?;
        rows.map(|r| r.map_err(say).map(|n| (n, Country::from_comtrade(n)))).collect()
    }
}

fn six(code: u32) -> Result<Hs6, Failure> {
    format!("{code:06}").parse()
}

fn load(tables: &duckdb::Connection, archive: &Document, year: i16) -> Result<(), Failure> {
    archive.check()?;
    let fail = |what: String| Failure(format!("{}: {what}", archive.provenance.url));
    let mut zip = open(archive)?;
    let name = zip.file_names().flatten().find(|n| about(n).is_some_and(|a| a.1 == year)).map(|n| n.into_owned());
    let name = name.ok_or_else(|| fail(format!("the archive has no year {year}")))?;
    let (revision, _) = about(&name).expect("it was found by it");
    let file = zip.by_name(&name).map_err(|e| fail(e.to_string()))?;
    // The largest year has 400 MB.
    let text = BufReader::with_capacity(1 << 18, crate::lines::AtMost::new(file, 2 << 30));
    let mut lines = Lines::new(text, 200);
    let wrong = |e: std::io::Error| fail(format!("{name}: {e}"));
    if lines.next().map_err(wrong)? != Some(b"t,i,j,k,v,q") {
        return Err(fail(format!("{name} does not begin with t,i,j,k,v,q")));
    }
    let id: i32 = tables
        .query_row("select cast(coalesce(max(file), 0) + 1 as integer) from model_trade_file", [], |r| r.get(0))
        .map_err(say)?;
    let mut to = tables.appender("model_trade").map_err(say)?;
    let mut rows: i64 = 0;
    while let Some(line) = lines.next().map_err(wrong)? {
        let (exporter, importer, code, usd) =
            row(line, year).ok_or_else(|| fail(format!("{name}: line {} is not about trade in {year}", rows + 2)))?;
        to.append_row(duckdb::params![id, exporter, importer, code, usd]).map_err(say)?;
        rows += 1;
    }
    to.flush().map_err(say)?;
    drop(to);
    if rows == 0 {
        return Err(fail(format!("{name} is empty")));
    }
    let of = duckdb::params![id, archive.provenance.sha256.to_string(), year, revision.year(), rows];
    tables.execute("insert into model_trade_file values (?, ?, ?, ?, ?)", of).map_err(say)?;
    // The archive says nothing about its length, but no pair of countries can have a code twice.
    let twice: i64 = tables
        .query_row(
            "select count(*) from (select 1 from model_trade where file = ? group by exporter, importer, hs6
             having count(*) > 1)",
            [id],
            |r| r.get(0),
        )
        .map_err(say)?;
    if twice > 0 { Err(fail(format!("{name} has the same trade twice"))) } else { Ok(()) }
}

/// `2024,156,842,854231,12.345,0.1`: exporter, importer, code and whole dollars.
fn row(line: &[u8], year: i16) -> Option<(u16, u16, u32, u64)> {
    let mut fields = line.split(|b| *b == b',');
    let mut field = || std::str::from_utf8(fields.next()?.trim_ascii()).ok();
    let (t, i, j, k, v, _) = (field()?, field()?, field()?, field()?, field()?, field()?);
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if fields.next().is_some() || t.parse() != Ok(year) || !digits(i) || !digits(j) || !digits(k) || k.len() != 6 {
        return None;
    }
    let (whole, part) = v.split_once('.').unwrap_or((v, "0"));
    if !digits(whole) || !digits(part) {
        return None;
    }
    // Thousands with their decimals: the first three are whole dollars. Some numbers have a tail from the computer that
    // wrote them, such as 16331.692000000001.
    let part = &part[..part.len().min(9)];
    let part = (format!("{part:0<9}").parse::<u64>().ok()? + 500_000) / 1_000_000;
    let usd = whole.parse::<u64>().ok()?.checked_mul(1000)?.checked_add(part)?;
    Some((i.parse().ok()?, j.parse().ok()?, k.parse().ok()?, usd))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::document;
    use dragonfly_core::world;
    use std::io::Write;

    fn number(iso3: &str) -> u16 {
        iso3.parse::<Country>().unwrap().comtrade().unwrap()
    }

    fn archive(files: &[(&str, &str)]) -> Document {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, content) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        document(&zip.finish().unwrap().into_inner())
    }

    #[test]
    fn the_made_up_world() {
        let db = duckdb::Connection::open_in_memory().unwrap();
        let zip = document(world::BACI);
        assert_eq!(years(&zip).unwrap(), [2024]);
        let t = Trade::open(&db, &zip, 2024).unwrap();
        assert_eq!((t.year, t.revision), (2024, HsRevision::Hs2022));
        let (tkl, usa, niu) = (number("TKL"), number("USA"), number("NIU"));
        let direct = t.between(&[tkl], &[usa]).unwrap();
        let direct: Vec<(String, u64)> = direct.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        let right = [("851713", 50_000_000), ("854231", 300_000_000), ("854232", 150_000_000)];
        assert_eq!(direct, right.map(|(k, v)| (k.to_string(), v)));
        let both = t.between(&[tkl, niu], &[usa, niu]).unwrap();
        let (a, b) = (t.between(&[tkl], &[niu]).unwrap(), t.between(&[niu], &[usa]).unwrap());
        let chips = "854231".parse().unwrap();
        assert_eq!(both[&chips], 300_000_000 + a[&chips] + b[&chips]);
        assert!(t.of(chips).unwrap().contains(&(tkl, usa, 300_000_000)));
        assert!(t.between(&[], &[usa]).unwrap().is_empty());
        assert!(t.areas().unwrap().contains(&(niu, Some("NIU".parse().unwrap()))));
        // The second time it is not read again.
        std::fs::metadata(&zip.path).unwrap();
        let before: i64 = db.query_row("select count(*) from model_trade", [], |r| r.get(0)).unwrap();
        Trade::open(&db, &zip, 2024).unwrap();
        let after: i64 = db.query_row("select count(*) from model_trade", [], |r| r.get(0)).unwrap();
        assert_eq!(before, after);
        assert!(Trade::open(&db, &zip, 2023).err().unwrap().0.contains("no year 2023"));
    }

    #[test]
    fn a_file_that_is_wrong_leaves_nothing_behind() {
        let db = duckdb::Connection::open_in_memory().unwrap();
        let name = "BACI_HS22_Y2024_V202601.csv";
        let good = "t,i,j,k,v,q\n2024,4,8,010121,1.500,0.1\n";
        for (bad, why) in [
            ("2023,4,8,010121,1.0,0.1", "line 3 is not about trade in 2024"),
            ("2024,4,8,10121,1.0,0.1", "line 3"),
            ("2024,4,8,010121,-1.0,0.1", "line 3"),
            ("2024,4,8,010121,NA,0.1", "line 3"),
            ("2024,4,99999,010121,1.0,0.1", "line 3"),
            ("2024,4,8,010121,1.0", "line 3"),
            ("2024,4,8,010121,1.0,0.1,7", "line 3"),
            ("2024,4,8,010121,2.0,0.1", "the same trade twice"),
        ] {
            let zip = archive(&[(name, &format!("{good}{bad}\n"))]);
            let e = Trade::open(&db, &zip, 2024).err().expect(bad).0;
            assert!(e.contains(why), "{bad}: {e}");
            let left: i64 = db.query_row("select count(*) from model_trade", [], |r| r.get(0)).unwrap();
            assert_eq!(left, 0, "{bad}");
        }
        assert!(Trade::open(&db, &archive(&[(name, "t,i,j,k,v,q\n")]), 2024).is_err());
        assert!(Trade::open(&db, &archive(&[(name, "t;i;j;k;v;q\n")]), 2024).is_err());
        assert!(Trade::open(&db, &document(b"no archive"), 2024).is_err());
        let ok = Trade::open(&db, &archive(&[(name, good)]), 2024).unwrap();
        assert_eq!(ok.between(&[4], &[8]).unwrap().into_values().collect::<Vec<_>>(), [1500]);
    }

    #[test]
    fn dollars_and_names() {
        let usd = |v: &str| row(format!("2024,4,8,010121,{v},0").as_bytes(), 2024).map(|r| r.3);
        assert_eq!(usd("0.412"), Some(412));
        assert_eq!(usd("70"), Some(70_000));
        assert_eq!(usd("1.5"), Some(1500));
        assert_eq!(usd("0.0004"), Some(0));
        assert_eq!(usd("0.0005"), Some(1));
        assert_eq!(usd("33.1234999"), Some(33_123));
        assert_eq!(usd("16331.692000000001"), Some(16_331_692));
        assert_eq!(usd("0.99999999999999999"), Some(1000));
        assert_eq!(usd("1e3"), None);
        assert_eq!(usd("99999999999999999999"), None);
        assert_eq!(about("BACI_HS22_Y2024_V202601.csv"), Some((HsRevision::Hs2022, 2024)));
        assert_eq!(about("BACI_HS92_Y1996_V202601.csv"), Some((HsRevision::Hs1992, 1996)));
        for other in ["Readme.txt", "country_codes_V202601.csv", "BACI_HS22.csv", "BACI_HS2_Y2024_V1.csv"] {
            assert_eq!(about(other), None, "{other}");
        }
    }
}
