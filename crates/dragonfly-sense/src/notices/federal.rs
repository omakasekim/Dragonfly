//! The US Federal Register: its interface answers without a key, and the text of a notice comes as the XML of the Government
//! Publishing Office.

use std::sync::LazyLock;

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{Date, Failure, Maybe, Registry, Request, day, now};
use regex::Regex;
use serde::Deserialize;

use super::text::{Block, Kind, Table, Text, clean};
use super::{About, How, Later, encoded, how};
use crate::xml::{self, Element, Inside};

const API: &str = "https://www.federalregister.gov/api/v1/documents";
const TEXTS: &str = "https://www.federalregister.gov/documents/full_text/xml/";
pub(super) const LICENCE: &str = "US Federal Register, Office of the Federal Register and Government Publishing Office: a work of the United States government, in the public domain";
/// The source of the documents that say something about one notice.
pub(super) const ABOUT: &str = "federal_register_about";
/// Of the text of a notice. The longest rules have some megabytes.
pub(super) const MAX_TEXT: u64 = 40 << 20;
/// Of one answer to a search. Those behind it are counted and not shown.
const MOST: usize = 1000;

const FIELDS: &[&str] = &[
    "document_number",
    "type",
    "subtype",
    "title",
    "action",
    "abstract",
    "dates",
    "effective_on",
    "publication_date",
    "signing_date",
    "citation",
    "executive_order_number",
    "proclamation_number",
    "html_url",
    "full_text_xml_url",
];

fn fields(more: &[&str]) -> String {
    FIELDS.iter().chain(more).map(|f| format!("fields%5B%5D={f}")).collect::<Vec<_>>().join("&")
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:[A-Z][0-9]{1,2}-)?(?:[0-9]{4}|[0-9]{2})-[0-9]{1,6}$|^E[0-9]{1,2}-[0-9]{1,6}$").expect("a pattern")
});

/// `2024-21217` out of itself, of `FR Doc. 2024-21217` or of an address of the Federal Register.
pub(super) fn number(query: &str) -> Option<String> {
    let q = query.trim().trim_end_matches(']');
    let last = if q.contains("federalregister.gov/") {
        q.split(['?', '#'])
            .next()?
            .split('/')
            .map(|p| p.trim_end_matches(".xml").trim_end_matches(".json"))
            .find(|p| NUMBER.is_match(p))?
    } else {
        q.strip_prefix("[").unwrap_or(q).trim_start_matches("FR Doc.").trim_start_matches("FR Doc").trim()
    };
    let last = last.to_ascii_uppercase();
    NUMBER.is_match(&last).then_some(last)
}

pub(super) fn about_request(number: &str) -> Request {
    let url = format!("{API}/{number}.json?{}", fields(&["disposition_notes", "corrections"]));
    Request::new(ABOUT, url, LICENCE).max_bytes(4 << 20)
}

/// Everything since the day of the notice that names it: by its page, and by its number if it is an order or a proclamation.
pub(super) fn later_request(about: &About) -> Request {
    let words: Vec<String> = about.citations.iter().map(|c| format!("\"{c}\"")).collect();
    let since =
        about.published.known().map_or(String::new(), |d| format!("&conditions%5Bpublication_date%5D%5Bgte%5D={d}"));
    search("federal_register_later", &words.join(" | "), &since, "oldest", MOST)
}

/// `Executive Order 14195`, `Proclamation 10896` or `89 FR 76581`, as the journal writes it.
pub(super) fn citation(query: &str) -> Option<String> {
    static ORDER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?P<eo>executive order|e\.? ?o\.?)|proclamation|proc\.?) (?:no\.? ?)?(?P<n>[0-9]{4,5})$")
            .expect("a pattern")
    });
    static PAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^([0-9]{1,3}) (?:fr|fed\.? ?reg\.?) ([0-9]{1,6})$").expect("a pattern"));
    let q = clean(query);
    if let Some(c) = ORDER.captures(&q) {
        let kind = if c.name("eo").is_some() { "Executive Order" } else { "Proclamation" };
        return Some(format!("{kind} {}", &c["n"]));
    }
    PAGE.captures(&q).map(|c| format!("{} FR {}", &c[1], &c[2]))
}

