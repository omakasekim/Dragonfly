//! CEPII's BACI: who sold which goods to whom, once a year for all countries. Where buyer and seller report differently, its
//! authors have made one number of both, free on board. Without a key.
//!
//! Stage 2 takes from it what part of an industry's trade a measure touches. It is no source for gaps between the reports of
//! two countries: it has closed them.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::io::BufReader;

use dragonfly_core::{Country, Document, Failure, Goods, Hs6, HsRevision, Provenance, Request, Uses, duckdb};

use crate::lines::Lines;
use crate::measure::Cases;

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

/// The number under which BACI has all oil products of heading 2710 together. The HS has no such code.
const OIL: &str = "271000";

/// What each of them had of the world's exports in 2023, by the countries that reported to UN Comtrade. The first two have
/// had other numbers in older editions. Of exporters where these two together had less than 90 %, there was 3 % of the trade.
const OILS: [(&str, f64); 6] =
    [("271011", 0.456), ("271012", 0.456), ("271019", 0.531), ("271020", 0.0125), ("271091", 0.0), ("271099", 0.0005)];

fn oil(code: Hs6) -> Option<f64> {
    OILS.iter().find(|(c, _)| *c == code.as_str()).map(|(_, part)| *part)
}

/// Which part of the trade under one code of BACI some of the codes behind it have: at least, most likely, at most. How much
/// one of several codes has is not known, so each counts as much as the others there. Of the oil products it is known for
/// the world as a whole.
pub fn part_of(some: &BTreeSet<Hs6>, all: &BTreeSet<Hs6>) -> Cases {
    if all.is_subset(some) {
        return [1.0; 3];
    }
    let weight = |codes: &mut dyn Iterator<Item = &Hs6>| codes.map(|c| oil(*c).unwrap_or(1.0)).sum::<f64>();
    let likely = weight(&mut all.intersection(some)) / weight(&mut all.iter());
    // Light and other oils are named, and what is missing is waste and what has biodiesel in it.
    let least = if all.iter().all(|c| oil(*c).is_some()) && likely > 0.95 { 0.9 } else { 0.0 };
    [least, likely, 1.0]
}

/// The codes of the HS that stand behind a code of BACI.
pub fn behind(code: Hs6, revision: HsRevision) -> Vec<Hs6> {
    if code.as_str() != OIL {
        return vec![code];
    }
    Hs6::all(revision).into_iter().flatten().filter(|c| c.heading() == code.heading()).collect()
}

/// The code under which BACI has the goods of a code of the HS.
pub fn filed_under(code: Hs6) -> Hs6 {
    if code.heading() == &OIL[..4] { OIL.parse().expect("six digits") } else { code }
}

