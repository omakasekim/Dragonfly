//! `dragonfly find`: what the official journals and lists have on a code, a number or a name.
//!
//! What a notice bears out comes back as whole shocks. They are kept as offers, so that `dragonfly run` takes one by its id and
//! nobody has to write JSON.

use dragonfly_core::{Date, Failure, Maybe, Party, PolicyShock, Registry, ShockId, Store};
use dragonfly_sense::gate::Refusal;
use dragonfly_sense::notices::{self, Later};
use dragonfly_sense::registry::Near;
use dragonfly_sense::verify::{
    AskedFor, ListEntry, Match, OfficialNotice, Ready, RegistryAnswer, RegistryQuery, Related,
};
use serde_json::{Value, json};

use super::out::{print_json, show, with_ticker};
use super::{Here, NO, YES};
use crate::doc::{Block, Span, Table, t};
use crate::format::maybe;
use crate::look::with_free_id;
use crate::text::{and, count, line};
use crate::{story, words};

/// The kind under which offers are kept.
const OFFERS: &str = "offer";
const JOURNALS: [Registry; 2] = [Registry::FederalRegister, Registry::EurLex];
const LISTS: [Registry; 4] =
    [Registry::OfacSdn, Registry::OfacConsolidated, Registry::EuSanctions, Registry::UkSanctions];
/// Of codes, of conditions and of other long lists so many are shown.
const SHOWN: usize = 12;

/// What somebody looks for, and where.
pub struct Wanted {
    pub what: String,
    /// Empty: wherever it can be.
    pub within: Vec<Registry>,
    pub country: Option<Party>,
    pub since: Option<Date>,
    pub until: Option<Date>,
}

/// The number of a European act as everybody writes it, `2024/2754` or `EU 833/2014`, in the words of the journal. It does not
/// say of which kind the act is, so there is one name for each kind.
fn acts(what: &str) -> Vec<String> {
    let before = |w: &&str| matches!(w.trim_end_matches('.').to_lowercase().as_str(), "eu" | "no" | "nr" | "reg");
    let words: Vec<&str> = what.split_whitespace().skip_while(before).collect();
    let Some((a, b)) = (if let [number] = words[..] { number.split_once('/') } else { None }) else { return vec![] };
    if ![a, b].iter().all(|n| (1..=4).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit())) {
        return vec![];
    }
    // Since 2015 the year comes first. Before that it came last.
    let said = match (a.parse(), b.parse()) {
        (Ok(2015..=2099), _) => format!("{a}/{b}"),
        (_, Ok(1950..=2014)) => format!("No {a}/{b}"),
        _ => return vec![],
    };
    ["Regulation", "Decision", "Directive"].map(|kind| format!("{kind} (EU) {said}")).into()
}

/// Whether something was found.
fn there(a: &Result<RegistryAnswer, String>) -> bool {
    a.as_ref().is_ok_and(|a| matches!(a.r#match, Maybe::Known(Some(_))))
}

/// Where a question belongs if nobody says so: a number of a notice to its journal, a code of goods to both, a name to the
/// lists.
fn places(what: &str) -> Vec<Registry> {
    if !acts(what).is_empty() {
        return vec![Registry::EurLex];
    }
    let by_number: Vec<Registry> = JOURNALS.into_iter().filter(|r| notices::number(*r, what).is_some()).collect();
    // How Americans cite: Executive Order 14195, Proclamation 10908, 90 FR 9121.
    let words: Vec<String> = what.split_whitespace().map(str::to_lowercase).collect();
    let is_number = |w: &String| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
    let order =
        matches!(words.first().map(String::as_str), Some("executive" | "proclamation" | "eo" | "e.o." | "proc."));
    let page = matches!(&words[..], [a, fr, b] if is_number(a) && fr == "fr" && is_number(b));
    if order && words.last().is_some_and(is_number) || page {
        return vec![Registry::FederalRegister];
    }
    let code = !what.is_empty() && what.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ' '));
    match (by_number.is_empty(), code) {
        (false, _) => by_number,
        (true, true) => JOURNALS.to_vec(),
        (true, false) => LISTS.to_vec(),
    }
}

