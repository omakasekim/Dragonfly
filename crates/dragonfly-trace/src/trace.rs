//! What the other stages and the tools of the MCP server call.

use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::{
    Basis, Check, Country, Document, EvasionAlert, Failure, Fetch, FetchError, Hs6, HsRevision, Maybe, Month, Period,
    Planned, PolicyShock, Provenance, Range, Request, ShockId, Side, Store, Strength, TradeSeries, WatchItem, day,
};
use serde::{Deserialize, Serialize};

use crate::Stop;
use crate::alerts::{self, Context};
use crate::baseline::YearBefore;
use crate::chance;
use crate::comext::{self, is_member};
use crate::comtrade::{self, Question, When};
use crate::field::HIDDEN;
use crate::freight::Freight;
use crate::gather::{Sources, Wanted, table_from};
use crate::mirror::{LEAST, Mirror};
use crate::rates;
use crate::say;
use crate::search::{self, Case, Search};
use crate::surge::THRESHOLD;
use crate::table::{Table, number};

/// To be said once wherever results are shown.
pub const NO_PROOF: &str = "Something unusual in trade statistics is no proof that anybody broke a law: trade moves for many \
     reasons. These numbers are about countries and goods, not about firms or persons.";

/// More months than this are asked for by mistake: a year of one good and two countries takes four minutes.
const MONTHS: usize = 120;

/// If two numbers for the same year are further apart than this share of the larger one, they are not shown without a word.
const APART: f64 = 0.1;

/// Stage 3 with its sources.
pub struct Trace<'a> {
    store: &'a Store,
    sources: Sources<'a>,
}

/// A good of the watchlist that could not be searched for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotSearched {
    pub item: WatchItem,
    pub why: String,
}

/// A country that was found in the searches of one shock.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Through {
    pub country: Country,
    /// The goods for which there is an alert, each once, by the strongest one.
    pub strong: Vec<Hs6>,
    pub moderate: Vec<Hs6>,
    pub weak: Vec<Hs6>,
}

/// What stage 3 has to say about one shock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Traced {
    pub shock_id: ShockId,
    /// One for each item of the watchlist, in its order.
    pub searches: Vec<Search>,
    pub not_searched: Vec<NotSearched>,
    /// Who was found in the most goods first.
    pub through: Vec<Through>,
    /// How much of the direct drop of all goods came back through third countries: what goes back to stage 2. Unknown if
    /// nothing fell, or if it is unknown for goods with more than a tenth of the drop.
    pub absorption_ratio: Maybe<f64>,
    pub absorption_range: Maybe<Range>,
    pub notes: Vec<String>,
}

/// What a year adds up to, in the yearly data and in the months.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct YearTotal {
    pub year: i16,
    pub reporter: Country,
    pub side: Side,
    pub partner: Country,
    /// From the yearly data of UN Comtrade, which countries correct for longer.
    pub usd: Maybe<f64>,
    pub months_usd: Maybe<f64>,
}

/// Trade between two countries, as both of them report it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Corridor {
    pub hs_code: Hs6,
    pub hs_revision: HsRevision,
    pub reporter: Country,
    pub partner: Country,
    pub period: Period,
    /// Exports and imports of the reporter, then the same two flows as the partner reports them.
    pub series: Vec<TradeSeries>,
    /// Every whole year of the period for each of these series.
    pub years: Vec<YearTotal>,
    /// The last whole year before the period, for scale: by CEPII's BACI, which makes one number of both reports.
    pub year_before: Maybe<YearBefore>,
    pub notes: Vec<String>,
    pub sources: Vec<Provenance>,
}

/// One month of the same trade, reported twice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MonthGap {
    pub month: Month,
    /// Sent less arrived, without freight: positive if goods got lost on the way. Unknown if one side is not known.
    pub gap_usd: Maybe<Range>,
}

