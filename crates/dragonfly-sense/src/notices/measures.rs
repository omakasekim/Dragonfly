//! The measures of a notice: the sentences that lay something down, tied to the lists of goods, the headings of the tariff and
//! the annexes that they point at.
//!
//! A notice says in one place that there is a duty, in another how high it is, and lists the goods in a third. What ties them
//! together is what is printed: a colon before a list, the name of an annex, the number of a heading of chapter 99. Only such
//! ties are used here; that two things stand near each other is none.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::sync::LazyLock;

use dragonfly_core::{Date, Hs6};
use regex::Regex;

use super::How;
use super::codes::{self, Cover, Found};
use super::phrases::{Act, Rate, Says, Sentence, narrows, rate_in};
use super::text::{Block, Kind, Low, Mark, Text, mark, sentences};
use super::undoes::{self, Undoes};

/// A sentence that says something about measures or goods, or a row of the tariff with a heading of chapter 99.
#[derive(Clone, Debug)]
pub struct Statement {
    pub block: usize,
    /// In the text of the block.
    pub at: Range<usize>,
    /// Read together with what stands above it, if it is an item of a list.
    pub s: Sentence,
    pub row: bool,
    /// A list follows it.
    pub introduces: bool,
    /// The sentences above it that it goes on from, the nearest first.
    pub above: Vec<usize>,
    /// It stands in quotation marks: words that the notice writes into another act.
    pub quoted: bool,
    /// The block with the heading above it under which a notice only tells what others said or what was before, such as
    /// `Background`.
    pub aside: Option<usize>,
}

/// One row or item with codes of goods.
#[derive(Clone, Debug)]
pub struct Entry {
    pub block: usize,
    pub found: Vec<Found>,
    /// Codes that the row itself takes out again.
    pub excepted: Vec<Found>,
    /// Whether they only narrow the goods of this row, as in "3205 Colour lakes, other than preparations of heading 3208".
    /// Otherwise they are taken out of the whole list.
    pub narrows: bool,
    /// What the row says about the rate.
    pub rate: Option<Rate>,
    pub list: usize,
}

/// Goods that stand together, and everything that says what they are listed for.
#[derive(Clone, Debug)]
pub struct List {
    /// The part of the notice, as a place in `Text::parts`.
    pub part: Option<usize>,
    pub titles: Vec<String>,
    /// The sentence that the codes stand in, or those above the list, the nearest first.
    pub direct: Vec<usize>,
    /// Other sentences that name its heading of chapter 99 or its annex.
    pub linked: Vec<usize>,
    /// Sentences that take some goods out of its annex, in words.
    pub excepting: Vec<usize>,
    /// Why these cannot be the goods of a measure, with the words that say so.
    pub spoilt: Option<(Says, String)>,
}

/// What a program reads in a notice.
#[derive(Debug)]
pub struct Reading {
    pub statements: Vec<Statement>,
    pub lists: Vec<List>,
    pub entries: Vec<Entry>,
    /// The sentence that says that the notice raises duties which are there already. What is added in its tables is then not
    /// what comes on top of the duties of the day before.
    pub raises: Option<usize>,
    /// The least and the highest rate, if it has another one for each producer.
    pub by_producer: Option<(f64, f64)>,
    /// The sentences with which the notice suspends or ends a measure, or puts it off.
    undone: Vec<(usize, Undoes)>,
    /// Every code of goods anywhere in the notice, with its block.
    mentions: Vec<(usize, Found)>,
    /// The entries by their first six digits, and those with shorter codes and ranges.
    by_hs6: HashMap<Hs6, Vec<usize>>,
    wide: Vec<usize>,
    /// The sentences and rows about a heading of chapter 99.
    by_heading: HashMap<String, Vec<usize>>,
    /// Items that are about goods of their own, such as "(a) for goods classified in heading 8542: ...".
    items: Vec<usize>,
    /// What stands in an item of a list, however deep: the sentences by the one that introduces them.
    below: HashMap<usize, Vec<usize>>,
}

/// Sentences without any of these words are not read any further.
static RELEVANT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:dut(?:y|ies)|tariffs?|licen[sc]e|prohibit|bann?ed|barred|exclu|except|exempt|appl(?:y|ies)|subject to|impos|delet|suspen|terminat|revo[kc]|rescind|repeal|postpon|withdr|lift(?:s|ed|ing)|paus(?:e|es|ed|ing)|stay(?:s|ed|ing)|defer|delay|discontinu|cancel|annul|abolish|vacat|void|nullif|abrogat|sets? aside|eliminat|remov|ceas|expir|laps|covers?|covered|spared|not (?:\w+ )?(?:concern|includ|reach|extend|affect)|no longer|abeyance|on hold|effect(?:ive)?|in force|annex|[0-9]+ ?(?:%|percent|per cent))|[0-9]{4}[. \x{a0}][0-9]{2}",
    )
    .expect("a pattern")
});

