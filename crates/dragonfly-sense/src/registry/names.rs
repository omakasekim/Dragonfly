//! When two names are the same, and when they are only alike.

use std::collections::HashMap;

use any_ascii::any_ascii;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use super::{Entry, EntryKind, NameKind, Number};

/// Signs that nobody sees. They come along when a name is copied.
fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// Two names with the same key are the same name. Case, white space and invisible signs do not count, and a letter with an
/// accent is the same whether it is written as one sign or as two. Everything else counts.
pub fn exact_key(text: &str) -> String {
    let visible: String = text.nfc().filter(|c| !is_invisible(*c)).collect();
    visible.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Letters and digits alone, in Latin script and without accents: for likeness, not for a match.
pub(crate) fn plain_key(text: &str) -> String {
    let visible: String =
        text.chars().filter(|c| !is_invisible(*c) && !matches!(c, '\'' | '’' | '‘' | '`' | 'ʼ' | 'ʻ')).collect();
    let ascii = any_ascii(&visible).to_ascii_lowercase().replace('\'', "");
    let mut out: Vec<String> = Vec::new();
    let mut single = false;
    for w in ascii.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()) {
        // S.A. is SA, and J. P. Morgan is JP Morgan.
        match out.last_mut().filter(|_| single && w.len() == 1) {
            Some(last) => last.push_str(w),
            None => out.push(w.to_string()),
        }
        single = w.len() == 1;
    }
    out.join(" ")
}

fn is_latin(c: char) -> bool {
    matches!(c, 'a'..='z' | 'A'..='Z' | 'ª' | 'º' | '\u{c0}'..='\u{2ff}' | '\u{1d00}'..='\u{1dbf}' | '\u{1e00}'..='\u{1eff}' | '\u{2c60}'..='\u{2c7f}' | '\u{a720}'..='\u{a7ff}' | '\u{fb00}'..='\u{fb06}' | '\u{ff21}'..='\u{ff3a}' | '\u{ff41}'..='\u{ff5a}')
}

/// Whether it has letters of another script than the Latin one.
pub(super) fn is_other_script(text: &str) -> bool {
    text.chars().any(|c| c.is_alphabetic() && !is_latin(c))
}

/// A word of Latin and other letters: nobody writes so, except to deceive or by accident.
fn has_look_alikes(text: &str) -> bool {
    let twin = |c: char| matches!(c, '\u{370}'..='\u{52f}');
    text.split(|c: char| !c.is_alphabetic()).any(|w| w.chars().any(is_latin) && w.chars().any(twin))
}

fn writes_no_vowels(text: &str) -> bool {
    text.chars().any(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'))
}

/// What is left of a name in a script without vowels.
fn skeleton(plain: &str) -> String {
    let mut out = String::new();
    for c in plain.chars().filter(|c| !matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y' | 'w')) {
        if !out.ends_with(c) {
            out.push(c);
        }
    }
    out
}

/// Words that say of what kind a firm is, and not which one.
fn is_legal_form(word: &str) -> bool {
    matches!(
        word,
        "ab" | "ag"
            | "ao"
            | "as"
            | "bv"
            | "co"
            | "company"
            | "corp"
            | "corporation"
            | "eood"
            | "fze"
            | "fzco"
            | "gmbh"
            | "inc"
            | "incorporated"
            | "jsc"
            | "kft"
            | "limited"
            | "llc"
            | "llp"
            | "ltd"
            | "nv"
            | "oao"
            | "ojsc"
            | "ooo"
            | "oy"
            | "pao"
            | "pjsc"
            | "plc"
            | "pte"
            | "pty"
            | "pvt"
            | "sa"
            | "sal"
            | "sarl"
            | "sas"
            | "sia"
            | "sl"
            | "spa"
            | "sro"
            | "srl"
            | "the"
            | "uab"
            | "zao"
    )
}

/// In what a name in a list differs from the one that was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Likeness {
    PunctuationOrAccents,
    /// The same, but the list itself calls this alias weak: vague or common.
    WeakAlias,
    /// The same, in letters other than Latin.
    OtherScript,
    /// It looks the same and has letters of another script in it.
    LookAlikeLetters,
    /// LLC, Ltd, OOO and the like.
    LegalForm,
    WordOrder,
    /// From one script into another there are many ways.
    Transliteration,
    /// All words of the one are in the other.
    Contained,
    Spelling,
}

