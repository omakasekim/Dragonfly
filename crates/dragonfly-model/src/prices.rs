//! The World Bank's commodity prices, the "Pink Sheet": some 70 prices in dollars, month by month since 1960. Without a key.
//!
//! They come as a workbook. Its address changes, so the page that links to it is asked first.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::BufReader;
use std::rc::Rc;

use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;
use zip::ZipArchive;

use dragonfly_core::{Document, Failure, Fetch, Month, Provenance, Request};

use crate::lines::{AtMost, number};

pub const SOURCE: &str = "world_bank_prices";
pub const LICENCE: &str = "CC BY 4.0 with the World Bank's additional terms, \
     https://www.worldbank.org/ext/en/legal/terms-conditions/datasets. Source: The World Bank: Commodity Price Data (The Pink \
     Sheet)";
/// Where the workbook is linked.
pub const PAGE: &str = "https://www.worldbank.org/en/research/commodity-markets";
const HOST: &str = "https://thedocs.worldbank.org/";
const NAME: &str = "CMO-Historical-Data-Monthly.xlsx";

pub fn page_request() -> Request {
    Request::new(SOURCE, PAGE, LICENCE).max_bytes(8 << 20).web_page()
}

/// The workbook that the page links to, some 600 kB.
pub fn request(page: &str) -> Result<Request, Failure> {
    let missing = || Failure(format!("{PAGE} no longer links to {NAME}: the World Bank has moved its prices"));
    let end =
        page.match_indices(NAME).map(|(at, _)| at).find(|at| page[..*at].rfind(HOST).is_some()).ok_or_else(missing)?;
    let url = &page[page[..end].rfind(HOST).ok_or_else(missing)?..end + NAME.len()];
    // Between the host and the name nothing may end the address: then they would be two.
    let plain = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'-' | b'_' | b'.' | b':');
    if url.len() > 500 || !url.bytes().all(plain) {
        return Err(missing());
    }
    Ok(Request::new(SOURCE, url, LICENCE).max_bytes(16 << 20))
}

/// Asks the page and then for the workbook.
pub fn fetch(from: &dyn Fetch) -> Result<Document, Failure> {
    let page = from.fetch(&page_request())?.text(8 << 20)?;
    Ok(from.fetch(&request(&page)?)?)
}

/// Whether a stored document is the workbook and not the page.
pub fn is_workbook(d: &Document) -> bool {
    d.provenance.url.ends_with(NAME)
}

/// One price.
#[derive(Clone, Debug, PartialEq)]
pub struct Price {
    /// Such as `Copper`.
    pub name: String,
    /// Such as `$/mt`, dollars for a ton.
    pub unit: String,
    /// The first month first. A month without a price is not there.
    pub months: Vec<(Month, f64)>,
}

#[derive(Clone, Debug)]
pub struct Prices {
    pub all: Vec<Price>,
    pub source: Provenance,
}

/// No sheet of theirs comes near these.
const MOST_BYTES: u64 = 64 << 20;
const MOST_TEXTS: usize = 200_000;
const MOST_CELLS: usize = 1_000_000;
/// The limit of Excel is 32,767 characters, and a character has up to four bytes.
const LONGEST_TEXT: usize = 4 * 32_767;
/// Of the name of a price and of its unit, in bytes.
const LONGEST_NAME: usize = 200;
const MOST_ATTRIBUTES: usize = 200;

#[derive(Clone, Debug, PartialEq)]
enum Cell {
    /// Any number of cells may point to the same text, so they share it.
    Text(Rc<str>),
    Number(f64),
}

type Rows = BTreeMap<u32, BTreeMap<u32, Cell>>;

impl Prices {
    pub fn read(file: &Document) -> Result<Prices, Failure> {
        file.check()?;
        let fail = |what: &str| Failure(format!("{}: {what}", file.provenance.url));
        let zip = ZipArchive::new(BufReader::new(file.open()?)).map_err(|e| fail(&e.to_string()))?;
        let mut book = Book { zip };
        let all = monthly(&book.sheet("Monthly Prices").map_err(|e| fail(&e.0))?).map_err(|e| fail(&e.0))?;
        Ok(Prices { all, source: file.provenance.clone() })
    }

    pub fn of(&self, name: &str) -> Option<&Price> {
        self.all.iter().find(|p| p.name == name)
    }
}