/// What country A says it has sent to country B, against what B says has arrived from A.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Discrepancy {
    pub hs_code: Hs6,
    pub hs_revision: HsRevision,
    pub country_a: Country,
    pub country_b: Country,
    pub period: Period,
    /// The twelve months before, which tell what gap is usual between the two.
    pub baseline: Period,
    pub sent: TradeSeries,
    pub arrived: TradeSeries,
    /// Freight and insurance as a share of the value without them.
    pub freight: Range,
    pub months: Vec<MonthGap>,
    /// Over all months that both sides have published.
    pub gap_usd: Maybe<Range>,
    /// The gap as a part of the larger of the two reports: 1 if nothing arrived, -1 if nothing was sent.
    pub gap_share: Maybe<f64>,
    /// How far the gap is from the usual one, in standard deviations.
    pub z_score_vs_baseline: Maybe<f64>,
    pub checks: Vec<Check>,
    /// If freight cannot explain the gap for three months in a row.
    pub alert: Option<EvasionAlert>,
    /// What can lie behind it without anybody having hidden anything.
    pub innocent_explanations: Vec<String>,
    pub notes: Vec<String>,
    pub sources: Vec<Provenance>,
}

/// Searches for ways around a shock, for every item of its watchlist.
pub fn watch(
    store: &Store,
    fetch: &dyn Fetch,
    shock: &PolicyShock,
    items: &[WatchItem],
    period: Option<Period>,
) -> Result<Traced, Failure> {
    Trace::new(store, fetch)?.watch(shock, items, period)
}

/// `fetch_comtrade_corridor` of the specification.
pub fn corridor(
    store: &Store,
    fetch: &dyn Fetch,
    good: Hs6,
    reporter: Country,
    partner: Country,
    period: Period,
) -> Result<Corridor, Failure> {
    Trace::new(store, fetch)?.corridor(good, None, reporter, partner, period)
}

/// `detect_mirror_discrepancy` of the specification.
pub fn mirror(
    store: &Store,
    fetch: &dyn Fetch,
    good: Hs6,
    country_a: Country,
    country_b: Country,
    period: Period,
) -> Result<Discrepancy, Failure> {
    Trace::new(store, fetch)?.mirror(good, None, country_a, country_b, period)
}