/// An entry with a name that is like the one that was asked for. It is not a match: only a human or another source can say
/// whether it is the same one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Near {
    pub entry_id: String,
    pub kind: EntryKind,
    /// The name by which it is listed.
    pub listed_as: String,
    /// The name that is like the one asked for, as it stands in the list.
    pub name: String,
    pub how: Likeness,
    /// From 0 to 1: how much of the letters is the same, after accents and other scripts were written in plain Latin letters.
    pub similarity: f64,
}

/// The names of a list, ready for being searched.
#[derive(Clone, Debug, Default)]
pub(super) struct Index {
    /// By exact key: entry and name. Only the names that can be a match.
    exact: HashMap<String, Vec<u32>>,
    plain: Vec<Plain>,
}

#[derive(Clone, Debug)]
struct Plain {
    entry: u32,
    name: u32,
    key: String,
}

impl Index {
    pub(super) fn new(entries: &[Entry]) -> Index {
        let mut out = Index::default();
        for (e, entry) in entries.iter().enumerate() {
            for (n, name) in entry.names.iter().enumerate() {
                for text in [Some(&name.text), name.turned.as_ref()].into_iter().flatten() {
                    if matches!(name.kind, NameKind::Primary | NameKind::Alias) {
                        let all = out.exact.entry(exact_key(text)).or_default();
                        if all.last() != Some(&(e as u32)) {
                            all.push(e as u32);
                        }
                    }
                }
                // Turned round it has the same words, so one of the two is enough here.
                let text = name.turned.as_ref().filter(|t| !t.contains(',')).unwrap_or(&name.text);
                out.plain.push(Plain { entry: e as u32, name: n as u32, key: plain_key(text) });
            }
        }
        out
    }

    /// The entries that have exactly this name.
    pub(super) fn exactly(&self, key: &str) -> &[u32] {
        self.exact.get(key).map_or(&[], Vec::as_slice)
    }

    /// The entries with a name like this one, most alike first, each once; and how many there are in all.
    pub(super) fn near(
        &self,
        entries: &[Entry],
        query: &str,
        most: usize,
        leave_out: &dyn Fn(u32) -> bool,
    ) -> (Vec<Near>, usize) {
        let q = Query::new(query);
        if q.words.is_empty() {
            return (Vec::new(), 0);
        }
        let mut best: HashMap<u32, (Likeness, f64, u32)> = HashMap::new();
        for p in &self.plain {
            let name = &entries[p.entry as usize].names[p.name as usize];
            let Some((how, similarity)) = q.compare(&p.key, &name.text, name.kind) else { continue };
            let better = |old: &(Likeness, f64, u32)| (how, -similarity) < (old.0, -old.1);
            if best.get(&p.entry).is_none_or(better) {
                best.insert(p.entry, (how, similarity, p.name));
            }
        }
        best.retain(|e, _| !leave_out(*e));
        let count = best.len();
        let mut all: Vec<_> = best.into_iter().collect();
        all.sort_by(|(e, a), (f, b)| a.0.cmp(&b.0).then(b.1.total_cmp(&a.1)).then(e.cmp(f)));
        let near = all.into_iter().take(most).map(|(e, (how, similarity, n))| {
            let entry = &entries[e as usize];
            Near {
                entry_id: entry.id.clone(),
                kind: entry.kind,
                listed_as: entry.title().to_string(),
                name: entry.names[n as usize].text.clone(),
                how,
                similarity: (similarity * 1000.0).round() / 1000.0,
            }
        });
        (near.collect(), count)
    }
}