/// Under such headings a notice tells what others have said or what it plans.
static ASIDE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:propos|background|proceedings?\b|(?:public|summary of|response to) comments?|request for|hearing|procedures? for)")
        .expect("a pattern")
});
static EXCEPTIONS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:exclusions?|exemptions?|exceptions?|excepted|exempted|excluded|not subject)\b")
        .expect("a pattern")
});
static ELIGIBLE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:eligible|process|request)").expect("a pattern"));
static PROPOSED: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bpropos").expect("a pattern"));
/// The title of a column with codes of goods.
static CODE_COLUMN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:(?:sub)?headings?|codes?|hts(?:us)?|cn(?: [0-9]{4})?|hs|taric|schedule b|tariff (?:line|item|number)s?|statistical reporting numbers?)\b")
        .expect("a pattern")
});
static RATE_COLUMN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)\b(?:rates?|dut(?:y|ies)|tariffs?)\b").expect("a pattern"));

/// "Increasing section 301 duties on 382 subheadings", and not "increases in the duty rate", by which a first duty is meant.
static RAISES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"\b(?:increas(?:e|ed|ing)|rais(?:e|ed|ing))(?: or adding)? (?:[^.,;:i][^.,;:]{0,60}? )?(?:dut(?:y|ies)|tariffs?|rates? of (?:additional )?dut(?:y|ies))\b",
    )
    .expect("a pattern")
});

/// "In 2010, Brazil took steps to facilitate trade by suspending a tariff": that is a story and no act of the notice. An act
/// has one of the words that such a story does without.
static STORY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\W*in (?:early |late |mid-)?(?:january |february |march |april |may |june |july |august |september |october |november |december )?(?:19|20)[0-9][0-9],? ")
        .expect("a pattern")
});
/// "In Proclamation 11056 of August 18, 2026 (...), I temporarily suspended for 3 days": what another document did.
static OTHER_ACT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\W*(?:[0-9]{1,2}\W+)?(?:in|by) (?:proclamation|executive order|presidential memorandum) (?:no\. )?[0-9]{4,5} of [a-z]+ [0-9]{1,2}, [0-9]{4}\b")
        .expect("a pattern")
});
/// "The 3-day suspension imposed by Proclamation 11056 lapsed": after that the measure is there again.
static LAPSED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\bsuspension\b[^.;]{0,120}\b(?:lapsed|expired|ended|was lifted)\b").expect("a pattern")
});
static NOW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:hereby|shall|will|is|are|be|now|this|has|have)\b").expect("a pattern"));
static ACT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:hereby|shall|will|is|are|be|i|we|this|has|have)\b").expect("a pattern"));

/// Whether a sentence suspends or ends a measure, and which of the two.
pub(super) fn takes_back(s: &Sentence) -> Option<How> {
    s.undoes.iter().filter_map(|u| u.how()).max()
}

/// Whether a paragraph or a cell consists of codes and nothing else.
fn is_codes(text: &str) -> bool {
    let rest = &text[mark(text).map_or(0, |m| m.1)..];
    let found = codes::in_cell(rest);
    let covered: usize = found.iter().map(|f| f.at.len()).sum();
    !found.is_empty() && covered * 10 >= rest.trim_end_matches(['”', '"', '.', ';', ',', ' ']).len() * 6
}

fn ends_with_colon(text: &str) -> bool {
    text.trim_end_matches(['”', '"', '’', '\'', ' ']).ends_with(':')
}

struct Open {
    block: usize,
    own: Option<Mark>,
    items: Option<Mark>,
}

/// Lists in lists. The deepest of the 40 real notices of the trial go six deep.
const DEEP: usize = 16;

/// Whether its lists go so deep that this is no notice but an attack on the memory of the reader.
pub(super) fn is_too_deep(text: &Text) -> bool {
    intros(&text.blocks).iter().any(|l| l.len() > DEEP)
}

/// For every block those that introduce it, the nearest first.
fn intros(blocks: &[Block]) -> Vec<Vec<usize>> {
    let mut open: Vec<Open> = Vec::new();
    let mut out = Vec::with_capacity(blocks.len());
    for (i, b) in blocks.iter().enumerate() {
        let m = mark(&b.text).map(|m| m.0);
        match b.kind {
            Kind::Heading(level) => {
                if level < 6 {
                    open.clear();
                }
            }
            Kind::Picture | Kind::Row => {}
            Kind::Paragraph => match m {
                Some(kind) => {
                    while let Some(top) = open.last_mut() {
                        match top.items {
                            None if top.own != Some(kind) => {
                                top.items = Some(kind);
                                break;
                            }
                            Some(k) if k == kind => break,
                            _ => {
                                open.pop();
                            }
                        }
                    }
                }
                None if is_codes(&b.text) || b.table.is_some() => {}
                None => open.clear(),
            },
        }
        out.push(open.iter().rev().map(|o| o.block).collect());
        if b.kind == Kind::Paragraph && b.table.is_none() && ends_with_colon(&b.text) && open.len() <= DEEP {
            open.push(Open { block: i, own: m, items: None });
        }
    }
    out
}

/// The heading above a block that makes it an aside, if there is one.
fn asides(text: &Text) -> Vec<Option<usize>> {
    let mut open: Vec<(u8, usize, bool)> = Vec::new();
    let mut out = Vec::with_capacity(text.blocks.len());
    for (i, b) in text.blocks.iter().enumerate() {
        if let Kind::Heading(level) = b.kind {
            open.retain(|(l, _, _)| *l < level);
            // The title of the whole notice can speak of comments and hold a decision all the same.
            let aside = level > 1 && ASIDE.is_match(&b.text);
            open.push((level, i, aside));
        }
        out.push(open.iter().find(|o| o.2).map(|o| o.1));
    }
    out
}

