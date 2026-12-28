//! How often does the detector find something where nothing is known to have happened? And how often does it find something
//! that has?
//!
//! It lets the detector judge eighty goods drawn by lot, for three countries that export them, at every third month from
//! 2011 to 2021, as if a measure had come into force there. Then it does so again with a part of the trade made to go
//! through a member state of the EU, and twice more as if some countries published nothing. The data are from Eurostat and
//! need no key:
//!
//! ```text
//! cargo run --release -p dragonfly-trace --example calibrate -- FOLDER
//! ```
//!
//! FOLDER keeps the answers of Eurostat: about 1,100 questions and two hours the first time, none after that. Five
//! tables are written there. The program is built with four of them, src/chance.csv and those beside it; the fifth one is in
//! docs/calibration.md.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use dragonfly_core::{
    Country, Failure, Hs6, HsRevision, Maybe, Month, Period, Side, Store, Strength, TradeSeries, Web,
};
use dragonfly_trace::Stop;
use dragonfly_trace::chance::spans;
use dragonfly_trace::comext::{Comext, Question, is_member};
use dragonfly_trace::field::{Field, Sellers};
use dragonfly_trace::freight::Freight;
use dragonfly_trace::mirror::Mirror;
use dragonfly_trace::rates::Rates;
use dragonfly_trace::surge::Change;
use dragonfly_trace::table::Table;

const GOODS: &str = include_str!("goods.txt");
/// A large, a middle and a small exporter.
const ORIGINS: [&str; 3] = ["DEU", "ITA", "CZE"];
/// Countries outside of the EU to which its members sell most goods.
const TARGETS: [&str; 8] = ["USA", "CHN", "RUS", "CHE", "TUR", "UKR", "NOR", "ARE"];
/// Months from one date to the next.
const STEP: usize = 3;
const LONGEST: usize = 12;
/// In so many months of the baseline the origin has to have sold the good to the destination.
const SOLD_IN: usize = 6;
/// How much of what the direct trade has lost is made to go through one country, and how many months are judged then.
const SHARES: [f64; 5] = [0.05, 0.1, 0.2, 0.5, 1.0];
const WATCHED: [usize; 4] = [1, 3, 6, 12];

/// What came out at all dates together.
#[derive(Clone, Copy, Default)]
struct Tally {
    dates: f64,
    /// Countries with trade in the baseline: all, flagged, passed the first leg, passed both.
    traded: [f64; 4],
    /// Countries without.
    new: [f64; 4],
    /// Ratios of absorption, summed over the dates: of all that is flagged, of what passed, of what passed both.
    ratios: [f64; 3],
    /// Dates at which the direct trade may not have been lost: a part of the good may only have become a secret.
    secret: f64,
}

impl Tally {
    fn add(&mut self, o: &Tally) {
        self.dates += o.dates;
        self.traded.iter_mut().zip(o.traded).for_each(|(a, b)| *a += b);
        self.new.iter_mut().zip(o.new).for_each(|(a, b)| *a += b);
        self.ratios.iter_mut().zip(o.ratios).for_each(|(a, b)| *a += b);
        self.secret += o.secret;
    }

    /// One date for one destination. Nothing if the direct trade is not there, or did not fall.
    fn judge(&mut self, field: &Field, baseline: Period, judged: Period) {
        if !is_sold(&field.direct, baseline) {
            return;
        }
        let Ok(j) = field.judge(baseline, judged) else { return };
        let drop = -j.direct.rise();
        if drop <= 0.0 {
            return;
        }
        self.dates += 1.0;
        self.traded[0] += j.tested as f64;
        self.new[0] += j.without_trade as f64;
        self.secret += f64::from(u8::from(j.secret.is_some()));
        let mut ratios = [0.0; 3];
        for f in &j.findings {
            let row = if f.legs.first.highest > 0.0 { &mut self.traded } else { &mut self.new };
            let passed = !f.checks.first_leg().contains(&Some(false));
            let both = f.strength() == Strength::Strong;
            for (i, yes) in [true, passed, both].into_iter().enumerate().filter(|(_, yes)| *yes) {
                row[i + 1] += f64::from(u8::from(yes));
                ratios[i] += if i == 2 { f.absorption.central } else { f.legs.first.rise() / drop };
            }
        }
        self.ratios.iter_mut().zip(ratios).for_each(|(sum, r)| *sum += r.min(1.0));
    }
}

