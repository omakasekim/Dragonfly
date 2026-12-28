//! One good, one origin and one destination: how the direct trade fell, and through whom the goods could go instead.

use std::collections::BTreeSet;

use dragonfly_core::{
    Basis, BeforeAfter, Country, Date, EvasionAlert, Hs6, HsRevision, Maybe, Month, Period, Provenance, Range, ShockId,
    Side, Strength, TradeSeries, WatchItem,
};
use serde::{Deserialize, Serialize};

use crate::Stop;
use crate::alerts::{self, Context};
use crate::chance::{self, ByChance};
use crate::comtrade;
use crate::field::{Field, Judgement, Way};
use crate::freight::Freight;
use crate::gather::{Sources, Wanted};
use crate::say::{count, deviations, list, percent, usd};
use crate::surge::{Change, THRESHOLD};
use crate::table::Table;

/// How many months are judged if nobody says something else. More of them give fewer false alarms, and hide what ends soon.
const JUDGED: i32 = 6;
/// Later than this after the measure the year before it is no measure any more for what is usual.
const REACH: i32 = 12;
/// So many countries are named through which goods could pass unseen.
const UNSEEN: usize = 10;

/// What is searched for.
#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    pub shock_id: Option<ShockId>,
    pub good: Hs6,
    pub revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// Who is likely to stand between them. All others are looked at too.
    pub likely: Vec<Country>,
    /// The day from which the measure is in force.
    pub since: Date,
    /// The months to judge. `None`: the last six that are published, and at most a year after the measure.
    pub period: Option<Period>,
}

impl Case {
    pub fn of(item: &WatchItem, since: Date, shock_id: Option<ShockId>, period: Option<Period>) -> Case {
        Case {
            shock_id,
            good: item.hs_code,
            revision: item.hs_revision,
            origin: item.origin,
            destination: item.destination,
            likely: item.likely_intermediaries.clone(),
            since,
            period,
        }
    }
}

/// Which months are compared, and who reports them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    baseline: Period,
    /// The first whole month in which the measure was in force.
    first: Month,
    judged: Period,
    seen_by: Side,
}

impl Span {
    /// Everything from the baseline to the last judged month.
    fn all(&self) -> Period {
        Period::new(self.baseline.first(), self.judged.last()).unwrap_or(self.judged)
    }
}

/// The direct trade, in dollars a month.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Direct {
    pub before_usd: f64,
    pub after_usd: f64,
    pub z_score_vs_baseline: Maybe<f64>,
    /// Whether it fell by more than it goes up and down all the time.
    pub fell: bool,
    pub series: TradeSeries,
}

/// What became of a country that was thought to be a likely way around.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Looked {
    pub country: Country,
    pub verdict: Verdict,
    /// One sentence with the numbers.
    pub detail: String,
    /// Origin to this country, and from there to the destination by its own report.
    pub series: Vec<TradeSeries>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// There is an alert about it.
    Alert,
    /// It got no more than its trade goes up and down all the time.
    Usual,
    /// It got clearly more, but nothing has to have gone around: the direct trade did not fall, or this is next to nothing
    /// beside what was lost.
    Rose,
    /// It got nothing, before and after.
    NoTrade,
    /// Nobody can say: the reports are missing.
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotKnown {
    pub country: Country,
    pub why: String,
}

/// A country whose trade goes up and down so much that goods could pass through it without an alert.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unseen {
    pub country: Country,
    /// The rise from which on it would have been flagged, in dollars a month.
    pub up_to_usd: f64,
    /// The same as a share of what the direct trade has lost. More than 1: all of it could pass there.
    pub share_of_drop: f64,
}

/// What a search has found, and what it could not find.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Search {
    pub shock_id: Option<ShockId>,
    pub hs_code: Hs6,
    pub hs_revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// The day from which the measure is in force.
    pub since: Date,
    pub baseline: Period,
    pub judged: Period,
    /// Who reports the direct trade and the goods on their way to third countries.
    pub seen_by: Side,
    pub direct: Direct,
    /// The strongest first.
    pub alerts: Vec<EvasionAlert>,
    pub likely_intermediaries: Vec<Looked>,
    /// How many third countries were put to the test, and how many got nothing in the baseline.
    pub tested: u32,
    pub without_trade: u32,
    pub not_known: Vec<NotKnown>,
    /// The largest first.
    pub unseen: Vec<Unseen>,
    pub by_chance: Maybe<ByChance>,
    /// How much of the direct drop came back through all alerts that are at least moderate. Unknown if nothing fell.
    pub rerouting_absorption_ratio: Maybe<f64>,
    /// From what both legs of the way show for certain to all that is above the threshold.
    pub absorption_range: Maybe<Range>,
    pub notes: Vec<String>,
    pub sources: Vec<Provenance>,
}

