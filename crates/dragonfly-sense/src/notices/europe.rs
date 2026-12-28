//! Legal acts of the European Union, from the catalogue of its Publications Office (Cellar), which answers without a key.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use dragonfly_core::{Date, Failure, Maybe, Registry, Request};
use regex::Regex;
use serde_json::Value;

use super::text::{Block, Kind, Table, Text, clean, mark};
use super::{About, How, Later, encoded};
use crate::xml::{self, Element, Inside};

const SPARQL: &str = "https://publications.europa.eu/webapi/rdf/sparql";
const TEXTS: &str = "https://publications.europa.eu/resource/cellar/";
/// The source of the documents that say something about one act.
pub(super) const ABOUT: &str = "eur_lex_about";
pub(super) const LICENCE: &str =
    "European Union, EUR-Lex and Cellar: reuse is allowed with the source named (Decision 2011/833/EU)";
pub(super) const MAX_TEXT: u64 = 40 << 20;

static CELEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^3[0-9]{4}[A-Z]{1,2}[0-9]{4}(?:R?\([0-9]{2}\))?$").expect("a pattern"));

/// The CELEX number out of itself, of an address, or of the name of an act: `Implementing Regulation (EU) 2018/886` and
/// `Regulation (EU) No 833/2014`.
pub(super) fn number(query: &str) -> Option<String> {
    static IN_ADDRESS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)celex(?::|%3a|=)(3[0-9]{4}[a-z]{1,2}[0-9]{4})").expect("a pattern"));
    static ELI: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"/eli/(reg|reg_impl|reg_del|dec|dec_impl|dec_del|dir)/([0-9]{4})/([0-9]{1,4})\b")
            .expect("a pattern")
    });
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:council |commission )?(?:(?:implementing |delegated )?(?P<kind>regulation|decision|directive) )?\((?:EU|EC|CFSP|EU, Euratom)\) (?:(?P<no>no\.? ?)?(?P<a>[0-9]{1,4})/(?P<b>[0-9]{1,4}))$",
        )
        .expect("a pattern")
    });
    let q = clean(query);
    let upper = q.to_ascii_uppercase();
    if CELEX.is_match(&upper) {
        return Some(upper);
    }
    let kind = |w: &str| match w.chars().next() {
        Some('d' | 'D') if w.to_ascii_lowercase().starts_with("dir") => 'L',
        Some('d' | 'D') => 'D',
        _ => 'R',
    };
    if q.contains("europa.eu/") {
        if let Some(c) = IN_ADDRESS.captures(&q) {
            return Some(c[1].to_ascii_uppercase());
        }
        let c = ELI.captures(&q)?;
        return Some(celex(kind(&c[1]), &c[2], &c[3]));
    }
    let c = NAME.captures(&q)?;
    let kind = c.name("kind").map_or('R', |k| kind(k.as_str()));
    // Until 2014 the number came first, and then the year.
    let (year, n) = if c.name("no").is_some() { (&c["b"], &c["a"]) } else { (&c["a"], &c["b"]) };
    (year.len() == 4).then(|| celex(kind, year, n))
}

fn celex(kind: char, year: &str, n: &str) -> String {
    format!("3{year}{kind}{n:0>4}")
}

/// What the everyday number of an act can mean, such as `2024/2754` or `EU 833/2014`. It does not say of which kind the act is, so
/// there is one number for a regulation, one for a decision and one for a directive.
pub(super) fn everyday(query: &str) -> Vec<String> {
    let before = |w: &&str| matches!(w.trim_end_matches('.').to_lowercase().as_str(), "eu" | "no" | "nr" | "reg");
    let words: Vec<&str> = query.split_whitespace().skip_while(before).collect();
    let Some((a, b)) = (if let [number] = words[..] { number.split_once('/') } else { None }) else { return vec![] };
    if ![a, b].iter().all(|n| (1..=4).contains(&n.len()) && n.bytes().all(|c| c.is_ascii_digit())) {
        return vec![];
    }
    // Since 2015 the year comes first. Before that it came last.
    let (year, n) = match (a.parse(), b.parse()) {
        (Ok(2015..=2099), _) => (a, b),
        (_, Ok(1950..=2014)) => (b, a),
        _ => return vec![],
    };
    ['R', 'D', 'L'].map(|kind| celex(kind, year, n)).into()
}