pub fn find(here: &Here, wanted: &Wanted) -> Result<u8, Failure> {
    let what = wanted.what.trim();
    let within = if wanted.within.is_empty() { places(what) } else { wanted.within.clone() };
    let mut e = here.engine("user")?;
    let mut answers: Vec<(Registry, Result<RegistryAnswer, String>)> = Vec::new();
    for registry in within {
        let mut ask = |what: &str| {
            let q = RegistryQuery {
                country: wanted.country,
                since: wanted.since,
                until: wanted.until,
                // A person does not count the words of the answer: the whole measure is better than a part of it.
                max_codes: u16::try_from(PolicyShock::MAX_CODES).ok(),
                ..RegistryQuery::new(what, registry)
            };
            let q = serde_json::to_value(&q).map_err(|e| e.to_string())?;
            let answer = with_ticker(|job| e.call("verify_policy_registry", q, job))?;
            answer.read::<RegistryAnswer>().map_err(|e| e.0)
        };
        let mut names = if registry == Registry::EurLex { acts(what) } else { vec![] }.into_iter();
        let mut answer = ask(names.next().as_deref().unwrap_or(what));
        // The first kind of which there is an act with this number. If there is none, it stays with what was said first.
        for name in names {
            if there(&answer) {
                break;
            }
            answer = Some(ask(&name)).filter(there).unwrap_or(answer);
        }
        if let Ok(a) = &mut answer {
            keep_offers(&e.store, a)?;
        }
        answers.push((registry, answer));
    }
    let found = answers.iter().any(|(_, a)| there(a));
    // What nobody could look at is no "no". Words are no such question: they only list what there is to choose from.
    let missing = answers.iter().find_map(|(r, a)| match a {
        Err(why) => Some((r, why.clone())),
        Ok(a) if a.asked_for == AskedFor::Words && !a.related.is_empty() => None,
        Ok(a) => a.r#match.why().map(|why| (r, why.to_string())),
    });
    if here.json {
        let all = answers.iter().map(|(r, a)| match a {
            Ok(a) => serde_json::to_value(a).map_err(|e| Failure(e.to_string())),
            Err(why) => Ok(json!({"registry": r, "error": why})),
        });
        print_json(&all.collect::<Result<Vec<Value>, _>>()?);
    } else {
        let mut blocks: Vec<Block> = answers.iter().flat_map(|(registry, a)| shown(*registry, a)).collect();
        let here: Vec<&RegistryAnswer> = answers.iter().filter_map(|(_, a)| a.as_ref().ok()).collect();
        let shared = |n: &&str| here.iter().all(|a| a.notes.iter().any(|m| m == n));
        fn of(a: &RegistryAnswer) -> Vec<&str> {
            a.notes.iter().map(String::as_str).collect()
        }
        let mut notes = vec![("", here.first().map_or(vec![], |a| of(a).into_iter().filter(shared).collect()))];
        for a in &here {
            notes.push((a.registry.as_str(), of(a).into_iter().filter(|n| !shared(n)).collect()));
        }
        blocks.extend(story::unknowns(&notes));
        let ids: Vec<&ShockId> = here.iter().flat_map(|a| offered(a)).map(|r| &r.shock.shock_id).collect();
        blocks.extend(match ids[..] {
            [] => None,
            [id] => Some(Block::Paragraph(t(format!("dragonfly run {id} follows this measure to a brief.")))),
            [id, ..] => Some(Block::Paragraph(t(format!(
                "dragonfly run and an id follows one of these measures to a brief, such as: dragonfly run {id}"
            )))),
        });
        show(&blocks);
    }
    match missing {
        Some((registry, why)) if !found => Err(Failure(format!(
            "whether there is something is not known. {}: {}",
            registry.as_str(),
            line(&why, 1000)
        ))),
        _ => Ok(if found { YES } else { NO }),
    }
}

fn offered(a: &RegistryAnswer) -> Vec<&Ready> {
    match &a.r#match {
        Maybe::Known(Some(Match::Notices(all))) => all.iter().flat_map(|n| &n.shocks).collect(),
        _ => vec![],
    }
}

