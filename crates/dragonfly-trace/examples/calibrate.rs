//! How often does the detector find something where nothing is known to have happened?
//!
//! It lets the detector judge eighty goods drawn by lot, for three countries that export them, at every third month from
//! 2011 to 2021, as if a measure had come into force there. The data are from Eurostat and need no key:
//!
//! ```text
//! cargo run --release -p dragonfly-trace --example calibrate -- FOLDER
//! ```
//!
//! FOLDER keeps the answers of Eurostat: about 400 questions and an hour the first time, none after that. The two tables
//! that it writes there are the ones that the program is built with: src/chance.csv and src/chance_gaps.csv.

use std::io::Write;
use std::path::Path;

use dragonfly_core::{Country, Hs6, HsRevision, Month, Period, Side, Store, Strength, Web};
use dragonfly_trace::Stop;
use dragonfly_trace::chance::spans;
use dragonfly_trace::comext::{Comext, Question, is_member};
use dragonfly_trace::field::Field;
use dragonfly_trace::freight::Freight;
use dragonfly_trace::mirror::Mirror;
use dragonfly_trace::rates::Rates;
use dragonfly_trace::table::Table;

const GOODS: &str = include_str!("goods.txt");
/// A large, a middle and a small exporter.
const ORIGINS: [&str; 3] = ["DEU", "ITA", "CZE"];
/// Countries outside of the EU to which its members sell most goods.
const TARGETS: [&str; 8] = ["USA", "CHN", "RUS", "CHE", "TUR", "UKR", "NOR", "ARE"];
/// Months from one date to the next.
const STEP: usize = 3;
const LONGEST: usize = 12;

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
}

impl Tally {
    fn add(&mut self, o: &Tally) {
        self.dates += o.dates;
        self.traded.iter_mut().zip(o.traded).for_each(|(a, b)| *a += b);
        self.new.iter_mut().zip(o.new).for_each(|(a, b)| *a += b);
        self.ratios.iter_mut().zip(o.ratios).for_each(|(a, b)| *a += b);
    }