/// Whether there was enough direct trade in the baseline to lose something.
fn is_sold(direct: &TradeSeries, baseline: Period) -> bool {
    let traded = |m: &Month| direct.at(*m).is_some_and(|m| m.usd.known().is_some_and(|v| *v > 0.0));
    baseline.months().filter(traded).count() >= SOLD_IN
}

/// How often a country would be half seen, if no third country published what it got.
#[derive(Clone, Copy, Default)]
struct Halves {
    dates: f64,
    /// Countries that sold something to the destination in the baseline: all, flagged, half seen.
    traded: [f64; 3],
    /// Countries that sold nothing.
    new: [f64; 3],
    /// Dates at which nobody would know how much came back, because so much can have come through those.
    hidden: f64,
}

impl Halves {
    fn add(&mut self, o: &Halves) {
        self.dates += o.dates;
        self.traded.iter_mut().zip(o.traded).for_each(|(a, b)| *a += b);
        self.new.iter_mut().zip(o.new).for_each(|(a, b)| *a += b);
        self.hidden += o.hidden;
    }

    fn judge(&mut self, direct: &TradeSeries, sales: &[TradeSeries], baseline: Period, judged: Period) {
        let Some(direct) =
            Change::of_usd(direct, baseline, judged).ok().filter(|c| c.rise() < 0.0 && is_sold(direct, baseline))
        else {
            return;
        };
        let sellers = Sellers::judge(&direct, sales, baseline, judged);
        self.dates += 1.0;
        self.traded[0] += sellers.tested as f64;
        self.new[0] += sellers.without_trade as f64;
        for (_, half) in &sellers.found {
            let row = if half.legs.first.highest > 0.0 { &mut self.traded } else { &mut self.new };
            row[1] += 1.0;
            row[2] += f64::from(u8::from(half.passed));
        }
        self.hidden += f64::from(u8::from(sellers.hide_the_ratio()));
    }
}

/// How often goods are found that were made to go through a member state of the EU, drawn by lot.
#[derive(Clone, Copy, Default)]
struct Planted {
    ways: f64,
    /// How many of them were flagged, passed the first leg, passed both.
    found: [f64; 3],
}

impl Planted {
    fn add(&mut self, o: &Planted) {
        self.ways += o.ways;
        self.found.iter_mut().zip(o.found).for_each(|(a, b)| *a += b);
    }

    fn judge(&mut self, field: &Field, lot: usize, share: f64, baseline: Period, judged: Period) {
        let Some(field) = planted(field, lot % field.ways.len().max(1), share, baseline, judged) else { return };
        let Ok(j) = field.judge(baseline, judged) else { return };
        // A tenth of one very large month can still be more than the mean of the year.
        if j.direct.rise() >= 0.0 {
            return;
        }
        self.ways += 1.0;
        let there = field.ways[lot % field.ways.len()].country;
        if let Some(f) = j.findings.iter().find(|f| f.country == there) {
            let passed = !f.checks.first_leg().contains(&Some(false));
            for (sum, yes) in self.found.iter_mut().zip([true, passed, f.strength() == Strength::Strong]) {
                *sum += f64::from(u8::from(yes));
            }
        }
    }
}

