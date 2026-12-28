//! From a shock to what it takes out of a table.
//!
//! A shock names goods and two countries. The table knows industries and economies. Between them stands the trade of one
//! year, good by good:
//!
//! 1. How much of the trade in each good is lost ([`crate::measure`]).
//! 2. What part that is of all that the industry sells on this way.
//! 3. The same part of its deliveries in the table is lost, first where goods of this kind are used: as inputs of firms, as
//!    their investment, or by households.
//!
//! Only shares go over from the customs statistics to the table, never dollars. The two disagree about the size of the same
//! trade, because goods that pass through a country are counted differently, and a share cannot take out more than there is.
//! There is one exception: many industries also sell services, and no customs office sees those. A publisher sells books and
//! software. So where the table has more deliveries than the customs saw, only as much as they saw can be lost.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::{
    Country, Cut, Failure, Goods, Hs6, HsRevision, InEdition, Magnitude, Maybe, Party, PolicyShock, Range, Reading,
    TradeChange,
};

use crate::baci::{self, Trade};
use crate::icio;
use crate::measure::{Cases, Market, NOTHING, both, effect, reading};
use crate::protee::Elasticities;
use crate::rates::Rates;
use crate::sector::Covers;
use crate::spread::{Dearer, Taken};
use crate::table::{FinalUse, Names, Solved};

/// Everything that is computed for each of the three cases.
pub type Three<T> = [T; 3];

/// A shock, and what is known about the ways around it.
#[derive(Clone, Copy, Debug)]
pub struct Hit<'s> {
    pub shock: &'s PolicyShock,
    /// The part of the lost trade that was seen to come back through other countries, from 0 to 1. `None` as long as nobody
    /// has looked: that is not 0.
    pub absorbed: Option<Range>,
}

/// Trade in one good on one way that is hit, by one or several shocks.
#[derive(Clone, Debug)]
pub struct Touched {
    pub origin: Country,
    pub destination: Country,
    /// Of the trade data, which put all oil products of heading 2710 under 271000.
    pub code: Hs6,
    /// The codes of the HS behind it that the shocks name, in the edition of the trade data.
    pub named: BTreeSet<Hs6>,
    /// 0 if nothing was traded.
    pub usd: u64,
    /// The part that is lost.
    pub lost: Cases,
    /// What is lost after the trade that went around.
    pub less: Cases,
    /// By how much the buyer pays more for one unit of this trade, if there is a duty: 0.1 is a tenth.
    pub dearer: Cases,
}

impl Touched {
    /// Whether there is trade that could look for another way.
    pub fn loses(&self) -> bool {
        self.usd > 0 && self.lost.iter().any(|l| *l > 0.0)
    }
}

/// One shock on the trade in one good on one way.
struct Strike {
    hit: usize,
    origin: Country,
    destination: Country,
    code: Hs6,
    /// One of the codes that the shock names, whose elasticity speaks for all.
    named: Hs6,
    covered: Cases,
    usd: u64,
}

/// What some shocks take out of a table together.
#[derive(Clone, Debug)]
pub struct Cuts {
    pub reading: Reading,
    /// First the duties and then the rest, in the order of the shocks, the ways and the codes.
    pub trade: Vec<TradeChange>,
    pub touched: Vec<Touched>,
    /// What is lost at least, most likely and at most.
    pub taken: Three<Vec<Taken>>,
    /// The same after the trade that went around. `None` if nobody has looked for any.
    pub less: Option<Three<Vec<Taken>>>,
    pub dearer: Three<Vec<Dearer>>,
    /// For the report, in the order of the table.
    pub cuts: Vec<Cut>,
    pub notes: Vec<String>,
}

/// Which economy of a table each area of the trade data is in.
pub struct Places {
    areas: BTreeMap<u16, (Option<Country>, Option<usize>)>,
}

impl Places {
    pub fn of(names: &Names, trade: &Trade) -> Result<Places, Failure> {
        let rest = names.economies.iter().position(|e| e.country().is_none() && e.to_string() == "ROW");
        let place = |c: Option<Country>| c.map_or(rest, |c| icio::place(names, c));
        Ok(Places { areas: trade.areas()?.into_iter().map(|(n, c)| (n, (c, place(c)))).collect() })
    }

