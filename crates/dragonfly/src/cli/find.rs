//! `dragonfly find`: what the official journals and lists have on a code, a number or a name.
//!
//! What a notice bears out comes back as whole shocks. They are kept as offers, so that `dragonfly run` takes one by its id and
//! nobody has to write JSON.

use dragonfly_core::{Date, Failure, Maybe, Party, PolicyShock, Registry, ShockId, Store};
use dragonfly_sense::gate::Refusal;
use dragonfly_sense::notices::{self, Later};
use dragonfly_sense::registry::Near;
use dragonfly_sense::verify::{ListEntry, Match, OfficialNotice, Ready, RegistryAnswer, RegistryQuery, Related};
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

/// Where a question belongs if nobody says so: a number of a notice to its journal, a code of goods to both, a name to the
/// lists.
fn places(what: &str) -> Vec<Registry> {
    let by_number: Vec<Registry> = JOURNALS.into_iter().filter(|r| notices::number(*r, what).is_some()).collect();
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
        let q = RegistryQuery {
            country: wanted.country,
            since: wanted.since,
            until: wanted.until,
            // A person does not count the words of the answer: the whole measure is better than a part of it.
            max_codes: u16::try_from(PolicyShock::MAX_CODES).ok(),
            ..RegistryQuery::new(what, registry)
        };
        let q = serde_json::to_value(&q).map_err(|e| Failure(e.to_string()))?;
        let answer = with_ticker(|job| e.call("verify_policy_registry", q, job));
        let mut answer = answer.and_then(|a| a.read::<RegistryAnswer>().map_err(|e| e.0));
        if let Ok(a) = &mut answer {
            keep_offers(&e.store, a)?;
        }
        answers.push((registry, answer));
    }
    let found = answers.iter().any(|(_, a)| a.as_ref().is_ok_and(|a| matches!(a.r#match, Maybe::Known(Some(_)))));
    // What nobody could look at is no "no".
    let missing = answers.iter().find_map(|(r, a)| match a {
        Err(why) => Some((r, why.clone())),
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
        let mut notes: Vec<&str> = Vec::new();
        for n in here.iter().flat_map(|a| &a.notes) {
            if !notes.contains(&n.as_str()) {
                notes.push(n);
            }
        }
        blocks.extend(story::unknowns(&[("", notes)]));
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
        Maybe::Unknown(why) => out.push(Block::Note(t(format!("Not known: {}", line(&why.unknown, 1000))))),
    }
    let head = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
    if !a.related.is_empty() {
        let row = |r: &Related| {
            vec![
                line(&r.number, 40),
                r.day.map_or(String::new(), |d| d.to_string()),
                line(&r.title, 200),
                line(r.why.as_deref().unwrap_or("Not read: ask with its number."), 300),
            ]
        };
        out.push(Block::Smaller(format!("No match, but it may have to do with it ({} in all)", a.related_in_all)));
        out.push(Block::Table(Table {
            head: head(&["Notice", "Day", "Title", "Why it is none"]),
            rows: a.related.iter().map(row).collect(),
            left: 4,
        }));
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
            Span::Text(format!("{} {}, published {day}. ", words::capital(&line(&n.kind, 60)), line(&n.number, 40))),
            Span::Link("Read it".into(), n.page.clone()),
        ]),
    ];
    if n.needs_country {
        out.push(Block::Note(t("What it lays down depends on the country: ask again with --country.")));
    } else if n.shocks.is_empty() {
        out.push(Block::Paragraph(t("Dragonfly finds no measure in it that could be computed.")));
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
    let list = |some: &mut dyn Iterator<Item = String>| Block::List(some.take(SHOWN).map(t).collect());
    if !conditions.is_empty() {
        let all = list(&mut conditions.iter().map(|c| line(c, 600)));
        out.push(Block::More("What has to be true for these numbers to hold".into(), vec![all]));
    }
    if !n.refused.is_empty() {
        let why = list(&mut n.refused.iter().map(|r: &Refusal| line(&r.reason, 600)));
        out.push(Block::More("What else it says, and why that cannot be used".into(), vec![why]));
    }
    if !n.later.is_empty() {
        let name = |l: &Later| line(l.number.as_deref().unwrap_or(&l.name), 120);
        let names: Vec<String> = n.later.iter().map(name).collect();
        let more = match n.later_in_all - names.len().min(n.later_in_all) {
            0 => String::new(),
            more => format!(", and {more} more"),
        };
        out.push(Block::Note(t(format!("Later documents change it: {}{more}.", and(&names)))));
    }
    if n.pictures > 0 {
        let pages = count(n.pictures, "page");
        out.push(Block::Note(t(format!("{pages} of it are printed as pictures, which Dragonfly cannot read."))));
    }
    out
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
    use super::*;

    #[test]
    fn a_question_goes_where_it_can_be_answered() {
        assert_eq!(places("2024-21217"), [Registry::FederalRegister]);
        assert_eq!(places("32024R2754"), [Registry::EurLex]);
        assert_eq!(places("854231"), JOURNALS);
        assert_eq!(places("8542.31.00"), JOURNALS);
        assert_eq!(places("Coconut Trading Ltd"), LISTS);
    }
}