/// Whose words a block has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Words {
    Own,
    /// In quotation marks, because the notice writes them into another act: "is modified by inserting the following: ...".
    Inserted,
    /// In quotation marks, because somebody else has said them: "the President made the following statement: ...".
    Others,
}

/// Who speaks in a quote behind these words.
fn introduced(before: &str) -> Words {
    static INSERTS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:insert|amend|modif|revis|replac|add(?:s|ed|ing)?\b|new (?:sub)?heading|(?:to|shall|should|will) (?:now )?read\b|read(?:s|ing)? as follows)")
            .expect("a pattern")
    });
    static SAID: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:comment(?:s|ers?)?|submissions?|letters?|testimony|witness(?:es)?|statement|(?:he|she|they|we|president|minister|ministry|government) (?:said|says|wrote|stated?)|said|wrote|according to|quot(?:e|ed|ing|ation))\b")
            .expect("a pattern")
    });
    let last = sentences(before).pop().map_or(before, |at| &before[at]);
    if INSERTS.is_match(before) && !SAID.is_match(last) { Words::Inserted } else { Words::Others }
}

/// Who speaks where in one paragraph.
struct Voices<'t> {
    text: &'t str,
    /// Where a quotation begins or ends, and behind that place the beginning of the one that one stands in.
    changes: Vec<(usize, Option<usize>)>,
    sentences: Vec<Range<usize>>,
    /// Who speaks in the quotation that begins here.
    known: HashMap<usize, Words>,
}

impl<'t> Voices<'t> {
    fn of(text: &'t str) -> Voices<'t> {
        let mut changes = Vec::new();
        let mut double: Vec<usize> = Vec::new();
        let (mut single, mut straight, mut inside) = (None, None, None);
        let mut before = ' ';
        let mut all = text.char_indices().peekable();
        while let Some((i, c)) = all.next() {
            let next = all.peek().map_or(' ', |n| n.1);
            match c {
                '“' | '«' | '„' => double.push(i),
                '”' | '»' => drop(double.pop()),
                // The sign is also that of `People’s`.
                '‘' if !before.is_alphanumeric() => single = single.or(Some(i)),
                '’' if !next.is_alphanumeric() => single = None,
                // Behind a figure it stands for inches.
                '"' if !before.is_ascii_digit() => straight = if straight.is_some() { None } else { Some(i) },
                _ => {}
            }
            before = c;
            let now = double.first().copied().into_iter().chain(single).chain(straight).min();
            if now != inside {
                changes.push((i + c.len_utf8(), now));
                inside = now;
            }
        }
        Voices { text, changes, sentences: sentences(text), known: HashMap::new() }
    }

    /// Where the quotation begins that a place stands in, if it begins in this paragraph.
    fn quotation(&self, at: usize) -> Option<usize> {
        let n = self.changes.partition_point(|(from, _)| *from <= at);
        self.changes[..n].last().and_then(|c| c.1)
    }

    /// Who speaks at a place of a paragraph that does not begin inside a quote.
    fn at(&mut self, at: usize) -> Words {
        let Some(mark) = self.quotation(at) else { return Words::Own };
        *self.known.entry(mark).or_insert_with(|| {
            let n = self.sentences.partition_point(|s| s.end <= mark);
            let start = self.sentences.get(n).map_or(0, |s| s.start.min(mark));
            // Nobody introduces a quote with so many words, and then it is not the notice that speaks.
            if mark - start > 2000 { Words::Others } else { introduced(&self.text[start..mark]) }
        })
    }
}

/// Whose words the blocks begin with. A quote goes on until its closing mark, also over several blocks.
fn words(blocks: &[Block]) -> Vec<Words> {
    // The sign in `People’s` is also that of the end of a quote, so it counts only where no letter follows, and not in
    // `United States’ measures`.
    static CLOSES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"[”»]|’(?:[;.,:)*]|\s*$)|[^s\s]’\s").expect("a pattern"));
    static OPENS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[“«„]|(?:^|[\s(])‘").expect("a pattern"));
    let (mut open, mut now, mut last, mut before) = (false, Words::Own, Words::Own, "");
    blocks
        .iter()
        .map(|b| {
            let t = b.text.as_str();
            let begins = t.starts_with(['‘', '“', '«', '„']);
            let here = if open || begins {
                // Where one quote follows another without a word between them, it goes on.
                if !open && last == Words::Own {
                    now = introduced(before);
                }
                // Several paragraphs of one quote each begin with a sign, and only the last one ends with it.
                let (opens, closes) = (OPENS.find_iter(t).count(), CLOSES.find_iter(t).count());
                open = closes < opens.max(1);
                now
            } else {
                // One that begins in the middle and introduces a list goes on in the list.
                if ends_with_colon(t) && t.contains('“') {
                    let mut voices = Voices::of(t);
                    if voices.quotation(t.len()).is_some() {
                        now = voices.at(t.len());
                        open = true;
                    }
                }
                Words::Own
            };
            (before, last) = (t, here);
            here
        })
        .collect()
}