    /// The numbers under which a country stands in the trade data.
    pub fn numbers(&self, country: Country) -> Vec<u16> {
        self.areas.iter().filter(|(_, a)| a.0 == Some(country)).map(|(n, _)| *n).collect()
    }

    fn members(&self, economy: usize) -> Vec<u16> {
        self.areas.iter().filter(|(_, a)| a.1 == Some(economy)).map(|(n, _)| *n).collect()
    }

    pub fn all(&self) -> Vec<u16> {
        self.areas.keys().copied().collect()
    }

    pub fn country(&self, number: u16) -> Option<Country> {
        self.areas.get(&number).and_then(|a| a.0)
    }
}

/// What a shock names of the goods under one code of the trade data.
struct Named {
    /// The part of it that is hit.
    covered: Cases,
    /// The codes of the HS, in the edition of the trade data, that are hit.
    codes: BTreeSet<Hs6>,
}

/// The goods of a shock by the codes of the trade data.
///
/// A code there can hold goods that had several codes in the edition of the shock. If the shock names all of these, all of
/// it is hit, and else a part: see [`baci::part_of`].
fn codes(shock: &PolicyShock, to: HsRevision) -> Result<BTreeMap<Hs6, Named>, Failure> {
    let from = shock.revision();
    let named: BTreeSet<Hs6> = shock.hs_codes.iter().copied().collect();
    let mut hit: BTreeSet<Hs6> = BTreeSet::new();
    for code in &named {
        match code.in_edition(from, to) {
            InEdition::Same => drop(hit.insert(*code)),
            InEdition::Changed(new) => hit.extend(new),
            InEdition::NoSuchCode => return Err(Failure(format!("{}: {from} has no code {code}", shock.shock_id))),
            InEdition::NoTable => {
                return Err(Failure(format!(
                    "{}: its codes are of {from}, and Dragonfly has tables from {} to {} only",
                    shock.shock_id,
                    HsRevision::Hs2007,
                    HsRevision::Hs2022
                )));
            }
        }
    }
    let mut out: BTreeMap<Hs6, Named> = BTreeMap::new();
    for code in hit {
        let there = out.entry(baci::filed_under(code)).or_insert(Named { covered: NOTHING, codes: BTreeSet::new() });
        there.codes.insert(code);
    }
    for (code, there) in &mut out {
        let mut all: BTreeSet<Hs6> = BTreeSet::new();
        for part in baci::behind(*code, to) {
            match part.in_edition(to, from) {
                InEdition::Changed(old) => all.extend(old),
                _ => drop(all.insert(part)),
            }
        }
        there.covered = baci::part_of(&named, &all);
    }
    Ok(out)
}

/// What an industry sells on one way, by use, in US dollars.
#[derive(Clone, Copy, Debug, Default)]
struct Sold {
    inputs: f64,
    investment: f64,
    consumption: f64,
    all: f64,
}

/// What is lost and what is won of it. Both have the sign of a loss.
#[derive(Clone, Copy, Debug, Default)]
struct Changes {
    lost: Sold,
    won: Sold,
}

impl Changes {
    fn add(&mut self, goods: &Goods, usd: f64) {
        if usd < 0.0 { self.won.add(goods, usd) } else { self.lost.add(goods, usd) }
    }

    fn times(&self, part: f64) -> Changes {
        Changes { lost: self.lost.times(part), won: self.won.times(part) }
    }
}

impl Sold {
    fn add(&mut self, goods: &Goods, usd: f64) {
        // Codes without a known use only count for the whole. There is none in the editions from 2012 on.
        if let Some(u) = goods.uses {
            self.inputs += usd * u.intermediate;
            self.investment += usd * u.investment;
            self.consumption += usd * u.consumption;
        }
        self.all += usd;
    }

