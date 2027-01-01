//! A notice as blocks of text, the same for both journals, and places in it.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// Signs that nobody sees. In a quote they are refused, and in a notice they say nothing.
pub(crate) fn is_invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        || (c.is_control() && !c.is_whitespace())
}

/// One space where there was white space, none at the ends, and nothing that cannot be seen.
pub(crate) fn clean(text: &str) -> String {
    let visible: String = text.chars().filter(|c| !is_invisible(*c)).collect();
    crate::xml::words(&visible)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// 1 is the highest.
    Heading(u8),
    Paragraph,
    /// Of a table.
    Row,
    /// A page or a table that is printed as a picture. What stands in it cannot be read.
    Picture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub kind: Kind,
    /// With one space where there was white space.
    pub text: String,
    /// The cells of a row, as places in `text`.
    pub cells: Vec<Range<usize>>,
    /// The table of a row.
    pub table: Option<usize>,
    /// Whether it can lay something down. The reasons at the beginning of a European act and footnotes cannot.
    pub binding: bool,
}

impl Block {
    pub fn new(kind: Kind, text: &str) -> Block {
        Block { kind, text: clean(text), cells: Vec::new(), table: None, binding: true }
    }

    pub fn row(table: usize, cells: &[String]) -> Block {
        let mut out = Block::new(Kind::Row, "");
        out.table = Some(table);
        for c in cells.iter().map(|c| clean(c)) {
            if !out.text.is_empty() && !c.is_empty() {
                out.text.push(' ');
            }
            let from = out.text.len();
            out.text.push_str(&c);
            out.cells.push(from..out.text.len());
        }
        out
    }

    pub fn cell(&self, n: usize) -> &str {
        self.cells.get(n).map_or("", |c| &self.text[c.clone()])
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    pub title: String,
    /// The titles of the columns; for one that stands under others, with theirs before it.
    pub columns: Vec<String>,
}

/// A part of a notice that has a name: `Annex A`, `Supplement No. 4`, `Annex I, Part B`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub name: PartName,
    /// The whole heading.
    pub title: String,
    pub blocks: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PartName {
    /// `annex`, `supplement` and so on.
    pub kind: String,
    /// In capitals. Empty if there is only one annex.
    pub id: String,
    /// `B` of `Annex I, Part B`.
    pub part: Option<String>,
    /// `746` of `Supplement No. 4 to Part 746`: the American rules on exports have a first supplement to each of their parts.
    pub of: Option<String>,
}

impl PartName {
    /// Whether a sentence that uses this name can mean that part of the notice. "Annex I" is also its Part B.
    pub fn means(&self, part: &PartName) -> bool {
        let same = |a: &Option<String>, b: &Option<String>| a.is_none() || b.is_none() || a == b;
        self.kind == part.kind
            && self.id == part.id
            && (self.part.is_none() || self.part == part.part)
            && same(&self.of, &part.of)
    }
}

impl std::fmt::Display for PartName {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        let mut kind = self.kind.clone();
        kind[..1].make_ascii_uppercase();
        f.write_str(&kind)?;
        if self.kind == "supplement" {
            f.write_str(" No.")?;
        }
        if !self.id.is_empty() {
            write!(f, " {}", self.id)?;
        }
        if let Some(of) = &self.of {
            write!(f, " to part {of}")?;
        }
        self.part.as_ref().map_or(Ok(()), |p| write!(f, ", Part {p}"))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub blocks: Vec<Block>,
    pub tables: Vec<Table>,
    pub parts: Vec<Part>,
}

/// A place in a notice, from a byte of one block to a byte of the same or a later one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub first: usize,
    pub from: usize,
    pub last: usize,
    pub to: usize,
}

static PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)^[\s"'“‘«]*(?:proposed\s+)?(annex|appendix|supplement|schedule|attachment)\b(?:\s+no\.?)?(?:\s+([a-z]|[ivxlc]+|[0-9]{1,3})\b)?(?:,?\s*part\s+([a-z]|[ivx]+|[0-9]{1,2})\b)?(?:\s+to\s+part\s+([0-9]{3}))?"#,
    )
    .expect("a pattern")
});

static INNER_PART: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^[\s"'“‘]*(?:Part|PART)\s+([A-Z]|[IVX]+|[0-9]{1,2})(?:\s*[.:—–-]|\s*$)"#).expect("a pattern")
});