/// Which columns of a table hold what.
#[derive(Clone, Debug, Default)]
struct Columns {
    codes: Vec<usize>,
    rates: Vec<Rates>,
    /// Without titles only what cannot be anything else is a code.
    titled: bool,
}

#[derive(Clone, Debug)]
struct Rates {
    column: usize,
    /// The title says percent, so that `25` in the column does not have to.
    percent: bool,
    additional: bool,
}

impl Columns {
    fn of(titles: &[String]) -> Columns {
        let rate = |t: &str| RATE_COLUMN.is_match(t) && !CODE_COLUMN.is_match(t);
        let low = |t: &str| t.to_lowercase();
        Columns {
            codes: (0..titles.len()).filter(|i| CODE_COLUMN.is_match(&titles[*i])).collect(),
            rates: (0..titles.len())
                .filter(|i| rate(&titles[*i]))
                .map(|column| Rates {
                    column,
                    percent: titles[column].contains('%') || low(&titles[column]).contains("percent"),
                    additional: low(&titles[column]).contains("additional"),
                })
                .collect(),
            titled: titles.iter().any(|t| CODE_COLUMN.is_match(t)),
        }
    }

    /// For every table; some acts print the titles as its first row.
    fn all(text: &Text) -> Vec<Columns> {
        let mut out: Vec<Columns> = text.tables.iter().map(|t| Columns::of(&t.columns)).collect();
        let mut seen = vec![false; out.len()];
        for b in &text.blocks {
            let Some(t) = b.table.filter(|t| seen.get(*t) == Some(&false)) else { continue };
            seen[t] = true;
            let cells: Vec<String> = (0..b.cells.len()).map(|n| b.cell(n).to_string()).collect();
            let is_title =
                |c: &String| c.len() < 24 && CODE_COLUMN.is_match(c) && !c.contains(|c: char| c.is_ascii_digit());
            if !out[t].titled && cells.iter().any(is_title) {
                out[t] = Columns::of(&cells);
            }
        }
        out
    }
}

/// "Company | Definitive countervailing duty": the duties of the European Union against dumping and subsidies have a rate for
/// each producer, and none for the goods.
fn by_producer(text: &Text) -> Option<(f64, f64)> {
    static PRODUCER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^\W*(?:names? of )?(?:the )?(?:compan(?:y|ies)|(?:exporting )?producers?|exporters?|manufacturers?)\b")
            .expect("a pattern")
    });
    let rates: Vec<Option<Vec<usize>>> = text
        .tables
        .iter()
        .map(|t| {
            let rates: Vec<usize> = (0..t.columns.len()).filter(|i| RATE_COLUMN.is_match(&t.columns[*i])).collect();
            (t.columns.iter().any(|c| PRODUCER.is_match(c)) && !rates.is_empty()).then_some(rates)
        })
        .collect();
    let of_row = |b: &Block| -> Vec<f64> {
        let Some(Some(columns)) = b.table.filter(|_| b.binding && b.kind == Kind::Row).map(|t| &rates[t]) else {
            return Vec::new();
        };
        columns.iter().flat_map(|c| rate_in(&b.cell(*c).to_lowercase()).numbers()).collect()
    };
    let mut all: Vec<f64> = text.blocks.iter().flat_map(of_row).collect();
    all.sort_by(f64::total_cmp);
    all.first().copied().zip(all.last().copied()).filter(|(least, most)| least < most)
}

/// What a row of a table says.
#[derive(Default)]
struct Row {
    found: Vec<Found>,
    excepted: Vec<Found>,
    narrows: bool,
    rate: Option<Rate>,
    /// A line of the tariff with a heading of chapter 99.
    tariff: Option<Sentence>,
}

impl Row {
    fn read(b: &Block, columns: &Columns) -> Row {
        let at = |n: usize, f: Found| Found { at: f.at.start + b.cells[n].start..f.at.end + b.cells[n].start, ..f };
        let mut out = Row { narrows: true, ..Row::default() };
        let mut words = String::new();
        let mut rates: Vec<Rate> = Vec::new();
        for n in 0..b.cells.len() {
            let cell = b.cell(n);
            let sure = || {
                let found = codes::in_cell(cell);
                is_codes(cell) && found.iter().all(|f| f.ex || f.code.digits().len() >= 6)
            };
            if columns.codes.contains(&n) || (!columns.titled && sure()) {
                out.found.extend(codes::in_cell(cell).into_iter().map(|f| at(n, f)));
            } else if let Some(r) = columns.rates.iter().find(|r| r.column == n) {
                let number = cell.trim().parse::<f64>().is_ok();
                let words = format!(
                    "{}{cell}{}",
                    if r.additional { "additional " } else { "" },
                    if r.percent && number { " percent" } else { "" }
                );
                rates.push(match rate_in(&Low::of(&words).text) {
                    // Something comes on top, and these patterns do not know what.
                    Rate::NotStated if cell.contains(['+', '$', '€']) => Rate::Compound,
                    r => r,
                });
            } else {
                if !words.is_empty() {
                    words.push(' ');
                }
                words += cell;
                let (excepted, narrows) = described(cell);
                out.excepted.extend(excepted.into_iter().map(|f| at(n, f)));
                out.narrows &= narrows;
            }
        }
        let has_rates = !rates.is_empty();
        rates.retain(|r| *r != Rate::NotStated);
        // One duty for the friends of a country and another one for the rest: then the row alone does not say which.
        out.rate = match &rates[..] {
            [] => None,
            [first, rest @ ..] if rest.iter().all(|r| r == first) => Some(first.clone()),
            all => Some(Rate::Several(all.iter().flat_map(Rate::numbers).collect())),
        };
        let (own, goods): (Vec<Found>, Vec<Found>) = out.found.drain(..).partition(Found::is_national);
        out.found = goods;
        if !own.is_empty() {
            let mut s = Sentence::read(&words);
            s.says = match s.says {
                Says::Nothing | Says::LaysDown(_) if out.rate.is_some() => Says::LaysDown(Act::Duty),
                // "The duty provided in the applicable subheading" and nothing on top: such a heading takes goods out.
                Says::Nothing | Says::LaysDown(_) if has_rates => Says::Excepts,
                other => other,
            };
            s.rate = out.rate.clone().unwrap_or(Rate::NotStated);
            s.headings = own;
            s.text = b.text.clone();
            s.laying = 0..0;
            // The codes in its words say for which goods it holds.
            (out.found, out.excepted) = (s.codes.clone(), s.excepted.clone());
            out.tariff = Some(s);
        }
        out.narrows &= out.tariff.is_none() && !out.found.is_empty();
        out
    }
}

