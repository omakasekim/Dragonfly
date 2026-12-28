//! One good, one origin and one destination: how the direct trade fell, and through whom the goods could go instead.

use std::collections::{BTreeMap, BTreeSet};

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
use crate::surge::{self, Change, Legs, THRESHOLD};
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
    /// The numbers in a few sentences: what it got, and what it sold to the destination.
    pub detail: String,
    /// Origin to this country, and from there to the destination: by its own report, or if it has none by that of the
    /// destination.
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

/// A country of which only the second half of the way is known: the destination buys clearly more there since the measure, but
/// what it got from the origin was not published. It may have sent on what came from there, or sold more goods of its own.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HalfSeen {
    pub country: Country,
    /// What the destination bought there, a month.
    pub before_usd: f64,
    pub after_usd: f64,
    pub z_score_vs_baseline: Maybe<f64>,
    /// How much of what the direct trade has lost this would make up for, if all of the rise had come from the origin.
    pub share_of_drop: f64,
    /// By the report of the destination.
    pub series: TradeSeries,
}

/// If more of what the direct trade has lost than this can have gone through countries that do not publish what they got, nobody
/// knows how much came back. Less would change little: chance alone gives several percent.
pub(crate) const HIDDEN: f64 = 0.1;

/// What can be said about countries of which the first half of the way is not known.
struct Silent {
    not_known: Vec<NotKnown>,
    half_seen: Vec<HalfSeen>,
    /// The most that those can have sent on that are half seen, and all whose sales are above the threshold: as a share of what
    /// the direct trade has lost.
    likely: f64,
    most: f64,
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
    /// Who could not be tested, and why: those of which some months are missing, and those that publish nothing and sell this
    /// good to the destination. Of whom the destination buys the most, the first.
    pub not_known: Vec<NotKnown>,
    /// Those among them of which the destination buys clearly more: for good, not only at the same time of every year, not only
    /// dearer, and not next to nothing. The largest rise first. How often chance alone does that was not measured, so there is no
    /// alert.
    pub half_seen: Vec<HalfSeen>,
    /// The largest first.
    pub unseen: Vec<Unseen>,
    pub by_chance: Maybe<ByChance>,
    /// How much of the direct drop came back through all alerts that are at least moderate. Unknown if nothing fell, and if more
    /// than a tenth of it can have come back through countries that are only half seen.
    pub rerouting_absorption_ratio: Maybe<f64>,
    /// From what both legs of the way show for certain to all that is above the threshold, with the sales of countries of which
    /// only the second half is known. Unknown whenever the ratio is.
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
    let silent = judge.silent();
    let notes = judge.notes(&silent.half_seen);
    let direct = &found.direct;
    let drop = -direct.rise();
    let fell = drop > direct.usual();
    let absorbed = if !fell {
        Err(format!("the direct trade of {} did not fall by more than it goes up and down all the time", case.good))
    } else if found.tested + found.without_trade == 0 && silent.half_seen.is_empty() {
        Err("the trade of no third country is known".into())
    } else {
        // Not `sum`, which makes -0 of nothing. Adding 0 to that helps only until the optimiser takes it out.
        let sum = |least: Strength, of: fn(&Range) -> f64| {
            let shares = found.findings.iter().filter(|f| f.strength() >= least).map(|f| of(&f.absorption));
            shares.fold(0.0, |all: f64, share| all + share).min(1.0)
        };
        let central = sum(Strength::Moderate, |r| r.central);
        let (low, high) = (sum(Strength::Strong, |r| r.low), (sum(Strength::Weak, |r| r.high) + silent.most).min(1.0));
        if silent.likely > HIDDEN {
            let who: Vec<Country> = silent.half_seen.iter().map(|h| h.country).collect();
            Err(format!(
                "{} sold {} clearly more than before, and what came there from {} is not published. Between {} and {} of what the \
                 direct trade has lost can have come back",
                list(&who, 5),
                case.destination,
                case.origin,
                percent(low),
                percent(high)
            ))
        } else {
            Range::around(central, low, high).ok_or_else(|| "it cannot be computed".to_string())
        }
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
        not_known: silent.not_known,
        half_seen: silent.half_seen,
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

    /// If the origin is silent, only the importers can say what they got from it, and who does not say it is found by what it
    /// sells to the destination.
    fn silent(&self) -> Silent {
        let (o, d, whole) = (self.case.origin, self.case.destination, self.span.all());
        let (baseline, judged) = (self.span.baseline, self.span.judged);
        let mut not_known: BTreeMap<Country, (f64, String)> =
            self.found.untested.iter().map(|(country, why)| (*country, (0.0, why.clone()))).collect();
        let mut out = Silent { not_known: vec![], half_seen: vec![], likely: 0.0, most: 0.0 };
        for country in self.table.senders(d, whole).into_iter().filter(|c| *c != o) {
            let first = self.table.flow(o, country, self.span.seen_by, whole);
            let Err(why) = Change::of_usd(&first, baseline, judged) else { continue };
            let series = self.table.flow(country, d, Side::Importer, whole);
            let bought = Change::of_usd(&series, baseline, judged);
            not_known.insert(country, (bought.as_ref().map_or(0.0, |c| c.after), why));
            let Some(bought) = bought.ok().filter(|c| surge::is_flagged(&self.found.direct, c)) else { continue };
            let weight = Change::of_kg(&series, baseline, judged);
            let legs = Legs { first: bought, weight, second: Err("it is the second leg itself".into()) };
            let Some(share) = surge::absorption(&self.found.direct, &legs) else { continue };
            out.most += share.high;
            // The same questions as to a first leg, but for the one whether all the others have grown as well: when the direct
            // trade ends the destination buys more from everybody, and that excludes nothing.
            if surge::check(&self.found.direct, &legs, None).first_leg().contains(&Some(false)) {
                continue;
            }
            out.likely += share.high;
            let z = || Maybe::unknown("nothing was bought there in the baseline, or the same in every month");
            out.half_seen.push(HalfSeen {
                country,
                before_usd: legs.first.before,
                after_usd: legs.first.after,
                z_score_vs_baseline: legs.first.z().map_or_else(z, Maybe::Known),
                share_of_drop: share.central,
                series,
            });
        }
        out.half_seen.sort_by(|a, b| b.share_of_drop.total_cmp(&a.share_of_drop));
        let mut not_known: Vec<_> = not_known.into_iter().collect();
        not_known.sort_by(|(_, (a, _)), (_, (b, _))| b.total_cmp(a));
        out.not_known = not_known.into_iter().map(|(country, (_, why))| NotKnown { country, why }).collect();
        out
    }

    /// What became of a country that was named beforehand.
    fn look(&self, country: Country) -> Looked {
        let whole = self.span.all();
        let first = self.table.flow(self.case.origin, country, self.span.seen_by, whole);
        let change = |s: &TradeSeries| Change::of_usd(s, self.span.baseline, self.span.judged);
        let own = self.table.flow(country, self.case.destination, Side::Exporter, whole);
        let theirs = self.table.flow(country, self.case.destination, Side::Importer, whole);
        let onward = if change(&own).is_err() && change(&theirs).is_ok() { theirs } else { own };
        // Also where the country got no more than before: what it sells more must then come from somewhere else.
        let sold = change(&onward).map_or_else(
            |_| String::new(),
            |c| {
                let sold = if onward.side == Side::Importer {
                    format!("What {} says it bought there", onward.reporter)
                } else {
                    format!("What it says it sold to {}", onward.partner)
                };
                let how = c.z().map_or_else(String::new, |z| format!(", {}", deviations(z)));
                format!(" {sold} went from {} to {} a month{how}.", usd(c.before), usd(c.after))
            },
        );
        let (verdict, got) = match change(&first) {
            Err(why) => (Verdict::Unknown, format!("What {country} got is not known: {why}.")),
            Ok(c) if c.before == 0.0 && c.after == 0.0 => {
                (Verdict::NoTrade, format!("{country} got nothing in these months, before and after."))
            }
            Ok(c) => {
                let how = c.z().map_or_else(|| "with nothing in the baseline to compare it with".into(), deviations);
                let verdict = if self.found.findings.iter().any(|f| f.country == country) {
                    Verdict::Alert
                } else if c.exceeds(THRESHOLD) {
                    Verdict::Rose
                } else {
                    Verdict::Usual
                };
                (verdict, format!("What {country} got went from {} to {} a month: {how}.", usd(c.before), usd(c.after)))
            }
        };
        let why = match verdict {
            Verdict::Rose if self.found.direct.rise() >= 0.0 => {
                " There is no alert, because the direct trade did not fall."
            }
            Verdict::Rose => {
                " There is no alert, because it came in too few months, or is next to nothing beside what the direct trade \
                 has lost."
            }
            _ => "",
        };
        Looked { country, verdict, detail: format!("{got}{sold}{why}"), series: vec![first, onward] }
    }

    fn notes(&self, half_seen: &[HalfSeen]) -> Vec<String> {
        let (o, t) = (self.case.origin, self.case.destination);
        let mut out = Vec::new();
        if self.span.seen_by == Side::Importer {
            out.push(format!(
                "{o} has not published these months, so all of this is what the importers say. Of countries that have not \
                 published them either only the second half of the way can be seen. How many alerts chance alone gives was \
                 measured on what sellers report, so here it is only a guide."
            ));
        }
        for h in half_seen.iter().take(5) {
            let how = h.z_score_vs_baseline.known().map_or_else(String::new, |z| format!(", {}", deviations(*z)));
            out.push(format!(
                "What {t} buys from {c} went from {} to {} a month{how}. What {c} got from {o} is not published, so nobody can \
                 tell here whether it sent on goods from {o} or sold more of its own. The rise is as large as {} of what the \
                 direct trade has lost.",
                usd(h.before_usd),
                usd(h.after_usd),
                percent(h.share_of_drop),
                c = h.country,
            ));
        }
        if half_seen.len() > 5 {
            out.push(format!("The same goes for {} more.", count(half_seen.len() - 5, "country", "countries")));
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
