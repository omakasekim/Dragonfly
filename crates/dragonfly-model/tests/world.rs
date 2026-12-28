//! Stage 2 from the stored documents to the report, in the made-up world, against numbers that another program worked out with
//! exact fractions.

use std::io::{Cursor, Read, Write};

use dragonfly_core::world::{self, World};
use dragonfly_core::{
    ContagionReport, ContentHash, Evidence, Failure, Fetch, Impact, Instrument, Magnitude, Maybe, Mode, PolicyShock,
    Provenance, Range, Reading, Store, TradeDirection,
};
use dragonfly_model::report::{ABSORPTION, By, Options, run_icio_contagion, update_elasticity_feedback};
use dragonfly_model::sources::{self, Choice, Kind};
use dragonfly_model::{baci, figaro, protee, rates};

struct Kept {
    _folder: tempfile::TempDir,
    store: Store,
}

fn store_with(sources: &[&str]) -> Kept {
    let folder = tempfile::tempdir().unwrap();
    let kept = Kept { store: Store::open_scratch(folder.path()).unwrap(), _folder: folder };
    let world = World::new(&kept.store);
    for s in sources {
        let request = match *s {
            "figaro" => figaro::requests(2024, figaro::Way::Whole).unwrap().remove(0),
            "baci" => baci::request(),
            "protee" => protee::request(),
            _ => rates::request(),
        };
        world.fetch(&request).unwrap();
    }
    drop(world);
    kept
}

fn all() -> Kept {
    store_with(&["figaro", "baci", "protee", "ecb"])
}

/// The same world with other files of FIGARO and BACI.
fn changed(table: &str, trade: &str) -> Kept {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open_scratch(folder.path()).unwrap();
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(TRADE, zip::write::SimpleFileOptions::default()).unwrap();
    zip.write_all(trade.as_bytes()).unwrap();
    for (request, bytes) in [
        (figaro::requests(2024, figaro::Way::Whole).unwrap().remove(0), table.as_bytes().to_vec()),
        (baci::request(), zip.finish().unwrap().into_inner()),
        (protee::request(), world::ELASTICITIES.into()),
        (rates::request(), world::RATES.into()),
    ] {
        let path = store.partial().join(&request.source);
        std::fs::write(&path, &bytes).unwrap();
        let provenance = Provenance {
            source: request.source.clone(),
            url: request.name(),
            fetched_at: "2026-09-01T00:00:00Z".parse().unwrap(),
            last_modified: None,
            sha256: ContentHash::of(&bytes),
            bytes: bytes.len() as u64,
            licence: "made up".into(),
        };
        store.keep(&path, &provenance, None, None).unwrap();
    }
    Kept { store, _folder: folder }
}

const TRADE: &str = "BACI_HS22_Y2024_V202601.csv";

fn trade() -> String {
    let mut text = String::new();
    zip::ZipArchive::new(Cursor::new(world::BACI)).unwrap().by_name(TRADE).unwrap().read_to_string(&mut text).unwrap();
    text
}

/// The same world, but Tokelau is Germany, Niue is France and Norfolk Island is Italy.
fn europe() -> Kept {
    let (mut table, mut trade) = (world::FIGARO.to_string(), trade());
    for (island, country) in [("TK", "DE"), ("NU", "FR"), ("NF", "IT")] {
        table = table.replace(&format!(",{island}"), &format!(",{country}"));
    }
    for (island, country) in [("772", "276"), ("570", "251"), ("574", "380")] {
        trade = trade.replace(&format!(",{island},"), &format!(",{country},"));
    }
    changed(&table, &trade)
}

/// The same world, but the customs saw so many times as much trade.
fn customs_saw(times: f64) -> Kept {
    let line = |line: &str| {
        let mut fields: Vec<String> = line.split(',').map(String::from).collect();
        if let Ok(v) = fields[4].parse::<f64>() {
            fields[4] = format!("{:.3}", v * times);
        }
        fields.join(",") + "\n"
    };
    changed(world::FIGARO, &trade().lines().map(line).collect::<String>())
}

