//! Everything that was gathered about the trade in one good, whoever published it, and the question that decides over right
//! and wrong here: is there no trade, or does nobody know?

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dragonfly_core::{
    Country, Hs6, HsRevision, InEdition, Maybe, Month, Period, Provenance, Side, TradeMonth, TradeSeries, Valuation,
};

use crate::comext::{self, Comext, Missing, is_member};
use crate::comtrade::{self, Answer, Releases, When};
use crate::rates::Rates;
use crate::say;

/// Which country a number of UN Comtrade means. `None` for the world, groups, and areas that are not named.
pub(crate) fn country(number: u16) -> Option<Country> {
    Country::from_comtrade(number).or_else(|| Country::from_m49(number))
}

/// What one country says about one partner in one month.
#[derive(Clone, Debug, PartialEq)]
struct Cell {
    revision: HsRevision,
    usd: f64,
    usd_fob: Option<f64>,
    kg: Option<f64>,
    kg_estimated: bool,
    valuation: Valuation,
}

type Key = (Month, Side, Country, Country);

/// All reports about one good.
#[derive(Clone, Debug)]
pub struct Table {
    good: Hs6,
    revision: HsRevision,
    /// By month, side, reporter and partner.
    cells: BTreeMap<Key, Cell>,
    /// What was asked about a month and when, the last question last.
    asked: BTreeMap<Month, Vec<Rc<Answer>>>,
    /// Reporters whose partners do not add up to their own total.
    broken: BTreeSet<(Month, Side, Country)>,
    /// Reporters that were asked about all partners and show no trade in the good with anybody.
    silent: BTreeSet<(Month, Side, Country)>,
    /// Imports from the whole world, with and without freight.
    world: BTreeMap<(Month, Country), (f64, f64)>,
    /// Dollars under areas that are not named.
    elsewhere: BTreeMap<(Month, Side, Country), f64>,
    releases: Option<Rc<Releases>>,
    /// Answers about whole years.
    years: Vec<Rc<Answer>>,
    comext: Vec<Comext>,
    rates: Option<Rates>,
    sources: Vec<Provenance>,
}

impl Table {
    /// `revision` is the edition of the Harmonized System in which the code of the good is meant.
    pub fn new(good: Hs6, revision: HsRevision) -> Table {
        Table {
            good,
            revision,
            cells: BTreeMap::new(),
            asked: BTreeMap::new(),
            broken: BTreeSet::new(),
            silent: BTreeSet::new(),
            world: BTreeMap::new(),
            elsewhere: BTreeMap::new(),
            releases: None,
            years: vec![],
            comext: vec![],
            rates: None,
            sources: vec![],
        }
    }

    pub fn good(&self) -> Hs6 {
        self.good
    }

    pub fn revision(&self) -> HsRevision {
        self.revision
    }

    /// Every document that was read, each once, by address.
    pub fn sources(&self) -> Vec<Provenance> {
        let mut all = self.sources.clone();
        all.sort_by(|a, b| (&a.url, a.fetched_at).cmp(&(&b.url, b.fetched_at)));
        all.dedup();
        all
    }

    /// Answers of UN Comtrade with the list of what is published. If two of them tell the same, the later one counts.
    pub fn add_comtrade(&mut self, answers: impl IntoIterator<Item = Rc<Answer>>, releases: Rc<Releases>) {
        let mut answers: Vec<_> = answers.into_iter().filter(|a| a.question.good == self.good).collect();
        answers.sort_by(|a, b| {
            (a.provenance.fetched_at, &a.provenance.url).cmp(&(b.provenance.fetched_at, &b.provenance.url))
        });
        answers.dedup_by(|a, b| a.provenance == b.provenance);
        self.sources.push(releases.provenance.clone());
        self.releases = Some(releases);
        for a in answers {
            self.sources.push(a.provenance.clone());
            match a.question.when {
                When::Month(month) => {
                    self.add_answer(month, &a);
                    self.asked.entry(month).or_default().push(a);
                }
                When::Year(_) => self.years.push(a),
            }
        }
    }

