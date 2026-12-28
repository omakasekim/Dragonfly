//! The whole of stage 3 on the made-up world, where everything that has to come out was worked out by another program.

use std::cell::RefCell;

use dragonfly_core::world::{EXPECTED, World};
use dragonfly_core::{
    AlertKind, ContentHash, Country, Date, Document, EvasionAlert, Fetch, FetchError, HsRevision, Maybe, Month, Period,
    PolicyShock, Provenance, Request, Side, Store, Strength, WatchItem, Web,
};
use dragonfly_trace::alerts::differences;
use dragonfly_trace::search::{Case, Search, Verdict};
use dragonfly_trace::trace::{self, NO_PROOF, Trace, Traced};
use serde_json::{Value, json};

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    (dir, store)
}

fn expected() -> Value {
    serde_json::from_str(EXPECTED).unwrap()
}

/// A fraction such as `11/30`.
fn fraction(v: &Value) -> f64 {
    let s = v.as_str().unwrap();
    let (a, b) = s.split_once('/').unwrap_or((s, "1"));
    a.parse::<f64>().unwrap() / b.parse::<f64>().unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

fn c(iso3: &str) -> Country {
    iso3.parse().unwrap()
}

fn p(period: &str) -> Period {
    period.parse().unwrap()
}

fn item(good: &str) -> WatchItem {
    WatchItem {
        hs_code: good.parse().unwrap(),
        hs_revision: HsRevision::Hs2022,
        origin: c("TKL"),
        destination: c("USA"),
        likely_intermediaries: ["NIU", "NFK", "SPM", "VNM"].map(c).into(),
        direct_usd: Maybe::unknown("made up"),
        why: "made up".into(),
    }
}

fn shock() -> PolicyShock {
    serde_json::from_value(json!({
        "shock_id": "shk_test", "timestamp_utc": "2025-07-01T00:00:00Z", "source_country": "USA",
        "target_country": "TKL", "channel": "economic_trade", "instrument": "tariff", "hs_codes": ["854231", "854232"],
        "magnitude": {"type": "ad_valorem_pct", "value": 25.0}, "confidence": 1.0, "evidence_urls": []
    }))
    .unwrap()
}

fn case(good: &str, period: Option<&str>) -> Case {
    let since: Date = "2025-07-01".parse().unwrap();
    Case::of(&item(good), since, None, period.map(p))
}

fn watch(store: &Store, fetch: &dyn Fetch) -> Traced {
    trace::watch(store, fetch, &shock(), &[item("854231"), item("854232")], None).unwrap()
}

fn surges(s: &Search) -> Vec<(&str, Strength)> {
    let surges = s.alerts.iter().filter(|a| a.kind == AlertKind::IntermediarySurge);
    surges.map(|a| (a.intermediary_country.unwrap().iso3(), a.strength)).collect()
}

/// What the made-up world says, changed on the way. It is kept in the store as it arrives.
struct Changed<'a> {
    store: &'a Store,
    world: World<'a>,
    /// Decides over every record of an answer; the first argument tells whether it is a record of the list of releases.
    keep: &'a dyn Fn(bool, &mut Value) -> bool,
    asked: RefCell<Vec<String>>,
}

impl Fetch for Changed<'_> {
    fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
        self.asked.borrow_mut().push(r.url.clone());
        let d = self.world.fetch(r)?;
        let mut v: Value = serde_json::from_slice(&d.bytes(1 << 26)?).unwrap();
        let releases = r.url.contains("/getDA/");
        let records: Vec<Value> = v["data"]
            .as_array()
            .unwrap()
            .iter()
            .cloned()
            .filter_map(|mut r| (self.keep)(releases, &mut r).then_some(r))
            .collect();
        v["count"] = json!(records.len());
        v["data"] = json!(records);
        let bytes = v.to_string().into_bytes();
        let file = tempfile::NamedTempFile::new_in(self.store.partial()).unwrap();
        std::fs::write(file.path(), &bytes).unwrap();
        let provenance = Provenance { sha256: ContentHash::of(&bytes), bytes: bytes.len() as u64, ..d.provenance };
        Ok(self.store.keep(&file.keep().unwrap().1, &provenance, None, None).unwrap())
    }
}

fn changed<'a>(store: &'a Store, keep: &'a dyn Fn(bool, &mut Value) -> bool) -> Changed<'a> {
    Changed { store, world: World::new(store), keep, asked: RefCell::default() }
}

fn is(r: &Value, reporter: &str, month: &str) -> bool {
    let period = r["period"].as_str().map_or_else(|| r["period"].to_string(), str::to_string);
    r["reporterCode"] == c(reporter).comtrade().unwrap() && period == month.replace('-', "")
}

