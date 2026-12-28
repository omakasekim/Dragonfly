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
    LazyLock::new(|| Regex::new(r"^3\d{4}[A-Z]{1,2}\d{4}(?:R?\(\d{2}\))?$").expect("a pattern"));

/// The CELEX number out of itself, of an address, or of the name of an act: `Implementing Regulation (EU) 2018/886` and
/// `Regulation (EU) No 833/2014`.
pub(super) fn number(query: &str) -> Option<String> {
    static IN_ADDRESS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)celex(?::|%3a|=)(3\d{4}[a-z]{1,2}\d{4})").expect("a pattern"));
    static ELI: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"/eli/(reg|reg_impl|reg_del|dec|dec_impl|dec_del|dir)/(\d{4})/(\d{1,4})\b").expect("a pattern")
    });
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)^(?:council |commission )?(?:(?:implementing |delegated )?(?P<kind>regulation|decision|directive) )?\((?:EU|EC|CFSP|EU, Euratom)\) (?:(?P<no>no\.? ?)?(?P<a>\d{1,4})/(?P<b>\d{1,4}))$",
        )
        .expect("a pattern")
    });
    let q = clean(query);
    let upper = q.to_ascii_uppercase();
    if CELEX.is_match(&upper) {
        return Some(upper);
    }
    let make = |kind: char, year: &str, n: &str| Some(format!("3{year}{kind}{:0>4}", n));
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
        return make(kind(&c[1]), &c[2], &c[3]);
    }
    let c = NAME.captures(&q)?;
    let kind = c.name("kind").map_or('R', |k| kind(k.as_str()));
    // Until 2014 the number came first, and then the year.
    let (year, n) = if c.name("no").is_some() { (&c["b"], &c["a"]) } else { (&c["a"], &c["b"]) };
    (year.len() == 4).then(|| make(kind, year, n)).flatten()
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

pub(super) fn later(json: &str) -> Result<Vec<Later>, Failure> {
    let mut out: Vec<Later> = Vec::new();
    for r in rows(json)? {
        let relation = value(&r, "how").rsplit(['#', '/']).next().unwrap_or_default().to_string();
        let how = if relation.contains("suspend") {
            How::Suspends
        } else if relation.contains("repeal") || relation.contains("annul") || relation.contains("invalidat") {
            How::Ends
        } else if relation.contains("correct") {
            How::Corrects
        } else if ["amends", "modif", "replac", "derogat", "extends", "completes"].iter().any(|w| relation.contains(w))
        {
            How::Amends
        } else {
            How::Names
        };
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
                kind: if number.contains("R(") { "Corrigendum" } else { "Act" }.to_string(),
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