/// The same trade, but from the first judged month on the origin sells the destination a tenth of what it sold a year
/// before, and this share of the rest goes through one of the ways: half as much in the second month, all from the third on,
/// and a month later it is sent on. `None` where the direct trade was too small or is not known.
fn planted(field: &Field, way: usize, share: f64, baseline: Period, judged: Period) -> Option<Field> {
    let year: Vec<(f64, f64)> = baseline
        .months()
        .map(|m| field.direct.at(m).and_then(|t| Some((*t.usd.known()?, *t.kg.known()?))))
        .collect::<Option<_>>()?;
    if year.iter().filter(|(usd, _)| *usd > 0.0).count() < SOLD_IN || field.ways.is_empty() {
        return None;
    }
    let mut field = field.clone();
    let add = |s: &mut TradeSeries, month: Month, usd: f64, kg: f64| {
        for t in s.months.iter_mut().filter(|t| t.month == month) {
            t.usd = t.usd.clone().map(|v| v + usd);
            t.kg = t.kg.clone().map(|v| v + kg);
        }
    };
    let mut before = (0.0, 0.0);
    for (i, month) in judged.months().enumerate() {
        let (usd, kg) = year[i % year.len()];
        for t in field.direct.months.iter_mut().filter(|t| t.month == month) {
            (t.usd, t.kg) = (Maybe::Known(usd * 0.1), Maybe::Known(kg * 0.1));
        }
        let part = if judged.len() > 2 { share * 0.9 * (i as f64 / 2.0).min(1.0) } else { share * 0.9 };
        add(&mut field.ways[way].first, month, usd * part, kg * part);
        add(&mut field.ways[way].second[0], month, before.0, before.1);
        before = (usd * part, kg * part);
    }
    Some(field)
}

/// How often two reports of the same trade differ by more than freight explains.
#[derive(Clone, Copy, Default)]
struct Gaps {
    pairs: f64,
    flagged: f64,
    /// These two always differed that much.
    usual: f64,
    /// Every check passed or could not be made.
    moderate: f64,
    strong: f64,
}

impl Gaps {
    fn add(&mut self, o: &Gaps) {
        self.pairs += o.pairs;
        self.flagged += o.flagged;
        self.usual += o.usual;
        self.moderate += o.moderate;
        self.strong += o.strong;
    }

    fn judge(&mut self, m: &Mirror) {
        self.pairs += 1.0;
        if m.is_flagged() {
            self.flagged += 1.0;
            self.usual += f64::from(u8::from(m.unusual == Some(false)));
            let s = m.checks().strength();
            self.moderate += f64::from(u8::from(s >= Strength::Moderate));
            self.strong += f64::from(u8::from(s == Strength::Strong));
        }
    }
}

/// Months between the baseline and the judged ones, and how many are judged.
type Row = (usize, usize);

/// What came out for one good, or for all of them.
struct Found {
    /// By row: ways through all countries, of which only the first leg is known here.
    first_leg: Vec<Tally>,
    /// By row: ways through member states of the EU, of which both legs are.
    both_legs: Vec<Tally>,
    /// The two again for each origin, for six judged months right after the baseline.
    by_origin: Vec<[Tally; 2]>,
    /// By the number of judged months.
    gaps: Vec<Gaps>,
    /// By `WATCHED` and `SHARES`.
    planted: [[Planted; SHARES.len()]; WATCHED.len()],
    /// By row: the same ways from Germany through member states, as the seller and as the buyers report them.
    sides: Vec<[Tally; 2]>,
    /// By row.
    halves: Vec<Halves>,
}

impl Found {
    fn new() -> Found {
        Found {
            first_leg: vec![Tally::default(); rows().len()],
            both_legs: vec![Tally::default(); rows().len()],
            by_origin: vec![[Tally::default(); 2]; ORIGINS.len()],
            gaps: vec![Gaps::default(); LONGEST],
            planted: Default::default(),
            sides: vec![[Tally::default(); 2]; rows().len()],
            halves: vec![Halves::default(); rows().len()],
        }
    }