/// Which months a search has to compare, as far as they are published.
fn span(case: &Case, sources: &Sources) -> Result<Span, Stop> {
    let unknown = |why: String| Stop::Unknown(why);
    if case.origin == case.destination {
        return Err(unknown(format!("the goods would go from {} to itself", case.origin)));
    }
    if case.good.goods(case.revision).is_none() && Hs6::all(case.revision).is_some() {
        return Err(unknown(format!("{} is no code of {}", case.good, case.revision)));
    }
    let far = || unknown(format!("{} is too far away", case.since));
    let month = Month::of(case.since).ok_or_else(far)?;
    let baseline = Period::new(month.plus(-12).ok_or_else(far)?, month.plus(-1).ok_or_else(far)?).ok_or_else(far)?;
    // A month with days before and after the measure says nothing about either.
    let first = if case.since.day() == 1 { month } else { month.plus(1).ok_or_else(far)? };
    if let Some(p) = case.period.filter(|p| p.first() < first) {
        return Err(unknown(format!("{p} begins before {first}, the first whole month with the measure")));
    }
    let reach = first.plus(REACH - 1).ok_or_else(far)?;
    let mut said = Vec::new();
    for (seen_by, reporter, partner) in
        [(Side::Exporter, case.origin, case.destination), (Side::Importer, case.destination, case.origin)]
    {
        let last = sources.latest(reporter, seen_by, partner, case.good)?;
        let judged = match (last, case.period) {
            // Half of the asked months are enough to say something, and what is missing is said.
            (Some(last), Some(p)) if p.first() <= last && (last.since(p.first()) + 1) * 2 >= p.len() as i32 => Some(p),
            (Some(last), None) if last >= first => {
                let last = last.min(reach);
                Period::new(last.plus(1 - JUDGED).unwrap_or(first).max(first), last)
            }
            _ => None,
        };
        if let Some(judged) = judged {
            return Ok(Span { baseline, first, judged, seen_by });
        }
        said.push(match last {
            None => format!("{reporter} publishes no monthly trade"),
            Some(last) => format!("{reporter} has published nothing after {last}"),
        });
    }
    let wanted = case.period.map_or_else(|| format!("since {first}"), |p| format!("in {p}"));
    Err(unknown(format!("the direct trade {wanted} is not known: {}", list(&said, 2))))
}

fn wanted(case: &Case, span: &Span) -> Wanted {
    let since = Period::new(span.first, span.judged.last()).unwrap_or(span.judged);
    Wanted {
        months: span.baseline.months().chain(since.months()).collect(),
        reports: BTreeSet::from([(case.origin, Side::Exporter), (case.destination, Side::Importer)]),
        partners: BTreeSet::from([case.origin, case.destination]),
        ..Wanted::default()
    }
}

/// What a search would ask UN Comtrade.
pub fn questions(case: &Case, sources: &Sources) -> Result<Vec<comtrade::Question>, Stop> {
    let span = span(case, sources)?;
    sources.questions(case.good, &wanted(case, &span))
}

pub fn search(case: &Case, sources: &Sources) -> Result<Search, Stop> {
    let span = span(case, sources)?;
    let table = sources.table(case.good, case.revision, &wanted(case, &span))?;
    evaluate(case, span, &table).map_err(Stop::Unknown)
}

/// Computes a search again from the documents that it names, and nothing else.
pub fn again(search: &Search, table: &Table) -> Result<Search, String> {
    let case = Case {
        shock_id: search.shock_id.clone(),
        good: search.hs_code,
        revision: search.hs_revision,
        origin: search.origin,
        destination: search.destination,
        likely: search.likely_intermediaries.iter().map(|l| l.country).collect(),
        since: search.since,
        period: Some(search.judged),
    };
    let month = Month::of(search.since).ok_or("the day of the measure is out of reach")?;
    let first = if search.since.day() == 1 { month } else { month.plus(1).ok_or("it is out of reach")? };
    evaluate(&case, Span { baseline: search.baseline, first, judged: search.judged, seen_by: search.seen_by }, table)
}