/// The codes that a description of goods takes out, and whether it only narrows its own goods with them. "Goods of 8542.31.00 are
/// excluded from this Annex" is no description but a rule, wherever it stands.
fn described(cell: &str) -> (Vec<Found>, bool) {
    static TAKEN_OUT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:excl(?:\.|uded\b)|exempt(?:ed)?\b|excepted\b|omitted\b)").expect("a pattern")
    });
    if !cell.contains(|c: char| c.is_ascii_digit()) {
        return (Vec::new(), true);
    }
    let (mut out, mut narrows) = (Vec::new(), true);
    for part in sentences(cell) {
        let own = &cell[part.clone()];
        let behind = behind_except(own);
        let all = codes::in_text(own);
        let named_before = all.iter().any(|f| !behind.iter().any(|b| b.at.start <= f.at.start));
        let rule = match Sentence::read(own).says {
            Says::Excepts | Says::TakesBack | Says::Deletes => !all.is_empty() || !behind.is_empty(),
            Says::Denies => named_before,
            _ => false,
        };
        narrows &= !rule;
        let taken = if rule || TAKEN_OUT.is_match(own) { all } else { Vec::new() };
        out.extend(
            behind.into_iter().chain(taken).map(|f| Found { at: f.at.start + part.start..f.at.end + part.start, ..f }),
        );
    }
    (out, narrows)
}

/// `Edible vegetables, except: 0713 10 peas`: in a table no word says that these are codes.
fn behind_except(cell: &str) -> Vec<Found> {
    static CUE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:except(?:ing)?|excluding|other than|with the exception of)\b").expect("a pattern")
    });
    static CODE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b[0-9]{4}(?:[ .\x{a0}][0-9]{2}){1,3}\b|\b[0-9]{4}\b|\b[0-9]{6}\b|\b[0-9]{8}\b")
            .expect("a pattern")
    });
    let Some(cue) = CUE.find(cell) else { return Vec::new() };
    CODE.find_iter(&cell[cue.end()..])
        .flat_map(|m| {
            codes::in_cell(m.as_str())
                .into_iter()
                .map(move |f| Found { at: cue.end() + m.start()..cue.end() + m.end(), ..f })
        })
        .collect()
}

/// The list that was filled last, and what it hangs on.
struct Filling {
    direct: Vec<usize>,
    table: Option<usize>,
    part: Option<usize>,
    list: usize,
}