#[test]
fn two_fifths_go_around_and_nothing_else_does() {
    let (_dir, store) = store();
    let traced = watch(&store, &World::new(&store));
    assert_eq!((traced.searches.len(), traced.not_searched.len()), (2, 0));
    let s = &traced.searches[0];
    assert_eq!((s.judged, s.baseline, s.seen_by), (p("2026-01..2026-06"), p("2024-07..2025-06"), Side::Exporter));
    let want = &expected()["trade"]["854231"];
    let now = &want["2026-01..2026-06"];
    assert!(s.direct.fell && close(s.direct.before_usd - s.direct.after_usd, 1e3 * fraction(&now["drop_kusd"])));
    assert_eq!(surges(s), [("NIU", Strength::Strong)]);
    let a = &s.alerts[0];
    let z = fraction(&now["surge_into_NIU_kusd"]) / fraction(&want["variance_into_NIU"]).sqrt();
    assert!(close(*a.z_score_vs_baseline.known().unwrap(), z), "{:?} {z}", a.z_score_vs_baseline);
    assert!(close(*a.rerouting_absorption_ratio.known().unwrap(), fraction(&expected()["absorption"])));
    // The other program counts the gap at the border of the buyer, with freight; here it is without.
    let a_month = 1e3 * fraction(&expected()["mirror_gap_TKL_NIU_854231_kusd"]) / 1.06;
    assert!(close(a.mirror_gap_usd.known().unwrap().central, 6.0 * a_month), "{:?}", a.mirror_gap_usd);
    assert_eq!(a.first_seen, Maybe::Known("2025-08".parse().unwrap()), "the goods arrive a month after they were sent");
    // Goods get lost on the way to Niue too, and that is an alert of its own.
    let gaps: Vec<&EvasionAlert> = s.alerts.iter().filter(|a| a.kind == AlertKind::MirrorGap).collect();
    assert_eq!((gaps.len(), gaps[0].intermediary_country, gaps[0].strength), (1, Some(c("NIU")), Strength::Strong));

    let quiet = &traced.searches[1];
    assert_eq!(quiet.alerts, []);
    assert!(quiet.direct.fell);
    assert_eq!(quiet.rerouting_absorption_ratio, Maybe::Known(0.0));
    assert!(quiet.rerouting_absorption_ratio.known().unwrap().is_sign_positive(), "it would be shown as -0 %");
    let verdicts: Vec<Verdict> = quiet.likely_intermediaries.iter().map(|l| l.verdict).collect();
    assert_eq!(verdicts, [Verdict::Usual, Verdict::NoTrade, Verdict::Usual, Verdict::NoTrade]);

    // Two fifths of 15 million, and nothing of 4.5 million.
    assert!(close(*traced.absorption_ratio.known().unwrap(), 0.4 * 15.0 / 19.5), "{:?}", traced.absorption_ratio);
    assert_eq!(traced.through.len(), 1);
    assert_eq!((traced.through[0].country, &traced.through[0].strong), (c("NIU"), &vec!["854231".parse().unwrap()]));
    assert_eq!(traced.notes.iter().filter(|n| *n == NO_PROOF).count(), 1);
}

#[test]
fn one_good_on_several_ways_is_one_good() {
    let (_dir, store) = store();
    let to = |destination: &str| WatchItem { destination: c(destination), ..item("854231") };
    let traced = trace::watch(&store, &World::new(&store), &shock(), &[to("USA"), to("USA"), to("SPM")], None).unwrap();
    assert_eq!(traced.through.iter().map(|t| t.strong.len()).sum::<usize>(), 1, "{:?}", traced.through);
    let says = "The ratio is about 854231 to USA. In 854231 to SPM the direct trade did not fall clearly.";
    assert!(traced.notes.iter().any(|n| n == says), "{:?}", traced.notes);
    let plan = trace::plan(&store, &shock(), &[to("USA"), to("SPM"), item("854232")], None).unwrap();
    assert!(plan[0].what.starts_with("monthly trade in 2 goods:"), "{plan:?}");
}

#[test]
fn the_first_year_as_a_whole() {
    let (_dir, store) = store();
    let world = World::new(&store);
    let s = Trace::new(&store, &world).unwrap().search(&case("854231", Some("2025-07..2026-06"))).unwrap();
    let want = &expected()["trade"]["854231"]["2025-07..2026-06"];
    assert_eq!(surges(&s), [("NIU", Strength::Strong)]);
    // In the first month Niue had not sold on what it had just bought.
    assert!(close(*s.rerouting_absorption_ratio.known().unwrap(), fraction(&want["out_of_NIU_of_drop"])));
}

#[test]
fn it_comes_out_the_same_again() {
    let (_dir, store) = store();
    let first = watch(&store, &World::new(&store));
    let bytes = |t: &Traced| serde_json::to_string(t).unwrap();
    assert_eq!(bytes(&watch(&store, &World::new(&store))), bytes(&first), "with everything in the store");
    assert_eq!(bytes(&watch(&store, &Web::new(&store).offline())), bytes(&first), "and without a network");
    let read: Traced = serde_json::from_str(&bytes(&first)).unwrap();
    assert_eq!(read, first);
    let offline = Web::new(&store).offline();
    let t = Trace::new(&store, &offline).unwrap();
    for s in &read.searches {
        assert_eq!(&t.again(s).unwrap(), s, "from the documents that it names");
        assert!(!s.sources.is_empty());
        for a in &s.alerts {
            assert_eq!(differences(a), Vec::<String>::new());
            assert_eq!(a.sources, s.sources);
        }
    }
}

#[test]
fn a_changed_alert_is_noticed() {
    let (_dir, store) = store();
    let t = watch(&store, &World::new(&store));
    let a = &t.searches[0].alerts[0];
    let change = |by: &dyn Fn(&mut EvasionAlert)| {
        let mut a = a.clone();
        by(&mut a);
        differences(&a)
    };
    assert!(change(&|_| {}).is_empty());
    assert!(!change(&|a| a.z_score_vs_baseline = Maybe::Known(99.0)).is_empty());
    assert!(!change(&|a| a.rerouting_absorption_ratio = Maybe::Known(0.41)).is_empty());
    assert!(!change(&|a| a.strength = Strength::Weak).is_empty());
    assert!(!change(&|a| a.basis.series[1].months[20].usd = Maybe::Known(1.0)).is_empty());
    assert!(!change(&|a| a.basis.threshold = 2.0).is_empty());
    assert!(!change(&|a| a.checks[6].passed = Maybe::unknown("no")).is_empty());
    assert!(!change(&|a| a.hs_code = "854232".parse().unwrap()).is_empty());
    assert!(!change(&|a| a.basis.series.truncate(3)).is_empty());
}