/// Everything from here on depends on the table alone: no clock, no network, no store.
fn evaluate(case: &Case, span: Span, table: &Table) -> Result<Search, String> {
    let field = Field::of(table, case.origin, case.destination, span.seen_by, span.all());
    let found = field.judge(span.baseline, span.judged)?;
    // It was measured where the direct trade had fallen. Without that no country can be flagged, by chance or otherwise.
    let by_chance = if found.direct.rise() < 0.0 {
        chance::expected(found.tested, found.without_trade, span.baseline, span.judged)
    } else {
        Maybe::unknown("the direct trade did not fall, so no country could be flagged")
    };
    let margins = table.freight_by_importer();
    let judge = Judge { case, span, field: &field, found: &found, by_chance: &by_chance, table };
    let mut alerts = Vec::new();
    for f in &found.findings {
        alerts.push(judge.surge(&field.ways[f.way], f.strength(), &Freight::of(&margins, f.country))?);
    }
    let likely: Vec<Looked> = case.likely.iter().map(|c| judge.look(*c)).collect();
    // The gaps of all countries would be many, and mean little: only the direct trade, and where goods may go.
    let suspects: Vec<Country> = found.findings.iter().map(|f| f.country).chain(case.likely.iter().copied()).collect();
    let on_the_way = field.ways.iter().filter(|w| suspects.contains(&w.country)).map(Some);
    let pairs: Vec<Option<&Way>> = [None].into_iter().chain(on_the_way).collect();
    for way in &pairs {
        let importer = way.map_or(case.destination, |w| w.country);
        alerts.extend(judge.gap(*way, pairs.len(), &Freight::of(&margins, importer)));
    }
    alerts.sort_by_key(|a| std::cmp::Reverse(a.strength));
    let notes = judge.notes();
    let direct = &found.direct;
    let drop = -direct.rise();
    let fell = drop > direct.usual();
    let absorbed = if !fell {
        Err(format!("the direct trade of {} did not fall by more than it goes up and down all the time", case.good))
    } else if found.tested + found.without_trade == 0 {
        Err("the trade of no third country is known".into())
    } else {
        let sum = |least: Strength, of: fn(&Range) -> f64| {
            found.findings.iter().filter(|f| f.strength() >= least).map(|f| of(&f.absorption)).sum::<f64>().min(1.0)
        };
        let central = sum(Strength::Moderate, |r| r.central);
        Range::around(central, sum(Strength::Strong, |r| r.low), sum(Strength::Weak, |r| r.high))
            .ok_or_else(|| "it cannot be computed".to_string())
    };
    Ok(Search {
        shock_id: case.shock_id.clone(),
        hs_code: case.good,
        hs_revision: case.revision,
        origin: case.origin,
        destination: case.destination,
        since: case.since,
        baseline: span.baseline,
        judged: span.judged,
        seen_by: span.seen_by,
        direct: Direct {
            before_usd: direct.before,
            after_usd: direct.after,
            z_score_vs_baseline: direct.z().map_or_else(|| Maybe::unknown("the baseline never moved"), Maybe::Known),
            fell,
            series: field.direct.clone(),
        },
        alerts,
        likely_intermediaries: likely,
        tested: found.tested as u32,
        without_trade: found.without_trade as u32,
        not_known: found.untested.iter().map(|(c, why)| NotKnown { country: *c, why: why.clone() }).collect(),
        unseen: found
            .blind
            .iter()
            .filter(|_| drop > 0.0)
            .take(UNSEEN)
            .map(|(c, up_to)| Unseen { country: *c, up_to_usd: *up_to, share_of_drop: up_to / drop })
            .collect(),
        by_chance,
        rerouting_absorption_ratio: absorbed.clone().map_or_else(Maybe::unknown, |r| Maybe::Known(r.central)),
        absorption_range: absorbed.map_or_else(Maybe::unknown, Maybe::Known),
        notes,
        sources: table.sources(),
    })
}

/// Everything that the parts of a result are made from.
struct Judge<'a> {
    case: &'a Case,
    span: Span,
    field: &'a Field,
    found: &'a Judgement,
    by_chance: &'a Maybe<ByChance>,
    table: &'a Table,
}