/// `Annexes` is `annex`.
pub(super) fn part_kind(word: &str) -> String {
    match word.to_ascii_lowercase().as_str() {
        "annexes" => "annex",
        "appendices" => "appendix",
        "supplements" => "supplement",
        "schedules" => "schedule",
        "attachments" => "attachment",
        w => return w.to_string(),
    }
    .to_string()
}

impl Text {
    /// Finds the parts with a name. To be called when all blocks are there.
    pub fn finish(mut self) -> Text {
        let mut open: Vec<Part> = Vec::new();
        let mut done: Vec<Part> = Vec::new();
        let end = self.blocks.len();
        for (i, b) in self.blocks.iter().enumerate() {
            let heading = matches!(b.kind, Kind::Heading(_));
            let outer = PART.captures(&b.text).filter(|c| {
                // "Annex to the Order" is a name, "Annexes were sent" in a paragraph is none.
                heading && (c.get(2).is_some() || b.text.len() < 200)
            });
            if let Some(c) = outer {
                done.extend(open.drain(..).map(|p| Part { blocks: p.blocks.start..i, ..p }));
                let text = |n: usize| c.get(n).map(|m| m.as_str().to_ascii_uppercase());
                let name =
                    PartName { kind: part_kind(&c[1]), id: text(2).unwrap_or_default(), part: text(3), of: text(4) };
                open.push(Part { name, title: b.text.clone(), blocks: i..end });
            } else if let Some(c) = INNER_PART.captures(&b.text).filter(|_| b.text.len() < 400 && b.kind != Kind::Row)
                && let Some(whole) = open.first().filter(|p| p.name.part.is_none()).cloned()
            {
                if open.len() > 1 {
                    let p = open.pop().expect("there are two");
                    done.push(Part { blocks: p.blocks.start..i, ..p });
                }
                let name = PartName { part: Some(c[1].to_string()), ..whole.name };
                open.push(Part { name, title: b.text.clone(), blocks: i..end });
            }
        }
        done.extend(open);
        done.sort_by_key(|p| (p.blocks.start, std::cmp::Reverse(p.blocks.end)));
        self.parts = done;
        self
    }

    pub fn pictures(&self) -> usize {
        self.blocks.iter().filter(|b| b.kind == Kind::Picture).count()
    }

    /// The headings above a block, the highest first.
    pub fn headings(&self, block: usize) -> Vec<&str> {
        let mut out = Vec::new();
        let mut depth = u8::MAX;
        for b in self.blocks[..=block.min(self.blocks.len().saturating_sub(1))].iter().rev() {
            if let Kind::Heading(d) = b.kind
                && d < depth
            {
                out.push(b.text.as_str());
                depth = d;
            }
        }
        out.reverse();
        out
    }

    /// Every place at which these words stand, exactly as they are apart from white space, and as whole words and numbers:
    /// `5 percent` does not stand in `12.5 percent`.
    pub fn find(&self, words: &str) -> Vec<Place> {
        let words = crate::xml::words(words);
        if words.is_empty() {
            return Vec::new();
        }
        let (all, starts) = self.joined();
        let mut out = Vec::new();
        let mut from = 0;
        while let Some(i) = all[from..].find(&words) {
            let at = from + i..from + i + words.len();
            if is_whole(&all, &at) {
                out.push(place(&starts, at.clone()));
            }
            from = at.start + all[at.start..].chars().next().map_or(1, char::len_utf8);
            if out.len() >= 200 {
                break;
            }
        }
        out
    }

    /// All text with a space between two blocks, and where each block begins in it.
    fn joined(&self) -> (String, Vec<(usize, usize)>) {
        let mut all = String::new();
        let mut starts = Vec::new();
        for (i, b) in self.blocks.iter().enumerate().filter(|(_, b)| b.kind != Kind::Picture && !b.text.is_empty()) {
            if !all.is_empty() {
                all.push(' ');
            }
            starts.push((all.len(), i));
            all.push_str(&b.text);
        }
        (all, starts)
    }

    /// The words of the notice that differ from the given ones only in signs, capitals or look-alike letters.
    pub fn nearly(&self, words: &str) -> Option<String> {
        let wanted = Low::of(&crate::xml::words(words)).text;
        if wanted.trim().is_empty() {
            return None;
        }
        let (all, _) = self.joined();
        let low = Low::of(&all);
        let i = low.text.find(&wanted)?;
        let at = low.original(i..i + wanted.len());
        Some(all[at].to_string())
    }
}

