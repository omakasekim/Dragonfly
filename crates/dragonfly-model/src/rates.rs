//! The euro reference rates of the European Central Bank: what one euro was worth in some 30 currencies on every working
//! day since 1999. Without a key.

use std::io::BufReader;

use dragonfly_core::{Date, Document, Failure, Maybe, Provenance, Request};

use crate::lines::{AtMost, Lines, number};

pub const SOURCE: &str = "ecb";
pub const LICENCE: &str = "Free to use if the source is named and changes are stated. Source: European Central Bank, euro \
     foreign exchange reference rates. They can be had free of charge at https://www.ecb.europa.eu";

/// All days, 650 kB. It grows by a line on every working day.
pub fn request() -> Request {
    let url = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-hist.zip";
    Request::new(SOURCE, url, LICENCE).max_bytes(16 << 20)
}

/// What one euro cost.
#[derive(Clone, Debug)]
pub struct Rates {
    /// By their three letters.
    pub currencies: Vec<String>,
    /// The first day first. A currency that was not quoted on a day has no value there.
    pub days: Vec<(Date, Vec<Option<f64>>)>,
    pub source: Provenance,
}

/// From 1999 to 2026 there are 7,200 days, and 41 currencies.
const MOST_DAYS: usize = 40_000;
const MOST_CURRENCIES: usize = 200;