/// Makes the prices of the sheet: a row of names, a row of units in brackets, and below them a row for each month.
fn monthly(rows: &Rows) -> Result<Vec<Price>, Failure> {
    let month = |row: &BTreeMap<u32, Cell>| match row.get(&1) {
        Some(Cell::Text(t)) if t.len() < LONGEST_NAME => t.trim().replace('M', "-").parse::<Month>().ok(),
        _ => None,
    };
    let first = rows.iter().find(|(_, r)| month(r).is_some()).map(|(n, _)| *n).ok_or("the sheet has no months")?;
    let head = |above: u32| first.checked_sub(above).and_then(|n| rows.get(&n));
    let (Some(names), Some(units)) = (head(2), head(1)) else {
        return Err("the sheet has no names and units above the first month".into());
    };
    let mut out: BTreeMap<u32, Price> = BTreeMap::new();
    for (column, name) in names.range(2..) {
        let (Cell::Text(name), Some(Cell::Text(unit))) = (name, units.get(column)) else {
            return Err(Failure(format!("column {column} of the sheet has no name with a unit")));
        };
        if name.len().max(unit.len()) > LONGEST_NAME {
            return Err(Failure(format!("the name or the unit of column {column} is too long to be one")));
        }
        let unit = unit.trim().strip_prefix('(').and_then(|u| u.strip_suffix(')'));
        let unit = unit.ok_or_else(|| Failure(format!("the unit of {name:?} does not stand in brackets")))?;
        // Two stars mark a price that has a footnote.
        let name = name.trim().trim_end_matches('*').trim_end().to_string();
        if out.values().any(|p| p.name == name) {
            return Err(Failure(format!("two prices have the name {name:?}")));
        }
        out.insert(*column, Price { name, unit: unit.into(), months: vec![] });
    }
    if out.is_empty() {
        return Err("the sheet has no prices".into());
    }
    let mut last: Option<Month> = None;
    for (n, row) in rows.range(first..) {
        // Remarks may stand below the last month.
        let Some(m) = month(row) else { continue };
        if last.is_some_and(|l| m <= l) {
            return Err(Failure(format!("the months are not in order: row {n} has {m}")));
        }
        last = Some(m);
        for (column, cell) in row.range(2..) {
            // What is no number is three dots: there is no price. Four months of 2008, in which nobody sold a certain rice,
            // have a 0 instead, and that is no price either.
            if let (Some(p), Cell::Number(v)) = (out.get_mut(column), cell) {
                if *v < 0.0 {
                    return Err(Failure(format!("{} costs {v} in {m}", p.name)));
                }
                if *v > 0.0 {
                    p.months.push((m, *v));
                }
            }
        }
    }
    Ok(out.into_values().collect())
}

/// As much of the format of Excel as it takes to read one sheet with texts and numbers.
struct Book {
    zip: ZipArchive<BufReader<File>>,
}

impl Book {
    fn part<T>(
        &mut self,
        name: &str,
        read: impl FnOnce(&mut dyn FnMut() -> Result<Piece, Failure>) -> Result<T, Failure>,
    ) -> Result<T, Failure> {
        let bad = |e: &dyn std::fmt::Display| Failure(format!("{name}: {e}"));
        let part = self.zip.by_name(name).map_err(|e| bad(&e))?;
        let mut reader = Reader::from_reader(BufReader::new(AtMost::new(part, MOST_BYTES)));
        let mut buffer = Vec::new();
        let mut depth = 0_usize;
        let mut next = || -> Result<Piece, Failure> {
            loop {
                buffer.clear();
                let event = reader.read_event_into(&mut buffer).map_err(|e| bad(&e))?;
                return Ok(match event {
                    Event::Start(e) => {
                        depth += 1;
                        Piece::Opens(tag(&e)?)
                    }
                    Event::Empty(e) => Piece::Alone(tag(&e)?),
                    Event::End(e) => {
                        depth = depth.saturating_sub(1);
                        Piece::Closes(e.local_name().as_ref().to_string())
                    }
                    Event::Text(t) => Piece::Text(t.xml10_content().into_owned()),
                    Event::CData(t) => Piece::Text(t.xml10_content().into_owned()),
                    Event::GeneralRef(r) => match r.resolve_char_ref().map_err(|e| bad(&e))? {
                        Some(c) => Piece::Text(c.to_string()),
                        None => Piece::Text(quick_xml::escape::resolve_xml_entity(&r).unwrap_or_default().to_string()),
                    },
                    Event::Eof if depth > 0 => return Err(bad(&"it ends in the middle")),
                    Event::Eof => Piece::End,
                    Event::Comment(_) | Event::Decl(_) | Event::PI(_) | Event::DocType(_) => continue,
                });
            }
        };
        read(&mut next)
    }