/// Whether nothing is cut off a word or a number at both ends.
fn is_whole(all: &str, at: &Range<usize>) -> bool {
    let (before, after) = (all[..at.start].chars().next_back(), all[at.end..].chars().next());
    let (first, last) = (all[at.clone()].chars().next(), all[at.clone()].chars().next_back());
    let cut =
        |a: Option<char>, b: Option<char>| a.is_some_and(char::is_alphanumeric) && b.is_some_and(char::is_alphanumeric);
    // 12.|5 percent, and 25|.5 percent
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    let point = |c: Option<char>| matches!(c, Some('.' | ','));
    let in_front = point(before) && digit(first) && digit(all[..at.start].chars().rev().nth(1));
    let behind = point(after) && digit(last) && digit(all[at.end..].chars().nth(1));
    // -25 is another number than 25, and 5|0 % would be caught above.
    let minus = matches!(before, Some('-' | '−'))
        && digit(first)
        && !all[..at.start].chars().rev().nth(1).is_some_and(char::is_alphanumeric);
    !(cut(before, first) || cut(last, after) || in_front || behind || minus)
}

fn place(starts: &[(usize, usize)], at: Range<usize>) -> Place {
    let block = |byte: usize| {
        let n = starts.partition_point(|(s, _)| *s <= byte).saturating_sub(1);
        (starts[n].1, byte - starts[n].0)
    };
    let (first, from) = block(at.start);
    let (last, to) = block(at.end - 1);
    Place { first, from, last, to: to + 1 }
}

/// A text in small letters with plain quotation marks, dashes and spaces, and without look-alike letters, for patterns. It
/// knows for each of its bytes where that came from.
pub(crate) struct Low {
    pub text: String,
    from: Vec<u32>,
}

impl Low {
    pub fn of(text: &str) -> Low {
        let mut out = Low { text: String::with_capacity(text.len()), from: Vec::with_capacity(text.len() + 1) };
        for (i, c) in text.char_indices() {
            let before = out.text.len();
            match c {
                '“' | '”' | '„' | '«' | '»' | '″' => out.text.push('"'),
                '‘' | '’' | '`' | '´' | '‚' | '′' | 'ʼ' => out.text.push('\''),
                '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => out.text.push('-'),
                c if c.is_ascii() => out.text.push(c.to_ascii_lowercase()),
                c if c.is_whitespace() => out.text.push(' '),
                c if is_invisible(c) => {}
                // `2½` is 2 1/2 and not 21/2.
                '¼'..='¾' | '⅐'..='⅞' | '↉' => {
                    out.text.push(' ');
                    out.text.push_str(any_ascii::any_ascii_char(c));
                }
                c => out.text.push_str(&any_ascii::any_ascii_char(c).to_ascii_lowercase()),
            }
            out.from.extend(std::iter::repeat_n(i as u32, out.text.len() - before));
        }
        out.from.push(text.len() as u32);
        out
    }

    /// The place in small letters of a byte of the original.
    pub fn place(&self, byte: usize) -> usize {
        self.from.partition_point(|f| (*f as usize) < byte)
    }

    /// The same place in the original.
    pub fn original(&self, at: Range<usize>) -> Range<usize> {
        self.from[at.start] as usize..self.from[at.end.min(self.from.len() - 1)] as usize
    }
}

/// Words that end with a point and no sentence.
const SHORT: &[&str] = &[
    "a.m", "al", "app", "approx", "apr", "art", "arts", "aug", "ch", "co", "corp", "dec", "dept", "doc", "dr", "e.g",
    "est", "etc", "ex", "feb", "fig", "i.e", "inc", "jan", "jr", "jul", "jun", "llc", "ltd", "mar", "mr", "mrs", "ms",
    "no", "nos", "nov", "oct", "p.m", "par", "para", "proc", "prof", "pt", "reg", "regs", "rev", "sec", "secs", "sep",
    "sept", "seq", "sr", "st", "stat", "supp", "v", "vol", "vs",
];
/// With these a sentence begins, also behind `U.S.`
const BEGIN: &[&str] = &[
    "a",
    "accordingly",
    "all",
    "an",
    "any",
    "as",
    "each",
    "except",
    "for",
    "goods",
    "however",
    "if",
    "in",
    "it",
    "no",
    "on",
    "products",
    "such",
    "that",
    "the",
    "therefore",
    "these",
    "this",
    "those",
    "under",
    "when",
    "with",
];