/// Keeps the shocks of an answer under ids that no other accepted shock has, and writes these into the answer.
fn keep_offers(store: &Store, a: &mut RegistryAnswer) -> Result<(), Failure> {
    let Maybe::Known(Some(Match::Notices(all))) = &mut a.r#match else { return Ok(()) };
    for r in all.iter_mut().flat_map(|n| &mut n.shocks) {
        let v = serde_json::to_value(&r.shock).map_err(|e| Failure(e.to_string()))?;
        r.shock = serde_json::from_value(with_free_id(store, &v)?).map_err(|e| Failure(e.to_string()))?;
        store.put(OFFERS, r.shock.shock_id.as_str(), &r.shock)?;
    }
    Ok(())
}

/// A measure that `dragonfly find` has shown, by its id.
pub fn offer(store: &Store, id: &ShockId) -> Result<Option<PolicyShock>, Failure> {
    store.get(OFFERS, id.as_str())
}

fn shown(registry: Registry, a: &Result<RegistryAnswer, String>) -> Vec<Block> {
    let mut out = vec![Block::Heading(words::capital(words::registry(registry)))];
    let a = match a {
        Ok(a) => a,
        Err(why) => {
            out.push(Block::Note(t(format!("Not known: {}", line(why, 1000)))));
            return out;
        }
    };
    match &a.r#match {
        Maybe::Known(Some(Match::Entries(all))) => out.extend(all.iter().flat_map(entry)),
        Maybe::Known(Some(Match::Notices(all))) => out.extend(all.iter().flat_map(notice)),
        Maybe::Known(None) => out.push(Block::Paragraph(t("Nothing here is exactly this."))),
        Maybe::Unknown(_) if a.asked_for == AskedFor::Words && !a.related.is_empty() => {
            out.push(Block::Paragraph(t("Words are no exact question. Choose a notice, and ask with its number.")));
        }
        Maybe::Unknown(why) => out.push(Block::Note(t(format!("Not known: {}", line(&why.unknown, 1000))))),
    }
    let head = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
    if !a.related.is_empty() {
        let one = |r: &Related| {
            let day = r.day.map_or(String::new(), |d| format!(", {}", words::day(d)));
            let why = r.why.as_deref().map_or(String::new(), |why| format!(" {}", line(why, 300)));
            vec![
                Span::Strong(line(&r.number, 40)),
                Span::Text(format!("{day}: {}.{why}", line(&short_title(&r.title), 300).trim_end_matches('.'))),
            ]
        };
        out.push(Block::Smaller(format!("No match, but it may have to do with it ({} in all)", a.related_in_all)));
        out.push(Block::List(a.related.iter().map(one).collect()));
    }
    if !a.near.is_empty() {
        let row = |n: &Near| vec![line(&n.name, 200), line(&n.listed_as, 200), line(&n.entry_id, 60)];
        out.push(Block::Smaller(format!("No match, only similar ({} in all)", a.near_in_all)));
        out.push(Block::Table(Table {
            head: head(&["Name", "Listed as", "Entry"]),
            rows: a.near.iter().map(row).collect(),
            left: 3,
        }));
    }
    out
}

fn entry(e: &ListEntry) -> Vec<Block> {
    let mut facts = vec![format!("entry {}", line(&e.entry_id, 60))];
    if let Maybe::Known(day) = &e.listed_on {
        facts.push(format!("listed on {}", words::day(*day)));
    }
    facts.extend(e.countries.iter().map(|c| c.name().to_string()));
    if !e.programmes.is_empty() {
        facts.push(line(&e.programmes.join(", "), 300));
    }
    let mut out = vec![Block::Paragraph(vec![
        Span::Strong(line(&e.listed_as, 200)),
        Span::Text(format!(": {}.", facts.join("; "))),
    ])];
    if !e.measures.is_empty() {
        out.push(Block::List(e.measures.iter().take(SHOWN).map(|m| t(line(m, 300))).collect()));
    }
    if let Some((title, url)) = &e.act {
        out.push(Block::Paragraph(vec![Span::Link(line(title, 200), url.clone())]));
    }
    out
}

