//! A case that is documented in public, done again from the sources: cars and parts for Russia after March 2022.
//!
//! Three economists have described it from the same statistics ([`PAPER`]). The search is given a good, two countries and a
//! day, and nobody tells it where to look. The numbers of the paper are only written beside those that come out here.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

use dragonfly_core::{
    AlertKind, BeforeAfter, ContentHash, Country, EvasionAlert, Failure, Fetch, Hs6, HsRevision, Maybe, Month, Period,
    Provenance, Side, Store, Strength,
};
use serde::{Deserialize, Serialize};

use crate::Stop;
use crate::chance;
use crate::comext::{self, Comext, is_member};
use crate::comtrade::{self, Comtrade, Question, When};
use crate::field::{Field, Finding};
use crate::mirror::Mirror;
use crate::rates::Rates;
use crate::say::{count, list, percent, usd};
use crate::search::{Case, Search, Unseen};
use crate::surge::Change;
use crate::table::{Table, country, number};
use crate::trace::{NO_PROOF, Trace, discrepancy};

pub const PAPER: &str = "Maxim Chupilkin, Beata Javorcik and Alexander Plekhanov, The Eurasian roundabout: Trade flows into \
     Russia through the Caucasus and Central Asia, EBRD Working Paper 276, in the version of October 2023: \
     https://users.ox.ac.uk/~econ0247/Roundabout.pdf";

/// Cars with a petrol engine of more than 3,000 cubic centimetres.
const CARS: &str = "870324";
/// Regulation (EU) 2022/428 was in force from this day on: no cars worth more than 50,000 euros for Russia.
const SINCE: &str = "2022-03-16";
/// The months that the paper looks at for this good.
const JUDGED: &str = "2022-05..2022-12";
/// Consumer prices in the United States, in the mean of these months of each year: U.S. Bureau of Labor Statistics,
/// CUUR0000SA0, all items, 1982 to 1984 = 100, retrieved on 28 December 2026. These are not corrected later.
const PRICES: [(i16, f64); 6] =
    [(2017, 245.834), (2018, 252.041), (2019, 256.706), (2020, 259.323), (2021, 274.389), (2022, 296.298)];
/// `CCA3` of the paper.
const NEIGHBOURS: [&str; 3] = ["ARM", "KAZ", "KGZ"];
/// Those of them that had published what they buy when the paper was written.
const IMPORTERS: [&str; 2] = ["ARM", "KGZ"];
/// "On the exporter side, we exclude Austria, France and Malta", page 15.
const LEFT_OUT: [&str; 3] = ["AUT", "FRA", "MLT"];
const PARTS: [(&str, &str, &str, &str); 2] = [
    ("870830", "brakes for cars and their parts", "89 to 110 % in 2017 to 2021", "30 %"),
    ("840999", "parts of diesel engines", "95 %", "17 %"),
];
/// Further goods for which the paper says, on page 17, how much of what Russia lost the three neighbours got more. The rules of
/// the detector were finished before any of them was looked at. It also names cellular phones, 851712, but the edition of
/// 2022 has other codes for them.
const FURTHER: [(&str, &str, &str); 6] = [
    ("691110", "porcelain tableware", "around 55 %"),
    ("844331", "printers that also copy or fax", "around 60 %"),
    ("950629", "equipment for water sports", "more than 80 %"),
    ("847130", "portable computers", "more than 100 %"),
    ("870380", "electric cars", "more than 100 %"),
    ("843351", "combine harvesters", "more than 100 %"),
];
/// How many sellers are named in the table of the yearly data.
const SELLERS: usize = 12;

/// A number of the paper, and the same from what the statistics say today.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Beside {
    pub what: String,
    pub paper: String,
    pub page: u32,
    pub here: Maybe<String>,
}

/// In how many pairs of a seller and a buyer freight cannot explain the difference between their reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Counted {
    pub judged: Period,
    /// How many could be compared.
    pub pairs: u32,
    /// How many have an alert that is at least weak, moderate, and strong.
    pub gaps: [u32; 3],
}

/// Goods that one side says it has sent and the other does not see arrive.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Parts {
    pub hs_code: Hs6,
    pub what: String,
    pub counted: Counted,
    /// The same pairs in the same months a year earlier, when nobody had a reason to hide anything.
    pub year_before: Counted,
    /// The pairs behind `counted`, the strongest first.
    pub gaps: Vec<EvasionAlert>,
}

/// A further good of the paper, of which only the first leg is looked at.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Further {
    pub hs_code: Hs6,
    /// How much of what Russia lost the three neighbours got more. Here without the United Kingdom.
    pub share: Beside,
    pub first_leg: Maybe<FirstLeg>,
    /// The member of the EU whose sales to the three neighbours rose the most.
    pub rose_most: Maybe<Country>,
}

/// Who got more from the member of the EU whose sales to Russia fell the most.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstLeg {
    pub seller: Country,
    /// Its sales to Russia, a month.
    pub direct: BeforeAfter,
    /// All third countries that were put to the test.
    pub tested: u32,
    /// Those that pass every check about the first leg, the largest rise first.
    pub passed: Vec<Country>,
    /// How many would pass where nothing has happened.
    pub by_chance: Maybe<f64>,
}

