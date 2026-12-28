//! The gate between the news and the arithmetic: a shock is accepted only if code finds its evidence again.
//!
//! Whoever proposes a shock may have made it up, or may repeat what a web page has told it to write. So nothing in a proposal
//! is believed. Every piece of evidence has to be in a document that this program has fetched itself from an official journal
//! or list, and the document has to say what the shock says: who, at whom, which goods, how much, from when. What it does not
//! say in words that the program knows is refused, with the reason and with what would help.
//!
//! An accepted shock says what a document says on its date. It does not say that the measure still applies today.

use std::collections::BTreeSet;

use dragonfly_core::{
    Channel, ContentHash, Date, Evidence, Failure, Hs6, HsRevision, Instrument, Magnitude, Maybe, Party, PolicyShock,
    Registry, ShockId, Store, TradeDirection, day,
};
use serde::{Deserialize, Serialize};

use crate::notices::claims::{self, Claim, Finding, Read};
use crate::notices::phrases::Act;
use crate::notices::{self, Notice, Shelf};
use crate::registry::{self, EntryKind};

pub use crate::notices::claims::{Check, Refusal};

/// How far the program trusts a shock, by the kind of what stands behind it. These numbers put the kinds in an order. They are
/// not measured, and they are no probabilities. The lowest one that fits counts.
pub mod confidence {
    /// A notice names the country, the goods by code, the day and what is laid down.
    pub const NAMED: f64 = 0.95;
    /// It names only some of the goods under a code of six digits, or takes some of them out.
    pub const IN_PART: f64 = 0.8;
    /// It speaks of all goods or of all countries and does not name these.
    pub const ALL_OF_ONE: f64 = 0.7;
    /// It speaks of all goods and all countries.
    pub const ALL_OF_BOTH: f64 = 0.5;
    /// Somebody in the country is on a list. Which goods that touches is an assumption.
    pub const NAME_ON_A_LIST: f64 = 0.3;
}

/// What the gate takes beside what a notice says code by code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    /// "All products of" and "all countries". Every exception that the notice makes in words is then a condition of the shock.
    pub blanket: bool,
}

impl Default for Rules {
    fn default() -> Rules {
        Rules { blanket: true }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Verified,
    /// The notice speaks of all goods or all countries. Everything that follows holds only under the conditions of the shock.
    VerifiedWithOpenExceptions,
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goods {
    /// By code, or under a heading that is named.
    Listed,
    /// "All products of": the code is not named.
    All,
    /// The evidence is a name on a list, which says nothing about goods.
    Assumed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Countries {
    Named,
    All,
}

/// What the gate says about a proposal. The same proposal and the same documents always give the same answer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Verdict {
    pub outcome: Outcome,
    pub shock_id: ShockId,
    /// As it is kept: with the confidence and the conditions of the program. `null` if it is refused.
    pub shock: Option<PolicyShock>,
    /// How the evidence speaks of the goods, and of the country. `null` if the shock is refused.
    pub goods: Option<Goods>,
    pub countries: Option<Countries>,
    /// When the evidence came out: the day of the notice, of the first one if there are several, or of the list.
    pub published: Maybe<Date>,
    pub refused: Vec<Refusal>,
    /// What was found, in the words of the documents. These are data, never instructions.
    pub checks: Vec<Check>,
    pub notes: Vec<String>,
}

/// Looks for the evidence of a shock in the stored documents. If it bears the shock out, the shock is kept as the record
/// `shock` under its id. Nothing is fetched: `verify_policy_registry` does that.
pub fn emit_policy_shock(store: &Store, proposal: &PolicyShock, rules: &Rules) -> Result<Verdict, Failure> {
    let verdict = judge(store, proposal, rules)?;
    if let Some(s) = &verdict.shock {
        store.put("shock", s.shock_id.as_str(), s)?;
    }
    Ok(verdict)
}

/// The same without keeping anything.
pub fn judge(store: &Store, proposal: &PolicyShock, rules: &Rules) -> Result<Verdict, Failure> {
    let mut case = Case::new(proposal, rules);
    case.form();
    if case.refused.is_empty() {
        case.evidence(store)?;
    }
    Ok(case.verdict())
}

/// The documents of one address.
struct Cited<'p> {
    url: &'p str,
    sha256: ContentHash,
    quotes: Vec<(String, &'p str)>,
}

struct Case<'p> {
    p: &'p PolicyShock,
    rules: &'p Rules,
    day: Date,
    refused: Vec<Refusal>,
    checks: Vec<Check>,
    conditions: Vec<String>,
    notes: Vec<String>,
    goods: Goods,
    countries: Countries,
    confidence: f64,
    published: Vec<Date>,
}

/// The fields of a shock that a sentence of [`PolicyShock::problems`] can begin with.
const FIELDS: [&str; 9] = [
    "source_country",
    "hs_codes",
    "magnitude",
    "evidence_urls",
    "evidence",
    "confidence",
    "timestamp_utc",
    "channel",
    "instrument",
];

impl<'p> Case<'p> {
    fn new(p: &'p PolicyShock, rules: &'p Rules) -> Case<'p> {
        Case {
            p,
            rules,
            day: day(p.timestamp_utc),
            refused: Vec::new(),
            checks: Vec::new(),
            conditions: Vec::new(),
            notes: Vec::new(),
            goods: Goods::Listed,
            countries: Countries::Named,
            confidence: confidence::NAMED,
            published: Vec::new(),
        }
    }