fn ask(source: &str, query: &str) -> Request {
    let url = format!("{SPARQL}?query={}&format=application%2Fsparql-results%2Bjson", encoded(&clean(query)));
    Request::new(source, url, LICENCE)
        .accept("application/sparql-results+json")
        .max_bytes(16 << 20)
        .pause(std::time::Duration::from_secs(2))
}

const PREFIXES: &str =
    "PREFIX cdm: <http://publications.europa.eu/ontology/cdm#> PREFIX xsd: <http://www.w3.org/2001/XMLSchema#>";
const ENGLISH: &str = "cdm:expression_uses_language <http://publications.europa.eu/resource/authority/language/ENG>";

pub(super) fn about_request(celex: &str) -> Request {
    ask(
        ABOUT,
        &format!(
            "{PREFIXES} SELECT DISTINCT ?celex ?title ?type ?entry ?end ?published ?issue ?signed ?item WHERE {{
             ?w cdm:resource_legal_id_celex ?celex . FILTER(?celex = \"{celex}\"^^xsd:string)
             OPTIONAL {{ ?w cdm:work_has_resource-type ?type }}
             OPTIONAL {{ ?w cdm:resource_legal_date_entry-into-force ?entry }}
             OPTIONAL {{ ?w cdm:resource_legal_date_end-of-validity ?end }}
             OPTIONAL {{ ?w cdm:official-journal-act_date_publication ?published }}
             OPTIONAL {{ ?w cdm:resource_legal_published_in_official-journal ?oj .
               ?oj cdm:publication_general_date_publication ?issue }}
             OPTIONAL {{ ?w cdm:work_date_document ?signed }}
             OPTIONAL {{ ?e cdm:expression_belongs_to_work ?w ; {ENGLISH} .
               OPTIONAL {{ ?e cdm:expression_title ?title }}
               OPTIONAL {{ ?m cdm:manifestation_manifests_expression ?e ; cdm:manifestation_type \"xhtml\"^^xsd:string .
                 ?i cdm:item_belongs_to_manifestation ?m . BIND(STR(?i) AS ?item) }} }} }}
             ORDER BY ?type ?entry ?item LIMIT 200"
        ),
    )
}

/// Every act that points at this one.
pub(super) fn later_request(about: &About) -> Request {
    let celex = &about.number;
    ask(
        "eur_lex_later",
        &format!(
            "{PREFIXES} SELECT DISTINCT ?how ?celex ?signed ?entry ?title WHERE {{
             ?w cdm:resource_legal_id_celex \"{celex}\"^^xsd:string . ?x ?how ?w . ?x cdm:resource_legal_id_celex ?celex .
             OPTIONAL {{ ?x cdm:work_date_document ?signed }}
             OPTIONAL {{ ?x cdm:resource_legal_date_entry-into-force ?entry }}
             OPTIONAL {{ ?e cdm:expression_belongs_to_work ?x ; {ENGLISH} ; cdm:expression_title ?title }} }}
             ORDER BY ?signed ?celex ?how ?entry LIMIT 1000"
        ),
    )
}

