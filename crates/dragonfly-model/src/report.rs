//! The report of stage 2: whom a shock reaches, how hard, and what is not known about it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use dragonfly_core::{
    Bottleneck, ContagionReport, Country, Dampened, EconomyImpact, Failure, Hidden, Impact, Instrument, Magnitude,
    Maybe, Mode, Orders, PolicyShock, PriceImpact, Range, Reading, ShockId, Store, Total,
};

use crate::baci::Trade;
use crate::cuts::{Cuts, Hit, Places, Three, cuts};
use crate::market::{self, Markets};
use crate::protee::Elasticities;
use crate::sources::{self, Choice};
use crate::spread::{self, Spread, Taken};
use crate::table::Solved;
use crate::watch;

/// What the ranking goes by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum By {
    /// The loss in the unit of the table: large industries of large countries come first.
    #[default]
    Money,
    /// The loss for one unit of output: whoever hangs on the trade the most comes first, however small.
    Percent,
}

/// How long the lists of a report are, and how they are ordered. The totals always hold everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub table: Choice,
    pub top: usize,
    /// Of the watchlist. Each of its lines costs stage 3 about 70 questions to UN Comtrade.
    pub watch: usize,
    pub by: By,
}

impl Default for Options {
    fn default() -> Options {
        Options { table: Choice::default(), top: 20, watch: 10, by: By::Money }
    }
}

/// What a report is computed from.
pub struct Inputs<'a> {
    pub solved: Solved,
    pub trade: Trade<'a>,
    /// Only duties need them.
    pub elasticities: Option<Elasticities>,
    /// The exchange rates among them are also used to compare the table with the customs statistics.
    pub markets: Markets,
}

/// Of raw materials, and of the series in each file of one's own.
const MARKETS: usize = 5;
/// How good the numbers for a duty were, for every report on one. A test compares it with the table of the trial.
pub const TRIED: &str = "Tried on the duties since 2018, the middle number was up to 2.7 times what was really lost in the \
     first whole year. After that it was 0.7 to 1.3 times the loss for the American duties on goods from China and the \
     European ones on American goods, and 0.9 to 2.1 times for the American ones on steel and aluminium.";

const NOT_MEASURED: &str = "nobody has measured yet how much of the trade went around";

fn range(v: Three<f64>) -> Result<Range, Failure> {
    // Adding 0 makes a 0 of a -0.
    Range::around(v[1] + 0.0, v[0] + 0.0, v[2] + 0.0).ok_or_else(|| "a result is no finite number".into())
}

/// `v` in percent of `whole`.
fn percent(v: Three<f64>, whole: f64, why: &str) -> Result<Maybe<Range>, Failure> {
    if whole > 0.0 { range(v.map(|v| v / whole * 100.0)).map(Maybe::Known) } else { Ok(Maybe::unknown(why)) }
}

fn spreads(s: &Solved, mode: Mode, taken: &Three<Vec<Taken>>) -> Result<Three<Spread>, Failure> {
    let of = |t: &Vec<Taken>| match mode {
        Mode::Demand => spread::demand(s, t),
        Mode::Supply => spread::supply(s, t),
    };
    Ok([of(&taken[0])?, of(&taken[1])?, of(&taken[2])?])
}

/// The largest first, whatever its sign; of two that are equal the one that stands first in the table.
fn largest_first<T>(list: &mut [T], size: impl Fn(&T) -> f64) {
    list.sort_by(|a, b| size(b).abs().total_cmp(&size(a).abs()));
}