/// Who sold these cars to Russia, by the yearly data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seller {
    pub country: Country,
    /// One for each of [`Roundabout::years`].
    pub usd: Vec<Maybe<f64>>,
    /// Whether it has published at least half of the judged months. If not, a search by months cannot see what it sends on.
    pub has_months: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Roundabout {
    /// Cars from Germany to Russia, with no hint through whom they could go.
    pub cars: Search,
    pub beside: Vec<Beside>,
    pub parts: Vec<Parts>,
    pub further: Vec<Further>,
    pub years: Vec<i16>,
    /// The largest first, by the last year.
    pub sellers: Vec<Seller>,
    /// Every answer that was used.
    pub sources: Vec<Provenance>,
}

fn c(iso3: &str) -> Country {
    iso3.parse().expect("a country")
}

fn all_of(iso3: &[&str]) -> Vec<Country> {
    iso3.iter().map(|x| c(x)).collect()
}

/// The EU of today and the United Kingdom, as in the paper.
fn sellers() -> impl Iterator<Item = Country> {
    Country::all().filter(|x| is_member(*x) || *x == c("GBR"))
}

/// The same months of another year.
fn moved(p: Period, year: i16) -> Period {
    let by = i32::from(year - p.first().year()) * 12;
    let month = |m: Month| m.plus(by).expect("a year of our time");
    Period::new(month(p.first()), month(p.last())).expect("as long as before")
}

/// The twelve months before.
fn year_to(p: Period) -> Period {
    let month = |n: i32| p.first().plus(n).expect("a year of our time");
    Period::new(month(-12), month(-1)).expect("twelve months")
}

/// What was traded between two groups of countries in all these months. Unknown if anything of it is.
fn sum(table: &Table, from: &[Country], to: &[Country], seen_by: Side, months: Period) -> Maybe<f64> {
    let mut total = 0.0;
    for a in from {
        for b in to {
            for m in table.flow(*a, *b, seen_by, months).months {
                match m.usd {
                    Maybe::Known(v) => total += v,
                    unknown => return unknown,
                }
            }
        }
    }
    Maybe::Known(total)
}

/// What these sellers sold in the judged months of 2017 to 2021, in the mean, and in dollars of 2022, as in the paper.
fn usual(table: &Table, from: &[Country], to: &[Country], judged: Period) -> Maybe<f64> {
    let (last, before) = PRICES.split_last().expect("six years");
    before.iter().fold(Maybe::Known(0.0), |all, (year, price)| {
        let then = sum(table, from, to, Side::Exporter, moved(judged, *year));
        both(all, then, |a, b| a + b * last.1 / price / before.len() as f64)
    })
}

/// How much more these sellers sold to the three neighbours than before, as a share of what they sold less to Russia.
fn made_up(table: &Table, from: &[Country], judged: Period) -> Maybe<f64> {
    let rise = |to: &[Country]| {
        both(sum(table, from, to, Side::Exporter, judged), usual(table, from, to, judged), |now, before| now - before)
    };
    match both(rise(&all_of(&NEIGHBOURS)), rise(&[c("RUS")]), |more, fall| (more, -fall)) {
        Maybe::Known((more, less)) if less > 0.0 => Maybe::Known(more / less),
        Maybe::Known(_) => Maybe::unknown("Russia did not get less"),
        Maybe::Unknown(why) => Maybe::Unknown(why),
    }
}

fn both<T>(a: Maybe<f64>, b: Maybe<f64>, f: impl FnOnce(f64, f64) -> T) -> Maybe<T> {
    match (a, b) {
        (Maybe::Known(a), Maybe::Known(b)) => Maybe::Known(f(a, b)),
        (Maybe::Unknown(why), _) | (_, Maybe::Unknown(why)) => Maybe::Unknown(why),
    }
}

/// What the case is made from.
struct Work<'a> {
    fetch: &'a dyn Fetch,
    comtrade: Comtrade<'a>,
    rates: Rates,
    tell: &'a dyn Fn(&str),
}

