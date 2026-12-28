//! What markets did around the day of a shock, to be looked at beside the model.
//!
//! Three sources: the reference rates of the ECB for the money of both countries, the World Bank's prices for raw materials,
//! and series of one's own. None of it goes into the results of the model, and none of it proves them: many things move a
//! price, and it often moves on the day on which a measure is announced, long before that measure takes effect.

use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{
    Benchmark, Country, Date, Document, Failure, Hs6, Maybe, Month, PolicyShock, Provenance, Quote, day,
};

use crate::cuts::Touched;
use crate::lines::number;
use crate::prices::Prices;
use crate::rates::Rates;

/// Values over time.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub name: String,
    pub unit: String,
    /// The first day first. A month stands under its first day.
    pub points: Vec<(Date, f64)>,
    pub monthly: bool,
}

/// How many days after the shock is looked.
const LATER: i64 = 30;
/// How far a value may be from the day for which it is wanted.
const NEAR: i64 = 15;
/// Fewer changes than these do not say what is usual.
const FEWEST: usize = 12;

/// What a line did around a day.
#[derive(Clone, Debug, PartialEq)]
struct Around {
    before: Quote,
    after: Quote,
    change_pct: f64,
    usual_pct: Maybe<f64>,
}

impl Line {
    fn quote(&self, at: usize) -> Quote {
        let (day, value) = self.points[at];
        let text = day.to_string();
        // A month is written without a day.
        Quote { at: if self.monthly { text[..7].to_string() } else { text }, value }
    }

    /// The last value before `day` and the one some 30 days later, or the last one there is. Of months the last whole one
    /// before and the first whole one after.
    fn around(&self, day: Date) -> Result<Around, String> {
        let of = |d: Date, days: i64| d.checked_add(days.days()).map_err(|_| format!("no price on {day}"));
        let (last_before, first_after) = if self.monthly {
            let begin = day.first_of_month();
            let whole = if day == begin { begin } else { begin.checked_add(1.month()).map_err(|e| e.to_string())? };
            (begin, whole)
        } else {
            (day, of(day, LATER)?)
        };
        // A month is as long as it is, so months may be further away.
        let near = if self.monthly { NEAR + 50 } else { NEAR };
        let before = self.points.partition_point(|(d, _)| *d < last_before);
        let before = before.checked_sub(1).filter(|i| self.points[*i].0 >= of(last_before, -near).unwrap_or(day));
        let before = before.ok_or_else(|| format!("no value shortly before {day}"))?;
        let after = self.points.partition_point(|(d, _)| *d < first_after);
        let after = match self.points.get(after) {
            Some((d, _)) if *d <= of(first_after, near)? => after,
            // The last one there is, if anything came after the day.
            _ => after
                .checked_sub(1)
                .filter(|i| self.points[*i].0 > day && *i > before)
                .ok_or_else(|| format!("no value after {day} yet"))?,
        };
        let change = |from: usize, to: usize| (self.points[to].1 / self.points[from].1 - 1.0) * 100.0;
        let steps = after - before;
        let since = of(self.points[before].0, -731)?;
        let first = self.points.partition_point(|(d, _)| *d < since);
        let usual: Vec<f64> = (first..(before + 1).saturating_sub(steps)).map(|i| change(i, i + steps)).collect();
        let usual_pct = if usual.len() < FEWEST {
            Maybe::unknown("there are too few values in the two years before")
        } else {
            let mean = usual.iter().sum::<f64>() / usual.len() as f64;
            let square = usual.iter().map(|c| (c - mean) * (c - mean)).sum::<f64>() / (usual.len() - 1) as f64;
            Maybe::finite(square.sqrt(), "the changes before are no finite numbers")
        };
        let change_pct = change(before, after);
        if !change_pct.is_finite() {
            return Err("no change that fits into a number".into());
        }
        Ok(Around { before: self.quote(before), after: self.quote(after), change_pct, usual_pct })
    }

