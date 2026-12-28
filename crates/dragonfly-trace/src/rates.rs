//! Euros in dollars: the monthly averages of the reference rates of the European Central Bank.
//!
//! UN Comtrade converts what the euro countries report with the same averages, so a value that is converted here can be
//! compared with one from there.

use std::collections::BTreeMap;
use std::time::Duration;

use dragonfly_core::{Failure, Fetch, Month, Provenance, Request};

use crate::Stop;

pub const SOURCE: &str = "ecb_rates";
pub const LICENCE: &str = "Source: ECB statistics. Free to reuse if the source is named and the numbers are not changed: \
     https://www.ecb.europa.eu/stats/ecb_statistics/governance_and_quality_framework/html/usage_policy.en.html";
/// The average of each month since 1999.
pub const URL: &str = "https://data-api.ecb.europa.eu/service/data/EXR/M.USD.EUR.SP00.A?format=csvdata";
const SERIES: &str = "EXR.M.USD.EUR.SP00.A";

/// How many dollars a euro was worth, month by month.
#[derive(Clone, Debug, PartialEq)]
pub struct Rates {
    months: BTreeMap<Month, f64>,
    pub provenance: Provenance,
}

impl Rates {
    pub fn request() -> Request {
        Request::new(SOURCE, URL, LICENCE).max_bytes(4 << 20).fresh_for(Duration::from_secs(24 * 3600))
    }

    pub fn fetch(fetch: &dyn Fetch) -> Result<Rates, Stop> {
        let r = Rates::request();
        let d = fetch.fetch(&r)?;
        Ok(Rates::read(&d.bytes(r.max_bytes)?, d.provenance)?)
    }

    pub fn read(bytes: &[u8], provenance: Provenance) -> Result<Rates, Failure> {
        let text = std::str::from_utf8(bytes).map_err(|_| "the rates of the ECB are no text")?;
        let mut lines = text.lines();
        // The columns that count stand before the first one with quoted text, so a comma divides them.
        let head: Vec<&str> = lines.next().unwrap_or("").split(',').collect();
        let column = |name: &str| {
            head.iter()
                .position(|h| *h == name)
                .ok_or_else(|| Failure(format!("the rates of the ECB have no column {name}")))
        };
        let (key, month, value) = (column("KEY")?, column("TIME_PERIOD")?, column("OBS_VALUE")?);
        let mut months = BTreeMap::new();
        for line in lines.filter(|l| !l.is_empty()) {
            let fields: Vec<&str> = line.split(',').take(key.max(month).max(value) + 1).collect();
            let field = |i: usize| fields.get(i).copied().unwrap_or("");
            let bad = || Failure(format!("the rates of the ECB for {:?} cannot be read", field(month)));
            if field(key) != SERIES {
                return Err("the ECB answers with another series than the monthly dollar rate".into());
            }
            let rate: f64 = field(value).parse().map_err(|_| bad())?;
            // Between the lowest and the highest there ever was, with room on both sides.
            if !(0.4..=4.0).contains(&rate) || months.insert(field(month).parse()?, rate).is_some() {
                return Err(bad());
            }
        }
        if months.is_empty() {
            return Err("the ECB answers without rates".into());
        }
        Ok(Rates { months, provenance })
    }

    /// `None` for a month that has not ended.
    pub fn dollars(&self, month: Month) -> Option<f64> {
        self.months.get(&month).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::provenance;

    const HEAD: &str =
        "KEY,FREQ,CURRENCY,CURRENCY_DENOM,EXR_TYPE,EXR_SUFFIX,TIME_PERIOD,OBS_VALUE,OBS_STATUS,TITLE_COMPL";

    fn read(rows: &str) -> Result<Rates, Failure> {
        Rates::read(format!("{HEAD}\n{rows}").as_bytes(), provenance(URL, b""))
    }

    #[test]
    fn monthly_averages() {
        let r = read(
            "EXR.M.USD.EUR.SP00.A,M,USD,EUR,SP00,A,2001-01,0.93,A,\"US dollar/Euro, 2.15 pm (C.E.T.)\"\n\
             EXR.M.USD.EUR.SP00.A,M,USD,EUR,SP00,A,2001-02,0.92,A,\"US dollar/Euro, 2.15 pm (C.E.T.)\"\n",
        )
        .unwrap();
        assert_eq!(r.dollars("2001-02".parse().unwrap()), Some(0.92));
        assert_eq!(r.dollars("2001-03".parse().unwrap()), None);
    }

    #[test]
    fn what_is_no_rate_is_refused() {
        let row = |month: &str, rate: &str| format!("EXR.M.USD.EUR.SP00.A,M,USD,EUR,SP00,A,{month},{rate},A,x\n");
        assert!(read(&row("2001-01", "0.93")).is_ok());
        for (month, rate) in [("2001-01", ""), ("2001-01", "NaN"), ("2001-01", "93"), ("2001-13", "0.93"), ("", "1.0")]
        {
            assert!(read(&row(month, rate)).is_err(), "{month} {rate}");
        }
        assert!(read(&(row("2001-01", "0.93") + &row("2001-01", "0.94"))).is_err(), "a month twice");
        assert!(read(&row("2001-01", "0.93").replace("USD", "JPY")).is_err(), "another currency");
        assert!(read("").is_err());
        assert!(Rates::read(b"<html>", provenance(URL, b"")).is_err());
        assert!(Rates::read(&[0xff, 0xfe], provenance(URL, b"")).is_err());
    }
}