impl Work<'_> {
    /// What the members of the EU sold to these countries.
    fn members(&self, good: Hs6, to: &[Country]) -> Result<Table, Stop> {
        let mut table = Table::new(good, HsRevision::Hs2022);
        let members = comext::Question { good, side: Side::Exporter, reporter: None, partners: to.to_vec() };
        table.add_comext(Comext::fetch(self.fetch, &members)?, &self.rates);
        Ok(table)
    }

    /// What the members of the EU sold to these countries, and what these reporters tell about these partners.
    fn table(
        &self,
        good: Hs6,
        to: &[Country],
        months: impl Iterator<Item = Month>,
        question: impl Fn(Month) -> Question,
    ) -> Result<Table, Stop> {
        let mut table = self.members(good, to)?;
        let mut answers = Vec::new();
        for month in months {
            (self.tell)(&format!("{good} in {month}"));
            answers.extend(self.comtrade.answers(&question(month))?);
        }
        table.add_comtrade(answers, self.comtrade.releases()?);
        Ok(table)
    }

    /// What the EU and the United Kingdom sold to three neighbours of Russia and to Russia itself.
    fn cars(&self, good: Hs6, judged: Period) -> Result<(Vec<Beside>, Vec<Provenance>), Stop> {
        let (neighbours, russia) = (all_of(&NEIGHBOURS), vec![c("RUS")]);
        let to: Vec<Country> = neighbours.iter().chain(&russia).copied().collect();
        let months = (2017..=2022).flat_map(|y| moved(judged, y).months());
        let table = self.table(good, &to, months, |month| Question {
            side: Some(Side::Exporter),
            ..ask(month, good, &[c("GBR")], &to)
        })?;
        let from: Vec<Country> = sellers().collect();
        let year = |to: &[Country], y: i16| sum(&table, &from, to, Side::Exporter, moved(judged, y));
        let beside = |what: &str, paper: &str, here: Maybe<String>| Beside {
            what: what.into(),
            paper: paper.into(),
            page: 17,
            here,
        };
        let who = "from the EU and the United Kingdom";
        Ok((
            vec![
                beside(
                    &format!("Such cars {who} to Armenia, Kazakhstan and Kyrgyzstan, May to December 2022"),
                    "286 million USD",
                    year(&neighbours, 2022).map(usd),
                ),
                beside(
                    "The same months of 2017 to 2021, in the mean and in dollars of 2022",
                    "less than 20 million USD",
                    usual(&table, &from, &neighbours, judged).map(usd),
                ),
                beside(
                    &format!("How much less went {who} to Russia than in the mean of these years"),
                    "424 million USD",
                    both(usual(&table, &from, &russia, judged), year(&russia, 2022), |before, now| usd(before - now)),
                ),
                beside(
                    "How much of what Russia lost these three got more",
                    "more than 60 %",
                    made_up(&table, &from, judged).map(percent),
                ),
            ],
            table.sources(),
        ))
    }

    fn parts(
        &self,
        (good, what, before, now): (&str, &str, &str, &str),
    ) -> Result<(Parts, [Beside; 2], Vec<Provenance>), Stop> {
        let good: Hs6 = good.parse()?;
        let importers = all_of(&IMPORTERS);
        let judged: Period = "2022-03..2022-12".parse()?;
        let from: Vec<Country> = sellers().collect();
        let reporters: Vec<Country> = importers.iter().copied().chain([c("GBR")]).collect();
        let partners: Vec<Country> = from.iter().chain(&importers).copied().collect();
        let earlier = moved(judged, 2021);
        let months = year_to(earlier).months().chain(year_to(judged).months()).chain(judged.months());
        // Every month once: the two spans overlap.
        let months: BTreeSet<Month> = months.collect();
        let mut table =
            self.table(good, &importers, months.into_iter(), |month| ask(month, good, &reporters, &partners))?;
        let world = Question {
            side: Some(Side::Importer),
            ..Question::with(When::Month(judged.first()), good, [comtrade::WORLD])
        };
        table.add_comtrade(self.comtrade.answers(&world)?, self.comtrade.releases()?);
        let compare = |judged: Period| -> Result<(Counted, Vec<EvasionAlert>), Stop> {
            let baseline = year_to(judged);
            let (mut pairs, mut gaps) = (0, Vec::new());
            for a in &from {
                for b in &importers {
                    let d = discrepancy(&table, *a, *b, baseline, judged).map_err(Stop::Unknown)?;
                    pairs += u32::from(d.gap_usd.known().is_some());
                    gaps.extend(d.alert);
                }
            }
            let size = |a: &EvasionAlert| a.mirror_gap_usd.known().map_or(0.0, |g| g.central);
            gaps.sort_by(|a, b| b.strength.cmp(&a.strength).then(size(b).total_cmp(&size(a))));
            for g in &mut gaps {
                g.tested = pairs;
                g.expected_by_chance = chance::gaps(pairs as usize, judged).map(|by| by[g.strength as usize]);
            }
            let by = [Strength::Weak, Strength::Moderate, Strength::Strong]
                .map(|s| gaps.iter().filter(|g| g.strength >= s).count() as u32);
            Ok((Counted { judged, pairs, gaps: by }, gaps))
        };
        let (counted, gaps) = compare(judged)?;
        let (year_before, _) = compare(earlier)?;
        let compared: Vec<Country> = from.iter().copied().filter(|x| !LEFT_OUT.contains(&x.iso3())).collect();
        let arrived = |year: i16| {
            let months = moved(judged, year);
            let part = |side| sum(&table, &compared, &importers, side, months);
            both(part(Side::Importer), part(Side::Exporter), |arrived, sent| percent(arrived / sent))
        };
        let beside = |year: i16, paper: &str| Beside {
            what: format!(
                "{good}, {what}: how much of what the EU and the United Kingdom sent to Armenia and Kyrgyzstan did arrive \
                 there by their own reports, March to December {year}"
            ),
            paper: paper.into(),
            page: 16,
            here: arrived(year),
        };
        let found = Parts { hs_code: good, what: what.into(), counted, year_before, gaps };
        Ok((found, [beside(2021, before), beside(2022, now)], table.sources()))
    }

    fn further(
        &self,
        (good, what, paper): (&str, &str, &str),
        baseline: Period,
        judged: Period,
    ) -> Result<(Further, Vec<Provenance>), Stop> {
        let (good, russia): (Hs6, Country) = (good.parse()?, c("RUS"));
        (self.tell)(&format!("{good}, {what}"));
        let to: Vec<Country> = all_of(&NEIGHBOURS).into_iter().chain([russia]).collect();
        let mut table = self.members(good, &to)?;
        let from: Vec<Country> = Country::all().filter(|x| is_member(*x)).collect();
        let share = Beside {
            what: what.into(),
            paper: paper.into(),
            page: 17,
            here: made_up(&table, &from, judged).map(percent),
        };
        let whole = Period::new(baseline.first(), judged.last()).expect("the baseline comes first");
        // How much more each member sold to some countries, a month.
        let rises = |to: &[Country]| -> Vec<(Country, f64)> {
            let rise = |a: Country, b: Country| {
                Change::of_usd(&table.flow(a, b, Side::Exporter, whole), baseline, judged).ok().map(|c| c.rise())
            };
            from.iter().filter_map(|a| Some((*a, to.iter().map(|b| rise(*a, *b)).sum::<Option<f64>>()?))).collect()
        };
        let most = |all: Vec<(Country, f64)>, sign: f64| {
            let most = all.into_iter().max_by(|a, b| (sign * a.1).total_cmp(&(sign * b.1)));
            most.filter(|(_, rise)| sign * rise > 0.0).map(|(country, _)| country)
        };
        let nobody = || Maybe::unknown("no member of the EU sold more of it to them");
        let rose_most = most(rises(&all_of(&NEIGHBOURS)), 1.0).map_or_else(nobody, Maybe::Known);
        let first_leg = match most(rises(&[russia]), -1.0) {
            None => Maybe::unknown("no member of the EU sold less of it to Russia"),
            Some(seller) => {
                let all = comext::Question::of(seller, Side::Exporter, good);
                table.add_comext(Comext::fetch(self.fetch, &all)?, &self.rates);
                let field = Field::of(&table, seller, russia, Side::Exporter, whole);
                let j = field.judge(baseline, judged).map_err(Stop::Unknown)?;
                let mut passed: Vec<&Finding> =
                    j.findings.iter().filter(|f| !f.checks.first_leg().contains(&Some(false))).collect();
                passed.sort_by(|a, b| b.legs.first.rise().total_cmp(&a.legs.first.rise()));
                Maybe::Known(FirstLeg {
                    seller,
                    direct: BeforeAfter { before: j.direct.before, after: j.direct.after },
                    tested: (j.tested + j.without_trade) as u32,
                    passed: passed.into_iter().map(|f| f.country).collect(),
                    by_chance: chance::expected(j.tested, j.without_trade, baseline, judged, Side::Exporter)
                        .map(|by| by.moderate),
                })
            }
        };
        Ok((Further { hs_code: good, share, first_leg, rose_most }, table.sources()))
    }

    /// Who sold the cars to Russia in whole years, by the reports of the sellers.
    fn years(&self, good: Hs6, years: &[i16], judged: Period) -> Result<(Vec<Seller>, Vec<Provenance>), Stop> {
        let russia = number(c("RUS")).expect("Russia has a number");
        let mut sold: BTreeMap<Country, Vec<Maybe<f64>>> = BTreeMap::new();
        let mut sources = Vec::new();
        for (i, year) in years.iter().enumerate() {
            (self.tell)(&format!("{good} in the whole of {year}"));
            let q = Question { side: Some(Side::Exporter), ..Question::with(When::Year(*year), good, [russia]) };
            for a in self.comtrade.answers(&q)? {
                for r in &a.rows {
                    let Some(seller) = country(r.reporter) else { continue };
                    let nothing = || Maybe::unknown(format!("{seller} shows nothing in the yearly data"));
                    let all = sold.entry(seller).or_insert_with(|| years.iter().map(|_| nothing()).collect());
                    all[i] = Maybe::Known(all[i].known().copied().unwrap_or(0.0) + r.usd);
                }
                sources.push(a.provenance.clone());
            }
        }
        let releases = self.comtrade.releases()?;
        let has_months = |x: Country| {
            is_member(x)
                || number(x).is_some_and(|n| {
                    2 * judged.months().filter(|m| releases.of(n, *m).is_some()).count() >= judged.len()
                })
        };
        let mut all: Vec<Seller> =
            sold.into_iter().map(|(country, usd)| Seller { country, usd, has_months: has_months(country) }).collect();
        let last = |s: &Seller| s.usd.last().and_then(|v| v.known().copied()).unwrap_or(0.0);
        all.sort_by(|a, b| last(b).total_cmp(&last(a)));
        Ok((all, sources))
    }
}

