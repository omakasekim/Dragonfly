//! The lists of the Office of Foreign Assets Control of the US Treasury.
//!
//! It gives them out as XML and as four CSV files that belong together. The XML says more: the day of the list, how many
//! entries it has, which aliases are weak, and numbers in fields of their own.

use dragonfly_core::{Failure, Maybe, Registry};

use super::{Entry, EntryKind, List, NameKind, Number, country_by_name, day};
use crate::xml::{self, Element, words};

fn kind(text: &str) -> EntryKind {
    match text.to_ascii_lowercase().as_str() {
        "individual" => EntryKind::Person,
        "entity" => EntryKind::Entity,
        "vessel" => EntryKind::Vessel,
        "aircraft" => EntryKind::Aircraft,
        _ => EntryKind::Other,
    }
}

/// `LAST, First` and `First LAST`.
fn both(first: &str, last: &str) -> (String, Option<String>) {
    match (first, last) {
        ("", l) => (l.to_string(), None),
        (f, "") => (f.to_string(), None),
        (f, l) => (format!("{l}, {f}"), Some(format!("{f} {l}"))),
    }
}

/// `Vessel Registration Identification: IMO 7406784` is a number of the kind `IMO`.
fn number(kind: &str, value: &str) -> Number {
    match value.strip_prefix("IMO ") {
        Some(imo) => Number { kind: "IMO".into(), value: imo.trim().into() },
        None => Number { kind: kind.trim_end_matches(':').into(), value: value.into() },
    }
}

/// What stands among the numbers of the XML without being one. It goes to the remarks.
fn is_remark(kind: &str) -> bool {
    [
        "Additional Sanctions Information",
        "Aircraft Manufacture Date",
        "Aircraft Model",
        "Aircraft Operator",
        "CAATSA",
        "Effective Date",
        "Executive Order",
        "Former Vessel Flag",
        "Gender",
        "Listing Date",
        "Organization Established Date",
        "Organization Type",
        "Other Vessel",
        "Secondary sanctions risk",
        "Target Type",
        "Transactions Prohibited",
        "Vessel Year of Build",
    ]
    .iter()
    .any(|k| kind.starts_with(k))
}

pub fn from_xml(registry: Registry, text: &str) -> Result<List, Failure> {
    let mut entries = Vec::new();
    let head = xml::each(text, "sdnEntry", &mut |e| {
        entries.push(entry(&e));
        Ok(())
    })?;
    let info = head.all(&["publshInformation"]).first().copied().cloned().unwrap_or_default();
    let said = info.value(&["Record_Count"]);
    if said != entries.len().to_string() {
        return Err(Failure(format!("it says that it has {said:?} entries, and it has {}", entries.len())));
    }
    let date = info.value(&["Publish_Date"]);
    let published = day(&date, 0, 1).ok_or_else(|| Failure(format!("its day is {date:?}")))?;
    List::new(registry, Maybe::Known(published), entries)
}

fn entry(e: &Element) -> Entry {
    let mut out = Entry::new(e.value(&["uid"]), kind(&e.value(&["sdnType"])));
    let (name, turned) = both(&e.value(&["firstName"]), &e.value(&["lastName"]));
    out.name(NameKind::Primary, name, turned);
    for a in e.all(&["akaList", "aka"]) {
        let (name, turned) = both(&a.value(&["firstName"]), &a.value(&["lastName"]));
        out.name(if a.value(&["category"]) == "weak" { NameKind::WeakAlias } else { NameKind::Alias }, name, turned);
    }
    out.programmes = e.values(&["programList", "program"]);
    let mut remarks = vec![e.value(&["title"]), e.value(&["remarks"])];
    for n in e.all(&["idList", "id"]) {
        let (kind, value) = (n.value(&["idType"]), n.value(&["idNumber"]));
        if is_remark(&kind) {
            remarks.push(words(&format!("{kind} {value}")));
        } else if !value.is_empty() {
            out.numbers.push(number(&kind, &value));
        }
    }
    for (kind, name) in [("Vessel owner:", "vesselOwner"), ("Vessel type:", "vesselType")] {
        let value = e.value(&["vesselInfo", name]);
        remarks.push(if value.is_empty() { value } else { format!("{kind} {value}") });
    }
    let sign = e.value(&["vesselInfo", "callSign"]);
    if !sign.is_empty() {
        out.numbers.push(Number { kind: "call sign".into(), value: sign });
    }
    for path in [
        &["addressList", "address", "country"][..],
        &["nationalityList", "nationality", "country"],
        &["citizenshipList", "citizenship", "country"],
        &["vesselInfo", "vesselFlag"],
    ] {
        for c in e.values(path) {
            out.country(country_by_name(&c));
        }
    }
    out.remarks = remarks.into_iter().filter(|r| !r.is_empty()).collect::<Vec<_>>().join("; ");
    out
}