    fn benchmark(&self, day: Date, why: String) -> Result<Benchmark, String> {
        let a = self.around(day)?;
        Ok(Benchmark {
            name: self.name.clone(),
            unit: self.unit.clone(),
            before: a.before,
            after: a.after,
            change_pct: a.change_pct,
            usual_pct: a.usual_pct,
            why,
        })
    }
}

/// Who paid with euros from which year on.
const EURO: [(&str, i16); 21] = [
    ("AUT", 1999),
    ("BEL", 1999),
    ("DEU", 1999),
    ("ESP", 1999),
    ("FIN", 1999),
    ("FRA", 1999),
    ("IRL", 1999),
    ("ITA", 1999),
    ("LUX", 1999),
    ("NLD", 1999),
    ("PRT", 1999),
    ("GRC", 2001),
    ("SVN", 2007),
    ("CYP", 2008),
    ("MLT", 2008),
    ("SVK", 2009),
    ("EST", 2011),
    ("LVA", 2014),
    ("LTU", 2015),
    ("HRV", 2023),
    ("BGR", 2026),
];

/// The other currencies for which the ECB has or had rates.
const MONEY: [(&str, &str); 39] = [
    ("AUS", "AUD"),
    ("BGR", "BGN"),
    ("BRA", "BRL"),
    ("CAN", "CAD"),
    ("CHE", "CHF"),
    ("CHN", "CNY"),
    ("CYP", "CYP"),
    ("CZE", "CZK"),
    ("DNK", "DKK"),
    ("EST", "EEK"),
    ("GBR", "GBP"),
    ("HKG", "HKD"),
    ("HRV", "HRK"),
    ("HUN", "HUF"),
    ("IDN", "IDR"),
    ("ISL", "ISK"),
    ("ISR", "ILS"),
    ("IND", "INR"),
    ("JPN", "JPY"),
    ("KOR", "KRW"),
    ("LTU", "LTL"),
    ("LVA", "LVL"),
    ("MEX", "MXN"),
    ("MLT", "MTL"),
    ("MYS", "MYR"),
    ("NOR", "NOK"),
    ("NZL", "NZD"),
    ("PHL", "PHP"),
    ("POL", "PLN"),
    ("ROU", "RON"),
    ("RUS", "RUB"),
    ("SGP", "SGD"),
    ("SVK", "SKK"),
    ("SVN", "SIT"),
    ("SWE", "SEK"),
    ("THA", "THB"),
    ("TUR", "TRY"),
    ("USA", "USD"),
    ("ZAF", "ZAR"),
];

fn money(country: Country, on: Date) -> Option<&'static str> {
    let of = country.iso3();
    if EURO.iter().any(|(c, since)| *c == of && on.year() >= *since) {
        return Some("EUR");
    }
    MONEY.iter().find(|(c, _)| *c == of).map(|(_, m)| *m)
}

/// How much of the seller's money the buyer gets for one unit of his own.
fn exchange(rates: &Rates, seller: &str, buyer: &str) -> Line {
    let of = |currency: &str| -> Option<BTreeMap<Date, f64>> {
        (currency != "EUR").then(|| rates.of(currency).into_iter().collect())
    };
    let points = match (of(seller), of(buyer)) {
        (Some(s), Some(b)) => s.iter().filter_map(|(d, s)| Some((*d, s / b.get(d)?))).collect(),
        (Some(s), None) => s.into_iter().collect(),
        (None, Some(b)) => b.into_iter().map(|(d, b)| (d, 1.0 / b)).collect(),
        (None, None) => vec![],
    };
    Line { name: format!("{seller} for one {buyer}"), unit: seller.into(), points, monthly: false }
}

/// What goods have to do with a price.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tie {
    /// They are what the price is for.
    Are,
    /// They are made of it.
    MadeOf,
    /// It is made of them.
    Give,
}