#[test]
fn months_that_are_missing_raise_no_alarm() {
    // Whoever does not report a month, or all of them: nothing new may come of it.
    let months: Vec<Month> = p("2024-07..2026-06").months().collect();
    let who = ["TKL", "USA", "NIU", "NFK", "SPM"];
    let mut quieter = 0;
    for reporter in who {
        for gone in months.chunks(8).map(<[Month]>::to_vec).chain([months.clone()]) {
            let hide = |_: bool, r: &mut Value| !gone.iter().any(|m| is(r, reporter, &m.to_string()));
            let (_dir, store) = store();
            let world = changed(&store, &hide);
            let t = watch(&store, &world);
            for s in &t.searches {
                let found = surges(s);
                assert!(
                    found.is_empty() || (s.hs_code.as_str() == "854231" && matches!(found[..], [("NIU", _)])),
                    "{reporter} without {gone:?}: {found:?}"
                );
                quieter += usize::from(s.hs_code.as_str() == "854231" && found.is_empty());
                for a in &s.alerts {
                    assert_eq!(a.intermediary_country, Some(c("NIU")), "{reporter} without {gone:?}: {a:?}");
                }
            }
        }
    }
    assert!(quieter > 0, "without the reports nothing can be found either");
}

#[test]
fn if_the_origin_is_silent_the_importers_are_heard() {
    // Niue tells of only three eighths of what arrives, so that it seems to get hardly more than before.
    let silent = |_: bool, r: &mut Value| r["reporterCode"] != c("TKL").comtrade().unwrap();
    let (_dir, store) = store();
    let world = changed(&store, &silent);
    let t = watch(&store, &world);
    let s = &t.searches[0];
    assert_eq!(s.seen_by, Side::Importer);
    assert!(
        s.notes[0].starts_with("TKL does not say what it sold in these months, so all of this is"),
        "{:?}",
        s.notes
    );
    assert_eq!((surges(s), &s.rerouting_absorption_ratio), (vec![], &Maybe::Known(0.0)));
    let niue = s.unseen.iter().find(|u| u.country == c("NIU")).unwrap();
    assert!(niue.up_to_usd > 1e6 && niue.share_of_drop > 1.0 / 15.0, "and it says how much can pass there: {niue:?}");
    assert!(
        !world.asked.borrow().iter().any(|u| u.contains("reporterCode=772")),
        "nobody asks who is known to be silent"
    );
    // If it told of everything, it would be found just as well.
    let honest = |list: bool, r: &mut Value| {
        let arrives = !list && r["reporterCode"] == c("NIU").comtrade().unwrap() && r["flowCode"] == "M";
        if arrives && r["period"].as_str().unwrap() > "202506" && r["cmdCode"] == "854231" {
            for v in ["primaryValue", "cifvalue", "netWgt"] {
                r[v] = json!(r[v].as_f64().unwrap() / 3.0 * 8.0);
            }
        }
        silent(list, r)
    };
    let (_dir, store) = self::store();
    let t = watch(&store, &changed(&store, &honest));
    assert_eq!(surges(&t.searches[0]), [("NIU", Strength::Strong)]);
    // Now all is counted with freight, above and below the line.
    let ratio = *t.searches[0].rerouting_absorption_ratio.known().unwrap();
    assert!((ratio - 0.4).abs() < 0.03, "{ratio}");
    assert!(t.searches[1].alerts.is_empty());
}

/// The seller's report goes before the buyers', but not if it ends one or two months after the measure and theirs go on.
#[test]
fn a_seller_who_falls_silent_after_the_measure_leaves_the_word_to_the_buyers() {
    // The measure is in force since July 2025, and the others publish until June 2026.
    let run = |ends: &[(&str, &str)], period: Option<&str>| {
        let until = |_: bool, r: &mut Value| {
            let month = r["period"].to_string().trim_matches('"').to_string();
            !ends.iter().any(|(who, last)| r["reporterCode"] == c(who).comtrade().unwrap() && month.as_str() > *last)
        };
        let (_dir, store) = store();
        let world = changed(&store, &until);
        let t = Trace::new(&store, &world).unwrap();
        let s = t.search(&case("854231", period)).unwrap();
        // It can be computed again from its documents, and says the same.
        assert_eq!(t.again(&s).unwrap(), s, "{ends:?}");
        (s.seen_by, s.judged.to_string(), s.notes.join(" "))
    };
    let (seller, buyers) = (Side::Exporter, Side::Importer);
    for (ends, period, seen_by, judged, says) in [
        // Two or three of six months, and the buyers have all of them.
        (
            &[("TKL", "202508")][..],
            None,
            buyers,
            "2026-01..2026-06",
            "TKL does not say what it sold in these months, so",
        ),
        (&[("TKL", "202509")], None, buyers, "2026-01..2026-06", "TKL does not say what it sold in these months, so"),
        (
            &[("TKL", "202509"), ("USA", "202512")],
            None,
            buyers,
            "2025-07..2025-12",
            "TKL says only for 3 of these 6 months what it sold, so",
        ),
        // Four of six, or two while the buyers have three: the seller knows where all of it went.
        (
            &[("TKL", "202510")],
            None,
            seller,
            "2025-07..2025-10",
            "nothing about the direct trade after 2025-10, so only 4 months can be judged.",
        ),
        (
            &[("TKL", "202508"), ("USA", "202509")],
            None,
            seller,
            "2025-07..2025-08",
            "TKL has published nothing about the direct trade after 2025-08, so only 2 months can be judged, too few to say \
             whether anything lasts.",
        ),
        // The same if somebody names the months. Only one or two are too few for every answer, whoever chose them.
        (
            &[("TKL", "202509")],
            Some("2025-07..2025-12"),
            buyers,
            "2025-07..2025-12",
            "TKL says only for 3 of these 6 months what it sold, so",
        ),
        (
            &[("TKL", "202510")],
            Some("2025-07..2025-12"),
            seller,
            "2025-07..2025-12",
            "2 of 6 judged months are not known",
        ),
        (&[], Some("2025-08..2025-09"), seller, "2025-08..2025-09", "Judged are only 2 months, too few to say"),
        (&[], Some("2025-08"), seller, "2025-08", "Judged is only 1 month, too few to say"),
    ] {
        let (who, months, notes) = run(ends, period);
        assert_eq!((who, months.as_str()), (seen_by, judged), "{ends:?} {period:?}: {notes}");
        assert!(notes.contains(says), "{ends:?} {period:?}: {notes}");
    }
    // Nothing of it is said where there is nothing to say.
    let (who, months, notes) = run(&[], None);
    assert_eq!((who, months.as_str()), (seller, "2026-01..2026-06"));
    assert!(!notes.contains("judged") && !notes.contains("published"), "{notes}");
}

