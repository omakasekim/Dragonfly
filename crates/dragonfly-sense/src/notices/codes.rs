//! Codes of goods, as notices print them: `8541.42.00` in the United States, `8703 80 10` in the European Union, `850760`
//! in the lists of the export controls, whole headings and chapters, and all of it in ranges.

use std::fmt;
use std::ops::Range;
use std::sync::LazyLock;

use dragonfly_core::{Failure, Hs6};
use regex::Regex;
use serde::{Deserialize, Serialize};

/// A chapter (2 digits), a heading (4), a subheading of the Harmonized System (6), or a line that a country has put below
/// it (8 or 10).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Code(String);

/// What a code of a notice says about a code of six digits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Cover {
    /// Only some of the goods under the six digits.
    Part,
    Whole,
}

impl Code {
    pub fn digits(&self) -> &str {
        &self.0
    }

    /// The chapters 98 and 99 name no goods. In 99 the United States put the headings of their extra duties.
    pub fn is_national(&self) -> bool {
        self.0.starts_with("98") || self.0.starts_with("99")
    }

    /// The first six digits, if it has so many and they name goods.
    pub fn hs6(&self) -> Option<Hs6> {
        self.0.get(..6)?.parse().ok()
    }

    /// Both the United States and the European Union write 00 behind six digits that they have not divided any further, so
    /// that `8541.42.00` is all of 854142.
    pub fn cover(&self, hs: Hs6) -> Option<Cover> {
        let hs = hs.as_str();
        if hs.starts_with(&self.0) {
            return Some(Cover::Whole);
        }
        let below = self.0.strip_prefix(hs)?;
        Some(if below.bytes().all(|b| b == b'0') { Cover::Whole } else { Cover::Part })
    }
}

impl TryFrom<String> for Code {
    type Error = Failure;
    fn try_from(s: String) -> Result<Code, Failure> {
        if matches!(s.len(), 2 | 4 | 6 | 8 | 10) && s.bytes().all(|b| b.is_ascii_digit()) {
            Ok(Code(s))
        } else {
            Err(Failure(format!("{:?} is no code of goods", s.chars().take(40).collect::<String>())))
        }
    }
}

impl From<Code> for String {
    fn from(c: Code) -> String {
        c.0
    }
}

/// Digits alone.
impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&self.0)
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A code in a text, or all codes from one to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub code: Code,
    /// The last one of a range.
    pub to: Option<Code>,
    /// Where it stands, in bytes.
    pub at: Range<usize>,
    /// `ex 8703 80 10`: only some of the goods under the code.
    pub ex: bool,
}

impl Found {
    pub fn cover(&self, hs: Hs6) -> Option<Cover> {
        let cover = match &self.to {
            None => self.code.cover(hs)?,
            Some(to) => {
                let fill = |c: &Code, with: char| {
                    let mut s = c.0.clone();
                    s.extend(std::iter::repeat_n(with, 10 - s.len()));
                    s
                };
                let (low, high) = (fill(&self.code, '0'), fill(to, '9'));
                let (first, last) = (format!("{hs}0000"), format!("{hs}9999"));
                if low <= first && last <= high {
                    Cover::Whole
                } else if low <= last && first <= high {
                    Cover::Part
                } else {
                    return None;
                }
            }
        };
        Some(if self.ex { Cover::Part } else { cover })
    }

    /// "Chapters 1 to 97": the whole tariff, so nothing in particular.
    pub fn is_everything(&self) -> bool {
        self.to.as_ref().is_some_and(|to| self.code.0 == "01" && to.0.as_str() >= "96")
    }

    pub fn is_national(&self) -> bool {
        self.code.is_national()
    }

    /// Whether both name some of the same goods. A range is taken by its first and its last code.
    pub fn overlaps(&self, other: &Found) -> bool {
        let ends = |f: &Found| [Some(f.code.clone()), f.to.clone()].into_iter().flatten().collect::<Vec<_>>();
        ends(self).iter().any(|a| ends(other).iter().any(|b| a.0.starts_with(&b.0) || b.0.starts_with(&a.0)))
    }
}

/// `7206.10`, `8541.42.00`, `6307.90.9842`, `8504.40.95.10`.
const DOTTED: &str = r"[0-9]{4}\.[0-9]{2}(?:\.[0-9]{2}(?:[0-9]{2})?(?:\.[0-9]{2})?)?";
/// `8703 80 10`, with any kind of space.
const SPACED: &str = r"[0-9]{4}(?:[ \x{a0}\x{2009}\x{202f}][0-9]{2}){1,3}";
const PLAIN: &str = r"[0-9]{10}|[0-9]{8}|[0-9]{6}|[0-9]{4}";
/// `31 05`: a heading in pairs of digits, as the Official Journal prints one now and then. Never two chapters.
const PAIRS: &str = r"[0-9]{2}(?:[ \x{a0}\x{2009}\x{202f}][0-9]{2}){1,4}";