struct Query {
    exact: String,
    plain: String,
    words: Vec<String>,
    sorted: Vec<String>,
    /// The words without those for the kind of firm, sorted.
    core: Vec<String>,
    other_script: bool,
    look_alikes: bool,
    /// The skeletons of the words, if the script has no vowels.
    skeletons: Option<Vec<String>>,
}

fn words(plain: &str) -> Vec<String> {
    plain.split(' ').filter(|w| !w.is_empty()).map(str::to_string).collect()
}

fn sorted(mut words: Vec<String>) -> Vec<String> {
    words.sort();
    words
}

fn core(words: &[String]) -> Vec<String> {
    words.iter().filter(|w| !is_legal_form(w)).cloned().collect()
}

fn alike(a: &str, b: &str) -> f64 {
    strsim::normalized_damerau_levenshtein(a, b)
}

/// Whether two texts can be this much alike at all, by their lengths.
fn can_be(a: usize, b: usize, least: f64) -> bool {
    a.min(b) as f64 >= least * a.max(b) as f64
}

impl Query {
    /// Longer names than this are not in any list.
    const LONGEST: usize = 500;
    const ENOUGH: f64 = 0.85;

    fn new(text: &str) -> Query {
        let text: String = text.chars().take(Self::LONGEST).collect();
        let plain: String = plain_key(&text).chars().take(Self::LONGEST).collect();
        let words = words(&plain);
        let skeletons = writes_no_vowels(&text)
            .then(|| sorted(words.iter().map(|w| skeleton(w)).filter(|s| !s.is_empty()).collect()));
        Query {
            exact: exact_key(&text),
            sorted: sorted(words.clone()),
            core: sorted(core(&words)),
            other_script: is_other_script(&text),
            look_alikes: has_look_alikes(&text),
            words,
            plain,
            skeletons,
        }
    }

    fn compare(&self, plain: &str, name: &str, kind: NameKind) -> Option<(Likeness, f64)> {
        use Likeness::*;
        if plain == self.plain {
            let how = if exact_key(name) == self.exact {
                match kind {
                    NameKind::WeakAlias => WeakAlias,
                    NameKind::OtherScript => OtherScript,
                    // That is a match, and stands there.
                    NameKind::Primary | NameKind::Alias => return None,
                }
            } else if self.look_alikes || has_look_alikes(name) {
                LookAlikeLetters
            } else if self.other_script != is_other_script(name) {
                Transliteration
            } else {
                PunctuationOrAccents
            };
            return Some((how, 1.0));
        }
        let theirs = words(plain);
        if theirs.is_empty() {
            return None;
        }
        let similarity = || alike(&self.plain, plain);
        let across = |how| if self.other_script != is_other_script(name) { Transliteration } else { how };
        if theirs.len() == self.words.len() && sorted(theirs.clone()) == self.sorted {
            return Some((across(WordOrder), 1.0));
        }
        let their_core = sorted(core(&theirs));
        if !self.core.is_empty() && their_core == self.core {
            return Some((across(LegalForm), similarity()));
        }
        if let Some(mine) = &self.skeletons {
            let all = sorted(theirs.iter().map(|w| skeleton(w)).filter(|s| !s.is_empty()).collect());
            if !is_other_script(name) && mine.len() >= 2 && *mine == all {
                return Some((Transliteration, similarity()));
            }
        }
        let long = |w: &[String]| w.iter().map(String::len).sum::<usize>() >= 4;
        if can_be(self.plain.len(), plain.len(), Self::ENOUGH) && plain.len() >= 5 {
            let s = similarity();
            if s >= Self::ENOUGH {
                return Some((across(Spelling), s));
            }
        }
        let within =
            |few: &[String], many: &[String]| !few.is_empty() && long(few) && few.iter().all(|w| many.contains(w));
        // One word of the list inside a long question would be found by accident all the time.
        if within(&self.core, &theirs) || (their_core.len() >= 2 && within(&their_core, &self.words)) {
            return Some((across(Contained), similarity()));
        }
        let like = |w: &String| {
            theirs.iter().any(|t| w == t || (w.len() >= 4 && can_be(w.len(), t.len(), 0.8) && alike(w, t) >= 0.8))
        };
        (self.core.len() >= 2 && self.core.iter().all(like)).then(|| (across(Spelling), similarity()))
    }
}