#[test]
fn of_a_silent_country_the_second_half_of_the_way_is_shown() {
    let code = |iso3: &str| json!(c(iso3).comtrade().unwrap());
    let after = |r: &Value| r["period"].to_string().trim_matches('"') > "202506";
    // Neither the origin nor Niue publishes anything. The United States still say what they buy there.
    let silent = |_: bool, r: &mut Value| r["reporterCode"] != code("TKL") && r["reporterCode"] != code("NIU");
    let (_dir, store) = store();
    let t = watch(&store, &changed(&store, &silent));
    let s = &t.searches[0];
    assert_eq!((s.seen_by, surges(s)), (Side::Importer, vec![]));
    // Of whom they buy the most, the first: Niue is not lost at the end of a long list.
    assert_eq!(s.not_known[0].country, c("NIU"), "{:?}", s.not_known);
    assert!(s.not_known[0].why.contains("NIU has not published 2024-07"), "{:?}", s.not_known[0]);
    let [half] = &s.half_seen[..] else { panic!("{:?}", s.half_seen) };
    assert_eq!((half.country, half.series.side, half.series.partner), (c("NIU"), Side::Importer, c("NIU")));
    let rise = 1e3 * fraction(&expected()["trade"]["854231"]["2026-01..2026-06"]["surge_out_of_NIU_kusd"]);
    let freight = 1.06;
    let seen = half.after_usd - half.before_usd;
    assert!((seen / (rise * freight) - 1.0).abs() < 0.02, "{seen}");
    assert!((half.share_of_drop - 0.4).abs() < 0.02, "{half:?}");
    // It is no alert. But a ratio of 0 would be wrong: two fifths of what was lost can have come back.
    assert!(s.alerts.is_empty());
    let why = s.rerouting_absorption_ratio.why().unwrap();
    assert!(why.starts_with("NIU sold USA clearly more than before"), "{why}");
    assert!(why.contains("Between 0 % and 4") && s.absorption_range.known().is_none(), "{why}");
    assert!(s.notes.iter().any(|n| n.starts_with("What USA buys from NIU went from")), "{:?}", s.notes);
    // How many would look like this by chance is said beside it: it is few of the few that sell the good.
    let by_chance = *s.half_seen_by_chance.known().unwrap();
    assert!(by_chance > 0.0 && by_chance < 0.2, "{by_chance}");
    assert!(s.notes.iter().any(|n| n.contains("would look like this if nothing had happened")), "{:?}", s.notes);
    let looked = s.likely_intermediaries.iter().find(|l| l.country == c("NIU")).unwrap();
    assert_eq!((looked.verdict, looked.series[1].side), (Verdict::Unknown, Side::Importer));
    assert!(looked.detail.contains("What USA says it bought there went from"), "{}", looked.detail);
    // Of the good for which nothing goes around, Niue is not known either, and there is nothing to show.
    let quiet = &t.searches[1];
    assert!(
        quiet.not_known.iter().any(|n| n.country == c("NIU")) && quiet.half_seen.is_empty(),
        "{:?}",
        quiet.half_seen
    );
    assert!(!quiet.notes.iter().any(|n| n.contains("would look like this")), "{:?}", quiet.notes);
    assert_eq!(quiet.rerouting_absorption_ratio, Maybe::Known(0.0));
    // Of both goods together the first has lost 15 of 19.5 million, and nobody knows how much of it came back.
    let why = t.absorption_ratio.why().unwrap();
    assert!(why.contains("for 854231 it is not known, and that is 77 %"), "{why}");
    assert!(t.absorption_range.known().is_none());

    // If it can only have been little, there is a ratio, and the upper end of the range has it.
    let little = |list: bool, r: &mut Value| {
        if !list && after(r) && r["partnerCode"] == code("NIU") && r["reporterCode"] == code("USA") {
            for v in ["primaryValue", "cifvalue", "netWgt"] {
                r[v] = r[v].as_f64().map_or(Value::Null, |x| json!(x * 0.28));
            }
        }
        silent(list, r)
    };
    let (_dir, store) = self::store();
    let t = watch(&store, &changed(&store, &little));
    let s = &t.searches[0];
    let [half] = &s.half_seen[..] else { panic!("{:?}", s.not_known) };
    assert!((0.05..0.09).contains(&half.share_of_drop), "{half:?}");
    let range = s.absorption_range.known().unwrap();
    assert_eq!((s.rerouting_absorption_ratio.known(), range.low), (Some(&0.0), 0.0));
    assert!((half.share_of_drop..0.1).contains(&range.high), "{range:?}");
    // A good that hides everything but is small beside the other does not hide the total, and counts in its upper end.
    let small = |list: bool, r: &mut Value| {
        if !list && r["cmdCode"] == "854231" {
            for v in ["primaryValue", "cifvalue", "fobvalue", "netWgt"] {
                r[v] = r[v].as_f64().map_or(Value::Null, |x| json!(x / 100.0));
            }
        }
        silent(list, r)
    };
    let (_dir, store) = self::store();
    let t = watch(&store, &changed(&store, &small));
    assert!(t.searches[0].rerouting_absorption_ratio.known().is_none() && t.absorption_ratio == Maybe::Known(0.0));
    let high = t.absorption_range.known().unwrap().high;
    let quiet = t.searches[1].absorption_range.known().unwrap().high;
    assert!((high - (quiet * 4.5 + 0.15) / 4.65).abs() < 0.002, "{high} {quiet}");
    assert!(t.notes.iter().any(|n| n.contains("trade in 854231 came back is not known")), "{:?}", t.notes);

    // The same kilograms at a higher price are no goods that went around.
    let dearer = |list: bool, r: &mut Value| {
        if !list && after(r) && r["partnerCode"] == code("NIU") && r["reporterCode"] == code("USA") {
            r["netWgt"] = json!((r["netWgt"].as_f64().unwrap() / 7.0).round());
        }
        silent(list, r)
    };
    let (_dir, store) = self::store();
    let t = watch(&store, &changed(&store, &dearer));
    assert!(t.searches[0].half_seen.is_empty(), "{:?}", t.searches[0].half_seen);
    // Nor is there anything to go around if the direct trade has grown.
    let more = |list: bool, r: &mut Value| {
        if !list && after(r) && r["partnerCode"] == code("TKL") && r["reporterCode"] == code("USA") {
            for v in ["primaryValue", "cifvalue", "netWgt"] {
                r[v] = r[v].as_f64().map_or(Value::Null, |x| json!(x * 10.0));
            }
        }
        silent(list, r)
    };
    let (_dir, store) = self::store();
    let t = watch(&store, &changed(&store, &more));
    let s = &t.searches[0];
    assert!(s.half_seen.is_empty() && s.not_known.iter().any(|n| n.country == c("NIU")));
    assert!(s.half_seen_by_chance.why().unwrap().contains("did not fall"), "{:?}", s.half_seen_by_chance);
    assert!(s.rerouting_absorption_ratio.known().is_none());
    // Where the origin tells what it sent to Niue, the first half is known, whatever Niue keeps to itself.
    let told = |_: bool, r: &mut Value| r["reporterCode"] != code("NIU");
    let (_dir, store) = self::store();
    let t = watch(&store, &changed(&store, &told));
    let s = &t.searches[0];
    assert_eq!((s.seen_by, s.half_seen.len(), s.not_known.len()), (Side::Exporter, 0, 0), "{:?}", s.not_known);
    assert_eq!(surges(s), [("NIU", Strength::Strong)]);
}