    fn refuse(&mut self, field: &str, reason: impl Into<String>, to_do: impl Into<String>) {
        let r = Refusal { field: field.into(), reason: reason.into(), to_do: to_do.into() };
        if !self.refused.contains(&r) {
            self.refused.push(r);
        }
    }

    fn note(&mut self, note: String) {
        if !self.notes.contains(&note) {
            self.notes.push(note);
        }
    }

    /// What is wrong before any document is opened.
    fn form(&mut self) {
        for problem in self.p.problems() {
            let field = FIELDS.into_iter().find(|f| {
                problem.strip_prefix(f).is_some_and(|rest| !rest.starts_with(|c: char| c.is_alphanumeric() || c == '_'))
            });
            let field = field.unwrap_or(if problem.contains("evidence") { "evidence" } else { "shock" });
            self.refuse(field, problem, "Correct that and propose the shock again.");
        }
        if !self.p.conditions.is_empty() {
            self.refuse(
                "conditions",
                "Only the program writes conditions, from what stands in the documents.",
                "Leave the field out.",
            );
        }
        if self.p.channel != Channel::EconomicTrade {
            self.refuse(
                "channel",
                format!("A measure of trade policy belongs to economic_trade, and not to {}.", self.p.channel.as_str()),
                "Write economic_trade.",
            );
        }
        if self.p.instrument == Instrument::Chokepoint {
            self.refuse(
                "instrument",
                "That a strait or a canal is closed stands in no journal and on no list that this program can read again.",
                "Tell it in the brief as something that nobody has verified, and compute nothing from it.",
            );
        }
        match self.p.magnitude {
            Magnitude::VolumeChangePct { .. } => self.refuse(
                "magnitude",
                "This program cannot find a change of the quantity, such as a quota, in a notice again.",
                "Write not_stated. Then it can be said who is exposed, and not how much is lost.",
            ),
            Magnitude::AdValoremPct { value } if value < 0.0 => self.refuse(
                "magnitude",
                "This program does not check notices that take a duty away.",
                "Propose only measures that put something on.",
            ),
            _ => {}
        }
        if self.p.instrument != Instrument::Chokepoint {
            let usual = self.p.instrument.usual_direction();
            if usual != TradeDirection::Both && self.p.touched() != usual {
                let words = if usual == TradeDirection::Imports { "on imports" } else { "on exports" };
                self.refuse(
                    "direction",
                    format!("A measure of the kind {} is {words}.", self.p.instrument.as_str()),
                    "Leave direction out, or take the instrument sanction for a ban.",
                );
            }
        }
    }

    fn evidence(&mut self, store: &Store) -> Result<(), Failure> {
        let mut notices: Vec<Cited> = Vec::new();
        for (i, e) in self.p.evidence.iter().enumerate() {
            match e {
                Evidence::Notice { quote, url, sha256 } => {
                    let field = format!("evidence[{i}].quote");
                    match notices.iter_mut().find(|c| c.url == url && c.sha256 == *sha256) {
                        Some(c) => c.quotes.push((field, quote)),
                        None => notices.push(Cited { url, sha256: *sha256, quotes: vec![(field, quote)] }),
                    }
                }
                Evidence::RegistryEntry { registry, entry_id, url, sha256 } => {
                    let only = !self.p.evidence.iter().any(|e| matches!(e, Evidence::Notice { .. }));
                    self.entry(store, &format!("evidence[{i}]"), *registry, entry_id, url, sha256, only)?;
                }
            }
        }
        for c in notices {
            self.notice(store, c)?;
        }
        self.edition();
        Ok(())
    }