fn ask(month: Month, good: Hs6, reporters: &[Country], partners: &[Country]) -> Question {
    let numbers = |of: &[Country]| of.iter().filter_map(|x| number(*x)).collect::<BTreeSet<u16>>();
    Question { when: When::Month(month), good, side: None, reporters: numbers(reporters), partners: numbers(partners) }
}

/// Does all of it. The first time these are some 160 questions to UN Comtrade, which take it an hour. `tell` hears what comes
/// next.
pub fn roundabout(store: &Store, fetch: &dyn Fetch, tell: &dyn Fn(&str)) -> Result<Roundabout, Failure> {
    let good: Hs6 = CARS.parse()?;
    let judged: Period = JUDGED.parse()?;
    let case = Case {
        shock_id: None,
        good,
        revision: HsRevision::Hs2022,
        origin: c("DEU"),
        destination: c("RUS"),
        likely: vec![],
        since: SINCE.parse().map_err(|_| "no day")?,
        period: Some(judged),
    };
    tell("cars from Germany to Russia, and all countries in between");
    let cars = Trace::new(store, fetch)?.search(&case)?;
    let work = Work {
        fetch,
        comtrade: Comtrade::new(store, fetch)?,
        rates: Rates::fetch(fetch).map_err(Failure::from)?,
        tell,
    };
    let mut sources = cars.sources.clone();
    let (mut beside, used) = work.cars(good, judged)?;
    sources.extend(used);
    let mut parts = Vec::new();
    for p in PARTS {
        let (found, numbers, used) = work.parts(p)?;
        parts.push(found);
        beside.extend(numbers);
        sources.extend(used);
    }
    let mut further = Vec::new();
    for good in FURTHER {
        let (found, used) = work.further(good, cars.baseline, judged)?;
        further.push(found);
        sources.extend(used);
    }
    let years = vec![2021, 2022, 2023];
    let (sellers, used) = work.years(good, &years, judged)?;
    sources.extend(used);
    sources.sort_by(|a, b| (&a.url, a.fetched_at).cmp(&(&b.url, b.fetched_at)));
    sources.dedup();
    Ok(Roundabout { cars, beside, parts, further, years, sellers, sources })
}

