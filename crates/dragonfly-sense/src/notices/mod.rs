//! Official notices: what a program finds in them, and where it stands.

pub(crate) mod claims;
mod clauses;
pub mod codes;
pub mod dates;
#[cfg(test)]
pub(crate) mod draft;
mod elsewhere;
mod europe;
mod federal;
#[cfg(test)]
mod hostile;
pub mod measures;
pub mod phrases;
pub mod text;
mod undoes;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::LazyLock;

use dragonfly_core::{
    ContentHash, Country, Date, Document, Failure, Fetch, FetchError, Maybe, Party, Provenance, Registry, Request,
    Store,
};
use regex::Regex;
use serde::{Deserialize, Serialize};

use claims::Read;
pub use text::Text;

/// What the journal says about a notice beside its text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct About {
    /// `federal_register` or `eur_lex`.
    pub registry: Registry,
    /// `2024-21217`, or the CELEX number of an act of the European Union: `32018R0886`.
    pub number: String,
    pub title: String,
    /// What the journal calls it: `Notice`, `Rule`, `Proposed Rule`, `Executive Order`, `REG_IMPL`.
    pub kind: String,
    /// `Notice of modification of actions.`
    pub action: String,
    pub summary: String,
    /// When what applies, in the words of the journal.
    pub dates: String,
    /// How others name it: `89 FR 76581`, `Executive Order 14195`.
    pub citations: Vec<String>,
    pub published: Maybe<Date>,
    pub signed: Option<Date>,
    /// The days that the journal itself gives as a beginning.
    pub begins: Vec<Date>,
    /// From when it is no longer in force, if the journal says so.
    pub ended: Option<Date>,
    /// For people.
    pub page: String,
    /// Of the text that is read here. Empty if the journal has none.
    pub text_url: String,
}

impl About {
    /// Whose measures its journal prints.
    pub fn issuer(&self) -> Party {
        issuer(self.registry)
    }

    /// When it came out, or was signed if the journal does not say the other.
    pub fn day(&self) -> Option<Date> {
        self.published.known().copied().or(self.signed)
    }

    /// Whether it is a proposal, a request for comments or the like, by what the journal calls it and by its title.
    pub(crate) fn only_asks(&self) -> bool {
        let rest = [&self.action, &self.summary, &self.dates].map(String::as_str).join(" ");
        self.kind.eq_ignore_ascii_case("proposed rule") || only_asks(&self.title, &rest)
    }
}

/// Whose measures a journal prints: the Federal Register those of the United States, and the Official Journal those of the
/// European Union.
pub fn issuer(journal: Registry) -> Party {
    match journal {
        Registry::FederalRegister => Party::Country("USA".parse().expect("a code of the table")),
        _ => Party::Eu,
    }
}

/// What a later document does to a notice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    /// It names the notice. What for stands in its text, which nobody has read here.
    #[default]
    Names,
    Corrects,
    Amends,
    Suspends,
    Ends,
}

impl How {
    pub fn as_str(self) -> &'static str {
        ["names", "corrects", "amends", "suspends", "ends"][self as usize]
    }
}

/// A document that came after a notice and names it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Later {
    pub how: How,
    /// Its title, or how the journal calls it.
    pub name: String,
    pub number: Option<String>,
    pub kind: String,
    pub published: Option<Date>,
    pub signed: Option<Date>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub begins: Vec<Date>,
    pub page: Option<String>,
    /// Whether the journal itself notes what it does. Otherwise that is read from its title and its short description, which
    /// can also speak of something else.
    pub noted: bool,
}

impl Later {
    /// The first day on which it can have changed something.
    pub fn day(&self) -> Option<Date> {
        self.signed.into_iter().chain(self.published).min()
    }
}