impl Reading {
    pub fn of(text: &Text) -> Reading {
        let mut out = Reading {
            statements: Vec::new(),
            lists: Vec::new(),
            entries: Vec::new(),
            raises: None,
            by_producer: by_producer(text),
            undone: Vec::new(),
            mentions: Vec::new(),
            by_hs6: HashMap::new(),
            wide: Vec::new(),
            by_heading: HashMap::new(),
            items: Vec::new(),
            below: HashMap::new(),
        };
        let (intros, asides, words) = (intros(&text.blocks), asides(text), words(&text.blocks));
        let columns = Columns::all(text);
        // The last sentence of a block that ends with a colon.
        let mut introducing: HashMap<usize, usize> = HashMap::new();
        let mut filling: Option<Filling> = None;
        for (i, b) in text.blocks.iter().enumerate() {
            let above: Vec<usize> = intros[i].iter().filter_map(|b| introducing.get(b).copied()).collect();
            let statement = |at: Range<usize>, s: Sentence, row: bool| Statement {
                block: i,
                at,
                s,
                row,
                introduces: false,
                above: above.clone(),
                quoted: words[i] == Words::Inserted,
                aside: asides[i],
            };
            match b.kind {
                Kind::Row => {
                    let row = b.table.and_then(|t| columns.get(t)).map_or_else(Row::default, |c| Row::read(b, c));
                    out.mentions.extend(row.found.iter().chain(&row.excepted).map(|f| (i, f.clone())));
                    let mut direct = above.clone();
                    if let Some(s) = row.tariff {
                        direct.insert(0, out.statements.len());
                        out.statements.push(statement(0..b.text.len(), s, true));
                    }
                    if !row.found.is_empty() || !row.excepted.is_empty() {
                        let list = out.list(text, &mut filling, i, direct);
                        let Row { found, excepted, narrows, rate, .. } = row;
                        out.entries.push(Entry { block: i, found, excepted, narrows, rate, list });
                    }
                }
                Kind::Paragraph if is_codes(&b.text) => {
                    let start = mark(&b.text).map_or(0, |m| m.1);
                    let mut found = codes::in_cell(&b.text[start..]);
                    found.iter_mut().for_each(|f| f.at = f.at.start + start..f.at.end + start);
                    found.retain(|f| !f.is_national());
                    out.mentions.extend(found.iter().map(|f| (i, f.clone())));
                    if !found.is_empty() {
                        let list = out.list(text, &mut filling, i, above);
                        out.entries.push(Entry {
                            block: i,
                            found,
                            excepted: Vec::new(),
                            narrows: false,
                            rate: None,
                            list,
                        });
                    }
                }
                Kind::Paragraph => {
                    out.mentions
                        .extend(codes::in_text(&b.text).into_iter().filter(|f| !f.is_national()).map(|f| (i, f)));
                    let all = sentences(&b.text);
                    let last = all.len().saturating_sub(1);
                    let mut voices: Option<Voices> = None;
                    for (n, at) in all.into_iter().enumerate() {
                        let introduces = n == last && ends_with_colon(&b.text) && b.table.is_none();
                        let own = &b.text[at.clone()];
                        if !introduces && !RELEVANT.is_match(own) {
                            continue;
                        }
                        let mut s = Sentence::read(own);
                        // "The duty shall not apply to: (1) articles of steel, nor to those of copper"
                        let under = |says: Says| above.first().is_some_and(|a| out.statements[*a].s.says == says);
                        if n == 0
                            && !above.is_empty()
                            && (s.says == Says::Nothing || (s.says == Says::Denies && under(Says::Excepts)))
                        {
                            s = out.goes_on(text, &above, s);
                        }
                        if !b.binding {
                            s.says = Says::Nothing;
                        } else if let Some(aside) = asides[i].filter(|_| s.says.act().is_some()) {
                            s.says = Says::Reports;
                            let words: String = text.blocks[aside].text.chars().take(120).collect();
                            s.word = format!("the heading {words:?}");
                        } else if s.says.act().is_some() {
                            // The words that lay something down can stand in a quote that begins in this very paragraph. Those
                            // that a sentence above has given to an item stand there.
                            let by = match words[i] {
                                Words::Own if s.text == own => {
                                    voices.get_or_insert_with(|| Voices::of(&b.text)).at(at.start + s.laying.start)
                                }
                                by => by,
                            };
                            if by == Words::Others {
                                s.says = Says::Reports;
                                s.word = "the quotation marks around it".into();
                            }
                        }
                        let id = out.statements.len();
                        if introduces {
                            introducing.insert(i, id);
                        }
                        let (found, excepted) = (s.codes.clone(), s.excepted.clone());
                        out.statements.push(Statement { introduces, ..statement(at, s, false) });
                        if !found.is_empty() || !excepted.is_empty() {
                            let direct = std::iter::once(id).chain(above.iter().copied()).collect();
                            let list = out.list(text, &mut filling, i, direct);
                            out.entries.push(Entry { block: i, found, excepted, narrows: false, rate: None, list });
                        }
                    }
                }
                Kind::Heading(_) | Kind::Picture => {}
            }
        }
        out.link(text, &words);
        out.index();
        let counts = |s: &Statement| text.blocks[s.block].binding && s.aside.is_none();
        out.raises = out.statements.iter().position(|s| {
            counts(s)
                && matches!(s.s.says, Says::LaysDown(_) | Says::Nothing)
                && RAISES.find(&Low::of(&s.s.text).text).is_some_and(|m| !m.as_str().contains(" in "))
        });
        for (i, s) in out.statements.iter().enumerate().filter(|(_, s)| counts(s)) {
            let mut all = s.s.undoes.clone();
            if all.is_empty() && s.introduces {
                let items = out.below(i).iter().map(|b| out.statements[*b].s.text.as_str());
                all = undoes::found_in_items(&s.s.text, items);
            }
            if all.is_empty() {
                continue;
            }
            let low = &Low::of(&s.s.text).text;
            let is_done = (!STORY.is_match(low) || ACT.is_match(low))
                && (!(OTHER_ACT.is_match(low) || LAPSED.is_match(low)) || NOW.is_match(low));
            if is_done {
                out.undone.extend(all.into_iter().map(|u| (i, u)));
            }
        }
        out
    }

    /// The sentence with which the notice itself suspends or ends a measure, or puts it off, so that nobody can say from it alone
    /// what was in force on this day.
    pub fn undone_on(&self, day: Date) -> Option<usize> {
        self.undone.iter().find(|(_, u)| u.on(day)).map(|(i, _)| *i)
    }