/// The United States do something about chips from Tokelau.
fn shock(id: &str, instrument: Instrument, magnitude: Magnitude) -> PolicyShock {
    let url = "https://example.org/notice";
    PolicyShock {
        shock_id: id.parse().unwrap(),
        timestamp_utc: "2025-07-01T00:00:00Z".parse().unwrap(),
        source_country: "USA".parse().unwrap(),
        target_country: "TKL".parse().unwrap(),
        channel: dragonfly_core::Channel::EconomicTrade,
        instrument,
        direction: Some(TradeDirection::Imports),
        hs_codes: vec!["854231".parse().unwrap(), "854232".parse().unwrap()],
        hs_revision: None,
        magnitude,
        confidence: 0.9,
        evidence_urls: vec![url.into()],
        evidence: vec![Evidence::Notice {
            quote: "nothing of this is true".into(),
            url: url.into(),
            sha256: ContentHash::of(b"x"),
        }],
        conditions: vec![],
    }
}

fn tariff(id: &str, pct: f64) -> PolicyShock {
    shock(id, Instrument::Tariff, Magnitude::AdValoremPct { value: pct })
}

/// A fraction such as `-137448/625`.
fn fraction(v: &serde_json::Value) -> f64 {
    let t = v.as_str().unwrap();
    let (a, b) = t.split_once('/').unwrap_or((t, "1"));
    a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap()
}

fn expected() -> serde_json::Value {
    serde_json::from_str(world::EXPECTED).unwrap()
}

/// The shock that takes out exactly what the expected numbers are for: a cut of the quantity by as much as they lose.
fn exact(id: &str) -> PolicyShock {
    // 360 million euros of chips went to the United States.
    let lost = fraction(&expected()["lost_demand"]) / 360.0;
    shock(id, Instrument::ExportControl, Magnitude::VolumeChangePct { value: lost * 100.0 })
}

fn everything() -> Options {
    Options { top: 1000, watch: 1000, ..Options::default() }
}

fn run(k: &Kept, shocks: &[&PolicyShock], mode: Mode) -> Result<ContagionReport, Failure> {
    run_icio_contagion(&k.store, shocks, mode, &everything())
}

fn row<'r>(r: &'r ContagionReport, cell: &str) -> Option<&'r Impact> {
    r.ranking.iter().find(|i| format!("{}_{}", i.economy, i.sector) == cell)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * b.abs().max(1.0)
}

fn same(r: Range, right: f64) -> bool {
    near(r.low, right) && near(r.central, right) && near(r.high, right)
}