#[test]
fn without_any_report_there_is_a_reason_and_no_result() {
    let (_dir, store) = store();
    let silent = |_: bool, r: &mut Value| !["TKL", "USA"].iter().any(|x| r["reporterCode"] == c(x).comtrade().unwrap());
    let t = watch(&store, &changed(&store, &silent));
    assert!(t.searches.is_empty() && t.absorption_ratio.known().is_none());
    assert_eq!(t.not_searched.len(), 2);
    assert!(t.not_searched[0].why.contains("TKL publishes nothing about it by months"), "{}", t.not_searched[0].why);
    // And if the last month is older than the measure:
    let (_dir, store) = self::store();
    let late = |_: bool, r: &mut Value| r["period"].to_string().trim_matches('"') < "202507";
    let t = watch(&store, &changed(&store, &late));
    assert!(
        t.not_searched[0].why.contains("has published nothing about it after 2025-06"),
        "{}",
        t.not_searched[0].why
    );
}

/// A seller who began to publish only shortly before the measure cannot say what was usual, but the buyers can.
#[test]
fn a_seller_without_a_year_before_leaves_the_word_to_the_buyers() {
    let run = |first: &[(&str, &str)]| {
        let from = |_: bool, r: &mut Value| {
            let month = r["period"].to_string().trim_matches('"').to_string();
            !first.iter().any(|(who, first)| r["reporterCode"] == c(who).comtrade().unwrap() && month.as_str() < *first)
        };
        let (_dir, store) = store();
        let world = changed(&store, &from);
        Trace::new(&store, &world).unwrap().search(&case("854231", None))
    };
    // The year before the measure begins in July 2024, and nine of its months are enough.
    let s = run(&[("TKL", "202410")]).unwrap();
    assert_eq!((s.seen_by, s.judged), (Side::Exporter, p("2026-01..2026-06")));
    let s = run(&[("TKL", "202411")]).unwrap();
    assert_eq!((s.seen_by, s.judged), (Side::Importer, p("2026-01..2026-06")));
    assert!(
        s.notes[0].starts_with("TKL says only for 8 of the 12 months before what it sold, so all"),
        "{:?}",
        s.notes
    );
    let why = run(&[("TKL", "202411"), ("USA", "202501")]).unwrap_err().0;
    let both = "TKL tells it for only 8 of the 12 months before and USA tells it for only 6 of the 12 months before";
    assert!(why.contains(both), "{why}");
}