static DOTTED_CODE: LazyLock<Regex> = LazyLock::new(|| Regex::new(DOTTED).expect("a pattern"));

/// What stands before codes that could be something else.
static CUE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:chapters?|(?:sub)?headings?|(?:cn|taric|hs|hts|htsus|hts-6|hts-8|hts-10|nc|schedule b|tariff)(?:/[a-z]+)?[\s\x{a0}]+(?:codes?|numbers?|nos?\.?|items?|lines?)|cn|taric)[\s\x{a0}]*:?[\s\x{a0}]*",
    )
    .expect("a pattern")
});

static CODE_HERE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"^[\s\x{{a0}}]*["“”‘’'(]*[\s\x{{a0}}]*(?P<ex>(?i:ex)[\s\x{{a0}}]*)?(?P<code>{DOTTED}|{SPACED}|{PLAIN}|{PAIRS}|[0-9]{{1,2}})"#
    ))
    .expect("a pattern")
});

/// What stands between two codes of a list, and whether it makes a range of them.
static BETWEEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^["“”‘’')*]*[\s\x{a0}]*(?:(?P<range>(?i:through|to|until)\b|[-–—])|(?:[,;/][\s\x{a0}"“”‘’']*(?:(?i:and|or)\b)?|(?i:and|or|and/or)\b))[\s\x{a0}]*(?i:(?:in|of|under|from|sub|the)?[\s\x{a0}]*(?:sub)?(?:headings?|chapters?)\b[\s\x{a0}]*)?"#,
    )
    .expect("a pattern")
});

fn digits(s: &str) -> String {
    s.chars().filter(char::is_ascii_digit).collect()
}

fn code(s: &str) -> Option<Code> {
    let mut d = digits(s);
    if d.len() == 1 {
        d.insert(0, '0');
    }
    let fits = matches!(d.len(), 2 | 4 | 6 | 8 | 10) && !d.starts_with("00") && !d.starts_with("77");
    fits.then_some(Code(d))
}

/// Whether what stands around makes a number out of it: `$1234.56`, `1,234.56`, `2634.10(b)` of a law, `7206.10 percent`.
fn is_number(text: &str, at: &Range<usize>) -> bool {
    let (before, after) = (&text[..at.start], &text[at.end..]);
    let tail = before.trim_end();
    before.ends_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '$' | '€' | '£'))
        || tail.ends_with(['$', '€', '£', '§'])
        || ["CFR", "U.S.C.", "USC", "part", "parts", "section", "sections", "EUR", "USD"].iter().any(|w| {
            tail.strip_suffix(w).is_some_and(|b| !b.ends_with(char::is_alphanumeric)) && before.len() > tail.len()
        })
        || after.starts_with(|c: char| c.is_ascii_digit() || c == '%')
        || after.strip_prefix(['.', ',']).is_some_and(|a| a.starts_with(|c: char| c.is_ascii_digit()))
        || ["percent", "per cent", "%", "million", "billion", "USD", "EUR", "tonnes", "kg"]
            .iter()
            .any(|w| after.trim_start().starts_with(w))
}

/// What so few digits can be that they are no heading.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Chapters {
    No,
    /// `07` in a column of codes. A single digit there is the number of a line, or what is left of a longer code.
    TwoDigits,
    /// Behind the word "chapter".
    Any,
}

/// The codes in a list that begins at a place of the text.
fn list(text: &str, from: usize, mut chapters: Chapters, out: &mut Vec<Found>) -> usize {
    let mut at = from;
    let mut range = false;
    loop {
        let Some(c) = CODE_HERE.captures(&text[at..]) else { return at };
        let m = c.name("code").expect("it is in the pattern");
        let here = at + m.start()..at + m.end();
        let fits = match digits(m.as_str()).len() {
            1 => chapters == Chapters::Any,
            2 => chapters >= Chapters::TwoDigits,
            _ => true,
        };
        let Some(code) = code(m.as_str()).filter(|_| fits && !is_number(text, &here)) else { return at };
        match out.last_mut().filter(|l| range && l.to.is_none() && l.code < code) {
            Some(last) => {
                last.at.end = here.end;
                last.to = Some(code);
            }
            None => out.push(Found { code, to: None, at: here.clone(), ex: c.name("ex").is_some() }),
        }
        at = here.end;
        let Some(b) = BETWEEN.captures(&text[at..]) else { return at };
        let next = at + b.get(0).expect("the whole match").end();
        if !CODE_HERE.is_match(&text[next..]) {
            return at;
        }
        range = b.name("range").is_some();
        let word = b.get(0).expect("the whole match").as_str().to_ascii_lowercase();
        if word.contains("chapter") {
            chapters = Chapters::Any;
        } else if word.contains("heading") {
            chapters = Chapters::No;
        }
        at = next;
    }
}