/// What somebody asks for or proposes changes nothing yet.
fn only_asks(title: &str, rest: &str) -> bool {
    static ONLY_ASKS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:proposed|proposals?|request for (?:public )?comments?|procedures? for requests?|(?:submissions?|requests?) (?:requesting|for) exclusions?|initiation of|petition)\b")
            .expect("a pattern")
    });
    static DECIDES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:notice of (?:\w+ ){0,2}(?:action|modification|termination|suspension|exclusions?|extensions?|determinations?)|final rule|has determined to)\b")
            .expect("a pattern")
    });
    /// "Notice of proposed modification of action" decides nothing.
    static STILL_ASKS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:notice|rule) of (?:[\w-]+ ){0,3}propos\w*(?: [\w-]+){0,4}").expect("a pattern")
    });
    let decides = |t: &str| DECIDES.is_match(&STILL_ASKS.replace_all(t, " "));
    ONLY_ASKS.is_match(title) && !decides(title) && !decides(rest)
}

impl About {
    /// Whether it is there to suspend or end a measure, by its title.
    pub(crate) fn is_an_end(&self) -> bool {
        undoes::is_an_end(&self.title)
    }
}

/// What the title and the short description of a later document say that it does: `Notice of termination of action`.
fn how_by_title(title: &str, rest: &str) -> How {
    if only_asks(title, rest) {
        return How::Names;
    }
    // A summary also tells what was before, so a single word in it is not enough for an end.
    let ends = text::sentences(rest)
        .into_iter()
        .filter_map(|at| measures::takes_back(&phrases::Sentence::read(&rest[at])))
        .max();
    let by_title = match how(title) {
        How::Names if matches!(how(rest), How::Amends | How::Corrects) => how(rest),
        How::Names if matches!(how(rest), How::Ends | How::Suspends) => How::Amends,
        h => h,
    };
    ends.map_or(by_title, |e| e.max(by_title))
}

/// What words such as `Notice of termination` say.
fn how(words: &str) -> How {
    static ENDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:terminat|revok|revoc|rescind|resciss|repeal|withdraw|annul|vacat|ending|end of\b|remov|eliminat|nullif)")
            .expect("a pattern")
    });
    static SUSPENDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:suspen|postpon|delay|stay(?:ed|ing)?\b|paus|defer)").expect("a pattern")
    });
    static AMENDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:amend|modif|exclu|exempt|clarif|revis|reduc|lower|increas|extend|extens|supersed|replac)")
            .expect("a pattern")
    });
    static CORRECTS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bcorrect").expect("a pattern"));
    [(&ENDS, How::Ends), (&SUSPENDS, How::Suspends), (&AMENDS, How::Amends), (&CORRECTS, How::Corrects)]
        .into_iter()
        .find(|(r, _)| r.is_match(words))
        .map_or(How::Names, |(_, h)| h)
}

/// For the query of an address. Everything but letters, digits and `-._~` is written as `%XX`.
fn encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A notice with everything that was fetched about it.
#[derive(Clone, Debug)]
pub struct Notice {
    pub about: About,
    pub text: Text,
    /// Everything that names it and came later, as of `asked`.
    pub later: Vec<Later>,
    /// How many later documents the journal has beyond those in `later`.
    pub later_left: u64,
    pub source: Provenance,
    /// When the journal was asked for later documents.
    pub asked: Provenance,
}

/// The number of a notice in a question, an address or a citation.
pub fn number(registry: Registry, query: &str) -> Option<String> {
    match registry {
        Registry::FederalRegister => federal::number(query),
        Registry::EurLex => europe::number(query),
        _ => None,
    }
}

/// The numbers that a question can mean: the one that it names, or one for each kind of act if it only has the everyday number of
/// a European one, such as `2024/2754`.
pub fn numbers(registry: Registry, query: &str) -> Vec<String> {
    match number(registry, query) {
        Some(n) => vec![n],
        None if registry == Registry::EurLex => europe::everyday(query),
        None => vec![],
    }
}

/// The numbers of later documents come from the journals too, and what is no number must not get into an address.
fn about_request(registry: Registry, of: &str) -> Result<Request, Failure> {
    if number(registry, of).as_deref() != Some(of) {
        return Err(Failure(format!("{of:?} is no number of a notice that this program can read")));
    }
    match registry {
        Registry::FederalRegister => Ok(federal::about_request(of)),
        Registry::EurLex => Ok(europe::about_request(of)),
        r => Err(Failure(format!("{} has no notices", r.as_str()))),
    }
}