#[test]
fn a_report_against_the_second_opinion() {
    let k = all();
    let s = exact("shk_exact");
    let r = run(&k, &[&s], Mode::Demand).unwrap();
    let e = expected();
    let mut hit = 0;
    for (cell, whole) in e["orders"]["all"].as_object().unwrap() {
        let Some(i) = row(&r, cell) else {
            assert_eq!(whole, "0", "{cell} is missing");
            continue;
        };
        hit += 1;
        assert!(same(i.total_output_delta, fraction(whole)), "{cell}: {i:?}");
        for (order, name) in [(i.orders.first, "first"), (i.orders.second, "second"), (i.orders.later, "rest")] {
            assert!(same(order, fraction(&e["orders"][name][cell])), "{cell} {name}: {order:?}");
        }
        assert!(same(i.without_double_counting, fraction(&e["extraction"][cell])), "{cell}: {i:?}");
        assert!(i.dampened.known().is_none(), "nobody has looked for ways around");
    }
    assert_eq!((hit, r.ranking.len()), (7, 7));
    assert!(r.ranking.windows(2).all(|w| w[0].total_output_delta.central <= w[1].total_output_delta.central));
    // Tokelau's electronics: 1000 of output, of which 219.9168 are lost at once.
    let first = row(&r, "TKL_C26").unwrap();
    assert!(same(*first.direct_impact_pct.known().unwrap(), -21.99168), "{first:?}");

    let sum = |v: &serde_json::Value| v.as_object().unwrap().values().map(fraction).sum::<f64>();
    assert!(same(r.total.output_delta, sum(&e["orders"]["all"])));
    assert!(same(r.total.without_double_counting, sum(&e["extraction"])));
    let of_economies: f64 = r.economies.iter().map(|e| e.value_added_delta.central).sum();
    assert!(near(r.total.value_added_delta.central, of_economies));

    // 400 of electronics went to the United States: 360 of chips and 40 of telephones. The customs say the same.
    let [cut] = &r.cuts[..] else { panic!("{:?}", r.cuts) };
    assert!(near(cut.deliveries, 400.0) && same(cut.lost, -fraction(&e["lost_demand"])), "{cut:?}");
    assert!(near(*cut.customs_ratio.known().unwrap(), 1.0), "{cut:?}");
    let input = r.bottlenecks.iter().find(|b| b.economy.to_string() == "USA").unwrap();
    // The electronics of the United States buy 360 in Tokelau and 80 at home.
    assert!(near(input.lost_pct.central, -100.0 * fraction(&e["lost_demand"]) / 440.0), "{input:?}");

    assert_eq!((r.reading, r.trade_year, r.table.year), (Reading::Loss, 2024, 2024));
    assert_eq!(r.hidden.share_pct, Maybe::Known(0.0), "the table names all of them");
    let base: Vec<f64> = r.trade.iter().map(|t| *t.base_usd.known().unwrap()).collect();
    assert_eq!(base, [300e6, 150e6]);
    let watched: Vec<(&str, &str)> =
        r.watchlist.iter().map(|w| (w.hs_code.as_str(), w.likely_intermediaries[0].iso3())).collect();
    assert_eq!(watched, [("854231", "NIU"), ("854232", "NIU")]);
    let sources: Vec<&str> = r.sources.iter().map(|s| s.source.as_str()).collect();
    assert_eq!(sources, ["figaro", "baci", "ecb"], "no duty, no elasticity");
    let text = serde_json::to_string(&r).unwrap();
    assert_eq!(serde_json::from_str::<ContagionReport>(&text).unwrap(), r);
}

/// The numbers after the trade that went around, and what is kept of it.
#[test]
fn what_went_around_makes_the_loss_smaller() {
    let k = all();
    let s = exact("shk_exact");
    let ratio = Range::exact(0.4).unwrap();
    let before = run(&k, &[&s], Mode::Demand).unwrap();
    let f = update_elasticity_feedback(&k.store, &s, ratio, Mode::Demand, &everything()).unwrap();
    let e = expected();
    for (cell, right) in e["orders_dampened"].as_object().unwrap() {
        let Some(i) = row(&f.report, cell) else { continue };
        let d = i.dampened.known().unwrap();
        assert!(same(d.total_output_delta, fraction(right)), "{cell}: {d:?}");
        // Without counting twice the loss is not in proportion to what is taken out, but never larger than the formula.
        assert!(d.without_double_counting.central >= d.total_output_delta.central - 1e-9);
        assert!(d.without_double_counting.central >= i.without_double_counting.central - 1e-9);
    }
    assert_eq!((f.before, f.absorption_ratio), (before.total, ratio));
    assert!(near(f.after.output_delta.central, 0.6 * f.before.output_delta.central));
    assert_eq!(f.report.absorption_ratio, Maybe::Known(0.4));
    // It is remembered.
    assert_eq!(run(&k, &[&s], Mode::Demand).unwrap(), f.report);
    // Another shock on the same goods was not looked at.
    let other = exact("shk_other");
    assert!(run(&k, &[&other], Mode::Demand).unwrap().total_dampened.known().is_none());
    // The least that is lost goes with the most that came back.
    let wide = Range::new(0.1, 0.4, 0.7).unwrap();
    let f = update_elasticity_feedback(&k.store, &s, wide, Mode::Demand, &everything()).unwrap();
    let whole = f.before.output_delta.central;
    assert!(near(f.after.output_delta.low, 0.9 * whole) && near(f.after.output_delta.high, 0.3 * whole), "{f:?}");
    for no in [Range::exact(1.1), Range::new(-0.1, 0.2, 0.3)] {
        assert!(update_elasticity_feedback(&k.store, &s, no.unwrap(), Mode::Demand, &everything()).is_err());
    }
    assert_eq!(k.store.get::<Range>(ABSORPTION, "shk_exact").unwrap(), Some(wide), "a refused one is not kept");
}