/// The codes in running text. Digits with points stand for themselves; others count only behind a word that says what they
/// are, such as `heading`, `chapter` or `CN code`.
pub fn in_text(text: &str) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    let mut at = 0;
    let (mut cue, mut dotted) = (CUE.find(text), DOTTED_CODE.find(text));
    loop {
        // What was found further on still stands there. Looking for it again each time would take for ever in a long text.
        if cue.is_some_and(|c| c.start() < at) {
            cue = CUE.find_at(text, at);
        }
        if dotted.is_some_and(|d| d.start() < at) {
            dotted = DOTTED_CODE.find_at(text, at);
        }
        let (from, chapters) = match (cue, dotted) {
            (Some(c), Some(d)) if d.start() < c.end() => (d.start(), Chapters::No),
            (Some(c), _) if c.as_str().to_ascii_lowercase().starts_with("chapter") => (c.end(), Chapters::Any),
            (Some(c), _) => (c.end(), Chapters::No),
            (None, Some(d)) => (d.start(), Chapters::No),
            (None, None) => break,
        };
        let before = out.len();
        // The word `ex` before digits with points belongs to them.
        let start = match text[..from].trim_end().strip_suffix("ex") {
            Some(b) if b.len() >= at && !b.ends_with(char::is_alphanumeric) => b.len(),
            _ => from,
        };
        let end = list(text, start, chapters, &mut out);
        // Whatever was there, it goes on behind it and never at the same place again.
        at = if out.len() > before {
            end
        } else {
            dotted.map_or(from, |d| if d.start() <= from { d.end() } else { from })
        };
        if at >= text.len() {
            break;
        }
    }
    out
}

