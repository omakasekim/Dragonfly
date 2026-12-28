//! The made-up world of `data/fixtures/world`: the United States and four tiny islands with an invented industry. It answers
//! like the servers of the real one, so that everything can be tried without a network and without anybody's data.
//!
//! Tokelau makes chips, the United States puts a tariff on them, Niue is the way around, Norfolk Island digs and melts the
//! metal for all, and Saint Pierre and Miquelon looks on. None of it is true.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::sync::LazyLock;

use serde_json::{Value, json};

use crate::{
    ContentHash, Country, Document, Failure, Fetch, FetchError, Month, Period, Provenance, Request, Store, Timestamp,
};

/// The table in the form in which Eurostat gives out FIGARO, and the address at which it does.
pub const FIGARO: &str = include_str!("../../../data/fixtures/world/figaro.tsv");
pub const FIGARO_URL: &str = "https://ec.europa.eu/eurostat/api/dissemination/sdmx/2.1/data/NAIO_10_FCP_II4";
/// The same table in the form in which the OECD gives out its own.
pub const OECD: &str = include_str!("../../../data/fixtures/world/oecd.csv");
/// And with the two industries of each country added up: five rows and five columns.
pub const OECD_5X5: &str = include_str!("../../../data/fixtures/world/oecd-5x5.csv");
/// In the form in which CEPII gives out ProTEE.
pub const ELASTICITIES: &str = include_str!("../../../data/fixtures/world/elasticities.csv");
pub const ELASTICITIES_URL: &str = "https://www.cepii.fr/DATA_DOWNLOAD/ProTEE/ProTEE_0_1.csv";
/// What was traded in 2024, in the form in which CEPII gives out BACI.
pub const BACI: &[u8] = include_bytes!("../../../data/fixtures/world/baci.zip");
pub const BACI_URL: &str = "https://www.cepii.fr/DATA_DOWNLOAD/baci/data/BACI_HS22_V202601.zip";
/// A euro is 1.25 dollars on every day, in the form of the European Central Bank.
pub const RATES: &[u8] = include_bytes!("../../../data/fixtures/world/ecb.zip");
pub const RATES_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-hist.zip";
/// What has to come out, as fractions: worked out by `make.py`, which shares nothing with this program.
pub const EXPECTED: &str = include_str!("../../../data/fixtures/world/expected.json");

const TRADE: &str = include_str!("../../../data/fixtures/world/trade.csv");
const COMTRADE: &str = "https://comtradeapi.un.org/public/v1/";
const LICENCE: &str = "Made up for the tests of Dragonfly. Nothing in it describes the real world.";
/// The day on which everything of this world was fetched.
const DAY: &str = "2026-09-01T00:00:00Z";

/// A line of `trade.csv`.
struct Line {
    month: Month,
    good: &'static str,
    reporter: u16,
    /// `M` or `X`, as UN Comtrade writes it.
    flow: &'static str,
    partner: u16,
    usd: u64,
    kg: u64,
}

static LINES: LazyLock<Vec<Line>> = LazyLock::new(|| {
    let number = |iso3: &str| iso3.parse::<Country>().expect("a country").comtrade().expect("it reports");
    let read = |line: &'static str| {
        let [month, good, reporter, flow, partner, usd, kg] = line.split(',').collect::<Vec<_>>()[..] else {
            panic!("trade.csv: {line}")
        };
        Line {
            month: month.parse().expect("a month"),
            good,
            reporter: number(reporter),
            flow,
            partner: number(partner),
            usd: usd.parse().expect("dollars"),
            kg: kg.parse().expect("kilograms"),
        }
    };
    TRADE.lines().skip(1).map(read).collect()
});

/// Answers for the made-up world and keeps what it answers in the store, as [`crate::Web`] does.
pub struct World<'a> {
    store: &'a Store,
    others: Vec<Box<dyn Fetch + 'a>>,
}