    fn add(&mut self, o: &Found) {
        self.first_leg.iter_mut().zip(&o.first_leg).for_each(|(a, b)| a.add(b));
        self.both_legs.iter_mut().zip(&o.both_legs).for_each(|(a, b)| a.add(b));
        self.by_origin.iter_mut().flatten().zip(o.by_origin.iter().flatten()).for_each(|(a, b)| a.add(b));
        self.gaps.iter_mut().zip(&o.gaps).for_each(|(a, b)| a.add(b));
        self.planted.iter_mut().flatten().zip(o.planted.iter().flatten()).for_each(|(a, b)| a.add(b));
        self.sides.iter_mut().flatten().zip(o.sides.iter().flatten()).for_each(|(a, b)| a.add(b));
        self.halves.iter_mut().zip(&o.halves).for_each(|(a, b)| a.add(b));
    }
}

fn rows() -> Vec<Row> {
    (0..=LONGEST).flat_map(|gap| (1..=LONGEST).map(move |months| (gap, months))).collect()
}

fn whole() -> Period {
    "2010..2021".parse().expect("twelve years")
}

/// Every date for these rows: the number of the row, the baseline and the judged months.
fn dates(rows: &[Row]) -> Vec<(usize, Period, Period)> {
    let first: Month = "2010-12".parse().expect("a month");
    let ends: Vec<Month> =
        (0..).map_while(|n| first.plus(n * STEP as i32)).take_while(|m| whole().contains(*m)).collect();
    let all = rows.iter().enumerate().flat_map(|(i, &(gap, months))| {
        ends.iter().filter_map(move |e| spans(*e, gap, months).map(|(b, j)| (i, b, j)))
    });
    all.filter(|(_, _, j)| whole().contains(j.last())).collect()
}

fn country(iso3: &str) -> Country {
    iso3.parse().expect("a country")
}

fn table(web: &Web, rates: &Rates, good: Hs6) -> Result<Table, Stop> {
    let q = |side, reporter, partners: &[&str]| Question {
        good,
        side,
        reporter,
        partners: partners.iter().map(|c| country(c)).collect(),
    };
    let mut questions = vec![q(Side::Exporter, None, &TARGETS), q(Side::Importer, None, &["DEU"])];
    for side in [Side::Exporter, Side::Importer] {
        questions.extend(ORIGINS.map(|c| q(side, Some(country(c)), &[])));
    }
    // All eighty codes hold the same goods in HS 2012 and 2017. Six of them held others before, and those months are unknown.
    let mut table = Table::new(good, HsRevision::Hs2017);
    for q in &questions {
        table.add_comext(Comext::fetch(web, q)?, rates);
    }
    Ok(table)
}