fn tick(m: &Maybe<String>) -> String {
    m.known().cloned().unwrap_or_else(|| "not known".into())
}

fn row(out: &mut String, cells: &[String]) {
    let clean: Vec<String> = cells.iter().map(|c| c.replace('|', "/").replace('\n', " ")).collect();
    let _ = writeln!(out, "| {} |", clean.join(" | "));
}

fn table(head: &[&str], right: &[usize]) -> String {
    let mut out = String::new();
    row(&mut out, &head.iter().map(|h| h.to_string()).collect::<Vec<_>>());
    let rule: Vec<&str> = (0..head.len()).map(|i| if right.contains(&i) { "---:" } else { "---" }).collect();
    let _ = writeln!(out, "| {} |", rule.join(" | "));
    out
}

/// One of the series of an alert, a month before and after.
fn change(a: &EvasionAlert, series: usize) -> Result<Change, String> {
    Change::of_usd(&a.basis.series[series], a.basis.baseline, a.basis.judged)
}

/// What the seller has reported in the judged months that the buyer has published too.
fn sent_in_common(gap: &EvasionAlert) -> Option<f64> {
    let [sent, arrived] = &gap.basis.series[..] else { return None };
    let freight = *gap.basis.freight.known()?;
    let m = Mirror::of(sent, arrived, gap.basis.baseline, gap.basis.judged, freight).ok()?;
    Some(m.pairs.iter().map(|p| p.sent).sum())
}

fn has_passed(a: &EvasionAlert, check: &str) -> bool {
    a.checks.iter().any(|c| c.name == check && c.passed == Maybe::Known(true))
}

/// What the third country sent on, by its own report, or by the one of the destination.
fn onward(a: &EvasionAlert) -> Result<Change, String> {
    change(a, 2).or_else(|_| change(a, 3))
}

impl Roundabout {
    fn surges(&self) -> impl Iterator<Item = (&EvasionAlert, Country)> {
        let surges = self.cars.alerts.iter().filter(|a| a.kind == AlertKind::IntermediarySurge);
        surges.filter_map(|a| Some((a, a.intermediary_country?)))
    }