fn notice(n: &OfficialNotice) -> Vec<Block> {
    let day = maybe(&n.published, |d| words::day(*d));
    let mut out = vec![
        Block::Smaller(line(&n.title, 300)),
        Block::Paragraph(vec![
            Span::Text(format!("{} {}, published {day}. ", words::act(&line(&n.kind, 60)), line(&n.number, 40))),
            Span::Link("Read it".into(), n.page.clone()),
        ]),
    ];
    let list = |some: &mut dyn Iterator<Item = String>| Block::List(some.take(SHOWN).map(t).collect());
    if n.needs_country {
        out.push(Block::Note(t("What it lays down depends on the country: ask again with --country.")));
    } else if n.shocks.is_empty() {
        out.push(Block::Paragraph(t("Dragonfly finds no measure in it that could be computed.")));
        let why = |r: &Refusal| line(&format!("{} {}", r.reason, r.to_do), 800);
        out.extend((!n.refused.is_empty()).then(|| list(&mut n.refused.iter().map(why))));
    }
    if !n.shocks.is_empty() {
        out.push(Block::List(n.shocks.iter().map(ready).collect()));
    }
    if n.shocks_left > 0 {
        out.push(Block::Paragraph(t(format!("{} of it are not shown.", count(n.shocks_left, "more measure")))));
    }
    let mut conditions: Vec<&String> = Vec::new();
    for c in n.shocks.iter().flat_map(|r| &r.conditions) {
        if !conditions.contains(&c) {
            conditions.push(c);
        }
    }
    if !conditions.is_empty() {
        // Each of them is a sentence of its own, and only some begin with "This holds only if".
        out.push(Block::Paragraph(t("To keep in mind with everything that is computed from this:")));
        out.push(list(&mut conditions.iter().map(|c| line(c, 600))));
    }
    if !n.shocks.is_empty() && !n.refused.is_empty() {
        out.push(Block::Paragraph(t("What else it says cannot be used:")));
        out.push(list(&mut n.refused.iter().map(|r: &Refusal| line(&r.reason, 600))));
    }
    if !n.later.is_empty() {
        let one = |l: &Later| {
            let day = l.day().map_or(String::new(), |d| format!(", {}", words::day(d)));
            // A corrigendum often has no title.
            let names = [line(l.number.as_deref().unwrap_or_default(), 40), line(&short_title(&l.name), 200)];
            let names: Vec<&str> = names.iter().map(String::as_str).filter(|n| !n.is_empty()).collect();
            format!("{} it{day}: {}", words::capital(l.how.as_str()), names.join(", "))
        };
        out.push(Block::Paragraph(t(format!("Later documents that change it, {} in all:", n.later_in_all))));
        out.push(list(&mut n.later.iter().map(one)));
    }
    if n.pictures > 0 {
        let pages = count(n.pictures, "page");
        out.push(Block::Note(t(format!("{pages} of it are printed as pictures, which Dragonfly cannot read."))));
    }
    out
}

/// The title of an act of the Union without its number and day, which stand beside it: `Commission Implementing Regulation (EU)
/// 2024/2754 of 29 October 2024 imposing a definitive countervailing duty` says what it does only in its second half.
fn short_title(title: &str) -> String {
    const ACTS: [&str; 3] = ["Regulation (E", "Decision (", "Directive (E"];
    let words: Vec<&str> = title.split_whitespace().collect();
    let year = |w: &str| w.len() == 4 && w.bytes().all(|b| b.is_ascii_digit());
    // `of 29 October 2024`, near the beginning.
    let day = words.windows(4).take(16).position(|w| w[0] == "of" && w[1].len() < 3 && year(w[3]));
    match day {
        Some(i) if i + 4 < words.len() && ACTS.iter().any(|a| title.contains(a)) => {
            words::capital(&words[i + 4..].join(" "))
        }
        _ => title.into(),
    }
}

/// A shock that can be run as it stands.
fn ready(r: &Ready) -> Vec<Span> {
    let s = &r.shock;
    let mut goods: Vec<String> = s.hs_codes.iter().take(SHOWN).map(|c| c.to_string()).collect();
    if s.hs_codes.len() > SHOWN {
        goods.push(format!("{} more", s.hs_codes.len() - SHOWN));
    }
    let left = match r.codes_left {
        0 => String::new(),
        n => format!(" {} of the same sentence do not fit into one shock.", count(n, "more good")),
    };
    let since = words::day(dragonfly_core::day(s.timestamp_utc));
    vec![
        Span::Strong(format!("{}: ", s.shock_id)),
        Span::Text(format!("{}, from {since}: {}.{left}", words::headline(s), and(&goods))),
    ]
}

#[cfg(test)]
mod tests {
    use dragonfly_sense::gate::{Countries, Goods, Outcome};