    fn times(&self, part: f64) -> Sold {
        let Sold { inputs, investment, consumption, all } = *self;
        Sold { inputs: inputs * part, investment: investment * part, consumption: consumption * part, all: all * part }
    }
}

/// What of the deliveries of an industry on one way is lost, in parts of each use. A negative part is won.
///
/// The customs say which part of the whole is lost, and for what these goods are used. They do not agree with the table on
/// how much of an industry's deliveries goes to which use: a phone is an input for a firm that hires it out. So the part of
/// the whole is kept, and what is lost is dealt out to the uses of the lost goods, as far as the table has that much there.
fn taken(changes: &Changes, whole: &Sold, there: &[f64; 4], row: usize, to: usize) -> Taken {
    // Lost goods and won goods have uses of their own, so they are dealt out one after the other.
    let parts = [&changes.lost, &changes.won].map(|c| dealt(c, whole, [there[0], there[1], there[2]]));
    let of = |u: usize| parts[0][u] + parts[1][u];
    Taken { row, to, inputs: of(0), consumption: of(1), investment: of(2), stocks: of(3) }
}

/// The parts of inputs, consumption, investment and stocks that a change takes away.
fn dealt(change: &Sold, whole: &Sold, there: [f64; 3]) -> [f64; 4] {
    if change.all == 0.0 || whole.all <= 0.0 {
        return [0.0; 4];
    }
    let share = (change.all / whole.all).min(1.0);
    if share == 1.0 {
        return [1.0; 4];
    }
    let room = there.map(|v| v.max(0.0));
    let amount = share * room.iter().sum::<f64>();
    let uses = [change.inputs, change.consumption, change.investment].map(f64::abs);
    let mut out = [0.0; 3];
    let mut left = amount;
    // What does not fit into one use goes to the others, first to those of these goods and then to any.
    for weights in [uses, uses, uses, room, room, room] {
        let open: [f64; 3] = std::array::from_fn(|u| if room[u] > 0.0 && out[u] < 1.0 { weights[u] } else { 0.0 });
        let sum: f64 = open.iter().sum();
        // What is still left after the last deal is rounding.
        if sum <= 0.0 || left.abs() <= 1e-12 * amount.abs() {
            continue;
        }
        let before = left;
        for u in 0..3 {
            if open[u] > 0.0 {
                let more = (before * open[u] / sum / room[u]).min(1.0 - out[u]);
                out[u] += more;
                left -= more * room[u];
            }
        }
    }
    [out[0], out[1], out[2], share]
}

/// The industries of the table that make a good, with their parts of it.
fn makers(covers: &[Covers], code: Hs6, goods: &Goods) -> Vec<(usize, f64)> {
    let part = |c: &Covers| goods.industries.iter().filter(|(d, _)| c.makes(code, *d)).map(|(_, p)| p).sum::<f64>();
    covers.iter().enumerate().map(|(s, c)| (s, part(c))).filter(|(_, p)| *p > 0.0).collect()
}

/// What an industry delivers to an economy: inputs, consumption, investment and stocks. What comes back out of a warehouse
/// is no delivery and stands in the second row.
fn deliveries(s: &Solved, row: usize, to: usize) -> [[f64; 4]; 2] {
    let (t, sectors) = (&s.table, s.table.names.sectors.len());
    let mut out = [[0.0; 4]; 2];
    let mut add = |use_: usize, v: f64| out[usize::from(v < 0.0)][use_] += v;
    (to * sectors..(to + 1) * sectors).for_each(|j| add(0, t.inputs[(row, j)]));
    let uses = t.names.final_uses.len();
    for (u, (_, kind)) in t.names.final_uses.iter().enumerate() {
        let at = match kind {
            FinalUse::Consumption => 1,
            FinalUse::Investment => 2,
            FinalUse::Stocks => 3,
        };
        add(at, t.finals[(row, to * uses + u)]);
    }
    out
}

