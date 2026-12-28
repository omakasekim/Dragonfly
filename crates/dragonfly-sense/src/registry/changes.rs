//! What is different between two editions of a list.

use std::collections::BTreeSet;

use dragonfly_core::{Country, Date, Failure, Maybe, Registry, Store};
use serde::{Deserialize, Serialize};

use super::{Edition, Entry, EntryKind, List, edition, open, source};

/// An entry in short.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Brief {
    pub entry_id: String,
    pub kind: EntryKind,
    pub name: String,
    pub programmes: Vec<String>,
    pub listed_on: Maybe<Date>,
    pub countries: Vec<Country>,
}

impl Brief {
    fn of(e: &Entry) -> Brief {
        Brief {
            entry_id: e.id.clone(),
            kind: e.kind,
            name: e.title().to_string(),
            programmes: e.programmes.clone(),
            listed_on: e.listed_on.clone(),
            countries: e.countries.clone(),
        }
    }
}

/// What came and what went in one part of an entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldChange {
    /// `names`, `programmes`, `numbers`, `countries`, `measures`, `kind`, `listed_on`, `act` or `remarks`.
    pub field: String,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub entry_id: String,
    pub name: String,
    pub fields: Vec<FieldChange>,
}

/// Every list is in the order of the numbers of its entries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Difference {
    pub added: Vec<Brief>,
    /// Not in the newer edition any more. That is how a list says that somebody is free of it.
    pub removed: Vec<Brief>,
    pub changed: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Changes {
    pub registry: Registry,
    pub older: Edition,
    pub newer: Edition,
    #[serde(flatten)]
    pub difference: Difference,
}

fn parts(e: &Entry) -> [(&'static str, BTreeSet<String>); 9] {
    let debug = |k: &dyn std::fmt::Debug| BTreeSet::from([format!("{k:?}").to_lowercase()]);
    let some = |t: String| if t.is_empty() { BTreeSet::new() } else { BTreeSet::from([t]) };
    [
        ("names", e.names.iter().map(|n| n.text.clone()).collect()),
        ("programmes", e.programmes.iter().cloned().collect()),
        ("numbers", e.numbers.iter().map(|n| format!("{} {}", n.kind, n.value)).collect()),
        ("countries", e.countries.iter().map(Country::to_string).collect()),
        ("measures", e.measures.iter().cloned().collect()),
        ("kind", debug(&e.kind)),
        ("listed_on", e.listed_on.known().map(Date::to_string).into_iter().collect()),
        ("act", e.act.iter().map(|(title, url)| format!("{title} {url}").trim().to_string()).collect()),
        ("remarks", some(e.remarks.clone())),
    ]
}

pub fn between(older: &List, newer: &List) -> Difference {
    let mut out = Difference { added: Vec::new(), removed: Vec::new(), changed: Vec::new() };
    out.removed = older.entries.iter().filter(|e| newer.entry(&e.id).is_none()).map(Brief::of).collect();
    for e in &newer.entries {
        let Some(old) = older.entry(&e.id) else {
            out.added.push(Brief::of(e));
            continue;
        };
        if old == e {
            continue;
        }
        let fields: Vec<FieldChange> = parts(old)
            .into_iter()
            .zip(parts(e))
            .filter(|((_, a), (_, b))| a != b)
            .map(|((field, a), (_, b))| FieldChange {
                field: field.to_string(),
                added: b.difference(&a).cloned().collect(),
                removed: a.difference(&b).cloned().collect(),
            })
            .collect();
        if !fields.is_empty() {
            out.changed.push(Change { entry_id: e.id.clone(), name: e.title().to_string(), fields });
        }
    }
    out
}

/// Compares the last two editions that are here. Unknown as long as there is only one.
pub fn changes(store: &Store, registry: Registry) -> Result<Maybe<Changes>, Failure> {
    let mut all = store.versions(source(registry))?;
    // The same content can be there twice, from two addresses.
    all.dedup_by_key(|d| d.provenance.sha256);
    let Some(new) = all.pop() else {
        return Ok(Maybe::unknown(format!("no edition of {} is here: run dragonfly sync", registry.as_str())));
    };
    let Some(old) = all.pop() else {
        return Ok(Maybe::unknown(format!(
            "only one edition of {} is here, so there is nothing to compare it with yet",
            registry.as_str()
        )));
    };
    let (older, newer) = (open(registry, &old)?, open(registry, &new)?);
    Ok(Maybe::Known(Changes {
        registry,
        difference: between(&older, &newer),
        older: edition(&older, &old),
        newer: edition(&newer, &new),
    }))
}