/// The raw materials with a price at the World Bank, by the first digits of the goods. The longest that fits counts.
const RAW: [(&str, Tie, &[&str]); 73] = [
    ("0201", Tie::Are, &["Beef"]),
    ("0202", Tie::Are, &["Beef"]),
    ("0204", Tie::Are, &["Lamb"]),
    ("0207", Tie::Are, &["Chicken"]),
    ("030617", Tie::Are, &["Shrimps, Mexican"]),
    ("0803", Tie::Are, &["Banana, Europe", "Banana, US"]),
    ("080510", Tie::Are, &["Orange"]),
    ("0901", Tie::Are, &["Coffee, Arabica", "Coffee, Robusta"]),
    ("0902", Tie::Are, &["Tea, avg 3 auctions"]),
    ("1001", Tie::Are, &["Wheat, US HRW"]),
    ("1003", Tie::Are, &["Barley"]),
    ("1005", Tie::Are, &["Maize"]),
    ("1006", Tie::Are, &["Rice, Thai 5%"]),
    ("1007", Tie::Are, &["Sorghum"]),
    ("1201", Tie::Are, &["Soybeans"]),
    ("1202", Tie::Are, &["Groundnuts"]),
    ("1507", Tie::Are, &["Soybean oil"]),
    ("1508", Tie::Are, &["Groundnut oil"]),
    ("1511", Tie::Are, &["Palm oil"]),
    ("151211", Tie::Are, &["Sunflower oil"]),
    ("151219", Tie::Are, &["Sunflower oil"]),
    ("151311", Tie::Are, &["Coconut oil"]),
    ("151319", Tie::Are, &["Coconut oil"]),
    ("151321", Tie::Are, &["Palm kernel oil"]),
    ("151329", Tie::Are, &["Palm kernel oil"]),
    ("1514", Tie::Are, &["Rapeseed oil"]),
    ("1701", Tie::Are, &["Sugar, world"]),
    ("1801", Tie::Are, &["Cocoa"]),
    ("18", Tie::MadeOf, &["Cocoa"]),
    ("230120", Tie::Are, &["Fish meal"]),
    ("2304", Tie::Are, &["Soybean meal"]),
    ("2401", Tie::Are, &["Tobacco, US import u.v."]),
    ("2510", Tie::Are, &["Phosphate rock"]),
    ("2601", Tie::Are, &["Iron ore, cfr spot"]),
    ("2603", Tie::Give, &["Copper"]),
    ("2604", Tie::Give, &["Nickel"]),
    ("2606", Tie::Give, &["Aluminum"]),
    ("2607", Tie::Give, &["Lead"]),
    ("2608", Tie::Give, &["Zinc"]),
    ("2609", Tie::Give, &["Tin"]),
    ("2701", Tie::Are, &["Coal, Australian"]),
    ("2709", Tie::Are, &["Crude oil, average"]),
    ("2710", Tie::MadeOf, &["Crude oil, average"]),
    ("271111", Tie::Are, &["Liquefied natural gas, Japan"]),
    ("271121", Tie::Are, &["Natural gas, Europe", "Natural gas, US"]),
    ("310210", Tie::Are, &["Urea"]),
    ("3103", Tie::Are, &["TSP"]),
    ("310420", Tie::Are, &["Potassium chloride"]),
    ("310530", Tie::Are, &["DAP"]),
    ("4001", Tie::Are, &["Rubber, TSR20"]),
    ("4011", Tie::MadeOf, &["Rubber, TSR20"]),
    ("4403", Tie::Are, &["Logs, Malaysian", "Logs, Cameroon"]),
    ("4407", Tie::Are, &["Sawnwood, Malaysian", "Sawnwood, Cameroon"]),
    ("4412", Tie::Are, &["Plywood"]),
    ("5201", Tie::Are, &["Cotton, A Index"]),
    ("52", Tie::MadeOf, &["Cotton, A Index"]),
    ("7106", Tie::Are, &["Silver"]),
    ("7108", Tie::Are, &["Gold"]),
    ("711011", Tie::Are, &["Platinum"]),
    ("711019", Tie::Are, &["Platinum"]),
    ("72", Tie::MadeOf, &["Iron ore, cfr spot"]),
    ("73", Tie::MadeOf, &["Iron ore, cfr spot"]),
    ("7403", Tie::Are, &["Copper"]),
    ("74", Tie::MadeOf, &["Copper"]),
    ("7502", Tie::Are, &["Nickel"]),
    ("75", Tie::MadeOf, &["Nickel"]),
    ("7601", Tie::Are, &["Aluminum"]),
    ("76", Tie::MadeOf, &["Aluminum"]),
    ("7801", Tie::Are, &["Lead"]),
    ("78", Tie::MadeOf, &["Lead"]),
    ("7901", Tie::Are, &["Zinc"]),
    ("79", Tie::MadeOf, &["Zinc"]),
    ("8001", Tie::Are, &["Tin"]),
];