    /// All of it as a page for people.
    pub fn markdown(&self) -> String {
        let s = &self.cars;
        let mut out = String::new();
        let mut say = |text: &str| {
            let _ = writeln!(out, "{text}\n");
        };
        say("# Around the sanctions: cars and parts for Russia in 2022");
        say(&format!(
            "On 16 March 2022 the European Union banned the sale of cars worth more than 50,000 euros to Russia ([Regulation \
             (EU) 2022/428](https://eur-lex.europa.eu/eli/reg/2022/428/oj/eng)). Three economists have described what became \
             of the trade: {PAPER}. Dragonfly does it again here from the sources, and the two results stand side by side."
        ));
        say(&format!(
            "The program was given the good that the paper names ({}, cars with a petrol engine of more than 3,000 cubic \
             centimetres), Germany, Russia, the day, and the months that the paper looks at, May to December. It was not told \
             where to look.",
            s.hs_code
        ));
        say(NO_PROOF);
        say("## What it found");
        let passed: Vec<Country> =
            self.surges().filter(|(a, _)| a.strength >= Strength::Moderate).map(|(_, country)| country).collect();
        let (named, missed): (Vec<Country>, Vec<Country>) =
            all_of(&NEIGHBOURS).into_iter().partition(|x| passed.contains(x));
        let names = |of: &[Country]| list(&of.iter().map(|x| x.name()).collect::<Vec<_>>(), usize::MAX);
        say(&format!(
            "{} of {} third countries got a strong or moderate alert{}. {}",
            passed.len(),
            s.tested + s.without_trade,
            if passed.is_empty() { String::new() } else { format!(": {}", names(&passed)) },
            match (named.is_empty(), missed.is_empty()) {
                (_, true) => format!("The three that the paper looks at, {}, are among them.", names(&named)),
                (false, false) => format!(
                    "Of the three that the paper looks at, {} {} among them, and {} not.",
                    names(&named),
                    if named.len() == 1 { "is" } else { "are" },
                    names(&missed)
                ),
                (true, false) => format!("The three that the paper looks at, {}, are not among them.", names(&missed)),
            }
        ));
        say(&format!(
            "Before the measure Germany sold such cars for {} a month to Russia. From {} to {} it was {} a month. In these \
             months unusually many of them went to other countries:",
            usd(s.direct.before_usd),
            s.judged.first(),
            s.judged.last(),
            usd(s.direct.after_usd)
        ));
        let mut t = table(
            &[
                "Country",
                "Alert",
                "From Germany, a month",
                "Deviations",
                "Reported on to Russia, a month",
                "Share of the loss",
                "Seen since",
            ],
            &[2, 3, 4, 5, 6],
        );
        for (a, country) in self.surges() {
            let went = |c: Result<Change, String>| {
                c.map_or_else(|_| "not known".into(), |c| format!("{} to {}", usd(c.before), usd(c.after)))
            };
            row(
                &mut t,
                &[
                    country.name().to_string(),
                    format!("{:?}", a.strength).to_lowercase(),
                    went(change(a, 1)),
                    a.z_score_vs_baseline.known().map_or_else(|| "new".into(), |z| format!("{z:.1}")),
                    went(onward(a)),
                    a.rerouting_absorption_ratio.known().map_or_else(|| "not known".into(), |r| percent(*r)),
                    a.first_seen.known().map_or_else(|| "not steady".into(), Month::to_string),
                ],
            );
        }
        say(t.trim_end());
        say(
            "A strong alert has passed every check, and the goods can be seen on both legs of the way. For a moderate one it \
             is not known what was sent on. A weak one has failed a check. The checks are explained in [trade.md](trade.md). \
             What went on to Russia is what these countries report to UN Comtrade. The share of the loss counts no more than \
             that; where nothing at all was reported, it counts everything that a country got more. “Seen since” is the first \
             month whose numbers were enough to find the country, and to find it again with every month that followed. Such \
             numbers come out two to four months later.",
        );
        let chance = s.by_chance.known().map_or_else(
            || "How many of them chance alone would give is not known.".to_string(),
            |c| {
                format!(
                    "Where nothing has happened, a search like this one flags {:.1} countries in the mean, and {:.2} of them \
                     pass every check about the first leg ([calibration.md](calibration.md)).",
                    c.flagged, c.moderate
                )
            },
        );
        say(&format!(
            "{} were put to the test, and {} got nothing in the year before. {chance}",
            count(s.tested as usize, "country", "countries"),
            count(s.without_trade as usize, "more country", "more countries")
        ));
        if let (Some(r), Some(range)) = (s.rerouting_absorption_ratio.known(), s.absorption_range.known()) {
            say(&format!(
                "Taken together, the countries with a moderate or strong alert make up for {} of what Germany no longer sold \
                 to Russia. The range goes from {}, which both legs show for certain, to {}, if everything above the \
                 threshold went on to Russia.",
                percent(*r),
                percent(range.low),
                percent(range.high)
            ));
        }
        say("## Beside the paper");
        let mut t = table(&["", "Paper", "Page", "Here"], &[1, 2, 3]);
        for b in &self.beside {
            row(&mut t, &[b.what.clone(), b.paper.clone(), b.page.to_string(), tick(&b.here)]);
        }
        say(t.trim_end());
        say(
            "The numbers cannot be the same to the digit. The paper took everything from UN Comtrade as it was in 2023. Here \
             the members of the EU come from Eurostat, with all corrections since then. Older dollars are made larger by the \
             inflation in the United States since, as in the paper, which does not say of which month its dollars are. For \
             the parts Austria, France and Malta are left out, as in the paper.",
        );
        say("## Parts that did not arrive");
        for p in &self.parts {
            let (now, before) = (p.counted, p.year_before);
            say(&format!(
                "{} ({}), from the EU and the United Kingdom to Armenia and Kyrgyzstan, {} to {}: {} could be compared. In {} \
                 of them freight cannot explain the difference for three months in a row, and {} pass every check that could \
                 be made.{} In the same months of the year before it was {} of {}, and {} passed.",
                p.hs_code,
                p.what,
                now.judged.first(),
                now.judged.last(),
                count(now.pairs as usize, "pair of countries", "pairs of countries"),
                now.gaps[0],
                now.gaps[1],
                chance::gaps(now.pairs as usize, now.judged).known().map_or_else(String::new, |c| format!(
                    " Among as many pairs of members of the EU, at dates where nothing is known to have happened, it would be \
                     {:.0} and {:.1}.",
                    c[0], c[1]
                )),
                before.gaps[0],
                before.pairs,
                before.gaps[1],
            ));
            let passed: Vec<&EvasionAlert> = p.gaps.iter().filter(|g| g.strength >= Strength::Moderate).collect();
            if passed.is_empty() {
                continue;
            }
            let mut t = table(
                &["From", "To", "Alert", "Sent", "Did not arrive", "Range", "Deviations from the usual gap"],
                &[3, 4, 5, 6],
            );
            for g in passed {
                let gap = g.mirror_gap_usd.known();
                row(
                    &mut t,
                    &[
                        g.origin.name().into(),
                        g.destination.name().into(),
                        format!("{:?}", g.strength).to_lowercase(),
                        sent_in_common(g).map_or_else(|| "not known".into(), usd),
                        gap.map_or_else(|| "not known".into(), |r| usd(r.central)),
                        gap.map_or_else(|| "not known".into(), |r| format!("{} to {}", usd(r.low), usd(r.high))),
                        match g.z_score_vs_baseline.known() {
                            Some(z) => format!("{z:.1}"),
                            // It never moved, so there is no deviation to count in, but it has moved now.
                            None if has_passed(g, "unusual") => "the same all year before".into(),
                            None => "not known".into(),
                        },
                    ],
                );
            }
            say(t.trim_end());
        }
        say(
            "The deviations are not known where the two had traded in fewer than six months of the year before. A single pair \
             says less than the sums in the table above, because importers go by the country of origin: brakes that were made \
             in Germany and sent by a dealer in Latvia arrive as German ones, and seem to be missing under Latvia. And goods \
             that only pass through Armenia or Kyrgyzstan do not count as imports there at all.",
        );
        self.not_seen_before(&mut say);
        self.missed(&mut say);
        say("## From nothing");
        say(&format!(
            "`dragonfly example FOLDER` fetches all of it, without a key, and writes this page. From the sources of the program \
             the same is done by `cargo run --release -p dragonfly-trace --example roundabout -- FOLDER`. It takes an hour the \
             first time, because UN Comtrade needs about twenty seconds for each answer; what is in FOLDER is not asked for \
             again. {} were used. Their addresses are in [roundabout.csv](roundabout.csv) with their hashes. The statistics are corrected all the time, so an answer that \
             differs from the one listed there has been changed by its publisher.",
            count(self.sources.iter().map(|p| &p.url).collect::<BTreeSet<_>>().len(), "answer", "answers")
        ));
        say(
            "Sources: UN Comtrade. Eurostat, Comext (DS-045409), (c) European Union, CC BY 4.0. ECB statistics, exchange \
             rates. U.S. Bureau of Labor Statistics, consumer prices (CUUR0000SA0), retrieved on 28 December 2026: BLS.gov \
             cannot vouch for the data or analyses derived from these data after the data have been retrieved from BLS.gov.",
        );
        out.truncate(out.trim_end().len());
        out.push('\n');
        out
    }

