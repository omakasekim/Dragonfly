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
    "AUT", "BEL", "BGR", "CYP", "CZE", "DEU", "DNK", "ESP", "EST", "FIN", "FRA", "GRC", "HRV", "HUN", "IRL", "ITA", "LTU",
    "LUX", "LVA", "MLT", "NLD", "POL", "PRT", "ROU", "SVK", "SVN", "SWE",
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
            let index = &stat.dimension.get(name).ok_or_else(|| bad("a dimension without a description"))?.category.index;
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
            if list.len() != size || list.iter().any(String::is_empty) || list.iter().collect::<BTreeSet<_>>().len() != size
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
        Ok(Comext::of(&good, &totals)?)
    }

    /// From the stored answers to a question and to `totals_request`.
    pub fn of(good: &Document, totals: &Document) -> Result<Comext, Failure> {
        let url = &good.provenance.url;
        let question = Question::read(url).ok_or_else(|| Failure(format!("{url} is no question to Comext")))?;
        if totals.provenance.url != totals_request(question.side).url {
            return Err("the totals of Comext are about something else".into());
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