fn raw(code: Hs6) -> Option<&'static (&'static str, Tie, &'static [&'static str])> {
    RAW.iter().filter(|(digits, ..)| code.as_str().starts_with(digits)).max_by_key(|(digits, ..)| digits.len())
}

/// Files of one's own with series, in the store.
pub const OWN: &str = "own_series";

/// The series of a file of one's own: CSV with a first column `date`, which holds days (`2026-12-28`) or months (`2026-12`),
/// and one column for each series. A name may end with a unit in brackets. An empty field is a missing value.
pub fn own(file: &Document) -> Result<Vec<Line>, Failure> {
    let name = file.provenance.url.trim_start_matches("file:");
    let fail = |what: String| Failure(format!("{name}: {what}"));
    let text = file.text(16 << 20)?;
    let mut rows = text.trim_start_matches('\u{feff}').lines().enumerate().filter(|(_, l)| !l.trim().is_empty());
    let head: Vec<&str> = rows.next().map(|(_, l)| l.split(',').map(str::trim).collect()).unwrap_or_default();
    if head.first() != Some(&"date") || !(2..=51).contains(&head.len()) || head.iter().any(|h| h.is_empty()) {
        return Err(fail("the first line has to be date and then 1 to 50 names, with commas between them".into()));
    }
    if head.iter().collect::<BTreeSet<_>>().len() != head.len() {
        return Err(fail("two columns have the same name".into()));
    }
    let mut monthly = None;
    let mut columns: Vec<BTreeMap<Date, f64>> = vec![BTreeMap::new(); head.len() - 1];
    let mut days = BTreeSet::new();
    for (n, line) in rows {
        let bad = |what: &str| fail(format!("line {}: {what}", n + 1));
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() != head.len() {
            return Err(bad("it has not as many fields as the first line. Numbers have a point and no comma"));
        }
        let (at, month) = match (fields[0].parse::<Month>(), fields[0].parse::<Date>()) {
            (Ok(m), _) => (m.first_day(), true),
            (_, Ok(d)) => (d, false),
            _ => return Err(bad("the date is neither a day such as 2026-12-28 nor a month such as 2026-12")),
        };
        if *monthly.get_or_insert(month) != month {
            return Err(bad("days and months are mixed"));
        }
        if !days.insert(at) {
            return Err(bad("the date is there twice"));
        }
        for (column, field) in columns.iter_mut().zip(&fields[1..]).filter(|(_, f)| !f.is_empty()) {
            let v = number(field.as_bytes()).filter(|v| *v > 0.0);
            column
                .insert(at, v.ok_or_else(|| bad("a value is no number above 0, so it can have no change in percent"))?);
        }
    }
    let line = |(name, points): (&&str, BTreeMap<Date, f64>)| {
        let unit = name.strip_suffix(')').and_then(|n| n.rsplit_once('(')).map(|(n, u)| (n.trim(), u.trim()));
        let (name, unit) = unit.filter(|(n, u)| !n.is_empty() && !u.is_empty()).unwrap_or((name, "as in the file"));
        let points: Vec<(Date, f64)> = points.into_iter().collect();
        Line { name: name.into(), unit: unit.into(), points, monthly: monthly == Some(true) }
    };
    Ok(head[1..].iter().zip(columns).map(line).collect())
}