impl<'a> Trace<'a> {
    pub fn new(store: &'a Store, fetch: &'a dyn Fetch) -> Result<Trace<'a>, Failure> {
        Ok(Trace { store, sources: Sources::new(store, fetch)? })
    }

    /// With a key of one's own UN Comtrade gives longer answers. Everything works without one.
    pub fn with_key(mut self, key: &str) -> Result<Trace<'a>, Failure> {
        self.sources.comtrade = self.sources.comtrade.with_key(key)?;
        Ok(self)
    }

    /// One search, also without a shock.
    pub fn search(&self, case: &Case) -> Result<Search, Failure> {
        Ok(search::search(case, &self.sources)?)
    }

    pub fn watch(&self, shock: &PolicyShock, items: &[WatchItem], period: Option<Period>) -> Result<Traced, Failure> {
        let since = day(shock.timestamp_utc);
        let (mut searches, mut not_searched) = (Vec::new(), Vec::new());
        for item in items {
            let case = Case::of(item, since, Some(shock.shock_id.clone()), period);
            match search::search(&case, &self.sources) {
                Ok(s) => searches.push(s),
                Err(Stop::Unknown(why)) => not_searched.push(NotSearched { item: item.clone(), why }),
                Err(Stop::Fetch(e)) => return Err(e.into()),
            }
        }
        Ok(traced(shock.shock_id.clone(), searches, not_searched))
    }

    /// Trade between two countries month by month. `revision` is the edition in which the code is meant; if it is not given,
    /// the one that was in force in the last month.
    pub fn corridor(
        &self,
        good: Hs6,
        revision: Option<HsRevision>,
        reporter: Country,
        partner: Country,
        period: Period,
    ) -> Result<Corridor, Failure> {
        let revision = asked(good, revision, reporter, partner, period)?;
        let sides = [(reporter, partner), (partner, reporter)]
            .into_iter()
            .flat_map(|(a, b)| [(a, Side::Exporter, b), (a, Side::Importer, b)]);
        let wanted = Wanted {
            months: period.months().collect(),
            reports: sides.clone().filter(|(a, _, _)| is_member(*a)).map(|(a, side, _)| (a, side)).collect(),
            pair: Some((reporter, partner)),
            ..Wanted::default()
        };
        let mut table = self.sources.table(good, revision, &wanted)?;
        let years: Vec<i16> = (period.first().year()..=period.last().year())
            .filter(|y| Period::year(*y).is_some_and(|y| y.first() >= period.first() && y.last() <= period.last()))
            .collect();
        if let (Some(a), Some(b)) = (number(reporter), number(partner)) {
            let mut answers = Vec::new();
            for year in &years {
                answers.extend(self.sources.comtrade.answers(&Question::pair(When::Year(*year), good, a, b))?);
            }
            table.add_comtrade(answers, self.sources.comtrade.releases()?);
        }
        let series: Vec<TradeSeries> = sides.map(|(a, side, b)| table.series(a, side, b, period)).collect();
        let totals: Vec<YearTotal> =
            years.iter().flat_map(|y| series.iter().filter_map(|s| total(&table, s, *y))).collect();
        let mut sources = table.sources();
        let year_before =
            YearBefore::of(self.store, good, revision, reporter, partner, period)?.map(|(found, source)| {
                sources.push(source);
                found
            });
        Ok(Corridor {
            hs_code: good,
            hs_revision: revision,
            reporter,
            partner,
            period,
            notes: missing(&series, period)
                .into_iter()
                .chain(series.iter().filter_map(|s| apart(s, &totals)))
                .collect(),
            series,
            years: totals,
            year_before,
            sources,
        })
    }

    /// What A reports as exports to B against what B reports as imports from A.
    pub fn mirror(
        &self,
        good: Hs6,
        revision: Option<HsRevision>,
        country_a: Country,
        country_b: Country,
        period: Period,
    ) -> Result<Discrepancy, Failure> {
        let revision = asked(good, revision, country_a, country_b, period)?;
        let before = |n: i32| period.first().plus(n).ok_or(Failure::from("the period begins too early"));
        let baseline = Period::new(before(-12)?, before(-1)?).ok_or("the period begins too early")?;
        let wanted = Wanted {
            months: baseline.months().chain(period.months()).collect(),
            reports: [(country_a, Side::Exporter), (country_b, Side::Importer)]
                .into_iter()
                .filter(|(c, _)| is_member(*c))
                .collect(),
            pair: Some((country_a, country_b)),
            freight: Some(period.first()),
            ..Wanted::default()
        };
        let table = self.sources.table(good, revision, &wanted)?;
        discrepancy(&table, country_a, country_b, baseline, period).map_err(Failure)
    }

    /// Computes a search again from the documents that it names, without asking anybody.
    pub fn again(&self, s: &Search) -> Result<Search, Failure> {
        let mut documents = Vec::new();
        for p in &s.sources {
            let d = self.store.document_from(&p.sha256, &p.url)?;
            documents.push(d.ok_or_else(|| Failure(format!("{} is no longer in the store", p.url)))?);
        }
        search::again(s, &table_from(s.hs_code, s.hs_revision, &documents)?).map_err(Failure)
    }
}

/// The edition of the code, if the question makes sense.
fn asked(
    good: Hs6,
    revision: Option<HsRevision>,
    a: Country,
    b: Country,
    period: Period,
) -> Result<HsRevision, Failure> {
    let revision = revision.unwrap_or_else(|| HsRevision::in_force(period.last().first_day()));
    if a == b {
        return Err(Failure(format!("{a} does not trade with itself")));
    }
    if period.len() > MONTHS {
        return Err(Failure(format!("{period} has {} months: at most {MONTHS} can be asked for", period.len())));
    }
    if good.goods(revision).is_none() && Hs6::all(revision).is_some() {
        return Err(Failure(format!("{good} is no code of {revision}")));
    }
    Ok(revision)
}