#[test]
fn what_is_sent_on_elsewhere_or_is_only_dearer_is_weak() {
    let after = |r: &Value| r["period"].to_string().trim_matches('"') > "202506";
    let code = |iso3: &str| json!(c(iso3).comtrade().unwrap());
    // Niue sells no more to the United States than before.
    let keeps = |list: bool, r: &mut Value| {
        if !list
            && after(r)
            && ((r["reporterCode"] == code("NIU") && r["flowCode"] == "X")
                || (r["partnerCode"] == code("NIU") && r["flowCode"] == "M"))
        {
            for v in ["primaryValue", "cifvalue", "fobvalue", "netWgt"] {
                r[v] = r[v].as_f64().map_or(Value::Null, |x| json!((x / 7.0).round()));
            }
        }
        true
    };
    let (_dir, store) = store();
    let t = watch(&store, &changed(&store, &keeps));
    assert_eq!(surges(&t.searches[0]), [("NIU", Strength::Weak)]);
    assert_eq!(t.searches[0].rerouting_absorption_ratio, Maybe::Known(0.0), "a weak alert does not dampen anything");
    assert_eq!(t.absorption_ratio, Maybe::Known(0.0));
    // The same weight as before, at four times the price.
    let dearer = |list: bool, r: &mut Value| {
        if !list && after(r) && r["partnerCode"] == code("NIU") && r["reporterCode"] == code("TKL") {
            r["netWgt"] = json!((r["netWgt"].as_f64().unwrap() / 4.0).round());
        }
        true
    };
    let (_dir, store) = self::store();
    let t = watch(&store, &changed(&store, &dearer));
    let a = &t.searches[0].alerts.iter().find(|a| a.kind == AlertKind::IntermediarySurge).unwrap();
    let weight = a.checks.iter().find(|c| c.name == "weight").unwrap();
    assert_eq!((a.strength, &weight.passed), (Strength::Weak, &Maybe::Known(false)));
}

#[test]
fn without_a_fall_nothing_goes_around() {
    let code = |iso3: &str| json!(c(iso3).comtrade().unwrap());
    // Tokelau sells the United States ten times as much as it did, and Niue still gets more than ever.
    let more = |list: bool, r: &mut Value| {
        let direct = [(&r["reporterCode"], &r["partnerCode"]), (&r["partnerCode"], &r["reporterCode"])]
            .contains(&(&code("TKL"), &code("USA")));
        if !list && direct && r["period"].to_string().trim_matches('"') > "202506" {
            for v in ["primaryValue", "cifvalue", "fobvalue", "netWgt"] {
                r[v] = r[v].as_f64().map_or(Value::Null, |x| json!(x * 10.0));
            }
        }
        true
    };
    let (_dir, other) = store();
    let one_of_two = |list: bool, r: &mut Value| r["cmdCode"] != "854232" || more(list, r);
    let t = watch(&other, &changed(&other, &one_of_two));
    let says = "The ratio is about 854231. In 854232 the direct trade did not fall clearly.";
    assert!(t.notes.iter().any(|n| n == says), "{:?}", t.notes);

    let (_dir, store) = store();
    let t = watch(&store, &changed(&store, &more));
    let s = &t.searches[0];
    assert!(!s.direct.fell && s.direct.after_usd > s.direct.before_usd);
    // Niue got much more. That is not usual, but nothing had to go around.
    let looked = s.likely_intermediaries.iter().find(|l| l.country == c("NIU")).unwrap();
    assert_eq!(looked.verdict, Verdict::Rose, "{looked:?}");
    assert!(looked.detail.ends_with("There is no alert, because the direct trade did not fall."), "{}", looked.detail);
    assert_eq!(surges(s), []);
    assert!(s.rerouting_absorption_ratio.why().unwrap().contains("did not fall"), "{:?}", s.rerouting_absorption_ratio);
    assert_eq!((s.by_chance.known(), t.absorption_ratio.known()), (None, None));
    assert!(
        s.notes.iter().any(|n| n == "The direct trade did not fall, so no country could be flagged."),
        "{:?}",
        s.notes
    );
}