/// What there is to look at beside the model.
#[derive(Clone, Debug, Default)]
pub struct Markets {
    pub rates: Option<Rates>,
    pub prices: Option<Prices>,
    pub own: Vec<(Vec<Line>, Provenance)>,
}

/// What came of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    pub benchmarks: Vec<Benchmark>,
    /// What could not be looked at, and why.
    pub notes: Vec<String>,
    /// The documents behind the numbers.
    pub sources: Vec<Provenance>,
}

/// Looks up what markets did around the day on which a shock took effect: the money of both countries, the raw materials
/// with the largest trade among the touched goods, and one's own series. At most `most` of each.
pub fn seen(markets: &Markets, shock: &PolicyShock, touched: &[Touched], most: usize) -> Seen {
    let on = day(shock.timestamp_utc);
    let mut out = Seen::default();
    // By what is wrong with them.
    let mut gaps: Vec<(String, Vec<String>)> = Vec::new();
    let mut take = |line: &Line, why: String, source: &Provenance| match line.benchmark(on, why) {
        Ok(b) => {
            out.benchmarks.push(b);
            if !out.sources.contains(source) {
                out.sources.push(source.clone());
            }
        }
        Err(e) => match gaps.iter_mut().find(|g| g.0 == e) {
            Some(g) => g.1.push(line.name.clone()),
            None => gaps.push((e, vec![line.name.clone()])),
        },
    };
    let mut notes = Vec::new();
    match &markets.rates {
        None => notes.push(
            "The exchange rates of the ECB are not stored here, so the money of both countries was not looked at.",
        ),
        Some(rates) => {
            // By the two currencies, with the trade behind them. The other way round it is the same rate.
            let mut pairs: Vec<(&str, &str, Country, u64)> = Vec::new();
            for flow in shock.flows() {
                let (seller, buyer) = (money(flow.origin, on), money(flow.destination, on));
                let (Some(s), Some(b)) = (seller, buyer) else {
                    notes.push("The ECB has no rate for the money of one of the two countries.");
                    continue;
                };
                let on_this_way = |t: &&Touched| (t.origin, t.destination) == (flow.origin, flow.destination);
                let usd: u64 = touched.iter().filter(on_this_way).map(|t| t.usd).sum();
                match pairs.iter_mut().find(|p| (p.0, p.1) == (s, b) || (p.0, p.1) == (b, s)) {
                    _ if s == b => {}
                    Some(p) => p.3 += usd,
                    None => pairs.push((s, b, flow.origin, usd)),
                }
            }
            // Of the many currencies in the European Union only those with a part of the trade that is worth a look.
            let all: u64 = pairs.iter().map(|p| p.3).sum();
            pairs.retain(|p| all == 0 || p.3 >= all / 20);
            pairs.sort_by_key(|p| std::cmp::Reverse(p.3));
            for (s, b, seller, _) in pairs.into_iter().take(most) {
                let why = format!(
                    "The more {s} for one {b}, the cheaper goods from {} become for buyers who pay in {b}. That can take back a \
                     part of a duty.",
                    seller.name()
                );
                take(&exchange(rates, s, b), why, &rates.source);
            }
        }
    }
    match &markets.prices {
        None => notes.push("The World Bank's prices of raw materials are not stored here, so they were not looked at."),
        Some(prices) => {
            // By name: the trade behind it, and the goods of the largest trade with their tie to it.
            let mut wanted: BTreeMap<&str, (u64, u64, String)> = BTreeMap::new();
            for t in touched {
                let Some((digits, tie, names)) = raw(t.code) else { continue };
                for name in *names {
                    let why = match tie {
                        Tie::Are => format!("The shock names these goods: HS {digits}."),
                        Tie::MadeOf => format!("The shock names goods that are made of it: HS {digits}."),
                        Tie::Give => format!("The shock names what it is made of: HS {digits}."),
                    };
                    let there = wanted.entry(name).or_default();
                    there.0 += t.usd;
                    if there.2.is_empty() || t.usd > there.1 {
                        (there.1, there.2) = (t.usd, why);
                    }
                }
            }
            if wanted.is_empty() {
                notes.push("The World Bank has no price for these goods or for what they are made of.");
            }
            let mut wanted: Vec<_> = wanted.into_iter().collect();
            wanted.sort_by_key(|(name, (usd, ..))| (std::cmp::Reverse(*usd), *name));
            for (name, (_, _, why)) in wanted.into_iter().take(most) {
                let Some(p) = prices.of(name) else {
                    notes.push("The World Bank's file no longer has a price for some of these goods.");
                    continue;
                };
                let points = p.months.iter().map(|(m, v)| (m.first_day(), *v)).collect();
                let line = Line { name: p.name.clone(), unit: p.unit.clone(), points, monthly: true };
                take(&line, why, &prices.source);
            }
        }
    }
    for (lines, source) in &markets.own {
        let file = source.url.trim_start_matches("file:");
        for line in lines.iter().take(most) {
            take(line, format!("From your own file {file}."), source);
        }
    }
    notes.dedup();
    out.notes = notes.into_iter().map(String::from).collect();
    for (why, names) in gaps {
        out.notes.push(format!("For a look at the markets there is {why}: {}.", names.join("; ")));
    }
    if !out.benchmarks.is_empty() {
        out.notes.push(
            "What markets did stands beside the model and does not go into it. Prices often move when a measure is announced, \
             not when it takes effect, and many other things move them too."
                .into(),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::document;

    fn d(day: &str) -> Date {
        day.parse().unwrap()
    }

    fn daily(from: &str, values: impl IntoIterator<Item = f64>) -> Line {
        let begin = d(from);
        let points = values.into_iter().enumerate().map(|(n, v)| (begin.checked_add((n as i64).days()).unwrap(), v));
        Line { name: "x".into(), unit: "u".into(), points: points.collect(), monthly: false }
    }

    fn monthly(from: &str, values: impl IntoIterator<Item = f64>) -> Line {
        let begin: Month = from.parse().unwrap();
        let points = values.into_iter().enumerate().map(|(n, v)| (begin.plus(n as i32).unwrap().first_day(), v));
        Line { name: "x".into(), unit: "u".into(), points: points.collect(), monthly: true }
    }

    /// The names of the World Bank change now and then. See `tests/real.rs` for the folder.
    #[test]
    #[ignore = "needs the real files"]
    fn every_raw_material_has_a_price() {
        let folder = std::env::var_os("DRAGONFLY_DATA").expect("DRAGONFLY_DATA is the folder with the real files");
        let file = std::path::Path::new(&folder).join("worldbank/CMO-Historical-Data-Monthly.xlsx");
        let prices = Prices::read(&document(&std::fs::read(file).unwrap())).unwrap();
        let mut ended = BTreeSet::new();
        for (digits, _, names) in RAW {
            for name in names {
                let p = prices.of(name).unwrap_or_else(|| panic!("{digits}: there is no {name}"));
                if p.months.last().unwrap().0 < "2026-01".parse().unwrap() {
                    ended.insert(*name);
                }
            }
        }
        // They are still good for a look at older shocks.
        assert_eq!(ended.into_iter().collect::<Vec<_>>(), ["Barley", "Shrimps, Mexican", "Sorghum"]);
    }

    #[test]
    fn days_before_and_after() {
        // One unit more on every day.
        let l = daily("2025-01-01", (0..100).map(|n| 100.0 + f64::from(n)));
        let a = l.around(d("2025-02-01")).unwrap();
        // The day itself is neither before nor after.
        assert_eq!(a.before, Quote { at: "2025-01-31".into(), value: 130.0 });
        assert_eq!(a.after, Quote { at: "2025-03-03".into(), value: 161.0 });
        assert!((a.change_pct - (161.0 / 130.0 - 1.0) * 100.0).abs() < 1e-12);
        assert!(a.usual_pct.known().is_none(), "31 days before cannot say what is usual within 31 days");
        // The series ends before the 30 days are over.
        assert_eq!(l.around(d("2025-04-01")).unwrap().after.at, "2025-04-10");
        assert!(l.around(d("2025-04-10")).unwrap_err().contains("no value after"));
        assert!(l.around(d("2025-04-11")).unwrap_err().contains("no value after"));
        assert!(l.around(d("2025-06-01")).unwrap_err().contains("shortly before"), "it ended long ago");
        assert!(l.around(d("2025-01-01")).unwrap_err().contains("shortly before"));
    }

    #[test]
    fn months_before_and_after() {
        let l = monthly("2023-01", (0..36).map(|n| 100.0 + f64::from(n % 2)));
        let a = l.around(d("2025-04-02")).unwrap();
        assert_eq!((a.before.at.as_str(), a.after.at.as_str()), ("2025-03", "2025-05"), "April is neither");
        // From one month to the one after the next nothing ever changes here.
        assert_eq!((a.change_pct, a.usual_pct), (0.0, Maybe::Known(0.0)));
        let a = l.around(d("2025-07-01")).unwrap();
        assert_eq!((a.before.at.as_str(), a.after.at.as_str()), ("2025-06", "2025-07"), "all of July is after");
        assert!((a.change_pct + 100.0 / 101.0).abs() < 1e-12);
        assert!((a.usual_pct.into_known().unwrap() - 1.0).abs() < 0.05);
        assert!(l.around(d("2025-12-02")).unwrap_err().contains("no value after"), "January is not there yet");
    }

    /// The same gap in many series is said once.
    #[test]
    fn what_is_missing_is_one_sentence() {
        let old = daily("2020-01-01", [1.0, 2.0]);
        let other = Line { name: "Crude oil, average".into(), ..old.clone() };
        let markets = Markets { own: vec![(vec![old, other], document(b"x").provenance)], ..Markets::default() };
        let shock = crate::testing::shock(dragonfly_core::Instrument::Sanction, dragonfly_core::Magnitude::Ban);
        let s = seen(&markets, &shock, &[], 5);
        let gap = "For a look at the markets there is no value shortly before 2025-07-01: x; Crude oil, average.";
        assert!(
            s.benchmarks.is_empty() && s.notes.iter().filter(|n| n.contains("no value")).eq([gap]),
            "{:?}",
            s.notes
        );
    }

    /// What is usual is the standard deviation of the changes over the same time.
    #[test]
    fn what_is_usual() {
        let mut v = 100.0;
        // Up by 3 % and down by 1 %, in turns.
        let l = monthly(
            "2020-01",
            (0..60).map(|n| {
                v *= if n % 2 == 0 { 1.03 } else { 0.99 };
                v
            }),
        );
        let a = l.around(d("2024-02-01")).unwrap();
        assert_eq!((a.before.at.as_str(), a.after.at.as_str()), ("2024-01", "2024-02"));
        // 24 changes of 3 and -1: the mean is 1 and every one is 2 away from it.
        let right = (24.0 * 4.0_f64 / 23.0).sqrt();
        assert!((a.usual_pct.into_known().unwrap() - right).abs() < 1e-9);
    }

    #[test]
    fn the_money_of_a_country_on_a_day() {
        let of = |c: &str, day: &str| money(c.parse().unwrap(), d(day));
        assert_eq!(of("HRV", "2022-12-31"), Some("HRK"));
        assert_eq!(of("HRV", "2023-01-01"), Some("EUR"));
        assert_eq!(of("BGR", "2025-12-31"), Some("BGN"));
        assert_eq!((of("DEU", "2024-05-05"), of("ZAF", "2024-05-05")), (Some("EUR"), Some("ZAR")));
        assert_eq!(of("VNM", "2024-05-05"), None);
        for (c, _) in EURO.iter().map(|(c, y)| (c, y.to_string())).chain(MONEY.iter().map(|(c, m)| (c, m.to_string())))
        {
            assert!(c.parse::<Country>().is_ok(), "{c}");
        }
    }

    #[test]
    fn crossing_two_rates() {
        let zip = |text: &str| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            zip.start_file("eurofxref-hist.csv", zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
            Rates::read(&document(&zip.finish().unwrap().into_inner())).unwrap()
        };
        let r = zip("Date,USD,CNY,\n2025-01-03,1.25,N/A,\n2025-01-02,1.25,7.5,\n");
        let l = exchange(&r, "CNY", "USD");
        assert_eq!((l.name.as_str(), &l.points[..]), ("CNY for one USD", &[(d("2025-01-02"), 6.0)][..]));
        assert_eq!(exchange(&r, "USD", "EUR").points.len(), 2);
        assert_eq!(exchange(&r, "EUR", "USD").points[0].1, 0.8);
    }

    #[test]
    fn the_raw_material_of_goods() {
        let of = |c: &str| raw(c.parse().unwrap()).map(|r| (r.0, r.1, r.2[0]));
        assert_eq!(of("740311"), Some(("7403", Tie::Are, "Copper")));
        assert_eq!(of("740811"), Some(("74", Tie::MadeOf, "Copper")));
        assert_eq!(of("271121"), Some(("271121", Tie::Are, "Natural gas, Europe")));
        assert_eq!(of("271112"), None, "propane is no natural gas");
        assert_eq!(of("854231"), None);
        for (i, (digits, ..)) in RAW.iter().enumerate() {
            assert!([2, 4, 6].contains(&digits.len()) && RAW[..i].iter().all(|r| r.0 != *digits), "{digits}");
        }
    }

    #[test]
    fn a_file_of_ones_own() {
        let read = |t: &str| own(&document(t.as_bytes())).map_err(|e| e.0);
        let l = read("\u{feff}date, Chips (index) ,Ships\r\n2026-01,100.5,\r\n2025-12,99,7\r\n\r\n").unwrap();
        assert_eq!((l[0].name.as_str(), l[0].unit.as_str(), l[0].monthly), ("Chips", "index", true));
        assert_eq!(l[0].points, [(d("2025-12-01"), 99.0), (d("2026-01-01"), 100.5)]);
        assert_eq!((l[1].unit.as_str(), l[1].points.len()), ("as in the file", 1));
        for (text, why) in [
            ("", "first line"),
            ("day,x\n", "first line"),
            ("date\n2026-01\n", "first line"),
            ("date,x,x\n", "same name"),
            ("date,x\n2026-01,1,5\n", "Numbers have a point"),
            ("date,x\n1/2/2026,1\n", "neither a day"),
            ("date,x\n2026-01,1\n2026-01-05,1\n", "mixed"),
            ("date,x\n2026-01,1\n2026-01,1\n", "twice"),
            ("date,x\n2026-01,-1\n", "above 0"),
            ("date,x\n2026-01,inf\n", "above 0"),
        ] {
            assert!(read(text).unwrap_err().contains(why), "{text:?}");
        }
        assert!(own(&document(&[0xff, 0xfe, 0x00])).is_err());
    }
}