fn about(registry: Registry, d: &Document) -> Result<(About, Vec<Later>), Failure> {
    let json = d.text(16 << 20)?;
    match registry {
        Registry::FederalRegister => federal::about(&json),
        _ => Ok((europe::about(&json)?, Vec::new())),
    }
}

fn text_request(about: &About) -> Result<Request, Failure> {
    if about.text_url.is_empty() {
        return Err(Failure(format!("the journal has no text of {} that a program can read", about.number)));
    }
    Ok(if about.registry == Registry::FederalRegister {
        federal::text_request(about)
    } else {
        europe::text_request(about)
    })
}

fn later_request(about: &About) -> Request {
    if about.registry == Registry::FederalRegister {
        federal::later_request(about)
    } else {
        europe::later_request(about)
    }
}

fn later(about: &About, noted: Vec<Later>, d: &Document) -> Result<(Vec<Later>, u64), Failure> {
    let json = d.text(64 << 20)?;
    if about.registry != Registry::FederalRegister {
        return Ok((europe::later(&json)?, 0));
    }
    let (count, all) = federal::found(&json)?;
    let left = count.saturating_sub(all.len() as u64);
    // What the journal notes itself, "Amended by: EO 14228, March 3, 2025", is also among those found, with its number.
    let president = |a: &&About| a.kind == "Executive Order" || a.kind == "Proclamation";
    let mut out: Vec<Later> = Vec::new();
    let mut known: Vec<(String, How)> = Vec::new();
    for n in noted {
        match all.iter().filter(president).find(|a| n.number.is_none() && a.signed.is_some() && a.signed == n.signed) {
            Some(a) => known.push((a.number.clone(), n.how)),
            None => out.push(n),
        }
    }
    for a in all.into_iter().filter(|a| a.number != about.number) {
        let rest = [&a.action, &a.summary, &a.dates].map(String::as_str).join(" ");
        let noted = known.iter().filter(|k| k.0 == a.number).map(|k| k.1).max();
        out.push(Later {
            how: how_by_title(&a.title, &rest).max(noted.unwrap_or_default()),
            name: a.title,
            number: Some(a.number),
            kind: a.kind,
            published: a.published.known().copied(),
            signed: a.signed,
            begins: a.begins,
            page: Some(a.page),
            noted: noted.is_some(),
        });
    }
    Ok((out, left))
}

fn read(about: &About, d: &Document) -> Result<Text, Failure> {
    if about.registry != Registry::FederalRegister {
        return readable(europe::read(&d.text(europe::MAX_TEXT)?)?);
    }
    let (text, numbers) = federal::read(&d.text(federal::MAX_TEXT)?)?;
    if !numbers.contains(&about.number) {
        return Err(Failure(format!("the text at the address of {} is that of {}", about.number, numbers.join(", "))));
    }
    readable(text)
}

/// Paragraphs, rows and headings. The longest of the 40 real notices of the trial has 2,285.
const MOST_BLOCKS: usize = 50_000;
/// Annexes, and parts of them.
const MOST_PARTS: usize = 500;

/// Refuses a text that would keep this program busy for hours. No real notice comes near these limits.
fn readable(text: Text) -> Result<Text, Failure> {
    if text.blocks.len() > MOST_BLOCKS {
        return Err(Failure(format!(
            "the notice has more than {MOST_BLOCKS} paragraphs, and this program does not read it"
        )));
    }
    if text.parts.len() > MOST_PARTS {
        return Err(Failure(format!(
            "the notice has more than {MOST_PARTS} annexes, and this program does not read it"
        )));
    }
    if measures::is_too_deep(&text) {
        return Err("the lists of the notice go deeper into each other than this program reads".into());
    }
    Ok(text)
}

/// The text of a notice in the form in which its journal gives it out, whatever it says about itself.
pub fn from_file(content: &str) -> Result<Text, Failure> {
    readable(if content.contains("<html") { europe::read(content)? } else { federal::read(content)?.0 })
}