    /// One date for one destination. Nothing if the direct trade is not there, or did not fall.
    fn judge(&mut self, field: &Field, baseline: Period, judged: Period) {
        let traded = |m: &Month| field.direct.at(*m).is_some_and(|m| m.usd.known().is_some_and(|v| *v > 0.0));
        if baseline.months().filter(traded).count() < 6 {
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

/// How often two reports of the same trade differ by more than freight explains.
#[derive(Clone, Copy, Default)]
struct Gaps {
    pairs: f64,
    flagged: f64,
    /// Every check passed or could not be made.
    moderate: f64,
    strong: f64,
}

struct Ask<'a> {
    web: &'a Web<'a>,
    rates: Rates,
}

impl Ask<'_> {
    fn table(&self, good: Hs6, questions: &[Question]) -> Result<Table, Stop> {
        // All eighty codes mean the same goods in HS 2012, 2017 and 2022. Before that some of them are not known.
        let mut table = Table::new(good, HsRevision::Hs2017);
        for q in questions {
            table.add_comext(Comext::fetch(self.web, q)?, &self.rates);
        }
        Ok(table)
    }
}

fn country(iso3: &str) -> Country {
    iso3.parse().expect("a country")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args().nth(1).ok_or("name a folder for the answers of Eurostat")?;
    let folder = Path::new(&folder);
    let store = Store::open(folder)?;
    let web = Web::new(&store);
    let ask = Ask { rates: Rates::fetch(&web).map_err(dragonfly_core::Failure::from)?, web: &web };
    let goods: Vec<Hs6> = GOODS.lines().filter(|l| !l.starts_with('#')).map(|l| l.parse()).collect::<Result<_, _>>()?;
    let whole: Period = "2010..2021".parse()?;
    let ends: Vec<Month> = (0..)
        .map_while(|n| "2010-12".parse::<Month>().ok()?.plus(n * STEP as i32))
        .take_while(|m| whole.contains(*m))
        .collect();
    let all_rows: Vec<(usize, usize)> =
        (0..=LONGEST).flat_map(|gap| (1..=LONGEST).map(move |months| (gap, months))).collect();
    let (mut one, mut two) = (vec![Tally::default(); all_rows.len()], vec![Tally::default(); all_rows.len()]);
    let mut by_origin = vec![[Tally::default(); 2]; ORIGINS.len()];
    let mut gaps = vec![Gaps::default(); LONGEST];
    for (n, good) in goods.iter().enumerate() {
        eprintln!("{good}, {} of {}", n + 1, goods.len());
        let q = |side, reporter, partners: &[&str]| Question {
            good: *good,
            side,
            reporter,
            partners: partners.iter().map(|c| country(c)).collect(),
        };
        let mut questions = vec![q(Side::Exporter, None, &TARGETS), q(Side::Importer, None, &["DEU"])];
        questions.extend(ORIGINS.map(|o| q(Side::Exporter, Some(country(o)), &[])));
        let table = ask.table(*good, &questions).map_err(dragonfly_core::Failure::from)?;
        let spans_of = |rows: &[(usize, usize)]| -> Vec<(usize, Period, Period)> {
            let spans = rows.iter().enumerate().flat_map(|(i, &(gap, months))| {
                ends.iter().filter_map(move |e| spans(*e, gap, months).map(|(b, j)| (i, b, j)))
            });
            spans.filter(|(_, _, j)| whole.contains(j.last())).collect()
        };
        let all_spans = spans_of(&all_rows);
        for (o, origin) in ORIGINS.map(country).into_iter().enumerate() {
            // To every destination that is ever among the six largest.
            let mut largest: Vec<(f64, Country)> = table
                .receivers(origin, Side::Exporter, whole)
                .into_iter()
                .map(|c| {
                    let s = table.flow(origin, c, Side::Exporter, whole);
                    (s.months.iter().filter_map(|m| m.usd.known()).sum(), c)
                })
                .collect();
            largest.sort_by(|a, b| b.0.total_cmp(&a.0));
            for (_, destination) in largest.iter().take(6) {
                let field = Field::of(&table, origin, *destination, Side::Exporter, whole);
                for (i, b, j) in &all_spans {
                    let mut t = Tally::default();
                    t.judge(&field, *b, *j);
                    one[*i].add(&t);
                    if all_rows[*i] == (0, 6) {
                        by_origin[o][0].add(&t);
                    }
                }
            }
            // Through member states only, because both legs of the way are known there.
            for destination in TARGETS.map(country) {
                let mut field = Field::of(&table, origin, destination, Side::Exporter, whole);
                field.ways.retain(|w| is_member(w.country));
                for (i, b, j) in &all_spans {
                    let mut t = Tally::default();
                    t.judge(&field, *b, *j);
                    two[*i].add(&t);
                    if all_rows[*i] == (0, 6) {
                        by_origin[o][1].add(&t);
                    }
                }
            }
        }
        let origin = country("DEU");
        for importer in table.receivers(origin, Side::Importer, whole) {
            let sent = table.flow(origin, importer, Side::Exporter, whole);
            let arrived = table.flow(origin, importer, Side::Importer, whole);
            let freight = Freight::of(&table.freight_by_importer(), importer).range;
            for months in 1..=LONGEST {
                for (_, b, j) in spans_of(&[(0, months)]) {
                    let Ok(m) = Mirror::of(&sent, &arrived, b, j, freight) else { continue };
                    let g = &mut gaps[months - 1];
                    g.pairs += 1.0;
                    if m.is_flagged() {
                        g.flagged += 1.0;
                        let s = m.checks().strength();
                        g.moderate += f64::from(u8::from(s >= Strength::Moderate));
                        g.strong += f64::from(u8::from(s == Strength::Strong));
                    }
                }
            }
        }
    }
    let mut out = std::fs::File::create(folder.join("chance.csv"))?;
    writeln!(
        out,
        "gap,months,dates,tested,flagged,passed,new_tested,new_flagged,new_passed,ratio_flagged,ratio_passed,\
         both_dates,both_tested,both_passed,both_new_tested,both_new_passed,both_ratio"
    )?;
    for (((gap, months), a), b) in all_rows.iter().zip(&one).zip(&two) {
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
        ];
        writeln!(out, "{}", row.join(","))?;
    }
    let mut out = std::fs::File::create(folder.join("chance_gaps.csv"))?;
    writeln!(out, "months,pairs,flagged,moderate,strong")?;
    for (i, g) in gaps.iter().enumerate() {
        writeln!(out, "{},{},{},{},{}", i + 1, g.pairs, g.flagged, g.moderate, g.strong)?;
    }
    for (o, [a, b]) in ORIGINS.iter().zip(&by_origin) {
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