fn total(table: &Table, s: &TradeSeries, year: i16) -> Option<YearTotal> {
    let mut sum = Maybe::Known(0.0);
    for m in Period::year(year)?.months() {
        sum = match (sum, &s.at(m)?.usd) {
            (Maybe::Known(a), Maybe::Known(b)) => Maybe::Known(a + b),
            (Maybe::Known(_), missing) => missing.clone(),
            (sum, _) => sum,
        };
    }
    Some(YearTotal {
        year,
        reporter: s.reporter,
        side: s.side,
        partner: s.partner,
        usd: table.year(s.reporter, s.side, s.partner, year),
        months_usd: sum,
    })
}

/// Says how many months of a report nobody knows, and why the first of them. In a table of numbers what is not known looks much
/// like what is nothing.
fn missing<'a>(series: impl IntoIterator<Item = &'a TradeSeries>, period: Period) -> Vec<String> {
    let mut found: Vec<(Country, String, String)> = Vec::new();
    for s in series {
        let months = || s.months.iter().filter(|m| period.contains(m.month));
        let Some(why) = months().find_map(|m| m.usd.why()) else { continue };
        let what = format!("{} {}", if s.side == Side::Exporter { "sold to" } else { "bought from" }, s.partner);
        let how = match months().filter(|m| m.usd.known().is_some()).count() {
            0 => format!("is not known: {why}."),
            known => format!("is known for only {known} of these {} months: {why}.", period.len()),
        };
        // Mostly a country has published both sides of its trade, or neither.
        match found.iter_mut().find(|(reporter, _, other)| *reporter == s.reporter && *other == how) {
            Some((_, whats, _)) => *whats = format!("{whats} and {what}"),
            None => found.push((s.reporter, what, how)),
        }
    }
    found.into_iter().map(|(reporter, what, how)| format!("What {reporter} {what} {how}")).collect()
}

/// What is to be said if the yearly data and the months of the same report are not about the same amount.
fn apart(s: &TradeSeries, years: &[YearTotal]) -> Option<String> {
    let mine = years.iter().filter(|y| (y.reporter, y.side, y.partner) == (s.reporter, s.side, s.partner));
    let known = mine.filter_map(|y| Some((y.year, *y.usd.known()?, *y.months_usd.known()?)));
    let far = |a: f64, b: f64| (a - b).abs() > (APART * a.max(b)).max(LEAST);
    let mut all: Vec<_> = known.filter(|(_, yearly, months)| far(*yearly, *months)).collect();
    all.sort_by(|a, b| (b.1 - b.2).abs().total_cmp(&(a.1 - a.2).abs()));
    let (year, yearly, months) = *all.first()?;
    let why = if s.publisher == comtrade::PUBLISHER {
        "Countries correct the yearly data for longer than the months."
    } else {
        "UN Comtrade gets the national figures. They can follow other rules than those of Eurostat, above all for goods that only \
         pass through on their way to another member."
    };
    let more = match all.len() {
        1 => String::new(),
        n => format!(" The same goes for {}.", say::count(n - 1, "other year", "other years")),
    };
    Some(format!(
        "What {} says it {} {} in {year} is {} in the yearly data of {}, and {} in the months from {}. {why}{more}",
        s.reporter,
        if s.side == Side::Exporter { "sold to" } else { "bought from" },
        s.partner,
        say::usd(yearly),
        comtrade::PUBLISHER,
        say::usd(months),
        s.publisher,
    ))
}