    /// What the yearly data say, which are another set than the months.
    pub fn year(&self, reporter: Country, side: Side, partner: Country, year: i16) -> Maybe<f64> {
        let asked = number(reporter).zip(number(partner));
        let of_year = |a: &&Rc<Answer>| {
            a.question.when == When::Year(year) && asked.is_some_and(|(r, p)| a.question.asks(r, side, p))
        };
        let Some(answer) = self.years.iter().rev().find(of_year) else {
            return Maybe::unknown(format!("nobody has asked for {year}"));
        };
        let mine = |r: &&comtrade::Row| {
            r.side == side && country(r.reporter) == Some(reporter) && country(r.partner) == Some(partner)
        };
        let rows: Vec<_> = answer.rows.iter().filter(mine).collect();
        // The yearly data have no list of what is published here, so nothing may also mean that it is not there yet.
        let Some(first) = rows.first() else {
            return Maybe::unknown(format!(
                "{reporter} shows nothing in the yearly data: no trade, or no report for {year}"
            ));
        };
        match self.good.in_edition(self.revision, first.revision) {
            InEdition::Same => Maybe::Known(rows.iter().map(|r| r.usd).sum()),
            _ => Maybe::unknown(format!(
                "{reporter} reported {year} in {}, where the code means something else",
                first.revision
            )),
        }
    }

    fn add_answer(&mut self, month: Month, a: &Answer) {
        let asks = |side: Side, reporter: Country, partner: Option<Country>| {
            let partner = partner.map_or(Some(comtrade::WORLD), number);
            number(reporter).zip(partner).is_some_and(|(r, p)| a.question.asks(r, side, p))
        };
        // What is no longer reported must not stay from an older answer.
        self.cells.retain(|&(m, side, r, p), _| m != month || !asks(side, r, Some(p)));
        self.elsewhere.retain(|&(m, side, r), _| m != month || !asks(side, r, None));
        self.broken.retain(|&(m, side, r)| m != month || !asks(side, r, None));
        self.silent.retain(|&(m, side, r)| m != month || !asks(side, r, None));
        let mut sums: BTreeMap<(Side, Country), (f64, Option<f64>)> = BTreeMap::new();
        for row in &a.rows {
            let Some(reporter) = country(row.reporter) else { continue };
            let sum = sums.entry((row.side, reporter)).or_default();
            if row.partner == comtrade::WORLD {
                sum.1 = Some(row.usd);
                if let Some(fob) = row.usd_fob {
                    self.world.insert((month, reporter), (row.usd, fob));
                }
                continue;
            }
            sum.0 += row.usd;
            let Some(partner) = country(row.partner) else {
                *self.elsewhere.entry((month, row.side, reporter)).or_default() += row.usd;
                continue;
            };
            let new = Cell {
                revision: row.revision,
                usd: row.usd,
                usd_fob: row.usd_fob,
                kg: row.kg,
                kg_estimated: row.kg_estimated,
                valuation: row.valuation,
            };
            // Some countries stand there under two numbers.
            self.cells
                .entry((month, row.side, reporter, partner))
                .and_modify(|c| {
                    c.usd += new.usd;
                    c.usd_fob = c.usd_fob.zip(new.usd_fob).map(|(a, b)| a + b);
                    c.kg = c.kg.zip(new.kg).map(|(a, b)| a + b);
                    c.kg_estimated |= new.kg_estimated;
                    c.valuation = c.valuation.max(new.valuation);
                })
                .or_insert(new);
        }
        if a.question.partners.is_empty() {
            for reporter in a.question.reporters.iter().filter_map(|r| country(*r)) {
                let sides = [Side::Importer, Side::Exporter].into_iter().filter(|s| asks(*s, reporter, None));
                self.silent.extend(sides.filter(|s| !sums.contains_key(&(*s, reporter))).map(|s| (month, s, reporter)));
            }
            for ((side, reporter), (sum, world)) in sums {
                if world.is_none_or(|w| (sum - w).abs() > 1.0 + w * 1e-6) {
                    self.broken.insert((month, side, reporter));
                }
            }
        }
    }