    use super::*;
    use crate::doc;

    /// What stands above a condition must not make another one of it.
    #[test]
    fn conditions_stand_under_words_that_fit_all_of_them() {
        let mut n: OfficialNotice = serde_json::from_value(json!({
            "number": "32024R2754", "title": "A duty", "kind": "Implementing regulation", "citations": [],
            "published": "2024-10-29", "signed": null, "dates": "", "page": "https://example.org/a",
            "url": "https://example.org/a", "sha256": "ab".repeat(32), "shocks": [], "shocks_left": 0, "refused": [],
            "needs_country": false, "later": [], "later_in_all": 0, "later_asked_on": "2026-12-28", "named_by": 0, "pictures": 0
        }))
        .unwrap();
        let text = |n: &OfficialNotice| doc::markdown("x", &notice(n));
        assert!(!text(&n).contains("To keep in mind"), "{}", text(&n));
        let rates = "The notice names a rate for each producer, from 7.8 to 35.3 percent, and this shock names none.";
        n.shocks = vec![Ready {
            shock: story::tests::shock(),
            outcome: Outcome::Verified,
            goods: Goods::Listed,
            countries: Countries::Named,
            conditions: vec![rates.into()],
            codes_left: 0,
        }];
        let m = text(&n);
        assert!(m.contains(&format!("computed from this:\n\n- {rates}\n")) && !m.contains("only if"), "{m}");
    }

    #[test]
    fn titles_say_what_an_act_does() {
        let long = "Commission Implementing Regulation (EU) 2024/2754 of 29 October 2024 imposing a definitive countervailing \
                    duty on imports";
        assert_eq!(short_title(long), "Imposing a definitive countervailing duty on imports");
        for whole in [
            "Notice of Modification: Acts of 18 September 2024 and others",
            "Case T-37/25: Action brought on 22 January 2025",
            "Regulation (EU) 2024/1 of 2 January 2024",
            "",
        ] {
            assert_eq!(short_title(whole), whole);
        }
    }

    #[test]
    fn a_question_goes_where_it_can_be_answered() {
        assert_eq!(places("2024-21217"), [Registry::FederalRegister]);
        assert_eq!(places("32024R2754"), [Registry::EurLex]);
        assert_eq!(places("854231"), JOURNALS);
        assert_eq!(places("8542.31.00"), JOURNALS);
        assert_eq!(places("Coconut Trading Ltd"), LISTS);
        for cited in ["Executive Order 14195", "E.O. 14195", "Proclamation 10908", "90 FR 9121"] {
            assert_eq!(places(cited), [Registry::FederalRegister], "{cited}");
        }
        assert_eq!(places("Executive Air 14195 Ltd"), LISTS);
        for act in ["Regulation (EU) 2024/2754", "2024/2754", "EU 2024/2754", "833/2014", "EU No. 833/2014"] {
            assert_eq!(places(act), [Registry::EurLex], "{act}");
        }
        assert_eq!(places("24/7"), LISTS);
        assert_eq!(places("Reg 2024/2754 Ltd"), LISTS);
    }

    #[test]
    fn the_everyday_number_of_an_act() {
        let first = |what: &str| acts(what).into_iter().next().unwrap_or_default();
        assert_eq!(acts("2024/2754").len(), 3, "it can be a regulation, a decision or a directive");
        assert_eq!(first("2024/2754"), "Regulation (EU) 2024/2754");
        assert_eq!(first(" eu 833/2014 "), "Regulation (EU) No 833/2014");
        // Each of them is a name that the journal knows.
        for (name, number) in acts("2024/2754").iter().zip(["32024R2754", "32024D2754", "32024L2754"]) {
            assert_eq!(notices::number(Registry::EurLex, name).as_deref(), Some(number));
        }
        assert_eq!(notices::number(Registry::EurLex, &first("833/2014")).as_deref(), Some("32014R0833"));
        // A year before 2015 comes last, so the first one of these is a number. The others are no years at all.
        assert_eq!(first("1999/2014"), "Regulation (EU) No 1999/2014");
        for no in ["2024/2754/EU", "12/34", "2024/", "/2754", "2024/27541", "eu", "", "2024/2754 cars"] {
            assert!(acts(no).is_empty(), "{no}");
        }
    }
}