/// Why there is no notice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoNotice {
    /// It is not in the store, and the network was not asked.
    Offline,
    /// The journal has it in no form that this program reads.
    Unreadable(String),
    /// Nobody can say: the journal did not answer, or it knows no such number.
    Failed(Failure),
}

impl std::fmt::Display for NoNotice {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            NoNotice::Offline => f.write_str("it is not stored here, and the network was not asked"),
            NoNotice::Unreadable(why) => f.write_str(why),
            NoNotice::Failed(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for NoNotice {}

fn no_notice(e: FetchError) -> NoNotice {
    if matches!(e, FetchError::Offline { .. }) { NoNotice::Offline } else { NoNotice::Failed(e.into()) }
}

/// Fetches a notice, what the journal says about it, and what came after it.
pub fn fetch(fetch: &dyn Fetch, registry: Registry, number: &str) -> Result<Notice, NoNotice> {
    let get = |r: &Request| fetch.fetch(r).map_err(no_notice);
    let unreadable = |e: Failure| NoNotice::Unreadable(e.0);
    let first = fetch.fetch(&about_request(registry, number).map_err(unreadable)?).map_err(|e| match e {
        FetchError::NotFound { .. } => {
            NoNotice::Failed(Failure(format!("{} has no notice with the number {number}", registry.as_str())))
        }
        e => no_notice(e),
    })?;
    let (about, noted) = about(registry, &first).map_err(unreadable)?;
    let source = get(&text_request(&about).map_err(unreadable)?)?;
    let asked = get(&later_request(&about))?;
    build(about, noted, &source, &asked).map_err(unreadable)
}

/// The number of a notice that is asked for by another name: `Executive Order 14195`, or `89 FR 76581` if it is here.
pub(crate) fn by_citation(
    store: &Store,
    fetch: &dyn Fetch,
    registry: Registry,
    query: &str,
) -> Result<Option<String>, Failure> {
    if registry != Registry::FederalRegister {
        return Ok(None);
    }
    let Some(name) = federal::citation(query) else { return Ok(None) };
    let of = |all: Vec<About>| all.into_iter().find(|a| a.citations.contains(&name)).map(|a| a.number);
    if let Some(number) = of(all_here(store, registry)?) {
        return Ok(Some(number));
    }
    let Some(request) = federal::order_request(&name) else { return Ok(None) };
    Ok(search(fetch, registry, &request)?.and_then(|(_, all)| of(all)))
}

/// What the journal says about every notice that is here, whether its text is here or not.
pub(crate) fn all_here(store: &Store, registry: Registry) -> Result<Vec<About>, Failure> {
    let source = if registry == Registry::FederalRegister { federal::ABOUT } else { europe::ABOUT };
    Ok(store.documents_of(source)?.iter().filter_map(|d| about(registry, d).ok()).map(|a| a.0).collect())
}

/// How many notices the journal finds, and the newest of them. `None` if it was not asked.
pub(crate) fn search(
    fetch: &dyn Fetch,
    registry: Registry,
    request: &Request,
) -> Result<Option<(u64, Vec<About>)>, Failure> {
    let d = match fetch.fetch(request) {
        Ok(d) => d,
        Err(FetchError::Offline { .. }) => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let json = d.text(64 << 20)?;
    if registry == Registry::FederalRegister {
        return federal::found(&json).map(Some);
    }
    let all = europe::found(&json)?;
    Ok(Some((all.len() as u64, all)))
}

/// Notices of the Federal Register that print a code of four or six digits.
pub(crate) fn by_code(code: &str) -> Request {
    federal::code_request(code)
}

/// The order or proclamation with this name.
#[cfg(test)]
pub(crate) fn order_request(name: &str) -> Option<Request> {
    federal::order_request(name)
}

/// Acts of the European Union with a country in the title.
pub(crate) fn by_country(country: Country, since: Option<Date>, until: Option<Date>) -> Request {
    europe::search_request(&[crate::countries::names_of(country)], since, until, 50)
}

pub(crate) fn by_words(
    registry: Registry,
    words: &str,
    since: Option<Date>,
    until: Option<Date>,
    most: usize,
) -> Request {
    if registry == Registry::FederalRegister {
        return federal::search_request(words, since, until, most);
    }
    let all: Vec<Vec<String>> = words.split_whitespace().map(|w| vec![w.to_string()]).collect();
    europe::search_request(&all, since, until, most)
}

fn build(about: About, noted: Vec<Later>, source: &Document, asked: &Document) -> Result<Notice, Failure> {
    let text = read(&about, source)?;
    let (later, later_left) = later(&about, noted, asked)?;
    Ok(Notice { about, text, later, later_left, source: source.provenance.clone(), asked: asked.provenance.clone() })
}

/// What the Federal Register would answer about a notice if it had it: what it says about it, its text, the list of later
/// documents, which is empty, and the list of what it finds under some codes.
pub(crate) fn as_the_journal(about: &str, text: &str, codes: &[&str]) -> Result<Vec<(String, String)>, Failure> {
    let a = federal::about(about)?.0;
    let one: serde_json::Value = serde_json::from_str(about).map_err(|e| Failure(e.to_string()))?;
    let mut all = vec![
        (federal::about_request(&a.number).url, about.to_string()),
        (federal::later_request(&a).url, r#"{"count":0,"results":[]}"#.to_string()),
        (a.text_url, text.to_string()),
    ];
    let list = serde_json::json!({ "count": 1, "results": [one] }).to_string();
    all.extend(codes.iter().map(|c| (by_code(c).url, list.clone())));
    Ok(all)
}

/// The newest text of a notice that is in the store, with everything about it. Nothing is fetched.
pub fn here(store: &Store, registry: Registry, number: &str) -> Result<Option<Notice>, Failure> {
    let Some(of) = store.latest(&about_request(registry, number)?.url)? else { return Ok(None) };
    let (about, noted) = about(registry, &of.document)?;
    let Some(source) = text_request(&about).ok().map(|r| store.latest(&r.url)).transpose()?.flatten() else {
        return Ok(None);
    };
    let Some(asked) = store.latest(&later_request(&about).url)? else { return Ok(None) };
    build(about, noted, &source.document, &asked.document).map(Some)
}

/// Notices of one journal that are in the store, each read only once while a question is answered.
pub(crate) struct Shelf<'s> {
    store: &'s Store,
    registry: Registry,
    seen: RefCell<HashMap<String, Option<Rc<Read>>>>,
}

impl<'s> Shelf<'s> {
    pub fn new(store: &'s Store, registry: Registry) -> Shelf<'s> {
        Shelf { store, registry, seen: RefCell::default() }
    }

    /// `None` if it is not here, or cannot be read.
    pub fn get(&self, number: &str) -> Option<Rc<Read>> {
        if let Some(there) = self.seen.borrow().get(number) {
            return there.clone();
        }
        let read = here(self.store, self.registry, number).ok().flatten().map(|n| Rc::new(Read::new(n)));
        self.seen.borrow_mut().insert(number.to_string(), read.clone());
        read
    }

    /// Looks again: it has been fetched in the meantime.
    pub fn forget(&self, number: &str) {
        self.seen.borrow_mut().remove(number);
    }
}

/// The notice whose text is this document. Everything about it has to be in the store: nothing is fetched here.
pub fn stored(store: &Store, registry: Registry, sha256: &ContentHash, url: &str) -> Result<Option<Notice>, Failure> {
    let Some(source) = store.document_from(sha256, url)?.filter(|d| d.provenance.source == registry.as_str()) else {
        return Ok(None);
    };
    let of = match registry {
        Registry::FederalRegister => {
            let Some(n) = federal::number(url) else { return Ok(None) };
            store.latest(&about_request(registry, &n)?.url)?.map(|s| about(registry, &s.document)).transpose()?
        }
        _ => {
            let mut all = store.documents_of(europe::ABOUT)?.into_iter().filter_map(|d| about(registry, &d).ok());
            all.find(|(a, _)| a.text_url == url)
        }
    };
    let Some((about, noted)) = of else { return Ok(None) };
    let Some(asked) = store.latest(&later_request(&about).url)? else { return Ok(None) };
    build(about, noted, &source, &asked.document).map(Some)
}