/// The same documents give the same bytes: in a fresh store, without the solved table, and in the mode for the supply.
#[test]
fn computed_again_it_is_the_same() {
    let k = all();
    let (a, b) = (tariff("shk_a", 25.0), exact("shk_b"));
    update_elasticity_feedback(&k.store, &b, Range::new(0.2, 0.3, 0.5).unwrap(), Mode::Demand, &everything()).unwrap();
    let bytes = |s: &Store, mode| {
        serde_json::to_vec(&run_icio_contagion(s, &[&a, &b], mode, &Options::default()).unwrap()).unwrap()
    };
    let fresh = k.store.as_of(k.store.moment().unwrap(), &[ABSORPTION]).unwrap();
    assert!(!fresh.root().join("solved").exists());
    for mode in [Mode::Demand, Mode::Supply] {
        let (first, again) = (bytes(&k.store, mode), bytes(&k.store, mode));
        assert!(first == again && first == bytes(&fresh, mode), "{mode:?}");
    }
    // A broken file of a solved table is no source of truth.
    let solved = std::fs::read_dir(k.store.root().join("solved")).unwrap().next().unwrap().unwrap().path();
    let mut content = std::fs::read(&solved).unwrap();
    let middle = content.len() / 2;
    content[middle] ^= 1;
    std::fs::write(&solved, content).unwrap();
    assert!(bytes(&k.store, Mode::Demand) == bytes(&fresh, Mode::Demand));
}

#[test]
fn a_duty_costs_the_seller_trade_and_the_buyer_money() {
    let k = all();
    let r = run(&k, &[&tariff("shk_duty", 25.0)], Mode::Demand).unwrap();
    for t in &r.trade {
        let c = t.change_pct.known().unwrap();
        assert!(-100.0 < c.low && c.low < c.central && c.central < c.high && c.high < 0.0, "{t:?}");
    }
    assert_eq!(r.trade.iter().map(|t| t.elasticity).collect::<Vec<_>>(), [Some(-4.0), Some(-2.0)]);
    for i in &r.ranking {
        let (f, o) = (i.total_output_delta, i.without_double_counting);
        assert!(f.low <= o.low && f.central <= o.central && f.high <= o.high && o.high <= 0.0, "{i:?}");
        assert!(o.central <= i.orders.first.central + 1e-12, "{i:?}");
    }
    // Whoever buys chips pays more, and passes it on.
    let up = |cell: &str| {
        let p = r.prices.iter().find(|p| format!("{}_{}", p.economy, p.sector) == cell);
        p.map_or(0.0, |p| p.pct.central)
    };
    assert!(up("USA_C26") > up("USA_C24") && up("USA_C24") >= 0.0, "{:?}", r.prices);
    // 0.45 of chips go into each unit, and 0.1 of its own products with their higher price, and a little by detours. If the
    // buyers did not buy less of what is dearer, all of the duty would come through.
    let (all, some) = (25.0 * 0.45 / 0.89, r.prices[0].pct);
    assert!(
        some.low < some.central && some.central < some.high && some.high < all && some.high > 0.9 * all,
        "{some:?}"
    );
    // Without the duty it is the other way round.
    let r = run(&k, &[&tariff("shk_gone", -20.0)], Mode::Demand).unwrap();
    assert!(r.total.output_delta.low > 0.0 && r.prices.iter().all(|p| p.pct.high <= 0.0), "{:?}", r.total);
}