#[test]
fn both_sides_of_a_corridor() {
    let (_dir, store) = store();
    let world = World::new(&store);
    let k =
        trace::corridor(&store, &world, "854231".parse().unwrap(), c("TKL"), c("NIU"), p("2024-01..2025-12")).unwrap();
    let names: Vec<String> = k.series.iter().map(ToString::to_string).collect();
    assert_eq!(
        names,
        [
            "TKL exports to NIU, 854231",
            "TKL imports from NIU, 854231",
            "NIU exports to TKL, 854231",
            "NIU imports from TKL, 854231"
        ]
    );
    assert!(k.series.iter().all(|s| s.is_sound() && s.months.len() == 24));
    assert_eq!(k.series[1].months[0].usd, Maybe::Known(0.0), "it buys nothing there, and says so");
    assert_eq!((k.years.len(), &k.notes), (8, &vec![]));
    for y in &k.years {
        match (&y.usd, &y.months_usd) {
            (Maybe::Known(year), Maybe::Known(months)) => assert!(close(*year, *months), "{y:?}"),
            (Maybe::Unknown(_), Maybe::Known(months)) => assert_eq!(*months, 0.0, "{y:?}"),
            _ => panic!("{y:?}"),
        }
    }
    let ask = |good: &str, a: &str, b: &str, when: &str| {
        trace::corridor(&store, &world, good.parse().unwrap(), c(a), c(b), p(when)).map_err(|e| e.0)
    };
    assert!(ask("854231", "TKL", "TKL", "2024").unwrap_err().contains("itself"));
    assert!(ask("854231", "TKL", "NIU", "1990..2024").unwrap_err().contains("at most"));
    assert!(ask("854299", "TKL", "NIU", "2024").unwrap_err().contains("no code of HS2022"));
    // If the yearly data say something else than the months, it is said, once for each report and with the largest difference.
    let corrected = |list: bool, r: &mut Value| {
        if !list && r["period"] == "2025" && r["reporterCode"] == c("NIU").comtrade().unwrap() && r["flowCode"] == "M" {
            r["primaryValue"] = json!(r["primaryValue"].as_f64().unwrap() * 4.0);
            r["cifvalue"] = r["primaryValue"].clone();
        }
        true
    };
    let (_other, second) = self::store();
    let k = trace::corridor(
        &second,
        &changed(&second, &corrected),
        "854231".parse().unwrap(),
        c("TKL"),
        c("NIU"),
        p("2024-01..2025-12"),
    )
    .unwrap();
    let [note] = &k.notes[..] else { panic!("{:?}", k.notes) };
    assert!(note.starts_with("What NIU says it bought from TKL in 2025 is "), "{note}");
    assert!(note.ends_with("Countries correct the yearly data for longer than the months."), "{note}");
    // Nobody has published 2030.
    let k = ask("854231", "TKL", "NIU", "2030-01").unwrap();
    assert!(k.series.iter().all(|s| s.months[0].usd.why().is_some_and(|w| w.contains("has not published"))));
    assert_eq!(
        k.notes,
        [
            "What TKL sold to NIU and bought from NIU is not known: TKL has not published 2030-01.",
            "What NIU sold to TKL and bought from TKL is not known: NIU has not published 2030-01."
        ]
    );
}

#[test]
fn the_year_before_a_corridor() {
    let (_dir, store) = store();
    let world = World::new(&store);
    let ask = |a: &str, b: &str, when: &str| {
        trace::corridor(&store, &world, "854231".parse().unwrap(), c(a), c(b), p(when)).unwrap()
    };
    let k = ask("TKL", "NIU", "2025-01..2025-06");
    assert!(k.year_before.why().unwrap().contains("`dragonfly sync`"), "{:?}", k.year_before);
    let archive = world.fetch(&dragonfly_model::baci::request()).unwrap();
    let k = ask("TKL", "NIU", "2025-01..2025-06");
    let y = k.year_before.known().unwrap();
    // 24 of 384 million; and nothing comes back.
    assert_eq!((y.year, y.exports_usd, y.imports_usd), (2024, 24e6, 0.0));
    assert_eq!((&y.share_of_exports, y.share_of_imports.known()), (&Maybe::Known(24.0 / 384.0), None));
    assert!(k.sources.contains(&archive.provenance));
    let y = ask("NIU", "TKL", "2025-01").year_before.into_known().unwrap();
    assert_eq!((y.exports_usd, y.imports_usd, y.share_of_imports), (0.0, 24e6, Maybe::Known(1.0)));
    let k = ask("TKL", "NIU", "2024-07..2025-06");
    assert!(k.year_before.why().unwrap().contains("begins in 2024"), "{:?}", k.year_before);
    // BACI has nothing under this number, because all oil products stand under another one there.
    let oil = trace::corridor(&store, &world, "271019".parse().unwrap(), c("TKL"), c("NIU"), p("2025-01")).unwrap();
    assert!(oil.year_before.why().unwrap().contains("only together with other goods"), "{:?}", oil.year_before);
}

