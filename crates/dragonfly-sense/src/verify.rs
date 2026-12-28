//! The tool `verify_policy_registry`: whether a name stands on an official list, and what an official notice lays down.
//!
//! On a list only the exact name or number counts. What is only like it is shown beside and is no match. Of a notice
//! everything is shown that it bears out, each time as a shock that the gate accepts as it stands, and for the rest the reason.
//! "No match" is said only where everything was looked at; where that could not be done the answer is unknown.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;
use std::time::Duration;

use dragonfly_core::jiff::tz::Offset;
use dragonfly_core::{
    Channel, ContentHash, Country, Date, Document, Evidence, Failure, Fetch, FetchError, HsRevision, Instrument,
    Magnitude, Maybe, Party, PolicyShock, Registry, Request, Store, TradeDirection, Web, now,
};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::countries;
use crate::gate::{self, Countries, Goods, Outcome, Refusal, Rules};
use crate::notices::claims::{Offer, Read, Wanted, offers};
use crate::notices::measures::Reading;
use crate::notices::phrases::Act;
use crate::notices::{self, About, How, Later, NoNotice, Shelf};
use crate::registry::{self, Edition, Entry, EntryKind, FoundBy, NameKind, Near};

/// A journal wants a pause after each question, so more of them would keep somebody waiting for longer than half a minute.
const MOST_ASKED: usize = 24;
/// For one question so many notices are read that were not here before. Each takes three questions to the journal.
const MOST_READ: usize = 5;
/// Of those that are here so many are looked at, the newest first.
const MOST_STORED: usize = 200;
/// Later documents that change a notice and have to be read with it.
const MOST_LATER: usize = 8;
const MOST_SHOCKS: usize = 12;
/// Notices that are shown with everything they lay down for a code.
const MOST_NOTICES: usize = 6;
const MOST_RELATED: usize = 12;
/// Later documents that are shown with a notice.
const MOST_CHANGES: usize = 5;
const MOST_NAMES: usize = 20;
/// Codes in one shock, if the question does not say how many.
pub const USUAL_CODES: u16 = 200;
/// An older list is not good enough if a newer one could not be had.
const OLD_LIST_DAYS: i64 = 7;

/// The input of the tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegistryQuery {
    /// A name or a number for a list. For a journal the number of a notice, or a code of goods with 4 or 6 digits.
    pub entity_or_hs_code: String,
    pub registry: Registry,
    /// Only measures on this country.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub country: Option<Party>,
    /// Only notices that came out on this day or later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Date>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Date>,
    /// How many codes a shock in the answer may list, 1 to 2000. [`USUAL_CODES`] if it is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_codes: Option<u16>,
}

impl RegistryQuery {
    pub fn new(entity_or_hs_code: &str, registry: Registry) -> RegistryQuery {
        RegistryQuery {
            entity_or_hs_code: entity_or_hs_code.into(),
            registry,
            country: None,
            since: None,
            until: None,
            max_codes: None,
        }
    }
}

/// As what the question was understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskedFor {
    /// A name or a number on a list.
    Name,
    /// One notice, by its number.
    Notice,
    /// A code of goods.
    Goods,
    /// Words in notices.
    Words,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegistryAnswer {
    pub entity_or_hs_code: String,
    pub registry: Registry,
    pub asked_for: AskedFor,
    /// `null` if there is none. Unknown if the program could not look at everything.
    pub r#match: Maybe<Option<Match>>,
    /// Names that are only like the one that was asked for. None of them is a match.
    pub near: Vec<Near>,
    pub near_in_all: usize,
    /// Notices that have to do with the question and are no match.
    pub related: Vec<Related>,
    pub related_in_all: u64,
    /// The edition of the list that was looked through.
    pub edition: Option<Edition>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Match {
    Entries(Vec<ListEntry>),
    Notices(Vec<OfficialNotice>),
}

/// An entry of a list with exactly this name or number.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ListEntry {
    pub entry_id: String,
    pub kind: EntryKind,
    /// The name by which it is listed.
    pub listed_as: String,
    pub found_by: FoundBy,
    /// Other names of the entry, without those that the list itself calls weak.
    pub other_names: Vec<String>,
    /// Programmes or regulations under which it is listed.
    pub programmes: Vec<String>,
    pub listed_on: Maybe<Date>,
    pub countries: Vec<Country>,
    /// What is forbidden, if the list says so.
    pub measures: Vec<String>,
    /// Title and address of the legal act, if the list gives them.
    pub act: Option<(String, String)>,
    pub remarks: String,
    /// For `evidence` in a shock.
    pub evidence: Evidence,
}