    /// The cells of a sheet by the number of the row and of the column, both from 1 on.
    fn sheet(&mut self, name: &str) -> Result<Rows, Failure> {
        let id = self.part("xl/workbook.xml", |next| {
            find(next, |t| {
                (t.name == "sheet" && t.value("name") == Some(name)).then(|| t.value("id").map(String::from))
            })
        })?;
        let id = id.flatten().ok_or_else(|| Failure(format!("the workbook has no sheet {name:?}")))?;
        let target = self.part("xl/_rels/workbook.xml.rels", |next| {
            let of = |t: &Tag| {
                (t.name == "Relationship" && t.value("Id") == Some(&id)).then(|| t.value("Target").map(String::from))
            };
            find(next, of)
        })?;
        let target = target.flatten().ok_or_else(|| Failure(format!("the workbook does not say where {name:?} is")))?;
        let texts = self.part("xl/sharedStrings.xml", texts)?;
        self.part(&format!("xl/{}", target.trim_start_matches("/xl/")), |next| cells(next, &texts))
    }
}

enum Piece {
    Opens(Tag),
    Alone(Tag),
    Closes(String),
    Text(String),
    End,
}

struct Tag {
    name: String,
    attributes: Vec<(String, String)>,
}

impl Tag {
    fn value(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
}

fn tag(e: &BytesStart) -> Result<Tag, Failure> {
    let bad = |e: &dyn std::fmt::Display| Failure(format!("a broken attribute: {e}"));
    let mut attributes = Vec::new();
    for a in e.attributes() {
        // The reader compares each one with all before it.
        if attributes.len() == MOST_ATTRIBUTES {
            return Err("an element has too many attributes".into());
        }
        let a = a.map_err(|e| bad(&e))?;
        let value = a.normalized_value(XmlVersion::Implicit1_0).map_err(|e| bad(&e))?;
        attributes.push((a.key.local_name().as_ref().to_string(), value.into_owned()));
    }
    Ok(Tag { name: e.local_name().as_ref().to_string(), attributes })
}

type Next<'n> = &'n mut dyn FnMut() -> Result<Piece, Failure>;

/// The first element about which `of` has something to say.
fn find<T>(next: Next, of: impl Fn(&Tag) -> Option<T>) -> Result<Option<T>, Failure> {
    loop {
        match next()? {
            Piece::Opens(t) | Piece::Alone(t) => {
                if let Some(found) = of(&t) {
                    return Ok(Some(found));
                }
            }
            Piece::End => return Ok(None),
            Piece::Closes(_) | Piece::Text(_) => {}
        }
    }
}

/// The texts of a workbook stand in a list of their own, and the cells have their numbers.
fn texts(next: Next) -> Result<Vec<Rc<str>>, Failure> {
    let mut out: Vec<Rc<str>> = Vec::new();
    let mut now = String::new();
    // Only what stands in a `t` counts, and not what helps with the pronunciation.
    let (mut in_text, mut in_help) = (false, false);
    loop {
        if out.len() > MOST_TEXTS {
            return Err("the workbook has too many texts".into());
        }
        match next()? {
            Piece::Opens(t) if t.name == "si" => now.clear(),
            Piece::Closes(n) if n == "si" => out.push(now.as_str().into()),
            Piece::Alone(t) if t.name == "si" => out.push("".into()),
            Piece::Opens(t) if t.name == "rPh" => in_help = true,
            Piece::Closes(n) if n == "rPh" => in_help = false,
            Piece::Opens(t) if t.name == "t" => in_text = true,
            Piece::Closes(n) if n == "t" => in_text = false,
            Piece::Text(t) if in_text && !in_help => {
                now.push_str(&t);
                if now.len() > LONGEST_TEXT {
                    return Err("a text of the workbook is longer than a cell can hold".into());
                }
            }
            Piece::End => return Ok(out),
            _ => {}
        }
    }
}

fn cells(next: Next, texts: &[Rc<str>]) -> Result<Rows, Failure> {
    let mut rows = Rows::new();
    let mut count = 0;
    // The place of the open cell and what kind of content it has.
    let mut open: Option<((u32, u32), String)> = None;
    let mut value: Option<String> = None;
    loop {
        match next()? {
            Piece::Opens(t) if t.name == "c" => {
                let at = t.value("r").and_then(place).ok_or("a cell of the sheet has no place")?;
                open = Some((at, t.value("t").unwrap_or("n").to_string()));
                value = None;
            }
            Piece::Opens(t) if t.name == "v" && open.is_some() => value = Some(String::new()),
            Piece::Text(t) => {
                if let Some(v) = &mut value {
                    v.push_str(&t);
                }
            }
            Piece::Closes(n) if n == "c" => {
                let (Some(((row, column), kind)), Some(v)) = (open.take(), value.take()) else { continue };
                let bad = || {
                    let held: String = v.chars().take(40).collect();
                    Failure(format!("the cell in row {row}, column {column} holds {held:?}"))
                };
                let cell = match kind.as_str() {
                    "n" => Cell::Number(number(v.trim().as_bytes()).ok_or_else(bad)?),
                    "s" => Cell::Text(v.trim().parse().ok().and_then(|n: usize| texts.get(n)).ok_or_else(bad)?.clone()),
                    // Texts of formulas, errors and truths: nothing here is a price.
                    _ => Cell::Text(v.into()),
                };
                count += 1;
                if count > MOST_CELLS {
                    return Err("the sheet has too many cells".into());
                }
                if rows.entry(row).or_default().insert(column, cell).is_some() {
                    return Err(Failure(format!("the cell in row {row}, column {column} is there twice")));
                }
            }
            Piece::End => return Ok(rows),
            _ => {}
        }
    }
}

/// `BC12` is row 12 of column 55.
fn place(name: &str) -> Option<(u32, u32)> {
    let letters = name.bytes().take_while(u8::is_ascii_uppercase).count();
    // Excel ends at the column XFD and the row 1,048,576.
    if !(1..=3).contains(&letters) || name.len() - letters > 7 {
        return None;
    }
    let column = name.bytes().take(letters).fold(0, |n, b| n * 26 + u32::from(b - b'A') + 1);
    name[letters..].bytes().all(|b| b.is_ascii_digit()).then_some(())?;
    Some((name[letters..].parse().ok().filter(|r| *r > 0)?, column))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::testing::document;
    use std::io::Write;

    /// A workbook with these rows. A text that begins with `=` is written as a number.
    pub fn workbook(rows: &[&[&str]]) -> Vec<u8> {
        let mut texts = String::new();
        let mut sheet = String::new();
        let mut n = 0;
        for (r, row) in rows.iter().enumerate() {
            sheet.push_str(&format!("<row r=\"{}\">", r + 1));
            for (c, cell) in row.iter().enumerate().filter(|(_, c)| !c.is_empty()) {
                let at = format!("{}{}", char::from(b'A' + c as u8), r + 1);
                match cell.strip_prefix('=') {
                    Some(v) => sheet.push_str(&format!("<c r=\"{at}\" s=\"1\"><v>{v}</v></c>")),
                    None => {
                        texts.push_str(&format!("<si><t xml:space=\"preserve\">{cell}</t><rPh><t>no</t></rPh></si>"));
                        sheet.push_str(&format!("<c r=\"{at}\" t=\"s\"><v>{n}</v></c>"));
                        n += 1;
                    }
                }
            }
            sheet.push_str("<c r=\"Z1\"/></row>");
        }
        book(&texts, &sheet)
    }

    /// A workbook with this list of texts and these rows, as Excel writes them.
    fn book(texts: &str, sheet: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, content) in [
            (
                "xl/workbook.xml",
                "<workbook xmlns:r=\"r\"><sheets><sheet name=\"Other\" r:id=\"rId1\"/><sheet name=\"Monthly Prices\" \
                 r:id=\"rId2\"/></sheets></workbook>"
                    .to_string(),
            ),
            (
                "xl/_rels/workbook.xml.rels",
                "<Relationships><Relationship Id=\"rId2\" Target=\"worksheets/sheet2.xml\"/></Relationships>"
                    .to_string(),
            ),
            ("xl/sharedStrings.xml", format!("<sst>{texts}</sst>")),
            ("xl/worksheets/sheet2.xml", format!("<worksheet><sheetData>{sheet}</sheetData></worksheet>")),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        zip.finish().unwrap().into_inner()
    }

    fn read(rows: &[&[&str]]) -> Result<Vec<Price>, String> {
        Prices::read(&document(&workbook(rows))).map(|p| p.all).map_err(|e| e.0)
    }

    const HEAD: [&[&str]; 3] =
        [&["The Pink Sheet"], &["", "Copper", "Coal, South African **"], &["", "($/mt)", "($/mt)"]];

    fn with<'a>(rows: &[&'a [&'a str]]) -> Vec<&'a [&'a str]> {
        HEAD.iter().copied().chain(rows.iter().copied()).collect()
    }

    #[test]
    fn a_workbook_is_read() {
        let all = read(&with(&[
            &["2025M11", "=0", "#VALUE!"],
            &["2025M12", "=9000", "…"],
            &["2026M01", "=1.0E4", "=90.5"],
            &["a remark &amp; more"],
        ]))
        .unwrap();
        let m = |m: &str| m.parse::<Month>().unwrap();
        assert_eq!(all.len(), 2);
        assert_eq!((all[0].name.as_str(), all[0].unit.as_str()), ("Copper", "$/mt"));
        assert_eq!(all[0].months, [(m("2025-12"), 9000.0), (m("2026-01"), 10_000.0)]);
        assert_eq!((all[1].name.as_str(), &all[1].months[..]), ("Coal, South African", &[(m("2026-01"), 90.5)][..]));
    }

    #[test]
    fn workbooks_that_are_something_else() {
        let why = |rows: &[&[&str]]| read(&with(rows)).unwrap_err();
        assert!(why(&[]).contains("no months"));
        assert!(why(&[&["2026M01", "=1"], &["2025M12", "=1"]]).contains("not in order"));
        assert!(why(&[&["2026M01", "=-1"]]).contains("costs -1"));
        assert!(why(&[&["2026M01", "=1e999"]]).contains("holds"));
        assert!(why(&[&["2026M01", "=NaN"]]).contains("holds"));
        assert!(read(&[&["2026M01", "=1"]]).unwrap_err().contains("above the first month"));
        assert!(read(&[&["", "Copper"], &["", "$/mt"], &["2026M01", "=1"]]).unwrap_err().contains("brackets"));
        assert!(
            read(&[&["", "Tin", "Tin"], &["", "($)", "($)"], &["2026M01", "=1"]]).unwrap_err().contains("two prices")
        );
        assert!(Prices::read(&document(b"no archive")).is_err());
        let mut broken = workbook(&with(&[&["2026M01", "=1"]]));
        let n = broken.len();
        broken.truncate(n / 2);
        assert!(Prices::read(&document(&broken)).is_err());
    }

    #[test]
    fn workbooks_that_would_never_end() {
        let why = |texts: &str, sheet: &str| Prices::read(&document(&book(texts, sheet))).unwrap_err().0;
        // One text, to which a million cells may point.
        let long = format!("<si><t>{}</t></si>", "x".repeat(LONGEST_TEXT + 1));
        assert!(why(&long, "").contains("longer than a cell"), "{}", why(&long, ""));
        assert!(why(&"<si/>".repeat(MOST_TEXTS + 1), "").contains("too many texts"));
        // Each attribute is compared with all before it.
        let many: String = (0..300).map(|i| format!(" a{i}=\"\"")).collect();
        assert!(why("", &format!("<row{many}/>")).contains("too many attributes"));
        // The unit of thousands of columns.
        let unit = format!("({})", "x".repeat(300));
        let e = read(&[&["", "Copper"], &["", &unit], &["2026M01", "=1"]]).unwrap_err();
        assert!(e.contains("is too long"), "{e}");
    }

    #[test]
    fn places_of_cells() {
        assert_eq!(place("A1"), Some((1, 1)));
        assert_eq!(place("BC12"), Some((12, 55)));
        assert_eq!(place("XFD1048576"), Some((1_048_576, 16_384)));
        for no in ["", "A", "1", "A0", "a1", "A-1", "ABCD1", "A1B", "A99999999999", "Ä1"] {
            assert_eq!(place(no), None, "{no}");
        }
    }

    #[test]
    fn the_address_is_taken_from_the_page() {
        let link = "https://thedocs.worldbank.org/en/doc/74e8-0050012026/related/CMO-Historical-Data-Monthly.xlsx";
        let page = format!(
            "<a href=\"https://thedocs.worldbank.org/en/doc/1/x.pdf\">a</a> <a href=\"{link}\">Monthly prices</a>"
        );
        assert_eq!(request(&page).unwrap().url, link);
        for no in [
            "".to_string(),
            page.replace("https://thedocs.worldbank.org/", "https://example.org/"),
            page.replace("74e8", "74 e8"),
            "https://thedocs.worldbank.org/x\"> and CMO-Historical-Data-Monthly.xlsx".to_string(),
        ] {
            assert!(request(&no).is_err(), "{no}");
        }
    }
}