/// The sentences of a block.
pub(crate) fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut from = 0;
    for (i, c) in text.char_indices() {
        if !matches!(c, '.' | '!' | '?') || i < from {
            continue;
        }
        let closing = |c: char| matches!(c, '"' | '”' | '’' | '\'' | '»' | ')' | ']');
        let end = i + 1 + text[i + 1..].chars().take_while(|c| closing(*c)).map(char::len_utf8).sum::<usize>();
        let rest = &text[end..];
        if !rest.is_empty() && !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let next = rest.trim_start().trim_start_matches(['"', '“', '‘', '\'', '«', '(', '[']);
        if !next.is_empty() && !next.starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit()) {
            continue;
        }
        if c == '.' {
            let word = text[from..i]
                .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '“' | '"' | '‘'))
                .next()
                .unwrap_or("");
            let low = word.to_lowercase();
            let last = low.rsplit('.').next().unwrap_or("");
            let short =
                SHORT.contains(&low.as_str()) || (last.chars().count() == 1 && last.chars().all(char::is_alphabetic));
            let first: String = next.chars().take_while(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
            // A figure behind "No." belongs to it, and behind "U.S." the sentence mostly goes on.
            if short
                && !next.is_empty()
                && !(low.contains('.') && BEGIN.contains(&first.as_str()) && next.starts_with(char::is_uppercase))
            {
                continue;
            }
        }
        out.push(from..end);
        from = end + (rest.len() - rest.trim_start().len());
    }
    if from < text.len() {
        out.push(from..text.len());
    }
    out
}

/// How an item of a list is numbered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sign {
    Number,
    Small,
    Capital,
    Roman,
    Dash,
}

/// `(9)` and `9.` belong to different lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    pub sign: Sign,
    pub bracket: bool,
}

static MARK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"^["“‘']{0,2}(?P<bracket>\()?(?:(?P<roman>(?:ii|iii|iv|vi|vii|viii|ix|xi|xii|xiii|xiv|xv|xvi))|(?P<number>[0-9]{1,4})|(?P<small>[a-z]{1,3})|(?P<capital>[A-Z]))[).](?:\s|$)|^(?P<dash>[-–—•·])\s"#)
        .expect("a pattern")
});

