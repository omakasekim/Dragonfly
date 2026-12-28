//! `verify_policy_registry`: whether an official list has a name or a number.

use dragonfly_core::{Evidence, Registry, Store};
use dragonfly_sense::registry::{self, Edition, Entry, FoundBy, Near};
use serde::{Deserialize, Serialize};

/// The longest question for a name.
pub const ASKED: usize = 300;

/// An entry that has exactly what was asked for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Match {
    pub found_by: FoundBy,
    pub entry: Entry,
    /// To be given to `emit_policy_shock` as it is.
    pub evidence: Evidence,
}

/// The answer of `verify_policy_registry`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LookUp {
    pub registry: Registry,
    pub asked: String,
    pub r#match: Option<Match>,
    pub also: Vec<Match>,
    pub near: Vec<Near>,
    pub near_in_all: usize,
    pub edition: Edition,
    pub notes: Vec<String>,
}

/// Where somebody with an account can look.
const TRADE_ALERT: &str = "https://www.globaltradealert.org/data-center";

pub fn look_up(store: &Store, asked: &str, registry: Registry) -> Result<LookUp, String> {
    let asked = asked.trim();
    if asked.is_empty() || asked.chars().count() > ASKED {
        return Err(format!("entity_or_hs_code: it has to have 1 to {ASKED} characters"));
    }
    match registry {
        Registry::GlobalTradeAlert => {
            return Err(format!(
                "Dragonfly has no data of the Global Trade Alert: they need an account, and their licence forbids commercial \
                 use. So it is not known whether there is a match. Whoever has an account can look at {TRADE_ALERT}"
            ));
        }
        Registry::FederalRegister | Registry::EurLex => {
            return Err(format!("{} is a journal and no list of names", registry.as_str()));
        }
        _ => {}
    }
    let Some((list, edition)) = registry::newest(store, registry).map_err(|e| e.0)? else {
        let name = registry.as_str();
        return Err(format!("no edition of {name} is here, so nothing is known: run dragonfly sync {name}"));
    };
    let mut found = list
        .exactly(asked)
        .into_iter()
        .map(|(entry, found_by)| Match {
            found_by,
            entry: entry.clone(),
            evidence: Evidence::RegistryEntry {
                registry,
                entry_id: entry.id.clone(),
                url: edition.url.clone(),
                sha256: edition.sha256,
            },
        })
        .collect::<Vec<_>>()
        .into_iter();
    let first = found.next();
    let (near, near_in_all) = list.near(asked);
    let mut notes = Vec::new();
    if first.is_none() {
        notes.push(
            "Nothing in this edition of this list is exactly this. That says nothing about other lists, about other ways to \
             write the name, or about firms that belong to somebody on the list."
                .into(),
        );
    }
    notes.extend(registry::mistyped(asked));
    if !near.is_empty() {
        notes.push(
            "What is near is no match: people and firms who have nothing to do with each other share names. Only another \
             source, such as a birth date, an address or a number, can tell."
                .into(),
        );
    }
    let also = found.collect();
    Ok(LookUp { registry, asked: asked.into(), r#match: first, also, near, near_in_all, edition, notes })
}