/// `-0- ` stands for nothing.
fn field(r: &csv::StringRecord, i: usize) -> String {
    let t = words(r.get(i).unwrap_or_default());
    if t == "-0-" { String::new() } else { t }
}

fn records(name: &str, text: &str, columns: usize) -> Result<Vec<csv::StringRecord>, Failure> {
    // The files end with the end-of-file character of CP/M.
    let text = text.trim_end_matches(['\u{1a}', '\r', '\n', ' ']);
    let mut csv = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(text.as_bytes());
    let mut out = Vec::new();
    for r in csv.records() {
        let r = r.map_err(|e| Failure(format!("{name}: {e}")))?;
        if r.len() != columns {
            return Err(Failure(format!("{name}: a row has {} columns and not {columns}: {:?}", r.len(), r.get(0))));
        }
        out.push(r);
    }
    Ok(out)
}

/// The columns of `SDN.CSV`: number, name, kind, programmes, title, call sign, type of the ship, its tonnage and gross
/// register tonnage, flag, owner, remarks.
const COLUMNS: usize = 12;

/// Reads the list from its CSV files: `SDN.CSV`, `ALT.CSV` with the aliases, `ADD.CSV` with the addresses, and
/// `SDN_COMMENTS.CSV` with the ends of long remarks. They do not say of what day they are, and weak aliases are only
/// mentioned in the remarks.
pub fn from_csv(sdn: &str, alt: &str, add: &str, comments: &str) -> Result<List, Failure> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut at = std::collections::HashMap::new();
    let turn = |kind: EntryKind, name: &str| match (kind, name.split_once(", ")) {
        (EntryKind::Person, Some((last, first))) => Some(format!("{first} {last}")),
        _ => None,
    };
    for r in records("SDN.CSV", sdn, COLUMNS)? {
        let kind = match field(&r, 2).as_str() {
            // That is how it marks firms.
            "" => EntryKind::Entity,
            t => kind(t),
        };
        let mut e = Entry::new(field(&r, 0), kind);
        let name = field(&r, 1);
        let turned = turn(kind, &name);
        e.name(NameKind::Primary, name, turned);
        e.programmes = field(&r, 3)
            .split("] [")
            .map(|p| p.trim_matches(['[', ']', ' ']).to_string())
            .filter(|p| !p.is_empty())
            .collect();
        e.country(country_by_name(&field(&r, 9)));
        e.remarks = [field(&r, 4), field(&r, 11)].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("; ");
        if at.insert(e.id.clone(), entries.len()).is_some() {
            return Err(Failure(format!("SDN.CSV has two entries with the number {}", e.id)));
        }
        entries.push(e);
    }
    let find = |file: &str, r: &csv::StringRecord| -> Result<usize, Failure> {
        let id = field(r, 0);
        at.get(&id)
            .copied()
            .ok_or_else(|| Failure(format!("{file} names the entry {id:?}, which SDN.CSV does not have")))
    };
    for r in records("SDN_COMMENTS.CSV", comments, 2)? {
        let i = find("SDN_COMMENTS.CSV", &r)?;
        // It goes on in the middle of a word.
        entries[i].remarks.push_str(&field(&r, 1));
    }
    for r in records("ALT.CSV", alt, 5)? {
        let i = find("ALT.CSV", &r)?;
        let name = field(&r, 3);
        let turned = turn(entries[i].kind, &name);
        entries[i].name(NameKind::Alias, name, turned);
    }
    for r in records("ADD.CSV", add, 6)? {
        let i = find("ADD.CSV", &r)?;
        entries[i].country(country_by_name(&field(&r, 4)));
    }
    for e in &mut entries {
        for part in e.remarks.clone().split("; ") {
            let part = part.trim_end_matches('.');
            if let Some(imo) =
                part.split("IMO ").nth(1).filter(|p| p.len() == 7 && p.bytes().all(|b| b.is_ascii_digit()))
            {
                e.numbers.push(Number { kind: "IMO".into(), value: imo.into() });
            }
            let of = ["nationality ", "alt. nationality ", "citizen ", "alt. citizen "];
            e.country(of.iter().find_map(|p| part.strip_prefix(p)).and_then(country_by_name));
            // Weak aliases stand here in single quotes: a.k.a. 'NAME'
            let weak =
                ["a.k.a. '", "f.k.a. '", "n.k.a. '"].iter().find_map(|p| part.strip_prefix(p)?.strip_suffix('\''));
            if let Some(name) = weak {
                let turned = turn(e.kind, name);
                e.name(NameKind::WeakAlias, name.to_string(), turned);
            }
        }
    }
    List::new(Registry::OfacSdn, Maybe::unknown("the CSV files of OFAC do not say of what day they are"), entries)
}