    /// What a member of the EU reports, from Eurostat. It is newer than the same at UN Comtrade and goes before it.
    pub fn add_comext(&mut self, comext: Comext, rates: &Rates) {
        if comext.question.good == self.good {
            self.sources.extend(comext.sources.iter().cloned());
            self.sources.push(rates.provenance.clone());
            self.rates = Some(rates.clone());
            self.comext.retain(|c| c.question != comext.question);
            // An answer about all partners is looked at first: it also tells what may be a secret.
            let place = if comext.question.partners.is_empty() { 0 } else { self.comext.len() };
            self.comext.insert(place, comext);
        }
    }

    /// The last month that a country had published on its trade with `partner` when the documents were fetched.
    pub fn latest(&self, reporter: Country, side: Side, partner: Country) -> Option<Month> {
        let months = match self.comext(reporter, side, partner) {
            Some((c, _)) => c.months(reporter, partner),
            None => self.releases.as_ref()?.months(number(reporter)?),
        };
        months.last().copied()
    }

    fn comext(&self, reporter: Country, side: Side, partner: Country) -> Option<(&Comext, &Rates)> {
        let tells = |c: &&Comext| is_member(reporter) && c.question.asks(reporter, side, partner);
        self.comext.iter().find(tells).zip(self.rates.as_ref())
    }

    /// Why a report in this edition is not about the same goods. `None` if it is.
    fn other_goods(&self, reporter: Country, month: Month, edition: HsRevision) -> Option<String> {
        let good = self.good;
        let why = match good.in_edition(self.revision, edition) {
            InEdition::Same => return None,
            InEdition::Changed(_) => format!("where {good} does not mean the same goods as in {}", self.revision),
            InEdition::NoSuchCode => format!("which has no {good}"),
            InEdition::NoTable => format!("and whether {good} meant the same there is not known"),
        };
        Some(format!("{reporter} reported {month} in {edition}, {why}"))
    }

    fn month(&self, reporter: Country, side: Side, partner: Country, month: Month) -> (TradeMonth, Option<Valuation>) {
        let unknown = |why: String| {
            let m = TradeMonth { month, usd: Maybe::unknown(&why), kg: Maybe::unknown(why), kg_estimated: false };
            (m, None)
        };
        let known = |usd: f64, kg: Option<f64>, kg_estimated: bool, valuation: Option<Valuation>| {
            let kg = kg.map_or_else(|| Maybe::unknown("no weight is given"), Maybe::Known);
            (TradeMonth { month, usd: Maybe::Known(usd), kg, kg_estimated }, valuation)
        };
        if let Some((c, rates)) = self.comext(reporter, side, partner) {
            if let Some(why) = self.other_goods(reporter, month, HsRevision::in_force(month.first_day())) {
                return unknown(why);
            }
            return match (c.amount(reporter, partner, month), rates.dollars(month)) {
                (Err(Missing::NotDelivered), _) => {
                    let with = if is_member(partner) { "inside" } else { "outside" };
                    unknown(format!("Eurostat has not published what {reporter} traded {with} the EU in {month}"))
                }
                (_, None) => unknown(format!("the ECB has no exchange rate for {month} yet")),
                (Err(Missing::Hidden(euros)), Some(rate)) => unknown(format!(
                    "{reporter} shows no trade in {} with anybody in {month}, and {} with {partner} in this chapter without \
                     saying what it was, so the good may be kept secret",
                    self.good,
                    say::usd(euros * rate)
                )),
                (Ok(a), Some(rate)) => {
                    let valuation = if side == Side::Importer { Valuation::Cif } else { Valuation::Fob };
                    known(a.euros * rate, a.kg, false, (a.euros > 0.0).then_some(valuation))
                }
            };
        }
        if let Some(c) = self.cells.get(&(month, side, reporter, partner)) {
            return match self.other_goods(reporter, month, c.revision) {
                Some(why) => unknown(why),
                None => known(c.usd, c.kg, c.kg_estimated, Some(c.valuation)),
            };
        }
        let (Some(r), Some(p), Some(releases)) = (number(reporter), number(partner), &self.releases) else {
            return unknown(format!("{reporter} does not report to {}", comtrade::PUBLISHER));
        };
        let Some(release) = releases.of(r, month) else {
            return unknown(format!("{reporter} has not published {month}"));
        };
        let answers = self.asked.get(&month).map_or(&[][..], Vec::as_slice);
        let Some(last) = answers.iter().rev().find(|a| a.question.asks(r, side, p)) else {
            return unknown(format!("nobody has asked for {month}"));
        };
        if !releases.seen_by(last.provenance.fetched_at, r, month) {
            return unknown(format!("{reporter} has published {month} after the stored answer"));
        }
        if let Some(why) = self.other_goods(reporter, month, release.revision) {
            return unknown(why);
        }
        if self.broken.contains(&(month, side, reporter)) {
            return unknown(format!("the partners that {reporter} names for {month} do not add up to its total"));
        }
        if self.silent.contains(&(month, side, reporter)) {
            return unknown(format!(
                "{reporter} shows no trade in {} with anybody in {month}: none, or it is kept secret",
                self.good
            ));
        }
        known(0.0, Some(0.0), false, None)
    }