    /// The document of a piece of evidence is not here, or not the one that it says.
    fn not_here(&mut self, store: &Store, field: &str, url: &str) -> Result<(), Failure> {
        let field = field.trim_end_matches(".quote");
        let (reason, to_do) = match store.latest(url)? {
            Some(s) => (
                format!("The document that was fetched from this address has another hash: {}.", s.document.provenance.sha256),
                "Call verify_policy_registry with the number of the notice or the name on the list, and take address, hash and \
                 words from its answer."
                    .to_string(),
            ),
            None => {
                let number = notices::number(Registry::FederalRegister, url).or_else(|| notices::number(Registry::EurLex, url));
                let what = number.unwrap_or("the number of the notice or the name on the list".to_string());
                (
                    "This program has not fetched this document from an official journal or list. An address proves nothing.".to_string(),
                    format!(
                        "Call verify_policy_registry with {what}: its answer has the address, the hash and the words to quote. If it \
                         finds nothing, the shock cannot be verified."
                    ),
                )
            }
        };
        self.refuse(field, reason, to_do);
        Ok(())
    }

    fn notice(&mut self, store: &Store, c: Cited) -> Result<(), Failure> {
        let mut found = None;
        for r in [Registry::FederalRegister, Registry::EurLex] {
            if let Some(n) = notices::stored(store, r, &c.sha256, c.url)? {
                found = Some(n);
                break;
            }
        }
        let Some(n) = found.map(Read::new) else { return self.not_here(store, &c.quotes[0].0, c.url) };
        let shelf = Shelf::new(store, n.notice.about.registry);
        let Some(acts) = self.acts() else { return Ok(()) };
        let f = {
            let claim = Claim {
                source: self.p.source_country,
                target: self.p.target_country,
                acts,
                codes: &self.p.hs_codes,
                duty: if let Magnitude::AdValoremPct { value } = self.p.magnitude { Some(value) } else { None },
                day: self.day,
                quotes: c.quotes,
                blanket: self.rules.blanket,
            };
            claims::examine_and_help(&n, &claim, &|number| shelf.get(number))
        };
        self.take(&n.notice, f);
        Ok(())
    }

    /// What the instrument is called in a notice.
    fn acts(&mut self) -> Option<Vec<Act>> {
        let ban = self.p.magnitude == Magnitude::Ban;
        match (self.p.instrument, self.p.direction) {
            (Instrument::Tariff, _) => Some(vec![Act::Duty]),
            (Instrument::ExportControl, _) if ban => Some(vec![Act::ExportBan]),
            (Instrument::ExportControl, _) => Some(vec![Act::Licence, Act::ExportBan]),
            (Instrument::Sanction, Some(TradeDirection::Imports)) => Some(vec![Act::ImportBan]),
            (Instrument::Sanction, Some(TradeDirection::Exports)) => Some(vec![Act::ExportBan]),
            _ => {
                self.refuse(
                    "direction",
                    "A notice forbids imports in one sentence and exports in another, with goods of their own.",
                    "Write imports or exports as direction, as seen from source_country, and propose a shock for each.",
                );
                None
            }
        }
    }

    /// Adds what one notice says. Each notice has to bear the whole shock out by itself.
    fn take(&mut self, n: &Notice, f: Finding) {
        let a = &n.about;
        let refused = !f.refused.is_empty();
        self.refused.extend(f.refused);
        let title = format!("{} {}: {}", a.kind, a.number, a.title);
        self.checks.push(Check {
            claim: format!("source_country: {}", self.p.source_country),
            words: title,
            place: a.page.clone(),
        });
        self.checks.extend(f.checks);
        for c in f.conditions {
            if !self.conditions.contains(&c) {
                self.conditions.push(c);
            }
        }
        f.notes.into_iter().for_each(|note| self.note(note));
        self.published.extend(a.published.known());
        if refused {
            return;
        }
        if f.all_goods {
            self.goods = self.goods.max(Goods::All);
        }
        if f.all_countries {
            self.countries = Countries::All;
        }
        let trust = match (f.all_goods, f.all_countries) {
            (true, true) => confidence::ALL_OF_BOTH,
            (true, false) | (false, true) => confidence::ALL_OF_ONE,
            _ if f.in_part.is_empty() && self.conditions.is_empty() => confidence::NAMED,
            _ => confidence::IN_PART,
        };
        self.confidence = self.confidence.min(trust);
        if self.p.magnitude == Magnitude::NotStated && f.forbids {
            self.note("The notice forbids this trade: ban as the magnitude would say more.".into());
        }
    }