pub(crate) fn discrepancy(
    table: &Table,
    a: Country,
    b: Country,
    baseline: Period,
    period: Period,
) -> Result<Discrepancy, String> {
    let whole = Period::new(baseline.first(), period.last()).ok_or("the period ends before it begins")?;
    let (sent, arrived) = (table.flow(a, b, Side::Exporter, whole), table.flow(a, b, Side::Importer, whole));
    let freight = Freight::of(&table.freight_by_importer(), b);
    let m = Mirror::of(&sent, &arrived, baseline, period, freight.range);
    let known = m.as_ref().map_err(String::clone);
    let context = Context {
        shock_id: None,
        revision: table.revision(),
        origin: a,
        destination: b,
        intermediary: None,
        tested: 1,
        by_chance: chance::gaps(1, period),
        first_seen: Maybe::unknown("only one span of months was looked at"),
        notes: vec![],
        sources: table.sources(),
    };
    let basis = Basis {
        baseline,
        judged: period,
        threshold: THRESHOLD,
        freight: Maybe::Known(freight.range),
        others: Maybe::unknown("a gap is not compared with other countries"),
        series: vec![sent.clone(), arrived.clone()],
    };
    let maybe = |r: Result<f64, String>| r.map_or_else(Maybe::unknown, Maybe::Known);
    let mut notes = vec![NO_PROOF.into(), freight.says()];
    notes.extend(missing([&sent, &arrived], period));
    Ok(Discrepancy {
        hs_code: table.good(),
        hs_revision: table.revision(),
        country_a: a,
        country_b: b,
        period,
        baseline,
        freight: m.as_ref().map_or(freight.range, |m| m.freight),
        months: period.months().map(|month| month_gap(&sent, &arrived, month, freight.range)).collect(),
        gap_usd: known.as_ref().map_or_else(|e| Maybe::unknown(e.clone()), |m| Maybe::Known(m.gap)),
        gap_share: maybe(known.as_ref().map(|m| m.size).map_err(String::clone)),
        z_score_vs_baseline: known.as_ref().map_or_else(|e| Maybe::unknown(e.clone()), |m| m.z.clone()),
        checks: known.as_ref().map_or_else(|_| vec![], |m| alerts::gap_checks(m, &sent, &arrived)),
        alert: alerts::gap(context, basis).ok(),
        innocent_explanations: known.as_ref().map_or_else(|_| vec![], |m| alerts::innocent(m, &sent, &arrived)),
        notes,
        sources: table.sources(),
        sent,
        arrived,
    })
}

fn month_gap(sent: &TradeSeries, arrived: &TradeSeries, month: Month, freight: Range) -> MonthGap {
    let one = Period::from(month);
    let gap = Mirror::of(sent, arrived, one, one, freight).map(|m| m.gap);
    MonthGap { month, gap_usd: gap.map_or_else(Maybe::unknown, Maybe::Known) }
}

/// Brings the searches of one shock together.
fn traced(shock_id: ShockId, searches: Vec<Search>, not_searched: Vec<NotSearched>) -> Traced {
    // One good can be searched for more than once, if the shock is about several ways.
    let mut found: BTreeMap<Country, Vec<(Hs6, Strength)>> = BTreeMap::new();
    // By what the direct trade has lost, so that a large good counts for more than a small one.
    let (mut lost, mut sums, mut counted, mut unchanged) = (0.0, [0.0; 3], Vec::new(), Vec::new());
    // Goods whose direct trade fell, while nobody knows how much of it came back.
    let (mut lost_hidden, mut hidden) = (0.0, Vec::new());
    for s in &searches {
        for a in &s.alerts {
            // A gap tells that two reports differ, not that more goods went there.
            let Some(country) = a.intermediary_country.filter(|_| a.rerouting_absorption_ratio.known().is_some())
            else {
                continue;
            };
            let goods = found.entry(country).or_default();
            match goods.iter_mut().find(|(good, _)| *good == s.hs_code) {
                Some((_, strength)) => *strength = a.strength.max(*strength),
                None => goods.push((s.hs_code, a.strength)),
            }
        }
        let drop = s.direct.before_usd - s.direct.after_usd;
        match s.absorption_range.known() {
            Some(r) => {
                lost += drop;
                for (sum, share) in sums.iter_mut().zip([r.low, r.central, r.high]) {
                    *sum += share * drop;
                }
                counted.push(s);
            }
            None if s.direct.fell => {
                lost_hidden += drop;
                counted.push(s);
                hidden.push(s);
            }
            None => unchanged.push(s),
        }
    }
    let with = |goods: &[(Hs6, Strength)], strength| {
        goods.iter().filter(|(_, s)| *s == strength).map(|(good, _)| *good).collect()
    };
    let mut through: Vec<Through> = found
        .iter()
        .map(|(country, goods)| Through {
            country: *country,
            strong: with(goods, Strength::Strong),
            moderate: with(goods, Strength::Moderate),
            weak: with(goods, Strength::Weak),
        })
        .collect();
    through.sort_by_key(|t| {
        std::cmp::Reverse((t.strong.len(), t.moderate.len(), t.weak.len(), std::cmp::Reverse(t.country)))
    });
    let all = lost + lost_hidden;
    let range = if lost_hidden > HIDDEN * all {
        Err(format!(
            "for {} it is not known, and that is {} of what the direct trade in all goods has lost",
            named(&hidden, &searches),
            say::percent(lost_hidden / all)
        ))
    } else {
        // Of what is not known all can have come back, or nothing.
        Range::new(sums[0] / all, sums[1] / all, (sums[2] + lost_hidden) / all).ok_or_else(|| {
            if searches.is_empty() {
                "nothing could be searched for"
            } else {
                "in no good the direct trade fell clearly"
            }
            .to_string()
        })
    };
    let mut notes = vec![NO_PROOF.to_string()];
    if range.is_ok() && !unchanged.is_empty() {
        notes.push(format!(
            "The ratio is about {}. In {} the direct trade did not fall clearly.",
            named(&counted, &searches),
            named(&unchanged, &searches)
        ));
    }
    if range.is_ok() && !hidden.is_empty() {
        notes.push(format!(
            "How much of the trade in {} came back is not known. The upper end of the range counts all of it, the ratio nothing.",
            named(&hidden, &searches)
        ));
    }
    Traced {
        shock_id,
        absorption_ratio: range.as_ref().map_or_else(Maybe::unknown, |r| Maybe::Known(r.central)),
        absorption_range: range.map_or_else(Maybe::unknown, Maybe::Known),
        searches,
        not_searched,
        through,
        notes,
    }
}