/// What the goods under a code of BACI are. `None` if its edition of the HS has no such code.
pub fn goods(code: Hs6, revision: HsRevision) -> Option<Cow<'static, Goods>> {
    if code.as_str() != OIL {
        return code.goods(revision).map(Cow::Borrowed);
    }
    // Waste oil, which another industry makes, is next to nothing beside fuel.
    let fuels: Vec<(f64, &Goods)> = behind(code, revision)
        .into_iter()
        .filter_map(|c| Some((oil(c)?, c.goods(revision)?)))
        .filter(|(_, g)| g.industries.iter().any(|(division, _)| *division == 19))
        .collect();
    let mean = |f: &dyn Fn(Uses) -> f64| {
        let known = || fuels.iter().filter_map(|(part, g)| Some((*part, f(g.uses?))));
        known().map(|(part, u)| part * u).sum::<f64>() / known().map(|(part, _)| part).sum::<f64>()
    };
    let uses = fuels.iter().any(|(_, g)| g.uses.is_some()).then(|| Uses {
        intermediate: mean(&|u| u.intermediate),
        investment: mean(&|u| u.investment),
        consumption: mean(&|u| u.consumption),
    });
    (!fuels.is_empty()).then(|| Cow::Owned(Goods { industries: vec![(19, 1.0)], uses }))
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
    Some((revision, crate::lines::year(year)?))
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

    /// Everybody who bought some of these goods from the countries `from` or sold some to the countries `to`, without those
    /// themselves: the country, what it bought and what it sold, in US dollars.
    pub fn partners(&self, codes: &[Hs6], from: &[u16], to: &[u16]) -> Result<Vec<(u16, u64, u64)>, Failure> {
        if codes.is_empty() || from.is_empty() || to.is_empty() {
            return Ok(vec![]);
        }
        let list = |numbers: &[u16]| numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
        let codes: Vec<&str> = codes.iter().map(|c| c.as_str().trim_start_matches('0')).collect();
        let (from, to, codes) = (list(from), list(to), codes.join(", "));
        let sql = format!(
            "select who, cast(sum(bought) as ubigint), cast(sum(sold) as ubigint) from (
                 select importer as who, usd as bought, 0 as sold from model_trade
                 where file = {file} and exporter in ({from}) and hs6 in ({codes})
                 union all
                 select exporter as who, 0 as bought, usd as sold from model_trade
                 where file = {file} and importer in ({to}) and hs6 in ({codes})
             ) where who not in ({from}) and who not in ({to}) group by who order by who",
            file = self.file
        );
        let mut q = self.tables.prepare(&sql).map_err(say)?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(say)?;
        rows.map(|r| r.map_err(say)).collect()
    }

    /// What everybody could do for the trade from some countries to some others: what it bought from the first ones and what it
    /// sold to the others of the goods in a chapter, what it sold to the others of all goods, and all its exports. In US
    /// dollars.
    pub fn middlemen(&self, from: &[u16], to: &[u16], chapter: u8) -> Result<Vec<(u16, [u64; 4])>, Failure> {
        if from.is_empty() || to.is_empty() {
            return Ok(vec![]);
        }
        let list = |numbers: &[u16]| numbers.iter().map(u16::to_string).collect::<Vec<_>>().join(", ");
        let sql = format!(
            "with sold as (
                 select exporter as who, coalesce(sum(usd) filter (importer in ({to}) and hs6 // 10000 = {chapter}), 0) as such,
                     coalesce(sum(usd) filter (importer in ({to})), 0) as there, sum(usd) as exports
                 from model_trade where file = {file} group by exporter
             ), bought as (
                 select importer as who, sum(usd) as such from model_trade
                 where file = {file} and exporter in ({from}) and hs6 // 10000 = {chapter} group by importer
             )
             select who, cast(bought.such as ubigint), cast(sold.such as ubigint), cast(there as ubigint),
                 cast(exports as ubigint)
             from bought join sold using (who) order by who",
            file = self.file,
            from = list(from),
            to = list(to)
        );
        let mut q = self.tables.prepare(&sql).map_err(say)?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]))).map_err(say)?;
        rows.map(|r| r.map_err(say)).collect()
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
        let (exporter, importer, code, usd) = row(line, year)
            .ok_or_else(|| fail(format!("{name}: line {} is not about trade in {year}", lines.number)))?;
        // Goods that nobody has specified belong to no industry. The release of 2026 has none of them.
        if code == 999_999 {
            continue;
        }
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
    use crate::testing::{archive, document};
    use dragonfly_core::world;

    fn number(iso3: &str) -> u16 {
        iso3.parse::<Country>().unwrap().comtrade().unwrap()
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
        // Niue buys 24 + 18 million of chips from Tokelau and sells 12 + 4.8 to the United States, and nothing else.
        let middle = t.middlemen(&[tkl], &[usa], 85).unwrap();
        let (_, [bought, sold, there, exports]) = middle.iter().find(|m| m.0 == niu).unwrap();
        assert!((*bought, *sold) == (a.values().sum(), b.values().sum()) && sold == there && there == exports);
        assert!(t.middlemen(&[tkl], &[usa], 84).unwrap().is_empty());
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
    fn oil_products_come_together() {
        let (of, c) = (HsRevision::Hs2022, |s: &str| s.parse::<Hs6>().unwrap());
        assert_eq!(behind(c("271000"), of).len(), 5);
        assert_eq!((filed_under(c("271019")), filed_under(c("270900"))), (c("271000"), c("270900")));
        assert_eq!(goods(c("271000"), of).unwrap().industries, [(19, 1.0)]);
        let uses = goods(c("271000"), of).unwrap().uses.unwrap();
        assert!(
            (uses.intermediate + uses.investment + uses.consumption - 1.0).abs() < 1e-12 && uses.intermediate > 0.2
        );
        assert_eq!(behind(c("854231"), of), [c("854231")]);
        let set = |codes: &[&str]| codes.iter().map(|s| c(s)).collect::<BTreeSet<Hs6>>();
        let all: BTreeSet<Hs6> = behind(c("271000"), of).into_iter().collect();
        assert_eq!(part_of(&all, &all), [1.0; 3]);
        let [least, likely, most] = part_of(&set(&["271012", "271019"]), &all);
        assert!(least == 0.9 && (0.98..0.99).contains(&likely) && most == 1.0, "fuel is nearly all of it: {likely}");
        let [least, likely, most] = part_of(&set(&["271012", "870323"]), &all);
        assert!(least == 0.0 && (0.45..0.46).contains(&likely) && most == 1.0, "{likely}");
        assert_eq!(part_of(&set(&["271091"]), &all)[1], 0.0);
        // Of other goods nobody knows the parts.
        assert_eq!(part_of(&set(&["010121"]), &set(&["010121", "010129", "010130"])), [0.0, 1.0 / 3.0, 1.0]);
        assert_eq!(goods(c("854231"), of).as_deref(), c("854231").goods(of));
        assert!(goods(c("854200"), of).is_none());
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
        for other in [
            "Readme.txt",
            "country_codes_V202601.csv",
            "BACI_HS22.csv",
            "BACI_HS2_Y2024_V1.csv",
            "BACI_HS22_Y-32768_V1.csv",
            "BACI_HS22_Y32767_V1.csv",
        ] {
            assert_eq!(about(other), None, "{other}");
        }
    }
}
