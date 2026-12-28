use super::*;
use crate::made_up;

fn list(r: Registry) -> List {
    List::read(r, made_up::list(r).unwrap()).unwrap()
}

fn found(l: &List, q: &str) -> Vec<(String, String)> {
    let by = |f: FoundBy| match f {
        FoundBy::EntryId => "id".to_string(),
        FoundBy::Name { name, .. } => name,
        FoundBy::Number { kind, value } => format!("{kind}: {value}"),
    };
    l.exactly(q).into_iter().map(|(e, f)| (e.id.clone(), by(f))).collect()
}

fn near(l: &List, q: &str) -> Vec<(String, Likeness)> {
    l.near(q).0.into_iter().map(|n| (n.entry_id, n.how)).collect()
}

fn date(s: &str) -> Date {
    s.parse().unwrap()
}

#[test]
fn the_american_list_is_read() {
    let l = list(Registry::OfacSdn);
    assert_eq!((l.published.clone(), l.entries.len()), (Maybe::Known(date("2025-06-20")), 7));
    let e = l.entry("101").unwrap();
    assert_eq!((e.kind, e.title(), e.programmes.len()), (EntryKind::Entity, "ATOLL CHIP WORKS CO., LTD.", 2));
    assert_eq!(e.countries.iter().map(Country::to_string).collect::<Vec<_>>(), ["NIU", "TKL"]);
    assert_eq!(e.numbers, [Number { kind: "Tax ID No.".into(), value: "7700000101".into() }]);
    assert_eq!(e.remarks, "Secondary sanctions risk: made up, section 1 of nothing");
    assert!(e.listed_on.why().is_some());
    let kinds: Vec<_> = l.entries.iter().map(|e| e.kind).collect();
    use EntryKind::*;
    assert_eq!(kinds, [Entity, Person, Vessel, Aircraft, Entity, Person, Person]);
    let ship = l.entry("103").unwrap();
    assert!(ship.numbers.contains(&Number { kind: "IMO".into(), value: "1234567".into() }), "{:?}", ship.numbers);
    assert!(ship.remarks.contains("Vessel owner: Atoll Chip Works") && ship.countries.len() == 1);
    assert_eq!(l.entry("105").unwrap().title(), "NORTH & SOUTH TRADING S.A.");
}

#[test]
fn the_american_list_says_the_same_as_csv() {
    let [sdn, alt, add, comments] = made_up::SDN_AS_CSV;
    let a = list(Registry::OfacSdn);
    let b = ofac_from_csv(sdn, alt, add, comments).unwrap();
    assert!(b.published.why().is_some());
    let says = |l: &List| {
        let mut names = l
            .entries
            .iter()
            .map(|e| (e.id.clone(), e.kind, e.names.clone(), e.programmes.clone(), e.countries.clone()));
        names.by_ref().collect::<Vec<_>>()
    };
    assert_eq!(says(&a), says(&b));
    // A remark that goes on in the other file, in the middle of a word.
    assert!(b.entry("101").unwrap().names.iter().any(|n| n.text == "ACW" && n.kind == NameKind::WeakAlias));
    assert!(ofac_from_csv(sdn, "999,1,\"aka\",\"X\",-0- \r\n", add, comments).unwrap_err().0.contains("999"));
    assert!(ofac_from_csv("101,\"A\"\r\n", "", "", "").unwrap_err().0.contains("12"));
}

#[test]
fn the_european_and_the_british_list_are_read() {
    let l = list(Registry::EuSanctions);
    assert_eq!((l.published.clone(), l.entries.len()), (Maybe::Known(date("2025-06-21")), 2));
    let e = l.entry("EU.9001.1").unwrap();
    assert_eq!(
        (e.kind, e.title(), &e.listed_on),
        (EntryKind::Entity, "Atoll Chip Works Co., Ltd.", &Maybe::Known(date("2025-05-30")))
    );
    assert_eq!(e.names.iter().map(|n| n.kind).collect::<Vec<_>>(), [NameKind::Primary, NameKind::OtherScript]);
    assert_eq!(e.act.clone().unwrap().0, "2025/9001 (OJ L)");
    assert_eq!((e.programmes.join(" "), e.countries[0].to_string()), ("MADEUP".into(), "TKL".into()));
    assert!(l.entry("EU.9002.2").unwrap().listed_on.why().is_some());

    let l = list(Registry::UkSanctions);
    assert_eq!((l.published.clone(), l.entries.len()), (Maybe::Known(date("2025-06-23")), 3));
    let e = l.entry("MUP0001").unwrap();
    assert_eq!(
        (e.title(), e.measures.join(", ")),
        ("Atoll Chip Works Company Limited", "Asset freeze, Trust Services Sanctions".into())
    );
    assert_eq!(e.listed_on, Maybe::Known(date("2025-06-01")));
    let kinds: Vec<_> = e.names.iter().map(|n| (n.text.as_str(), n.kind)).collect();
    assert!(
        kinds.contains(&("ACW", NameKind::WeakAlias)) && kinds.contains(&("Атолл Чип Воркс", NameKind::OtherScript)),
        "{kinds:?}"
    );
    let person = l.entry("MUP0002").unwrap();
    assert_eq!((person.title(), person.countries[0].to_string()), ("Ivan Testovich MADEUPOV", "TKL".into()));
}