impl<'a> World<'a> {
    pub fn new(store: &'a Store) -> World<'a> {
        World { store, others: vec![] }
    }

    /// Asks `other` for what it does not know itself.
    pub fn and(mut self, other: impl Fetch + 'a) -> World<'a> {
        self.others.push(Box::new(other));
        self
    }

    fn keep(
        &self,
        request: &Request,
        bytes: &[u8],
        at: Timestamp,
        licence: &str,
        total: Option<u64>,
    ) -> Result<Document, Failure> {
        let failed = |e: std::io::Error| Failure(e.to_string());
        let mut t = tempfile::NamedTempFile::new_in(self.store.partial()).map_err(failed)?;
        t.write_all(bytes).map_err(failed)?;
        let provenance = Provenance {
            source: request.source.clone(),
            url: request.name(),
            fetched_at: at,
            last_modified: None,
            sha256: ContentHash::of(bytes),
            bytes: bytes.len() as u64,
            licence: licence.into(),
        };
        let (_, path) = t.keep().map_err(|e| failed(e.error))?;
        self.store.keep(&path, &provenance, None, total)
    }
}

impl Fetch for World<'_> {
    fn fetch(&self, request: &Request) -> Result<Document, FetchError> {
        let url = || request.name();
        let broken = |e: Failure| FetchError::Broken { url: url(), why: e.0 };
        let own = if let Some(question) = request.url.strip_prefix(COMTRADE) {
            Some(
                comtrade(question)
                    .ok_or_else(|| FetchError::Status { url: url(), status: 400 })?
                    .to_string()
                    .into_bytes(),
            )
        } else {
            let files = [
                (FIGARO_URL, FIGARO.as_bytes()),
                (ELASTICITIES_URL, ELASTICITIES.as_bytes()),
                (BACI_URL, BACI),
                (RATES_URL, RATES),
            ];
            files.iter().find(|(address, _)| request.url.starts_with(address)).map(|(_, bytes)| bytes.to_vec())
        };
        let (bytes, at, licence, total) = match own {
            Some(bytes) if request.range.is_some() => {
                return Err(broken(format!("a part of {} bytes was asked for", bytes.len()).into()));
            }
            Some(bytes) => (bytes, DAY.parse().expect("a time"), LICENCE.to_string(), None),
            None => {
                let answer = self
                    .others
                    .iter()
                    .map(|o| o.fetch(request))
                    .find(|a| !matches!(a, Err(FetchError::Offline { .. })));
                let d = answer.unwrap_or_else(|| Err(FetchError::Offline { url: url() }))?;
                (d.bytes(request.max_bytes)?, d.provenance.fetched_at, d.provenance.licence, d.total)
            }
        };
        if bytes.len() as u64 > request.max_bytes {
            return Err(FetchError::TooLarge { url: url(), limit: request.max_bytes });
        }
        // The same question gets the same document, however often it is asked.
        if let Some(there) = self.store.latest(&url()).map_err(broken)?
            && there.document.provenance.sha256 == ContentHash::of(&bytes)
        {
            return Ok(there.document);
        }
        self.keep(request, &bytes, at, &licence, total).map_err(broken)
    }
}

/// Which months a country has reported at all. Where it has, and there is no line, there was no trade.
static PUBLISHED: LazyLock<BTreeSet<(u16, Month)>> =
    LazyLock::new(|| LINES.iter().map(|l| (l.reporter, l.month)).collect());

/// The part of an address after [`COMTRADE`], answered as the public preview does. `None`: the real one would refuse it.
fn comtrade(question: &str) -> Option<Value> {
    let (path, query) = question.split_once('?').unwrap_or((question, ""));
    let query: BTreeMap<&str, &str> = query.split('&').filter_map(|p| p.split_once('=')).collect();
    let codes = |name: &str| -> Option<Option<BTreeSet<u16>>> {
        let Some(list) = query.get(name) else { return Some(None) };
        list.replace("%2C", ",").split(',').map(|c| c.parse().ok()).collect::<Option<_>>().map(Some)
    };
    let reporters = codes("reporterCode")?;
    let of = |set: &Option<BTreeSet<u16>>, code: u16| set.as_ref().is_none_or(|s| s.contains(&code));
    if path == "getDA/C/M/HS" {
        return Some(envelope(PUBLISHED.iter().filter(|(r, _)| of(&reporters, *r)).map(released).collect()));
    }
    let monthly = match path {
        "preview/C/M/HS" => true,
        "preview/C/A/HS" => false,
        _ => return None,
    };
    let period = *query.get("period")?;
    let (first, last): (Month, Month) = if monthly {
        let month: Month = period.parse().ok()?;
        (month, month)
    } else {
        (format!("{period}-01").parse().ok()?, format!("{period}-12").parse().ok()?)
    };
    let good = *query.get("cmdCode")?;
    let flows: BTreeSet<String> = query.get("flowCode")?.replace("%2C", ",").split(',').map(str::to_string).collect();
    let partners = codes("partnerCode")?;
    // Dollars and kilograms by reporter, flow and partner. Partner 0 is the world.
    let mut sums: BTreeMap<(u16, &str, u16), (u64, u64)> = BTreeMap::new();
    for l in LINES.iter() {
        let wanted = (first..=last).contains(&l.month)
            && (good == "TOTAL" || l.good.starts_with(good))
            && flows.contains(l.flow)
            && of(&reporters, l.reporter);
        for partner in [l.partner, 0] {
            if wanted && of(&partners, partner) {
                let s = sums.entry((l.reporter, l.flow, partner)).or_default();
                *s = (s.0 + l.usd, s.1 + l.kg);
            }
        }
    }
    let mut records = Vec::new();
    for ((reporter, flow, partner), (usd, kg)) in sums {
        // A year is only given out when all of its months are there.
        if !Period::new(first, last)?.months().all(|m| PUBLISHED.contains(&(reporter, m))) {
            continue;
        }
        let record = |transport: u16, usd: u64, kg: u64| {
            let import = flow == "M";
            let mut r = json!({
                "typeCode": "C", "freqCode": if monthly { "M" } else { "A" }, "period": period,
                "refPeriodId": first.compact().parse::<u32>().unwrap_or(0) * 100 + 1,
                "refYear": first.year(), "refMonth": if monthly { first.month() } else { 52 },
                "reporterCode": reporter, "flowCode": flow, "partnerCode": partner, "partner2Code": 0,
                "classificationCode": "H6", "classificationSearchCode": "HS", "isOriginalClassification": true,
                "cmdCode": good, "customsCode": "C00", "mosCode": "0", "motCode": transport,
                "netWgt": kg as f64, "isNetWgtEstimated": false,
                "cifvalue": import.then_some(usd as f64), "fobvalue": (!import).then_some(usd as f64),
                "primaryValue": usd as f64,
            });
            // The preview gives out numbers without their names, and these goods have no other unit than their weight.
            for name in
                ["reporterISO", "reporterDesc", "flowDesc", "partnerISO", "partnerDesc", "partner2ISO", "partner2Desc"]
                    .into_iter()
                    .chain([
                        "cmdDesc",
                        "aggrLevel",
                        "isLeaf",
                        "customsDesc",
                        "motDesc",
                        "qtyUnitAbbr",
                        "altQtyUnitAbbr",
                    ])
            {
                r[name] = Value::Null;
            }
            for name in ["qtyUnitCode", "altQtyUnitCode"] {
                r[name] = json!(-1);
            }
            for name in ["qty", "altQty", "grossWgt"] {
                r[name] = json!(0.0);
            }
            for name in ["isQtyEstimated", "isAltQtyEstimated", "isGrossWgtEstimated"] {
                r[name] = json!(false);
            }
            r["legacyEstimationFlag"] = json!(0);
            r["isReported"] = json!(transport != 0);
            r["isAggregate"] = json!(transport == 0);
            r
        };
        // The total, and the same goods once more by air (1000) and by sea (2100): who adds up all of it counts them twice.
        let (air_usd, air_kg) = (usd / 4 * 3, kg / 4 * 3);
        records.extend([record(0, usd, kg), record(1000, air_usd, air_kg), record(2100, usd - air_usd, kg - air_kg)]);
    }
    records.truncate(500);
    Some(envelope(records))
}

fn released((reporter, month): &(u16, Month)) -> Value {
    // As fast as the fast ones are.
    let on = format!("{}T00:00:00", month.plus(3).unwrap_or(*month).first_day());
    json!({
        "datasetCode": 0, "typeCode": "C", "freqCode": "M", "period": month.compact().parse::<u32>().unwrap_or(0),
        "reporterCode": reporter, "reporterISO": null, "reporterDesc": null,
        "classificationCode": "H6", "classificationSearchCode": "HS", "isOriginalClassification": true,
        "totalRecords": 0, "datasetChecksum": 0, "firstReleased": on, "lastReleased": on,
    })
}

fn envelope(data: Vec<Value>) -> Value {
    json!({"elapsedTime": "0.00 secs", "count": data.len(), "data": data, "error": ""})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(world: &World, url: &str) -> Value {
        let d = world.fetch(&Request::new("un_comtrade", format!("{COMTRADE}{url}"), "none")).unwrap();
        let v: Value = serde_json::from_slice(&d.bytes(1 << 20).unwrap()).unwrap();
        assert_eq!(v["count"], v["data"].as_array().unwrap().len());
        v["data"].clone()
    }

    #[test]
    fn it_answers_like_the_real_servers() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let w = World::new(&store);
        let r = ask(&w, "preview/C/M/HS?period=202408&cmdCode=854231&flowCode=M&reporterCode=842&partnerCode=772");
        // 25,000,000 less 1,000,000 in this month, and 6 % on it for freight.
        assert_eq!(r[0]["primaryValue"], 25_440_000.0);
        assert_eq!(
            (&r[0]["period"], &r[0]["refYear"], &r[0]["freqCode"]),
            (&json!("202408"), &json!(2024), &json!("M"))
        );
        assert_eq!((&r[0]["cifvalue"], &r[0]["fobvalue"]), (&r[0]["primaryValue"], &Value::Null));
        let parts = r.as_array().unwrap()[1..].iter().map(|p| p["primaryValue"].as_f64().unwrap()).sum::<f64>();
        assert_eq!(parts, 25_440_000.0, "the ways of transport add up to the total");
        let year = ask(&w, "preview/C/A/HS?period=2024&cmdCode=8542&flowCode=X&reporterCode=772&partnerCode=842");
        assert_eq!(year[0]["primaryValue"], 450_000_000.0);
        assert_eq!((&year[0]["period"], &year[0]["freqCode"]), (&json!("2024"), &json!("A")));
        let all = ask(&w, "preview/C/M/HS?period=202408&cmdCode=854231&flowCode=M,X");
        let world_of = |code: u16| {
            let found = |r: &&Value| {
                r["reporterCode"] == code && r["partnerCode"] == 0 && r["motCode"] == 0 && r["flowCode"] == "X"
            };
            all.as_array().unwrap().iter().find(found).unwrap()["primaryValue"].clone()
        };
        assert_eq!(world_of(772), (24_000_000 + 2_150_000 + 3_750_000 + 900_000) as f64);
        // In some months Norfolk Island sells nothing, and has said so; the year is whole.
        let nothing =
            ask(&w, "preview/C/M/HS?period=202409&cmdCode=854231&flowCode=X&reporterCode=574&partnerCode=842");
        assert!(nothing.as_array().unwrap().is_empty());
        let year = ask(&w, "preview/C/A/HS?period=2024&cmdCode=854231&flowCode=X&reporterCode=574&partnerCode=842");
        assert_eq!(year[0]["primaryValue"], 3_600_000.0);
        // 2023 and 2026 are not whole.
        assert!(ask(&w, "preview/C/A/HS?period=2023&cmdCode=854231&flowCode=X").as_array().unwrap().is_empty());
        let late = ask(&w, "getDA/C/M/HS?reporterCode=574");
        let months: Vec<u64> = late.as_array().unwrap().iter().map(|r| r["period"].as_u64().unwrap()).collect();
        assert_eq!((months.len(), months.last()), (33, Some(&202603)));
        assert_eq!(late[32]["firstReleased"], "2026-06-01T00:00:00");
        assert_eq!(
            ask(&w, "getDA/C/M/HS").as_array().unwrap().len(),
            3 * 36 + 34 + 33,
            "all of them if nobody is named"
        );
        for wrong in ["preview/C/M/HS?period=202413&cmdCode=1&flowCode=M", "other?x=1", "preview/C/M/HS?period=202408"]
        {
            let e = w.fetch(&Request::new("t", format!("{COMTRADE}{wrong}"), "")).unwrap_err();
            assert!(matches!(e, FetchError::Status { status: 400, .. }), "{e}");
        }
    }