/// A notice, and everything about the goods and the country asked for that it bears out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OfficialNotice {
    pub number: String,
    pub title: String,
    pub kind: String,
    /// How others name it.
    pub citations: Vec<String>,
    pub published: Maybe<Date>,
    pub signed: Option<Date>,
    /// What the journal says about when it applies, in its own words.
    pub dates: String,
    /// For people.
    pub page: String,
    /// The text that was read here, and its hash.
    pub url: String,
    pub sha256: ContentHash,
    /// Each of them is accepted by `emit_policy_shock` as it stands. The id may be another one.
    pub shocks: Vec<Ready>,
    pub shocks_left: usize,
    /// Why nothing else can be claimed.
    pub refused: Vec<Refusal>,
    /// It lays something down for these goods, and the question has to name the country before the program can say what.
    pub needs_country: bool,
    /// Later documents that change it: first those that suspend or end something, and then the newest.
    pub later: Vec<Later>,
    pub later_in_all: usize,
    /// On which day the journal was asked for them.
    pub later_asked_on: Date,
    /// How many others name it, and for what nobody has looked.
    pub named_by: usize,
    /// Pages that are printed as pictures, which no program can read.
    pub pictures: usize,
}

/// A shock that the notice bears out.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ready {
    pub shock: PolicyShock,
    pub outcome: Outcome,
    pub goods: Goods,
    pub countries: Countries,
    /// The gate writes them into the shock when it accepts it. Everything that is computed from it holds only under them.
    pub conditions: Vec<String>,
    /// How many more codes the same sentence covers.
    pub codes_left: usize,
}

/// A notice that has to do with the question.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Related {
    pub number: String,
    pub title: String,
    pub kind: String,
    /// When it came out. For acts of the European Union: when it was signed.
    pub day: Option<Date>,
    pub page: String,
    /// Why it is no match, if it was read.
    pub why: Option<String>,
}

impl Related {
    fn of(a: &About, why: Option<String>) -> Related {
        Related {
            number: a.number.clone(),
            title: a.title.clone(),
            kind: a.kind.clone(),
            day: a.published.known().copied().or(a.signed),
            page: a.page.clone(),
            why,
        }
    }
}

/// Looks something up. Lists and notices that are not here, or are old, are fetched.
pub fn verify_policy_registry(
    store: &Store,
    fetch: &dyn Fetch,
    query: &RegistryQuery,
) -> Result<RegistryAnswer, Failure> {
    let q = query.entity_or_hs_code.trim();
    if q.is_empty() || q.chars().count() > 300 {
        return Err("entity_or_hs_code has to have 1 to 300 signs".into());
    }
    if query.max_codes.is_some_and(|n| !(1..=PolicyShock::MAX_CODES).contains(&usize::from(n))) {
        return Err(Failure(format!("max_codes has to be 1 to {}", PolicyShock::MAX_CODES)));
    }
    if let (Some(a), Some(b)) = (query.since, query.until)
        && a > b
    {
        return Err(Failure(format!("since ({a}) is later than until ({b})")));
    }
    match query.registry {
        Registry::OfacSdn | Registry::OfacConsolidated | Registry::EuSanctions | Registry::UkSanctions => {
            on_a_list(store, fetch, query, q)
        }
        Registry::FederalRegister | Registry::EurLex => {
            let few = Few { store, fetch, asked: Cell::new(0) };
            let a = Journal { store, fetch: &few, query }.ask(q)?;
            if few.asked.get() == 0 {
                return Ok(a);
            }
            // What came for one notice can say something about another. So the answer is made once more, out of what is here now:
            // the same question over the same documents has the same answer, with a network or without.
            Journal { store, fetch: &Web::new(store).offline(), query }.ask(q)
        }
        Registry::GlobalTradeAlert => Ok(closed(query)),
    }
}