#[test]
fn only_the_same_name_is_a_match() {
    let l = list(Registry::OfacSdn);
    for q in [
        "ATOLL CHIP WORKS CO., LTD.",
        "atoll chip works co., ltd.",
        "  Atoll\u{a0}Chip  Works Co., Ltd. ",
        "Atoll Chip\u{200b} Works Co., Ltd.",
    ] {
        assert_eq!(found(&l, q), [("101".to_string(), "ATOLL CHIP WORKS CO., LTD.".to_string())], "{q:?}");
    }
    assert_eq!(found(&l, "Atoll Semiconductor").len(), 1);
    // The same person whichever name comes first; and two entries can have one name.
    for q in ["MADEUPOV, Ivan Testovich", "Ivan Testovich Madeupov"] {
        assert_eq!(found(&l, q).iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["102", "107"], "{q}");
    }
    // An accent in two signs is the same letter; without the accent it is another name.
    assert_eq!(found(&l, "José Example Nu\u{301}n\u{303}ez").len(), 1);
    for q in [
        "",
        " ",
        "Atoll",
        "Atoll Chip Works",
        "Atoll Chip Works Co Ltd",
        "Chip Works Atoll Co., Ltd.",
        "ACW",
        "Jose Example Nunez",
        "Madeupov",
        "Атолл Чип Воркс",
        "\u{410}toll Chip Works Co., Ltd.",
        "ATOLL CHIP WORKS CO., LTD. (not)",
        "PAPER PLANE",
        "-0-",
    ] {
        assert!(found(&l, q).is_empty(), "{q:?} was found");
    }
}

#[test]
fn what_is_only_alike_says_in_what() {
    use Likeness::*;
    let l = list(Registry::OfacSdn);
    for (q, id, how) in [
        ("Atoll Chip Works Co Ltd", "101", PunctuationOrAccents),
        ("ACW", "101", WeakAlias),
        ("Jose Example Nunez", "106", PunctuationOrAccents),
        ("\u{410}toll Chip Works Co., Ltd.", "101", LookAlikeLetters),
        ("Atoll Chip Works LLC", "101", LegalForm),
        ("Atoll Chip Works", "101", LegalForm),
        ("Works Atoll Chip Co., Ltd.", "101", WordOrder),
        ("Semiconductor Atoll", "101", WordOrder),
        ("Иван Тестович Мадеупов", "102", Transliteration),
        ("Atoll", "101", Contained),
        ("Atoll Chip Works of the Southern Lagoon", "101", Contained),
        ("Atol Semiconductor", "101", Spelling),
        ("Ivan Madeupow", "102", Spelling),
        ("North and South Trading SA", "105", Contained),
    ] {
        let n = near(&l, q);
        assert_eq!(n.first(), Some(&(id.to_string(), how)), "{q}: {n:?}");
        assert!(found(&l, q).is_empty(), "{q}");
    }
    let uk = list(Registry::UkSanctions);
    assert_eq!(near(&uk, "атолл чип воркс")[0], ("MUP0001".into(), OtherScript));
    assert!(
        near(&l, "Zzyzx Holding").is_empty()
            && near(&l, "").is_empty()
            && near(&l, "!!!").is_empty()
            && near(&l, "Ltd").is_empty()
    );
    // What is a match is not shown a second time as near.
    assert!(near(&l, "Atoll Semiconductor").is_empty() && near(&l, "Ivan Testovich Madeupov").is_empty());
}