/// Names some of the searches by their goods, each once. Where a shock is about several ways, the good alone does not tell which
/// is meant.
fn named(some: &[&Search], all: &[Search]) -> String {
    let several = |country: fn(&Search) -> Country| all.windows(2).any(|w| country(&w[0]) != country(&w[1]));
    let (origins, destinations) = (several(|s| s.origin), several(|s| s.destination));
    let name = |s: &&Search| {
        let from = if origins { format!(" from {}", s.origin) } else { String::new() };
        let to = if destinations { format!(" to {}", s.destination) } else { String::new() };
        format!("{}{from}{to}", s.hs_code)
    };
    let mut names: Vec<String> = some.iter().map(name).collect();
    let mut told = BTreeSet::new();
    names.retain(|n| told.insert(n.clone()));
    say::list(&names, 5)
}

/// Knows what is stored, and asks nobody.
struct Stored<'a>(&'a Store);

impl Fetch for Stored<'_> {
    fn fetch(&self, request: &Request) -> Result<Document, FetchError> {
        let url = request.name();
        match self.0.latest(&url) {
            Ok(Some(s)) => Ok(s.document),
            Ok(None) => Err(FetchError::Offline { url }),
            Err(e) => Err(FetchError::Broken { url, why: e.0 }),
        }
    }
}