    /// What `reporter` says about its trade with `partner`.
    pub fn series(&self, reporter: Country, side: Side, partner: Country, period: Period) -> TradeSeries {
        let (months, valuations): (Vec<_>, Vec<_>) =
            period.months().map(|m| self.month(reporter, side, partner, m)).unzip();
        let with_freight = valuations.contains(&Some(Valuation::Cif));
        TradeSeries {
            reporter,
            side,
            partner,
            hs_code: self.good,
            valuation: if with_freight { Valuation::Cif } else { Valuation::Fob },
            publisher: match self.comext(reporter, side, partner) {
                Some(_) => comext::PUBLISHER.into(),
                None => comtrade::PUBLISHER.into(),
            },
            months,
        }
    }

    /// Goods on their way from one country to another, as the one on this side of the trade reports them.
    pub fn flow(&self, from: Country, to: Country, seen_by: Side, period: Period) -> TradeSeries {
        match seen_by {
            Side::Exporter => self.series(from, Side::Exporter, to, period),
            Side::Importer => self.series(to, Side::Importer, from, period),
        }
    }

    /// Everybody who got goods from a country in one of these months, as the exporter or the importers report it.
    pub fn receivers(&self, from: Country, seen_by: Side, period: Period) -> BTreeSet<Country> {
        let pairs = self
            .cells
            .keys()
            .filter(|(m, side, _, _)| *side == seen_by && period.contains(*m))
            .map(|&(_, _, reporter, partner)| (reporter, partner))
            .chain(self.comext.iter().filter(|c| c.question.side == seen_by).flat_map(|c| c.pairs(period)));
        pairs
            .filter_map(|(reporter, partner)| match seen_by {
                Side::Exporter => (reporter == from).then_some(partner),
                Side::Importer => (partner == from).then_some(reporter),
            })
            .filter(|c| *c != from)
            .collect()
    }

    /// Everybody from whom a country got goods in one of these months, by its own report.
    pub fn senders(&self, to: Country, period: Period) -> BTreeSet<Country> {
        let cells = self.cells.keys().filter(|(m, side, _, _)| *side == Side::Importer && period.contains(*m));
        let of_members = self.comext.iter().filter(|c| c.question.side == Side::Importer).flat_map(|c| c.pairs(period));
        let pairs = cells.map(|&(_, _, reporter, partner)| (reporter, partner)).chain(of_members);
        pairs.filter(|(reporter, partner)| *reporter == to && *partner != to).map(|(_, partner)| partner).collect()
    }

    /// Which part of what a country reports stands under no country: secret, not specified, ships' stores.
    pub fn unnamed_share(&self, reporter: Country, side: Side, period: Period) -> Option<f64> {
        let (mut named, mut unnamed) = (0.0, 0.0);
        if let Some(c) = self.comext.iter().find(|c| c.question == comext::Question::of(reporter, side, self.good)) {
            for month in period.months() {
                unnamed += c.elsewhere(reporter, month);
            }
            for (_, partner) in c.pairs(period) {
                named +=
                    period.months().filter_map(|m| c.amount(reporter, partner, m).ok()).map(|a| a.euros).sum::<f64>();
            }
        } else {
            let mine = |m: Month, s: Side, r: Country| s == side && r == reporter && period.contains(m);
            named += self.cells.iter().filter(|((m, s, r, _), _)| mine(*m, *s, *r)).map(|(_, c)| c.usd).sum::<f64>();
            unnamed += self.elsewhere.iter().filter(|((m, s, r), _)| mine(*m, *s, *r)).map(|(_, usd)| usd).sum::<f64>();
        }
        (named + unnamed > 0.0).then_some(unnamed / (named + unnamed))
    }