/// How many dollars are one unit of the table's money, in the mean of a year.
fn dollars(unit: &str, rates: Option<&Rates>, year: i16) -> Maybe<f64> {
    match (unit, rates) {
        ("MIO_USD", _) => Maybe::Known(1e6),
        ("MIO_EUR", Some(r)) => r.average("USD", year).map(|v| v * 1e6),
        ("MIO_EUR", None) => Maybe::unknown("the exchange rates of the ECB are not stored here"),
        _ => Maybe::unknown(format!("Dragonfly does not know what {unit} is in dollars")),
    }
}

/// Which part of what an economy buys from an industry comes from abroad.
fn from_abroad(s: &Solved, sector: usize, to: usize) -> f64 {
    let of = |e: usize| deliveries(s, s.table.names.row(e, sector), to)[0].iter().sum::<f64>();
    let all: f64 = (0..s.table.names.economies.len()).map(of).sum();
    if all > 0.0 { 1.0 - of(to) / all } else { 1.0 }
}

/// So many times as much in one source as in the other is worth a note. Nine tenths of the trade in goods between two economies
/// of the table of 2023 lie nearer together.
const FAR: f64 = 2.0;

/// Works out what one or several shocks take out of a table together. Shocks on the same trade are put on top of each other:
/// the second one finds only what the first has left.
pub fn cuts(
    s: &Solved,
    trade: &Trade,
    places: &Places,
    elasticities: Option<&Elasticities>,
    rates: Option<&Rates>,
    hits: &[Hit],
) -> Result<Cuts, Failure> {
    let names = &s.table.names;
    let Some(Hit { shock: first, .. }) = hits.first() else { return Err("no shock was given".into()) };
    let mut notes = Vec::new();
    let mut ids = BTreeSet::new();
    for Hit { shock, absorbed } in hits {
        let problems = shock.problems();
        if !problems.is_empty() {
            return Err(Failure(format!("{}: {}", shock.shock_id, problems.join("; "))));
        }
        if !ids.insert(&shock.shock_id) {
            return Err(Failure(format!("{} was given twice", shock.shock_id)));
        }
        if absorbed.is_some_and(|r| r.low < 0.0 || r.high > 1.0) {
            return Err(Failure(format!("{}: the absorption ratio is not between 0 and 1", shock.shock_id)));
        }
    }
    let covers: Vec<Covers> = names.sectors.iter().map(Covers::of).collect::<Result<_, _>>()?;
    let how_to_read = reading(first);
    if let Some(other) = hits.iter().find(|h| reading(h.shock) != how_to_read) {
        return Err(Failure(format!(
            "of {} and {} only one says how much trade is lost: a loss and an exposure cannot be added up. Compute them apart",
            first.shock_id, other.shock.shock_id
        )));
    }

    let goods = |code: Hs6| {
        baci::goods(code, trade.revision)
            .ok_or_else(|| Failure(format!("the trade data have a code {code} that {} does not have", trade.revision)))
    };

    // Which trade is hit by which shock, and which duties come together on one market.
    let everybody = places.all();
    let mut strikes: Vec<Strike> = Vec::new();
    let mut touched: BTreeMap<(Country, Country, Hs6), Touched> = BTreeMap::new();
    let mut markets: BTreeMap<(Country, Hs6), Market> = BTreeMap::new();
    let mut imports: BTreeMap<Country, BTreeMap<Hs6, u64>> = BTreeMap::new();
    let mut partly: BTreeSet<Hs6> = BTreeSet::new();
    let mut foreign: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    for (hit, Hit { shock, .. }) in hits.iter().enumerate() {
        let codes = codes(shock, trade.revision)?;
        partly.extend(codes.iter().filter(|(_, c)| c.covered[0] < 1.0).map(|(code, _)| *code));
        let mut idle: BTreeSet<Hs6> = codes.keys().copied().collect();
        let mut absent: BTreeSet<Country> = BTreeSet::new();
        let mut ways = 0;
        for flow in shock.flows() {
            // Where a country stands in both sources. The Union is still there if one of its members is missing.
            let mut find = |c: Country| -> Result<Option<(Vec<u16>, usize)>, Failure> {
                let (numbers, place) = (places.numbers(c), icio::place(names, c));
                let why = match place {
                    _ if numbers.is_empty() => format!("the trade data of {} have nothing about {c}", trade.year),
                    None => format!("the table has no place for {c}, not even in a group"),
                    Some(place) => return Ok(Some((numbers, place))),
                };
                if [shock.source_country, shock.target_country].contains(&Party::Country(c)) {
                    return Err(Failure(why));
                }
                absent.insert(c);
                Ok(None)
            };
            let (Some((from, _)), Some((to, buyer))) = (find(flow.origin)?, find(flow.destination)?) else { continue };
            ways += 1;
            let direct = trade.between(&from, &to)?;
            if let Entry::Vacant(v) = imports.entry(flow.destination) {
                v.insert(trade.between(&everybody, &to)?);
            }
            for (code, Named { covered, codes: named }) in &codes {
                let usd = direct.get(code).copied().unwrap_or(0);
                let there = touched.entry((flow.origin, flow.destination, *code)).or_insert(Touched {
                    origin: flow.origin,
                    destination: flow.destination,
                    code: *code,
                    named: BTreeSet::new(),
                    usd,
                    lost: NOTHING,
                    less: NOTHING,
                    dearer: NOTHING,
                });
                there.named.extend(named);
                if usd == 0 {
                    continue;
                }
                idle.remove(code);
                if let Magnitude::AdValoremPct { value } = shock.magnitude {
                    let goods = goods(*code)?;
                    // The part of the seller in all that the buyers get of these goods, what is made at home included.
                    let abroad = makers(&covers, *code, &goods)
                        .into_iter()
                        .map(|(sector, part)| {
                            part * *foreign.entry((sector, buyer)).or_insert_with(|| from_abroad(s, sector, buyer))
                        })
                        .sum::<f64>();
                    let bought = imports[&flow.destination].get(code).copied().unwrap_or(usd);
                    let share = usd as f64 / bought as f64 * abroad;
                    let market = markets.entry((flow.destination, *code)).or_default();
                    market.duty(flow.origin, covered.map(|c| c * share), value);
                }
                strikes.push(Strike {
                    hit,
                    origin: flow.origin,
                    destination: flow.destination,
                    code: *code,
                    named: *named.first().unwrap_or(code),
                    covered: *covered,
                    usd,
                });
            }
        }
        if ways == 0 {
            return Err(Failure(format!(
                "{}: the trade data of {} or the table have nothing about any member of the European Union",
                shock.shock_id, trade.year
            )));
        }
        if !absent.is_empty() {
            let who: Vec<&str> = absent.iter().map(|c| c.name()).collect();
            notes.push(format!(
                "The trade data or the table have nothing about these members of the European Union, so they are missing in \
                 the numbers: {}.",
                who.join(", ")
            ));
        }
        if !idle.is_empty() {
            notes.push(format!(
                "{}: nothing was traded on these ways in {} under {}.",
                shock.shock_id,
                trade.year,
                some(&idle)
            ));
        }
    }

    // What each shock does to it.
    let mut changes: Vec<TradeChange> = Vec::new();
    let is_duty = |s: &Strike| matches!(hits[s.hit].shock.magnitude, Magnitude::AdValoremPct { .. });
    let (duties, others): (Vec<Strike>, Vec<Strike>) = strikes.into_iter().partition(is_duty);
    for strike in duties.iter().chain(&others) {
        let Hit { shock, absorbed } = hits[strike.hit];
        let e = effect(shock, |pct| {
            let e = elasticities.ok_or("the elasticities of ProTEE are not stored here, and a duty needs them")?;
            let e = e.for_code(strike.named, trade.revision)?;
            let market = markets.get(&(strike.destination, strike.code)).cloned().unwrap_or_default();
            Ok(market.effect(strike.origin, pct, &e))
        })?;
        let lost: Cases = std::array::from_fn(|k| e.lost[k] * strike.covered[k]);
        changes.push(TradeChange {
            shock_id: shock.shock_id.clone(),
            hs_code: strike.code,
            hs_revision: trade.revision,
            origin: strike.origin,
            destination: strike.destination,
            base_usd: Maybe::Known(strike.usd as f64),
            change_pct: change(how_to_read, lost),
            elasticity: e.elasticity,
            how: e.how,
        });
        let Some(there) = touched.get_mut(&(strike.origin, strike.destination, strike.code)) else { continue };
        there.lost = both(there.lost, lost);
        // The smallest loss goes with the largest part that came back. Trade that is won has nothing to come back.
        let back = absorbed.map_or(NOTHING, |r| [r.high, r.central, r.low]);
        let less = std::array::from_fn(|k| if lost[k] > 0.0 { lost[k] * (1.0 - back[k]) } else { lost[k] });
        there.less = both(there.less, less);
        there.dearer = if is_duty(strike) {
            std::array::from_fn(|k| there.dearer[k] + e.dearer[k] * strike.covered[k])
        } else {
            // What does not come any more is not dearer either.
            std::array::from_fn(|k| there.dearer[k] * (1.0 - lost[k]))
        };
    }
    if !partly.is_empty() {
        notes.push(format!(
            "Some codes of the trade data hold other goods beside those that the shock names ({}), so nobody knows exactly how \
             much of that trade is hit.",
            some(&partly)
        ));
    }
    let touched: Vec<Touched> = touched.into_values().collect();

    // By the two economies of the table.
    let mut ways: BTreeMap<(usize, usize), Vec<&Touched>> = BTreeMap::new();
    for t in &touched {
        let place = |c: Country| {
            icio::place(names, c).ok_or_else(|| Failure(format!("the table has no place for {c}, not even in a group")))
        };
        let (from, to) = (place(t.origin)?, place(t.destination)?);
        if from == to {
            return Err(Failure(format!(
                "{} and {} are both in {} in this table: it cannot show trade between them",
                t.origin, t.destination, names.economies[from]
            )));
        }
        if t.usd > 0 {
            ways.entry((from, to)).or_default().push(t);
        }
    }
    let money = dollars(&names.unit, rates, trade.year);
    let mut out = Cuts {
        reading: how_to_read,
        trade: changes,
        touched: vec![],
        taken: Default::default(),
        less: hits.iter().any(|h| h.absorbed.is_some()).then(Default::default),
        dearer: Default::default(),
        cuts: vec![],
        notes,
    };
    let (mut missing, mut more, mut services) = (Vec::new(), Vec::new(), Vec::new());
    for ((from, to), hit) in ways {
        let all = trade.between(&places.members(from), &places.members(to))?;
        let mut whole = vec![Sold::default(); names.sectors.len()];
        for (code, usd) in &all {
            let goods = goods(*code)?;
            for (sector, part) in makers(&covers, *code, &goods) {
                whole[sector].add(&goods, *usd as f64 * part);
            }
        }
        let mut lost: Three<BTreeMap<usize, Changes>> = Default::default();
        let mut less: Three<BTreeMap<usize, Changes>> = Default::default();
        let mut dearer: Three<BTreeMap<usize, f64>> = Default::default();
        for t in &hit {
            let goods = goods(t.code)?;
            for (sector, part) in makers(&covers, t.code, &goods) {
                let usd = t.usd as f64 * part;
                for k in 0..3 {
                    lost[k].entry(sector).or_default().add(&goods, usd * t.lost[k]);
                    less[k].entry(sector).or_default().add(&goods, usd * t.less[k]);
                    let inputs = goods.uses.map_or(0.0, |u| u.intermediate);
                    *dearer[k].entry(sector).or_default() += usd * inputs * t.dearer[k];
                }
            }
        }
        for sector in lost[0].keys().copied().collect::<Vec<usize>>() {
            let row = names.row(from, sector);
            let there = deliveries(s, row, to);
            let sold: f64 = there[0].iter().sum();
            let net = sold + there[1].iter().sum::<f64>();
            let ratio = match (&money, net > 0.0) {
                (Maybe::Known(one), true) => {
                    Maybe::finite(whole[sector].all / one / net, "the table has next to no such deliveries")
                }
                (Maybe::Known(_), false) => Maybe::unknown("the table has no such deliveries"),
                (Maybe::Unknown(gap), _) => Maybe::Unknown(gap.clone()),
            };
            let way = || format!("{} to {}", names.label(row), names.economies[to]);
            // What the customs did not see are no goods.
            let goods_part = ratio.known().map_or(1.0, |r| r.min(1.0));
            let mut amounts = NOTHING;
            for k in 0..3 {
                let of = |c: &Changes| taken(&c.times(goods_part), &whole[sector], &there[0], row, to);
                let t = of(&lost[k][&sector]);
                amounts[k] = t.inputs * there[0][0]
                    + t.consumption * there[0][1]
                    + t.investment * there[0][2]
                    + t.stocks * there[0][3];
                out.taken[k].push(t);
                if let Some(all) = &mut out.less {
                    all[k].push(of(&less[k][&sector]));
                }
                let up = dearer[k][&sector];
                if up != 0.0 && there[0][0] > 0.0 {
                    // The same trade as part of the deliveries in the table, but all of it goes to industries.
                    let bought = goods_part * there[0][..3].iter().sum::<f64>() / whole[sector].all;
                    out.dearer[k].push(Dearer { row, to, by: up * bought / there[0][0] });
                }
            }
            if whole[sector].all > 0.0 {
                match &ratio {
                    _ if sold == 0.0 => missing.push(way()),
                    Maybe::Known(r) if *r > FAR => more.push(way()),
                    Maybe::Known(r) if *r < 1.0 / FAR => services.push(way()),
                    _ => {}
                }
            }
            out.cuts.push(Cut {
                origin: names.economies[from].clone(),
                sector: names.sectors[sector].clone(),
                destination: names.economies[to].clone(),
                deliveries: net,
                lost: Range::around(amounts[1], amounts[0], amounts[2])
                    .ok_or("the lost deliveries are no finite number")?,
                customs_ratio: ratio,
            });
        }
    }
    let mut say = |ways: Vec<String>, before: &str, after: &str| {
        if !ways.is_empty() {
            out.notes.push(format!("{before} ({}): {after}", some(&ways)));
        }
    };
    say(
        missing,
        "The customs saw trade where the table has no deliveries at all",
        "what is lost there is missing in the result.",
    );
    say(
        more,
        "The customs saw more than twice as much trade as the table has",
        "a part of what is lost there is missing in the result.",
    );
    say(
        services,
        "The table has more than twice as many deliveries as the customs saw goods",
        "the rest is taken for services, and only as much as the customs saw can be lost.",
    );
    if let Some(gap) = money.why() {
        out.notes.push(format!(
            "Nobody could check which part of the deliveries are goods and not services, because {gap}. If an industry sells \
             both, too much is lost in the result."
        ));
    }
    out.touched = touched;
    Ok(out)
}

