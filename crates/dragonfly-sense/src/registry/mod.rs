//! The official lists of persons, firms, ships and aircraft under sanctions: OFAC (United States), the European Union and the
//! United Kingdom.
//!
//! A name is found only if it stands in the list. What is only like it is shown as near and never counts: names are written
//! in many ways, and people who have done nothing share them with people who have.

mod changes;
mod eu;
mod names;
mod ofac;
mod uk;

use std::sync::{Arc, Mutex};

use dragonfly_core::{
    ContentHash, Country, Date, Document, Failure, Fetch, Maybe, Registry, Request, Store, Timestamp,
};
use serde::{Deserialize, Serialize};

use crate::countries::by_name as country_by_name;

pub use changes::{Brief, Change, Changes, Difference, FieldChange, between, changes};
pub(crate) use names::plain_key;
pub use names::{Likeness, Near, exact_key};
pub use ofac::from_csv as ofac_from_csv;

/// Of a list. The largest has 32 MB.
const MAX_LIST: u64 = 200 << 20;
const MOST_NEAR: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    Person,
    /// A firm, an authority, a group.
    Entity,
    Vessel,
    Aircraft,
    /// The list says something that this program does not know.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameKind {
    Primary,
    Alias,
    /// The list itself warns that this alias is vague or common, and that it is no good for a comparison alone.
    WeakAlias,
    /// How the list writes it in letters other than Latin.
    OtherScript,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Name {
    pub text: String,
    pub kind: NameKind,
    /// The same with the family name at the other end, if the list keeps the parts apart: `PUTIN, Vladimir` is also `Vladimir
    /// PUTIN`.
    #[serde(skip)]
    pub turned: Option<String>,
}

/// A number that the list gives, such as that of a ship at the IMO or a tax number.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Number {
    pub kind: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The number or name that the list itself gives to it.
    pub id: String,
    pub kind: EntryKind,
    pub names: Vec<Name>,
    /// Programmes (OFAC, EU) or the regulations (UK) under which it is listed.
    pub programmes: Vec<String>,
    /// OFAC does not say it in its files.
    pub listed_on: Maybe<Date>,
    pub numbers: Vec<Number>,
    /// Of addresses, nationality, citizenship and flag.
    pub countries: Vec<Country>,
    /// What is forbidden, if the list says so for each entry (UK).
    pub measures: Vec<String>,
    /// Title and address of the legal act, if the list gives them (EU).
    pub act: Option<(String, String)>,
    pub remarks: String,
}

impl Entry {
    fn new(id: String, kind: EntryKind) -> Entry {
        Entry {
            id,
            kind,
            names: Vec::new(),
            programmes: Vec::new(),
            listed_on: Maybe::unknown("the list does not say it"),
            numbers: Vec::new(),
            countries: Vec::new(),
            measures: Vec::new(),
            act: None,
            remarks: String::new(),
        }
    }

    fn name(&mut self, kind: NameKind, text: String, turned: Option<String>) {
        if !text.is_empty() && !self.names.iter().any(|n| n.text == text) {
            self.names.push(Name { text, kind, turned });
        }
    }

    fn country(&mut self, c: Option<Country>) {
        if let Some(c) = c.filter(|c| !self.countries.contains(c)) {
            self.countries.push(c);
        }
    }

    /// The name by which it is listed.
    pub fn title(&self) -> &str {
        self.names.iter().min_by_key(|n| n.kind).map_or("", |n| &n.text)
    }
}

/// One edition of a list.
#[derive(Clone, Debug)]
pub struct List {
    pub registry: Registry,
    /// The day that the list itself gives.
    pub published: Maybe<Date>,
    /// By the number of the entry.
    pub entries: Vec<Entry>,
    index: names::Index,
}

/// Which edition an answer comes from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Edition {
    pub registry: Registry,
    pub published: Maybe<Date>,
    pub fetched_at: Timestamp,
    pub url: String,
    pub sha256: ContentHash,
    pub entries: usize,
}

impl List {
    fn new(registry: Registry, published: Maybe<Date>, mut entries: Vec<Entry>) -> Result<List, Failure> {
        if entries.is_empty() {
            return Err("the list has no entries".into());
        }
        for e in &mut entries {
            if e.id.is_empty() || e.names.is_empty() {
                return Err(Failure(format!("the list has an entry without a number or a name: {:?}", e.id)));
            }
            e.names.sort();
            e.countries.sort();
            e.numbers.sort();
            e.numbers.dedup();
        }
        entries.sort_by(|a, b| a.id.cmp(&b.id));
        if let Some(w) = entries.windows(2).find(|w| w[0].id == w[1].id) {
            return Err(Failure(format!("the list has two entries with the number {}", w[0].id)));
        }
        Ok(List { registry, published, index: names::Index::new(&entries), entries })
    }