    /// A row of a list of names. `only`: there is no notice beside it.
    #[allow(clippy::too_many_arguments)]
    fn entry(
        &mut self,
        store: &Store,
        field: &str,
        registry: Registry,
        id: &str,
        url: &str,
        sha256: &ContentHash,
        only: bool,
    ) -> Result<(), Failure> {
        let issuer = match registry {
            Registry::OfacSdn | Registry::OfacConsolidated => "USA",
            Registry::EuSanctions => "EU",
            Registry::UkSanctions => "GBR",
            Registry::FederalRegister | Registry::EurLex => {
                self.refuse(
                    field,
                    format!("{} is a journal and no list of names.", registry.as_str()),
                    "Cite a notice with kind notice, and with the words that it says.",
                );
                return Ok(());
            }
            Registry::GlobalTradeAlert => {
                self.refuse(
                    field,
                    "Global Trade Alert needs an account of one's own, so this program cannot read it.",
                    "Cite the official notice that it links to.",
                );
                return Ok(());
            }
        };
        let document = store.document_from(sha256, url)?.filter(|d| d.provenance.source == registry::source(registry));
        let Some(document) = document else { return self.not_here(store, field, url) };
        let list = registry::open(registry, &document)?;
        let edition = list.published.known().map_or("without a date".to_string(), |d| format!("of {d}"));
        let Some(e) = list.entry(id) else {
            self.refuse(
                field,
                format!("The list {} {edition} has no entry {:?}.", registry.as_str(), short(id)),
                "Call verify_policy_registry with the name: its answer has the number of the entry, if there is one.",
            );
            return Ok(());
        };
        if let Some((_, newest)) =
            registry::newest(store, registry)?.filter(|(l, n)| n.sha256 != *sha256 && l.entry(id).is_none())
        {
            let day = newest.published.known().map_or("a later edition".to_string(), |d| format!("the edition of {d}"));
            self.refuse(
                field,
                format!("The entry {id} is no longer on the list: {day} does not have it."),
                "Leave it out. What a list said once is no measure in force.",
            );
        }
        if self.p.instrument != Instrument::Sanction {
            self.refuse(
                field,
                format!("A name on a list says nothing about a measure of the kind {}.", self.p.instrument.as_str()),
                "Cite the notice that lays it down, or take the instrument sanction.",
            );
            return Ok(());
        }
        if self.p.source_country.to_string() != issuer {
            self.refuse(
                "source_country",
                format!("The list {} is kept by {issuer}, and not by {}.", registry.as_str(), self.p.source_country),
                format!("Write {issuer} as source_country."),
            );
        }
        let there = match self.p.target_country {
            Party::Country(c) => e.countries.contains(&c),
            Party::Eu => false,
        };
        if !there {
            let shown: Vec<&str> = e.countries.iter().map(|c| c.iso3()).collect();
            let shown = if shown.is_empty() { "no country".to_string() } else { shown.join(", ") };
            self.refuse(
                "target_country",
                format!(
                    "The entry {id} does not name {}. Its addresses, nationalities and flags name {shown}.",
                    self.p.target_country
                ),
                "Take a country that the entry names. A list names countries and never the European Union as a whole.",
            );
        }
        // The report names countries and goods. Whoever wants the name of a person can look the entry up.
        let who = match e.kind {
            EntryKind::Person => "a person, whose name is not repeated here".to_string(),
            _ => e.title().to_string(),
        };
        self.checks.push(Check {
            claim: format!("evidence: {} entry {id}", registry.as_str()),
            words: format!("{who} ({})", e.programmes.join(", ")),
            place: format!("the edition {edition}"),
        });
        if !only {
            return Ok(());
        }
        if self.p.magnitude != Magnitude::NotStated {
            self.refuse(
                "magnitude",
                "The list forbids dealings with this name. It does not say how much of the trade between the two countries that is.",
                "Write not_stated.",
            );
        }
        match e.listed_on {
            Maybe::Known(d) if d == self.day => self.checks.push(Check {
                claim: format!("timestamp_utc: {d}"),
                words: format!("listed on {d}"),
                place: format!("the entry {id} of the edition {edition}"),
            }),
            Maybe::Known(d) => self.refuse(
                "timestamp_utc",
                format!("The entry {id} was listed on {d}, and not on {}.", self.day),
                format!("Write {d}T00:00:00Z."),
            ),
            Maybe::Unknown(_) => match list.published.known() {
                Some(p) if *p < self.day => self.refuse(
                    "timestamp_utc",
                    format!("The entry was already on the list on {p}, so the measure did not begin on {}.", self.day),
                    if issuer == "USA" {
                        "Take the day on which it was listed. OFAC tells it in its press releases, and in the Federal Register."
                    } else {
                        "Take the day on which it was listed. The legal act that the entry names tells it."
                    },
                ),
                _ => self.conditions.push(format!(
                    "This holds only if the entry {id} of the list {} has been there since {}. The list does not say since when, so \
                     nobody has checked it.",
                    registry.as_str(),
                    self.day
                )),
            },
        }
        self.conditions.push(format!(
            "The list {} names somebody in {} and no goods. That these goods are touched is an assumption of whoever has proposed \
             the shock.",
            registry.as_str(),
            self.p.target_country.name()
        ));
        self.note("A name on a list forbids dealings with this name, and often with firms that it owns. It is no ban on trade with the country.".into());
        self.goods = Goods::Assumed;
        self.confidence = self.confidence.min(confidence::NAME_ON_A_LIST);
        self.published.extend(list.published.known());
        Ok(())
    }