/// The first five of a list, and whether there are more.
fn some<T: ToString>(all: impl IntoIterator<Item = T, IntoIter: ExactSizeIterator>) -> String {
    let all = all.into_iter();
    let more = all.len().saturating_sub(5);
    let first: Vec<String> = all.take(5).map(|a| a.to_string()).collect();
    if more > 0 { format!("{} and {more} more", first.join(", ")) } else { first.join(", ") }
}

/// The change of a flow in percent, or why there is none.
fn change(reading: Reading, lost: Cases) -> Maybe<Range> {
    if reading == Reading::Exposure {
        return Maybe::unknown("the shock does not say how much of this trade will stop");
    }
    let pct = lost.map(|l| 0.0 - 100.0 * l);
    match Range::around(pct[1], pct[0], pct[2]) {
        Some(r) => Maybe::Known(r),
        None => Maybe::unknown("the change is no finite number"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sold(inputs: f64, investment: f64, consumption: f64) -> Sold {
        Sold { inputs, investment, consumption, all: inputs + investment + consumption }
    }

    fn lost(inputs: f64, investment: f64, consumption: f64) -> Changes {
        Changes { lost: sold(inputs, investment, consumption), won: Sold::default() }
    }

    /// What is lost in the table, in its money.
    fn amount(t: &Taken, there: &[f64; 4]) -> [f64; 3] {
        [t.inputs * there[0], t.consumption * there[1], t.investment * there[2]]
    }

    #[test]
    fn the_part_of_the_whole_is_kept_whatever_the_uses() {
        // A tenth of the trade is lost, all of it inputs. The table has other ideas about the uses than the customs.
        let (lost, whole) = (lost(10.0, 0.0, 0.0), sold(20.0, 30.0, 50.0));
        for (there, right) in [
            // As the customs see it.
            ([200.0, 500.0, 300.0, 0.0], [100.0, 0.0, 0.0]),
            // Most are inputs here: a tenth of the whole is lost all the same, and not half of the inputs.
            ([900.0, 100.0, 0.0, 0.0], [100.0, 0.0, 0.0]),
            // There are not that many inputs. The rest is lost in proportion to the other uses.
            ([40.0, 480.0, 480.0, 0.0], [40.0, 30.0, 30.0]),
            ([0.0, 1000.0, 0.0, 0.0], [0.0, 100.0, 0.0]),
        ] {
            let t = taken(&lost, &whole, &there, 0, 1);
            for (got, right) in amount(&t, &there).iter().zip(right) {
                assert!((got - right).abs() < 1e-9, "{there:?}: {t:?}");
            }
            assert_eq!(t.stocks, 0.1);
        }
    }

    #[test]
    fn never_more_than_there_is() {
        let whole = sold(20.0, 30.0, 50.0);
        let there = [3.0, 7.0, 0.0, 5.0];
        let all = taken(&Changes { lost: whole, won: Sold::default() }, &whole, &there, 0, 1);
        assert_eq!([all.inputs, all.consumption, all.stocks], [1.0; 3]);
        // As good as all of it.
        let most = taken(&lost(20.0, 30.0, 50.0 - 1e-9), &whole, &there, 0, 1);
        assert!(most.inputs <= 1.0 && most.consumption <= 1.0 && most.inputs > 1.0 - 1e-9, "{most:?}");
        let nothing = taken(&Changes::default(), &whole, &there, 0, 1);
        assert_eq!([nothing.inputs, nothing.consumption, nothing.investment, nothing.stocks], [0.0; 4]);
        // The customs saw no trade at all on this way.
        let t = taken(&Changes::default(), &Sold::default(), &there, 0, 1);
        assert_eq!([t.inputs, t.consumption, t.investment, t.stocks], [0.0; 4]);
    }

    #[test]
    fn trade_that_grows_is_dealt_out_as_well() {
        let there = [100.0, 0.0, 0.0, 0.0];
        let mut c = Changes::default();
        c.add("854231".parse::<Hs6>().unwrap().goods(HsRevision::Hs2022).unwrap(), -20.0);
        assert_eq!((c.lost.all, c.won.all), (0.0, -20.0));
        let t = taken(&c, &sold(80.0, 0.0, 20.0), &there, 0, 1);
        assert!((t.inputs + 0.2).abs() < 1e-15, "{t:?}");
        // Growth has no upper end.
        let t = taken(
            &Changes { lost: Sold::default(), won: sold(-300.0, 0.0, 0.0) },
            &sold(100.0, 0.0, 0.0),
            &there,
            0,
            1,
        );
        assert!((t.inputs + 3.0).abs() < 1e-12, "{t:?}");
    }

    #[test]
    fn what_is_lost_and_what_is_won_keep_their_uses() {
        let there = [100.0, 100.0, 0.0, 0.0];
        let c = Changes { lost: sold(10.0, 0.0, 0.0), won: sold(0.0, 0.0, -8.0) };
        let t = taken(&c, &sold(50.0, 0.0, 50.0), &there, 0, 1);
        assert!((t.inputs - 0.2).abs() < 1e-12 && (t.consumption + 0.16).abs() < 1e-12, "{t:?}");
        assert!((t.stocks - 0.02).abs() < 1e-12, "{t:?}");
    }
}