/// What `watch` would have to ask now. Nobody is asked for this.
pub fn plan(
    store: &Store,
    shock: &PolicyShock,
    items: &[WatchItem],
    period: Option<Period>,
) -> Result<Vec<Planned>, Failure> {
    let stored = Stored(store);
    let sources = Sources::new(store, &stored)?;
    let since = day(shock.timestamp_utc);
    let mut comtrade_questions: BTreeSet<Question> = BTreeSet::new();
    let mut guessed = 0;
    let mut members: BTreeSet<String> = BTreeSet::new();
    for item in items {
        let case = Case::of(item, since, None, period);
        match search::questions(&case, &sources) {
            Ok(q) => comtrade_questions.extend(q),
            // Which months are published is not known yet: a year before and half a year after, and two questions for each.
            Err(Stop::Fetch(FetchError::Offline { .. })) => guessed += 36,
            Err(Stop::Unknown(_)) => {}
            Err(Stop::Fetch(e)) => return Err(e.into()),
        }
        for (country, side) in [(item.origin, Side::Exporter), (item.destination, Side::Importer)] {
            if is_member(country) {
                let q = comext::Question::of(country, side, item.hs_code);
                members.extend(
                    [q.request(), comext::totals_request(side)].into_iter().chain(q.rest_request()).map(|r| r.url),
                );
                members.insert(rates::URL.into());
            }
        }
    }
    let age = |source: &str| -> Result<_, Failure> {
        Ok(store.documents_of(source)?.iter().map(|d| d.provenance.fetched_at).max())
    };
    let new = |url: &String| store.latest(url).map(|s| s.is_none());
    let mut missing = guessed;
    for q in comtrade_questions {
        missing += sources.comtrade.missing(&q)? as u64;
    }
    let releases = u64::from(new(&comtrade::RELEASES.to_string())?);
    let goods: BTreeSet<Hs6> = items.iter().map(|i| i.hs_code).collect();
    let mut out = vec![Planned {
        source: comtrade::SOURCE.into(),
        what: format!(
            "monthly trade in {}: about twenty seconds for each question, and at most {} questions a day",
            say::count(goods.len(), "good", "goods"),
            comtrade::DAILY
        ),
        host: "comtradeapi.un.org".into(),
        licence: comtrade::LICENCE.into(),
        bytes: if missing + releases == 0 {
            Maybe::Known(0)
        } else {
            Maybe::unknown(
                "UN Comtrade does not say it before; so far a question brought some hundred kilobytes, and the list of what is published 15 MB",
            )
        },
        questions: missing + releases,
        stored: age(comtrade::SOURCE)?,
    }];
    if !members.is_empty() {
        let mut questions = 0;
        for url in &members {
            questions += u64::from(new(url)?);
        }
        out.push(Planned {
            source: comext::SOURCE.into(),
            what: "monthly trade of member states of the EU since 2010, and exchange rates".into(),
            host: "ec.europa.eu, data-api.ecb.europa.eu".into(),
            licence: comext::LICENCE.into(),
            bytes: if questions == 0 {
                Maybe::Known(0)
            } else {
                Maybe::unknown("Eurostat does not say it before; so far an answer had at most 2 MB")
            },
            questions,
            stored: age(comext::SOURCE)?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use dragonfly_core::Valuation;

    use super::*;

    #[test]
    fn two_numbers_for_the_same_year_are_explained() {
        let (reporter, partner): (Country, Country) = ("DEU".parse().unwrap(), "TUR".parse().unwrap());
        let s = TradeSeries {
            reporter,
            side: Side::Importer,
            partner,
            hs_code: "870324".parse().unwrap(),
            valuation: Valuation::Cif,
            publisher: comext::PUBLISHER.into(),
            months: vec![],
        };
        let year = |year, usd, months| YearTotal {
            year,
            reporter,
            side: Side::Importer,
            partner,
            usd: Maybe::Known(usd),
            months_usd: Maybe::Known(months),
        };
        // This is what the two publishers really said about 2024.
        let real = year(2024, 1_483_460.5, 6_639_561.6);
        let said = apart(&s, std::slice::from_ref(&real)).unwrap();
        assert_eq!(
            said,
            "What DEU says it bought from TUR in 2024 is 1.5 million USD in the yearly data of UN Comtrade, and 6.6 million \
             USD in the months from Eurostat Comext. UN Comtrade gets the national figures. They can follow other rules than \
             those of Eurostat, above all for goods that only pass through on their way to another member."
        );
        let two = apart(&s, &[year(2023, 2e6, 1e6), real.clone(), year(2022, 1e6, 0.0)]).unwrap();
        assert!(two.contains(" in 2024 is ") && two.ends_with(" The same goes for 2 other years."), "{two}");
        // Small differences, trifles, and years that nobody knows need no word.
        assert_eq!(apart(&s, &[year(2024, 1e6, 0.95e6), year(2023, 900.0, 0.0)]), None);
        assert_eq!(apart(&s, &[YearTotal { usd: Maybe::unknown("not there yet"), ..real.clone() }]), None);
        assert_eq!(apart(&TradeSeries { side: Side::Exporter, ..s }, &[real]), None, "it is another report");
    }
}
