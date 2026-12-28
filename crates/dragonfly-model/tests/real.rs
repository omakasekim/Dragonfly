//! The model on the real files, which are too large to come with the program. They have to lie in one folder, in folders of
//! their sources and under the names that they have there:
//!
//! ```sh
//! DRAGONFLY_DATA=/path/to/the/files cargo test --release -p dragonfly-model --test real -- --ignored --nocapture
//! ```
//!
//! `figaro/naio_10_fcp_ii4.tsv.gz`, `baci/BACI_HS22_V202601.zip`, `protee/ProTEE_0_1.csv`, `ecb/eurofxref-hist.zip` and
//! `worldbank/CMO-Historical-Data-Monthly.xlsx`.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Instant;

use dragonfly_core::{
    Channel, ContagionReport, ContentHash, Evidence, Instrument, Magnitude, Maybe, Mode, PolicyShock, Provenance,
    Range, Reading, Request, Store, now,
};
use dragonfly_model::report::{Options, run_icio_contagion};
use dragonfly_model::sources::{self, Choice};
use dragonfly_model::{baci, figaro, prices, protee, rates};

fn folder() -> PathBuf {
    std::env::var_os("DRAGONFLY_DATA").expect("DRAGONFLY_DATA is the folder with the real files").into()
}

/// A new store with copies of the real files.
fn store(at: &Path) -> Store {
    let store = Store::open(at).unwrap();
    let figaro = figaro::requests(2024, figaro::Way::Whole).unwrap().remove(0);
    // Its real address changes with every edition and stands on a page of the World Bank.
    let prices = Request::new(prices::SOURCE, "https://thedocs.worldbank.org/CMO-Historical-Data-Monthly.xlsx", "");
    for (name, request) in [
        ("figaro/naio_10_fcp_ii4.tsv.gz", figaro),
        ("baci/BACI_HS22_V202601.zip", baci::request()),
        ("protee/ProTEE_0_1.csv", protee::request()),
        ("ecb/eurofxref-hist.zip", rates::request()),
        ("worldbank/CMO-Historical-Data-Monthly.xlsx", prices),
    ] {
        let copy = store.partial().join(name.replace('/', "-"));
        std::fs::copy(folder().join(name), &copy).unwrap_or_else(|e| panic!("{name}: {e}"));
        let (sha256, bytes) = ContentHash::of_reader(File::open(&copy).unwrap()).unwrap();
        let provenance = Provenance {
            source: request.source.clone(),
            url: request.name(),
            fetched_at: now(),
            last_modified: None,
            sha256,
            bytes,
            licence: request.licence.clone(),
        };
        store.keep(&copy, &provenance, None, None).unwrap();
    }
    store
}

fn shock(from: &str, to: &str, codes: &[&str], instrument: Instrument, magnitude: Magnitude) -> PolicyShock {
    let url = "https://example.org/notice";
    PolicyShock {
        shock_id: "shk_test".parse().unwrap(),
        timestamp_utc: "2024-07-01T00:00:00Z".parse().unwrap(),
        source_country: from.parse().unwrap(),
        target_country: to.parse().unwrap(),
        channel: Channel::EconomicTrade,
        instrument,
        direction: None,
        hs_codes: codes.iter().map(|c| c.parse().unwrap()).collect(),
        hs_revision: None,
        magnitude,
        confidence: 0.9,
        evidence_urls: vec![url.into()],
        evidence: vec![Evidence::Notice { quote: "a test".into(), url: url.into(), sha256: ContentHash::of(b"x") }],
        conditions: vec![],
    }
}

fn short(r: &ContagionReport) {
    let t = &r.total;
    println!(
        "  output {:.0} / {:.0} / {:.0}, without double counting {:.0}, value added {:.0} {}",
        t.output_delta.low,
        t.output_delta.central,
        t.output_delta.high,
        t.without_double_counting.central,
        t.value_added_delta.central,
        r.table.unit
    );
    let pct = |m: &Maybe<Range>| m.known().map_or("?".to_string(), |r| format!("{:.2} %", r.central));
    for t in r.trade.iter().take(3) {
        let base = t.base_usd.known().unwrap() / 1e6;
        println!(
            "  {} {} to {}: {base:.0} million USD, {}",
            t.hs_code,
            t.origin.iso3(),
            t.destination.iso3(),
            pct(&t.change_pct)
        );
    }
    for i in r.ranking.iter().take(5) {
        let (direct, indirect) = (pct(&i.direct_impact_pct), pct(&i.indirect_impact_pct));
        println!(
            "  {} {}: direct {direct}, indirect {indirect}, {:.0}",
            i.economy, i.sector, i.total_output_delta.central
        );
    }
    for w in r.watchlist.iter().take(3) {
        let ways: Vec<&str> = w.likely_intermediaries.iter().map(|c| c.iso3()).collect();
        println!("  {} {} to {}: {}", w.hs_code, w.origin.iso3(), w.destination.iso3(), ways.join(" "));
    }
    for b in &r.benchmarks {
        println!("  {}: {:.1} %, usual {:?}", b.name, b.change_pct, b.usual_pct);
    }
    r.notes.iter().for_each(|n| println!("  * {n}"));
}