fn answer(query: &RegistryQuery, asked_for: AskedFor, found: Maybe<Option<Match>>) -> RegistryAnswer {
    RegistryAnswer {
        entity_or_hs_code: query.entity_or_hs_code.clone(),
        registry: query.registry,
        asked_for,
        r#match: found,
        near: Vec::new(),
        near_in_all: 0,
        related: Vec::new(),
        related_in_all: 0,
        edition: None,
        notes: Vec::new(),
    }
}

/// Global Trade Alert has no open interface.
fn closed(query: &RegistryQuery) -> RegistryAnswer {
    let why = "Global Trade Alert needs an account of one's own and does not allow every use, so this program does not read it";
    let mut a = answer(query, AskedFor::Words, Maybe::unknown(why));
    a.notes.push(
        "People can search it at https://globaltradealert.org. It links to official notices: ask federal_register or eur_lex \
         for their numbers."
            .into(),
    );
    a
}

/// The first digits of a code of goods: `854231`, `8542.31.00`, `HS 8542`, `heading 8542`. Two, four or six of them, and
/// whether there were more.
fn goods(query: &str) -> Option<(String, bool)> {
    static CODE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:(?:hs|hts|htsus|cn|taric)(?:[ -]?[0-9]{4})?(?: codes?| no\.?)?:? |(?:sub)?heading |chapter )?(?P<code>[0-9]{2}|[0-9]{4}(?:[. ]?[0-9]{2}(?:[. ]?[0-9]{2}(?:[. ]?[0-9]{2})?)?)?)$",
        )
        .expect("a pattern")
    });
    let digits: String = CODE.captures(query)?["code"].chars().filter(char::is_ascii_digit).collect();
    let chapter: u8 = digits[..2].parse().ok()?;
    if !(1..=97).contains(&chapter) || chapter == 77 {
        return None;
    }
    let first = digits[..digits.len().min(6)].to_string();
    Some((first, digits.len() > 6))
}

// Lists of names

const SAME_NAME: &str = "The same name does not prove that it is the same person or firm: compare the kind, the countries and \
                         the numbers. A brief names countries and goods, and no persons: it cites an entry by its number.";
const NOT_ON_IT: &str = "That a name is not on this list does not mean that there are no sanctions on it. There are other lists \
                         and other spellings, and firms that belong to somebody on a list are touched without being named (by \
                         the rules of OFAC from 50 percent on).";

