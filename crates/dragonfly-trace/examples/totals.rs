//! Adds up what the program has read for each partner, and compares it with the totals that the publishers print themselves.
//!
//! `cargo run --release -p dragonfly-trace --example totals -- FOLDER`, where FOLDER is one that another example has filled.
//! Nothing is fetched. Eurostat gives a total for the world with every answer about all partners, and UN Comtrade does too. If
//! a partner were lost or counted twice on the way through the parsers, the sums would differ.

use std::collections::BTreeMap;

use dragonfly_core::{Country, Document, Failure, Month, Period, Side, Store};
use dragonfly_trace::comext::{self, Comext, totals_request};
use dragonfly_trace::comtrade;
use serde_json::Value;

/// Sums of numbers with some decimals: they may differ in the last digits.
fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1.0 + 1e-6 * a.abs().max(b.abs())
}

/// How many sums were compared, and which differ.
#[derive(Default)]
struct Found {
    answers: usize,
    sums: usize,
    differ: Vec<String>,
}

impl Found {
    fn compare(&mut self, what: impl FnOnce() -> String, mine: f64, total: f64) {
        self.sums += 1;
        if !same(mine, total) {
            self.differ.push(format!("{}: {mine} by partners, {total} in total", what()));
        }
    }

    fn say(&self, publisher: &str) {
        println!("{publisher}: {} answers, {} totals, {} differ", self.answers, self.sums, self.differ.len());
        self.differ.iter().take(10).for_each(|d| println!("  {d}"));
    }
}

/// The euros for the world by month, read without the parser of the program.
fn world(answer: &Document) -> Result<BTreeMap<Month, f64>, Failure> {
    let v: Value = serde_json::from_slice(&answer.bytes(1 << 28)?).map_err(|e| Failure(e.to_string()))?;
    let index = |name: &str| v["dimension"][name]["category"]["index"].as_object();
    let missing = || Failure(format!("{} has other dimensions than expected", answer.provenance.url));
    let (partners, months, units) =
        (index("partner").ok_or_else(missing)?, index("time").ok_or_else(missing)?, index("indicators"));
    let units = units.ok_or_else(missing)?;
    let euros = units.get("VALUE_IN_EUROS").and_then(Value::as_u64).ok_or_else(missing)?;
    let Some(world) = partners.get("WORLD").and_then(Value::as_u64) else { return Ok(BTreeMap::new()) };
    let mut out = BTreeMap::new();
    for (month, at) in months {
        // Reporter, good and flow are one each, and the last dimension runs fastest.
        let cell = (world * units.len() as u64 + euros) * months.len() as u64 + at.as_u64().ok_or_else(missing)?;
        if let Some(total) = v["value"][cell.to_string()].as_f64() {
            out.insert(month.parse()?, total);
        }
    }
    Ok(out)
}

fn eurostat(store: &Store) -> Result<Found, Failure> {
    let mut found = Found::default();
    for d in store.documents_of(comext::SOURCE)? {
        let Some(q) = comext::Question::read(&d.provenance.url) else { continue };
        let Some(reporter) = q.reporter.filter(|_| q.partners.is_empty()) else { continue };
        let totals = store.latest(&totals_request(q.side).url)?.ok_or("the totals of the members are not stored")?;
        let rest = q.rest_request().map(|r| store.latest(&r.url)).transpose()?.flatten();
        let read = Comext::of(&d, &totals.document, rest.as_ref().map(|r| &r.document)).map_err(Failure::from)?;
        let world = world(&d)?;
        let (Some(first), Some(last)) = (world.keys().next(), world.keys().next_back()) else { continue };
        let all: Vec<Country> = read
            .pairs(Period::new(*first, *last).ok_or("no months")?)
            .into_iter()
            .map(|(_, partner)| partner)
            .collect();
        found.answers += 1;
        for (month, total) in world {
            let of = |p: &Country| read.amount(reporter, *p, month).map_or(0.0, |a| a.euros);
            let mine = all.iter().map(of).sum::<f64>() + read.elsewhere(reporter, month);
            found.compare(|| format!("{} of {reporter}, {month}", q.good), mine, total);
        }
    }
    Ok(found)
}

fn un_comtrade(store: &Store) -> Result<Found, Failure> {
    let mut found = Found::default();
    let all_partners =
        |d: &Document| comtrade::Question::read(&d.provenance.url).is_some_and(|(q, _)| q.partners.is_empty());
    for d in store.documents_of(comtrade::SOURCE)?.into_iter().filter(all_partners) {
        for a in comtrade::answers_in(std::slice::from_ref(&d))? {
            found.answers += 1;
            let mut sums: BTreeMap<(u16, Side), (f64, Option<f64>)> = BTreeMap::new();
            for r in &a.rows {
                let (partners, world) = sums.entry((r.reporter, r.side)).or_default();
                if r.partner == comtrade::WORLD {
                    *world = Some(r.usd);
                } else {
                    *partners += r.usd;
                }
            }
            for ((reporter, side), (partners, world)) in sums {
                let what = || format!("{} of {reporter}, {side:?}, {}", a.question.good, d.provenance.url);
                found.compare(what, partners, world.unwrap_or(0.0));
            }
        }
    }
    Ok(found)
}

fn main() -> Result<(), Failure> {
    let folder = std::env::args().nth(1).ok_or("the folder that another example has filled")?;
    let store = Store::open(std::path::Path::new(&folder))?;
    let (a, b) = (eurostat(&store)?, un_comtrade(&store)?);
    a.say("Eurostat");
    b.say("UN Comtrade");
    if a.sums == 0 || !a.differ.is_empty() || !b.differ.is_empty() {
        return Err("nothing to compare, or a sum that differs".into());
    }
    Ok(())
}