/// The number or letter at the beginning of an item, and how long it is. `(i)` is a letter behind `(h)` and a Roman number
/// otherwise.
pub(crate) fn mark(text: &str) -> Option<(Mark, usize)> {
    let c = MARK.captures(text)?;
    let kind = ["roman", "number", "small", "capital", "dash"].into_iter().find(|n| c.name(n).is_some())?;
    let sign = match kind {
        "roman" => Sign::Roman,
        "number" => Sign::Number,
        "small" if matches!(&c["small"], "i" | "v" | "x") => Sign::Roman,
        // `(www)` is a letter for the third time, and any other three are a word.
        "small" if c["small"].len() == 3 && c["small"].bytes().any(|b| b != c["small"].as_bytes()[0]) => return None,
        "small" => Sign::Small,
        "capital" => Sign::Capital,
        _ => Sign::Dash,
    };
    Some((Mark { sign, bracket: c.name("bracket").is_some() }, c.get(0)?.end()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(lines: &[(&str, &str)]) -> Text {
        let mut t = Text::default();
        for (kind, line) in lines {
            let b = match *kind {
                "h" => Block::new(Kind::Heading(2), line),
                "p" => Block::new(Kind::Paragraph, line),
                "i" => Block::new(Kind::Picture, ""),
                _ => Block::row(0, &line.split('|').map(String::from).collect::<Vec<_>>()),
            };
            t.blocks.push(b);
        }
        t.finish()
    }

    #[test]
    fn sentences_end_where_they_end() {
        let split = |t: &'static str| sentences(t).into_iter().map(|r| &t[r]).collect::<Vec<_>>();
        assert_eq!(
            split(
                "The U.S. Trade Representative has decided. See 83 FR 14906. It applies in the U.S. The rest (No. 4) follows."
            ),
            [
                "The U.S. Trade Representative has decided.",
                "See 83 FR 14906.",
                "It applies in the U.S.",
                "The rest (No. 4) follows."
            ]
        );
        assert_eq!(
            split("on or after 12:01 a.m. Eastern time. “It ends.” Then on."),
            ["on or after 12:01 a.m. Eastern time.", "“It ends.”", "Then on."]
        );
        assert_eq!(
            split("a duty of 12.5 percent, i.e. Atoll Corp. pays it"),
            ["a duty of 12.5 percent, i.e. Atoll Corp. pays it"]
        );
        assert_eq!(split("supplement no. 4 to part 746. 25 goods"), ["supplement no. 4 to part 746.", "25 goods"]);
        assert_eq!(split(""), Vec::<&str>::new());
    }

    #[test]
    fn words_are_found_whole_and_over_blocks() {
        let t = text(&[
            ("p", "A duty of 12.5 percent  is\u{a0}imposed on goods of Tokelau."),
            ("i", ""),
            ("r", "8542.31.00|Circuits|25"),
            ("p", "It is -25 percent, and 25.5 percent."),
        ]);
        assert_eq!(t.find("a  duty of 12.5 percent is imposed").len(), 0, "a small letter is another letter");
        assert_eq!(t.find("duty of 12.5\npercent is imposed"), [Place { first: 0, from: 2, last: 0, to: 33 }]);
        assert_eq!(t.find("5 percent"), [], "it is 12.5 percent");
        assert_eq!(t.find("25 percent"), [], "it is -25, and 25.5 is another number");
        assert_eq!(t.find("of Tokelau. 8542.31.00 Circuits 25"), [Place { first: 0, from: 43, last: 2, to: 22 }]);
        assert_eq!(t.find("mposed on goods"), []);
        assert_eq!(t.find("  "), []);
        assert_eq!(&t.blocks[2].text, "8542.31.00 Circuits 25");
        assert_eq!((t.blocks[2].cell(1), t.blocks[2].cell(7)), ("Circuits", ""));
    }

    #[test]
    fn other_signs_are_no_match_but_a_help() {
        let t = text(&[("p", "The so-called “atoll duty” – 25 percent – is imposed on goods of Tokelau.")]);
        let other = "the so-called \"atoll duty\" - 25 percent - is";
        assert_eq!(t.find(other), []);
        assert_eq!(t.nearly(other).as_deref(), Some("The so-called “atoll duty” – 25 percent – is"));
        let cyrillic = "on goоds of Tokelau";
        assert_eq!(t.find(cyrillic), []);
        assert_eq!(t.nearly(cyrillic).as_deref(), Some("on goods of Tokelau"));
        assert_eq!(t.nearly("on goods of Niue"), None);
        assert_eq!(t.nearly(""), None);
    }

    #[test]
    fn parts_have_names() {
        let t = text(&[
            ("p", "Annex A lists goods."),
            ("h", "Annex A—Tariff Increases"),
            ("r", "1|2"),
            ("h", "Annex I, Part B"),
            ("p", "text"),
            ("h", "Supplement No. 4 to Part 746—Sanctions"),
            ("p", "Part A. One"),
            ("p", "text"),
            ("p", "Part B: Two"),
            ("h", "‘ANNEX XXIII"),
            ("h", "Annex to the order"),
        ]);
        let names: Vec<String> = t.parts.iter().map(|p| format!("{} {:?}", p.name, p.blocks)).collect();
        assert_eq!(
            names,
            [
                "Annex A 1..3",
                "Annex I, Part B 3..5",
                "Supplement No. 4 to part 746 5..9",
                "Supplement No. 4 to part 746, Part A 6..8",
                "Supplement No. 4 to part 746, Part B 8..9",
                "Annex XXIII 9..10",
                "Annex 10..11"
            ]
        );
        assert_eq!(t.headings(2), ["Annex A—Tariff Increases"]);
    }

    #[test]
    fn marks_of_items() {
        for (text, m) in [
            ("(1) goods", Some((Sign::Number, true))),
            ("“(c) Heading", Some((Sign::Small, true))),
            ("“(www) The", Some((Sign::Small, true))),
            ("(iv) As", Some((Sign::Roman, true))),
            ("(A) As", Some((Sign::Capital, true))),
            ("1. As", Some((Sign::Number, false))),
            ("— from", Some((Sign::Dash, false))),
            ("(all) of", None),
            ("end. The", None),
            ("A duty", None),
            ("in 2025. It", None),
        ] {
            assert_eq!(mark(text).map(|m| (m.0.sign, m.0.bracket)), m, "{text}");
        }
    }
}