/// Computes a report. The first shock is the one that it is about, the others are computed together with it.
pub fn report(inputs: &Inputs, hits: &[Hit], mode: Mode, options: &Options) -> Result<ContagionReport, Failure> {
    let Some(first) = hits.first() else { return Err("no shock was given".into()) };
    let shocks: Vec<&PolicyShock> = hits.iter().map(|h| h.shock).collect();
    let s = &inputs.solved;
    let (table, names) = (&s.table, &s.table.names);
    let places = Places::of(names, &inputs.trade)?;
    let mut c = cuts(s, &inputs.trade, &places, inputs.elasticities.as_ref(), inputs.markets.rates.as_ref(), hits)?;
    let full = spreads(s, mode, &c.taken)?;
    let less = c.less.as_ref().map(|t| spreads(s, mode, t)).transpose()?;

    let hit: Vec<usize> =
        (0..names.len()).filter(|i| full.iter().any(|s| s.total(*i) != 0.0 || s.once[*i] != 0.0)).collect();
    let mut ranking = Vec::with_capacity(hit.len());
    for &i in &hit {
        let (economy, sector) = names.of_row(i);
        let of = |f: &dyn Fn(&Spread) -> f64| range([f(&full[0]), f(&full[1]), f(&full[2])]);
        let pct = |f: &dyn Fn(&Spread) -> f64| {
            let v = [f(&full[0]), f(&full[1]), f(&full[2])];
            percent(v, table.output[i], "this industry has no output in the table")
        };
        ranking.push(Impact {
            economy: names.economies[economy].clone(),
            sector: names.sectors[sector].clone(),
            direct_impact_pct: pct(&|s| s.first[i])?,
            indirect_impact_pct: pct(&|s| s.second[i] + s.later[i])?,
            total_output_delta: of(&|s| s.total(i))?,
            orders: Orders { first: of(&|s| s.first[i])?, second: of(&|s| s.second[i])?, later: of(&|s| s.later[i])? },
            without_double_counting: of(&|s| s.once[i])?,
            dampened: match &less {
                Some(less) => Maybe::Known(Dampened {
                    total_output_delta: range([less[0].total(i), less[1].total(i), less[2].total(i)])?,
                    without_double_counting: range([less[0].once[i], less[1].once[i], less[2].once[i]])?,
                }),
                None => Maybe::unknown(NOT_MEASURED),
            },
        });
    }
    let output = |i: &Impact| {
        let row = names.economy(&i.economy).zip(names.sectors.iter().position(|s| *s == i.sector));
        row.map_or(0.0, |(e, s)| table.output[names.row(e, s)])
    };
    match options.by {
        By::Money => largest_first(&mut ranking, |i| i.total_output_delta.central),
        By::Percent => {
            // Without output there is no percentage, and nothing to lose either.
            ranking.retain(|i| output(i) > 0.0);
            largest_first(&mut ranking, |i| i.total_output_delta.central / output(i));
        }
    }

    let value: Vec<f64> = (0..names.len()).map(|i| table.value_added(i)).collect();
    let sums = |of: &Three<Spread>, rows: &[usize]| -> Result<[Three<f64>; 3], Failure> {
        let sum = |f: &dyn Fn(&Spread, usize) -> f64| -> Three<f64> {
            std::array::from_fn(|k| rows.iter().map(|i| f(&of[k], *i)).sum())
        };
        Ok([sum(&|s, i| s.total(i)), sum(&|s, i| s.once[i]), sum(&|s, i| s.once[i] * value[i])])
    };
    let total = |of: &Three<Spread>| -> Result<Total, Failure> {
        let [all, once, added] = sums(of, &hit)?;
        Ok(Total { output_delta: range(all)?, without_double_counting: range(once)?, value_added_delta: range(added)? })
    };
    let mut economies = Vec::new();
    for (e, economy) in names.economies.iter().enumerate() {
        let rows: Vec<usize> = hit.iter().copied().filter(|i| names.of_row(*i).0 == e).collect();
        if rows.is_empty() {
            continue;
        }
        let [all, once, added] = sums(&full, &rows)?;
        let its = names.row(e, 0)..names.row(e + 1, 0);
        let whole: f64 = its.map(|i| value[i] * table.output[i]).sum();
        economies.push(EconomyImpact {
            economy: economy.clone(),
            output_delta: range(all)?,
            without_double_counting: range(once)?,
            value_added_delta: range(added)?,
            value_added_pct: percent(added, whole, "this economy has no value added in the table")?,
        });
    }
    largest_first(&mut economies, |e| e.value_added_delta.central);

    let hidden = hidden(inputs, &places, &c, &full[1], &hit)?;
    let mut bottlenecks = bottlenecks(s, &c)?;
    largest_first(&mut bottlenecks, |b| b.lost.central);
    let mut prices = prices(s, &c)?;
    largest_first(&mut prices, |p| p.pct.central);
    let watchlist = watch::watchlist(&inputs.trade, &places, &c.touched, options.watch)?;

    let lengths = [
        ("industries", ranking.len()),
        ("economies", economies.len()),
        ("kinds of goods", c.trade.len()),
        ("cuts", c.cuts.len()),
        ("scarce inputs", bottlenecks.len()),
        ("prices", prices.len()),
    ];
    let mut notes = notes(inputs, &shocks, mode, &c, &ranking);
    let longer: Vec<String> =
        lengths.iter().filter(|(_, n)| *n > options.top).map(|(what, n)| format!("{n} {what}")).collect();
    if !longer.is_empty() {
        let top = options.top;
        notes.push(format!(
            "Each list has the {top} largest only, of {}. The totals hold all of them.",
            longer.join(", ")
        ));
    }
    let losing = c.touched.iter().filter(|t| t.loses()).count();
    if losing > options.watch {
        notes.push(format!(
            "The watchlist has the {} goods with the largest direct trade, of {losing}.",
            watchlist.len()
        ));
    }
    largest_first(&mut c.trade, |t| {
        let base = t.base_usd.known().copied().unwrap_or(0.0);
        base * t.change_pct.known().map_or(1.0, |r| r.central / 100.0)
    });
    largest_first(&mut c.cuts, |c| c.lost.central);
    ranking.truncate(options.top);
    economies.truncate(options.top);
    c.trade.truncate(options.top);
    c.cuts.truncate(options.top);
    bottlenecks.truncate(options.top);
    prices.truncate(options.top);

    let seen = market::seen(&inputs.markets, first.shock, &c.touched, MARKETS);
    notes.extend(seen.notes);

    let mut sources = table.sources.clone();
    sources.push(inputs.trade.source.clone());
    if shocks.iter().any(|s| matches!(s.magnitude, Magnitude::AdValoremPct { .. })) {
        sources.extend(inputs.elasticities.iter().map(|e| e.source.clone()));
    }
    if names.unit == "MIO_EUR" {
        sources.extend(inputs.markets.rates.iter().map(|r| r.source.clone()));
    }
    seen.sources.into_iter().for_each(|s| {
        if !sources.contains(&s) {
            sources.push(s);
        }
    });
    Ok(ContagionReport {
        shock_id: first.shock.shock_id.clone(),
        mode,
        table: s.reference(),
        ranking,
        watchlist,
        absorption_ratio: match first.absorbed {
            Some(r) => Maybe::Known(r.central),
            None => Maybe::unknown(NOT_MEASURED),
        },
        notes,
        sources,
        reading: c.reading,
        together_with: shocks[1..].iter().map(|s| s.shock_id.clone()).collect(),
        total: total(&full)?,
        total_dampened: match &less {
            Some(less) => Maybe::Known(total(less)?),
            None => Maybe::unknown(NOT_MEASURED),
        },
        economies,
        trade_year: inputs.trade.year,
        trade: c.trade,
        cuts: c.cuts,
        hidden,
        bottlenecks,
        prices,
        benchmarks: seen.benchmarks,
    })
}