#[test]
fn a_mirror_with_and_without_a_gap() {
    let (_dir, store) = store();
    let world = World::new(&store);
    let ask = |good: &str, a: &str, b: &str, when: &str| {
        trace::mirror(&store, &world, good.parse().unwrap(), c(a), c(b), p(when)).unwrap()
    };
    let late = ask("854231", "TKL", "NIU", "2026-01..2026-06");
    let early = ask("854231", "TKL", "NIU", "2025-07..2025-12");
    // In 2026 it has been there for half of the year before, and is no longer unusual.
    assert_eq!(late.alert.as_ref().map(|a| a.strength), Some(Strength::Weak));
    let a_month = 1e3 * fraction(&expected()["mirror_gap_TKL_NIU_854231_kusd"]) / 1.06;
    assert!(close(late.gap_usd.known().unwrap().central, 6.0 * a_month), "{:?}", late.gap_usd);
    for d in [&early, &late] {
        let sum: f64 = d.months.iter().map(|m| m.gap_usd.known().unwrap().central).sum();
        assert!(close(sum, d.gap_usd.known().unwrap().central));
        assert!(close(*d.gap_share.known().unwrap(), 5.0 / 8.0), "{:?}", d.gap_share);
    }
    let d = early;
    let a = d.alert.as_ref().unwrap();
    assert_eq!((a.kind, a.strength, a.intermediary_country), (AlertKind::MirrorGap, Strength::Strong, None));
    assert!(a.rerouting_absorption_ratio.known().is_none());
    assert_eq!(differences(a), Vec::<String>::new());
    assert!(!d.innocent_explanations.is_empty());
    assert_eq!(d.notes[0], NO_PROOF);
    // Between these two only freight is between the reports.
    for (good, a, b) in [("854231", "TKL", "USA"), ("854232", "TKL", "NIU"), ("854231", "NIU", "USA")] {
        let d = ask(good, a, b, "2026-01..2026-06");
        assert_eq!(d.alert, None, "{good} {a} {b}: {:?}", d.gap_usd);
        assert!(d.gap_usd.known().unwrap().includes_zero(), "{good} {a} {b}: {:?}", d.gap_usd);
    }
    // The last two months of Saint Pierre are not there yet: four of six can be compared.
    let d = ask("854231", "TKL", "SPM", "2026-01..2026-06");
    assert_eq!(d.months.iter().filter(|m| m.gap_usd.known().is_some()).count(), 4, "{:?}", d.months);
    assert_eq!(
        d.notes[2..],
        ["What SPM bought from TKL is known for only 4 of these 6 months: SPM has not published 2026-05."],
        "of the year before nothing is missing"
    );
    assert_eq!(late.notes.len(), 2, "{:?}", late.notes);
    let d = ask("854231", "TKL", "SPM", "2026-05..2026-06");
    assert!(d.gap_usd.why().unwrap().contains("SPM has not published 2026-05"), "{:?}", d.gap_usd);
    assert_eq!((d.alert, d.checks), (None, vec![]));
}

#[test]
fn a_plan_asks_nobody_and_counts_what_is_missing() {
    let (_dir, store) = store();
    let items = [item("854231"), item("854232")];
    let before = trace::plan(&store, &shock(), &items, None).unwrap();
    assert_eq!(before.len(), 1, "nobody here is in the EU");
    assert_eq!((before[0].questions, before[0].stored), (73, None), "a guess, before anything is known");
    assert!(before[0].bytes.known().is_none());
    let world = changed(&store, &|_, _| true);
    watch(&store, &world);
    let asked = world.asked.borrow().len();
    let done = trace::plan(&store, &shock(), &items, None).unwrap();
    assert_eq!((done[0].questions, &done[0].bytes), (0, &Maybe::Known(0)));
    assert!(done[0].stored.is_some());
    // A year before and a year after, two questions each, for two goods; and once the list of what is published.
    assert_eq!(asked, 2 * 24 * 2 + 1);
    let mut german = item("854231");
    german.origin = c("DEU");
    let plan = trace::plan(&store, &shock(), &[german], None).unwrap();
    // The good, what is left of its chapter, the totals, and the rates.
    assert_eq!((plan.len(), plan[1].questions), (2, 4), "{plan:?}");
}

#[test]
fn an_error_of_the_network_ends_it_at_once() {
    struct Broken<'a>(World<'a>, RefCell<usize>);
    impl Fetch for Broken<'_> {
        fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
            *self.1.borrow_mut() += 1;
            if *self.1.borrow() > 5 {
                return Err(FetchError::Broken { url: r.url.clone(), why: "stopped by the user".into() });
            }
            self.0.fetch(r)
        }
    }
    let (_dir, store) = store();
    let broken = Broken(World::new(&store), RefCell::new(0));
    let e = trace::watch(&store, &broken, &shock(), &[item("854231"), item("854232")], None).unwrap_err();
    assert!(e.0.contains("stopped by the user"), "{e}");
    assert_eq!(*broken.1.borrow(), 6, "it goes on with nothing");
}

#[test]
fn an_answer_that_cannot_be_read_spoils_only_its_good() {
    let (_dir, store) = store();
    let strange = |list: bool, r: &mut Value| {
        if !list && r["cmdCode"] == "854231" && r["period"] == "202603" {
            r["primaryValue"] = json!(-5);
        }
        true
    };
    let t = watch(&store, &changed(&store, &strange));
    assert_eq!((t.searches.len(), t.not_searched.len()), (1, 1));
    assert!(t.not_searched[0].why.contains("below zero"), "{}", t.not_searched[0].why);
}

#[test]
fn questions_that_make_no_sense_have_an_answer() {
    let (_dir, store) = store();
    let world = World::new(&store);
    let t = Trace::new(&store, &world).unwrap();
    let no = |change: &dyn Fn(&mut Case), says: &str| {
        let mut k = case("854231", None);
        change(&mut k);
        let e = t.search(&k).unwrap_err();
        assert!(e.0.contains(says), "{e}");
    };
    no(&|k| k.destination = k.origin, "to itself");
    no(&|k| k.good = "854299".parse().unwrap(), "is no code of HS2022");
    no(&|k| k.period = Some(p("2025-06..2025-12")), "begins before 2025-07");
    no(&|k| k.period = Some(p("2027")), "is not known");
}

#[test]
fn a_measure_in_the_middle_of_a_month_is_judged_from_the_next_one() {
    let (_dir, store) = store();
    let world = World::new(&store);
    let mut k = case("854231", None);
    k.since = "2025-07-15".parse().unwrap();
    let s = Trace::new(&store, &world).unwrap().search(&k).unwrap();
    assert_eq!((s.baseline, s.judged), (p("2024-07..2025-06"), p("2026-01..2026-06")));
    k.period = Some(p("2025-07..2025-12"));
    let e = Trace::new(&store, &world).unwrap().search(&k).unwrap_err();
    assert!(e.0.contains("the first whole month"), "{e}");
}