/// A duty on the European Union is a duty on each of its members at the same time.
#[test]
fn the_union_is_all_of_its_members() {
    let k = europe();
    let against = |id: &str, whom: &str| PolicyShock { target_country: whom.parse().unwrap(), ..tariff(id, 25.0) };
    let r = run(&k, &[&against("shk_eu", "EU")], Mode::Demand).unwrap();
    // Italy sells no chips of the second kind there, and 24 members are not in these data at all.
    let mut ways: Vec<(&str, &str)> = r.trade.iter().map(|t| (t.origin.iso3(), t.hs_code.as_str())).collect();
    ways.sort_unstable();
    let traded = [("DEU", "854231"), ("DEU", "854232"), ("FRA", "854231"), ("FRA", "854232"), ("ITA", "854231")];
    assert_eq!(ways, traded);
    let gap = r.notes.iter().find(|n| n.contains("nothing about these members")).expect("a note");
    assert!(gap.contains("Austria") && gap.contains("Sweden") && !gap.contains("Germany"), "{gap}");
    // All members have to pay the same on the same market, so each loses the same part.
    for code in ["854231", "854232"] {
        let of_code = |t: &&dragonfly_core::TradeChange| t.hs_code.as_str() == code;
        let parts: Vec<Range> = r.trade.iter().filter(of_code).map(|t| *t.change_pct.known().unwrap()).collect();
        assert!(parts.windows(2).all(|p| near(p[0].central, p[1].central) && near(p[0].low, p[1].low)), "{parts:?}");
    }
    let (a, b, c) = (against("shk_a", "DEU"), against("shk_b", "FRA"), against("shk_c", "ITA"));
    let apart = run(&k, &[&a, &b, &c], Mode::Demand).unwrap();
    assert_eq!((apart.total, apart.cuts), (r.total, r.cuts.clone()));
    // Germany alone would lose more, because its buyers could go to the others.
    let of = |r: &ContagionReport| {
        r.trade.iter().find(|t| t.origin.iso3() == "DEU").unwrap().change_pct.known().unwrap().central
    };
    assert!(of(&run(&k, &[&a], Mode::Demand).unwrap()) < of(&r));
    // Chips that go through France are chips from the Union all the same. Saint Pierre and Miquelon is not in it.
    for w in &r.watchlist {
        let ways: Vec<&str> = w.likely_intermediaries.iter().map(|c| c.iso3()).collect();
        assert!(ways.iter().all(|c| *c == "SPM"), "{} {ways:?}", w.origin);
    }
    assert!(r.watchlist.iter().any(|w| !w.likely_intermediaries.is_empty()), "{:?}", r.watchlist);

    let mut control = shock("shk_out", Instrument::ExportControl, Magnitude::VolumeChangePct { value: -50.0 });
    (control.source_country, control.target_country) = ("EU".parse().unwrap(), "USA".parse().unwrap());
    control.direction = None;
    let r = run(&k, &[&control], Mode::Demand).unwrap();
    assert!(r.trade.len() == 5 && r.cuts.len() == 3 && near(r.cuts[0].lost.central, 180.0), "{:?}", r.cuts);
}

/// Duties on the same goods add up, whether one shock brings them or two.
#[test]
fn duties_on_top_of_duties() {
    let k = all();
    let near = |a: Range, b: Range| near(a.low, b.low) && near(a.central, b.central) && near(a.high, b.high);
    let two = run(&k, &[&tariff("shk_a", 25.0), &tariff("shk_b", 10.0)], Mode::Demand).unwrap();
    let one = run(&k, &[&tariff("shk_c", 35.0)], Mode::Demand).unwrap();
    assert!(near(two.total.output_delta, one.total.output_delta), "{:?} {:?}", two.total, one.total);
    assert!(two.prices.iter().zip(&one.prices).all(|(a, b)| near(a.pct, b.pct)));
    let gone = run(&k, &[&tariff("shk_a", 25.0), &tariff("shk_b", -25.0)], Mode::Demand).unwrap();
    assert!(gone.total.output_delta.low.abs() < 1e-9 && gone.total.output_delta.high.abs() < 1e-9, "{:?}", gone.total);
}

