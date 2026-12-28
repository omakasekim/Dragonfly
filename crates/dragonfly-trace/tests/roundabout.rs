//! The documented case on made-up trade, in which every number of the page can be worked out by hand.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::{Country, Document, Fetch, FetchError, Maybe, Month, Period, Request, Store, Strength};
use dragonfly_trace::comext::is_member;
use dragonfly_trace::comtrade::records;
use dragonfly_trace::roundabout::{Roundabout, roundabout};
use serde_json::{Value, json};

const CARS: &str = "870324";
const BRAKES: &str = "870830";
/// Dollars for a euro, in every month.
const RATE: f64 = 1.25;

fn c(iso3: &str) -> Country {
    iso3.parse().unwrap()
}

fn m(month: &str) -> Month {
    month.parse().unwrap()
}

fn number(iso3: &str) -> u16 {
    c(iso3).comtrade().unwrap()
}

/// Who sells what to whom: a month before the turn, and a month from then on.
const CAR_TRADE: [(&str, &str, f64, f64); 11] = [
    ("DEU", "RUS", 20e6, 0.0),
    ("FRA", "RUS", 2e6, 0.0),
    ("GBR", "RUS", 3e6, 0.0),
    ("DEU", "ARM", 1e5, 8e6),
    ("ARM", "RUS", 1e4, 7e6),
    ("FRA", "KAZ", 5e4, 1e6),
    ("GBR", "KGZ", 2e4, 2e6),
    ("DEU", "KGZ", 1e4, 3e6),
    ("DEU", "CHE", 3e7, 3e7),
    ("CHE", "RUS", 1e6, 1e6),
    // The Emirates publish no months.
    ("ARE", "RUS", 1e5, 2e7),
];
/// One of the further goods. Of the others nothing goes to Russia here.
const COMPUTERS: &str = "847130";
const COMPUTER_TRADE: [(&str, &str, f64, f64); 5] = [
    ("DEU", "RUS", 5e6, 0.0),
    ("FRA", "RUS", 1e6, 0.0),
    ("DEU", "KAZ", 1e5, 4e6),
    ("FRA", "KGZ", 1e5, 1e6),
    ("DEU", "CHE", 3e7, 3e7),
];
/// What leaves, and which part of it arrives before and after the turn.
const PARTS_TRADE: [(&str, &str, f64, f64); 3] =
    [("DEU", "ARM", 1e6, 0.3), ("FRA", "ARM", 2e5, 0.0), ("GBR", "KGZ", 5e5, 0.3)];
/// Everybody but these two has published all months.
const SILENT: [&str; 2] = ["RUS", "ARE"];

/// What the seller reports. Every month is a little above or below the one before, so that there is a usual deviation.
fn sent(good: &str, from: Country, to: Country, month: Month) -> f64 {
    let wave = if month.month() % 2 == 0 { 1.05 } else { 0.95 };
    let is = |a: &str, b: &str| (c(a), c(b)) == (from, to);
    match good {
        CARS | COMPUTERS => {
            let trade = if good == CARS { &CAR_TRADE[..] } else { &COMPUTER_TRADE[..] };
            let row = trade.iter().find(|(a, b, ..)| is(a, b));
            row.map_or(0.0, |(_, _, before, after)| wave * if month < m("2022-04") { *before } else { *after })
        }
        _ => PARTS_TRADE.iter().find(|(a, b, ..)| is(a, b)).map_or(0.0, |(_, _, usd, _)| wave * usd),
    }
}

/// What the buyer reports: with freight, and from the turn on only a part of the brakes.
fn arrived(good: &str, from: Country, to: Country, month: Month) -> f64 {
    let all = 1.06 * sent(good, from, to, month);
    let row = PARTS_TRADE.iter().find(|(a, b, ..)| (c(a), c(b)) == (from, to));
    match row {
        Some((_, _, _, part)) if good == BRAKES && month >= m("2022-03") => all * part,
        _ => all,
    }
}

/// Every country with any trade here.
fn all() -> BTreeSet<Country> {
    let pairs = CAR_TRADE.iter().chain(&PARTS_TRADE).flat_map(|(a, b, ..)| [*a, *b]);
    pairs.map(c).collect()
}

struct Made<'a> {
    store: &'a Store,
    asked: Cell<usize>,
    /// A month that somebody has not published.
    missing: Option<(&'a str, Month)>,
}