impl Rates {
    pub fn read(file: &Document) -> Result<Rates, Failure> {
        file.check()?;
        let fail = |what: String| Failure(format!("{}: {what}", file.provenance.url));
        let zip = BufReader::new(file.open()?);
        let mut zip = zip::ZipArchive::new(zip).map_err(|e| fail(e.to_string()))?;
        let name = zip.file_names().flatten().find(|n| n.ends_with(".csv")).map(|n| n.into_owned());
        let name = name.ok_or_else(|| fail("the archive has no CSV file".into()))?;
        let text = zip.by_name(&name).map_err(|e| fail(e.to_string()))?;
        let mut lines = Lines::new(BufReader::new(AtMost::new(text, 64 << 20)), 4096);
        let head = lines.next().map_err(|e| fail(e.to_string()))?.unwrap_or_default();
        let head = String::from_utf8_lossy(head).into_owned();
        let mut heads: Vec<&str> = head.split(',').map(str::trim).collect();
        // Every line ends with a comma.
        if heads.last() == Some(&"") {
            heads.pop();
        }
        let code = |c: &&str| c.len() == 3 && c.bytes().all(|b| b.is_ascii_uppercase());
        if heads.first() != Some(&"Date") || heads.len() < 2 || !heads[1..].iter().all(code) {
            return Err(fail("the file does not begin with Date and currencies".into()));
        }
        let currencies: Vec<String> = heads[1..].iter().map(|c| c.to_string()).collect();
        if currencies.len() > MOST_CURRENCIES {
            return Err(fail("there are more currencies than the ECB can have".into()));
        }
        if let Some((_, c)) = currencies.iter().enumerate().find(|(i, c)| currencies[..*i].contains(c)) {
            return Err(fail(format!("the file has {c} twice")));
        }
        let mut days: Vec<(Date, Vec<Option<f64>>)> = Vec::new();
        loop {
            let at = lines.number + 1;
            let bad = |what: &str| fail(format!("line {at}: {what}"));
            let Some(line) = lines.next().map_err(|e| fail(e.to_string()))? else { break };
            if line.is_empty() {
                continue;
            }
            let mut fields = line.split(|b| *b == b',').map(|f| f.trim_ascii());
            let day = fields.next().and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| d.parse().ok());
            let day: Date = day.ok_or_else(|| bad("it does not begin with a day"))?;
            let value = |f: &[u8]| match f {
                b"N/A" | b"" => Ok(None),
                _ => number(f).filter(|v| *v > 0.0).map(Some).ok_or_else(|| bad("a rate is no number above 0")),
            };
            let values: Vec<Option<f64>> =
                fields.by_ref().take(currencies.len()).map(value).collect::<Result<_, _>>()?;
            if values.len() != currencies.len() {
                return Err(bad("there are fewer rates than currencies"));
            }
            days.push((day, values));
            if days.len() > MOST_DAYS {
                return Err(fail("there are more days than the ECB can have".into()));
            }
        }
        days.sort_by_key(|d| d.0);
        if days.windows(2).any(|w| w[0].0 == w[1].0) {
            return Err(fail("a day is there twice".into()));
        }
        if days.is_empty() {
            return Err(fail("there is no day in it".into()));
        }
        Ok(Rates { currencies, days, source: file.provenance.clone() })
    }

    /// Every day on which a currency was quoted, the first one first.
    pub fn of(&self, currency: &str) -> Vec<(Date, f64)> {
        let Some(at) = self.currencies.iter().position(|c| c == currency) else { return vec![] };
        self.days.iter().filter_map(|(day, values)| Some((*day, values[at]?))).collect()
    }

    /// The mean of a year. Unknown if a month of it is missing: the mean of half a year is another number.
    pub fn average(&self, currency: &str, year: i16) -> Maybe<f64> {
        let all: Vec<(Date, f64)> = self.of(currency).into_iter().filter(|(d, _)| d.year() == year).collect();
        if (1..=12).any(|m| all.iter().all(|(d, _)| d.month() != m)) {
            return Maybe::unknown(format!("the ECB's file does not have {currency} for all of {year}"));
        }
        Maybe::Known(all.iter().map(|(_, v)| v).sum::<f64>() / all.len() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::document;
    use dragonfly_core::world;
    use std::io::Write;

    fn zipped(text: &str) -> Document {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file("eurofxref-hist.csv", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(text.as_bytes()).unwrap();
        document(&zip.finish().unwrap().into_inner())
    }

    #[test]
    fn the_made_up_world() {
        let r = Rates::read(&document(world::RATES)).unwrap();
        assert_eq!(r.average("USD", 2024), Maybe::Known(1.25));
        assert!(r.average("USD", 1998).known().is_none());
        assert!(r.average("USD", 2026).known().is_none(), "the year is not over");
        assert!(r.average("CNY", 2024).known().is_none());
        assert!(r.days.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn a_currency_that_was_not_quoted_has_no_rate() {
        let r = Rates::read(&zipped("Date,USD,RUB,\n2022-03-02,1.1106,N/A,\n2022-03-01,1.1162,117.201,\n")).unwrap();
        assert_eq!(r.of("RUB"), [("2022-03-01".parse().unwrap(), 117.201)]);
        assert_eq!(r.of("USD").len(), 2);
    }

    #[test]
    fn files_that_are_something_else() {
        let why = |t: &str| Rates::read(&zipped(t)).unwrap_err().0;
        assert!(why("<html>").contains("does not begin with Date"));
        assert!(why("Date,USD,\n").contains("no day"));
        assert!(why("Date,USD,JPY,\n2024-01-02,1.1\n").contains("fewer rates"));
        assert!(why("Date,USD,\n2024-01-02,0,\n").contains("above 0"));
        assert!(why("Date,USD,\n2024-01-02,NaN,\n").contains("above 0"));
        assert!(why("Date,USD,\n2024-02-30,1,\n").contains("begin with a day"));
        assert!(why("Date,USD,\n2024-01-02,1,\n2024-01-02,2,\n").contains("twice"));
        let many: String = (0..300).map(|_| ",USD").collect();
        assert!(why(&format!("Date{many}\n2024-01-02{}\n", ",1".repeat(300))).contains("more currencies"));
        assert!(why("Date,USD,JPY,USD,\n2024-01-02,1,2,3,\n").contains("USD twice"));
        assert!(Rates::read(&document(b"no archive")).is_err());
    }
}