fn on_a_list(store: &Store, fetch: &dyn Fetch, query: &RegistryQuery, q: &str) -> Result<RegistryAnswer, Failure> {
    let fresh = registry::sync(fetch, query.registry);
    let Some((list, edition)) = registry::newest(store, query.registry)? else {
        let why = fresh.err().map_or("nothing was stored".to_string(), |e| e.0);
        return Err(Failure(format!(
            "the list {} is not here and could not be fetched: {why}",
            query.registry.as_str()
        )));
    };
    let days = (now().as_second() - edition.fetched_at.as_second()) / (24 * 3600);
    if let Err(e) = fresh
        && days > OLD_LIST_DAYS
    {
        return Err(Failure(format!(
            "the list {} that is here was fetched {days} days ago, and a newer one could not be had: {e}",
            query.registry.as_str()
        )));
    }
    let hits = list.exactly(q);
    let mut a = if hits.is_empty() {
        match goods(q).filter(|(code, _)| code.len() > 2) {
            Some(_) => answer(
                query,
                AskedFor::Goods,
                Maybe::unknown(
                    "this list names persons, firms and ships, and no goods: ask federal_register or eur_lex",
                ),
            ),
            None => answer(query, AskedFor::Name, Maybe::Known(None)),
        }
    } else {
        let entries = hits.into_iter().map(|(e, by)| entry(e, by, &edition)).collect();
        answer(query, AskedFor::Name, Maybe::Known(Some(Match::Entries(entries))))
    };
    if a.asked_for == AskedFor::Name {
        (a.near, a.near_in_all) = list.near(q);
        let known = matches!(a.r#match, Maybe::Known(Some(_)));
        a.notes.push(if known { SAME_NAME } else { NOT_ON_IT }.into());
        if !a.near.is_empty() {
            a.notes.push("What stands under near is only like the name. It is no match and proves nothing.".into());
        }
        a.notes.extend(registry::mistyped(q));
    }
    a.notes.push(format!(
        "This is what the edition {} says, as it was fetched on {}.",
        edition.published.known().map_or("without a date".to_string(), |d| format!("of {d}")),
        dragonfly_core::day(edition.fetched_at)
    ));
    a.edition = Some(edition);
    Ok(a)
}

fn entry(e: &Entry, found_by: FoundBy, edition: &Edition) -> ListEntry {
    let title = e.title();
    ListEntry {
        entry_id: e.id.clone(),
        kind: e.kind,
        listed_as: title.to_string(),
        found_by,
        other_names: e
            .names
            .iter()
            .filter(|n| n.kind != NameKind::WeakAlias && n.text != title)
            .take(MOST_NAMES)
            .map(|n| n.text.clone())
            .collect(),
        programmes: e.programmes.clone(),
        listed_on: e.listed_on.clone(),
        countries: e.countries.clone(),
        measures: e.measures.clone(),
        act: e.act.clone(),
        remarks: short(&e.remarks, 600),
        evidence: Evidence::RegistryEntry {
            registry: edition.registry,
            entry_id: e.id.clone(),
            url: edition.url.clone(),
            sha256: edition.sha256,
        },
    }
}

fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let cut: String = text.chars().take(most).collect();
    format!("{} ...", cut.rfind(' ').map_or(&cut[..], |end| &cut[..end]))
}

// Journals

const ON_ITS_DATE: &str = "Checked is what a notice says on its date, and not whether it still applies: courts and announcements \
                           outside of the journal are not looked at.";

/// Asks a journal only so often for one question. After that what is here has to be good enough, however old it is.
struct Few<'f> {
    store: &'f Store,
    fetch: &'f dyn Fetch,
    asked: Cell<usize>,
}

impl Fetch for Few<'_> {
    fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
        let here = self.store.latest(&r.name()).ok().flatten();
        let good = here.is_some_and(|s| {
            let age = now().duration_since(s.checked_at);
            r.fresh_for == Duration::MAX || (!age.is_negative() && age.unsigned_abs() < r.fresh_for)
        });
        if !good {
            if self.asked.get() >= MOST_ASKED {
                return Web::new(self.store).offline().fetch(r);
            }
            self.asked.set(self.asked.get() + 1);
        }
        self.fetch.fetch(r)
    }
}

struct Journal<'j> {
    store: &'j Store,
    fetch: &'j dyn Fetch,
    query: &'j RegistryQuery,
}

/// What came of reading a notice.
enum Looked {
    /// It is not here, and nobody was asked.
    NotHere,
    /// The journal has it in no form that a program can read.
    Unreadable(String),
    Read(Box<OfficialNotice>),
}

