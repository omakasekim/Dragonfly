//! Whether a notice bears out what somebody says of it: this act of this country against that one, for these goods, this
//! high, from this day.
//!
//! Nothing here is guessed. What the notice does not say in words that [`super::phrases`] knows, or does not tie together in
//! print, is refused with the reason, and the reason says what to do.

mod offers;
use offers::{codes_of, edition};

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::LazyLock;

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{Date, Hs6, Party, Registry};
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::codes::Cover;
use super::elsewhere::{self, Stance};
use super::measures::{Entry, Reading};
use super::phrases::{Act, Rate, Says, Whose};
pub(crate) use offers::{Offer, Wanted, offers};

use super::text::{Kind, Low, Place, Text, clean, is_invisible};
use super::{How, Later, Notice};
use crate::countries::{self, Who};

/// Why something is not accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Refusal {
    /// The field of the shock that it is about.
    pub field: String,
    pub reason: String,
    /// What would help.
    pub to_do: String,
}

/// Something that the program has found again, so that a person can look it up.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    /// The field of the shock, and what it says.
    pub claim: String,
    /// The words of the document that bear it out.
    pub words: String,
    /// Where they stand.
    pub place: String,
}

/// What somebody says that a notice lays down.
#[derive(Clone, Debug)]
pub(crate) struct Claim<'a> {
    pub source: Party,
    pub target: Party,
    /// What the instrument can be in a notice.
    pub acts: Vec<Act>,
    pub codes: &'a [Hs6],
    /// The duty on top of what was there before, in percent, if the claim gives one.
    pub duty: Option<f64>,
    pub day: Date,
    /// The quotes, each with the name of its field.
    pub quotes: Vec<(String, &'a str)>,
    /// Whether "all products of" and "all countries" are taken.
    pub blanket: bool,
}

/// What came of looking.
#[derive(Clone, Debug, Default)]
pub(crate) struct Finding {
    pub refused: Vec<Refusal>,
    pub checks: Vec<Check>,
    pub conditions: Vec<String>,
    pub notes: Vec<String>,
    /// The notice says "all products" and does not name some of the codes.
    pub all_goods: bool,
    pub all_countries: bool,
    /// Codes of which the notice names only some of the goods.
    pub in_part: Vec<Hs6>,
    /// What it lays down is a ban.
    pub forbids: bool,
    /// The codes that a reason is about, where a reason is about some of them only.
    pub bad: BTreeSet<Hs6>,
    /// The numbers of later documents that would have to be read first.
    pub wanted: Vec<String>,
}

/// A notice comes out some days after what it lays down has begun: seven at most among the real ones of the trial.
const MOST_DAYS_LATE: i32 = 31;
/// Shorter quotes stand in too many places to prove anything.
const MIN_QUOTE_WORDS: usize = 5;
/// Nobody could follow the weighing of more of them. The most in a real notice of the trial are 29.
const MOST_PLACES: usize = 300;
/// The program reads the whole sentence, but somebody who reads only the quote could not see the measure in it.
const LEFT_OUT: &str = "The quote leaves out the words that lay the measure down.";
/// More exceptions in words nobody would read, and then nobody knows on what the result depends.
const MAX_EXCEPTIONS: usize = 30;
const MAX_EXCEPTION_BYTES: usize = 16_000;
/// So many codes are shown one by one.
const SHOWN: usize = 12;

/// Everything that a list, or a sentence about all goods, says about the measure, whichever code it is.
#[derive(Debug, Default)]
struct Judged {
    /// The sentences of the right kind, the nearest first.
    laying: Vec<usize>,
    /// Whether a quote shows the words of one of them that lay the measure down.
    touched: bool,
    /// The sentence that names the country, or all of them.
    country: Option<usize>,
    all: Option<usize>,
    /// Who is named instead.
    others: Vec<Who>,
    rates: Vec<(Rate, usize)>,
    begins: Vec<(Date, usize)>,
    ends: Vec<(Date, usize)>,
    /// The headings of chapter 99 that it hangs on, and those that it excepts.
    headings: BTreeSet<String>,
    /// The notes of chapter 99 that it stands in or names.
    notes: BTreeSet<String>,
    /// All sentences that belong to it.
    chain: Vec<usize>,
    /// Those that are about other goods by name, in their order.
    apart: Rc<[usize]>,
}

pub(crate) struct Court<'a> {
    n: &'a Notice,
    r: &'a Reading,
    c: &'a Claim<'a>,
    /// The sentences that the quotes touch, and the blocks.
    touched: Vec<usize>,
    /// Those of them of which the quotes show the words that lay something down.
    shown: Vec<usize>,
    blocks: BTreeSet<usize>,
    /// The measures by their list and by what is about other goods.
    lists: HashMap<(usize, Rc<[usize]>), Rc<Judged>>,
    out: Finding,
    /// Reasons that hold for several codes: field, reason, what to do.
    codes: BTreeMap<(&'static str, String, String), Vec<Hs6>>,
    /// Sentences that something was taken from.
    used: BTreeSet<usize>,
    used_blocks: BTreeSet<usize>,
}

/// How a code came to be accepted.
struct Support<'a> {
    hs: Hs6,
    judged: Rc<Judged>,
    entry: Option<&'a Entry>,
    cover: Cover,
}

/// The measures that the codes hang on, each of them once.
fn measures(supports: &[Support]) -> Vec<Rc<Judged>> {
    let mut out: Vec<Rc<Judged>> = Vec::new();
    for s in supports.iter().filter(|s| s.judged.touched) {
        if !out.iter().any(|j| Rc::ptr_eq(j, &s.judged)) {
            out.push(s.judged.clone());
        }
    }
    out
}

fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let cut: String = text.chars().take(most).collect();
    // Not in the middle of a word, and never in the middle of a number.
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{} ...", &cut[..end])
}

fn percent(v: f64) -> String {
    format!("{v} percent")
}

/// The first codes, each of them once.
fn some(all: &[Hs6]) -> String {
    let all: BTreeSet<&Hs6> = all.iter().collect();
    let first: Vec<&str> = all.iter().take(SHOWN).map(|h| h.as_str()).collect();
    match all.len().saturating_sub(SHOWN) {
        0 => first.join(", "),
        n => format!("{} and {n} more", first.join(", ")),
    }
}

fn names(all: &[Who]) -> String {
    let mut out: Vec<String> = all.iter().take(6).map(|w| w.to_string()).collect();
    if all.len() > 6 {
        out.push(format!("{} more", all.len() - 6));
    }
    out.join(", ")
}

fn days(all: &[Date]) -> String {
    all.iter().map(Date::to_string).collect::<Vec<_>>().join(", ")
}

/// Whether a country, or a group that it belongs to, is meant. For the Union each member counts.
fn concerns(who: Who, p: Party, day: Date) -> bool {
    match p {
        Party::Country(c) => who.has(c, day),
        Party::Eu => p.members(day).iter().any(|m| who.has(*m, day)),
    }
}

/// A notice together with what this program reads in it.
pub(crate) struct Read {
    pub notice: Notice,
    pub reading: Reading,
}

impl Read {
    pub fn new(notice: Notice) -> Read {
        Read { reading: Reading::of(&notice.text), notice }
    }
}

/// Gives a later document by its number, if it has been fetched.
pub(crate) type Look<'l> = dyn Fn(&str) -> Option<Rc<Read>> + 'l;

/// Whether the notice bears the claim out.
pub(crate) fn examine(of: &Read, c: &Claim, look: &Look) -> Finding {
    let mut court = Court::new(&of.notice, &of.reading, c);
    court.later(look);
    court.run();
    court.out
}

/// The same with help for whoever has quoted the wrong words. That costs time, so it is not for trying many claims.
pub(crate) fn examine_and_help(of: &Read, c: &Claim, look: &Look) -> Finding {
    let mut court = Court::new(&of.notice, &of.reading, c);
    court.later(look);
    court.run();
    if court.out.refused.is_empty() {
        court.only_a_part();
    } else if let Some(better) = court.better_quote() {
        let first = court.out.refused.iter_mut().find(|f| f.field.ends_with("quote"));
        if let Some(f) = first {
            f.to_do = format!("Quote the sentence that bears this claim out: “{better}”");
        }
    }
    court.out
}