    /// What a member of the EU has traded with a partner in the heading and the chapter of the good without saying what it was.
    /// `None` if that is not asked: nobody else tells it.
    pub fn rest(&self, reporter: Country, side: Side, partner: Country, period: Period) -> Option<TradeSeries> {
        let (c, rates) = self.comext(reporter, side, partner)?;
        let month = |month: Month| {
            let euros = c.rest(reporter, partner, month).zip(rates.dollars(month));
            TradeMonth {
                month,
                usd: euros.map_or_else(|| Maybe::unknown("not published"), |(v, rate)| Maybe::Known(v * rate)),
                kg: Maybe::unknown("only the value was asked"),
                kg_estimated: false,
            }
        };
        Some(TradeSeries {
            months: period.months().map(month).collect(),
            ..self.series(reporter, side, partner, period)
        })
    }

    /// Freight and insurance on this good as a share of its value, for every importer that reports both values.
    pub fn freight_by_importer(&self) -> BTreeMap<Country, f64> {
        let of_cells = self.cells.iter().filter_map(|(&(_, _, r, _), c)| Some((r, (c.usd, c.usd_fob?))));
        let of_world = self.world.iter().map(|(&(_, r), v)| (r, *v));
        let mut sums: BTreeMap<Country, (f64, f64)> = BTreeMap::new();
        for (reporter, (cif, fob)) in of_cells.chain(of_world) {
            // Where both are the same, the country has only copied the one that it has.
            if fob < cif {
                let s = sums.entry(reporter).or_default();
                *s = (s.0 + cif, s.1 + fob);
            }
        }
        sums.into_iter().map(|(c, (cif, fob))| (c, cif / fob - 1.0)).collect()
    }
}