    /// The sentences with which it says that a measure will end after this day.
    pub fn ends_after(&self, day: Date) -> impl Iterator<Item = usize> + '_ {
        let after = move |u: &Undoes| *u == Undoes::OneDay || matches!(u, Undoes::From(d) if *d > day);
        self.undone.iter().filter(move |(_, u)| after(u)).map(|(i, _)| *i)
    }

    /// The list that the codes of a block belong to: what hangs on the same sentences in the same table and annex is one list.
    fn list(&mut self, text: &Text, filling: &mut Option<Filling>, block: usize, direct: Vec<usize>) -> usize {
        let table = text.blocks[block].table;
        let part = text.parts.iter().rposition(|p| p.blocks.contains(&block));
        let same = |f: &&mut Filling| f.direct == direct && f.table == table && f.part == part;
        if let Some(f) = filling.as_mut().filter(same) {
            return f.list;
        }
        let list = self.lists.len();
        self.lists.push(List {
            part,
            titles: titles(text, block),
            direct: direct.clone(),
            linked: Vec::new(),
            excepting: Vec::new(),
            spoilt: None,
        });
        *filling = Some(Filling { direct, table, part, list });
        list
    }

    /// An item goes on from the sentence above it: "The Union shall apply the following duties: (1) 25 % on products listed in
    /// Annex II".
    fn goes_on(&self, text: &Text, above: &[usize], own: Sentence) -> Sentence {
        let mut whole = String::new();
        for a in above.iter().rev().map(|a| &self.statements[*a]) {
            whole += text.blocks[a.block].text[a.at.clone()].trim_end_matches(['”', '"', '’', ' ', ':']);
            whole += ", ";
        }
        let shift = Low::of(&whole).text.len();
        let read = Sentence::read(&(whole + &own.text));
        // Its goods and its exceptions are its own.
        Sentence {
            codes: own.codes,
            excepted: own.excepted,
            named: own.named,
            exceptions: own.exceptions,
            text: own.text,
            laying: 0..0,
            shift,
            ..read
        }
    }

    /// Finds for every list the sentences that speak about it from elsewhere, and whether one of them takes it out.
    fn link(&mut self, text: &Text, words: &[Words]) {
        for (i, s) in self.statements.iter().enumerate() {
            for h in s.s.headings.iter().filter(|h| h.to.is_none() && h.code.digits().len() > 4) {
                self.by_heading.entry(h.code.digits().to_string()).or_default().push(i);
            }
        }
        for n in 0..self.lists.len() {
            let l = self.linked(text, self.lists[n].clone(), words);
            self.lists[n] = l;
        }
    }

    fn linked(&self, text: &Text, mut l: List, words: &[Words]) -> List {
        let quote = |s: &Statement| text.blocks[s.block].text[s.at.clone()].to_string();
        for t in &l.titles {
            if PROPOSED.is_match(t) {
                l.spoilt = l.spoilt.or(Some((Says::Proposes, t.clone())));
            } else if EXCEPTIONS.is_match(t) && !ELIGIBLE.is_match(t) {
                l.spoilt = l.spoilt.or(Some((Says::Excepts, t.clone())));
            }
        }
        for s in l.direct.iter().map(|d| &self.statements[*d]) {
            if s.s.says.spoils() && l.spoilt.is_none() {
                l.spoilt = Some((s.s.says, quote(s)));
            }
        }
        let mut linked: BTreeSet<usize> = self.kin(&l.direct).into_iter().collect();
        if let Some(p) = l.part.map(|p| &text.parts[p]) {
            for (i, s) in self.statements.iter().enumerate() {
                // "Annex I" in words that are written into another act is the annex of that one, unless it is written there too.
                if s.quoted != (words[p.blocks.start] == Words::Inserted) {
                    continue;
                }
                let Some((_, at)) = s.s.parts.iter().find(|(n, _)| n.means(&p.name)) else { continue };
                match s.s.says {
                    Says::LaysDown(_) => {
                        linked.insert(i);
                    }
                    Says::Nothing if !s.s.begins.is_empty() && s.s.takes_effect && text.blocks[s.block].binding => {
                        linked.insert(i);
                    }
                    Says::Excepts if *at >= s.s.word_at && s.s.codes.is_empty() && !narrows(&s.s, *at) => {
                        l.spoilt = l.spoilt.or_else(|| Some((Says::Excepts, quote(s))));
                    }
                    Says::Excepts if *at >= s.s.word_at => l.excepting.push(i),
                    Says::TakesBack => l.spoilt = l.spoilt.or_else(|| Some((Says::TakesBack, quote(s)))),
                    _ => {}
                }
            }
        }
        linked.retain(|i| !l.direct.contains(i));
        l.linked = linked.into_iter().collect();
        l
    }

    /// Rows and laying sentences with the same heading of chapter 99.
    pub fn kin(&self, of: &[usize]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for h in of.iter().flat_map(|s| &self.statements[*s].s.headings).filter(|h| h.to.is_none()) {
            for i in self.by_heading.get(h.code.digits()).into_iter().flatten() {
                let s = &self.statements[*i];
                // Rows are about their own heading, and sentences that take goods out have lists of their own.
                if (s.row || s.s.says.act().is_some()) && !out.contains(i) && !of.contains(i) {
                    out.push(*i);
                }
            }
        }
        out
    }

    /// Every sentence and row about one heading of chapter 99.
    pub fn kin_of_heading(&self, digits: &str) -> Vec<usize> {
        self.by_heading.get(digits).cloned().unwrap_or_default()
    }

    /// The sentences that belong to this one, because they stand in the list that it introduces.
    pub fn below(&self, i: usize) -> &[usize] {
        self.below.get(&i).map_or(&[], Vec::as_slice)
    }

    /// The items of lists that are about other goods than these, with all that stands in them. In "(a) for goods of heading
    /// 8542: 10 percent; (b) for goods of heading 0801: 20 percent" the second rate says nothing about the first goods.
    pub fn apart(&self, hs: Hs6) -> Vec<usize> {
        let other = |i: &&usize| !self.statements[**i].s.codes.iter().any(|f| f.cover(hs).is_some());
        let mut out: Vec<usize> = Vec::new();
        for i in self.items.iter().filter(other) {
            out.push(*i);
            out.extend(self.below(*i));
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn index(&mut self) {
        let mut items: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, s) in self.statements.iter().enumerate() {
            for a in &s.above {
                self.below.entry(*a).or_default().push(i);
            }
            if let Some(above) = s.above.first().filter(|_| !s.s.codes.is_empty() && !s.s.all_goods) {
                items.entry(*above).or_default().push(i);
            }
        }
        // One item with codes beside others without any is no list by goods, unless the sentence above it has codes itself.
        items.retain(|above, all| all.len() > 1 || !self.statements[*above].s.codes.is_empty());
        self.items = items.into_values().flatten().collect();
        for (n, e) in self.entries.iter().enumerate() {
            for f in e.found.iter().chain(&e.excepted) {
                match f.code.hs6().filter(|_| f.to.is_none()) {
                    Some(hs) => self.by_hs6.entry(hs).or_default().push(n),
                    None => self.wide.push(n),
                }
            }
        }
        self.by_hs6.values_mut().chain([&mut self.wide]).for_each(|v| {
            v.sort_unstable();
            v.dedup();
        });
    }

    /// The entries that name goods under these six digits, whether they list them or take them out.
    pub fn entries_of(&self, hs: Hs6) -> Vec<&Entry> {
        let direct = self.by_hs6.get(&hs).into_iter().flatten().copied();
        let wide = self.wide.iter().copied().filter(|n| {
            let e = &self.entries[*n];
            e.found.iter().chain(&e.excepted).any(|f| f.cover(hs).is_some())
        });
        let mut all: Vec<usize> = direct.chain(wide).collect();
        all.sort_unstable();
        all.dedup();
        all.into_iter().map(|n| &self.entries[n]).collect()
    }

    /// Whether goods under a chapter, a heading or a code of six digits are named anywhere.
    pub fn names(&self, code: &str) -> bool {
        self.mentions.iter().any(|(_, f)| {
            let (from, to) = (f.code.digits(), f.to.as_ref().map(codes::Code::digits));
            !f.is_everything()
                && match to {
                    None => from.starts_with(code) || code.starts_with(from),
                    // Digits compare like the goods that they stand for, as long as both are cut to the same length.
                    Some(to) => {
                        let n = from.len().min(to.len()).min(code.len());
                        from[..n] <= code[..n] && code[..n] <= to[..n]
                    }
                }
        })
    }

    /// Every block that names goods under these six digits in whatever way.
    pub fn mentions_of(&self, hs: Hs6) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .mentions
            .iter()
            .filter(|(_, f)| !f.is_everything() && f.cover(hs).is_some())
            .map(|(b, _)| *b)
            .collect();
        out.dedup();
        out
    }
}