impl Journal<'_> {
    fn registry(&self) -> Registry {
        self.query.registry
    }

    fn within(&self, day: Option<Date>) -> bool {
        day.is_none_or(|d| self.query.since.is_none_or(|s| d >= s) && self.query.until.is_none_or(|u| d <= u))
    }

    fn ask(&self, q: &str) -> Result<RegistryAnswer, Failure> {
        let mut numbers = notices::numbers(self.registry(), q);
        if numbers.is_empty() {
            numbers.extend(notices::by_citation(self.store, self.fetch, self.registry(), q)?);
        }
        if let Some((first, others)) = numbers.split_first() {
            let there = |a: &Result<RegistryAnswer, Failure>| {
                a.as_ref().is_ok_and(|a| matches!(a.r#match, Maybe::Known(Some(_))))
            };
            let said = self.one(first);
            if there(&said) {
                return said;
            }
            // If there is none of them, it stays with what was said of the first.
            return others.iter().map(|n| self.one(n)).find(there).unwrap_or(said);
        }
        match goods(q) {
            Some((code, more)) => self.goods(&code, more),
            None => self.words(q),
        }
    }

    /// One notice by its number.
    fn one(&self, number: &str) -> Result<RegistryAnswer, Failure> {
        let found = match self.look(number, "")? {
            Looked::Read(n) => *n,
            Looked::NotHere => {
                return Err(Failure(format!("{number} is not stored here, and the network was not asked")));
            }
            Looked::Unreadable(why) => return Ok(answer(self.query, AskedFor::Notice, Maybe::unknown(why))),
        };
        let mut a = answer(self.query, AskedFor::Notice, Maybe::Known(None));
        if found.shocks.is_empty() && !found.needs_country {
            a.notes.push(
                "It stands in the journal, but this program finds no measure in it that could be a shock: see refused."
                    .into(),
            );
        }
        a.r#match = Maybe::Known(Some(Match::Notices(vec![found])));
        a.notes.push(ON_ITS_DATE.into());
        Ok(a)
    }

    /// Reads a notice and everything that is needed to judge it.
    fn look(&self, number: &str, goods: &str) -> Result<Looked, Failure> {
        let registry = self.registry();
        let notice = match notices::fetch(self.fetch, registry, number) {
            Ok(n) => n,
            Err(NoNotice::Offline) => return Ok(Looked::NotHere),
            Err(NoNotice::Unreadable(why)) => return Ok(Looked::Unreadable(why)),
            Err(NoNotice::Failed(e)) => return Err(e),
        };
        let read = Read::new(notice);
        let shelf = Shelf::new(self.store, registry);
        let blanket = Rules::default().blanket;
        let wanted = Wanted { source: self.source(), goods, target: self.query.country, blanket };
        let mut found = offers(&read, &wanted, &|n| shelf.get(n));
        // What is laid down can depend on later documents, and what has to be read of them only shows with the first ones.
        let mut asked: BTreeSet<String> = BTreeSet::new();
        loop {
            let left = MOST_LATER.saturating_sub(asked.len());
            let next: Vec<String> = found.wanted.difference(&asked).take(left).cloned().collect();
            let mut new = false;
            for n in next {
                match notices::fetch(self.fetch, registry, &n) {
                    Ok(_) => {
                        shelf.forget(&n);
                        new = true;
                    }
                    Err(NoNotice::Failed(e)) => return Err(e),
                    Err(NoNotice::Offline | NoNotice::Unreadable(_)) => {}
                }
                asked.insert(n);
            }
            if !new {
                break;
            }
            found = offers(&read, &wanted, &|n| shelf.get(n));
        }
        let n = &read.notice;
        let most = usize::from(self.query.max_codes.unwrap_or(USUAL_CODES));
        let mut shocks = Vec::new();
        let mut refused = found.refused;
        let in_all = found.all.len();
        for (i, o) in found.all.into_iter().take(MOST_SHOCKS).enumerate() {
            match self.ready(&read, o, i + 1, most)? {
                Ok(r) => shocks.push(r),
                Err(why) => refused.extend(why),
            }
        }
        let a = &n.about;
        let (mut later, named): (Vec<&Later>, Vec<&Later>) = n.later.iter().partition(|l| l.how != How::Names);
        later.sort_by_key(|l| (Reverse(l.how.max(How::Amends)), Reverse(l.day())));
        Ok(Looked::Read(Box::new(OfficialNotice {
            number: a.number.clone(),
            title: a.title.clone(),
            kind: a.kind.clone(),
            citations: a.citations.clone(),
            published: a.published.clone(),
            signed: a.signed,
            dates: short(&a.dates, 600),
            page: a.page.clone(),
            url: n.source.url.clone(),
            sha256: n.source.sha256,
            shocks,
            shocks_left: in_all.saturating_sub(MOST_SHOCKS),
            needs_country: found.needs_country && self.query.country.is_none(),
            refused,
            later_in_all: later.len(),
            later: later.into_iter().take(MOST_CHANGES).cloned().collect(),
            later_asked_on: dragonfly_core::day(n.asked.fetched_at),
            named_by: named.len(),
            pictures: n.text.pictures(),
        })))
    }

    /// A shock out of what the notice bears out. The gate has the last word on it.
    fn ready(&self, of: &Read, o: Offer, n: usize, most: usize) -> Result<Result<Ready, Vec<Refusal>>, Failure> {
        let a = &of.notice.about;
        let (instrument, direction, magnitude) = match o.act {
            Act::Duty => {
                let magnitude = o.duty.map_or(Magnitude::NotStated, |value| Magnitude::AdValoremPct { value });
                (Instrument::Tariff, None, magnitude)
            }
            Act::Licence => (Instrument::ExportControl, None, Magnitude::NotStated),
            Act::ExportBan => (Instrument::ExportControl, None, Magnitude::Ban),
            Act::ImportBan => (Instrument::Sanction, Some(TradeDirection::Imports), Magnitude::Ban),
        };
        // Those that were asked for stand first and stay.
        let mut hs_codes = o.codes;
        let codes_left = hs_codes.len().saturating_sub(most);
        hs_codes.truncate(most);
        hs_codes.sort_unstable();
        let edition = |d: Date| HsRevision::in_tariff_of(self.source(), d);
        let printed = a.published.known().copied().or(a.signed).map(edition);
        let words = |t: &str| {
            t.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect::<String>()
        };
        let shock = PolicyShock {
            shock_id: format!("shk_{}_{}_{n}", words(&a.number), words(&o.target.to_string())).parse()?,
            timestamp_utc: Offset::UTC.to_timestamp(o.day.at(0, 0, 0, 0)).map_err(|e| Failure(e.to_string()))?,
            source_country: self.source(),
            target_country: o.target,
            channel: Channel::EconomicTrade,
            instrument,
            direction,
            hs_codes,
            // It has to be named only if the measure begins under another edition than the one in which it was printed.
            hs_revision: printed.filter(|e| *e != edition(o.day)),
            magnitude,
            confidence: 0.0,
            evidence_urls: vec![of.notice.source.url.clone()],
            evidence: o
                .quotes
                .into_iter()
                .map(|quote| Evidence::Notice {
                    quote,
                    url: of.notice.source.url.clone(),
                    sha256: of.notice.source.sha256,
                })
                .collect(),
            conditions: Vec::new(),
        };
        let v = gate::judge(self.store, &shock, &Rules::default())?;
        Ok(match (v.shock, v.goods, v.countries) {
            (Some(s), Some(goods), Some(countries)) => Ok(Ready {
                conditions: s.conditions,
                shock: PolicyShock { conditions: Vec::new(), ..s },
                outcome: v.outcome,
                goods,
                countries,
                codes_left,
            }),
            _ => Err(v.refused),
        })
    }

    fn source(&self) -> Party {
        notices::issuer(self.registry())
    }

    /// Every notice that lays something down for a code: those that the journal finds, and those that are here.
    fn goods(&self, code: &str, more: bool) -> Result<RegistryAnswer, Failure> {
        let mut a = answer(self.query, AskedFor::Goods, Maybe::Known(None));
        if more {
            a.notes.push(format!("Codes are compared by their first six digits, so {code} was looked for."));
        }
        let mut found = self.search(code)?;
        found.all.retain(|f| self.within(f.day()));
        found.all.sort_by_key(|f| (Reverse(rank(f, self.query.country)), Reverse(f.day()), f.number.clone()));
        let mut unreadable: BTreeMap<String, String> = BTreeMap::new();
        let mut places = MOST_READ;
        for f in found.all.iter().filter(|f| !f.only_asks()) {
            if places == 0 {
                break;
            }
            if notices::here(self.store, self.registry(), &f.number).is_ok_and(|n| n.is_some()) {
                continue;
            }
            places -= 1;
            match notices::fetch(self.fetch, self.registry(), &f.number) {
                Err(NoNotice::Failed(e)) => return Err(e),
                Err(NoNotice::Unreadable(why)) => drop(unreadable.insert(f.number.clone(), why)),
                Ok(_) | Err(NoNotice::Offline) => {}
            }
        }
        let by_search: BTreeSet<String> = found.all.iter().map(|f| f.number.clone()).collect();
        let mut read: BTreeMap<String, (About, Option<OfficialNotice>)> = BTreeMap::new();
        // Reading one can bring others that change it, so it is looked again until nothing new is here.
        loop {
            let mut all = notices::all_here(self.store, self.registry())?;
            all.sort_by_key(|n| (Reverse(n.day()), n.number.clone()));
            all.truncate(MOST_STORED);
            all.retain(|n| {
                self.within(n.day()) && !read.contains_key(&n.number) && !unreadable.contains_key(&n.number)
            });
            if all.is_empty() {
                break;
            }
            for n in all {
                let fits = by_search.contains(&n.number) || self.speaks_of(&n.number, code);
                let judged = match if fits { self.look(&n.number, code)? } else { Looked::NotHere } {
                    Looked::Read(r) => Some(*r),
                    Looked::NotHere | Looked::Unreadable(_) => None,
                };
                read.insert(n.number.clone(), (n, judged));
            }
        }
        let mut hits: Vec<OfficialNotice> = Vec::new();
        let mut unread: Vec<Related> = Vec::new();
        for f in found.all.iter().filter(|f| !read.get(&f.number).is_some_and(|r| r.1.is_some())) {
            if f.only_asks() {
                let why = "It only proposes or asks something: nothing in it is in force.";
                a.related.push(Related::of(f, Some(why.into())));
            } else if let Some(why) = unreadable.get(&f.number) {
                a.related.push(Related::of(f, Some(why.clone())));
            } else {
                unread.push(Related::of(f, None));
            }
        }
        for (about, judged) in read.into_values() {
            match judged {
                Some(n) if n.shocks.is_empty() && !n.needs_country => {
                    a.related.push(Related::of(&about, Some(why(&n))))
                }
                Some(n) => hits.push(n),
                None => {}
            }
        }
        let day = |n: &OfficialNotice| n.published.known().copied().or(n.signed);
        hits.sort_by_key(|n| (Reverse(day(n)), n.number.clone()));
        for n in hits.drain(hits.len().min(MOST_NOTICES)..) {
            a.related.push(Related {
                day: day(&n),
                why: Some("It lays something down for this code too: ask with its number.".into()),
                number: n.number,
                title: n.title,
                kind: n.kind,
                page: n.page,
            });
        }
        a.related.sort_by_key(|r| (Reverse(r.day), r.number.clone()));
        a.related_in_all = (a.related.len() + unread.len()) as u64 + found.left;
        let missed = found.left + unread.len() as u64;
        a.related.splice(0..0, unread);
        a.related.truncate(MOST_RELATED);
        a.r#match = if !hits.is_empty() {
            if missed > 0 {
                a.notes.push(format!("{missed} more notices name the code and were not read: see related."));
            }
            Maybe::Known(Some(Match::Notices(hits)))
        } else if let Some(why) = found.not_everything {
            Maybe::unknown(why)
        } else if missed > 0 {
            Maybe::unknown(format!(
                "{missed} notices that name the code were not read, and those that were lay nothing down for it: narrow the \
                 question with since and until, or ask with a number from related"
            ))
        } else {
            Maybe::Known(None)
        };
        a.notes.push(NOT_FOUND_BY_CODE.into());
        a.notes.push(ON_ITS_DATE.into());
        Ok(a)
    }

    /// Whether a notice that is here names goods under the code, or speaks of all goods.
    fn speaks_of(&self, number: &str, code: &str) -> bool {
        let Ok(Some(n)) = notices::here(self.store, self.registry(), number) else { return false };
        let r = Reading::of(&n.text);
        r.names(code) || r.statements.iter().any(|s| s.s.all_goods && s.s.says.act().is_some())
    }

    fn search(&self, code: &str) -> Result<Found, Failure> {
        let q = self.query;
        let (request, limit) = match (self.registry(), q.country) {
            (Registry::FederalRegister, _) if code.len() < 4 => {
                return Ok(Found::nowhere(
                    "the journal is searched by codes of four or six digits, and not by a chapter",
                ));
            }
            (Registry::FederalRegister, _) => (notices::by_code(code), None),
            (_, Some(Party::Country(c))) => {
                let what = format!(
                    "the catalogue of the European Union can only be searched by titles. At most {MOST_READ} of the newest acts with {} in \
                     the title were read, and none of them lays something down for this code: ask with the number of an act",
                    c.name()
                );
                (notices::by_country(c, q.since, q.until), Some(what))
            }
            _ => {
                return Ok(Found::nowhere(
                    "the catalogue of the European Union can only be searched by titles: add the country, or ask with the \
                     number of an act",
                ));
            }
        };
        Ok(match notices::search(self.fetch, self.registry(), &request)? {
            Some((in_all, all)) => Found { left: in_all.saturating_sub(all.len() as u64), all, not_everything: limit },
            None => Found::nowhere(
                "the journal was not asked, and no notice that is here lays something down for this code",
            ),
        })
    }

    /// Notices with these words. They are never a match: whoever asked has to choose one.
    fn words(&self, q: &str) -> Result<RegistryAnswer, Failure> {
        let request = notices::by_words(self.registry(), q, self.query.since, self.query.until, MOST_RELATED);
        let why = "that is no number of a notice and no code of goods, so there is no exact match to look for: choose one of the \
                   notices under related and ask with its number";
        let mut a = answer(self.query, AskedFor::Words, Maybe::unknown(why));
        match notices::search(self.fetch, self.registry(), &request)? {
            Some((in_all, all)) => {
                a.related = all.iter().map(|f| Related::of(f, None)).collect();
                a.related_in_all = in_all;
                if all.is_empty() {
                    a.notes.push("The journal finds nothing with these words.".into());
                }
            }
            None => a.notes.push("The journal was not asked.".into()),
        }
        Ok(a)
    }
}