impl Judge<'_> {
    fn context(&self, intermediary: Option<Country>, tested: usize) -> Context {
        Context {
            shock_id: self.case.shock_id.clone(),
            revision: self.case.revision,
            origin: self.case.origin,
            destination: self.case.destination,
            intermediary,
            tested: tested as u32,
            by_chance: Maybe::unknown("it was not measured"),
            first_seen: Maybe::unknown("only one span of months was looked at"),
            notes: vec![],
            sources: self.table.sources(),
        }
    }

    fn basis(&self, freight: &Freight, others: Maybe<BeforeAfter>, series: Vec<TradeSeries>) -> Basis {
        Basis {
            baseline: self.span.baseline,
            judged: self.span.judged,
            threshold: THRESHOLD,
            freight: Maybe::Known(freight.range),
            others,
            series,
        }
    }

    fn surge(&self, way: &Way, strength: Strength, freight: &Freight) -> Result<EvasionAlert, String> {
        let first = Change::of_usd(&way.first, self.span.baseline, self.span.judged)?;
        let others = BeforeAfter { before: self.found.all.0 - first.before, after: self.found.all.1 - first.after };
        let [own, theirs] = way.second.clone();
        let series = vec![self.field.direct.clone(), way.first.clone(), own, theirs, way.first_mirrored.clone()];
        let mut context = self.context(Some(way.country), self.found.tested + self.found.without_trade);
        context.by_chance = self.by_chance.clone().map(|c| [c.flagged, c.moderate, c.strong]);
        let since = self.field.since_when(way.country, strength, self.span.baseline, self.span.first, self.span.judged);
        context.first_seen = since.map_or_else(
            || Maybe::unknown("it is not found again when the numbers end a month earlier or later"),
            Maybe::Known,
        );
        alerts::surge(context, self.basis(freight, Maybe::Known(others), series))
    }

    /// `None` if there is nothing to compare, or nothing unusual.
    fn gap(&self, way: Option<&Way>, tested: usize, freight: &Freight) -> Option<EvasionAlert> {
        let series = self.field.mirrored(way).map(TradeSeries::clone).to_vec();
        let mut context = self.context(way.map(|w| w.country), tested);
        context.by_chance = chance::gaps(tested, self.span.judged);
        context.notes.push(freight.says());
        alerts::gap(context, self.basis(freight, Maybe::unknown("a gap is not compared with other countries"), series))
            .ok()
    }

    /// What became of a country that was named beforehand.
    fn look(&self, country: Country) -> Looked {
        let whole = self.span.all();
        let first = self.table.flow(self.case.origin, country, self.span.seen_by, whole);
        let onward = self.table.flow(country, self.case.destination, Side::Exporter, whole);
        let (verdict, detail) = match Change::of_usd(&first, self.span.baseline, self.span.judged) {
            Err(why) => (Verdict::Unknown, format!("What {country} got is not known: {why}.")),
            Ok(c) if c.before == 0.0 && c.after == 0.0 => {
                (Verdict::NoTrade, format!("{country} got nothing in these months, before and after."))
            }
            Ok(c) => {
                let alert = self.found.findings.iter().any(|f| f.country == country);
                let how = c.z().map_or_else(|| "with nothing in the baseline to compare it with".into(), deviations);
                let went =
                    format!("What {country} got went from {} to {} a month: {how}.", usd(c.before), usd(c.after));
                if alert {
                    (Verdict::Alert, went)
                } else if !c.exceeds(THRESHOLD) {
                    (Verdict::Usual, went)
                } else if self.found.direct.rise() >= 0.0 {
                    (Verdict::Rose, format!("{went} There is no alert, because the direct trade did not fall."))
                } else {
                    let why = "it came in too few months, or is next to nothing beside what the direct trade has lost";
                    (Verdict::Rose, format!("{went} There is no alert, because {why}."))
                }
            }
        };
        Looked { country, verdict, detail, series: vec![first, onward] }
    }

    fn notes(&self) -> Vec<String> {
        let (o, t) = (self.case.origin, self.case.destination);
        let mut out = Vec::new();
        if self.span.seen_by == Side::Importer {
            out.push(format!(
                "{o} has not published these months, so all of this is what the importers say. Countries that have not \
                 published them either cannot be seen at all."
            ));
        }
        let judged = self.span.judged;
        let missing =
            judged.months().filter(|m| self.field.direct.at(*m).is_none_or(|m| m.usd.known().is_none())).count();
        if missing > 0 {
            out.push(format!(
                "Of the direct trade {} of {} are not known.",
                missing,
                count(judged.len(), "judged month", "judged months")
            ));
        }
        let reporter = if self.span.seen_by == Side::Exporter { o } else { t };
        if let Some(share) =
            self.table.unnamed_share(reporter, self.span.seen_by, self.span.all()).filter(|s| *s >= 0.01)
        {
            out.push(format!(
                "{} of what {reporter} reports about this good stands under no country: secret, or not specified.",
                percent(share)
            ));
        }
        if self.found.direct.rise() >= 0.0 {
            out.push("The direct trade did not fall, so no country could be flagged.".into());
        } else if let Some(why) = self.by_chance.why() {
            out.push(format!("How many alerts chance alone would give is not known: {why}."));
        }
        out
    }
}