/// What falls on groups of countries, and which countries the table keeps in them.
fn hidden(inputs: &Inputs, places: &Places, c: &Cuts, central: &Spread, hit: &[usize]) -> Result<Hidden, Failure> {
    let names = &inputs.solved.table.names;
    let group = |i: &usize| names.economies[names.of_row(*i).0].country().is_none();
    let all: f64 = hit.iter().map(|i| central.once[*i].abs()).sum();
    let in_groups: f64 = hit.iter().filter(|i| group(i)).map(|i| central.once[*i].abs()).sum();
    let codes: Vec<_> = c.touched.iter().map(|t| t.code).collect::<BTreeSet<_>>().into_iter().collect();
    let side = |f: &dyn Fn(&crate::cuts::Touched) -> Country| -> Vec<u16> {
        let all: BTreeSet<Country> = c.touched.iter().map(f).collect();
        all.into_iter().flat_map(|c| places.numbers(c)).collect()
    };
    let (from, to) = (side(&|t| t.origin), side(&|t| t.destination));
    let named = |c: Country| names.economies.iter().any(|e| e.country() == Some(c));
    let mut countries: Vec<(Country, u64)> = inputs
        .trade
        .partners(&codes, &from, &to)?
        .into_iter()
        .filter_map(|(n, bought, sold)| Some((places.country(n)?, bought + sold)))
        .filter(|(c, _)| !named(*c))
        .collect();
    countries.sort_by_key(|(c, usd)| (std::cmp::Reverse(*usd), *c));
    Ok(Hidden {
        share_pct: if all > 0.0 { Maybe::Known(in_groups / all * 100.0) } else { Maybe::unknown("nothing is lost") },
        countries: countries.into_iter().take(10).map(|c| c.0).collect(),
    })
}