    #[test]
    fn what_it_answers_is_in_the_store() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let file = dir.path().join("a");
        std::fs::write(&file, "something else").unwrap();
        let folder = crate::Folder::new().with("https://example.org/a", &file, DAY.parse().unwrap());
        let w = World::new(&store).and(folder);
        let ask = |url: &str| w.fetch(&Request::new("t", url, "the licence of the request"));
        let table = ask(&format!("{FIGARO_URL}/?format=TSV&compressed=true")).unwrap();
        assert_eq!(table.text(1 << 20).unwrap(), FIGARO);
        assert!(table.provenance.licence.starts_with("Made up"), "nobody else's licence stands on it");
        assert_eq!(ask("https://example.org/a").unwrap().text(100).unwrap(), "something else");
        let part = w.fetch(&Request::new("part", "https://example.org/a", "").range(0, 3)).unwrap();
        assert_eq!(
            (part.text(100).unwrap().as_str(), part.total),
            ("some", Some(14)),
            "how long the whole is comes along"
        );
        assert_eq!(store.document(&table.provenance.sha256).unwrap(), Some(table.clone()));
        assert_eq!(ask(&table.provenance.url).unwrap(), table);
        assert_eq!(store.documents_of("t").unwrap().len(), 2, "asked twice, kept once");
        let unknown = ask("https://example.org/b");
        assert_eq!(unknown, Err(FetchError::Offline { url: "https://example.org/b".into() }));
        assert!(matches!(
            w.fetch(&Request::new("t", ELASTICITIES_URL, "").max_bytes(5)),
            Err(FetchError::TooLarge { .. })
        ));
    }
}