impl Made<'_> {
    fn publishes(&self, x: Country, month: Month) -> bool {
        !SILENT.contains(&x.iso3()) && self.missing.is_none_or(|(who, when)| (c(who), when) != (x, month))
    }

    fn releases(&self) -> Value {
        let mut list = Vec::new();
        for x in all() {
            for month in "2016-01..2022-12".parse::<Period>().unwrap().months().filter(|m| self.publishes(x, *m)) {
                list.push(json!({
                    "freqCode": "M", "period": month.compact().parse::<u32>().unwrap(), "reporterCode": number(x.iso3()),
                    "classificationCode": "H6", "firstReleased": "2023-04-01T00:00:00", "lastReleased": "2023-04-01T00:00:00"
                }));
            }
        }
        envelope(&list, 1)
    }

    fn comtrade(&self, letter: &str, query: &BTreeMap<&str, &str>) -> Value {
        let numbers = |name: &str| -> Option<BTreeSet<u16>> {
            query.get(name).map(|list| list.split(',').map(|n| n.parse().unwrap()).collect())
        };
        let (reporters, partners) = (numbers("reporterCode"), numbers("partnerCode"));
        let (good, period) = (query["cmdCode"], query["period"]);
        let months: Period = match letter {
            "M" => period.parse::<Month>().unwrap().into(),
            _ => format!("{period}-01..{period}-12").parse().unwrap(),
        };
        let mut list = Vec::new();
        let mut say = |reporter: Country, flow: &str, partner: u16, usd: f64| {
            let asked = |set: &Option<BTreeSet<u16>>, n: u16| set.as_ref().is_none_or(|s| s.contains(&n));
            // In the yearly data the Emirates speak, too.
            let speaks = if letter == "M" { self.publishes(reporter, months.first()) } else { reporter != c("RUS") };
            let asked = asked(&reporters, number(reporter.iso3())) && asked(&partners, partner);
            if usd > 0.0 && speaks && asked && query["flowCode"].split(',').any(|f| f == flow) {
                let import = flow == "M";
                list.push(json!({
                    "typeCode": "C", "freqCode": letter, "period": period, "reporterCode": number(reporter.iso3()),
                    "flowCode": flow, "partnerCode": partner, "partner2Code": 0, "classificationCode": "H6",
                    "cmdCode": good, "customsCode": "C00", "motCode": 0, "mosCode": "0", "netWgt": usd / 25.0,
                    "isNetWgtEstimated": false, "cifvalue": import.then_some(usd),
                    "fobvalue": if import { usd / 1.06 } else { usd }, "primaryValue": usd
                }));
            }
        };
        for a in all() {
            let mut world = (0.0, 0.0);
            for b in all().into_iter().filter(|b| *b != a) {
                let sold: f64 = months.months().map(|m| sent(good, a, b, m)).sum();
                let bought: f64 = months.months().map(|m| arrived(good, b, a, m)).sum();
                say(a, "X", number(b.iso3()), sold);
                say(a, "M", number(b.iso3()), bought);
                world = (world.0 + sold, world.1 + bought);
            }
            say(a, "X", 0, world.0);
            say(a, "M", 0, world.1);
        }
        self.asked.set(self.asked.get() + 1);
        envelope(&list, self.asked.get())
    }

    fn comext(&self, url: &str) -> Value {
        let all_of = |name: &str| -> Vec<&str> {
            url.split('&').filter_map(|p| p.strip_prefix(name)?.strip_prefix('=')).collect()
        };
        let (good, flow) = (all_of("product")[0], all_of("flow")[0]);
        // All of them deliver, although only two have such goods.
        let members: Vec<&str> = Country::all().filter(|x| is_member(*x)).map(Country::iso2).collect();
        let months: Vec<Month> = "2016-01..2022-12".parse::<Period>().unwrap().months().collect();
        let reporters: Vec<&str> = members.into_iter().filter(|r| all_of("reporter").iter().all(|x| x == r)).collect();
        let asked = all_of("partner");
        let partners: Vec<String> = if asked.is_empty() {
            all().iter().map(|x| x.iso2().into()).collect()
        } else {
            asked.iter().map(|p| p.to_string()).collect()
        };
        let units: &[&str] =
            if good == "TOTAL" { &["VALUE_IN_EUROS"] } else { &["VALUE_IN_EUROS", "QUANTITY_IN_100KG"] };
        let mut value = BTreeMap::new();
        let mut place = 0;
        for r in &reporters {
            for p in &partners {
                for unit in units {
                    for month in &months {
                        let usd = if good == "TOTAL" {
                            1e9
                        } else {
                            let (r, p) = (Country::from_iso2(r).unwrap(), Country::from_iso2(p).unwrap());
                            if flow == "2" { sent(good, r, p, *month) } else { arrived(good, p, r, *month) }
                        };
                        if usd > 0.0 {
                            let v = if *unit == "VALUE_IN_EUROS" { usd / RATE } else { usd / 25.0 / 100.0 };
                            value.insert(place.to_string(), v);
                        }
                        place += 1;
                    }
                }
            }
        }
        let index = |codes: Vec<String>| json!({"category": {"index": codes.into_iter().zip(0..).collect::<BTreeMap<String, usize>>()}});
        let strings = |of: &[&str]| of.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        json!({
            "id": ["freq", "reporter", "partner", "product", "flow", "indicators", "time"],
            "size": [1, reporters.len(), partners.len(), 1, 1, units.len(), months.len()],
            "dimension": {
                "freq": index(strings(&["M"])), "reporter": index(strings(&reporters)), "partner": index(partners),
                "product": index(strings(&[good])), "flow": index(strings(&[flow])), "indicators": index(strings(units)),
                "time": index(months.iter().map(Month::to_string).collect())
            },
            "value": value
        })
    }
}

