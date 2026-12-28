//! Comext, the statistics of the EU about its trade in goods, from Eurostat's data set DS-045409: every month, every good of
//! six digits, in euros and kilograms, with no key and no limit that one good would reach.
//!
//! One question brings what one member state reports about one good and one side of the trade, for all partners since 2010.
//! A second one brings its totals, which tell the months that it has delivered: trade inside the EU is published some weeks
//! after the trade with everybody else, and a month that is not there yet is not zero.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use dragonfly_core::{Country, Document, Failure, Fetch, Hs6, Month, Period, Provenance, Request, Side};
use serde::Deserialize;

use crate::Stop;

pub const SOURCE: &str = "eurostat_comext";
pub const PUBLISHER: &str = "Eurostat Comext";
pub const LICENCE: &str = "Source: Eurostat, Comext, data set DS-045409. (c) European Union, CC BY 4.0: \
     https://ec.europa.eu/eurostat/web/main/help/copyright-notice";

const DATA: &str = "https://ec.europa.eu/eurostat/api/comext/dissemination/statistics/1.0/data/DS-045409";
/// Every question begins with this, so that a stored answer is found again.
const COMMON: &str = "format=JSON&lang=en&freq=M&sinceTimePeriod=2010-01";
const EUROS: &str = "VALUE_IN_EUROS";
const WEIGHT: &str = "QUANTITY_IN_100KG";
const DIMENSIONS: [&str; 4] = ["reporter", "partner", "indicators", "time"];
const INSIDE: &str = "INT_EU27_2020";
const OUTSIDE: &str = "EXT_EU27_2020";
/// An answer about one good has some hundred thousand cells at most.
const MAX_CELLS: usize = 8_000_000;
const MAX_BYTES: u64 = 64 << 20;

/// The member states of today. Eurostat counts trade as inside or outside of the EU by this list for all years.
const MEMBERS: [&str; 27] = [
    "AUT", "BEL", "BGR", "CYP", "CZE", "DEU", "DNK", "ESP", "EST", "FIN", "FRA", "GRC", "HRV", "HUN", "IRL", "ITA",
    "LTU", "LUX", "LVA", "MLT", "NLD", "POL", "PRT", "ROU", "SVK", "SVN", "SWE",
];

pub fn is_member(country: Country) -> bool {
    MEMBERS.contains(&country.iso3())
}

/// The country of a code in Comext, which is the one of ISO with a few exceptions. `None` for groups, for goods whose partner
/// is not named, and for countries that have ended.
fn country(code: &str) -> Option<Country> {
    let iso2 = match code {
        "XS" => "RS",
        "XM" => "ME",
        "XP" => "PS",
        "TP" => "TL",
        code => code,
    };
    Country::from_iso2(iso2)
}

fn code(country: Country) -> &'static str {
    match country.iso2() {
        "RS" => "XS",
        code => code,
    }
}

/// `WORLD`, `EXT_EU27_2020` and the like: sums of the others.
fn is_group(code: &str) -> bool {
    code.len() > 2
}

fn flow(side: Side) -> char {
    match side {
        Side::Importer => '1',
        Side::Exporter => '2',
    }
}

/// What member states report about one good and one side of the trade.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub good: Hs6,
    pub side: Side,
    /// `None`: all of them.
    pub reporter: Option<Country>,
    /// Empty: all.
    pub partners: Vec<Country>,
}

impl Question {
    pub fn of(reporter: Country, side: Side, good: Hs6) -> Question {
        Question { good, side, reporter: Some(reporter), partners: vec![] }
    }

    fn query(&self) -> String {
        let reporter = self.reporter.map_or(String::new(), |r| format!("&reporter={}", code(r)));
        let partners: String = self.partners.iter().map(|p| format!("&partner={}", code(*p))).collect();
        format!(
            "{COMMON}{reporter}&product={}&flow={}&indicators={EUROS}&indicators={WEIGHT}{partners}",
            self.good,
            flow(self.side),
        )
    }

