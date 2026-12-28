//! The UK Sanctions List. Since the 28th of January 2026 it is the only one: the older list of the Treasury has ended.

use dragonfly_core::{Failure, Fetch, Maybe, Registry, Request};
use serde_json::Value;

use super::{Entry, EntryKind, List, NameKind, Number, country_by_name, day};
use crate::xml::{self, Element};

const PAGE: &str = "https://www.gov.uk/api/content/government/publications/the-uk-sanctions-list";
/// Where the Foreign Office keeps the file. The page can say which file it is, but it cannot send us anywhere else.
const HOST: &str = "https://sanctionslist.fcdo.gov.uk/";

/// Where the list is in the made-up world.
pub(super) const MADE_UP: &str = "https://sanctionslist.fcdo.gov.uk/made-up/UK-Sanctions-List.xml";

pub(super) fn made_up_catalogue() -> (&'static str, String) {
    (PAGE, serde_json::json!({"details": {"attachments": [{"url": MADE_UP}]}}).to_string())
}

/// The address of the file as XML, as the page of the list names it.
pub fn locate(fetch: &dyn Fetch) -> Result<String, Failure> {
    let request = Request::new("uk_catalogue", PAGE, "GOV.UK: Open Government Licence v3.0").accept("application/json");
    let text = fetch.fetch(&request)?.text(request.max_bytes)?;
    address(&text)
}

fn address(page: &str) -> Result<String, Failure> {
    let no = |why: &str| Failure(format!("the page of the UK Sanctions List: {why}"));
    let json: Value = serde_json::from_str(page).map_err(|e| no(&e.to_string()))?;
    let files = json["details"]["attachments"].as_array().ok_or_else(|| no("it names no files"))?;
    let mut links =
        files.iter().filter_map(|f| f["url"].as_str()).filter(|u| u.starts_with(HOST) && u.ends_with(".xml"));
    match (links.next(), links.next()) {
        (Some(one), None) => Ok(one.to_string()),
        (None, _) => Err(no("it has no address for the list as XML")),
        (Some(a), Some(b)) => Err(no(&format!("it has two addresses for the list as XML, {a} and {b}"))),
    }
}

pub fn from_xml(text: &str) -> Result<List, Failure> {
    let mut entries = Vec::new();
    let head = xml::each(text, "Designation", &mut |e| {
        entries.push(entry(&e));
        Ok(())
    })?;
    if head.name != "Designations" {
        return Err(Failure(format!("this is not the list, but <{}>", head.name)));
    }
    let date = head.value(&["DateGenerated"]);
    let published = day(&date, 1, 0).ok_or_else(|| Failure(format!("its day is {date:?}")))?;
    List::new(Registry::UkSanctions, Maybe::Known(published), entries)
}

fn entry(e: &Element) -> Entry {
    let kind = match e.value(&["IndividualEntityShip"]).as_str() {
        "Individual" => EntryKind::Person,
        "Entity" => EntryKind::Entity,
        "Ship" => EntryKind::Vessel,
        _ => EntryKind::Other,
    };
    let mut out = Entry::new(e.value(&["UniqueID"]), kind);
    if let Some(d) = day(&e.value(&["DateDesignated"]), 1, 0) {
        out.listed_on = Maybe::Known(d);
    }
    for n in e.all(&["Names", "Name"]) {
        // The first five are given names in their order, the sixth is the family name or the whole name of a firm.
        let first: Vec<String> = (1..=5).map(|i| n.value(&[&format!("Name{i}")])).filter(|t| !t.is_empty()).collect();
        let (first, last) = (first.join(" "), n.value(&["Name6"]));
        let (name, turned) = match (first.as_str(), last.as_str()) {
            ("", l) => (l.to_string(), None),
            (f, "") => (f.to_string(), None),
            (f, l) => (format!("{f} {l}"), Some(format!("{l}, {f}"))),
        };
        let strength = n.value(&["AliasStrength"]).to_ascii_lowercase();
        let kind = match n.value(&["NameType"]).to_ascii_lowercase().as_str() {
            _ if strength.starts_with("low") => NameKind::WeakAlias,
            "primary name" => NameKind::Primary,
            _ => NameKind::Alias,
        };
        out.name(kind, name, turned);
    }
    for n in e.values(&["NonLatinNames", "NonLatinName", "NameNonLatinScript"]) {
        out.name(NameKind::OtherScript, n, None);
    }
    out.programmes = e.values(&["RegimeName"]);
    out.measures =
        e.value(&["SanctionsImposed"]).split('|').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect();
    for (kind, path) in [
        ("IMO", &["ShipDetails", "Ship", "IMONumbers", "IMONumber"][..]),
        ("passport", &["IndividualDetails", "Individual", "PassportDetails", "Passport", "PassportNumber"]),
        (
            "national identifier",
            &[
                "IndividualDetails",
                "Individual",
                "NationalIdentifierDetails",
                "NationalIdentifier",
                "NationalIdentifierNumber",
            ],
        ),
        (
            "business registration",
            &["EntityDetails", "Entity", "BusinessRegistrationNumbers", "BusinessRegistrationNumber"],
        ),
        ("UN reference", &["UNReferenceNumber"]),
        ("OFSI group", &["OFSIGroupID"]),
    ] {
        for value in e.values(path) {
            let value = value.strip_prefix("IMO").map(|v| v.trim().to_string()).unwrap_or(value);
            if value.bytes().any(|b| b.is_ascii_digit()) {
                out.numbers.push(Number { kind: kind.into(), value });
            }
        }
    }
    for path in [
        &["Addresses", "Address", "AddressCountry"][..],
        &["IndividualDetails", "Individual", "Nationalities", "Nationality"],
        &["ShipDetails", "Ship", "CurrentBelievedFlagOfShips", "CurrentBelievedFlagOfShip"],
    ] {
        for c in e.values(path) {
            out.country(country_by_name(&c));
        }
    }
    out.remarks = [e.value(&["OtherInformation"]), e.value(&["UKStatementofReasons"])]
        .into_iter()
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join("; ");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_address_is_the_one_of_the_foreign_office_only() {
        let page = |urls: &[&str]| {
            let files: Vec<Value> = urls.iter().map(|u| serde_json::json!({"title": "x", "url": u})).collect();
            serde_json::json!({"details": {"attachments": files}}).to_string()
        };
        let good = "https://sanctionslist.fcdo.gov.uk/docs/UK-Sanctions-List.xml";
        let csv = "https://sanctionslist.fcdo.gov.uk/docs/UK-Sanctions-List.csv";
        assert_eq!(address(&page(&[csv, good])).unwrap(), good);
        let elsewhere = "https://sanctionslist.fcdo.gov.uk.example.org/docs/UK-Sanctions-List.xml";
        for bad in [page(&[csv]), page(&[elsewhere]), page(&[]), "{}".into(), "<html>".into()] {
            assert!(address(&bad).is_err(), "{bad}");
        }
        assert!(
            address(&page(&[good, "https://sanctionslist.fcdo.gov.uk/new.xml"]))
                .unwrap_err()
                .0
                .contains("two addresses")
        );
    }
}
