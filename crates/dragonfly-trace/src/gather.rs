//! Brings together what is needed about one good: from Eurostat what member states of the EU report, from UN Comtrade all
//! the rest.

use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::{Country, Document, Failure, Fetch, Hs6, HsRevision, Month, Side, Store};

use crate::Stop;
use crate::comext::{self, Comext, is_member};
use crate::comtrade::{self, Comtrade, Question, When};
use crate::rates::{self, Rates};
use crate::table::{Table, number};

/// What has to be known about a good.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    pub months: BTreeSet<Month>,
    /// Everything that these countries report on this side of the trade.
    pub reports: BTreeSet<(Country, Side)>,
    /// What everybody reports about the trade with these countries.
    pub partners: BTreeSet<Country>,
    /// What two countries report about each other. Those that report to Eurostat are asked there, by `reports`.
    pub pair: Option<(Country, Country)>,
    /// A month in which all importers tell what they paid with and without freight.
    pub freight: Option<Month>,
}

pub struct Sources<'a> {
    fetch: &'a dyn Fetch,
    pub comtrade: Comtrade<'a>,
}

impl<'a> Sources<'a> {
    pub fn new(store: &Store, fetch: &'a dyn Fetch) -> Result<Sources<'a>, Failure> {
        Ok(Sources { fetch, comtrade: Comtrade::new(store, fetch)? })
    }

    /// The months of which a country has published its trade with `partner`.
    pub fn months(&self, reporter: Country, side: Side, partner: Country, good: Hs6) -> Result<BTreeSet<Month>, Stop> {
        if is_member(reporter) {
            let c = Comext::fetch(self.fetch, &comext::Question::of(reporter, side, good))?;
            return Ok(c.months(reporter, partner));
        }
        let releases = self.comtrade.releases()?;
        Ok(number(reporter).map(|r| releases.months(r)).unwrap_or_default())
    }

    /// The questions to UN Comtrade. Nobody is asked for a month that he has not published.
    pub fn questions(&self, good: Hs6, wanted: &Wanted) -> Result<Vec<Question>, Stop> {
        let releases = self.comtrade.releases()?;
        let own: BTreeSet<u16> =
            wanted.reports.iter().filter(|(c, _)| !is_member(*c)).filter_map(|(c, _)| number(*c)).collect();
        let partners: BTreeSet<u16> = wanted.partners.iter().filter_map(|c| number(*c)).collect();
        let mut out = Vec::new();
        for &month in &wanted.months {
            let when = When::Month(month);
            let has = |c: Country| !is_member(c) && number(c).is_some_and(|n| releases.of(n, month).is_some());
            let published: BTreeSet<u16> = own.iter().copied().filter(|r| releases.of(*r, month).is_some()).collect();
            if !published.is_empty() {
                out.push(Question::of(when, good, published));
            }
            if !partners.is_empty() {
                out.push(Question::with(when, good, partners.iter().copied()));
            }
            if let Some((a, b)) = wanted.pair.filter(|(a, b)| has(*a) || has(*b))
                && let (Some(a), Some(b)) = (number(a), number(b))
            {
                out.push(Question::pair(when, good, a, b));
            }
        }
        out.extend(wanted.freight.map(|month| Question {
            side: Some(Side::Importer),
            ..Question::with(When::Month(month), good, [comtrade::WORLD])
        }));
        Ok(out)
    }

    /// The questions to Eurostat.
    pub fn comext_questions(good: Hs6, wanted: &Wanted) -> Vec<comext::Question> {
        let members = wanted.reports.iter().filter(|(c, _)| is_member(*c));
        members.map(|(c, side)| comext::Question::of(*c, *side, good)).collect()
    }

    pub fn table(&self, good: Hs6, revision: HsRevision, wanted: &Wanted) -> Result<Table, Stop> {
        let mut table = Table::new(good, revision);
        let members = Sources::comext_questions(good, wanted);
        if !members.is_empty() {
            let rates = Rates::fetch(self.fetch)?;
            for q in &members {
                table.add_comext(Comext::fetch(self.fetch, q)?, &rates);
            }
        }
        let mut answers = Vec::new();
        for q in self.questions(good, wanted)? {
            answers.extend(self.comtrade.answers(&q)?);
        }
        table.add_comtrade(answers, self.comtrade.releases()?);
        Ok(table)
    }
}

/// A table from stored documents alone, for computing a result again from its sources.
pub fn table_from(good: Hs6, revision: HsRevision, documents: &[Document]) -> Result<Table, Stop> {
    let mut table = Table::new(good, revision);
    let by_url: BTreeMap<&str, &Document> = documents.iter().map(|d| (d.provenance.url.as_str(), d)).collect();
    if let Some(d) = by_url.get(rates::URL) {
        let rates = Rates::read(&d.bytes(Rates::request().max_bytes)?, d.provenance.clone())?;
        for d in documents {
            if let Some(q) = comext::Question::read(&d.provenance.url) {
                let totals = by_url
                    .get(comext::totals_request(q.side).url.as_str())
                    .ok_or(Failure::from("the totals of Comext are not among the documents"))?;
                let rest = q.rest_request().and_then(|r| by_url.get(r.url.as_str()).copied());
                table.add_comext(Comext::of(d, totals, rest)?, &rates);
            }
        }
    }
    if let Some(d) = by_url.get(comtrade::RELEASES) {
        let releases = comtrade::Releases::read(&d.bytes(comtrade::RELEASES_MAX)?, d.provenance.clone())?;
        table.add_comtrade(comtrade::answers_in(documents)?, releases.into());
    }
    Ok(table)
}