/// Shocks on the same trade are put on top of each other, and never take out more than there is.
#[test]
fn several_shocks_together() {
    let k = all();
    let cut = |id: &str, pct: f64| shock(id, Instrument::ExportControl, Magnitude::VolumeChangePct { value: pct });
    let (half, most) = (cut("shk_half", -50.0), cut("shk_most", -80.0));
    let lost = |s: &[&PolicyShock]| run(&k, s, Mode::Demand).unwrap().cuts[0].lost.central;
    let (a, b, both) = (lost(&[&half]), lost(&[&most]), lost(&[&half, &most]));
    assert!(near(a, 180.0) && near(b, 288.0) && near(both, 324.0), "half of the fifth that was left: {both}");
    assert!(near(both, lost(&[&most, &half])));
    let r = run(&k, &[&half, &most], Mode::Demand).unwrap();
    assert_eq!((r.shock_id.as_str(), r.together_with[0].as_str()), ("shk_half", "shk_most"));
    assert_eq!(r.trade.len(), 4, "each shock with its own effect");
    let why = |s: &[&PolicyShock]| run(&k, s, Mode::Demand).unwrap_err().0;
    assert!(why(&[&half, &half]).contains("twice"));
    let unknown = shock("shk_unknown", Instrument::Sanction, Magnitude::NotStated);
    assert!(why(&[&half, &unknown]).contains("cannot be added up"));
    assert!(why(&[]).contains("no shock"));
}

#[test]
fn what_is_not_stated_is_an_exposure_and_no_loss() {
    let k = all();
    for s in [
        shock("shk_vague", Instrument::Sanction, Magnitude::NotStated),
        shock("shk_strait", Instrument::Chokepoint, Magnitude::Ban),
    ] {
        let r = run(&k, &[&s], Mode::Demand).unwrap();
        assert_eq!(r.reading, Reading::Exposure);
        assert!(same(r.cuts[0].lost, 360.0), "all of the chips, and none of the telephones");
        assert!(r.trade.iter().all(|t| t.change_pct.known().is_none()), "nobody knows how much will change");
        assert!(r.notes.iter().any(|n| n.contains("not what will be lost")), "{:?}", r.notes);
    }
    let ban = run(&k, &[&shock("shk_ban", Instrument::Sanction, Magnitude::Ban)], Mode::Demand).unwrap();
    assert_eq!(ban.reading, Reading::Loss);
    let lost = ban.cuts[0].lost;
    assert!(0.0 < lost.low && lost.low <= lost.central && near(lost.high, 360.0), "{lost:?}");
}

/// Everything that a shock can have wrong is said, and nothing is guessed.
#[test]
fn shocks_that_cannot_be_computed() {
    let k = all();
    let why = |change: &dyn Fn(&mut PolicyShock)| {
        let mut s = exact("shk_wrong");
        change(&mut s);
        run(&k, &[&s], Mode::Demand).map(|_| ()).unwrap_err().0
    };
    assert!(why(&|s| s.hs_codes = vec!["854200".parse().unwrap()]).contains("has no code 854200"));
    assert!(why(&|s| s.hs_revision = Some(dragonfly_core::HsRevision::Hs1996)).contains("has tables from"));
    assert!(why(&|s| s.target_country = "USA".parse().unwrap()).contains("the same"));
    assert!(why(&|s| s.target_country = "DEU".parse().unwrap()).contains("have nothing about DEU"));
    assert!(why(&|s| s.magnitude = Magnitude::VolumeChangePct { value: -150.0 }).contains("-150"));
    assert!(why(&|s| s.magnitude = Magnitude::VolumeChangePct { value: f64::NAN }).contains("not a number"));
    assert!(why(&|s| s.evidence.clear()).contains("no evidence"));
    // Goods that were never traded on this way have nothing to lose. That is a result.
    let mut s = exact("shk_none");
    s.hs_codes = vec!["010121".parse().unwrap()];
    let r = run(&k, &[&s], Mode::Demand).unwrap();
    assert!(r.ranking.is_empty() && r.watchlist.is_empty() && r.total.output_delta == Range::exact(0.0).unwrap());
    assert!(r.trade.is_empty() && r.cuts.is_empty());
    assert!(
        r.notes.contains(&"shk_none: nothing was traded on these ways in 2024 under 010121.".into()),
        "{:?}",
        r.notes
    );
    assert!(r.hidden.share_pct.known().is_none());
    // Nobody of the Union is in this world.
    assert!(why(&|s| s.target_country = "EU".parse().unwrap()).contains("any member of the European Union"));
}