/// The six countries to which a country sold most of the good in all years together, or from which it bought most.
fn largest(table: &Table, of: Country, side: Side) -> Vec<Country> {
    let (partners, flow): (_, &dyn Fn(Country) -> TradeSeries) = match side {
        Side::Exporter => (table.receivers(of, side, whole()), &|c| table.flow(of, c, side, whole())),
        Side::Importer => (table.senders(of, whole()), &|c| table.flow(c, of, side, whole())),
    };
    let traded = |c: Country| -> f64 { flow(c).months.iter().filter_map(|m| m.usd.known()).sum() };
    let mut all: Vec<(f64, Country)> = partners.into_iter().map(|c| (traded(c), c)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    all.into_iter().take(6).map(|(_, c)| c).collect()
}

/// Judges one good at all dates.
fn judge(table: &Table) -> Found {
    let mut found = Found::new();
    let rows = rows();
    let dates_of_all = dates(&rows);
    // A small generator of numbers that starts anew for every good, so that everybody draws the same lots.
    let mut lot = table.good().to_string().parse::<usize>().unwrap_or(1);
    for (o, origin) in ORIGINS.map(country).into_iter().enumerate() {
        let judge = |field: &Field, sums: &mut [Tally], six: &mut Tally| {
            for (i, b, j) in &dates_of_all {
                let mut t = Tally::default();
                t.judge(field, *b, *j);
                sums[*i].add(&t);
                if rows[*i] == (0, 6) {
                    six.add(&t);
                }
            }
        };
        for destination in largest(table, origin, Side::Exporter) {
            let field = Field::of(table, origin, destination, Side::Exporter, whole());
            judge(&field, &mut found.first_leg, &mut found.by_origin[o][0]);
        }
        for destination in TARGETS.map(country) {
            let mut field = Field::of(table, origin, destination, Side::Exporter, whole());
            field.ways.retain(|w| is_member(w.country));
            judge(&field, &mut found.both_legs, &mut found.by_origin[o][1]);
            for (months, planted) in WATCHED.into_iter().zip(&mut found.planted) {
                for (_, b, j) in dates(&[(0, months)]) {
                    lot = lot.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
                    for (share, sum) in SHARES.into_iter().zip(planted.iter_mut()) {
                        sum.judge(&field, lot >> 8, share, b, j);
                    }
                }
            }
        }
    }
    for buyer in ORIGINS.map(country) {
        let sellers = table.senders(buyer, whole());
        let bought = |from| table.flow(from, buyer, Side::Importer, whole());
        for origin in largest(table, buyer, Side::Importer) {
            let sales: Vec<TradeSeries> = sellers.iter().filter(|c| **c != origin).map(|c| bought(*c)).collect();
            let direct = bought(origin);
            for (i, b, j) in &dates_of_all {
                found.halves[*i].judge(&direct, &sales, *b, *j);
            }
        }
    }
    let origin = country("DEU");
    for destination in table.receivers(origin, Side::Importer, whole()) {
        for (n, side) in [Side::Exporter, Side::Importer].into_iter().enumerate() {
            let mut field = Field::of(table, origin, destination, side, whole());
            field.ways.retain(|w| is_member(w.country));
            for (i, b, j) in &dates_of_all {
                found.sides[*i][n].judge(&field, *b, *j);
            }
        }
    }
    for importer in table.receivers(origin, Side::Importer, whole()) {
        let sent = table.flow(origin, importer, Side::Exporter, whole());
        let arrived = table.flow(origin, importer, Side::Importer, whole());
        let freight = Freight::of(&table.freight_by_importer(), importer).range;
        for (months, gaps) in (1..).zip(&mut found.gaps) {
            for (_, b, j) in dates(&[(0, months)]) {
                if let Ok(m) = Mirror::of(&sent, &arrived, b, j, freight) {
                    gaps.judge(&m);
                }
            }
        }
    }
    found
}

/// All goods, a few at a time. What came out is added up in their order, so that the last digit is the same every time.
fn all(folder: &Path, goods: &[Hs6]) -> Result<Found, Failure> {
    let next = AtomicUsize::new(0);
    let work = || -> Result<Vec<(usize, Found)>, Failure> {
        let store = Store::open(folder)?;
        let web = Web::new(&store);
        let rates = Rates::fetch(&web)?;
        let mut out = Vec::new();
        loop {
            let n = next.fetch_add(1, Ordering::Relaxed);
            let Some(good) = goods.get(n) else { return Ok(out) };
            eprintln!("{good}, {} of {}", n + 1, goods.len());
            out.push((n, judge(&table(&web, &rates, *good)?)));
        }
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get().min(4));
    let mut parts = std::thread::scope(|s| {
        let started: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
        let mut parts = Vec::new();
        for t in started {
            parts.extend(t.join().map_err(|_| Failure::from("a thread has ended by an error of the program"))??);
        }
        Ok::<_, Failure>(parts)
    })?;
    parts.sort_by_key(|(n, _)| *n);
    let mut sum = Found::new();
    parts.iter().for_each(|(_, f)| sum.add(f));
    Ok(sum)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args().nth(1).ok_or("name a folder for the answers of Eurostat")?;
    let folder = Path::new(&folder);
    let goods: Vec<Hs6> = GOODS.lines().filter(|l| !l.starts_with('#')).map(|l| l.parse()).collect::<Result<_, _>>()?;
    let found = all(folder, &goods)?;
    let mut out = std::fs::File::create(folder.join("chance.csv"))?;
    writeln!(
        out,
        "gap,months,dates,tested,flagged,passed,new_tested,new_flagged,new_passed,ratio_flagged,ratio_passed,\
         both_dates,both_tested,both_passed,both_new_tested,both_new_passed,both_ratio,secret"
    )?;
    for (((gap, months), a), b) in rows().iter().zip(&found.first_leg).zip(&found.both_legs) {
        let mean = |sum: f64, dates: f64| format!("{:.5}", sum / dates.max(1.0));
        let row = [
            gap.to_string(),
            months.to_string(),
            a.dates.to_string(),
            a.traded[0].to_string(),
            a.traded[1].to_string(),
            a.traded[2].to_string(),
            a.new[0].to_string(),
            a.new[1].to_string(),
            a.new[2].to_string(),
            mean(a.ratios[0], a.dates),
            mean(a.ratios[1], a.dates),
            b.dates.to_string(),
            b.traded[0].to_string(),
            b.traded[3].to_string(),
            b.new[0].to_string(),
            b.new[3].to_string(),
            mean(b.ratios[2], b.dates),
            a.secret.to_string(),
        ];
        writeln!(out, "{}", row.join(","))?;
    }
    let mut out = std::fs::File::create(folder.join("chance_gaps.csv"))?;
    writeln!(out, "months,pairs,flagged,usual,moderate,strong")?;
    for (i, g) in found.gaps.iter().enumerate() {
        writeln!(out, "{},{},{},{},{},{}", i + 1, g.pairs, g.flagged, g.usual, g.moderate, g.strong)?;
    }
    let mut out = std::fs::File::create(folder.join("chance_found.csv"))?;
    writeln!(out, "months,share,ways,flagged,passed,both")?;
    for (months, of_months) in WATCHED.iter().zip(&found.planted) {
        for (share, p) in SHARES.iter().zip(of_months) {
            writeln!(out, "{months},{share},{},{},{},{}", p.ways, p.found[0], p.found[1], p.found[2])?;
        }
    }
    let mut out = std::fs::File::create(folder.join("chance_halves.csv"))?;
    writeln!(out, "gap,months,dates,tested,flagged,passed,new_tested,new_flagged,new_passed,hidden")?;
    for ((gap, months), h) in rows().iter().zip(&found.halves) {
        let [a, b, c] = h.traded;
        let [d, e, f] = h.new;
        writeln!(out, "{gap},{months},{},{a},{b},{c},{d},{e},{f},{}", h.dates, h.hidden)?;
    }
    let mut out = std::fs::File::create(folder.join("chance_sides.csv"))?;
    let names = "dates,tested,flagged,passed,new_tested,new_flagged,new_passed,ratio_flagged,ratio_passed";
    writeln!(out, "gap,months,{names},buyers_{}", names.replace(',', ",buyers_"))?;
    for ((gap, months), sides) in rows().iter().zip(&found.sides) {
        let said = sides.each_ref().map(|t| {
            let ([a, b, c, _], [d, e, f, _]) = (t.traded, t.new);
            let mean = |sum: f64| sum / t.dates.max(1.0);
            format!("{},{a},{b},{c},{d},{e},{f},{:.5},{:.5}", t.dates, mean(t.ratios[0]), mean(t.ratios[1]))
        });
        writeln!(out, "{gap},{months},{}", said.join(","))?;
    }
    for (o, [a, b]) in ORIGINS.iter().zip(&found.by_origin) {
        let per_hundred = |n: f64, of: f64| 100.0 * n / of.max(1.0);
        println!(
            "{o}, six judged months: {} dates, of 100 tested {:.2} flagged, {:.2} passed; through member states {} dates, {:.4} passed both",
            a.dates,
            per_hundred(a.traded[1], a.traded[0]),
            per_hundred(a.traded[2], a.traded[0]),
            b.dates,
            per_hundred(b.traded[3], b.traded[0])
        );
    }
    Ok(())
}