#[test]
fn numbers_need_to_be_of_the_kind_that_was_asked_for() {
    let l = list(Registry::OfacSdn);
    let ids = |l: &List, q: &str| found(l, q).into_iter().map(|f| f.0).collect::<Vec<_>>().join(" ");
    for q in ["IMO 1234567", "imo1234567", "IMO: 1234567", "1234567"] {
        assert_eq!(ids(&l, q), "103", "{q}");
    }
    for q in ["tax id 7700000101", "INN 7700000101", "Tax ID No.: 7700000101"] {
        assert_eq!(ids(&l, q), "101", "{q}");
    }
    assert_eq!((ids(&l, "P00000102"), ids(&l, "passport P00000102")), ("102".into(), "102".into()));
    assert_eq!((ids(&l, "uid 101"), ids(&l, "entry 104")), ("101".into(), "104".into()));
    for q in [
        // Goods, and no entry with this number.
        "101",
        "854231",
        "passport 7700000101",
        "IMO 7700000101",
        "phone 7700000101",
        "IMO 1234568",
        "tax id 770000010",
        "00101",
        "uid 999",
        "Tokelau 7700000101",
    ] {
        assert_eq!(ids(&l, q), "", "{q}");
    }
    assert!(mistyped("IMO 1234568").unwrap().contains("last digit") && mistyped("IMO 123456").is_some());
    assert!([mistyped("1234567"), mistyped("tax id 1234568"), mistyped("Atoll")].iter().all(Option::is_none));
    let uk = list(Registry::UkSanctions);
    assert_eq!(
        (ids(&uk, "1234567"), ids(&uk, "registration 190000101"), ids(&uk, "mup0003")),
        ("MUP0003".into(), "MUP0001".into(), "MUP0003".into())
    );
    let eu = list(Registry::EuSanctions);
    assert_eq!((ids(&eu, "inn 7700000101"), ids(&eu, "EU.9002.2")), ("EU.9001.1".into(), "EU.9002.2".into()));
}

#[test]
fn a_damaged_list_is_no_list() {
    let sdn = made_up::list(Registry::OfacSdn).unwrap();
    let bad = |r: Registry, text: &str, why: &str| {
        let e = List::read(r, text).unwrap_err().0;
        assert!(e.starts_with(r.as_str()) && e.contains(why), "{e}");
    };
    let i = sdn.find("  <sdnEntry>\n    <uid>107").unwrap();
    bad(Registry::OfacSdn, &format!("{}</sdnList>", &sdn[..i]), "says that it has \"7\" entries, and it has 6");
    bad(Registry::OfacSdn, &sdn[..i], "ends");
    bad(Registry::OfacSdn, &sdn.replace("06/20/2025", "20/06/2025"), "day");
    bad(Registry::OfacSdn, &sdn.replace("<uid>107</uid>", "<uid>106</uid>"), "two entries");
    bad(Registry::OfacSdn, &sdn.replace("<uid>107</uid>", ""), "without a number");
    bad(Registry::OfacSdn, "<html><body>Service unavailable</body></html>", "");
    bad(Registry::OfacSdn, "", "");
    let eu = made_up::list(Registry::EuSanctions).unwrap();
    bad(Registry::UkSanctions, eu, "");
    bad(Registry::EuSanctions, sdn, "");
    bad(Registry::EuSanctions, &eu.replace("2025-06-21T17", "someday"), "day");
    bad(Registry::FederalRegister, sdn, "no list of names");
}

#[test]
fn two_editions_are_compared() {
    let old = list(Registry::OfacSdn);
    let text = made_up::list(Registry::OfacSdn).unwrap();
    let i = text.find("  <sdnEntry>\n    <uid>107").unwrap();
    let new =
        text[..i].replace("<uid>104</uid>", "<uid>108</uid>").replace("ACW</lastName>", "ATOLL WAFERS</lastName>")
            + "</sdnList>";
    let new = List::read(Registry::OfacSdn, &new.replace(">7<", ">6<").replace("<country>Niue", "<country>Pitcairn"))
        .unwrap();
    let d = between(&old, &new);
    let ids = |b: &[Brief]| b.iter().map(|b| b.entry_id.clone()).collect::<Vec<_>>().join(" ");
    assert_eq!((ids(&d.added), ids(&d.removed)), ("108".into(), "104 107".into()));
    assert_eq!(d.changed.iter().map(|c| c.entry_id.as_str()).collect::<Vec<_>>(), ["101", "105"]);
    let f = &d.changed[0].fields;
    assert_eq!(f.iter().map(|f| f.field.as_str()).collect::<Vec<_>>(), ["names", "countries"]);
    assert_eq!((f[0].added.join(" "), f[0].removed.join(" ")), ("ATOLL WAFERS".into(), "ACW".into()));
    assert_eq!((f[1].added.join(" "), f[1].removed.join(" ")), ("PCN".into(), "NIU".into()));
    let same = between(&old, &list(Registry::OfacSdn));
    assert!(same.added.is_empty() && same.removed.is_empty() && same.changed.is_empty());
}

