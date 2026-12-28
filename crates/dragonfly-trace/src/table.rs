//! Everything that was gathered about the trade in one good, whoever published it, and the question that decides over right
//! and wrong here: is there no trade, or does nobody know?

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use dragonfly_core::{
    Country, Hs6, HsRevision, InEdition, Maybe, Month, Period, Provenance, Side, TradeMonth, TradeSeries, Valuation,
};

use crate::comext::{self, Comext, is_member};
use crate::comtrade::{self, Answer, Question, Releases, When};
use crate::rates::Rates;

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
    /// Dollars under areas that are not named.
    elsewhere: BTreeMap<(Month, Side, Country), f64>,
    releases: Option<Rc<Releases>>,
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
            elsewhere: BTreeMap::new(),
            releases: None,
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
            if let When::Month(month) = a.question.when {
                self.add_answer(month, &a);
                self.asked.entry(month).or_default().push(a);
            }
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
        let mut sums: BTreeMap<(Side, Country), (f64, Option<f64>)> = BTreeMap::new();
        for row in &a.rows {
            let Some(reporter) = country(row.reporter) else { continue };
            let sum = sums.entry((row.side, reporter)).or_default();
            if row.partner == comtrade::WORLD {
                sum.1 = Some(row.usd);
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
            self.comext.push(comext);
        }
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
            let Some(a) = c.amount(reporter, partner, month) else {
                let with = if is_member(partner) { "inside" } else { "outside" };
                return unknown(format!("Eurostat has not published what {reporter} traded {with} the EU in {month}"));
            };
            return match rates.dollars(month) {
                None => unknown(format!("the ECB has no exchange rate for {month} yet")),
                Some(rate) => {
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

    /// Which part of what a country reports stands under no country: secret, not specified, ships' stores.
    pub fn unnamed_share(&self, reporter: Country, side: Side, period: Period) -> Option<f64> {
        let (mut named, mut unnamed) = (0.0, 0.0);
        if let Some(c) = self.comext.iter().find(|c| c.question == comext::Question::of(reporter, side, self.good)) {
            for month in period.months() {
                unnamed += c.elsewhere(reporter, month);
            }
            for (_, partner) in c.pairs(period) {
                named += period.months().filter_map(|m| c.amount(reporter, partner, m)).map(|a| a.euros).sum::<f64>();
            }
        } else {
            let mine = |m: Month, s: Side, r: Country| s == side && r == reporter && period.contains(m);
            named += self.cells.iter().filter(|((m, s, r, _), _)| mine(*m, *s, *r)).map(|(_, c)| c.usd).sum::<f64>();
            unnamed += self.elsewhere.iter().filter(|((m, s, r), _)| mine(*m, *s, *r)).map(|(_, usd)| usd).sum::<f64>();
        }
        (named + unnamed > 0.0).then(|| unnamed / (named + unnamed))
    }

    /// Freight and insurance on this good as a share of its value, for every importer that reports both values.
    pub fn freight_by_importer(&self) -> BTreeMap<Country, f64> {
        let mut sums: BTreeMap<Country, (f64, f64)> = BTreeMap::new();
        for (&(_, _, reporter, _), c) in &self.cells {
            // Where both are the same, the country has only copied the one that it has.
            if let Some(fob) = c.usd_fob.filter(|f| *f < c.usd) {
                let s = sums.entry(reporter).or_default();
                s.0 += c.usd;
                s.1 += fob;
            }
        }
        sums.into_iter().map(|(c, (cif, fob))| (c, cif / fob - 1.0)).collect()
    }

    /// The questions that have been answered.
    pub fn questions(&self) -> impl Iterator<Item = &Question> {
        self.asked.values().flatten().map(|a| &a.question)
    }
}

/// The number of a country at UN Comtrade.
pub(crate) fn number(country: Country) -> Option<u16> {
    country.comtrade().or(country.m49())
}