/// The newest acts with a word of each group in the title.
pub(super) fn search_request(groups: &[Vec<String>], since: Option<Date>, until: Option<Date>, most: usize) -> Request {
    // Nothing of a question can end the text that it stands in.
    let safe = |w: &String| {
        let w: String =
            w.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '/' | '\'') { c } else { ' ' }).collect();
        clean(&w).to_lowercase()
    };
    let one = |w: String| format!("CONTAINS(LCASE(STR(?title)), \"{w}\")");
    let all: Vec<String> = groups
        .iter()
        .map(|g| g.iter().map(safe).filter(|w| w.len() > 2).map(one).collect::<Vec<_>>().join(" || "))
        .filter(|g| !g.is_empty())
        .take(8)
        .map(|g| format!("FILTER({g})"))
        .collect();
    let day =
        |sign: &str, d: Option<Date>| d.map_or(String::new(), |d| format!("FILTER(?signed {sign} \"{d}\"^^xsd:date)"));
    ask(
        "eur_lex_search",
        &format!(
            "{PREFIXES} SELECT DISTINCT ?celex ?title ?signed WHERE {{
             ?w cdm:work_has_resource-type ?type . VALUES ?type {{
               <http://publications.europa.eu/resource/authority/resource-type/REG>
               <http://publications.europa.eu/resource/authority/resource-type/REG_IMPL>
               <http://publications.europa.eu/resource/authority/resource-type/REG_DEL>
               <http://publications.europa.eu/resource/authority/resource-type/DEC>
               <http://publications.europa.eu/resource/authority/resource-type/DEC_IMPL> }}
             ?w cdm:resource_legal_id_celex ?celex ; cdm:work_date_document ?signed . {} {}
             ?e cdm:expression_belongs_to_work ?w ; {ENGLISH} ; cdm:expression_title ?title . {} }}
             ORDER BY DESC(?signed) ?celex LIMIT {most}",
            day(">=", since),
            day("<=", until),
            all.join(" ")
        ),
    )
    .timeout(std::time::Duration::from_secs(120))
}

pub(super) fn text_request(about: &About) -> Request {
    Request::new(Registry::EurLex.as_str(), about.text_url.clone(), LICENCE).max_bytes(MAX_TEXT).web_page().fresh_for(
        // An act does not change after it has come out; a correction is an act of its own.
        std::time::Duration::from_secs(30 * 24 * 3600),
    )
}

/// The rows of an answer.
fn rows(json: &str) -> Result<Vec<Value>, Failure> {
    let no = |e: &str| Failure(format!("the catalogue of the EU has answered something else than a table: {e}"));
    let mut v: Value = serde_json::from_str(json).map_err(|e| no(&e.to_string()))?;
    match v["results"]["bindings"].take() {
        Value::Array(a) => Ok(a),
        _ => Err(no("it has no rows")),
    }
}

fn value<'a>(row: &'a Value, name: &str) -> &'a str {
    row[name]["value"].as_str().unwrap_or_default()
}

fn dates(rows: &[Value], name: &str) -> Vec<Date> {
    let all: BTreeSet<Date> = rows.iter().filter_map(|r| value(r, name).get(..10)?.parse().ok()).collect();
    // Cellar writes this for "without end".
    all.into_iter().filter(|d| d.year() < 9999).collect()
}

pub(super) fn about(json: &str) -> Result<About, Failure> {
    let rows = rows(json)?;
    let celex = rows.first().map(|r| value(r, "celex").to_string()).unwrap_or_default();
    if !CELEX.is_match(&celex) || rows.iter().any(|r| value(r, "celex") != celex) {
        return Err("the catalogue of the EU knows no act with this number".into());
    }
    let items: BTreeSet<String> = rows
        .iter()
        .map(|r| value(r, "item").replacen("http://", "https://", 1))
        .filter(|u| u.starts_with(TEXTS) && u.ends_with("/DOC_1") && !u.contains([' ', '"', '#', '?']))
        .collect();
    let kind = value(&rows[0], "type").rsplit('/').next().unwrap_or_default().to_string();
    let title = rows.iter().map(|r| clean(value(r, "title"))).find(|t| !t.is_empty()).unwrap_or_default();
    // Since October 2023 each act comes out by itself. Before that it stood in an issue of the journal.
    let published = [dates(&rows, "published"), dates(&rows, "issue")].concat().first().copied();
    Ok(About {
        registry: Registry::EurLex,
        title,
        kind,
        action: String::new(),
        summary: String::new(),
        dates: String::new(),
        citations: Vec::new(),
        published: published.map_or_else(|| Maybe::unknown("the catalogue does not say it"), Maybe::Known),
        signed: dates(&rows, "signed").first().copied(),
        begins: dates(&rows, "entry"),
        ended: dates(&rows, "end").last().copied(),
        page: format!("https://eur-lex.europa.eu/legal-content/EN/TXT/?uri=CELEX:{celex}"),
        text_url: items.into_iter().next().unwrap_or_default(),
        number: celex,
    })
}