    /// The first leg of goods on which no rule was tried while it was written.
    fn not_seen_before(&self, say: &mut dyn FnMut(&str)) {
        say("## Goods that it had not seen before");
        say(&format!(
            "The rules of the detector were finished with the cars in view, so the cars prove little about them. The paper names \
             more goods, and says how much of what Russia lost the three neighbours got more. These {} were looked at when the \
             rules were finished, and no rule was changed for them. Only the first leg is judged, by Eurostat alone: who got \
             more from the member of the EU whose sales to Russia fell the most?",
            self.further.len()
        ));
        let mut t = table(
            &[
                "Good",
                "Share of the loss that the three got: paper, page 17",
                "Here, without the United Kingdom",
                "Seller",
                "Its sales to Russia, a month",
                "Passed every check of the first leg",
                "Largest rise to the three",
            ],
            &[1, 2, 4],
        );
        let names = |of: &[Country]| list(&of.iter().map(|x| x.name()).collect::<Vec<_>>(), usize::MAX);
        let mut found = Vec::new();
        for f in &self.further {
            let mut cells =
                vec![format!("{}, {}", f.hs_code, f.share.what), f.share.paper.clone(), tick(&f.share.here)];
            match &f.first_leg {
                Maybe::Known(l) => {
                    cells.push(l.seller.name().into());
                    cells.push(format!("{} to {}", usd(l.direct.before), usd(l.direct.after)));
                    cells.push(if l.passed.is_empty() { "nobody".into() } else { names(&l.passed) });
                    found.push(l);
                }
                Maybe::Unknown(why) => {
                    cells.extend(["not known", "not known", why.unknown.as_str()].map(String::from));
                }
            }
            cells.push(f.rose_most.known().map_or_else(|| "none".into(), |x| format!("from {}", x.name())));
            row(&mut t, &cells);
        }
        say(t.trim_end());
        let near = all_of(&NEIGHBOURS);
        let with = |least: usize| {
            found.iter().filter(|l| near.iter().filter(|x| l.passed.contains(x)).count() >= least).count()
        };
        let elsewhere = self.further.iter().filter(|f| match (f.first_leg.known(), f.rose_most.known()) {
            (Some(l), Some(from)) => l.seller != *from,
            _ => false,
        });
        let elsewhere = elsewhere.count();
        let by_chance: Option<f64> = found.iter().map(|l| l.by_chance.known().copied()).sum();
        say(&format!(
            "{}, {} and {} are all three among them in {} of {}, and at least one of them in {}.{} The paper also names \
             cellular phones. They have had other codes since 2022, so their months cannot be compared.\n\nThe EU is one market, \
             and a way around can begin in another member than the one that has lost the most. In {} the largest rise to the \
             three came from another one. A search looks at one seller, and misses that.",
            near[0].name(),
            near[1].name(),
            near[2].name(),
            with(near.len()),
            count(found.len(), "good", "goods"),
            with(1),
            by_chance.filter(|_| !found.is_empty()).map_or_else(String::new, |n| format!(
                " In all these searches together {} passed. Where nothing has happened, it would be {n:.1}.",
                count(found.iter().map(|l| l.passed.len()).sum(), "country", "countries"),
            )),
            count(elsewhere, "good", "goods")
        ));
    }