/// The codes in a cell under a title that says that codes stand there. If there is more than codes in it, only what counts
/// in running text counts here.
pub fn in_cell(cell: &str) -> Vec<Found> {
    let mut out = Vec::new();
    let start = cell.len() - cell.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{a0}' || c == '*').len();
    let end = list(cell, start, Chapters::TwoDigits, &mut out);
    let rest = &cell[end.min(cell.len())..];
    let sign = |c: char| {
        c.is_whitespace()
            || c.is_ascii_digit()
            || matches!(c, '\u{a0}' | '"' | '“' | '”' | '‘' | '’' | '*' | '.' | ',' | ';' | '(' | ')')
    };
    // The number of a footnote can follow. More digits are the rest of something that nobody has understood, and behind a
    // chapter every digit without brackets is.
    let chapter = out.last().is_some_and(|l| l.to.as_ref().unwrap_or(&l.code).0.len() == 2);
    let note = digits(rest).len();
    let whole = rest.chars().all(sign) && note <= if chapter && !rest.contains('(') { 0 } else { 2 };
    if whole && !out.is_empty() { out } else { in_text(cell) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(found: Vec<Found>) -> Vec<String> {
        let one = |f: Found| {
            let to = f.to.map_or(String::new(), |t| format!("-{t}"));
            format!("{}{}{to}", if f.ex { "ex " } else { "" }, f.code)
        };
        found.into_iter().map(one).collect()
    }

    #[test]
    fn codes_in_running_text() {
        for (text, codes) in [
            ("(1) 8541.42.00", vec!["85414200"]),
            ("products of ex8541.42.00 and ex 8541.43.00", vec!["ex 85414200", "ex 85414300"]),
            ("CN codes ex8541 42 00 and ex 8542", vec!["ex 85414200", "ex 8542"]),
            ("headings 31 05 and 72 08, and chapters 84 and 85", vec!["3105", "7208", "84", "85"]),
            ("ex $8541.42 and ex8541.42.00.1.2 and complex 8541.42.00", vec!["85414200"]),
            (
                "described in statistical reporting numbers 6307.90.9842 or 6307.90.9844",
                vec!["6307909842", "6307909844"],
            ),
            ("in item (i), by deleting “2804.61.0000 Silicon” and 8504.40.95.10", vec!["2804610000", "8504409510"]),
            (
                "defined at the 6-digit level as: 7206.10 through 7216.50, 7216.99 through 7301.10, 7302.10, and 7304.10 through \
                 7306.90, including",
                vec!["720610-721650", "721699-730110", "730210", "730410-730690"],
            ),
            ("Except for products described in headings 9903.05.02-9903.05.09, articles", vec!["99030502-99030509"]),
            ("`headings 8524 to 8528' means any HS code", vec!["8524-8528"]),
            ("HTS-6 codes 730424, 731100, and 870520 are listed", vec!["730424", "731100", "870520"]),
            ("these seven HTS-6 Codes 730424 and 761300 to supplement no. 4", vec!["730424", "761300"]),
            (
                "falling under CN code ex 8703 80 10 (TARIC code 8703 80 10 10) and originating",
                vec!["ex 87038010", "8703801010"],
            ),
            ("CN codes 3105 20, 3105 30 and 3105\u{a0}90:", vec!["310520", "310530", "310590"]),
            ("tonnes of potassium chloride of CN 3104 20 between 10 July", vec!["310420"]),
            ("of heading 8471 or heading 8473, and of chapters 84 and 85", vec!["8471", "8473", "84", "85"]),
            ("under chapters 1 to 97 of the tariff schedule", vec!["01-97"]),
            ("a provision of chapter 98 of the HTSUS, except for goods under subheadings 9802.00.40, 9802.00.50", {
                vec!["98", "98020040", "98020050"]
            }),
            ("(classifiable in subheading 0805.90.01);", vec!["08059001"]),
            ("“590500,” “840710,” 1234", vec![]),
        ] {
            assert_eq!(show(in_text(text)), codes, "{text}");
        }
    }

    #[test]
    fn numbers_that_are_no_codes() {
        for text in [
            "$1234.56 and € 8541.42",
            "an import value of 1,234.56 or 8541.42 percent, or 7206.10%",
            "5 CFR 2634.10 and section 1702.10 and 19 U.S.C. 2411.10",
            "Regulation (EU) 2016/1037 of 8 June 2016, 85 FR 43292, on 30.6.2016",
            "code 12345 and heading 3 of the form",
            "8541.423 and 98541.42",
        ] {
            assert_eq!(show(in_text(text)), Vec::<String>::new(), "{text}");
        }
    }

    #[test]
    fn codes_in_cells() {
        for (cell, codes) in [
            ("250830", vec!["250830"]),
            ("0710 40 00", vec!["07104000"]),
            ("ex 8419 89 98 or 8419 89 10", vec!["ex 84198998", "84198910"]),
            ("Ex 07", vec!["ex 07"]),
            ("01", vec!["01"]),
            ("“9903.91.01", vec!["99039101"]),
            ("8541.42.00 (1)", vec!["85414200"]),
            ("HTSUS 8716.39.0090", vec!["8716390090"]),
            ("25", vec!["25"]),
            ("07", vec!["07"]),
            ("07 (1)", vec!["07"]),
            // From Annex II to Regulation (EU) 2025/1227: a part of heading 3105 and not of chapter 31.
            ("Ex31 05", vec!["ex 3105"]),
            ("31 05 10 00", vec!["31051000"]),
            ("31 5", vec![]),
            ("8541.42.00 12", vec!["85414200"]),
            ("8541.42.00 123", vec!["85414200"]),
            // The number of a line, a misprint, and digits that nobody understands.
            ("9", vec![]),
            ("9;903.99.02", vec![]),
            ("85, 903", vec![]),
            ("chapter 9", vec!["09"]),
            ("25 %", vec![]),
            ("Tungsten carbide, 99.9 pure", vec![]),
        ] {
            assert_eq!(show(in_cell(cell)), codes, "{cell}");
        }
    }

    #[test]
    fn what_a_code_covers() {
        let covers = |text: &str, hs: &str| in_cell(text)[0].cover(hs.parse().unwrap());
        assert_eq!(covers("8541.42.00", "854142"), Some(Cover::Whole), "not divided any further");
        assert_eq!(covers("8541.42.0010", "854142"), Some(Cover::Part));
        assert_eq!(covers("7208.10.15", "720810"), Some(Cover::Part));
        assert_eq!(covers("8541", "854142"), Some(Cover::Whole));
        assert_eq!(covers("85", "854142"), Some(Cover::Whole));
        assert_eq!(covers("ex 85", "854142"), Some(Cover::Part));
        assert_eq!(covers("8542.31.00", "854142"), None);
        assert_eq!(covers("7206.10 through 7216.50", "720990"), Some(Cover::Whole));
        assert_eq!(covers("7206.10 through 7216.50", "721699"), None);
        assert_eq!(covers("7206.10 through 7216.50", "721650"), Some(Cover::Whole));
        assert_eq!(covers("0713.10.15 through 0713.10.40", "071310"), Some(Cover::Part));
        assert!(in_text("chapters 1 to 97")[0].is_everything() && !in_text("chapters 84 to 97")[0].is_everything());
        assert!(in_text("heading 9903.91.01")[0].is_national());
        let read = |s: &str| serde_json::from_str::<Code>(s);
        assert!(read("\"85414\"").is_err() && read("\"8541.42\"").is_err() && read("854142").is_err());
        assert_eq!(serde_json::to_string(&read("\"854142\"").unwrap()).unwrap(), "\"854142\"");
    }
}