/// What a relation of the catalogue says that a later document does to an act. The name of one that this program does not know
/// can mean a change, so it is taken for one, and then the document has to be read.
fn effect(relation: &str) -> How {
    let has = |words: &[&str]| words.iter().any(|w| relation.contains(w));
    // "amended by": then the other one is the older. And whoever asks a court to annul an act ends nothing.
    let by = has(&["_by_"]) && !has(&["declares_void_by_preliminary_ruling"]);
    if by || has(&["request", "propos", "submits"]) {
        How::Names
    } else if has(&["void", "annuls", "repeal", "obsolete", "legal_replaces"]) {
        How::Ends
    } else if has(&["suspends", "defers"]) {
        How::Suspends
    } else if has(&["corrects"]) {
        How::Corrects
    } else if !relation.starts_with("resource_legal_") && !relation.starts_with("case-law_")
        || has(&[
            "_adopts",
            "basis_for",
            "based_on",
            "confirms",
            "contains",
            "declares_",
            "enforces",
            "implements",
            "incorporates",
            "interpretes",
            "opinion",
            "question",
            "refer",
            "related_to",
            "reviews_judgement",
            "states_failure",
        ])
    {
        How::Names
    } else {
        How::Amends
    }
}

/// What kind of document it is, by its CELEX number.
fn kind(celex: &str) -> &'static str {
    match celex.as_bytes() {
        [b'3', ..] if celex.contains("R(") => "Corrigendum",
        [b'3', ..] => "Act",
        [b'5', ..] => "Preparatory document",
        [b'6', _, _, _, _, _, b'N', ..] => "Case brought before the court",
        [b'6', _, _, _, _, _, b'C', ..] => "Opinion of an advocate general",
        [b'6', _, _, _, _, _, b'A' | b'J' | b'O', ..] => "Decision of the court",
        [b'6', ..] => "Document of the court",
        _ => "Document",
    }
}

pub(super) fn later(json: &str) -> Result<Vec<Later>, Failure> {
    let mut out: Vec<Later> = Vec::new();
    for r in rows(json)? {
        let how = effect(value(&r, "how").rsplit(['#', '/']).next().unwrap_or_default());
        // A consolidated version is the same law again, with what has changed since.
        let number = value(&r, "celex").to_string();
        if number.starts_with('0') {
            continue;
        }
        let day = |n: &str| value(&r, n).get(..10).and_then(|d| d.parse().ok());
        let begins: Option<Date> = day("entry");
        match out.iter_mut().find(|l| l.number.as_deref() == Some(&number)) {
            Some(l) => {
                l.how = l.how.max(how);
                l.begins.extend(begins.filter(|d| !l.begins.contains(d)));
            }
            None => out.push(Later {
                how,
                name: clean(value(&r, "title")),
                kind: kind(&number).to_string(),
                signed: day("signed"),
                begins: begins.into_iter().collect(),
                page: Some(format!("https://eur-lex.europa.eu/legal-content/EN/TXT/?uri=CELEX:{number}")),
                number: Some(number),
                published: None,
                noted: true,
            }),
        }
    }
    Ok(out)
}

/// The acts in the answer to a search. The catalogue says little about them there.
pub(super) fn found(json: &str) -> Result<Vec<About>, Failure> {
    let one = |r: &Value| {
        let number = value(r, "celex").to_string();
        CELEX.is_match(&number).then(|| About {
            registry: Registry::EurLex,
            title: clean(value(r, "title")),
            kind: "Act".into(),
            action: String::new(),
            summary: String::new(),
            dates: String::new(),
            citations: Vec::new(),
            published: Maybe::unknown("the answer to a search does not say it"),
            signed: value(r, "signed").get(..10).and_then(|d| d.parse().ok()),
            begins: Vec::new(),
            ended: None,
            page: format!("https://eur-lex.europa.eu/legal-content/EN/TXT/?uri=CELEX:{number}"),
            text_url: String::new(),
            number,
        })
    };
    Ok(rows(json)?.iter().filter_map(one).collect())
}

static ADOPTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:has|have) adopted this (?:regulation|decision|directive)\b").expect("a pattern")
});

/// The text of an act. What stands before "HAS ADOPTED THIS REGULATION" gives the reasons and lays nothing down.
pub(super) fn read(xhtml: &str) -> Result<Text, Failure> {
    let root = xml::tree(xhtml).map_err(|e| Failure(format!("the text of the act: {e}")))?;
    if root.name != "html" {
        return Err(Failure(format!("this is no act, but <{}>", root.name)));
    }
    let mut r = Reader { text: Text::default(), notes: Vec::new() };
    r.walk(&root);
    let mut text = r.text;
    match text.blocks.iter().position(|b| ADOPTED.is_match(&b.text)) {
        Some(i) => text.blocks[..=i].iter_mut().for_each(|b| b.binding = false),
        None => text.blocks.iter_mut().for_each(|b| b.binding = false),
    }
    text.blocks.extend(r.notes);
    Ok(text.finish())
}

struct Reader {
    text: Text,
    /// They stand behind each article and annex, and would cut a sentence in two.
    notes: Vec<Block>,
}

/// Without the `oj-` that newer files have before each of them.
fn has(e: &Element, class: &str) -> bool {
    e.attribute("class").split_whitespace().any(|c| c.trim_start_matches("oj-") == class)
}

impl Reader {
    fn walk(&mut self, e: &Element) {
        match e.name.as_str() {
            "head" | "script" | "style" | "hr" | "col" => {}
            "p" | "h1" | "h2" | "h3" | "h4" => self.paragraph(e),
            "table" if has(e, "table") => self.table(e),
            "table" => {
                for row in rows_of(e) {
                    self.point(&row);
                }
            }
            // The flag above the title is no annex.
            "img" if e.attribute("alt").contains("flag") => {}
            "img" => self.text.blocks.push(Block::new(Kind::Picture, "")),
            _ => {
                let mut loose = String::new();
                for i in &e.inside {
                    match i {
                        Inside::Text(t) => loose.push_str(t),
                        Inside::Element(i) if is_inline(i) => loose.push_str(&inline(i)),
                        Inside::Element(i) => {
                            self.loose(&mut loose);
                            self.walk(i);
                        }
                    }
                }
                self.loose(&mut loose);
            }
        }
    }

    fn loose(&mut self, text: &mut String) {
        let b = Block::new(Kind::Paragraph, text);
        text.clear();
        if !b.text.is_empty() {
            self.text.blocks.push(b);
        }
    }

    fn paragraph(&mut self, e: &Element) {
        if ["signatory", "hd-date", "hd-lg", "hd-ti", "hd-oj", "hd-coll", "hd-uniq"].iter().any(|c| has(e, c)) {
            return;
        }
        let kind = if has(e, "doc-ti") {
            Kind::Heading(1)
        } else if has(e, "ti-art") || has(e, "ti-section-1") || has(e, "ti-section-2") {
            Kind::Heading(2)
        } else if has(e, "sti-art") || has(e, "ti-tbl") || e.attribute("class").contains("ti-grseq") {
            Kind::Heading(3)
        } else {
            Kind::Paragraph
        };
        let mut b = Block::new(kind, &inline(e));
        if b.text.is_empty() {
            return;
        }
        if has(e, "note") {
            b.binding = false;
            self.notes.push(b);
        } else {
            self.text.blocks.push(b);
        }
    }

    /// `(a)` in one cell and its text in the next: how the journal prints the points of a list.
    fn point(&mut self, cells: &[&Element]) {
        let from = self.text.blocks.len();
        let mut number = None;
        for (i, c) in cells.iter().enumerate() {
            let words = clean(&inline(c));
            if i == 0
                && cells.len() > 1
                && (mark(&words).is_some_and(|m| m.1 >= words.len()) || matches!(words.as_str(), "—" | "–" | "-" | "•"))
            {
                number = Some(words);
            } else {
                self.walk(c);
            }
        }
        if let Some(n) = number {
            match self.text.blocks.get_mut(from) {
                Some(b) if b.kind != Kind::Row => b.text = format!("{n} {}", b.text),
                _ => self.text.blocks.insert(from, Block::new(Kind::Paragraph, &n)),
            }
        }
    }