    /// What the search cannot see, with the numbers that show it.
    fn missed(&self, say: &mut dyn FnMut(&str)) {
        let s = &self.cars;
        say("## What it does not see");
        let unknown = |published: bool| -> Vec<&str> {
            let all = self.surges().filter(|(a, _)| {
                onward(a).is_ok() == published
                    && a.checks.iter().any(|c| c.name == "second_leg" && c.passed.known().is_none())
            });
            all.map(|(_, c)| c.name()).collect()
        };
        // Whose report is known and says nothing: that is so only where nothing has to be declared.
        let (silent, open) = (unknown(false), unknown(true));
        if !silent.is_empty() {
            say(&format!(
                "- What {} sent on is not known: too few of these months were published. Russia has published nothing from \
                 January 2022 on, so that nobody else can tell either.",
                list(&silent, 8),
            ));
        }
        if !open.is_empty() {
            say(&format!(
                "- {} {} little that went on to Russia. But goods cross the borders inside the Eurasian Economic Union \
                 without a customs declaration (Article 25 of [its \
                 treaty](https://www.un.org/en/ga/sixth/70/docs/treaty_on_eeu.pdf)), so this does not show that they \
                 stayed. The program did not know this rule when it first saw this case, and gave a weak alert. The rule \
                 stands in the treaty, but one that was written after looking at a case proves nothing about it.",
                list(&open, 8),
                if open.len() == 1 { "reports" } else { "report" }
            ));
        }
        let hides = |u: &Unseen| format!("{} up to {}", u.country.name(), usd(u.up_to_usd));
        let largest: Vec<String> = s.unseen.iter().take(3).map(hides).collect();
        if !largest.is_empty() {
            say(&format!(
                "- Where the trade in these cars always goes up and down by a lot, a rise is not seen: {} a month. The direct \
                 trade had lost {}.",
                list(&largest, 3),
                usd(s.direct.before_usd - s.direct.after_usd)
            ));
        }
        say(
            "- It looks for goods of one origin. Cars that others sold to Russia are not in the table above. The yearly data, \
             which more countries deliver, show them:",
        );
        let mut head = vec!["Sold these cars to Russia"];
        let years: Vec<String> = self.years.iter().map(i16::to_string).collect();
        head.extend(years.iter().map(String::as_str));
        head.push("Publishes months");
        let right: Vec<usize> = (1..=years.len()).collect();
        let mut t = table(&head, &right);
        for x in self.sellers.iter().take(SELLERS) {
            let mut cells = vec![x.country.name().to_string()];
            cells.extend(x.usd.iter().map(|v| tick(&v.clone().map(usd))));
            cells.push(if x.has_months { "yes" } else { "no" }.into());
            row(&mut t, &cells);
        }
        say(t.trim_end());
        say("- A good that crosses the border under another code, or as a part of something else, is not found here.");
    }

    /// Address, hash and size of every answer. UN Comtrade writes into each answer how long it took, so that no two are
    /// alike: there the hash is the one of its records, from the first `[` to the last `]`.
    pub fn answers(&self, store: &Store) -> Result<String, Failure> {
        let mut lines: Vec<String> = Vec::new();
        for p in &self.sources {
            let d = store.document_from(&p.sha256, &p.url)?;
            let d = d.ok_or_else(|| Failure(format!("{} is no longer in the store", p.url)))?;
            let whole = d.bytes(p.bytes)?;
            let part = if p.source == comtrade::SOURCE { comtrade::records(&whole) } else { None };
            let (what, bytes) = part.map_or(("answer", &whole[..]), |part| ("records", part));
            lines.push(format!("{},{what},{},\"{}\"\n", ContentHash::of(bytes), bytes.len(), p.url));
        }
        // Asked twice, and answered the same.
        lines.dedup();
        Ok(format!("sha256,hash_of,bytes,url\n{}", lines.concat()))
    }
}