impl<'a> Court<'a> {
    fn new(n: &'a Notice, r: &'a Reading, c: &'a Claim<'a>) -> Court<'a> {
        Court {
            n,
            r,
            c,
            touched: Vec::new(),
            shown: Vec::new(),
            blocks: BTreeSet::new(),
            lists: HashMap::new(),
            out: Finding::default(),
            codes: BTreeMap::new(),
            used: BTreeSet::new(),
            used_blocks: BTreeSet::new(),
        }
    }

    fn text(&self) -> &'a Text {
        &self.n.text
    }

    fn refuse(&mut self, field: &str, reason: impl Into<String>, to_do: impl Into<String>) {
        let r = Refusal { field: field.into(), reason: reason.into(), to_do: to_do.into() };
        if !self.out.refused.contains(&r) {
            self.out.refused.push(r);
        }
    }

    fn check(&mut self, claim: impl Into<String>, words: &str, place: String) {
        self.out.checks.push(Check { claim: claim.into(), words: words.to_string(), place });
    }

    fn sentence(&self, i: usize) -> &'a str {
        let s = &self.r.statements[i];
        &self.text().blocks[s.block].text[s.at.clone()]
    }

    /// The part and the headings above a block.
    fn place(&self, block: usize) -> String {
        let t = self.text();
        let mut out: Vec<String> = t.headings(block).into_iter().map(|h| short(h, 90)).collect();
        if let Some(p) = t.parts.iter().rfind(|p| p.blocks.contains(&block)) {
            let name = p.name.to_string();
            if !out.iter().any(|h| h.to_lowercase().starts_with(&name.to_lowercase())) {
                out.push(name);
            }
        }
        if out.is_empty() { "in the text of the notice".into() } else { out.join(" > ") }
    }

    fn run(&mut self) {
        self.document();
        self.quotes();
        if !self.shown.iter().any(|i| self.lays(*i)) {
            self.nothing_laid_down();
            return;
        }
        let mut supports = Vec::new();
        for hs in self.c.codes {
            supports.extend(self.support(*hs));
        }
        self.say_codes();
        if supports.is_empty() {
            return;
        }
        let supports = self.by_country(supports);
        let supports = self.by_day(supports);
        self.by_rate(&supports);
        self.exceptions(&supports);
        self.said_elsewhere(&supports);
        self.pictures(&supports);
        self.goods(&supports);
        self.idle_quotes();
    }

    /// What can be said before a word of the text is read.
    fn document(&mut self) {
        let a = &self.n.about;
        let us = a.registry == Registry::FederalRegister;
        let issuer = a.issuer();
        if self.c.source != issuer {
            let hint = if !us && Party::Eu.members(self.c.day).iter().any(|m| Party::Country(*m) == self.c.source) {
                "An act of the European Union is taken by the Union and not by a member: write EU as source_country."
            } else {
                "Write that as source_country, or cite the journal of the country that has taken the measure."
            };
            let journal = if us { "Federal Register" } else { "Official Journal of the European Union" };
            self.refuse(
                "source_country",
                format!("The {journal} publishes measures of {issuer}, not of {}.", self.c.source),
                hint,
            );
        }
        let correction = (us && a.number.starts_with('C')) || a.number.contains("R(");
        if a.kind.eq_ignore_ascii_case("proposed rule") || (!us && !a.number.starts_with('3')) {
            self.refuse(
                "evidence",
                format!("{} is a {}: nothing in it is in force.", a.number, a.kind),
                "Look for the final rule or notice, and take that. If there is none, there is no measure yet.",
            );
        } else if a.only_asks() {
            self.refuse(
                "evidence",
                format!("By its title {} only proposes or asks something: “{}”", a.number, short(&a.title, 300)),
                "Look for the notice that decides it. If there is none, there is no measure yet.",
            );
        } else if a.is_an_end() {
            self.refuse(
                "evidence",
                format!("By its title {} suspends or ends a measure: “{}”", a.number, short(&a.title, 300)),
                "What was in force on the day cannot be said from this notice alone. Cite the one that sets the duty in force.",
            );
        } else if correction {
            self.refuse(
                "evidence",
                format!("{} only corrects another notice.", a.number),
                "Cite the notice that it corrects, and mind the correction.",
            );
        }
        if let Some(i) = self.r.undone_on(self.c.day) {
            let words = short(self.sentence(i), 500);
            self.refuse(
                "evidence",
                format!("The notice itself suspends or ends a measure: “{words}”"),
                "What was in force on the day cannot be said from this notice alone. Cite the one that sets the duty in force.",
            );
        }
    }

    /// What came after the notice.
    fn later(&mut self, look: &Look) {
        let day = self.c.day;
        let name = |l: &Later| {
            let number = l.number.as_ref().map_or(String::new(), |n| format!(", {n}"));
            let when = l.day().map_or("without a date".to_string(), |d| format!("of {d}"));
            let title = if l.name.is_empty() { String::new() } else { format!(" ({})", short(&l.name, 160)) };
            format!("{} {when}{number}{title}", l.kind)
        };
        let mut unread = Vec::new();
        let mut after = Vec::new();
        let mut apart: Vec<String> = Vec::new();
        for l in &self.n.later {
            // A termination often says that it holds from a day before it was printed.
            let begun = matches!(l.how, How::Ends | How::Suspends) && l.begins.iter().any(|b| *b <= day);
            let before = l.day().is_none_or(|d| d <= day) || begun;
            let president = ["Executive Order", "Proclamation", "Presidential"].iter().any(|k| l.kind.contains(k));
            match (before, l.how) {
                (true, How::Names) if !president => unread.push(l),
                (true, How::Amends | How::Corrects) if !president => {
                    if self.amended(l, &name(l), look) {
                        apart.push(name(l));
                    }
                }
                (true, how) => self.refuse(
                    "timestamp_utc",
                    format!(
                        "On or before {day} another document {} this one: {}. What this notice says may never have come into force \
                         like this.",
                        if how == How::Names { "that names it was signed, and may have changed" } else { how.as_str() },
                        name(l)
                    ),
                    "Read that document with verify_policy_registry, and cite it instead if it lays the measure down.",
                ),
                (false, How::Names) => {}
                (false, _) => after.push(l),
            }
        }
        if !apart.is_empty() {
            let (what, names, one) = match apart.len() {
                1 => ("a later document leaves", "names", "It amends"),
                _ => ("later documents leave", "name", "They amend"),
            };
            let it = if apart.len() == 1 { "it" } else { "they" };
            self.out.conditions.push(format!(
                "This holds only if {what} these goods alone. {one} the notice before {day}, and {it} {names} neither their codes nor \
                 the heading of the tariff under which the duty is taken: {}.",
                apart.join("; ")
            ));
        }
        if !unread.is_empty() {
            self.out.notes.push(format!(
                "{} other documents up to {day} name this notice, and this program has not read what for. The first one: {}.",
                unread.len(),
                name(unread[0])
            ));
        }
        if !after.is_empty() {
            let first: Vec<String> =
                after.iter().take(3).map(|l| format!("{} it: {}", l.how.as_str(), name(l))).collect();
            let more = if after.len() > 3 { format!("; and {} more", after.len() - 3) } else { String::new() };
            self.out.notes.push(format!("What came after {day} and changes this notice: {}{more}.", first.join("; ")));
        }
        if self.n.later_left > 0 {
            self.out.notes.push(format!(
                "The journal has {} more documents that name this notice than were asked for.",
                self.n.later_left
            ));
        }
        self.out.notes.push(format!(
            "Checked is what this notice says on its date, not whether it still applies. The journal was asked on {} which later \
             documents name it; courts and announcements outside of it are not looked at.",
            dragonfly_core::day(self.n.asked.fetched_at)
        ));
    }

    /// A later notice that changes this one before the day. If it has been fetched it is read, and what it does not name it
    /// most likely leaves alone; but that stays a condition. Whether it is one.
    fn amended(&mut self, l: &Later, name: &str, look: &Look) -> bool {
        let day = self.c.day;
        let begin = format!("On or before {day} another document {} this one: {name}.", l.how.as_str());
        let Some(number) = &l.number else {
            self.refuse("timestamp_utc", begin, "The journal gives no number for it, so this program cannot read it.");
            return false;
        };
        if super::number(self.n.about.registry, number).is_none() {
            let to_do = "This program reads acts and notices and no other documents, such as judgments. Somebody has to look at it.";
            self.refuse("timestamp_utc", begin, to_do);
            return false;
        }
        let Some(there) = look(number) else {
            self.out.wanted.push(number.clone());
            self.refuse(
                "timestamp_utc",
                format!("{begin} This program has not read what it changes."),
                format!("Call verify_policy_registry with {number}, and then propose the shock again."),
            );
            return false;
        };
        let (n, r) = (&there.notice, &there.reading);
        let touches = if n.text.pictures() > 0 {
            Some("some of its pages are printed as pictures, which no program can read".to_string())
        } else if let Some(i) = r.undone_on(day) {
            let s = &r.statements[i];
            Some(format!("it suspends or ends a measure: “{}”", short(&n.text.blocks[s.block].text[s.at.clone()], 300)))
        } else {
            let own: BTreeSet<&str> = self.headings_quoted();
            let mut headings =
                r.statements.iter().flat_map(|s| s.s.headings.iter().map(move |h| (h.code.digits(), s.block)));
            headings.find(|(h, _)| own.contains(h)).map(|(h, b)| {
                format!(
                    "it speaks of heading {h}, under which the duty is taken: “{}”",
                    short(&n.text.blocks[b].text, 300)
                )
            })
        };
        let mut speaks_of: BTreeMap<usize, Vec<Hs6>> = BTreeMap::new();
        for hs in self.c.codes.iter().filter(|_| touches.is_none()) {
            if let Some(b) = r.mentions_of(*hs).first() {
                speaks_of.entry(*b).or_default().push(*hs);
            }
        }
        let cite = format!("Cite {number} instead if it lays the measure down.");
        if let Some(why) = &touches {
            self.refuse("timestamp_utc", format!("{begin} It cannot be left aside, because {why}"), cite.clone());
        }
        // What it says about some goods leaves the others alone.
        for (b, codes) in speaks_of {
            let words = short(&n.text.blocks[b].text, 300);
            self.out.bad.extend(&codes);
            self.refuse(
                "timestamp_utc",
                format!("{}: {begin} It cannot be left aside, because it speaks of them: “{words}”", some(&codes)),
                format!("{cite} Otherwise leave these codes out."),
            );
        }
        touches.is_none()
    }

    /// The headings of chapter 99 in the quoted sentences and in those that they go on from.
    fn headings_quoted(&self) -> BTreeSet<&'a str> {
        let mut touched = Vec::new();
        for (_, words) in &self.c.quotes {
            let mut one = Court::new(self.n, self.r, self.c);
            self.text().find(words).iter().for_each(|p| one.touch(p));
            touched.extend(one.touched);
        }
        let of = |i: &usize| self.r.statements[*i].s.headings.iter().map(|h| h.code.digits());
        touched.iter().flat_map(of).filter(|h| h.len() > 4).collect()
    }

    /// Finds the quotes in the text, and the sentences that they touch.
    fn quotes(&mut self) {
        for (field, words) in &self.c.quotes {
            if words.split_whitespace().count() < MIN_QUOTE_WORDS {
                self.refuse(
                    field,
                    format!("“{words}” is too short: such words stand in many places and prove nothing."),
                    "Quote the whole sentence that lays the measure down.",
                );
                continue;
            }
            let places = self.text().find(words);
            if places.is_empty() {
                self.not_there(field, words);
                continue;
            }
            for p in &places {
                self.touch(p);
            }
            if let Some(i) = self.only_an_exception(words) {
                let whole = short(self.sentence(i), 500);
                self.refuse(
                    field,
                    "The quoted words are an exception that the notice makes, and not the measure.",
                    format!("Quote the words that lay the measure down: “{whole}”"),
                );
            }
        }
        self.touched.sort_unstable();
        self.touched.dedup();
    }

    /// Whether everything that is quoted stands inside of an exception of the sentence that it is taken from.
    fn only_an_exception(&self, words: &str) -> Option<usize> {
        let words = clean(words);
        let inside = |i: &usize| self.r.statements[*i].s.exceptions.iter().any(|e| clean(e).contains(&words));
        self.touched.iter().copied().find(|i| self.lays(*i) && inside(i))
    }

    fn touch(&mut self, p: &Place) {
        self.blocks.extend(p.first..=p.last);
        for (i, s) in self.r.statements.iter().enumerate() {
            let covers = |from: usize, to: usize| {
                (p.first..=p.last).contains(&s.block)
                    && (s.block != p.first || to > p.from)
                    && (s.block != p.last || from < p.to)
            };
            if covers(s.at.start, s.at.end) {
                self.touched.push(i);
                // An item of a list and a line of the tariff have no such words of their own.
                let words = &s.s.laying;
                if words.is_empty() || covers(s.at.start + words.start, s.at.start + words.end) {
                    self.shown.push(i);
                }
            }
        }
    }

    fn not_there(&mut self, field: &str, words: &str) {
        if words.chars().any(is_invisible) {
            self.refuse(
                field,
                "The quote has signs in it that nobody can see.",
                "Copy the words from the text that verify_policy_registry gives.",
            );
            return;
        }
        let whole_words = || {
            let all: Vec<&str> = words.split_whitespace().collect();
            let inner = all.get(1..all.len() - 1).unwrap_or_default().join(" ");
            inner.len() > 20 && !self.text().find(&inner).is_empty()
        };
        match self.text().nearly(words) {
            _ if whole_words() => self.refuse(
                field,
                "The first or the last word of the quote is not the one that stands there, or only a part of it.",
                "Quote whole words, up to the end of the sentence.",
            ),
            Some(real) => {
                let odd: Vec<String> = words
                    .chars()
                    .filter(|c| !c.is_ascii() && !real.contains(*c))
                    .take(5)
                    .map(|c| format!("U+{:04X}", c as u32))
                    .collect();
                let odd = if odd.is_empty() { String::new() } else { format!(" It has {} instead.", odd.join(", ")) };
                self.refuse(
                    field,
                    format!("The quote differs from the notice in signs, capitals or look-alike letters.{odd}"),
                    format!("Quote it as it stands there: “{}”", short(&real, 600)),
                );
            }
            None => self.refuse(
                field,
                format!("These words do not stand in {}: “{}”", self.n.about.number, short(words, 300)),
                "Quote words of this very document, without leaving anything out, or cite the document that they come from.",
            ),
        }
    }

    /// Whether a sentence lays down what the claim says that it does.
    fn lays(&self, i: usize) -> bool {
        self.r.statements[i].s.says.act().is_some_and(|a| self.c.acts.contains(&a))
    }

    /// The quotes stand in the notice and lay nothing down, or something else.
    fn nothing_laid_down(&mut self) {
        let fields: Vec<String> = self.c.quotes.iter().map(|q| q.0.clone()).collect();
        let field = fields.first().cloned().unwrap_or_else(|| "evidence".into());
        if self.out.refused.iter().any(|r| r.field.ends_with("quote")) {
            return;
        }
        let to_do = "Quote the sentence with which the notice itself lays the measure down. If there is none, there is no \
                     measure in it.";
        let mut said = false;
        for i in self.touched.clone() {
            let s = &self.r.statements[i];
            let words = short(self.sentence(i), 400);
            let binding = self.text().blocks[s.block].binding;
            let reason = match s.s.says {
                Says::LaysDown(_) if self.lays(i) => {
                    said = true;
                    self.refuse(&field, LEFT_OUT, format!("Quote the whole sentence: “{words}”"));
                    continue;
                }
                Says::LaysDown(act) => {
                    said = true;
                    self.refuse(
                        "instrument",
                        format!("The quoted sentence lays down {}: “{words}”", act.words()),
                        "Take the instrument and the direction that fit it: tariff for a duty on imports, export_control for a \
                         licence or a ban on exports, sanction with direction imports for a ban on imports.",
                    );
                    continue;
                }
                Says::Excepts => "takes something out of a measure",
                Says::Deletes => "deletes something from a list",
                Says::TakesBack => "suspends, ends or lowers something",
                Says::Proposes => "only proposes something, makes it depend on something, or tells what others say",
                Says::Reports => "tells what was before or what somebody has said",
                Says::Denies => "says “not” in a way that this program does not understand",
                Says::Nothing if !binding => "is one of the reasons or footnotes, which bind nobody",
                Says::Nothing => continue,
            };
            said = true;
            let because = if s.s.word.is_empty() { String::new() } else { format!(" (because of “{}”)", s.s.word) };
            self.refuse(&field, format!("The quoted sentence {reason}{because}: “{words}”"), to_do);
        }
        if !said {
            self.refuse(
                &field,
                "The quoted words stand in the notice, but they lay no duty, ban or licence down that this program recognises.",
                to_do,
            );
        }
    }

    /// Everything about a list or a sentence that does not depend on the code.
    fn judge(&self, near: &[usize], linked: &[usize], apart: &Rc<[usize]>) -> Judged {
        let r = self.r;
        let mut chain: Vec<usize> = Vec::new();
        let mut seen: HashSet<usize> = apart.iter().copied().collect();
        let mut add = |i: usize, chain: &mut Vec<usize>| {
            if seen.insert(i) {
                chain.push(i);
            }
        };
        for i in near {
            add(*i, &mut chain);
        }
        for i in near {
            r.statements[*i].above.iter().for_each(|a| add(*a, &mut chain));
        }
        // "(a) for goods of heading 8542: (i) 10 percent from July 1, 2025". Only if the sentence names the goods itself: under
        // one that introduces a list of goods the others are no part of what is said about this one.
        if let Some(i) = near.first().filter(|i| !r.statements[**i].s.codes.is_empty()) {
            r.below(*i).iter().for_each(|b| add(*b, &mut chain));
        }
        let nearest = chain.len();
        let far: Vec<usize> = linked.iter().copied().chain(r.kin(&chain)).collect();
        for i in far {
            add(i, &mut chain);
            r.statements[i].above.iter().for_each(|a| add(*a, &mut chain));
        }
        let mut out = Judged { apart: apart.clone(), ..Judged::default() };
        let near: HashSet<usize> = chain[..nearest].iter().copied().collect();
        for (at, i) in chain.iter().enumerate() {
            let s = &r.statements[*i];
            let binding = self.text().blocks[s.block].binding && s.aside.is_none();
            let has = s.s.whose.has(self.c.target);
            let lays = self.lays(*i);
            if lays {
                out.laying.push(*i);
                out.touched |= self.shown.contains(i);
                match (&s.s.whose, has) {
                    (Whose::All, _) => out.all = out.all.or(Some(*i)),
                    (_, Some(true)) => out.country = out.country.or(Some(*i)),
                    (Whose::Named(all), _) => {
                        out.others.extend(all.iter().filter(|w| !out.others.contains(w)).copied().collect::<Vec<_>>())
                    }
                    _ => {}
                }
            }
            // A sentence about other countries alone says nothing about this one.
            if has != Some(false) && binding {
                if lays && s.s.rate != Rate::NotStated {
                    out.rates.push((s.s.rate.clone(), *i));
                }
                if lays || s.s.says == Says::Nothing && self.has_its_day(*i) {
                    // What the list itself says about the day comes before what is said elsewhere.
                    let settled = at >= nearest && out.begins.iter().any(|(_, b)| near.contains(b));
                    if !settled {
                        out.begins.extend(s.s.begins.iter().map(|d| (*d, *i)));
                    }
                    out.ends.extend(s.s.ends.iter().map(|d| (*d, *i)));
                }
            }
            for h in s.s.headings.iter().chain(&s.s.excepted_headings).filter(|h| h.to.is_none()) {
                out.headings.insert(h.code.digits().to_string());
            }
            out.notes.extend(notes_of_chapter_99(self.sentence(*i)));
        }
        out.chain = chain;
        out
    }

    /// Whether the days in a sentence that lays nothing down can be those of a measure: it introduces it, or says from when
    /// something applies.
    fn has_its_day(&self, i: usize) -> bool {
        let s = &self.r.statements[i];
        s.introduces || s.row || s.s.takes_effect
    }

    fn judge_list(&mut self, list: usize, apart: &Rc<[usize]>) -> Rc<Judged> {
        let key = (list, apart.clone());
        if let Some(j) = self.lists.get(&key) {
            return j.clone();
        }
        let l = &self.r.lists[list];
        let j = Rc::new(self.judge(&l.direct, &l.linked, apart));
        self.lists.insert(key, j.clone());
        j
    }

    fn code(&mut self, hs: Hs6, reason: impl Into<String>, to_do: impl Into<String>) {
        self.out.bad.insert(hs);
        self.codes.entry(("hs_codes", reason.into(), to_do.into())).or_default().push(hs);
    }

    fn say_codes(&mut self) {
        for ((field, reason, to_do), codes) in std::mem::take(&mut self.codes) {
            self.refuse(field, format!("{}: {reason}", some(&codes)), to_do);
        }
    }

    /// Whether the notice puts a code under a measure that a quote touches.
    fn support(&mut self, hs: Hs6) -> Vec<Support<'a>> {
        let r = self.r;
        let entries = r.entries_of(hs);
        if entries.len() > MOST_PLACES {
            self.code(
                hs,
                format!("The notice names it in more than {MOST_PLACES} places, and this program does not weigh so many against each other."),
                "Leave it out, or let somebody read the notice.",
            );
            return Vec::new();
        }
        let apart: Rc<[usize]> = r.apart(hs).into();
        let mut good = Vec::new();
        for e in entries.iter().copied().filter(|e| r.lists[e.list].spoilt.is_none()) {
            let Some(cover) = e.cover(hs) else { continue };
            let judged = self.judge_list(e.list, &apart);
            if !judged.laying.is_empty() {
                good.push(Support { hs, judged, entry: Some(e), cover });
            }
        }
        if good.iter().any(|s| s.judged.touched) {
            return good;
        }
        if let Some(s) = good.first() {
            let i = s.judged.laying[0];
            let words = short(self.sentence(i), 500);
            let why = if s.judged.laying.iter().any(|i| self.touched.contains(i)) {
                LEFT_OUT
            } else {
                "The notice lists it, but under another sentence than the quoted one."
            };
            self.code(hs, why, format!("Quote the sentence that the list hangs on: “{words}”"));
            return Vec::new();
        }
        let mut all_goods: Vec<usize> =
            self.shown.iter().copied().filter(|i| self.lays(*i) && r.statements[*i].s.all_goods).collect();
        // Of several sentences about all goods those that name this country count.
        let names_it = |i: &usize| {
            let whose = &r.statements[*i].s.whose;
            *whose != Whose::All && whose.has(self.c.target) == Some(true)
        };
        if all_goods.iter().any(names_it) {
            all_goods.retain(names_it);
        }
        if !all_goods.is_empty() {
            return self.blanket(hs, &all_goods, &entries).into_iter().collect();
        }
        if let Some(e) = entries.iter().find(|e| e.takes_out(hs) == Some(Cover::Whole)) {
            let words = short(&self.text().blocks[e.block].text, 400);
            self.code(hs, format!("The notice takes goods out here: “{words}”"), "Leave it out.");
            return Vec::new();
        }
        if let Some(e) = entries.first() {
            let words = short(&self.text().blocks[e.block].text, 200);
            let (reason, to_do) = match &r.lists[e.list].spoilt {
                Some((says, why)) => (
                    format!("The notice names it only where it {} (“{}”).", spoils(*says), short(why, 300)),
                    "Leave it out: it is not one of the goods of the measure.".to_string(),
                ),
                None => (
                    format!(
                        "The notice names it ({}: “{words}”), but no sentence that this program understands ties that place to the \
                         measure.",
                        self.place(e.block)
                    ),
                    "Leave it out, or cite a notice that lists it under the measure.".to_string(),
                ),
            };
            self.code(hs, reason, to_do);
            return Vec::new();
        }
        self.not_listed(hs);
        Vec::new()
    }

    fn not_listed(&mut self, hs: Hs6) {
        let t = self.text();
        if let Some(b) = self.r.mentions_of(hs).first() {
            let words = short(&t.blocks[*b].text, 300);
            self.code(
                hs,
                format!("The notice names it only here, and not as goods of the measure: “{words}”"),
                "Leave it out, or cite a notice that lists it under the measure.",
            );
            return;
        }
        let more = self.where_else();
        self.code(
            hs,
            format!("The notice names neither the code nor its heading or chapter.{more}"),
            "Take codes that the notice names. verify_policy_registry shows them.",
        );
    }

    /// Where the goods of a notice can stand if they are not found.
    fn where_else(&self) -> String {
        let t = self.text();
        match t.pictures() {
            0 if self.r.lists.is_empty() && t.blocks.iter().any(|b| b.text.contains("ECCN")) => {
                " It names its goods by the numbers of the control list (ECCN), and no official table translates these into customs \
                 codes."
                    .to_string()
            }
            0 => String::new(),
            1 => " One page of the notice is printed as a picture, which no program can read; the list may stand there.".to_string(),
            n => format!(" {n} pages of the notice are printed as pictures, which no program can read; the list may stand there."),
        }
    }

    /// "All products of Tokelau": what the notice does not name anywhere falls under it.
    fn blanket(&mut self, hs: Hs6, sentences: &[usize], entries: &[&'a Entry]) -> Option<Support<'a>> {
        if !self.c.blanket {
            self.code(
                hs,
                "The notice speaks of all products and does not name it, and this program is set not to accept that.",
                "Take a notice that names the code.",
            );
            return None;
        }
        let r = self.r;
        let mut open = Vec::new();
        for b in r.mentions_of(hs) {
            let words = short(&self.text().blocks[b].text, 300);
            let here: Vec<&&Entry> = entries.iter().filter(|e| e.block == b).collect();
            let part = !here.is_empty()
                && here.iter().all(|e| {
                    let out = e.takes_out(hs).or_else(|| r.lists[e.list].spoilt.as_ref().and_then(|_| e.cover(hs)));
                    out == Some(Cover::Part)
                });
            if part && self.blocks.contains(&b) {
                self.used_blocks.insert(b);
                open.push(words);
            } else if part {
                self.code(
                    hs,
                    format!("The notice takes some of the goods under it out: “{words}”"),
                    "Quote that passage as a second piece of evidence, or leave the code out.",
                );
                return None;
            } else {
                self.code(
                    hs,
                    format!("The sentence about all products does not cover what the notice names elsewhere, and it names this: “{words}”"),
                    "Leave it out, or quote what the notice lays down for this code by name.",
                );
                return None;
            }
        }
        for words in open {
            let c = format!(
                "The notice takes some of the goods under {hs} out, so this holds only for the others: “{words}”"
            );
            if !self.out.conditions.contains(&c) {
                self.out.conditions.push(c);
            }
        }
        self.out.all_goods = true;
        let key: (usize, Rc<[usize]>) = (usize::MAX, [].into());
        let judged = match self.lists.get(&key) {
            Some(j) => j.clone(),
            None => {
                let j = Rc::new(self.judge(sentences, &[], &key.1));
                self.lists.insert(key, j.clone());
                j
            }
        };
        Some(Support { hs, judged, entry: None, cover: Cover::Whole })
    }

    /// Keeps what holds for the country.
    fn by_country(&mut self, all: Vec<Support<'a>>) -> Vec<Support<'a>> {
        let target = self.c.target;
        let mut said = false;
        let mut missing: BTreeMap<String, Vec<Hs6>> = BTreeMap::new();
        let mut everyone = None;
        let mut out = Vec::new();
        let supported: BTreeSet<Hs6> = all
            .iter()
            .filter(|s| s.judged.touched && (s.judged.country.is_some() || s.judged.all.is_some()))
            .map(|s| s.hs)
            .collect();
        for s in all {
            if let Some(i) = s.judged.country {
                if !said && s.judged.touched {
                    said = true;
                    let place = self.place(self.r.statements[i].block);
                    self.check(format!("target_country: {target}"), self.sentence(i), place);
                }
                out.push(s);
            } else if let Some(i) = s.judged.all {
                everyone = Some(i);
                out.push(s);
            } else if s.judged.touched && !supported.contains(&s.hs) {
                missing.entry(names(&s.judged.others)).or_default().push(s.hs);
            }
        }
        for (others, codes) in missing {
            let member = matches!(target, Party::Country(c) if Party::Eu.members(self.c.day).contains(&c));
            let (reason, to_do) = if others.is_empty() {
                (
                    "No sentence that belongs to the measure says for which country it holds.".to_string(),
                    "Quote a sentence that names the country, or cite a notice that does.",
                )
            } else if member && others.contains("European Union") {
                (
                    format!("The measure is on goods of {others}, and not on those of {target} alone."),
                    "Write EU as target_country: a measure against the Union is one shock, and not one for each member.",
                )
            } else {
                (
                    format!("The words that lay the measure down name {others}, and not {target}."),
                    "Take the country that they name.",
                )
            };
            self.out.bad.extend(&codes);
            self.refuse("target_country", format!("{}: {reason}", some(&codes)), to_do);
        }
        if let Some(i) = everyone {
            self.all_countries(i);
        }
        // A sentence that takes the country out again.
        let out_of: Vec<usize> = (0..self.r.statements.len())
            .filter(|i| {
                let s = &self.r.statements[*i];
                self.text().blocks[s.block].binding
                    && s.aside.is_none()
                    && s.s.out.iter().any(|w| match (w, target) {
                        (Who::Country(a), Party::Country(b)) => *a == b,
                        (w, p) => concerns(*w, p, self.c.day),
                    })
                    && out.iter().any(|o| self.relevant(&[*i], &o.judged))
            })
            .collect();
        if let Some(i) = out_of.first().filter(|_| !out.is_empty()) {
            let words = short(self.sentence(*i), 500);
            self.refuse(
                "target_country",
                format!("The notice takes {target} out: “{words}”"),
                "Take another country, or quote what the notice lays down for this one by name.",
            );
        }
        out
    }

    /// "All countries" holds only for those that the notice does not mention anywhere else.
    fn all_countries(&mut self, i: usize) {
        let target = self.c.target;
        if !self.c.blanket {
            self.refuse(
                "target_country",
                "The notice speaks of all countries and does not name this one, and this program is set not to accept that.",
                "Take a notice that names the country.",
            );
            return;
        }
        self.out.all_countries = true;
        let own = self.r.statements[i].block;
        for (n, b) in self.text().blocks.iter().enumerate() {
            let Some(m) = countries::mentions(&b.text).into_iter().find(|m| concerns(m.who, target, self.c.day)) else {
                continue;
            };
            let exceptions = &self.r.statements[i].s.exceptions;
            if n == own
                && !exceptions.iter().any(|e| e.contains(&b.text[m.at.clone()]))
                && self.sentence(i).len() < m.at.start
            {
                continue;
            }
            let from = b.text[..m.at.start].char_indices().rev().nth(120).map_or(0, |(i, _)| i);
            let words = short(&b.text[from..], 300);
            self.refuse(
                "target_country",
                format!(
                    "The sentence about all countries does not cover those that the notice speaks of elsewhere, and it speaks of {}: \
                     “{words}”",
                    m.who
                ),
                "Quote what the notice lays down for this country by name.",
            );
            return;
        }
        let place = self.place(own);
        self.check(format!("target_country: {target}, as one of all countries"), self.sentence(i), place);
    }

    /// Keeps what begins on the day.
    fn by_day(&mut self, all: Vec<Support<'a>>) -> Vec<Support<'a>> {
        let day = self.c.day;
        let mut found: Option<(usize, bool)> = None;
        let mut other: BTreeMap<Vec<Date>, Vec<Hs6>> = BTreeMap::new();
        let mut later: BTreeSet<Date> = BTreeSet::new();
        let mut out: Vec<Support> = Vec::new();
        for s in all {
            let begins = self.begins(&s);
            // Of several sentences with the day a quoted one shows it best.
            let mut on_the_day = begins.iter().filter(|(d, _)| *d == day);
            let quoted = on_the_day.clone().find(|(_, i)| self.touched.contains(i));
            match quoted.or_else(|| on_the_day.next()) {
                Some((_, i)) => {
                    if s.judged.touched {
                        found = found.or(Some((*i, true)));
                    }
                    out.push(s);
                }
                None if begins.is_empty() && self.n.about.begins.contains(&day) => {
                    found = found.or(Some((0, false)));
                    out.push(s);
                }
                None => {
                    let mut named: Vec<Date> = begins.iter().map(|b| b.0).collect();
                    if named.is_empty() {
                        named = self.n.about.begins.clone();
                    }
                    named.sort_unstable();
                    named.dedup();
                    later.extend(begins.iter().map(|b| b.0).filter(|d| *d > day));
                    other.entry(named).or_default().push(s.hs);
                }
            }
        }
        let came_out = self.n.about.published.known().copied();
        if let Some(d) = came_out.filter(|d| !out.is_empty() && day < d.saturating_sub(MOST_DAYS_LATE.days())) {
            self.out.bad.extend(out.iter().map(|s| s.hs));
            self.refuse(
                "timestamp_utc",
                format!(
                    "The notice came out on {d}, more than a month after {day}. What began so long before it was laid down by another \
                     document, and this one only repeats it or speaks of it."
                ),
                "Cite the notice of that time.",
            );
            return Vec::new();
        }
        let kept: BTreeSet<Hs6> = out.iter().filter(|s| s.judged.touched).map(|s| s.hs).collect();
        out.retain(|s| kept.contains(&s.hs));
        for (named, mut codes) in other {
            codes.retain(|c| !kept.contains(c));
            codes.dedup();
            if codes.is_empty() {
                continue;
            }
            let (reason, to_do) = if named.is_empty() {
                (
                    "Neither the notice nor the journal gives a day on which the measure begins.".to_string(),
                    "Quote the sentence of the notice that gives the day as a second piece of evidence.".to_string(),
                )
            } else {
                (
                    format!("The measure begins on {}, and not on {day}.", days(&named)),
                    format!("Write {} as timestamp_utc.", days(&named)),
                )
            };
            self.out.bad.extend(&codes);
            self.refuse("timestamp_utc", format!("{}: {reason}", some(&codes)), to_do);
        }
        if let Some(s) = out.iter().find(|s| s.judged.touched) {
            // "10 percent from July 1, 2025 until June 30, 2026" says nothing about the end of what begins later.
            let of_this = |i: usize| {
                let begins = &self.r.statements[i].s.begins;
                begins.is_empty() || begins.contains(&day)
            };
            let ends: BTreeSet<Date> =
                s.judged.ends.iter().filter(|(e, i)| *e > day && of_this(*i)).map(|e| e.0).collect();
            if !ends.is_empty() {
                let ends: Vec<Date> = ends.into_iter().collect();
                self.out.notes.push(format!("The notice names an end: {}.", days(&ends)));
            }
            for i in self.r.ends_after(day).take(2) {
                self.out
                    .notes
                    .push(format!("The notice says that a measure ends one day: “{}”", short(self.sentence(i), 300)));
            }
        }
        if !later.is_empty() && !out.is_empty() {
            let later: Vec<Date> = later.into_iter().collect();
            self.out.notes.push(format!(
                "The notice names further goods or rates for some of these codes from {}.",
                days(&later)
            ));
        }
        match found {
            Some((i, true)) => {
                self.used.insert(i);
                let place = self.place(self.r.statements[i].block);
                self.check(format!("timestamp_utc: {day}"), self.sentence(i), place);
            }
            Some((_, false)) => {
                let journal = if self.n.about.dates.is_empty() {
                    format!("The journal gives {day} as the day on which it takes effect.")
                } else {
                    short(&self.n.about.dates, 400)
                };
                self.check(format!("timestamp_utc: {day}"), &journal, "what the journal says about the notice".into());
            }
            None => {}
        }
        out
    }

    fn begins(&self, s: &Support) -> Vec<(Date, usize)> {
        if s.judged.begins.is_empty() { self.beginnings(&s.judged) } else { s.judged.begins.clone() }
    }

    /// The day of a measure that does not name one itself: another quote says it, a sentence behind it that goes on from it
    /// does, or the notice says it once for everything.
    fn beginnings(&self, j: &Judged) -> Vec<(Date, usize)> {
        /// "Such rate of duty shall apply with respect to goods entered on or after ..."
        static GOES_ON: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?i)^\W*(?:\(\w{1,4}\) )?(?:such|this|these|the|those) (?:[\w-]+ ){0,4}(?:dut(?:y|ies)|tariffs?|rates?|prohibitions?|requirements?|measures?|modifications?|actions?|restrictions?)\b",
            )
            .expect("a pattern")
        });
        let r = self.r;
        let own: Vec<usize> = j.laying.iter().copied().filter(|i| self.touched.contains(i)).collect();
        let quoted = own.first().is_some_and(|i| r.statements[*i].quoted);
        let fits = |i: usize| {
            let s = &r.statements[i];
            self.text().blocks[s.block].binding
                && s.aside.is_none()
                && j.apart.binary_search(&i).is_err()
                && s.quoted == quoted
                && (s.s.says.act().is_some() || s.s.says == Says::Nothing && self.has_its_day(i))
                && s.s.whose.has(self.c.target) != Some(false)
                && !s.s.begins.is_empty()
        };
        let of = |all: Vec<usize>| -> Vec<(Date, usize)> {
            all.into_iter().flat_map(|i| r.statements[i].s.begins.iter().map(move |d| (*d, i))).collect()
        };
        // The day in a sentence that lays something down for goods of its own is the day of those.
        let of_others = |i: &usize| {
            let s = &r.statements[*i].s;
            !j.chain.contains(i)
                && s.says.act().is_some()
                && (s.all_goods
                    || !s.codes.is_empty()
                    || r.lists.iter().any(|l| l.direct.contains(i) || l.linked.contains(i)))
        };
        let said = of(self.touched.iter().copied().filter(|i| fits(*i) && !of_others(i)).collect());
        if !said.is_empty() {
            return said;
        }
        for i in own {
            let block = r.statements[i].block;
            let end = self.text().blocks[block + 1..]
                .iter()
                .position(|b| matches!(b.kind, Kind::Heading(_)))
                .map_or(self.text().blocks.len(), |n| block + 1 + n);
            let near = (i + 1..r.statements.len())
                .take_while(|n| r.statements[*n].block < end.min(block + 3))
                .find(|n| fits(*n) && GOES_ON.is_match(self.sentence(*n)));
            if let Some(n) = near {
                return of(vec![n]);
            }
        }
        /// "This rule is effective May 19, 2023."
        static OF_ITSELF: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?i)^\W*(?:\(\w{1,4}\) )?(?:this|these|the) (?:[\w-]+ ){0,3}(?:notice|rule|regulation|order|proclamation|decision|determinations?|amendments?|modifications?|actions?|dut(?:y|ies)|tariffs?|measures?) (?:[\w-]+ ){0,4}(?:effective|applicable|applies|apply|takes? effect|into force|in force)\b",
            )
            .expect("a pattern")
        });
        let general = |i: &usize| {
            let s = &r.statements[*i];
            !s.quoted
                && s.s.whose.has(self.c.target) != Some(false)
                && self.text().blocks[s.block].binding
                && s.aside.is_none()
                && matches!(s.s.says, Says::LaysDown(_) | Says::Nothing)
                && s.s.codes.is_empty()
                && s.s.headings.is_empty()
                && !s.s.begins.is_empty()
                && OF_ITSELF.is_match(self.sentence(*i))
        };
        let all = of((0..r.statements.len()).filter(general).collect());
        let different: BTreeSet<Date> = all.iter().map(|a| a.0).collect();
        // With several days nobody can say which one is meant. The journal's own field decides then, if it has one.
        if different.len() == 1 { all } else { Vec::new() }
    }

    /// The different rates that the notice gives for each code from this day: the rate, the sentence, and the row if it stands in
    /// one. None if it gives no rate.
    fn rates<'s>(
        &self,
        supports: impl IntoIterator<Item = &'s Support<'a>>,
        day: Date,
    ) -> BTreeMap<Hs6, Vec<(Rate, usize, Option<usize>)>>
    where
        'a: 's,
    {
        let mut by_code: BTreeMap<Hs6, Vec<(Rate, usize, Option<usize>)>> = BTreeMap::new();
        for s in supports {
            let own = s.entry.and_then(|e| e.rate.clone().map(|r| (r, e.block)));
            // "10 percent from July 1, 2025; 20 percent from July 1, 2026": a sentence with days of its own is about those.
            let holds = |i: usize| {
                let begins = &self.r.statements[i].s.begins;
                begins.is_empty() || begins.contains(&day)
            };
            let from: Vec<(Rate, usize)> = s.judged.rates.iter().filter(|(_, i)| holds(*i)).cloned().collect();
            let several = |r: &Rate| matches!(r, Rate::Several(_));
            let all = by_code.entry(s.hs).or_default();
            match own {
                Some((rate, block)) => {
                    // The row has the last word if the sentence leaves it to the row, and else both have to say the same.
                    let sentence = s.judged.laying[0];
                    let number = rate.numbers();
                    all.push((rate.clone(), sentence, Some(block)));
                    all.extend(
                        from.iter()
                            .filter(|(r, _)| !(several(r) && number.iter().all(|n| r.numbers().contains(n))))
                            .map(|(r, i)| (r.clone(), *i, None)),
                    );
                }
                None => all.extend(from.into_iter().map(|(r, i)| (r, i, None))),
            }
        }
        for all in by_code.values_mut() {
            // "A duty of 25 percent" and "an additional duty of 25 percent" are the same, and the second one says more.
            let added: Vec<f64> =
                all.iter().filter_map(|(r, ..)| if let Rate::Added(v) = r { Some(*v) } else { None }).collect();
            all.retain(|(r, ..)| !matches!(r, Rate::Plain(v) if added.contains(v)));
            let mut seen: Vec<Rate> = Vec::new();
            all.retain(|(r, ..)| {
                let new = !seen.contains(r);
                if new {
                    seen.push(r.clone());
                }
                new
            });
        }
        by_code
    }

    /// Whether the duty is as high as the claim says, and on top of what was there before.
    fn by_rate(&mut self, supports: &[Support<'a>]) {
        let mut agreed: BTreeMap<String, (Rate, usize, Option<usize>)> = BTreeMap::new();
        let (mut mixed, mut unstated): (Vec<Hs6>, Vec<Hs6>) = (Vec::new(), Vec::new());
        for (hs, all) in self.rates(supports, self.c.day) {
            match &all[..] {
                [] => unstated.push(hs),
                [one] => {
                    agreed.entry(format!("{:?}", one.0)).or_insert_with(|| one.clone());
                }
                _ => mixed.push(hs),
            }
        }
        let Some(duty) = self.c.duty else {
            self.rate_not_claimed(&agreed, &mixed);
            return;
        };
        let to_do = "Write not_stated as the magnitude: then it can be said who is exposed, and not how much is lost.";
        self.out.bad.extend(mixed.iter().chain(&unstated));
        if !mixed.is_empty() {
            self.refuse(
                "magnitude",
                format!("{}: the notice gives more than one rate for goods under the same code.", some(&mixed)),
                format!("Take only codes with one rate. Otherwise: {to_do}"),
            );
        }
        if !unstated.is_empty() {
            let reason = match self.r.by_producer {
                Some((least, most)) => format!(
                    "the notice has a rate for each producer, from {least} to {most} percent, and none for all goods of the country."
                ),
                None => format!("no sentence that belongs to the measure gives a rate that begins on {}.", self.c.day),
            };
            self.refuse("magnitude", format!("{}: {reason}", some(&unstated)), to_do);
        }
        let mut found = None;
        for (rate, i, row) in agreed.into_values() {
            let words = match row {
                Some(b) => self.text().blocks[b].text.as_str(),
                None => self.sentence(i),
            };
            let words = short(words, 400);
            match rate {
                Rate::Added(v) if v == duty => found = Some((i, row)),
                // 17.6 - 7.5 is not quite 10.1 in the computer.
                Rate::Raised { from, to } if (to - from - duty).abs() < 1e-9 => found = Some((i, row)),
                Rate::Added(v) => self.refuse(
                    "magnitude",
                    format!("The notice adds {}, and not {}: “{words}”", percent(v), percent(duty)),
                    format!("Write {v} as the value."),
                ),
                Rate::Raised { from, to } => self.refuse(
                    "magnitude",
                    format!("The notice raises the duty from {from} to {}: “{words}”", percent(to)),
                    format!("What comes on top of the duty of the day before is {}: write that.", percent(to - from)),
                ),
                Rate::RaisedTo(v) => self.refuse(
                    "magnitude",
                    format!(
                        "The notice raises the duty to {} and does not say in the same sentence from what: “{words}”",
                        percent(v)
                    ),
                    to_do,
                ),
                Rate::Plain(v) => self.refuse(
                    "magnitude",
                    format!(
                        "The notice speaks of a duty of {} and does not say that it comes on top: “{words}”",
                        percent(v)
                    ),
                    format!("Quote the sentence that says “additional”, if there is one. Otherwise: {to_do}"),
                ),
                Rate::Total(v) => self.refuse(
                    "magnitude",
                    format!(
                        "In the {} of the notice the usual duty is counted in, something is taken off, or it names no \
                         exact part of the whole value: “{words}”",
                        percent(v)
                    ),
                    to_do,
                ),
                Rate::Several(all) => self.refuse(
                    "magnitude",
                    format!(
                        "The sentence names several rates ({}) and not which one holds for these codes: “{words}”",
                        all.iter().map(f64::to_string).collect::<Vec<_>>().join(", ")
                    ),
                    to_do,
                ),
                Rate::Compound => {
                    self.refuse("magnitude", format!("The duty is not only a part of the value: “{words}”"), to_do)
                }
                Rate::NotStated => {}
            }
        }
        if let Some(i) = self.r.raises {
            let words = short(self.sentence(i), 400);
            self.refuse(
                "magnitude",
                format!(
                    "The notice raises duties that were there already, so {} is not what comes on top of the day before: “{words}”",
                    percent(duty)
                ),
                to_do,
            );
        }
        if found.is_some() && !self.out.all_goods {
            self.on_all_goods(supports);
        }
        if let Some((i, row)) = found {
            self.used.insert(i);
            match row {
                Some(b) => {
                    let place = self.place(b);
                    self.check(format!("magnitude: {} on top", percent(duty)), &self.text().blocks[b].text, place);
                }
                None => {
                    let place = self.place(self.r.statements[i].block);
                    self.check(format!("magnitude: {} on top", percent(duty)), self.sentence(i), place);
                }
            }
        }
    }

    /// "10 percent on chips of Niue. 40 percent on all products of Niue": whether the second duty comes on top of the first one or
    /// gives way to it is a question for a person.
    fn on_all_goods(&mut self, supports: &[Support<'a>]) {
        let measures = measures(supports);
        for (i, s) in self.r.statements.iter().enumerate() {
            let begun = s.s.begins.is_empty() || s.s.begins.iter().any(|d| *d <= self.c.day);
            let other = s.s.all_goods
                && self.lays(i)
                && begun
                && s.aside.is_none()
                && self.text().blocks[s.block].binding
                && (s.s.whose == Whose::All || s.s.whose.has(self.c.target) == Some(true))
                && !measures.iter().any(|j| j.chain.contains(&i));
            if other {
                self.out.conditions.push(format!(
                    "The notice also lays a duty on all goods, and this program does not know whether it comes on top for these: “{}”",
                    short(self.sentence(i), 400)
                ));
                return;
            }
        }
    }

    /// A claim without a rate is never wrong about it, but the reader should know that there is one.
    fn rate_not_claimed(&mut self, agreed: &BTreeMap<String, (Rate, usize, Option<usize>)>, mixed: &[Hs6]) {
        let numbers: BTreeSet<String> =
            agreed.values().flat_map(|(r, ..)| r.numbers()).map(|v| v.to_string()).collect();
        let numbers = numbers.into_iter().collect::<Vec<_>>().join(", ");
        let what = match self.r.by_producer.filter(|_| self.c.acts.contains(&Act::Duty)) {
            _ if !numbers.is_empty() => format!("a rate of {numbers} percent"),
            _ if !mixed.is_empty() => "more than one rate for goods under the same code".to_string(),
            Some((least, most)) => format!("a rate for each producer, from {least} to {most} percent"),
            None => return,
        };
        // Whoever reads what is computed from it wants to know why it has no rate, so it goes along with the shock.
        self.out.conditions.push(format!("The notice names {what}, and this shock names none."));
    }

    /// Whether a sentence that takes something out speaks of this measure. It speaks of another one if it names headings of
    /// chapter 99 and none of them belongs to this one.
    fn relevant(&self, sentences: &[usize], j: &Judged) -> bool {
        let named: BTreeSet<&str> = sentences
            .iter()
            .flat_map(|i| &self.r.statements[*i].s.headings)
            .filter(|h| h.to.is_none() && h.code.digits().len() > 4)
            .map(|h| h.code.digits())
            .collect();
        named.is_empty() || j.headings.is_empty() || named.iter().any(|h| j.headings.contains(*h))
    }

    /// Places that take a code out again.
    fn exceptions(&mut self, supports: &[Support<'a>]) {
        let r = self.r;
        let mut partly: Vec<(Hs6, usize)> = Vec::new();
        for s in supports.iter().filter(|s| s.judged.touched) {
            for e in r.entries_of(s.hs) {
                let l = &r.lists[e.list];
                // The description of other goods says nothing about these.
                if e.narrows && l.spoilt.is_none() && !e.found.iter().any(|f| f.cover(s.hs).is_some()) {
                    continue;
                }
                let (says, why) = match &l.spoilt {
                    Some((says @ (Says::Excepts | Says::TakesBack | Says::Denies | Says::Deletes), why)) => {
                        (*says, why.as_str())
                    }
                    _ if e.takes_out(s.hs).is_some() => (Says::Excepts, self.text().blocks[e.block].text.as_str()),
                    _ => continue,
                };
                let Some(cover) = e.takes_out(s.hs).max(e.found.iter().filter_map(|f| f.cover(s.hs)).max()) else {
                    continue;
                };
                if says == Says::Deletes {
                    self.deletion(s, l.direct.first().copied(), cover, why);
                    continue;
                }
                if !self.relevant(&l.direct, &s.judged)
                    || s.entry.is_some_and(|own| std::ptr::eq(own, e)) && l.spoilt.is_none()
                {
                    continue;
                }
                if cover == Cover::Whole {
                    let words = short(&self.text().blocks[e.block].text, 200);
                    self.code(
                        s.hs,
                        format!("The notice {} here: “{}” ({words})", spoils(says), short(why, 300)),
                        "Leave it out.",
                    );
                } else if !partly.contains(&(s.hs, e.block)) {
                    partly.push((s.hs, e.block));
                }
            }
        }
        self.say_codes();
        for (hs, b) in partly.iter().take(SHOWN) {
            let words = short(&self.text().blocks[*b].text, 300);
            self.out.conditions.push(format!(
                "The notice takes some of the goods under {hs} out, so this holds only for the others: “{words}”"
            ));
        }
        if partly.len() > SHOWN {
            let codes: Vec<Hs6> = partly[SHOWN..].iter().map(|p| p.0).collect();
            self.out.conditions.push(format!(
                "The notice also takes some of the goods under these codes out, so this holds only for the others: {}.",
                some(&codes)
            ));
        }
        self.in_words(supports);
    }

    /// A code that the notice deletes from a list. If that is the list of a former measure, the new one takes its place.
    fn deletion(&mut self, s: &Support, sentence: Option<usize>, cover: Cover, why: &str) {
        let from = notes_of_chapter_99(why);
        if !from.is_empty() && !s.judged.notes.is_empty() && from.is_disjoint(&s.judged.notes) {
            if self.c.duty.is_some() {
                let reason = format!(
                    "The notice takes it out of the list of a former duty at the same time, so the rate is not what comes on top: “{}”",
                    short(why, 300)
                );
                let to_do = "Write not_stated as the magnitude.".to_string();
                self.out.bad.insert(s.hs);
                self.codes.entry(("magnitude", reason, to_do)).or_default().push(s.hs);
            }
            return;
        }
        let begins = sentence.map(|i| self.r.statements[i].s.begins.clone()).unwrap_or_default();
        if !begins.is_empty() && begins.iter().all(|d| *d > self.c.day) {
            let note = format!("The notice takes goods under {} off the list again from {}.", s.hs, days(&begins));
            if self.out.notes.iter().filter(|n| n.contains("off the list again")).count() < 5
                && !self.out.notes.contains(&note)
            {
                self.out.notes.push(note);
            }
            return;
        }
        let part = if cover == Cover::Part { "some of the goods under it" } else { "it" };
        self.code(s.hs, format!("The notice deletes {part} from a list: “{}”", short(why, 300)), "Leave it out.");
    }

    /// The annexes in which claimed goods stand a second time, beside the one of the measure. Other goods under the same six
    /// digits do not count.
    fn in_other_annexes(&self, supports: &[Support<'a>]) -> BTreeMap<Hs6, BTreeSet<usize>> {
        let r = self.r;
        let mut out: BTreeMap<Hs6, BTreeSet<usize>> = BTreeMap::new();
        for s in supports.iter().filter(|s| s.judged.touched) {
            let Some(own) = s.entry else { continue };
            for e in r.entries_of(s.hs) {
                let Some(k) = r.lists[e.list].part.filter(|k| Some(*k) != r.lists[own.list].part) else { continue };
                let same = e.found.iter().any(|f| own.found.iter().any(|o| f.overlaps(o) && f.cover(s.hs).is_some()));
                if same {
                    out.entry(s.hs).or_default().insert(k);
                }
            }
        }
        out
    }

    /// What sentences outside of the measure say of the claimed goods or of the country. One that frees them, or gives them another
    /// rate or a later day, stands against the claim. What depends on something is told with the shock.
    fn said_elsewhere(&mut self, supports: &[Support<'a>]) {
        let r = self.r;
        let target = self.c.target;
        let (duty, day) = (self.c.duty, self.c.day);
        let claimed: BTreeMap<Hs6, &Support> =
            supports.iter().filter(|s| s.judged.touched).map(|s| (s.hs, s)).collect();
        let here = |w: Who| match (w, target) {
            (Who::Country(a), Party::Country(b)) => a == b,
            (w, p) => concerns(w, p, day),
        };
        let twice = self.in_other_annexes(supports);
        let mut open: Vec<String> = Vec::new();
        for (i, s) in r.statements.iter().enumerate() {
            if s.row || s.aside.is_some() || !self.text().blocks[s.block].binding || !elsewhere::is_said(&s.s) {
                continue;
            }
            if matches!(&s.s.whose, Whose::Named(all) if !all.iter().any(|w| here(*w))) {
                continue;
            }
            let free: Vec<Hs6> = claimed
                .iter()
                .filter(|(_, c)| !c.judged.chain.contains(&i) && self.relevant(&[i], &c.judged))
                .map(|(hs, _)| *hs)
                .collect();
            if free.is_empty() {
                continue;
            }
            let mut worst = Stance::Silent;
            // What a sentence takes out by code was looked up in its list.
            let listed = s.s.named.is_empty() && s.s.says.spoils() && s.s.says != Says::Proposes;
            let mut said: Vec<(Stance, Vec<Hs6>)> = Vec::new();
            if !listed && !(s.s.codes.is_empty() && s.s.excepted.is_empty() && s.s.named.is_empty()) {
                said = elsewhere::of_goods(&s.s, free.iter().copied(), duty, day);
            }
            for (name, at) in s.s.parts.iter().filter(|_| !twice.is_empty()) {
                let means = |k: &usize| name.means(&self.text().parts[*k].name);
                let codes: Vec<Hs6> =
                    free.iter().copied().filter(|hs| twice.get(hs).is_some_and(|all| all.iter().any(means))).collect();
                if !codes.is_empty() {
                    said.push((elsewhere::of_annex(&s.s, *at, duty, day), codes));
                }
            }
            for (stance, codes) in said {
                worst = worst.max(stance);
                if stance == Stance::Against {
                    let words = short(self.sentence(i), 400);
                    for hs in codes {
                        self.code(
                            hs,
                            format!("The notice says something else of these goods in another place: “{words}”"),
                            "Leave it out.",
                        );
                    }
                }
            }
            let has_goods = !s.s.codes.is_empty()
                || !s.s.named.is_empty()
                || r.lists.iter().any(|l| l.direct.contains(&i) || l.linked.contains(&i));
            if !has_goods {
                let stance = elsewhere::of_country(&s.s, here, duty, day);
                if stance == Stance::Against && s.s.out.is_empty() {
                    let words = short(self.sentence(i), 400);
                    self.refuse(
                        "target_country",
                        format!("The notice says something else of {target} in another place: “{words}”"),
                        "Take another country, or quote what the notice lays down for this one.",
                    );
                }
                // The exceptions for some goods of a country are told anyway.
                if s.s.says != Says::Excepts {
                    worst = worst.max(stance);
                }
            }
            let words = short(self.sentence(i), 400);
            if worst == Stance::Open && !open.contains(&words) {
                open.push(words);
            }
        }
        self.say_codes();
        for w in open.iter().take(SHOWN) {
            self.out.conditions.push(format!("The notice also says something that this may depend on: “{w}”"));
        }
        if open.len() > SHOWN {
            let more = open.len() - SHOWN;
            self.out.conditions.push(format!("There are {more} more such sentences in the notice."));
        }
    }

    /// The exceptions that a notice makes in words. No program can say whether they cover the goods of a code. For goods that
    /// the notice lists by code they are told; where it speaks of all goods the whole result depends on them.
    fn in_words(&mut self, supports: &[Support<'a>]) {
        let r = self.r;
        let measures = measures(supports);
        if measures.is_empty() {
            return;
        }
        let relevant = |i: usize| measures.iter().any(|j| self.relevant(&[i], j));
        let mut words: Vec<String> = Vec::new();
        let mut add = |w: &str| {
            let w = w.trim().to_string();
            if !w.is_empty() && !words.contains(&w) && !self.only_points(&w) {
                words.push(w);
            }
        };
        let blanket = self.out.all_goods || self.out.all_countries;
        for (i, s) in r.statements.iter().enumerate() {
            // "Such rate of duty shall apply on or after ..., except that goods loaded before ..." is a sentence of its own.
            let goes_on = blanket
                && self.text().blocks[s.block].binding
                && s.aside.is_none()
                && s.s.whose.has(self.c.target) != Some(false)
                && relevant(i);
            if self.lays(i) && (goes_on || measures.iter().any(|j| j.chain.contains(&i))) {
                s.s.exceptions.iter().for_each(|e| add(e));
            }
        }
        // Headings of chapter 99 that take goods out: what stands in their rows, unless a list of codes says it exactly.
        for (h, i) in measures.iter().flat_map(|j| self.excepted_headings(j)) {
            match i {
                Some(i) => {
                    let elsewhere = r.kin_of_heading(&h).into_iter().any(|k| k != i && !r.statements[k].row);
                    if r.statements[i].s.codes.is_empty() && !elsewhere {
                        add(self.sentence(i));
                    }
                }
                None => add(&format!("heading {h}, whose words do not stand in this notice")),
            }
        }
        let sections: Vec<std::ops::Range<usize>> = measures.iter().map(|j| self.section(j)).collect();
        for (i, s) in r.statements.iter().enumerate() {
            let applies = s.s.says == Says::Excepts
                && !s.row
                && s.aside.is_none()
                && self.text().blocks[s.block].binding
                && (blanket || sections.iter().any(|at| at.contains(&s.block)))
                && relevant(i);
            // What a list of codes says exactly was looked up there.
            if applies && !s.introduces && s.s.codes.is_empty() && s.s.excepted.is_empty() {
                add(self.sentence(i));
            }
        }
        if !blanket {
            if !words.is_empty() {
                let shown: Vec<String> = words.iter().take(3).map(|w| format!("“{}”", short(w, 300))).collect();
                let more = words.len().saturating_sub(3);
                let more = if more > 0 { format!(" and {more} more") } else { String::new() };
                self.out.notes.push(format!(
                    "The notice also makes exceptions in words, which no program can apply to a code: {}{more}.",
                    shown.join("; ")
                ));
            }
            return;
        }
        if words.len() > MAX_EXCEPTIONS || words.iter().map(String::len).sum::<usize>() > MAX_EXCEPTION_BYTES {
            self.refuse(
                "hs_codes",
                format!(
                    "The notice speaks of all goods or all countries and makes {} exceptions in words.",
                    words.len()
                ),
                "On so many open conditions nothing can be built. Take goods that a notice lists by code.",
            );
            return;
        }
        for w in &words {
            let hit: Vec<Hs6> = supports.iter().map(|s| s.hs).filter(|hs| names_goods(w, *hs)).collect();
            if !hit.is_empty() {
                self.out.bad.extend(&hit);
                self.refuse(
                    "hs_codes",
                    format!("{}: the notice takes such goods out in words: “{}”", some(&hit), short(w, 400)),
                    "Leave them out. What such an exception covers to the last article no program can say.",
                );
            }
        }
        for w in words {
            self.out.conditions.push(format!(
                "This holds only if this exception, which the notice makes in words, does not cover the goods: “{w}”"
            ));
        }
        let quoted: BTreeSet<usize> =
            measures.iter().flat_map(|j| &j.laying).copied().filter(|i| self.touched.contains(i)).collect();
        for i in quoted {
            if let Some(open) = leaves_open(self.sentence(i)) {
                self.out.conditions.push(format!(
                    "This holds only if the goods are what another text, which was not read here, takes them for: “{open}”"
                ));
            }
        }
    }

    /// "Except as provided in headings 9903.05.02-9903.05.09 and in subdivision (a)(ii) of this note": that names no goods. What
    /// it points at stands in this notice and is told by itself.
    fn only_points(&self, words: &str) -> bool {
        static PLACES: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(
                r"(?x)\b(?:sub)?headings?\ 99[0-9][0-9][0-9.,\ -]*(?:(?:and|or|through|to)\ 99[0-9][0-9][0-9.,\ -]*)*
                  |\b(?:sub)?(?:divisions?|paragraphs?|sections?)\ (?:\(\w{1,5}\))+(?:(?:,|\ and|\ or|\ through|\ to|,\ and)\ (?:\(\w{1,5}\))+)*
                  |\bthis\ (?:sub)?(?:division|paragraph|section|chapter|note)\b
                  |\b(?:u\.?s\.?\ )?notes?\ [0-9]{1,3}(?:\(\w{1,5}\))*",
            )
            .expect("a pattern")
        });
        const PLAIN: &[&str] = &[
            "except",
            "excepting",
            "excluding",
            "other",
            "than",
            "with",
            "the",
            "exception",
            "of",
            "as",
            "for",
            "in",
            "and",
            "or",
            "to",
            "by",
            "under",
            "otherwise",
            "provided",
            "described",
            "specified",
            "set",
            "forth",
            "covered",
            "classified",
            "products",
            "articles",
            "goods",
            "those",
            "that",
            "are",
            "is",
        ];
        let low = Low::of(words).text;
        let here = |n: &String| {
            let (a, b) = (format!("{n}. ("), format!("{n}.("));
            self.text().blocks.iter().any(|t| {
                let t = t.text.trim_start_matches(['“', '"', '‘']);
                t.starts_with(&a) || t.starts_with(&b)
            })
        };
        PLACES.is_match(&low)
            && notes_of_chapter_99(&low).iter().all(here)
            && PLACES
                .replace_all(&low, " ")
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .all(|w| PLAIN.contains(&w))
    }

    /// The headings that the measure excepts, each with its row.
    fn excepted_headings(&self, j: &Judged) -> Vec<(String, Option<usize>)> {
        let r = self.r;
        let mut out: Vec<(String, Option<usize>)> = Vec::new();
        for h in j.chain.iter().filter(|i| self.lays(**i)).flat_map(|i| &r.statements[*i].s.excepted_headings) {
            let from = h.code.digits().to_string();
            let all: Vec<String> =
                match (&h.to, from.parse::<u64>(), h.to.as_ref().and_then(|t| t.digits().parse::<u64>().ok())) {
                    (Some(_), Ok(a), Some(b)) if a < b && b - a < 200 => (a..=b).map(|n| n.to_string()).collect(),
                    _ => vec![from],
                };
            for h in all {
                if !out.iter().any(|(o, _)| *o == h) {
                    let row = r.kin_of_heading(&h).into_iter().find(|i| r.statements[*i].row);
                    out.push((h, row));
                }
            }
        }
        out
    }

    /// The blocks between the headings around the sentence that was quoted.
    fn section(&self, j: &Judged) -> std::ops::Range<usize> {
        let blocks = &self.text().blocks;
        let Some(i) = j.laying.iter().find(|i| self.shown.contains(i)) else { return 0..0 };
        let at = self.r.statements[*i].block;
        let heading = |b: &super::text::Block| matches!(b.kind, Kind::Heading(_));
        let from = blocks[..at].iter().rposition(heading).unwrap_or(0);
        let to = blocks[at + 1..].iter().position(heading).map_or(blocks.len(), |n| at + 1 + n);
        from..to
    }

    /// Pages that nobody but a person can read.
    fn pictures(&mut self, supports: &[Support<'a>]) {
        let t = self.text();
        let all = t.pictures();
        let measures = measures(supports);
        if all == 0 || measures.is_empty() {
            return;
        }
        let r = self.r;
        let within = |p: &super::text::Part| t.blocks[p.blocks.clone()].iter().any(|b| b.kind == Kind::Picture);
        // An exception that points at a part with pictures.
        let hidden = r.statements.iter().find(|s| {
            s.s.says == Says::Excepts
                && s.aside.is_none()
                && t.blocks[s.block].binding
                && s.s
                    .parts
                    .iter()
                    .any(|(n, at)| *at >= s.s.word_at && t.parts.iter().any(|p| n.means(&p.name) && within(p)))
        });
        if let Some(s) = hidden {
            let words = short(&t.blocks[s.block].text[s.at.clone()], 400);
            self.refuse(
                "evidence",
                format!(
                    "The notice takes goods out that are printed as pictures, which no program can read: “{words}”"
                ),
                "Whether these codes are among them has to be looked up by a person on the page of the notice.",
            );
            return;
        }
        // A sentence that says for itself which headings it excepts, all of them printed as text, is complete.
        let complete = measures.iter().all(|j| {
            let excepted = self.excepted_headings(j);
            !excepted.is_empty() && excepted.iter().all(|(_, row)| row.is_some())
        });
        if (self.out.all_goods || self.out.all_countries) && !complete {
            self.refuse(
                "evidence",
                format!(
                    "The notice speaks of all goods or all countries, and {all} of its pages are printed as pictures, which no program \
                     can read: exceptions may stand there."
                ),
                "Take goods that a notice lists by code in its text.",
            );
            return;
        }
        self.out
            .notes
            .push(format!("{all} pages of the notice are printed as pictures, which this program cannot read."));
    }

    /// What the notice says about the goods.
    fn goods(&mut self, supports: &[Support<'a>]) {
        let mut whole: BTreeSet<Hs6> = BTreeSet::new();
        let mut shown: BTreeMap<Hs6, usize> = BTreeMap::new();
        for s in supports.iter().filter(|s| s.judged.touched) {
            if s.cover == Cover::Whole {
                whole.insert(s.hs);
            }
            if let Some(e) = s.entry {
                shown.entry(s.hs).or_insert(e.block);
                self.used_blocks.insert(e.block);
            }
            self.used.extend(&s.judged.chain);
            self.out.forbids =
                matches!(self.r.statements[s.judged.laying[0]].s.says.act(), Some(Act::ImportBan | Act::ExportBan));
        }
        let mut part: Vec<Hs6> =
            supports.iter().filter(|s| s.judged.touched).map(|s| s.hs).filter(|h| !whole.contains(h)).collect();
        part.sort_unstable();
        part.dedup();
        if !part.is_empty() {
            self.out.conditions.push(format!(
                "Of the goods under {} the notice names only some, so what is computed for the whole code is an upper bound.",
                some(&part)
            ));
        }
        self.out.in_part = part;
        for (hs, block) in shown.iter().take(SHOWN) {
            let place = self.place(*block);
            self.check(format!("hs_codes: {hs}"), &short(&self.text().blocks[*block].text, 240), place);
        }
        if shown.len() > SHOWN {
            self.out
                .notes
                .push(format!("{} more codes were found in the same way as the ones shown.", shown.len() - SHOWN));
        }
    }

    /// The quoted sentences can cover far more goods than the shock claims, and then the effect is larger than what follows
    /// from it.
    fn only_a_part(&mut self) {
        let part = "What is computed from it is a part of the effect";
        let claimed: BTreeSet<Hs6> = self.c.codes.iter().copied().collect();
        if self.out.all_goods {
            self.out.notes.push(format!(
                "The measure is on all goods of the country, but for exceptions, and this shock names {}. {part}.",
                if claimed.len() == 1 { "one code".to_string() } else { format!("{} codes", claimed.len()) }
            ));
            return;
        }
        let r = self.r;
        let edition = edition(self.n);
        let mut covered: BTreeSet<Hs6> = BTreeSet::new();
        for n in 0..r.lists.len() {
            if r.lists[n].spoilt.is_none() {
                let j = self.judge_list(n, &[].into());
                if j.touched && (j.country.is_some() || j.all.is_some()) {
                    let own = r.entries.iter().filter(|e| e.list == n);
                    covered.extend(own.flat_map(|e| codes_of(e, &edition)));
                }
            }
        }
        let more = covered.difference(&claimed).count();
        if more > 0 {
            self.out.notes.push(format!(
                "The sentences also cover {more} other codes of six digits, whole or in part. {part}, unless other shocks name them."
            ));
        }
    }

    /// A quote that has nothing to do with the measure would only make the evidence look longer.
    fn idle_quotes(&mut self) {
        for (field, words) in &self.c.quotes {
            let mut one = Court::new(self.n, self.r, self.c);
            self.text().find(words).iter().for_each(|p| one.touch(p));
            let useful = one.touched.iter().any(|i| self.used.contains(i) || self.lays(*i))
                || one.blocks.iter().any(|b| self.used_blocks.contains(b));
            if !useful && !one.blocks.is_empty() {
                self.refuse(
                    field,
                    "These words stand in the notice, but nothing of this measure hangs on them.",
                    "Leave this piece of evidence out.",
                );
            }
        }
    }

    /// The first sentence of the notice with which the claim would hold.
    fn better_quote(&self) -> Option<&'a str> {
        (0..self.r.statements.len())
            .filter(|i| self.lays(*i) && !self.shown.contains(i))
            .take(120)
            .map(|i| self.sentence(i))
            .find(|words| {
                let c = Claim { quotes: vec![("quote".into(), words)], ..self.c.clone() };
                let mut court = Court::new(self.n, self.r, &c);
                court.run();
                court.out.refused.is_empty()
            })
    }
}

/// What a sentence of this kind does to the goods that it names.
fn spoils(says: Says) -> &'static str {
    match says {
        Says::Excepts => "takes goods out",
        Says::Deletes => "deletes goods from a list",
        Says::TakesBack => "suspends or ends something",
        Says::Proposes => "only proposes something",
        Says::Reports => "tells what was before",
        Says::Denies => "says “not” in a way that this program does not understand",
        Says::LaysDown(_) | Says::Nothing => "names them",
    }
}

/// `20` of "subdivision (s)(i) of note 20 to subchapter III of chapter 99", `31` of "U.S. note 31 to this subchapter".
fn notes_of_chapter_99(text: &str) -> BTreeSet<String> {
    static NOTE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bnotes? ([0-9]{1,3})\b").expect("a pattern"));
    static OWN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^["“]?([0-9]{1,3})\. ?\("#).expect("a pattern"));
    NOTE.captures_iter(text).chain(OWN.captures(text)).map(|c| c[1].to_string()).collect()
}

/// Whether an exception in words names goods of the kind that are under a code. This only ever makes the gate refuse: the words
/// are few, and that none of them fits says nothing.
fn names_goods(words: &str, hs: Hs6) -> bool {
    const GOODS: &[(&str, &[&str])] = &[
        ("steel", &["72", "73"]),
        ("iron", &["72", "73"]),
        ("aluminum", &["76"]),
        ("aluminium", &["76"]),
        ("copper", &["74"]),
        ("automobile", &["8703", "8706", "8707", "8708"]),
        ("vehicle", &["87"]),
        ("truck", &["8704", "8706", "8707", "8708"]),
        ("bus", &["8702"]),
        ("semiconductor", &["8486", "8541", "8542"]),
        ("pharmaceutical", &["29", "30"]),
        ("medicine", &["30"]),
        ("lumber", &["44"]),
        ("timber", &["44"]),
        ("wood", &["44", "94"]),
        ("energy", &["27"]),
        ("petroleum", &["27"]),
        ("oil", &["27"]),
        ("natural gas", &["27"]),
        ("coal", &["27"]),
        ("fertilizer", &["31"]),
        ("fertiliser", &["31"]),
        ("potash", &["31"]),
        ("mineral", &["25", "26", "28"]),
        ("bullion", &["71"]),
        ("gold", &["71"]),
        ("aircraft", &["88", "8407", "8411"]),
        ("vessel", &["89"]),
        ("book", &["49"]),
        ("publication", &["49"]),
        ("informational material", &["37", "49", "97"]),
        ("artwork", &["97"]),
        ("coffee", &["0901", "2101"]),
        ("tea", &["0902"]),
        ("beef", &["0201", "0202"]),
        ("fruit", &["08", "20"]),
        ("textile", &["50", "51", "52", "53", "54", "55", "56", "57", "58", "59", "60", "61", "62", "63"]),
        ("apparel", &["61", "62"]),
        ("computer", &["8471", "8473"]),
        ("smartphone", &["8517"]),
        ("battery", &["8507"]),
        ("batteries", &["8507"]),
    ];
    let low = Low::of(words).text;
    let has = |word: &str| {
        low.match_indices(word).any(|(i, _)| {
            let before = low[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
            let rest = low[i + word.len()..].trim_start_matches('s');
            before && !rest.starts_with(|c: char| c.is_alphanumeric())
        })
    };
    GOODS.iter().any(|(word, places)| places.iter().any(|p| hs.as_str().starts_with(p)) && has(word))
}

/// "As defined by the Federal Register notice described in section 2(d)": what is meant stands in another text.
fn leaves_open(text: &str) -> Option<&str> {
    static OPEN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\bas (?:may be )?(?:defined|determined|specified|described|identified) (?:by|in) [^,;]{3,300}")
            .expect("a pattern")
    });
    OPEN.find(text).map(|m| m.as_str())
}