    fn table(&mut self, e: &Element) {
        let n = self.text.tables.len();
        let mut columns: Vec<String> = Vec::new();
        let mut rows = Vec::new();
        for row in rows_of(e) {
            let is_head = !row.is_empty()
                && row.iter().all(|c| {
                    let p = all_paragraphs(c);
                    c.name == "th" || (!p.is_empty() && p.iter().all(|p| has(p, "tbl-hdr")))
                });
            let cells: Vec<String> = row.iter().map(|c| inline(c)).collect();
            if is_head && rows.is_empty() {
                // With several rows of titles the last one that fits says most, so they are put together.
                if columns.len() == cells.len() {
                    columns.iter_mut().zip(&cells).for_each(|(a, b)| *a = clean(&format!("{a} {b}")));
                } else {
                    columns = cells.iter().map(|c| clean(c)).collect();
                }
            } else if !cells.iter().all(|c| c.trim().is_empty()) {
                rows.push(Block::row(n, &cells));
            }
        }
        self.text.tables.push(Table { title: String::new(), columns });
        self.text.blocks.extend(rows);
    }
}

fn is_inline(e: &Element) -> bool {
    matches!(e.name.as_str(), "a" | "span" | "em" | "b" | "i" | "strong" | "sup" | "sub" | "br" | "u")
}

fn all_paragraphs(e: &Element) -> Vec<&Element> {
    let mut out = Vec::new();
    for i in e.elements() {
        if i.name == "p" {
            out.push(i);
        } else {
            out.extend(all_paragraphs(i));
        }
    }
    out
}

/// The rows of a table, without those of tables inside of it.
fn rows_of(e: &Element) -> Vec<Vec<&Element>> {
    let mut out = Vec::new();
    for i in e.elements() {
        match i.name.as_str() {
            "tr" => out.push(i.elements().filter(|c| c.name == "td" || c.name == "th").collect()),
            "tbody" | "thead" | "tfoot" => out.extend(rows_of(i)),
            _ => {}
        }
    }
    out
}