/// The number of a country at UN Comtrade.
pub(crate) fn number(country: Country) -> Option<u16> {
    country.comtrade().or(country.m49())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::comext::tests::{rest, stat, totals};
    use crate::comtrade::{Question, Row};
    use crate::rates;
    use crate::tests::{day, provenance};

    fn c(iso3: &str) -> Country {
        iso3.parse().unwrap()
    }

    fn m(month: &str) -> Month {
        month.parse().unwrap()
    }

    fn row(reporter: &str, side: Side, partner: u16, usd: f64) -> Row {
        Row {
            reporter: number(c(reporter)).unwrap(),
            partner,
            side,
            revision: HsRevision::Hs2022,
            usd,
            valuation: if side == Side::Importer { Valuation::Cif } else { Valuation::Fob },
            usd_fob: None,
            kg: Some(usd / 10.0),
            kg_estimated: false,
        }
    }

    /// The answer to what these reporters say about these partners, on this day.
    fn answer(on: &str, reporters: &[&str], partners: &[&str], rows: &[Row]) -> Rc<Answer> {
        let numbers = |of: &[&str]| of.iter().map(|o| number(c(o)).unwrap()).collect::<BTreeSet<u16>>();
        let question = Question {
            when: When::Month(m("2022-06")),
            good: "870324".parse().unwrap(),
            side: None,
            reporters: numbers(reporters),
            partners: numbers(partners),
        };
        let mut p = provenance(&question.url(), on.as_bytes());
        p.fetched_at = day(on);
        Rc::new(Answer { question, rows: rows.to_vec(), provenance: p })
    }

    /// Armenia, Kazakhstan and Germany have published June 2022 long ago; Armenia in another edition also May.
    fn releases() -> Rc<Releases> {
        let of = |reporter: &str, period: u32, edition: &str| {
            json!({"freqCode": "M", "period": period, "reporterCode": number(c(reporter)), "classificationCode": edition,
                   "firstReleased": "2022-09-01T00:00:00", "lastReleased": "2022-09-01T00:00:00"})
        };
        let list = [of("ARM", 202206, "H6"), of("KAZ", 202206, "H6"), of("DEU", 202206, "H6"), of("GEO", 202206, "H2")];
        let bytes = json!({"count": list.len(), "data": list, "error": ""}).to_string();
        Rc::new(Releases::read(bytes.as_bytes(), provenance(comtrade::RELEASES, bytes.as_bytes())).unwrap())
    }

    fn table(answers: &[Rc<Answer>]) -> Table {
        let mut t = Table::new("870324".parse().unwrap(), HsRevision::Hs2022);
        t.add_comtrade(answers.iter().cloned(), releases());
        t
    }

    fn usd(t: &Table, reporter: &str, side: Side, partner: &str, month: &str) -> Maybe<f64> {
        t.series(c(reporter), side, c(partner), m(month).into()).months[0].usd.clone()
    }

    const X: Side = Side::Exporter;
    const M: Side = Side::Importer;

    #[test]
    fn nothing_unknown_and_too_early() {
        let t = table(&[answer("2022-10-01", &["ARM", "KGZ"], &["RUS", "DEU"], &[row("ARM", X, 643, 5.0)])]);
        assert_eq!(usd(&t, "ARM", X, "RUS", "2022-06"), Maybe::Known(5.0));
        assert_eq!(usd(&t, "ARM", M, "DEU", "2022-06"), Maybe::Known(0.0), "published, asked for, and nothing there");
        let why = |reporter: &str, partner: &str, month: &str, says: &str| {
            let u = usd(&t, reporter, X, partner, month);
            assert!(u.why().is_some_and(|w| w.contains(says)), "{reporter} {partner} {month}: {u:?}");
        };
        why("KGZ", "RUS", "2022-06", "has not published");
        why("ARM", "RUS", "2022-07", "has not published");
        why("ARM", "FRA", "2022-06", "nobody has asked");
        why("KAZ", "RUS", "2022-06", "nobody has asked");
        let early = table(&[answer("2022-08-01", &["ARM"], &["RUS"], &[])]);
        assert!(usd(&early, "ARM", X, "RUS", "2022-06").why().unwrap().contains("after the stored answer"));
        let nothing = Table::new("870324".parse().unwrap(), HsRevision::Hs2022);
        assert!(usd(&nothing, "ARM", X, "RUS", "2022-06").known().is_none());
    }

    #[test]
    fn a_later_answer_replaces_an_earlier_one() {
        let first =
            answer("2022-10-01", &["ARM"], &["RUS", "DEU"], &[row("ARM", X, 643, 5.0), row("ARM", X, 276, 3.0)]);
        let later = answer("2022-11-01", &["ARM"], &["RUS"], &[]);
        for order in [[first.clone(), later.clone()], [later, first]] {
            let t = table(&order);
            assert_eq!(usd(&t, "ARM", X, "RUS", "2022-06"), Maybe::Known(0.0), "it was taken back");
            assert_eq!(usd(&t, "ARM", X, "DEU", "2022-06"), Maybe::Known(3.0), "nobody asked for this one again");
        }
    }

    #[test]
    fn partners_have_to_add_up() {
        let rows =
            |world: f64| [row("ARM", X, 643, 5.0), row("ARM", X, 899, 3.0), row("ARM", X, comtrade::WORLD, world)];
        let t = table(&[answer("2022-10-01", &["ARM"], &[], &rows(8.0))]);
        assert_eq!(usd(&t, "ARM", X, "DEU", "2022-06"), Maybe::Known(0.0));
        assert_eq!(t.unnamed_share(c("ARM"), X, m("2022-06").into()), Some(3.0 / 8.0));
        let t = table(&[answer("2022-10-01", &["ARM"], &[], &rows(80.0))]);
        assert!(usd(&t, "ARM", X, "DEU", "2022-06").why().unwrap().contains("do not add up"));
        assert_eq!(usd(&t, "ARM", X, "RUS", "2022-06"), Maybe::Known(5.0), "what is there is there");
    }

    #[test]
    fn a_code_that_meant_something_else_is_unknown() {
        // 851712 were all mobile phones up to 2021, and does not exist since.
        let mut t = Table::new("851712".parse().unwrap(), HsRevision::Hs2017);
        let a = answer("2022-10-01", &["ARM"], &["RUS"], &[]);
        let question = Question { good: "851712".parse().unwrap(), ..a.question.clone() };
        t.add_comtrade([Rc::new(Answer { question, ..(*a).clone() })], releases());
        let u = usd(&t, "ARM", X, "RUS", "2022-06");
        assert!(u.why().is_some_and(|w| w.contains("HS2022")), "{u:?}");
        // Georgia reported this month in the edition of 2002, about which nothing is known here.
        let t = table(&[answer("2022-10-01", &["GEO"], &["RUS"], &[])]);
        assert!(usd(&t, "GEO", X, "RUS", "2022-06").known().is_none());
    }

    #[test]
    fn members_of_the_eu_are_heard_through_eurostat() {
        let mut t = table(&[answer("2022-10-01", &["DEU"], &["KGZ", "RUS"], &[row("DEU", X, 417, 999.0)])]);
        assert_eq!(usd(&t, "DEU", X, "KGZ", "2022-06"), Maybe::Known(999.0));
        let q = comext::Question::of(c("DEU"), X, t.good());
        let cells = [
            ("DE", "KG", "VALUE_IN_EUROS", "2022-06", 500.0),
            ("DE", "KG", "QUANTITY_IN_100KG", "2022-06", 2.0),
            ("DE", "QP", "VALUE_IN_EUROS", "2022-06", 500.0),
        ];
        let rates = "KEY,TIME_PERIOD,OBS_VALUE\nEXR.M.USD.EUR.SP00.A,2022-06,1.05\n";
        let rates = Rates::read(rates.as_bytes(), provenance(rates::URL, b"")).unwrap();
        let hidden = [("87XXXX", "RU", "2022-06", 4e6), ("87XXXX", "RU", "2022-05", 1e6)];
        let bytes = [stat("870324", X, &cells), totals(X), rest(X, &hidden)];
        t.add_comext(Comext::read(q.clone(), &bytes[0], &bytes[1], Some(&bytes[2])).unwrap(), &rates);
        let s = t.series(c("DEU"), X, c("KGZ"), "2022-05..2022-07".parse().unwrap());
        assert_eq!((s.publisher.as_str(), s.valuation), (comext::PUBLISHER, Valuation::Fob));
        assert_eq!((&s.months[1].usd, &s.months[1].kg), (&Maybe::Known(525.0), &Maybe::Known(200.0)));
        assert!(s.months[0].usd.why().unwrap().contains("exchange rate"), "{:?}", s.months[0]);
        assert!(s.months[2].usd.why().unwrap().contains("not published"), "{:?}", s.months[2]);
        assert_eq!(usd(&t, "DEU", X, "RUS", "2022-06"), Maybe::Known(0.0));
        assert_eq!(t.receivers(c("DEU"), X, m("2022-06").into()), BTreeSet::from([c("KGZ")]));
        assert_eq!(t.unnamed_share(c("DEU"), X, m("2022-06").into()), Some(0.5));
        // What Germany does not break down is there too. Nobody else tells it.
        let left = t.rest(c("DEU"), X, c("RUS"), "2022-06..2022-07".parse().unwrap()).unwrap();
        assert_eq!(left.months[0].usd, Maybe::Known(4.2e6));
        assert!(left.months[1].usd.known().is_none() && t.rest(c("ARM"), X, c("RUS"), m("2022-06").into()).is_none());

        // If Germany shows no such cars at all in June, they can be among the goods for Russia of which it does not say what
        // they were. For Kyrgyzstan there are none of these.
        let nothing = stat("870324", X, &[("DE", "RU", "VALUE_IN_EUROS", "2022-05", 5.0)]);
        t.add_comext(Comext::read(q.clone(), &nothing, &bytes[1], Some(&bytes[2])).unwrap(), &rates);
        let why = usd(&t, "DEU", X, "RUS", "2022-06");
        assert_eq!(
            why.why().unwrap(),
            "DEU shows no trade in 870324 with anybody in 2022-06, and 4.2 million USD with RUS in this chapter without \
             saying what it was, so the good may be kept secret"
        );
        assert_eq!(usd(&t, "DEU", X, "KGZ", "2022-06"), Maybe::Known(0.0));
        assert_eq!(t.latest(c("DEU"), X, c("RUS")), Some(m("2022-05")));
        assert_eq!(t.latest(c("DEU"), X, c("KGZ")), Some(m("2022-06")));
        // An answer about Russia alone knows nothing of that, whether it comes later or earlier.
        let short = comext::Question { partners: vec![c("RUS")], ..q.clone() };
        let short = Comext::read(short, &nothing, &bytes[1], None).unwrap();
        let mut other = Table::new(t.good(), HsRevision::Hs2022);
        other.add_comext(short.clone(), &rates);
        assert_eq!(usd(&other, "DEU", X, "RUS", "2022-06"), Maybe::Known(0.0));
        other.add_comext(Comext::read(q, &nothing, &bytes[1], Some(&bytes[2])).unwrap(), &rates);
        t.add_comext(short, &rates);
        for t in [&t, &other] {
            assert!(usd(t, "DEU", X, "RUS", "2022-06").known().is_none());
            assert!(t.rest(c("DEU"), X, c("RUS"), m("2022-06").into()).is_some());
        }
    }

    #[test]
    fn who_shows_a_good_with_nobody_may_keep_it_secret() {
        let all = |on: &str, rows: &[Row]| answer(on, &["ARM"], &[], rows);
        let some = |on: &str| answer(on, &[], &["RUS", "DEU"], &[]);
        let sold = [row("ARM", X, 643, 5.0), row("ARM", X, comtrade::WORLD, 5.0)];
        let t = table(&[all("2022-10-01", &sold), some("2022-11-01")]);
        assert_eq!(usd(&t, "ARM", X, "DEU", "2022-06"), Maybe::Known(0.0), "it sells to others");
        let why = usd(&t, "ARM", M, "DEU", "2022-06");
        assert_eq!(
            why.why().unwrap(),
            "ARM shows no trade in 870324 with anybody in 2022-06: none, or it is kept secret"
        );
        // Whoever was asked about some partners only may trade with others.
        assert_eq!(usd(&table(&[some("2022-10-01")]), "ARM", X, "DEU", "2022-06"), Maybe::Known(0.0));
        let twice = table(&[all("2022-10-01", &[]), some("2022-11-01")]);
        assert!(
            usd(&twice, "ARM", X, "DEU", "2022-06").known().is_none(),
            "the first answer knows more than the second"
        );
        let later = table(&[all("2022-10-01", &[]), all("2022-11-01", &sold)]);
        assert_eq!(usd(&later, "ARM", X, "DEU", "2022-06"), Maybe::Known(0.0), "it is shown now");
    }

    #[test]
    fn freight_from_those_who_tell() {
        let with = |reporter: &str, partner: u16, usd: f64, fob: Option<f64>| Row {
            usd_fob: fob,
            ..row(reporter, M, partner, usd)
        };
        let rows = [
            with("ARM", 276, 110.0, Some(100.0)),
            with("ARM", 392, 230.0, Some(200.0)),
            with("KAZ", 276, 100.0, Some(100.0)),
            with("DEU", comtrade::WORLD, 103.0, Some(100.0)),
            with("DEU", 398, 103.0, None),
        ];
        let t = table(&[answer("2022-10-01", &["ARM", "KAZ", "DEU"], &[], &rows)]);
        let f = t.freight_by_importer();
        assert_eq!(f.len(), 2, "Kazakhstan has only copied one of the two: {f:?}");
        assert!((f[&c("ARM")] - 340.0 / 300.0 + 1.0).abs() < 1e-12 && (f[&c("DEU")] - 0.03).abs() < 1e-12);
    }

    #[test]
    fn both_names_of_a_country_count_together() {
        // Taiwan is 490 at UN Comtrade and 158 at the UN.
        let t = table(&[answer(
            "2022-10-01",
            &["ARM"],
            &[],
            &[row("ARM", M, 490, 5.0), row("ARM", M, comtrade::WORLD, 5.0)],
        )]);
        assert_eq!(usd(&t, "ARM", M, "TWN", "2022-06"), Maybe::Known(5.0));
        assert_eq!((country(0), country(899), country(97)), (None, None, None));
    }
}