    /// Reads a list in the form in which its publisher gives it out.
    pub fn read(registry: Registry, text: &str) -> Result<List, Failure> {
        let list = match registry {
            Registry::OfacSdn | Registry::OfacConsolidated => ofac::from_xml(registry, text),
            Registry::EuSanctions => eu::from_xml(text),
            Registry::UkSanctions => uk::from_xml(text),
            Registry::FederalRegister | Registry::EurLex | Registry::GlobalTradeAlert => {
                Err(Failure(format!("{} is no list of names", registry.as_str())))
            }
        };
        list.map_err(|e| Failure(format!("{}: {e}", registry.as_str())))
    }

    pub fn entry(&self, id: &str) -> Option<&Entry> {
        self.entries.binary_search_by(|e| e.id.as_str().cmp(id)).ok().map(|i| &self.entries[i])
    }

    /// The entries that have exactly this name or number, with what was found. Case and white space do not count, everything
    /// else does. A weak alias or a name in another script is no match.
    pub fn exactly(&self, query: &str) -> Vec<(&Entry, FoundBy)> {
        let mut out: Vec<(&Entry, FoundBy)> = Vec::new();
        if let Some(e) = entry_id(query).and_then(|id| self.entries.iter().find(|e| e.id.eq_ignore_ascii_case(id))) {
            out.push((e, FoundBy::EntryId));
        }
        let key = exact_key(query);
        for e in self.index.exactly(&key).iter().map(|i| &self.entries[*i as usize]) {
            let same = |n: &&Name| exact_key(&n.text) == key || n.turned.as_ref().is_some_and(|t| exact_key(t) == key);
            if let Some(n) = e.names.iter().filter(|n| n.kind <= NameKind::Alias).find(same) {
                out.push((e, FoundBy::Name { name: n.text.clone(), kind: n.kind }));
            }
        }
        if let Some(q) = names::number_query(query) {
            for e in &self.entries {
                if let Some(n) = e.numbers.iter().find(|n| q.is(n)) {
                    out.push((e, FoundBy::Number { kind: n.kind.clone(), value: n.value.clone() }));
                }
            }
        }
        // By name and by number it can be the same one.
        out.sort_by(|a, b| a.0.id.cmp(&b.0.id));
        out.dedup_by(|a, b| a.0.id == b.0.id);
        out
    }

    /// Entries with a name that is like this one, the most alike first, and how many there are in all. None of them is a
    /// match, and those that are one are left out.
    pub fn near(&self, query: &str) -> (Vec<Near>, usize) {
        let found: Vec<&str> = self.exactly(query).iter().map(|(e, _)| e.id.as_str()).collect();
        let is_found = |entry: u32| found.contains(&self.entries[entry as usize].id.as_str());
        self.index.near(&self.entries, query, MOST_NEAR, &is_found)
    }
}

/// The number of an entry in a question. The numbers of OFAC are digits alone and could as well be goods, so they need a word
/// before them: `uid 4243`.
fn entry_id(query: &str) -> Option<&str> {
    let q = query.trim();
    let named =
        q.split_once([' ', ':']).filter(|(w, _)| ["uid", "entry", "ent_num"].iter().any(|k| w.eq_ignore_ascii_case(k)));
    match named {
        Some((_, id)) => Some(id.trim_start_matches([' ', ':'])),
        None => Some(q).filter(|q| !q.bytes().all(|b| b.is_ascii_digit())),
    }
}

/// What is wrong with a question for a number: a ship's number of which the last digit does not fit the others was mistyped.
pub fn mistyped(query: &str) -> Option<String> {
    let q = names::number_query(query)?;
    q.is_impossible_ship()
        .then(|| format!("{:?} is no IMO number: its last digit does not fit the others", query.trim()))
}

/// By what an entry was found.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundBy {
    EntryId,
    Name { name: String, kind: NameKind },
    Number { kind: String, value: String },
}

/// How the program calls the documents of a list.
pub fn source(registry: Registry) -> &'static str {
    registry.as_str()
}

