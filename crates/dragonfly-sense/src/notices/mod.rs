//! Official notices: what a program finds in them, and where it stands.

pub(crate) mod claims;
pub mod codes;
pub mod dates;
mod europe;
mod federal;
pub mod measures;
pub mod phrases;
pub mod text;

use std::sync::LazyLock;

use dragonfly_core::{ContentHash, Date, Document, Failure, Fetch, Maybe, Provenance, Registry, Request, Store};
use regex::Regex;
use serde::{Deserialize, Serialize};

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

/// What the title and the short description of a later document say that it does: `Notice of termination of action`.
fn how_by_title(title: &str, rest: &str) -> How {
    // What somebody asks for or proposes changes nothing yet.
    static ONLY_ASKS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:proposed|proposals?|request for (?:public )?comments?|procedures? for requests?|(?:submissions?|requests?) (?:requesting|for) exclusions?|initiation of|petition)\b")
            .expect("a pattern")
    });
    static DECIDES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:notice of (?:\w+ ){0,2}(?:action|modification|termination|suspension|exclusions?|extensions?|determinations?)|final rule|has determined to)\b")
            .expect("a pattern")
    });
    if ONLY_ASKS.is_match(title) && !DECIDES.is_match(title) && !DECIDES.is_match(rest) {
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

fn about_request(registry: Registry, number: &str) -> Result<Request, Failure> {
    match registry {
        Registry::FederalRegister => Ok(federal::about_request(number)),
        Registry::EurLex => Ok(europe::about_request(number)),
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
        return europe::read(&d.text(europe::MAX_TEXT)?);
    }
    let (text, numbers) = federal::read(&d.text(federal::MAX_TEXT)?)?;
    if !numbers.contains(&about.number) {
        return Err(Failure(format!("the text at the address of {} is that of {}", about.number, numbers.join(", "))));
    }
    Ok(text)
}

/// The text of a notice in the form in which its journal gives it out, whatever it says about itself.
pub fn from_file(content: &str) -> Result<Text, Failure> {
    if content.contains("<html") { europe::read(content) } else { Ok(federal::read(content)?.0) }
}

/// Fetches a notice, what the journal says about it, and what came after it.
pub fn fetch(fetch: &dyn Fetch, registry: Registry, number: &str) -> Result<Notice, Failure> {
    let (about, noted) = about(registry, &fetch.fetch(&about_request(registry, number)?)?)?;
    let source = fetch.fetch(&text_request(&about)?)?;
    let asked = fetch.fetch(&later_request(&about))?;
    build(about, noted, &source, &asked)
}

fn build(about: About, noted: Vec<Later>, source: &Document, asked: &Document) -> Result<Notice, Failure> {
    let text = read(&about, source)?;
    let (later, later_left) = later(&about, noted, asked)?;
    Ok(Notice { about, text, later, later_left, source: source.provenance.clone(), asked: asked.provenance.clone() })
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
            let mut all = store.documents_of("eur_lex_about")?.into_iter().filter_map(|d| about(registry, &d).ok());
            all.find(|(a, _)| a.text_url == url)
        }
    };
    let Some((about, noted)) = of else { return Ok(None) };
    let Some(asked) = store.latest(&later_request(&about).url)? else { return Ok(None) };
    build(about, noted, &source, &asked.document).map(Some)
}