/// UN Comtrade writes into every answer how long it has looked.
fn envelope(data: &[Value], took: usize) -> Value {
    json!({"elapsedTime": format!("{took}.5 secs"), "count": data.len(), "data": data, "error": ""})
}

impl Fetch for Made<'_> {
    fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
        let text = if r.url.contains("/getDA/") {
            self.releases().to_string()
        } else if let Some((path, query)) = r.url.split_once("/HS?") {
            let query = query.split('&').filter_map(|p| p.split_once('=')).collect();
            self.comtrade(&path[path.len() - 1..], &query).to_string()
        } else if r.url.contains("DS-045409") {
            self.comext(&r.url).to_string()
        } else if r.url.contains("ecb.europa.eu") {
            let months = "2016-01..2022-12".parse::<Period>().unwrap();
            let lines = months.months().map(|m| format!("EXR.M.USD.EUR.SP00.A,{m},{RATE}\n"));
            format!("KEY,TIME_PERIOD,OBS_VALUE\n{}", lines.collect::<String>())
        } else {
            return Err(FetchError::Status { url: r.url.clone(), status: 404 });
        };
        self.store
            .keep_bytes(text.as_bytes(), &r.source, &r.url, &r.licence)
            .map_err(|e| FetchError::Broken { url: r.url.clone(), why: e.0 })
    }
}

fn made<'a>(store: &'a Store, missing: Option<(&'a str, Month)>) -> Made<'a> {
    Made { store, asked: Cell::new(0), missing }
}

fn run(missing: Option<(&str, Month)>) -> (tempfile::TempDir, Store, Roundabout) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let r = roundabout(&store, &made(&store, missing), &|_| {}).unwrap();
    (dir, store, r)
}