impl Entry {
    /// How much of the goods under six digits it lists. `None` if it does not, or takes all of them out again.
    pub fn cover(&self, hs: Hs6) -> Option<Cover> {
        let listed = self.found.iter().filter_map(|f| f.cover(hs)).max()?;
        match self.takes_out(hs) {
            Some(Cover::Whole) => None,
            Some(Cover::Part) => Some(Cover::Part),
            None => Some(listed),
        }
    }

    /// Whether it takes these goods out, all of them or some.
    pub fn takes_out(&self, hs: Hs6) -> Option<Cover> {
        self.excepted.iter().filter_map(|f| f.cover(hs)).max()
    }
}

/// The titles over a block that belong to it alone: those inside of its annex and the one of the annex, or the last ones above.
fn titles(text: &Text, block: usize) -> Vec<String> {
    let start = text.parts.iter().rfind(|p| p.blocks.contains(&block)).map_or(0, |p| p.blocks.start);
    let mut out = Vec::new();
    let mut depth = u8::MAX;
    for b in text.blocks[start..block].iter().rev() {
        if let Kind::Heading(d) = b.kind
            && d < depth
            && (start > 0 || d > 1)
        {
            out.push(b.text.clone());
            depth = d;
        }
    }
    if let Some(t) = text.blocks[block].table.map(|t| &text.tables[t]) {
        out.extend(t.columns.iter().filter(|c| PROPOSED.is_match(c)).cloned());
    }
    out
}