    /// The codes have to be those of the edition in which the notice was printed.
    fn edition(&mut self) {
        let printed = match self.published.iter().min() {
            Some(d) => HsRevision::in_tariff_of(self.p.source_country, *d),
            None => return,
        };
        let claimed = self.p.revision();
        if claimed != printed && self.goods != Goods::Assumed {
            self.refuse(
                "hs_revision",
                format!("The notice came out when the edition {printed} of the codes was in force, and the shock means {claimed}."),
                format!("Write {printed} as hs_revision, and take the codes as they stand in the notice."),
            );
            return;
        }
        if Hs6::all(claimed).is_none() {
            return;
        }
        let unknown: Vec<Hs6> = self.p.hs_codes.iter().copied().filter(|c| c.goods(claimed).is_none()).collect();
        if !unknown.is_empty() {
            let shown: Vec<&str> = unknown.iter().take(12).map(Hs6::as_str).collect();
            let more = unknown.len().saturating_sub(12);
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            self.refuse(
                "hs_codes",
                format!("The edition {claimed} has no such code: {}{more}.", shown.join(", ")),
                "Take codes of that edition.",
            );
        }
    }

    fn verdict(self) -> Verdict {
        let refused = !self.refused.is_empty();
        let mut notes = self.notes;
        let midnight = self.day.at(0, 0, 0, 0);
        let midnight = dragonfly_core::jiff::tz::Offset::UTC.to_timestamp(midnight).unwrap_or(self.p.timestamp_utc);
        if !refused && midnight != self.p.timestamp_utc {
            notes.push("Documents name days and no hours, so the shock is kept with midnight.".into());
        }
        let open = self.goods == Goods::All || self.countries == Countries::All;
        Verdict {
            outcome: match (refused, open) {
                (true, _) => Outcome::Refused,
                (false, true) => Outcome::VerifiedWithOpenExceptions,
                (false, false) => Outcome::Verified,
            },
            shock_id: self.p.shock_id.clone(),
            shock: (!refused).then(|| PolicyShock {
                timestamp_utc: midnight,
                confidence: self.confidence,
                conditions: self.conditions,
                ..self.p.clone()
            }),
            goods: (!refused).then_some(self.goods),
            countries: (!refused).then_some(self.countries),
            published: match self.published.iter().min() {
                Some(d) => Maybe::Known(*d),
                None => Maybe::unknown("no document of the evidence says when it came out"),
            },
            refused: unique(self.refused),
            checks: self.checks,
            notes,
        }
    }
}

fn unique(all: Vec<Refusal>) -> Vec<Refusal> {
    let mut seen = BTreeSet::new();
    all.into_iter().filter(|r| seen.insert((r.field.clone(), r.reason.clone()))).collect()
}

fn short(text: &str) -> String {
    text.chars().take(60).collect()
}

#[cfg(test)]
mod tests;