const NOT_FOUND_BY_CODE: &str = "Notices that print their goods as pictures, name them in words, by the numbers of the control \
                                 list or by a whole chapter, or speak of all goods of a country are not found by a code. Look \
                                 for them with words, and ask with their number.";

/// What a search has found.
struct Found {
    all: Vec<About>,
    /// How many more there are.
    left: u64,
    /// Why nobody can say that there is nothing else.
    not_everything: Option<String>,
}

impl Found {
    fn nowhere(why: &str) -> Found {
        Found { all: Vec::new(), left: 0, not_everything: Some(why.into()) }
    }
}

fn why(n: &OfficialNotice) -> String {
    n.refused.first().map_or("It lays nothing down for this code.".to_string(), |r| r.reason.clone())
}

/// Which of the notices found are read first: those that name the country in the title, and those that sound like a measure.
fn rank(a: &About, country: Option<Party>) -> u8 {
    static MEASURE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:tariffs?|dut(?:y|ies)|adjusting imports|export (?:controls?|administration)|sanctions?|section (?:122|201|232|301|338)|prohibit\w*|restrict\w*|harmonized tariff)\b",
        )
        .expect("a pattern")
    });
    let words = format!("{} {} {}", a.title, a.action, a.summary);
    let named = country.is_some_and(|p| {
        countries::mentions(&words).iter().any(|m| match (m.who, p) {
            (countries::Who::Country(c), Party::Country(p)) => c == p,
            (countries::Who::Group(g), Party::Eu) => g == countries::Group::Eu,
            _ => false,
        })
    });
    2 * u8::from(named) + u8::from(MEASURE.is_match(&words))
}

#[cfg(test)]
mod tests;