    pub fn request(&self) -> Request {
        request(&self.query())
    }

    /// The question that an address asks. `None` if it is not one of ours.
    pub fn read(url: &str) -> Option<Question> {
        let query = url.strip_prefix(DATA)?.strip_prefix('?')?;
        let mut q = Question { good: "010121".parse().ok()?, side: Side::Exporter, reporter: None, partners: vec![] };
        for (name, value) in query.split('&').filter_map(|p| p.split_once('=')) {
            match name {
                "reporter" => q.reporter = Some(country(value)?),
                "partner" => q.partners.push(country(value)?),
                "product" => q.good = value.parse().ok()?,
                "flow" if value == "1" => q.side = Side::Importer,
                _ => {}
            }
        }
        (q.query() == query).then_some(q)
    }

    /// Whether the answer tells what this member state says about this partner.
    pub fn asks(&self, reporter: Country, side: Side, partner: Country) -> bool {
        self.side == side
            && self.reporter.is_none_or(|r| r == reporter)
            && (self.partners.is_empty() || self.partners.contains(&partner))
    }
}

/// The value of all goods together, inside and outside of the EU, for every member state.
pub fn totals_request(side: Side) -> Request {
    request(&totals_query(side))
}

fn totals_query(side: Side) -> String {
    format!("{COMMON}&product=TOTAL&flow={}&indicators={EUROS}&partner={OUTSIDE}&partner={INSIDE}", flow(side))
}

fn request(query: &str) -> Request {
    Request::new(SOURCE, format!("{DATA}?{query}"), LICENCE)
        .max_bytes(MAX_BYTES)
        .timeout(Duration::from_secs(120))
        .fresh_for(Duration::from_secs(3 * 24 * 3600))
}

/// JSON-stat 2.0, as far as it is needed.
#[derive(Deserialize)]
struct Stat {
    id: Vec<String>,
    size: Vec<usize>,
    dimension: BTreeMap<String, Dimension>,
    value: Values,
}

#[derive(Deserialize)]
struct Dimension {
    category: Category,
}

#[derive(Deserialize)]
struct Category {
    index: Index,
}

/// The places of the codes, or the codes in their order.
#[derive(Deserialize)]
#[serde(untagged)]
enum Index {
    Places(BTreeMap<String, usize>),
    List(Vec<String>),
}

/// Only the cells that are not empty, or all of them.
#[derive(Deserialize)]
#[serde(untagged)]
enum Values {
    Some(BTreeMap<String, Option<f64>>),
    All(Vec<Option<f64>>),
}

/// A table with names for its cells.
struct Cube {
    names: Vec<String>,
    codes: Vec<Vec<String>>,
    values: Vec<(usize, f64)>,
}

impl Cube {
    fn read(bytes: &[u8]) -> Result<Cube, Failure> {
        let stat: Stat = serde_json::from_slice(bytes)
            .map_err(|e| Failure(format!("Eurostat answers in another form than JSON-stat: {e}")))?;
        let bad = |what: &str| Failure(format!("the answer of Eurostat contradicts itself: {what}"));
        let cells = stat.size.iter().try_fold(1usize, |n, s| n.checked_mul(*s)).filter(|n| *n <= MAX_CELLS);
        if stat.id.len() != stat.size.len() || cells.is_none() {
            return Err(bad("its size"));
        }
        let mut codes = Vec::new();
        for (name, &size) in stat.id.iter().zip(&stat.size) {
            let index =
                &stat.dimension.get(name).ok_or_else(|| bad("a dimension without a description"))?.category.index;
            let list = match index {
                Index::List(list) => list.clone(),
                Index::Places(places) => {
                    let mut list = vec![String::new(); size];
                    for (code, &place) in places {
                        *list.get_mut(place).ok_or_else(|| bad("a code without a place"))? = code.clone();
                    }
                    list
                }
            };
            if list.len() != size
                || list.iter().any(String::is_empty)
                || list.iter().collect::<BTreeSet<_>>().len() != size
            {
                return Err(bad("the codes of a dimension"));
            }
            codes.push(list);
        }
        let mut values = Vec::new();
        let mut take = |place: usize, value: Option<f64>| {
            if let Some(v) = value {
                if place >= cells.unwrap_or(0) || !v.is_finite() {
                    return Err(bad("a value without a cell"));
                }
                values.push((place, v));
            }
            Ok(())
        };
        match stat.value {
            Values::Some(map) => {
                for (place, value) in map {
                    take(place.parse().map_err(|_| bad("the number of a cell"))?, value)?;
                }
            }
            Values::All(list) => {
                for (place, value) in list.into_iter().enumerate() {
                    take(place, value)?;
                }
            }
        }
        Ok(Cube { names: stat.id, codes, values })
    }