/// Eurostat works out from the same tables how much value added of a country is in what others finally use, and publishes
/// it as `naio_10_fgdf`. These are its totals over all industries and all other countries in million euros, as they were on
/// 28 December 2026.
#[test]
#[ignore = "needs the real files"]
fn the_table_gives_back_what_eurostat_works_out_from_it() {
    let at = tempfile::tempdir().unwrap();
    let store = store(at.path());
    let published = [
        (2023, vec![("DEU", 1_042_364.0), ("FRA", 552_899.7), ("POL", 248_361.9)]),
        (2024, vec![("DEU", 1_035_896.8)]),
    ];
    for (year, published) in published {
        let begin = Instant::now();
        let s = sources::table(&store, &Choice { year: Some(year), ..Choice::default() }).unwrap();
        println!("{year}: {:.1} s, {:?}", begin.elapsed().as_secs_f64(), s.checks);
        let (t, names) = (&s.table, &s.table.names);
        assert_eq!((names.economies.len(), names.sectors.len()), (50, 64));
        let uses = names.final_uses.len();
        for (country, right) in published {
            let home = names.economy(&country.parse().unwrap()).unwrap();
            let mut abroad = vec![0.0; names.len()];
            for (_, column) in t.finals.columns().enumerate().filter(|(n, _)| n / uses != home) {
                abroad.iter_mut().zip(column).for_each(|(sum, v)| *sum += v);
            }
            let made = s.inverse.times(&abroad);
            let rows = names.row(home, 0)..names.row(home + 1, 0);
            let mine: f64 = rows.map(|r| made[r] * t.value_added(r)).sum();
            println!("  {country}: {mine:.1}, Eurostat {right:.1}: {:+.3} %", (mine / right - 1.0) * 100.0);
            assert!((mine / right - 1.0).abs() < 0.001, "{country} {year}: {mine} and not {right}");
        }
    }
}

#[test]
#[ignore = "needs the real files"]
fn shocks_on_the_real_world() {
    let at = tempfile::tempdir().unwrap();
    let store = store(at.path());
    let run = |s: &PolicyShock, mode| {
        let begin = Instant::now();
        let r = run_icio_contagion(&store, &[s], mode, &Options::default()).unwrap();
        let (from, to) = (s.source_country, s.target_country);
        println!(
            "{from} on {to}, {:?} {:?} {mode:?}: {:.2} s",
            s.instrument,
            s.magnitude,
            begin.elapsed().as_secs_f64()
        );
        short(&r);
        r
    };
    let duty = |value| Magnitude::AdValoremPct { value };

    let chips = shock("USA", "CHN", &["854231", "854232"], Instrument::Tariff, duty(25.0));
    let r = run(&chips, Mode::Demand);
    assert_eq!((r.reading, r.table.year, r.trade_year), (Reading::Loss, 2024, 2024));
    let first = &r.ranking[0];
    assert_eq!((first.economy.to_string(), first.sector.to_string()), ("CHN".into(), "C26".into()));
    let t = &r.total;
    assert!(t.output_delta.central < t.without_double_counting.central && t.without_double_counting.central < 0.0);
    assert!(!r.benchmarks.is_empty() && r.watchlist.iter().all(|w| w.likely_intermediaries.len() == 10));
    let supply = run(&chips, Mode::Supply);
    assert!(supply.total.output_delta.central < 0.0 && supply.notes.iter().any(|n| n.contains("not a forecast")));

    // Cars from all members of the Union at once.
    let codes = ["870321", "870322", "870323", "870324", "870332", "870333", "870340", "870360", "870380"];
    let cars = run(&shock("USA", "EU", &codes, Instrument::Tariff, duty(25.0)), Mode::Demand);
    assert_eq!(cars.ranking[0].sector.to_string(), "C29");
    let members = dragonfly_core::Party::Eu.members("2024-07-01".parse().unwrap());
    assert!(cars.watchlist.iter().all(|w| w.likely_intermediaries.iter().all(|c| !members.contains(c))));

    let steel = ["720839", "720851", "721049", "730890", "731815", "730661"];
    let steel = run(&shock("EU", "CHN", &steel, Instrument::Tariff, duty(50.0)), Mode::Demand);
    assert!(steel.total.output_delta.high < 0.0 && steel.trade.iter().all(|t| members.contains(&t.destination)));

    let oil = run(&shock("EU", "RUS", &["270900", "271121"], Instrument::Sanction, Magnitude::Ban), Mode::Demand);
    assert!(oil.total.output_delta.low <= oil.total.output_delta.central);

    // All that passes a strait would be lost only if there was no other way: an exposure.
    let strait = run(&shock("SAU", "JPN", &["270900"], Instrument::Chokepoint, Magnitude::Ban), Mode::Supply);
    assert_eq!(strait.reading, Reading::Exposure);

    let products = shock("USA", "CAN", &["271012", "271019"], Instrument::Tariff, duty(10.0));
    let r = run(&products, Mode::Demand);
    assert!(!r.watchlist.is_empty() && r.watchlist.iter().all(|w| w.direct_usd.known().is_none()));
}