/// The documents of the President that name an order, the oldest first: that is the order itself.
pub(super) fn order_request(name: &str) -> Option<Request> {
    let order = name.starts_with("Executive Order") || name.starts_with("Proclamation");
    order.then(|| {
        search("federal_register_search", &format!("\"{name}\""), "&conditions%5Btype%5D%5B%5D=PRESDOCU", "oldest", 20)
    })
}

/// Everything that prints a code of four or six digits, the newest first. The days are not in the question, so that one
/// answer is good for all of them.
pub(super) fn code_request(code: &str) -> Request {
    let words = match code.split_at(code.len().min(4)) {
        (heading, "") => format!("\"heading {heading}\" | {heading}.*"),
        (heading, rest) => format!("\"{heading}.{rest}\" | {heading}.{rest}* | \"{code}\""),
    };
    search("federal_register_search", &words, "", "newest", MOST)
}

/// The notices that fit these words best, in this time.
pub(super) fn search_request(words: &str, since: Option<Date>, until: Option<Date>, most: usize) -> Request {
    let day = |what: &str, d: Option<Date>| {
        d.map_or(String::new(), |d| format!("&conditions%5Bpublication_date%5D%5B{what}%5D={d}"))
    };
    let rest = day("gte", since) + &day("lte", until);
    search("federal_register_search", words, &rest, "relevance", most)
}

fn search(source: &str, words: &str, rest: &str, order: &str, most: usize) -> Request {
    let url = format!(
        "{API}.json?conditions%5Bterm%5D={}{rest}&order={order}&per_page={most}&{}",
        encoded(words),
        fields(&[])
    );
    Request::new(source, url, LICENCE).max_bytes(32 << 20)
}

pub(super) fn text_request(about: &About) -> Request {
    let r = Request::new(Registry::FederalRegister.as_str(), about.text_url.clone(), LICENCE).max_bytes(MAX_TEXT);
    // It can be corrected for some days after it has come out. Then it stays, and whoever has it needs not ask every day.
    let old = about.published.known().and_then(|d| d.checked_add(60.days()).ok()).is_some_and(|d| d < day(now()));
    if old { r.fresh_for(std::time::Duration::from_secs(30 * 24 * 3600)) } else { r }
}

#[derive(Deserialize)]
struct Raw {
    document_number: String,
    #[serde(default)]
    r#type: Option<String>,
    #[serde(default)]
    subtype: Option<String>,
    title: Option<String>,
    #[serde(default)]
    action: Option<String>,
    #[serde(default)]
    r#abstract: Option<String>,
    #[serde(default)]
    dates: Option<String>,
    #[serde(default)]
    effective_on: Option<Date>,
    publication_date: Option<Date>,
    #[serde(default)]
    signing_date: Option<Date>,
    #[serde(default)]
    citation: Option<String>,
    // The numbers come as text in some answers and as numbers in others.
    #[serde(default)]
    executive_order_number: Option<serde_json::Value>,
    #[serde(default)]
    proclamation_number: Option<serde_json::Value>,
    html_url: Option<String>,
    #[serde(default)]
    full_text_xml_url: Option<String>,
    #[serde(default)]
    disposition_notes: Option<String>,
    #[serde(default)]
    corrections: Vec<String>,
}

#[derive(Deserialize)]
struct Found {
    count: u64,
    #[serde(default)]
    results: Vec<Raw>,
}