    fn dimension(&self, name: &str) -> Result<usize, Failure> {
        self.names
            .iter()
            .position(|n| n == name)
            .ok_or_else(|| Failure(format!("the answer of Eurostat has no dimension {name}")))
    }

    /// Whether a dimension has only the code that was asked for.
    fn is_about(&self, name: &str, code: &str) -> Result<(), Failure> {
        match &self.codes[self.dimension(name)?][..] {
            [one] if one == code => Ok(()),
            [] => Err(Failure(format!("Eurostat has no {name} {code}"))),
            _ => Err(Failure(format!("Eurostat answers about another {name} than {code}"))),
        }
    }

    /// Every value with the codes of these dimensions.
    fn cells(&self, by: [&str; 4]) -> Result<impl Iterator<Item = ([&str; 4], f64)>, Failure> {
        let mut steps = vec![1; self.codes.len()];
        for i in (1..steps.len()).rev() {
            steps[i - 1] = steps[i] * self.codes[i].len();
        }
        let mut at = [0; 4];
        for (a, name) in at.iter_mut().zip(by) {
            *a = self.dimension(name)?;
        }
        Ok(self.values.iter().map(move |&(place, value)| {
            (at.map(|d| self.codes[d][place / steps[d] % self.codes[d].len()].as_str()), value)
        }))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Amount {
    pub euros: f64,
    /// `None` if there is a value and no weight.
    pub kg: Option<f64>,
}

/// What was reported about one good and one side of the trade.
#[derive(Clone, Debug, PartialEq)]
pub struct Comext {
    pub question: Question,
    /// By reporter, partner and month.
    cells: BTreeMap<(Country, Country, Month), Amount>,
    /// What stands under no country of today: goods whose partner is kept secret, ships' stores, the Canary Islands.
    elsewhere: BTreeMap<(Country, Month), f64>,
    /// The months that a reporter has delivered, for partners outside and inside of the EU.
    outside: BTreeSet<(Country, Month)>,
    inside: BTreeSet<(Country, Month)>,
    pub sources: Vec<Provenance>,
}

impl Comext {
    pub fn fetch(fetch: &dyn Fetch, question: &Question) -> Result<Comext, Stop> {
        let (good, totals) = (fetch.fetch(&question.request())?, fetch.fetch(&totals_request(question.side))?);
        Comext::of(&good, &totals)
    }

    /// From the stored answers to a question and to `totals_request`.
    pub fn of(good: &Document, totals: &Document) -> Result<Comext, Stop> {
        let url = &good.provenance.url;
        let question = Question::read(url).ok_or_else(|| Failure(format!("{url} is no question to Comext")))?;
        if totals.provenance.url != totals_request(question.side).url {
            return Err(Failure::from("the totals of Comext are about something else").into());
        }
        let mut c = Comext::read(question, &good.bytes(MAX_BYTES)?, &totals.bytes(MAX_BYTES)?)?;
        c.sources = vec![good.provenance.clone(), totals.provenance.clone()];
        Ok(c)
    }

    /// From the answers to a question and to `totals_request`.
    pub fn read(question: Question, good: &[u8], totals: &[u8]) -> Result<Comext, Failure> {
        let open = |bytes: &[u8], product: &str| {
            let cube = Cube::read(bytes)?;
            cube.is_about("freq", "M")?;
            cube.is_about("product", product)?;
            cube.is_about("flow", &flow(question.side).to_string())?;
            Ok::<_, Failure>(cube)
        };
        let (mut outside, mut inside) = (BTreeSet::new(), BTreeSet::new());
        for ([r, p, _, t], value) in open(totals, "TOTAL")?.cells(DIMENSIONS)? {
            if let Some(reporter) = country(r).filter(|_| value > 0.0) {
                match p {
                    INSIDE => inside.insert((reporter, t.parse()?)),
                    OUTSIDE => outside.insert((reporter, t.parse()?)),
                    _ => return Err("Eurostat answers with totals that nobody asked for".into()),
                };
            }
        }
        let cube = open(good, question.good.as_str())?;
        let (mut euros, mut weights) = (BTreeMap::new(), BTreeMap::new());
        for ([r, p, indicator, t], value) in cube.cells(DIMENSIONS)? {
            if value < 0.0 {
                return Err(Failure(format!("Eurostat has a value below zero for {r} and {p} in {t}")));
            }
            if value > 0.0 && !is_group(p) {
                match indicator {
                    EUROS => euros.insert((r, p, t), value),
                    WEIGHT => weights.insert((r, p, t), value * 100.0),
                    _ => return Err("Eurostat answers with a unit that nobody asked for".into()),
                };
            }
        }
        let mut cells: BTreeMap<_, Amount> = BTreeMap::new();
        let mut elsewhere: BTreeMap<_, f64> = BTreeMap::new();
        for (&(r, p, t), value) in &euros {
            // The EU as a whole reports too, and parts of the United Kingdom.
            let Some(reporter) = country(r) else { continue };
            let month: Month = t.parse()?;
            let Some(partner) = country(p) else {
                *elsewhere.entry((reporter, month)).or_default() += value;
                continue;
            };
            if !question.asks(reporter, question.side, partner) {
                return Err("Eurostat answers about a country that nobody asked for".into());
            }
            let a = cells.entry((reporter, partner, month)).or_insert(Amount { euros: 0.0, kg: Some(0.0) });
            a.euros += value;
            a.kg = a.kg.zip(weights.get(&(r, p, t))).map(|(sum, kg)| sum + kg);
        }
        Ok(Comext { question, cells, elsewhere, outside, inside, sources: vec![] })
    }

    /// Whether the reporter has delivered the month, for trade with this partner.
    pub fn has(&self, reporter: Country, partner: Country, month: Month) -> bool {
        let delivered = if is_member(partner) { &self.inside } else { &self.outside };
        delivered.contains(&(reporter, month))
    }

    /// `None`: it was not delivered. Nothing in a month that was delivered is an amount of 0.
    pub fn amount(&self, reporter: Country, partner: Country, month: Month) -> Option<Amount> {
        let nothing = Amount { euros: 0.0, kg: Some(0.0) };
        self.has(reporter, partner, month)
            .then(|| self.cells.get(&(reporter, partner, month)).copied().unwrap_or(nothing))
    }

    /// The last month that a reporter has delivered, for trade with this partner.
    pub fn latest(&self, reporter: Country, partner: Country) -> Option<Month> {
        let delivered = if is_member(partner) { &self.inside } else { &self.outside };
        delivered.iter().filter(|(r, _)| *r == reporter).map(|(_, m)| *m).max()
    }

    /// Reporter and partner of all trade in these months.
    pub fn pairs(&self, period: Period) -> BTreeSet<(Country, Country)> {
        self.cells.keys().filter(|(_, _, m)| period.contains(*m)).map(|(r, p, _)| (*r, *p)).collect()
    }

    /// Euros under no country of today.
    pub fn elsewhere(&self, reporter: Country, month: Month) -> f64 {
        self.elsewhere.get(&(reporter, month)).copied().unwrap_or(0.0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::{Value, json};

    use super::*;

    /// Values by reporter, partner, indicator and month, in the form of JSON-stat 2.0 in which Eurostat answers.
    pub fn stat(product: &str, side: Side, cells: &[(&str, &str, &str, &str, f64)]) -> Vec<u8> {
        let codes = |of: fn(&(&str, &str, &str, &str, f64)) -> String| -> Vec<String> {
            cells.iter().map(of).collect::<BTreeSet<_>>().into_iter().collect()
        };
        let dimensions = [
            ("freq", vec!["M".into()]),
            ("reporter", codes(|c| c.0.into())),
            ("partner", codes(|c| c.1.into())),
            ("product", vec![product.into()]),
            ("flow", vec![flow(side).to_string()]),
            ("indicators", codes(|c| c.2.into())),
            ("time", codes(|c| c.3.into())),
        ];
        let place = |name: &str, code: &str| {
            let (_, codes) = dimensions.iter().find(|d| d.0 == name).unwrap();
            (codes.iter().position(|c| c == code).unwrap(), codes.len())
        };
        let mut value = BTreeMap::new();
        for (r, p, i, t, v) in cells {
            let mut n = 0;
            for (name, code) in [
                ("freq", "M"),
                ("reporter", r),
                ("partner", p),
                ("product", product),
                ("flow", &flow(side).to_string()),
                ("indicators", i),
                ("time", t),
            ] {
                let (at, size) = place(name, code);
                n = n * size + at;
            }
            value.insert(n.to_string(), *v);
        }
        let index = |codes: &[String]| -> BTreeMap<String, usize> {
            codes.iter().enumerate().map(|(i, c)| (c.clone(), i)).collect()
        };
        json!({
            "version": "2.0", "class": "dataset", "id": dimensions.iter().map(|d| d.0).collect::<Vec<_>>(),
            "size": dimensions.iter().map(|d| d.1.len()).collect::<Vec<_>>(), "value": value,
            "dimension": dimensions.iter().map(|d| (d.0, json!({"category": {"index": index(&d.1)}}))).collect::<BTreeMap<_, _>>(),
        })
        .to_string()
        .into_bytes()
    }

    /// Germany has delivered both months for the world outside, and only the first one for the EU.
    pub fn totals(side: Side) -> Vec<u8> {
        stat(
            "TOTAL",
            side,
            &[
                ("DE", OUTSIDE, EUROS, "2022-05", 9e9),
                ("DE", OUTSIDE, EUROS, "2022-06", 9e9),
                ("DE", INSIDE, EUROS, "2022-05", 9e9),
                ("EU27_2020", OUTSIDE, EUROS, "2022-05", 9e9),
                ("AT", OUTSIDE, EUROS, "2022-05", 0.0),
            ],
        )
    }

    fn germany() -> Question {
        Question::of("DEU".parse().unwrap(), Side::Exporter, "870324".parse().unwrap())
    }

    fn read(cells: &[(&str, &str, &str, &str, f64)]) -> Result<Comext, Failure> {
        Comext::read(germany(), &stat("870324", Side::Exporter, cells), &totals(Side::Exporter))
    }

    fn c(iso3: &str) -> Country {
        iso3.parse().unwrap()
    }

    fn m(month: &str) -> Month {
        month.parse().unwrap()
    }

    #[test]
    fn values_weights_and_what_is_not_there() {
        let k = read(&[
            ("DE", "KG", EUROS, "2022-05", 500.0),
            ("DE", "KG", WEIGHT, "2022-05", 2.5),
            ("DE", "KZ", EUROS, "2022-06", 700.0),
            ("DE", "AT", EUROS, "2022-05", 60.0),
            ("DE", "QP", EUROS, "2022-05", 40.0),
            ("DE", "QS", EUROS, "2022-05", 2.0),
            ("DE", "WORLD", EUROS, "2022-05", 602.0),
            ("DE", "EXT_EU27_2020", EUROS, "2022-05", 500.0),
        ])
        .unwrap();
        let amount = |p: &str, month: &str| k.amount(c("DEU"), c(p), m(month));
        assert_eq!(amount("KGZ", "2022-05"), Some(Amount { euros: 500.0, kg: Some(250.0) }));
        assert_eq!(amount("KAZ", "2022-06"), Some(Amount { euros: 700.0, kg: None }), "a value without a weight");
        assert_eq!(
            amount("KGZ", "2022-06"),
            Some(Amount { euros: 0.0, kg: Some(0.0) }),
            "delivered, and nothing in it"
        );
        assert_eq!(amount("KGZ", "2022-07"), None, "not delivered is not nothing");
        assert_eq!(amount("AUT", "2022-06"), None, "trade inside of the EU comes later");
        assert_eq!(k.amount(c("AUT"), c("KGZ"), m("2022-05")), None, "a total of nothing is no delivery");
        assert_eq!(k.elsewhere(c("DEU"), m("2022-05")), 42.0, "secret, and not the sums of the others");
        assert_eq!(
            (k.latest(c("DEU"), c("KGZ")), k.latest(c("DEU"), c("AUT"))),
            (Some(m("2022-06")), Some(m("2022-05")))
        );
        assert_eq!(k.pairs(m("2022-05").into()), BTreeSet::from([(c("DEU"), c("KGZ")), (c("DEU"), c("AUT"))]));
    }

    #[test]
    fn the_codes_of_eurostat() {
        for (code_there, iso3) in
            [("XS", "SRB"), ("XM", "MNE"), ("GR", "GRC"), ("GB", "GBR"), ("XK", "XKX"), ("QA", "QAT")]
        {
            assert_eq!(country(code_there), Some(c(iso3)), "{code_there}");
        }
        for nobody in ["QP", "QS", "QX", "WORLD", "EU", "XC", "XL"] {
            assert_eq!(country(nobody), None, "{nobody}");
        }
        assert_eq!(MEMBERS.iter().filter(|m| is_member(c(m))).count(), 27);
        assert!(!is_member(c("GBR")));
        // What is asked for is found again in the answer.
        for country_ in Country::all().filter(|c| Country::from_iso2(c.iso2()) == Some(*c)) {
            assert_eq!(country(code(country_)), Some(country_), "{country_}");
        }
    }

    #[test]
    fn an_address_says_which_question_it_was() {
        let several = Question { reporter: None, partners: vec![c("USA"), c("SRB")], ..germany() };
        for q in [germany(), Question { side: Side::Importer, ..germany() }, several.clone()] {
            assert_eq!(Question::read(&q.request().url), Some(q));
        }
        assert!(several.asks(c("AUT"), Side::Exporter, c("USA")) && !several.asks(c("AUT"), Side::Exporter, c("KGZ")));
        assert!(
            germany().asks(c("DEU"), Side::Exporter, c("KGZ")) && !germany().asks(c("AUT"), Side::Exporter, c("KGZ"))
        );
        let url = germany().request().url;
        for other in [
            url.clone() + "&untilTimePeriod=2021-12",
            url.replace("&reporter=DE", "&reporter=EU"),
            totals_request(Side::Exporter).url,
        ] {
            assert_eq!(Question::read(&other), None, "{other}");
        }
    }

    #[test]
    fn answers_that_are_about_something_else_are_refused() {
        let cell = [("DE", "KG", EUROS, "2022-05", 500.0)];
        let good = stat("870324", Side::Exporter, &cell);
        let with = |good: &[u8], totals: &[u8]| Comext::read(germany(), good, totals);
        assert!(with(&good, &totals(Side::Exporter)).is_ok());
        assert!(with(&stat("870323", Side::Exporter, &cell), &totals(Side::Exporter)).is_err());
        assert!(with(&stat("870324", Side::Importer, &cell), &totals(Side::Exporter)).is_err());
        assert!(with(&good, &totals(Side::Importer)).is_err());
        assert!(with(&good, &good).is_err());
        assert!(read(&[("FR", "KG", EUROS, "2022-05", 1.0)]).is_err(), "nobody asked France");
        assert!(read(&[("DE", "KG", "SUPPLEMENTARY_QUANTITY", "2022-05", 1.0)]).is_err());
        assert!(read(&[("DE", "KG", EUROS, "2022-05", -1.0)]).is_err());
        assert!(read(&[("DE", "KG", EUROS, "2022-5", 1.0)]).is_err());
    }

    #[test]
    fn a_list_of_all_cells_says_the_same_as_the_full_ones() {
        let cells = [("DE", "KG", EUROS, "2022-05", 500.0), ("DE", "KZ", WEIGHT, "2022-06", 7.0)];
        let mut v: Value = serde_json::from_slice(&stat("870324", Side::Exporter, &cells)).unwrap();
        let size: u64 = v["size"].as_array().unwrap().iter().map(|s| s.as_u64().unwrap()).product();
        v["value"] = (0..size).map(|n| v["value"][n.to_string()].clone()).collect();
        for d in ["partner", "time"] {
            let mut codes: Vec<(u64, String)> = v["dimension"][d]["category"]["index"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, n)| (n.as_u64().unwrap(), k.clone()))
                .collect();
            codes.sort();
            v["dimension"][d]["category"]["index"] = codes.into_iter().map(|c| c.1).collect();
        }
        let same = Comext::read(germany(), v.to_string().as_bytes(), &totals(Side::Exporter)).unwrap();
        assert_eq!(same, read(&cells).unwrap());
    }

    #[test]
    fn hostile_answers_are_errors() {
        let good = stat("870324", Side::Exporter, &[("DE", "KG", EUROS, "2022-05", 500.0)]);
        let whole: Value = serde_json::from_slice(&good).unwrap();
        let read = |v: &Value| Comext::read(germany(), v.to_string().as_bytes(), &totals(Side::Exporter));
        assert!(read(&whole).is_ok());
        for (path, to) in [
            ("/size", json!([1, 1, 1, 1, 1, 1])),
            ("/size", json!([1, u64::MAX, u64::MAX, 1, 1, 1, 1])),
            ("/size", json!([1, 1_000_000, 1_000_000, 1, 1, 1, 1])),
            ("/size", json!([1, 1, 2, 1, 1, 1, 1])),
            ("/size", json!([1, 1, -1, 1, 1, 1, 1])),
            ("/value", json!({"1": 5.0})),
            ("/value", json!({"-1": 5.0})),
            ("/value", json!({"x": 5.0})),
            ("/value", json!([1.0, 2.0])),
            ("/value", json!("none")),
            ("/dimension/partner/category/index", json!({"KG": 7})),
            ("/dimension/partner/category/index", json!([""])),
            ("/dimension/partner", json!({})),
            ("/id/2", json!("partners")),
            ("/dimension", json!({})),
        ] {
            let mut v = whole.clone();
            *v.pointer_mut(path).unwrap() = to.clone();
            assert!(read(&v).is_err(), "{path} {to}");
        }
        for bytes in [&b""[..], b"{}", b"<html>", br#"{"error":[{"status":413,"label":"ASYNCHRONOUS_RESPONSE"}]}"#] {
            assert!(Comext::read(germany(), bytes, &totals(Side::Exporter)).is_err());
        }
        // A good that Eurostat does not know: a dimension without a code.
        let mut v = whole;
        v["size"][3] = json!(0);
        v["value"] = json!({});
        v["dimension"]["product"]["category"]["index"] = json!({});
        assert!(read(&v).unwrap_err().0.contains("has no product 870324"));
    }
}