/// A publisher sells books and software, and a duty on books does not touch the software.
#[test]
fn only_what_the_customs_saw_can_be_lost() {
    let of = |k: &Kept| run(k, &[&tariff("shk_x", 25.0)], Mode::Demand).unwrap();
    let (same, tenth, more) = (of(&all()), of(&customs_saw(0.1)), of(&customs_saw(10.0)));
    let near = |a: Range, b: Range, times: f64| {
        for (a, b) in [(a.low, b.low), (a.central, b.central), (a.high, b.high)] {
            assert!((a - b * times).abs() <= 1e-12 * b.abs(), "{a} and not {times} of {b}");
        }
    };
    for (r, ratio, times) in [(&tenth, 0.1, 0.1), (&more, 10.0, 1.0)] {
        assert!((r.cuts[0].customs_ratio.known().unwrap() / ratio - 1.0).abs() < 1e-9, "{:?}", r.cuts);
        near(r.cuts[0].lost, same.cuts[0].lost, times);
        near(r.total.output_delta, same.total.output_delta, times);
        assert_eq!(r.prices.len(), same.prices.len());
        r.prices.iter().zip(&same.prices).for_each(|(a, b)| near(a.pct, b.pct, times));
    }
    let said = |r: &ContagionReport, what: &str| r.notes.iter().any(|n| n.contains(what));
    let (few, many) =
        ("more than twice as many deliveries as the customs saw goods (TKL_C26 to USA)", "TKL_C26 to USA");
    assert!(said(&tenth, few) && !said(&more, few) && !said(&same, many), "{:?}", tenth.notes);
    assert!(said(&more, "The customs saw more than twice as much trade as the table has (TKL_C26 to USA)"));
}

#[test]
fn what_is_missing_is_said() {
    let nothing = store_with(&[]);
    let why = |k: &Kept, s: &PolicyShock| run(k, &[s], Mode::Demand).unwrap_err().0;
    assert!(why(&nothing, &exact("shk_x")).contains("FIGARO"));
    assert!(why(&store_with(&["figaro"]), &exact("shk_x")).contains("BACI"));
    let without = store_with(&["figaro", "baci"]);
    assert!(why(&without, &tariff("shk_x", 25.0)).contains("ProTEE"));
    let r = run(&without, &[&exact("shk_x")], Mode::Demand).unwrap();
    assert!(r.cuts[0].customs_ratio.why().unwrap().contains("ECB"));
    assert!(r.notes.iter().any(|n| n.contains("The exchange rates of the ECB are not stored here")), "{:?}", r.notes);
    assert!(r.notes.iter().any(|n| n.contains("Nobody could check which part of the deliveries are goods")));
    assert!(r.benchmarks.is_empty());
    let year = Options { table: Choice { table: Kind::Figaro, year: Some(2016) }, ..everything() };
    let no = run_icio_contagion(&without.store, &[&exact("shk_x")], Mode::Demand, &year).unwrap_err().0;
    assert!(no.contains("2016") || no.contains("FIGARO"), "{no}");
    let icio = Options { table: Choice { table: Kind::Icio, year: None }, ..everything() };
    let no = run_icio_contagion(&without.store, &[&exact("shk_x")], Mode::Demand, &icio).unwrap_err().0;
    assert!(no.contains("download the file by hand"), "{no}");
}