/// A question for a number, with the kind if there is one before it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NumberQuery {
    group: Option<&'static str>,
    key: String,
}

/// What people and lists call a kind of number, and to which group it belongs.
const GROUPS: [(&str, &[&str]); 9] = [
    ("imo", &["imo", "vessel registration"]),
    ("passport", &["passport"]),
    ("tax", &["tax", "taxid", "inn", "vat", "euvat", "fiscal", "nit", "rfc", "r.f.c.", "ruc"]),
    ("swift", &["swift", "bic", "swiftbic"]),
    ("mmsi", &["mmsi"]),
    ("wallet", &["digital currency", "wallet", "xbt", "btc", "eth", "usdt"]),
    ("tail", &["tail number", "aircraft"]),
    ("person", &["national id", "identification", "identifier", "cedula", "curp", "c.u.r.p.", "d.n.i.", "ssn"]),
    (
        "registration",
        &["regist", "regnumber", "company number", "company no", "ogrn", "uscc", "credit code", "license", "licence"],
    ),
];

fn group(kind: &str) -> Option<&'static str> {
    let kind = kind.to_lowercase();
    let whole = |w: &str| kind.split(|c: char| !c.is_alphanumeric() && c != '.').any(|k| k == w);
    let has = |w: &str| if w.len() > 4 { kind.contains(w) } else { whole(w) };
    GROUPS.iter().find(|(_, words)| words.iter().any(|w| has(w))).map(|(g, _)| *g)
}

fn number(text: &str) -> String {
    text.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_uppercase()).collect()
}

fn digits(text: &str) -> usize {
    text.bytes().filter(u8::is_ascii_digit).count()
}

/// Reads `IMO 9562233`, `tax id 7704734000` or a number alone. Seven digits alone are taken for the number of a ship.
pub(super) fn number_query(text: &str) -> Option<NumberQuery> {
    let text = exact_key(text);
    // Without a digit it is a name.
    let first = text.find(|c: char| c.is_ascii_digit())?;
    // The letters that touch the digits belong to the number, as in P04581926, unless they name its kind.
    let start = text[..first].rfind([' ', ':', '#']).map_or(0, |i| i + 1);
    let (kind, value) = match text[start..].strip_prefix("imo") {
        Some(rest) => ("imo", rest.trim_start_matches([':', ' ', '-'])),
        None => (text[..start].trim(), &text[start..]),
    };
    let key = number(value);
    // Words with a number in them are a name, and few digits are found everywhere.
    if value.contains(' ') && value.split(' ').any(|w| digits(w) == 0) || digits(&key) < 5 || key.len() > 100 {
        return None;
    }
    let group = match (kind, group(kind)) {
        ("", _) if key.len() == 7 && digits(&key) == 7 => Some("imo"),
        ("", _) => None,
        (_, Some(g)) => Some(g),
        // It names something that we do not know: then it is no number that we can look up.
        (_, None) => return None,
    };
    Some(NumberQuery { group, key })
}

impl NumberQuery {
    pub(super) fn is(&self, n: &Number) -> bool {
        let same = || {
            // Some lists put several numbers and their country into one field.
            number(&n.value) == self.key
                || n.value.split([' ', ',', ';', '/', '(', ')', ':']).any(|p| number(p) == self.key)
        };
        (self.group.is_none() || self.group == group(&n.kind)) && same()
    }

    /// The seventh digit of the number of a ship is made of the six others.
    pub(super) fn is_impossible_ship(&self) -> bool {
        let d: Vec<u32> = self.key.chars().filter_map(|c| c.to_digit(10)).collect();
        self.group == Some("imo") && (d.len() != 7 || (0..6).map(|i| d[i] * (7 - i as u32)).sum::<u32>() % 10 != d[6])
    }
}