#[test]
fn the_case_with_numbers_that_can_be_added_up_by_hand() {
    let (_dir, store, r) = run(None);
    let surge = |iso3: &str| r.cars.alerts.iter().find(|a| a.intermediary_country == Some(c(iso3))).unwrap();
    // Armenia sends on what it gets. The Kyrgyz Republic shows nothing, but need not declare it either.
    assert_eq!(surge("ARM").strength, Strength::Strong);
    assert!((surge("ARM").rerouting_absorption_ratio.known().unwrap() - 6.99 / 20.0).abs() < 1e-3);
    assert_eq!(surge("KGZ").strength, Strength::Moderate);

    let here: Vec<&str> = r.beside.iter().map(|b| b.here.known().unwrap().as_str()).collect();
    assert_eq!(
        here,
        [
            // Eight months of 8 + 3 million from Germany, 1 from France, 2 from the United Kingdom.
            "112 million USD",
            // Eight months of 100 + 10 + 50 + 20 thousand, and 15.15 % for the inflation.
            "1.7 million USD",
            // Eight months of 20 + 2 + 3 million and the inflation, of which nothing was left.
            "230 million USD",
            // (112 - 1.66) / 230.3
            "48 %",
            // Brakes: with the freight, then three tenths of it. What France sold is not in it, as in the paper.
            "106 %",
            "32 %",
            // Of the other part everything arrives.
            "106 %",
            "106 %",
        ]
    );
    let brakes = &r.parts[0];
    assert_eq!((brakes.counted.pairs, brakes.counted.gaps), (3, [3, 3, 3]));
    assert_eq!((brakes.year_before.pairs, brakes.year_before.gaps), (3, [0, 0, 0]));
    assert_eq!(r.parts[1].counted.gaps, [0, 0, 0]);
    assert!(brakes.gaps.iter().all(|g| g.kind == dragonfly_core::AlertKind::MirrorGap && g.tested == 3));

    // 5 million less 0.2 million with the inflation, of 6 million with the inflation. Germany lost more than France, and Kazakhstan got more from it.
    let computers = r.further.iter().find(|f| f.hs_code.as_str() == COMPUTERS).unwrap();
    assert_eq!(computers.share.here, Maybe::Known("69 %".into()));
    let leg = computers.first_leg.known().unwrap();
    assert_eq!((leg.seller, &leg.passed[..], leg.tested), (c("DEU"), &[c("KAZ")][..], 2));
    assert!((leg.direct.before - 5e6).abs() < 1.0 && leg.direct.after == 0.0);
    assert_eq!(computers.rose_most, Maybe::Known(c("DEU")));
    let others: Vec<_> = r.further.iter().filter(|f| f.hs_code.as_str() != COMPUTERS).collect();
    assert_eq!(others.len(), 5);
    assert!(others.iter().all(|f| f.first_leg.why().unwrap().contains("no member of the EU sold less")));

    // By the last year; the made-up trade ends with 2022, so 2023 is as it was from the turn on.
    let sellers: Vec<(&str, bool)> = r.sellers.iter().map(|s| (s.country.iso3(), s.has_months)).collect();
    assert_eq!(sellers[..3], [("ARE", false), ("ARM", true), ("CHE", true)]);

    let page = r.markdown();
    for says in [
        "| Armenia | strong | 100 thousand USD to 8.0 million USD |",
        "| Kyrgyzstan | moderate |",
        // Here Germany sells nothing to Kazakhstan.
        "2 of 3 third countries got a strong or moderate alert: Armenia and Kyrgyzstan. Of the three that the paper looks at, \
         Armenia and Kyrgyzstan are among them, and Kazakhstan not.",
        "- Kyrgyzstan reports little that went on to Russia.",
        "| 286 million USD | 17 | 112 million USD |",
        "| 30 % | 16 | 32 % |",
        "| 847130, portable computers | more than 100 % | 69 % | Germany | 5.0 million USD to 0 USD | Kazakhstan | \
         from Germany |",
        "are all three among them in 0 of 1 good, and at least one of them in 1. In all these searches together 1 country \
         passed.",
        "| United Arab Emirates | 1.2 million USD |",
        "[roundabout.csv](roundabout.csv)",
        "Source",
    ] {
        assert!(page.contains(says), "{says}\n{page}");
    }
    let tables = page.lines().filter(|l| l.starts_with('|'));
    let cells: BTreeSet<usize> = tables.map(|l| l.matches('|').count()).collect();
    assert!(cells.iter().all(|n| (5..=8).contains(n)), "a cell has broken a table: {cells:?}");

    // Every answer is listed with a hash that somebody else gets too, although UN Comtrade never answers twice the same.
    let list = r.answers(&store).unwrap();
    let addresses: BTreeSet<&str> = r.sources.iter().map(|p| p.url.as_str()).collect();
    assert_eq!(list.lines().count(), 1 + addresses.len());
    assert!(page.contains(&format!(" {} answers were used.", addresses.len())));
    let again = tempfile::tempdir().unwrap();
    let store = Store::open(again.path()).unwrap();
    let slow = made(&store, None);
    slow.asked.set(1000);
    let r2 = roundabout(&store, &slow, &|_| {}).unwrap();
    assert_eq!(r2.answers(&store).unwrap(), list);
    assert_eq!(r2.markdown(), page);
    let hashes = |r: &Roundabout| r.sources.iter().map(|p| p.sha256.to_string()).collect::<BTreeSet<_>>();
    assert_ne!(hashes(&r2), hashes(&r), "the answers themselves were not the same");
}

#[test]
fn a_sum_with_a_hole_is_not_known() {
    let (_dir, _store, r) = run(Some(("GBR", m("2019-07"))));
    let known: Vec<bool> = r.beside.iter().take(4).map(|b| b.here.known().is_some()).collect();
    assert_eq!(known, [true, false, false, false], "a month of 2019 is in the mean of the years before");
    let why = r.beside[1].here.why().unwrap();
    assert!(why.contains("GBR has not published 2019-07"), "{why}");
    assert!(r.markdown().contains("| less than 20 million USD | 17 | not known |"));
    assert_eq!(r.beside[0].here, Maybe::Known("112 million USD".into()));
}

#[test]
fn the_records_of_an_answer_are_the_same_every_time() {
    let part = br#"[{"a":",\"error\" ]"}, {}]"#;
    let usual = |took: &str| {
        let head = format!(r#"{{"elapsedTime":"{took}","count":2,"data":"#);
        [head.as_bytes(), &part[..], br#","error":""}"#].concat()
    };
    let other = [br#"{"error":"","data": "#, &part[..], br#","elapsedTime":"3 secs"}"#].concat();
    for answer in [usual("0.1 secs"), usual("77 secs"), other] {
        assert_eq!(records(&answer), Some(&part[..]));
    }
    for other in ["", "[]", "{}", r#"{"count":0,"error":""}"#, r#"{"data":[]"#] {
        assert_eq!(records(other.as_bytes()), None, "{other}");
    }
}