const OFAC: &str = "https://sanctionslistservice.ofac.treas.gov/api/PublicationPreview/exports/";
const PUBLIC_DOMAIN: &str = "US Department of the Treasury, Office of Foreign Assets Control: a work of the United States government, in the public domain";
const EU_LICENCE: &str =
    "European Commission, Financial Sanctions Files: reuse is allowed with the source named (Decision 2011/833/EU)";
const UK_LICENCE: &str =
    "Foreign, Commonwealth and Development Office, UK Sanctions List: Open Government Licence v3.0";

/// Where the newest edition of a list is. For the EU and the UK that is looked up in their catalogues.
pub fn request(fetch: &dyn Fetch, registry: Registry) -> Result<Request, Failure> {
    let (url, licence) = match registry {
        Registry::OfacSdn => (format!("{OFAC}SDN.XML"), PUBLIC_DOMAIN),
        Registry::OfacConsolidated => (format!("{OFAC}CONSOLIDATED.XML"), PUBLIC_DOMAIN),
        Registry::EuSanctions => (eu::locate(fetch)?, EU_LICENCE),
        Registry::UkSanctions => (uk::locate(fetch)?, UK_LICENCE),
        Registry::FederalRegister | Registry::EurLex | Registry::GlobalTradeAlert => {
            return Err(Failure(format!("{} is no list of names", registry.as_str())));
        }
    };
    Ok(Request::new(source(registry), url, licence).max_bytes(MAX_LIST))
}

/// What the catalogues say in the made-up world, by their address.
pub(crate) fn made_up_catalogues() -> [(&'static str, String); 2] {
    [eu::made_up_catalogue(), uk::made_up_catalogue()]
}

/// Where the lists are in the made-up world.
pub(crate) fn made_up_addresses() -> [(Registry, String); 4] {
    [
        (Registry::OfacSdn, format!("{OFAC}SDN.XML")),
        (Registry::OfacConsolidated, format!("{OFAC}CONSOLIDATED.XML")),
        (Registry::EuSanctions, eu::MADE_UP.to_string()),
        (Registry::UkSanctions, uk::MADE_UP.to_string()),
    ]
}

/// Fetches the newest edition, and looks whether it can be read before anybody relies on it.
pub fn sync(fetch: &dyn Fetch, registry: Registry) -> Result<Edition, Failure> {
    let d = fetch.fetch(&request(fetch, registry)?)?;
    let list = open(registry, &d)?;
    Ok(edition(&list, &d))
}

fn edition(list: &List, d: &Document) -> Edition {
    Edition {
        registry: list.registry,
        published: list.published.clone(),
        fetched_at: d.provenance.fetched_at,
        url: d.provenance.url.clone(),
        sha256: d.provenance.sha256,
        entries: list.entries.len(),
    }
}

/// The newest edition that is here.
pub fn newest(store: &Store, registry: Registry) -> Result<Option<(Arc<List>, Edition)>, Failure> {
    let Some(d) = store.versions(source(registry))?.pop() else { return Ok(None) };
    let list = open(registry, &d)?;
    let edition = edition(&list, &d);
    Ok(Some((list, edition)))
}

/// Reads a stored edition. The last few stay in memory, because it takes a second to read one.
pub fn open(registry: Registry, d: &Document) -> Result<Arc<List>, Failure> {
    static READ: Mutex<Vec<(Registry, ContentHash, Arc<List>)>> = Mutex::new(Vec::new());
    let hash = d.provenance.sha256;
    let keep = || READ.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, _, l)) = keep().iter().find(|(r, h, _)| *r == registry && *h == hash) {
        return Ok(l.clone());
    }
    let list = Arc::new(List::read(registry, &d.text(MAX_LIST)?)?);
    let mut all = keep();
    if all.len() >= 4 {
        all.remove(0);
    }
    all.push((registry, hash, list.clone()));
    Ok(list)
}

/// A day as the lists of the United States and the United Kingdom write it, with month and day in the given places.
fn day(text: &str, month: usize, day: usize) -> Option<Date> {
    let p: Vec<i16> = text.trim().split('/').map(|x| x.parse().ok()).collect::<Option<_>>()?;
    (p.len() == 3).then_some(())?;
    Date::new(p[2], i8::try_from(p[month]).ok()?, i8::try_from(p[day]).ok()?).ok()
}

#[cfg(test)]
mod tests;