#[test]
fn editions_come_from_the_store() {
    let t = tempfile::tempdir().unwrap();
    let store = Store::open(&t.path().join("store")).unwrap();
    let r = Registry::UkSanctions;
    assert!(newest(&store, r).unwrap().is_none());
    assert!(changes(&store, r).unwrap().why().unwrap().contains("no edition"));
    let text = made_up::list(r).unwrap();
    let keep = |text: &str| {
        store.keep_bytes(text.as_bytes(), source(r), "https://sanctionslist.fcdo.gov.uk/x.xml", UK_LICENCE).unwrap()
    };
    let first = keep(text);
    assert!(changes(&store, r).unwrap().why().unwrap().contains("only one"));
    let (l, e) = newest(&store, r).unwrap().unwrap();
    assert_eq!((l.entries.len(), e.entries, e.sha256), (3, 3, first.provenance.sha256));
    keep(&text.replace("MUP0003", "MUP0004").replace("23/06/2025", "24/06/2025"));
    let c = changes(&store, r).unwrap();
    let c = c.known().unwrap();
    assert_eq!(
        (c.older.published.clone(), c.newer.published.clone()),
        (Maybe::Known(date("2025-06-23")), Maybe::Known(date("2025-06-24")))
    );
    assert_eq!(
        (c.difference.added[0].entry_id.as_str(), c.difference.removed[0].entry_id.as_str()),
        ("MUP0004", "MUP0003")
    );
    assert_eq!(serde_json::from_str::<Changes>(&serde_json::to_string(c).unwrap()).unwrap(), *c);
}

#[test]
fn the_lists_are_found_and_fetched() {
    let t = tempfile::tempdir().unwrap();
    let world = made_up::world(t.path()).unwrap();
    for r in [Registry::OfacSdn, Registry::OfacConsolidated, Registry::EuSanctions, Registry::UkSanctions] {
        let e = sync(&world, r).unwrap();
        assert_eq!((e.registry, e.entries), (r, list(r).entries.len()));
        assert_eq!(e.sha256, ContentHash::of(made_up::list(r).unwrap().as_bytes()));
    }
    assert!(sync(&world, Registry::FederalRegister).is_err());
}

/// Whatever is damaged in a list or a question: no panic, and no match that is not in the list.
#[test]
fn random_damage() {
    let pieces = [
        "<",
        ">",
        "</",
        "&",
        "&#x110000;",
        "<uid>",
        "]]>",
        "\u{202e}",
        "\u{0}",
        "٠٦/٢٠/٢٠٢٥",
        "31/02/2025",
        "9999-99-99",
        "\u{130}",
    ];
    let queries = [
        "Atoll Chip Works Company Limited",
        "IMO 1234567",
        "inn 7700000101",
        "MUP0001",
        "uid 106",
        "Атолл Чип Воркс",
        "passport P00000102",
    ];
    for r in [Registry::OfacSdn, Registry::OfacConsolidated, Registry::EuSanctions, Registry::UkSanctions] {
        let text = made_up::list(r).unwrap();
        let good = list(r);
        for seed in crate::damage::rounds(150) {
            let mut dice = crate::damage::Dice::new(seed + 11);
            let _ = List::read(r, &dice.damage(text, &pieces));
            let q = dice.pick(&queries);
            let q = dice.damage(q, &pieces);
            for (e, by) in good.exactly(&q) {
                if let FoundBy::Name { name, .. } = by {
                    let of = |t: &str| {
                        t.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>()
                    };
                    assert_eq!(of(&name), of(&q), "{seed}: {} for {q:?}", e.id);
                }
            }
            let _ = (good.near(&q), mistyped(&q));
        }
    }
}