fn plain(v: &Option<serde_json::Value>) -> Option<String> {
    match v.as_ref()? {
        serde_json::Value::String(s) if !s.trim().is_empty() => Some(s.trim().to_string()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

impl Raw {
    fn about(self) -> About {
        let mut citations: Vec<String> = self.citation.iter().map(|c| clean(c)).filter(|c| !c.is_empty()).collect();
        citations.extend(plain(&self.executive_order_number).map(|n| format!("Executive Order {n}")));
        citations.extend(plain(&self.proclamation_number).map(|n| format!("Proclamation {n}")));
        let text = |s: Option<String>| clean(&s.unwrap_or_default());
        let kind = text(self.subtype);
        About {
            registry: Registry::FederalRegister,
            number: self.document_number,
            title: text(self.title),
            kind: if kind.is_empty() { text(self.r#type) } else { kind },
            action: text(self.action),
            summary: text(self.r#abstract),
            dates: text(self.dates),
            citations,
            published: self
                .publication_date
                .map_or_else(|| Maybe::unknown("the journal does not say it"), Maybe::Known),
            signed: self.signing_date,
            begins: self.effective_on.into_iter().collect(),
            ended: None,
            page: text(self.html_url),
            // Nothing in an answer can send us to another place.
            text_url: self.full_text_xml_url.filter(|u| u.starts_with(TEXTS)).unwrap_or_default(),
        }
    }
}

/// What the journal says about one notice, and which later changes it names in its own notes.
pub(super) fn about(json: &str) -> Result<(About, Vec<Later>), Failure> {
    let raw: Raw = serde_json::from_str(json)
        .map_err(|e| Failure(format!("the Federal Register has answered something else than a notice: {e}")))?;
    let mut noted = dispositions(raw.disposition_notes.as_deref().unwrap_or_default());
    for c in &raw.corrections {
        let number = number(c).unwrap_or_else(|| clean(c));
        noted.push(Later { how: How::Corrects, name: number.clone(), number: Some(number), ..Later::default() });
    }
    Ok((raw.about(), noted))
}

/// `Amended by: EO 14228, March 3, 2025; EO 14256, April 2, 2025`, one line for each kind.
fn dispositions(notes: &str) -> Vec<Later> {
    static ITEM: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([A-Z][a-z]+\.? [0-9]{1,2}, [0-9]{4})").expect("a pattern"));
    let mut out = Vec::new();
    for line in notes.lines() {
        let Some((kind, items)) = line.split_once(':') else { continue };
        let kind = kind.trim();
        let how = match how(kind) {
            _ if kind.to_ascii_lowercase().contains("supersed") => How::Ends,
            // "See" names what is related, also from before.
            How::Names => continue,
            h => h,
        };
        for item in items.split(';').map(clean).filter(|i| !i.is_empty()) {
            let day = ITEM.captures(&item).and_then(|c| super::dates::us(&c[1]));
            out.push(Later { how, name: item, signed: day, noted: true, ..Later::default() });
        }
    }
    out
}

/// The answer to a search: how many there are in all, and those that it holds.
pub(super) fn found(json: &str) -> Result<(u64, Vec<About>), Failure> {
    let f: Found = serde_json::from_str(json)
        .map_err(|e| Failure(format!("the Federal Register has answered something else than a list: {e}")))?;
    Ok((f.count, f.results.into_iter().map(Raw::about).collect()))
}

/// The text of a notice, and the numbers that it gives to itself.
pub(super) fn read(xml: &str) -> Result<(Text, Vec<String>), Failure> {
    let root = xml::tree(xml).map_err(|e| Failure(format!("the text of the Federal Register: {e}")))?;
    if !matches!(root.name.as_str(), "RULE" | "PRORULE" | "NOTICE" | "PRESDOCU" | "PRESDOC") {
        return Err(Failure(format!("this is no text of the Federal Register, but <{}>", root.name)));
    }
    let mut text = Text::default();
    let mut numbers = Vec::new();
    walk(&root, true, &mut text, &mut numbers);
    if root.elements().any(|e| e.name == "PROCLA") {
        reasons(&mut text);
    }
    Ok((text.finish(), numbers))
}

/// A proclamation tells first, in numbered paragraphs, what was before and why. It lays down only what comes after "do hereby
/// proclaim". The first of these formulas counts: if one stands in a quote before the true one, too much binds, and not too
/// little.
fn reasons(text: &mut Text) {
    static PROCLAIMS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\bdo (?:hereby )?proclaim\b").expect("a pattern"));
    if let Some(i) = text.blocks.iter().position(|b| PROCLAIMS.is_match(&b.text)) {
        text.blocks[..i].iter_mut().for_each(|b| b.binding = false);
    }
}

fn walk(e: &Element, binding: bool, out: &mut Text, numbers: &mut Vec<String>) {
    let mut add = |kind: Kind, e: &Element| {
        let mut b = Block::new(kind, &inline(e));
        b.binding = binding;
        if !b.text.is_empty() {
            out.blocks.push(b);
        }
    };
    match e.name.as_str() {
        "HD" => {
            let level = match e.attribute("SOURCE") {
                "HED" => 1,
                "HD1" => 2,
                "HD2" => 3,
                "HD3" => 4,
                _ => 5,
            };
            add(Kind::Heading(level), e);
        }
        "SUBJECT" | "PROC" | "EXECORDR" => add(Kind::Heading(1), e),
        "SECTNO" => add(Kind::Heading(3), e),
        "P" | "FP" | "AMDPAR" | "LDRFIG" | "LDRWK" => add(Kind::Paragraph, e),
        "GPOTABLE" => table(e, binding, out),
        "GPH" => out.blocks.push(Block::new(Kind::Picture, "")),
        "FRDOC" => {
            let t = clean(&inline(e));
            let words = t.split(|c: char| c.is_whitespace() || matches!(c, '[' | ']' | ';' | ','));
            numbers.extend(words.filter_map(number));
        }
        // Names of officials and telephone numbers, or what the metadata say better.
        "FURINF" | "SIG" | "ADD" | "AGENCY" | "SUBAGY" | "CFR" | "DEPDOC" | "RIN" | "LSTSUB" | "AUTH" | "BILCOD"
        | "FILED" | "PSIG" | "PLACE" | "DATE" | "PRTPAGE" | "STARS" => {}
        name => {
            let binding = binding && name != "FTNT";
            let all: Vec<&Element> = e.elements().collect();
            for (i, inner) in all.iter().enumerate() {
                // The picture in front of the empty line for the President's signature is the signature.
                if inner.name == "GPH" && all.get(i + 1).is_some_and(|n| n.name == "PSIG") {
                    continue;
                }
                walk(inner, binding, out, numbers);
            }
        }
    }
}

/// The text of a paragraph. The number of a footnote is no part of it, and other raised figures keep away from what stands
/// before them: `8541.42.00` with a raised 1 is not `8541.42.001`.
fn inline(e: &Element) -> String {
    let mut out = String::new();
    let mut all = e.inside.iter().peekable();
    while let Some(i) = all.next() {
        match i {
            Inside::Text(t) => out.push_str(t),
            Inside::Element(e) if e.name == "SU" => {
                let reference =
                    std::iter::from_fn(|| all.next_if(|n| matches!(n, Inside::Text(t) if t.trim().is_empty()))).count();
                match all.peek() {
                    Some(Inside::Element(n)) if n.name == "FTREF" => {}
                    _ => {
                        out.push(' ');
                        out.push_str(&inline(e));
                    }
                }
                if reference > 0 {
                    out.push(' ');
                }
            }
            Inside::Element(e) if e.name == "LI" => {
                out.push(' ');
                out.push_str(&inline(e));
            }
            Inside::Element(e) => out.push_str(&inline(e)),
        }
    }
    out
}

fn table(e: &Element, binding: bool, out: &mut Text) {
    // A title over others counts for all of them, up to the next one of its own level.
    let mut columns: Vec<String> = Vec::new();
    let mut above: Vec<(u32, String)> = Vec::new();
    let heads: Vec<(u32, String)> =
        e.all(&["BOXHD", "CHED"]).iter().map(|c| (c.attribute("H").parse().unwrap_or(1), clean(&inline(c)))).collect();
    for (i, (level, title)) in heads.iter().enumerate() {
        above.retain(|(l, _)| l < level);
        let deeper = heads.get(i + 1).is_some_and(|(l, _)| l > level);
        if deeper {
            above.push((*level, title.clone()));
        } else {
            let all: Vec<&str> = above.iter().map(|(_, t)| t.as_str()).chain([title.as_str()]).collect();
            columns.push(clean(&all.join(" ")));
        }
    }
    let title = clean(&e.all(&["TTITLE"]).iter().map(|t| inline(t)).collect::<Vec<_>>().join(" "));
    let n = out.tables.len();
    out.tables.push(Table { title: title.clone(), columns });
    if !title.is_empty() {
        let mut b = Block::new(Kind::Heading(6), &title);
        b.binding = binding;
        out.blocks.push(b);
    }
    for inner in e.elements() {
        match inner.name.as_str() {
            "ROW" => {
                let cells: Vec<String> = inner.all(&["ENT"]).iter().map(|c| inline(c)).collect();
                let mut b = Block::row(n, &cells);
                b.binding = binding;
                if !b.text.is_empty() {
                    out.blocks.push(b);
                }
            }
            "TNOTE" => {
                let mut b = Block::new(Kind::Paragraph, &inline(inner));
                b.table = Some(n);
                b.binding = binding;
                out.blocks.push(b);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_notices() {
        for (query, n) in [
            ("2024-21217", Some("2024-21217")),
            (" FR Doc. 2024-21217 ", Some("2024-21217")),
            ("[FR Doc. 2025-02408 ", Some("2025-02408")),
            ("C1-2024-13148", Some("C1-2024-13148")),
            ("c1-2024-13148", Some("C1-2024-13148")),
            ("https://www.federalregister.gov/documents/full_text/xml/2024/09/18/2024-21217.xml", Some("2024-21217")),
            ("https://www.federalregister.gov/api/v1/documents/2024-21217.json?fields[]=title", Some("2024-21217")),
            ("https://www.federalregister.gov/documents/2025/02/07/2025-02408/imposing-duties-2-3", Some("2025-02408")),
            ("https://example.org/2024-21217", None),
            ("89 FR 76581", None),
            ("854231", None),
            ("2024-21217 or another", None),
            ("", None),
        ] {
            assert_eq!(number(query).as_deref(), n, "{query}");
        }
    }

    #[test]
    fn what_the_journal_notes_itself() {
        let notes = "See: Proc. 10886, January 20, 2025; Memo. of January 20, 2025\r\nAmended by: EO 99001, March 3, 2025; EO 99002, \
                     April 2, 2025\r\nRevoked in part by: EO 99003, November 4, 2025\r\nSuperseded by: EO 99004, Soon";
        let all: Vec<_> = dispositions(notes).into_iter().map(|l| (l.how, l.name, l.signed)).collect();
        let day = |y, m, d| Some(Date::constant(y, m, d));
        assert_eq!(
            all,
            [
                (How::Amends, "EO 99001, March 3, 2025".to_string(), day(2025, 3, 3)),
                (How::Amends, "EO 99002, April 2, 2025".to_string(), day(2025, 4, 2)),
                (How::Ends, "EO 99003, November 4, 2025".to_string(), day(2025, 11, 4)),
                (How::Ends, "EO 99004, Soon".to_string(), None),
            ]
        );
        assert_eq!(dispositions(""), []);
    }

    #[test]
    fn the_text_of_a_notice() {
        let xml = r#"<NOTICE><PREAMB><AGENCY TYPE="S">OFFICE OF NOBODY</AGENCY><SUBJECT>Notice of Action: Made Up</SUBJECT>
            <AGY><HD SOURCE="HED">AGENCY:</HD><P>Office of Nobody.</P></AGY>
            <FURINF><HD SOURCE="HED">FOR FURTHER INFORMATION CONTACT:</HD><P>Somebody at 555-0100.</P></FURINF></PREAMB>
            <SUPLINF><HD SOURCE="HD1">A. Action</HD><P>A duty of 25 percent.<SU>1</SU><FTREF/> It is on
              <E T="03">all</E> goods.</P><FTNT><P><SU>1</SU> See 2020 rules.</P></FTNT>
            <GPOTABLE COLS="3"><TTITLE>Annex A</TTITLE><BOXHD><CHED H="1">Heading/<LI>subheading</LI></CHED><CHED H="1">Rates of duty</CHED>
              <CHED H="2">General</CHED><CHED H="2">Special</CHED><CHED H="1">Timing</CHED></BOXHD>
              <ROW><ENT I="01">8541.42.00 <SU>2</SU></ENT><ENT>25</ENT><ENT/><ENT>2025</ENT></ROW><TNOTE><SU>2</SU> Note.</TNOTE></GPOTABLE>
            <GPH SPAN="3" DEEP="640"><GID>EN1.001</GID></GPH></SUPLINF><FRDOC>[FR Doc. 2025-99001 Filed 6-23-25; 8:45 am]</FRDOC></NOTICE>"#;
        let (t, numbers) = read(xml).unwrap();
        assert_eq!(numbers, ["2025-99001"]);
        let lines: Vec<String> = t.blocks.iter().map(|b| format!("{:?} {} {}", b.kind, b.binding, b.text)).collect();
        assert_eq!(
            lines,
            [
                "Heading(1) true Notice of Action: Made Up",
                "Heading(1) true AGENCY:",
                "Paragraph true Office of Nobody.",
                "Heading(2) true A. Action",
                "Paragraph true A duty of 25 percent. It is on all goods.",
                "Paragraph false 1 See 2020 rules.",
                "Heading(6) true Annex A",
                "Row true 8541.42.00 2 25 2025",
                "Paragraph true 2 Note.",
                "Picture true ",
            ]
        );
        assert_eq!(
            t.tables[0].columns,
            ["Heading/ subheading", "Rates of duty General", "Rates of duty Special", "Timing"]
        );
        assert_eq!((t.blocks[7].cell(0), t.blocks[7].cell(3)), ("8541.42.00 2", "2025"));
        let signed = r#"<PRESDOCU><EXECORD><P>Text.</P><GPH SPAN="1" DEEP="80"><GID>Name.EPS</GID></GPH><PSIG> </PSIG></EXECORD></PRESDOCU>"#;
        assert_eq!(read(signed).unwrap().0.pictures(), 0, "a signature is no annex");
        assert!(read("<html><p>Moved</p></html>").is_err());
    }

    #[test]
    fn a_proclamation_gives_its_reasons_first() {
        let binds = |inside: &str| -> Vec<bool> {
            read(&format!("<PRESDOCU>{inside}</PRESDOCU>")).unwrap().0.blocks.iter().map(|b| b.binding).collect()
        };
        let text = "<HD SOURCE=\"HED\">Duties on Coconuts</HD><P>1. I suspended the duty.</P>\
                    <P>NOW, THEREFORE, I, the President, do hereby proclaim as follows:</P><P>(1) A duty of 25 percent.</P>";
        assert_eq!(binds(&format!("<PROCLA>{text}</PROCLA>")), [false, false, true, true]);
        // An order begins with its formula, and what a notice prints of a proclamation is a quote.
        assert_eq!(binds(&format!("<EXECORD>{text}</EXECORD>")), [true; 4]);
        // Without the formula nobody knows where the reasons end.
        assert_eq!(binds("<PROCLA><P>1. I suspended the duty.</P><P>(1) A duty.</P></PROCLA>"), [true; 2]);
    }
}