/// How much of an input is lost to those who used it.
fn bottlenecks(s: &Solved, c: &Cuts) -> Result<Vec<Bottleneck>, Failure> {
    let (t, names) = (&s.table, &s.table.names);
    let sectors = names.sectors.len();
    // By buying economy and by the industry that makes the input.
    let hit: BTreeSet<(usize, usize)> = c.taken[1].iter().map(|k| (k.to, names.of_row(k.row).1)).collect();
    let mut out = Vec::new();
    for (to, input) in hit {
        let of = |k: usize| c.taken[k].iter().filter(move |t| t.to == to && names.of_row(t.row).1 == input);
        for buyer in to * sectors..(to + 1) * sectors {
            let bought = |row: usize| t.inputs[(row, buyer)].max(0.0);
            let all: f64 = (0..names.economies.len()).map(|e| bought(names.row(e, input))).sum();
            let lost: Three<f64> = std::array::from_fn(|k| of(k).map(|t| t.inputs * bought(t.row)).sum());
            if all <= 0.0 || lost.iter().all(|l| *l == 0.0) {
                continue;
            }
            out.push(Bottleneck {
                economy: names.economies[to].clone(),
                sector: names.sectors[buyer - to * sectors].clone(),
                input: names.sectors[input].clone(),
                lost_pct: range(lost.map(|l| l / all * 100.0))?,
                lost: range(lost)?,
            });
        }
    }
    Ok(out)
}

fn prices(s: &Solved, c: &Cuts) -> Result<Vec<PriceImpact>, Failure> {
    if c.dearer.iter().all(Vec::is_empty) {
        return Ok(vec![]);
    }
    let names = &s.table.names;
    let up: Three<Vec<f64>> = std::array::from_fn(|k| spread::prices(s, &c.dearer[k]));
    let mut out = Vec::new();
    for i in 0..names.len() {
        let of: Three<f64> = std::array::from_fn(|k| up[k][i] * 100.0);
        if s.table.output[i] > 0.0 && of.iter().any(|v| *v != 0.0) {
            let (economy, sector) = names.of_row(i);
            out.push(PriceImpact {
                economy: names.economies[economy].clone(),
                sector: names.sectors[sector].clone(),
                pct: range(of)?,
            });
        }
    }
    Ok(out)
}