/// The text without the numbers of footnotes. Between two paragraphs there is a space.
fn inline(e: &Element) -> String {
    let mut out = String::new();
    for i in &e.inside {
        match i {
            Inside::Text(t) => out.push_str(t),
            Inside::Element(e) if e.name == "a" && e.attribute("href").starts_with("#ntr") => {}
            Inside::Element(e) => {
                let block = !is_inline(e) || e.name == "br";
                if block {
                    out.push(' ');
                }
                out.push_str(&inline(e));
                if block {
                    out.push(' ');
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_acts() {
        for (query, n) in [
            ("32018R0886", Some("32018R0886")),
            ("32018r0886", Some("32018R0886")),
            ("Implementing Regulation (EU) 2018/886", Some("32018R0886")),
            ("Commission Implementing Regulation (EU) 2018/886", Some("32018R0886")),
            ("(EU) 2025/778", Some("32025R0778")),
            ("Regulation (EU) No 833/2014", Some("32014R0833")),
            ("Council Decision (CFSP) 2022/578", Some("32022D0578")),
            ("https://eur-lex.europa.eu/legal-content/EN/TXT/?uri=CELEX:32018R0886", Some("32018R0886")),
            ("http://data.europa.eu/eli/reg_impl/2018/886/oj", Some("32018R0886")),
            ("https://example.org/?uri=CELEX:32018R0886", None),
            ("2018/886", None),
            ("52018PC0100", None),
            ("854231", None),
        ] {
            assert_eq!(number(query).as_deref(), n, "{query}");
        }
    }

    #[test]
    fn the_everyday_number_of_an_act() {
        let all = |n: &str, year: &str| ["R", "D", "L"].map(|kind| format!("3{year}{kind}{n}")).to_vec();
        for (query, n) in [
            ("2024/2754", all("2754", "2024")),
            ("2018/886", all("0886", "2018")),
            (" eu 833/2014 ", all("0833", "2014")),
            ("EU No. 833/2014", all("0833", "2014")),
            // A year before 2015 comes last, so the first one of these is a number.
            ("1999/2014", all("1999", "2014")),
        ] {
            assert_eq!(everyday(query), n, "{query}");
            assert!(n.iter().all(|n| number(n).as_ref() == Some(n)), "{query}");
        }
        for no in [
            "2024/2754/EU",
            "12/34",
            "24/7",
            "2024/",
            "/2754",
            "2024/27541",
            "eu",
            "",
            "2024/2754 cars",
            "Reg 2024/2754 Ltd",
        ] {
            assert!(everyday(no).is_empty(), "{no}");
        }
    }

    /// All relations between acts, and from the courts to acts, that the catalogue had in December 2026.
    #[test]
    fn what_later_documents_do() {
        let ends = "case-law_declares_void_by_preliminary_ruling case-law_declares_void case-law_incidentally_declares_void \
                    case-law_partially_annuls does_repeal_of implicitly_repeals renders_obsolete repeals replaces";
        let suspends = "case-law_defers_application_of case-law_suspends_application_of defers_application_of partially_suspends \
                        suspends";
        let corrects = "case-law_corrects_judgement corrects";
        let amends = "adds_to amends case-law_affects case-law_amends completes derogates does_deletion_of does_impact_of \
                      does_insertion_of does_renumbering_of does_replacement_of extends_application extends_validity_of influences \
                      reestablishes added_to does_something_new_with";
        let names = "adopted_by adopts amended_by amendment_proposed_by application_deferred_by application_extended_by based_on \
                     basis_for case-law_confirms case-law_declares_incidentally_valid case-law_declares_valid \
                     case-law_immediately_enforces case-law_interpretes case-law_interpretes_judgement \
                     case-law_national_based_on case-law_requests_annulment_of \
                     case-law_requests_for_failure_to_fulfill_an_obligation_for case-law_requests_interpretation \
                     case-law_requests_opinion case-law_requests_validation case-law_reviews_judgement \
                     case-law_states_failure_concerning communication_case_new_requests_annulment_of \
                     communication_case_new_requests_establishment_of_failure_of_obligation \
                     communication_case_new_requests_inapplicability communication_case_new_requests_partial_annulment_of \
                     communication_case_new_submits_preliminary_question communication_request_opinion_requests_opinion_on \
                     completed_by confirmed_by confirms contains_ep_opinion_on corrected_by derogated_by implemented_by \
                     implements implicitly_repealed_by incorporated_by incorporates influenced_by \
                     interpreted_authoritatively_by interpretes_authoritatively opinion_cjeu_given_on partially_adopted_by \
                     partially_adopts partially_referred_to partially_refers_to partially_suspended_by proposes_to_amend \
                     reestablished_by related_question_to related_to rendered_obsolete_by repealed_by replaced_by suspended_by \
                     tackles_similar_question_as validity_extended_by measure_national_implementing_implements \
                     summary_legislation_eu_summarizes";
        for (names, how) in [
            (ends, How::Ends),
            (suspends, How::Suspends),
            (corrects, How::Corrects),
            (amends, How::Amends),
            (names, How::Names),
        ] {
            for n in names.split_whitespace() {
                let whole = ["case-law_", "communication_", "opinion_", "measure_", "summary_"]
                    .iter()
                    .any(|p| n.starts_with(p));
                let relation = format!("{}{n}_resource_legal", if whole { "" } else { "resource_legal_" });
                assert_eq!(effect(&relation), how, "{relation}");
            }
        }
        for n in [
            "work_cites_work",
            "work_related_to_work",
            "act_consolidated_based_on_resource_legal",
            "work_has_successor_work",
            "",
        ] {
            assert_eq!(effect(n), How::Names);
        }
    }

    /// An action that was brought against an act is no end of it, and a judgment that declares it void is one.
    #[test]
    fn courts() {
        let row = |how: &str, celex: &str, signed: &str| {
            let v = |v: &str| serde_json::json!({ "type": "literal", "value": v });
            let how = format!("http://publications.europa.eu/ontology/cdm#{how}");
            serde_json::json!({ "how": v(&how), "celex": v(celex), "signed": v(signed), "title": v("Made up") })
        };
        let rows = [
            row("communication_case_new_requests_annulment_of_resource_legal", "62025TN9001", "2025-01-21"),
            row("work_cites_work", "62025TJ9001", "2026-05-06"),
            row("case-law_declares_void_resource_legal", "62025TJ9001", "2026-05-06"),
            row("work_cites_work", "62025CC9002", "2026-01-15"),
        ];
        let all = later(&serde_json::json!({ "results": { "bindings": rows } }).to_string()).unwrap();
        let got: Vec<_> = all.iter().map(|l| (l.number.as_deref().unwrap(), l.how, l.kind.as_str())).collect();
        assert_eq!(
            got,
            [
                ("62025TN9001", How::Names, "Case brought before the court"),
                ("62025TJ9001", How::Ends, "Decision of the court"),
                ("62025CC9002", How::Names, "Opinion of an advocate general"),
            ]
        );
    }

    #[test]
    fn the_text_of_an_act() {
        let xhtml = r##"<?xml version="1.0"?><!DOCTYPE html PUBLIC "-//W3C//DTD XHTML//EN" "xhtml-strict.dtd">
          <html xmlns="http://www.w3.org/1999/xhtml"><head><title>L</title></head><body><img alt="European flag" src="f.gif"/>
          <p class="oj-hd-oj">L 1/1</p><p class="oj-doc-ti">REGULATION (EU) 2025/99001</p><p class="oj-normal">Whereas:</p>
          <table><tbody><tr><td><p class="oj-normal">(1)</p></td><td><p class="oj-normal">Duties shall be applied.</p></td></tr></tbody></table>
          <p class="oj-normal">HAS ADOPTED THIS REGULATION:</p><p class="oj-ti-art">Article 1</p>
          <p class="oj-normal">Duties apply to Annex I<a href="#ntr1-L"> (<span class="oj-super oj-note-tag">1</span>)</a> as follows:</p>
          <table><tbody><tr><td><p class="oj-normal">(a)</p></td><td><p class="oj-normal">at the first stage:</p>
            <table><tbody><tr><td><p class="oj-normal">—</p></td><td><p class="oj-normal">from 1 June 2025, or</p></td></tr></tbody></table></td></tr></tbody></table>
          <hr class="oj-note"/><p class="oj-note">(1) Made up.</p><div><p class="oj-doc-ti">ANNEX I</p>
          <table class="oj-table"><tbody><tr class="oj-table"><td><p class="oj-tbl-hdr">CN 2025<a href="#ntr2"> (2)</a></p></td><td><p class="oj-tbl-hdr">Additional duty</p></td></tr>
            <tr class="oj-table"><td><p class="oj-tbl-cod">0710 40 00 </p></td><td><p class="oj-tbl-txt">25 %</p></td></tr></tbody></table></div></body></html>"##;
        let t = read(xhtml).unwrap();
        let lines: Vec<String> = t.blocks.iter().map(|b| format!("{:?} {} {}", b.kind, b.binding, b.text)).collect();
        assert_eq!(
            lines,
            [
                "Heading(1) false REGULATION (EU) 2025/99001",
                "Paragraph false Whereas:",
                "Paragraph false (1) Duties shall be applied.",
                "Paragraph false HAS ADOPTED THIS REGULATION:",
                "Heading(2) true Article 1",
                "Paragraph true Duties apply to Annex I as follows:",
                "Paragraph true (a) at the first stage:",
                "Paragraph true — from 1 June 2025, or",
                "Heading(1) true ANNEX I",
                "Row true 0710 40 00 25 %",
                "Paragraph false (1) Made up.",
            ]
        );
        assert_eq!(t.tables[0].columns, ["CN 2025", "Additional duty"]);
        assert_eq!(t.parts[0].name.to_string(), "Annex I");
        let no_act = xhtml.replace("HAS ADOPTED THIS REGULATION:", "This is a proposal:");
        assert!(read(&no_act).unwrap().blocks.iter().all(|b| !b.binding), "what was not adopted lays nothing down");
        assert!(read("<NOTICE/>").is_err());
    }
}