#[test]
fn the_conditions_of_a_shock_come_first() {
    let k = all();
    let (mut a, mut b) = (exact("shk_a"), exact("shk_b"));
    a.conditions = vec!["This holds only if A.".into()];
    b.conditions = vec!["This holds only if B.".into(), "And only if C.".into()];
    assert_eq!(run(&k, &[&b], Mode::Demand).unwrap().notes[..2], b.conditions);
    let together = run(&k, &[&a, &b], Mode::Demand).unwrap();
    let right = ["shk_a: This holds only if A.", "shk_b: This holds only if B.", "shk_b: And only if C."];
    assert_eq!(together.notes[..3], right);
}

/// The table of the OECD holds the same world, so it has to say the same.
#[test]
fn the_table_of_the_oecd_from_a_file() {
    let k = all();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("2024_SML.csv");
    std::fs::write(&path, world::OECD).unwrap();
    let kept = sources::import_icio(&k.store, &path).unwrap();
    assert!(!kept.provenance.url.contains(folder.path().to_str().unwrap()), "the folder is nobody's business");
    let s = exact("shk_exact");
    let icio = Options { table: Choice { table: Kind::Icio, year: None }, ..everything() };
    let r = run_icio_contagion(&k.store, &[&s], Mode::Demand, &icio).unwrap();
    let figaro = run(&k, &[&s], Mode::Demand).unwrap();
    assert_eq!((r.table.year, r.ranking.len()), (2024, figaro.ranking.len()));
    for (a, b) in r.ranking.iter().zip(&figaro.ranking) {
        assert_eq!((&a.economy, &a.sector), (&b.economy, &b.sector));
        assert!(near(a.total_output_delta.central, b.total_output_delta.central), "{a:?} {b:?}");
    }
    let wrong = folder.path().join("table.csv");
    std::fs::copy(&path, &wrong).unwrap();
    assert!(sources::import_icio(&k.store, &wrong).unwrap_err().0.contains("year in its name"));
    assert!(sources::import_icio(&k.store, folder.path()).is_err(), "a folder is no file");
}

/// One's own series stand beside the model with their file.
#[test]
fn a_look_at_the_markets() {
    let k = all();
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("sector.csv");
    let months = (2023..=2026).flat_map(|y| (1..=12).map(move |m| (y, m)));
    let rows: String = months.enumerate().map(|(n, (y, m))| format!("{y}-{m:02},{}\n", 100 + n)).collect();
    std::fs::write(&path, format!("date,Chips (index)\n{rows}")).unwrap();
    sources::import_series(&k.store, &path).unwrap();
    let r = run(&k, &[&exact("shk_exact")], Mode::Demand).unwrap();
    let [b] = &r.benchmarks[..] else { panic!("{:?}", r.benchmarks) };
    assert_eq!((b.name.as_str(), b.before.at.as_str(), b.after.at.as_str()), ("Chips", "2025-06", "2025-07"));
    assert_eq!((b.before.value, b.after.value), (129.0, 130.0));
    assert!(b.why.contains("sector.csv") && r.sources.iter().any(|s| s.source == "own_series"));
    assert!(r.notes.iter().any(|n| n.contains("no rate for the money")), "Tokelau: {:?}", r.notes);
}

#[test]
fn the_order_and_the_length_of_the_lists() {
    let k = all();
    let s = exact("shk_exact");
    let short = Options { top: 2, watch: 1, by: By::Percent, ..Options::default() };
    let r = run_icio_contagion(&k.store, &[&s], Mode::Demand, &short).unwrap();
    assert_eq!((r.ranking.len(), r.watchlist.len()), (2, 1));
    let pct =
        |i: &Impact| i.direct_impact_pct.known().unwrap().central + i.indirect_impact_pct.known().unwrap().central;
    assert!(pct(&r.ranking[0]) <= pct(&r.ranking[1]));
    assert_eq!(r.total, run(&k, &[&s], Mode::Demand).unwrap().total, "the totals hold everything");
    assert!(r.notes.iter().any(|n| n.contains("2 largest only")), "{:?}", r.notes);
}