/// What the result takes for granted, and what it does not know.
fn notes(inputs: &Inputs, shocks: &[&PolicyShock], mode: Mode, c: &Cuts, ranking: &[Impact]) -> Vec<String> {
    // The numbers hold only under these conditions, so they come first.
    let mut out: Vec<String> = shocks
        .iter()
        .flat_map(|s| s.conditions.iter().map(move |c| (&s.shock_id, c)))
        .map(|(id, c)| if shocks.len() > 1 { format!("{id}: {c}") } else { c.clone() })
        .collect();
    let mut say = |s: &str| out.push(s.to_string());
    let (year, trade_year) = (inputs.solved.table.names.year, inputs.trade.year);
    let duty = shocks.iter().any(|s| matches!(s.magnitude, Magnitude::AdValoremPct { .. }));
    match c.reading {
        Reading::Exposure if shocks.iter().any(|s| s.instrument == Instrument::Chokepoint) => say(
            "Nobody has said how much of the trade will stop, and goods may take another way. The numbers are all that hangs on \
             this trade, not what will be lost.",
        ),
        Reading::Exposure => say(
            "The shock does not say how strong it is. The numbers are all that hangs on this trade, not what will be lost.",
        ),
        Reading::Loss => {}
    }
    if mode == Mode::Supply {
        say(
            "This is an exposure along the forward links, not a forecast: it takes for granted that nobody finds another \
             input and that every buyer takes what is left. Industries rarely work like that.",
        );
    }
    if ranking.iter().any(|i| i.total_output_delta != i.without_double_counting) {
        say(
            "There are two numbers for every industry. The simple formula counts some losses twice: it takes the lost \
             deliveries out of sales, and when the buyers then make less, it takes a part of the same deliveries out again. \
             The number without double counting is the better one.",
        );
    }
    say(
        "What other countries sell instead, and what the buyer makes at home instead, is not counted. For the world as a \
         whole the loss is smaller than the sum of these numbers.",
    );
    if duty {
        say(
            "What a duty takes away is worked out from CEPII's elasticities, and those are for the long run: the most is all of \
             what they say, the middle number a quarter of the exponent and the least a tenth.",
        );
        say(TRIED);
        say(
            "The range is made for whole industries. Of single goods hit by those duties a third to a half lost less or more \
             than it says, because trade in single goods goes up and down without any duty.",
        );
        say(
            "The duty that was there before is not known and is taken as 0. If there was one, the loss is a little smaller.",
        );
    }
    say(
        "A measure that names only some of the national lines below a code of six digits is counted as if it hit all of \
         them.",
    );
    if year != trade_year {
        out.push(format!(
            "The table describes {year}, but the trade data nearest to it are of {trade_year}: the shares of the goods in an \
             industry may have been others."
        ));
    }
    out.extend(c.notes.iter().cloned());
    out
}

impl Inputs<'_> {
    /// Everything from the stored documents. The network is not asked.
    pub fn open<'s>(store: &'s Store, choice: &Choice) -> Result<Inputs<'s>, Failure> {
        let solved = sources::table(store, choice)?;
        let year = solved.table.names.year;
        Ok(Inputs {
            solved,
            trade: sources::trade(store, year)?,
            elasticities: sources::elasticities(store)?,
            markets: sources::markets(store)?,
        })
    }
}

/// The kind of the records that say how much of a shock's lost trade was seen to go around, by the id of the shock. They
/// come from outside of stage 2, so whoever computes a report again needs them.
pub const ABSORPTION: &str = "absorption";

/// A shock with what is stored about the ways around it.
fn hit<'s>(store: &Store, shock: &'s PolicyShock) -> Result<Hit<'s>, Failure> {
    Ok(Hit { shock, absorbed: store.get(ABSORPTION, shock.shock_id.as_str())? })
}

/// The report for a shock, or for several that are computed together, from what is stored. If stage 3 has measured how much
/// of the trade went around, the losses are also shown without that part.
pub fn run_icio_contagion(
    store: &Store,
    shocks: &[&PolicyShock],
    mode: Mode,
    options: &Options,
) -> Result<ContagionReport, Failure> {
    let hits: Vec<Hit> = shocks.iter().map(|s| hit(store, s)).collect::<Result<_, _>>()?;
    report(&Inputs::open(store, &options.table)?, &hits, mode, options)
}

/// What changed when stage 3 had looked at the real trade.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Feedback {
    pub shock_id: ShockId,
    /// The part of the lost trade that came back through other countries.
    pub absorption_ratio: Range,
    pub before: Total,
    pub after: Total,
    /// The whole report, with both numbers for every industry.
    pub report: ContagionReport,
}

/// Keeps how much of a shock's lost trade was seen to go around, and computes what is left of the losses. Every later
/// report about this shock takes it into account. Whether anybody has measured this ratio is for the caller to check.
pub fn update_elasticity_feedback(
    store: &Store,
    shock: &PolicyShock,
    absorbed: Range,
    mode: Mode,
    options: &Options,
) -> Result<Feedback, Failure> {
    let hit = Hit { shock, absorbed: Some(absorbed) };
    let report = report(&Inputs::open(store, &options.table)?, &[hit], mode, options)?;
    // Only a ratio with which a report could be made.
    store.put(ABSORPTION, shock.shock_id.as_str(), &absorbed)?;
    let after = report.total_dampened.known().copied().ok_or("the report has no losses after the ways around")?;
    Ok(Feedback { shock_id: shock.shock_id.clone(), absorption_ratio: absorbed, before: report.total, after, report })
}
