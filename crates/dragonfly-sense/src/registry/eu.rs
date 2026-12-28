//! The consolidated list of persons, groups and entities under financial sanctions of the European Union.

use dragonfly_core::{Country, Date, Failure, Fetch, Maybe, Registry, Request};
use serde_json::Value;

use super::{Entry, EntryKind, List, NameKind, Number, country_by_name};
use crate::xml::{self, Element, words};

const CATALOGUE: &str = "https://data.europa.eu/api/hub/search/datasets/consolidated-list-of-persons-groups-and-entities-subject-to-eu-financial-sanctions";
const TITLE: &str = "Consolidated Financial Sanctions File 1.1";
/// Where the Commission keeps the file. The catalogue can say which file it is, but it cannot send us anywhere else.
const HOST: &str = "https://webgate.ec.europa.eu/";

/// Where the list is in the made-up world.
pub(super) const MADE_UP: &str = "https://webgate.ec.europa.eu/made-up/xmlFullSanctionsList_1_1/content";

pub(super) fn made_up_catalogue() -> (&'static str, String) {
    let file = serde_json::json!({"title": {"en": TITLE}, "format": {"id": "XML"}, "access_url": [MADE_UP]});
    (CATALOGUE, serde_json::json!({"result": {"distributions": [file]}}).to_string())
}

/// The address of the file, which stands nowhere but in the catalogue of the EU.
pub fn locate(fetch: &dyn Fetch) -> Result<String, Failure> {
    let request = Request::new(
        "eu_catalogue",
        CATALOGUE,
        "European Commission, data.europa.eu: reuse is allowed with the source named (CC BY 4.0)",
    )
    .accept("application/json");
    let text = fetch.fetch(&request)?.text(request.max_bytes)?;
    address(&text)
}

fn address(catalogue: &str) -> Result<String, Failure> {
    let no = |why: &str| Failure(format!("the catalogue of the EU: {why}"));
    let json: Value = serde_json::from_str(catalogue).map_err(|e| no(&e.to_string()))?;
    let all = json["result"]["distributions"].as_array().ok_or_else(|| no("it names no files"))?;
    // Title and form both: the entry for the EU Sanctions Map also has an address, and it is the one of another file.
    let ours = all.iter().filter(|d| {
        let form = &d["format"];
        d["title"]["en"].as_str().is_some_and(|t| words(t) == TITLE)
            && [&form["id"], &form["label"]].iter().any(|f| f.as_str().is_some_and(|f| f.eq_ignore_ascii_case("xml")))
    });
    let links: Vec<&str> = ours
        .flat_map(|d| [&d["download_url"], &d["access_url"]])
        .flat_map(|u| u.as_array().map_or_else(|| vec![u], |a| a.iter().collect()))
        .filter_map(Value::as_str)
        .filter(|u| u.starts_with(HOST) && u.contains("xml"))
        .collect();
    let first = links.first().ok_or_else(|| no("it has no address for the list as XML"))?;
    match links.iter().find(|l| *l != first) {
        None => Ok(first.to_string()),
        Some(other) => Err(no(&format!("it has two addresses for the list as XML, {first} and {other}"))),
    }
}

pub fn from_xml(text: &str) -> Result<List, Failure> {
    let mut entries = Vec::new();
    let head = xml::each(text, "sanctionEntity", &mut |e| {
        entries.push(entry(&e));
        Ok(())
    })?;
    if head.name != "export" {
        return Err(Failure(format!("this is no export of the list, but <{}>", head.name)));
    }
    let date = head.attribute("generationDate");
    let published: Date =
        date.get(..10).and_then(|d| d.parse().ok()).ok_or_else(|| Failure(format!("its day is {date:?}")))?;
    List::new(Registry::EuSanctions, Maybe::Known(published), entries)
}

fn entry(e: &Element) -> Entry {
    let kind = match e.all(&["subjectType"]).first().map(|t| t.attribute("code")) {
        Some("person") => EntryKind::Person,
        Some("enterprise") => EntryKind::Entity,
        _ => EntryKind::Other,
    };
    let mut out = Entry::new(e.attribute("euReferenceNumber").to_string(), kind);
    if let Ok(d) = e.attribute("designationDate").parse() {
        out.listed_on = Maybe::Known(d);
    }
    let mut primary = true;
    for n in e.all(&["nameAlias"]) {
        let whole = words(n.attribute("wholeName"));
        let (last, first) = (n.attribute("lastName"), [n.attribute("firstName"), n.attribute("middleName")].join(" "));
        let turned = (!last.is_empty() && !first.trim().is_empty()).then(|| words(&format!("{last}, {first}")));
        let kind = if super::names::is_other_script(&whole) {
            NameKind::OtherScript
        } else if n.attribute("strong") == "false" {
            NameKind::WeakAlias
        } else if std::mem::take(&mut primary) {
            NameKind::Primary
        } else {
            NameKind::Alias
        };
        out.name(kind, whole, turned);
    }
    for r in e.all(&["regulation"]) {
        let programme = r.attribute("programme").to_string();
        if !programme.is_empty() && !out.programmes.contains(&programme) {
            out.programmes.push(programme);
        }
        out.act = Some((r.attribute("numberTitle").to_string(), r.value(&["publicationUrl"])));
    }
    for i in e.all(&["identification"]) {
        let value = words(i.attribute("number"));
        if value.bytes().any(|b| b.is_ascii_digit()) {
            let kind = i.attribute("identificationTypeCode");
            let value =
                value.strip_prefix("IMO").map(|v| v.trim().to_string()).filter(|_| kind == "imo").unwrap_or(value);
            out.numbers.push(Number { kind: if kind == "imo" { "IMO".into() } else { kind.into() }, value });
        }
    }
    for path in ["address", "citizenship"] {
        for c in e.all(&[path]) {
            let code = Country::from_iso2(c.attribute("countryIso2Code"));
            out.country(code.or_else(|| country_by_name(c.attribute("countryDescription"))));
        }
    }
    out.remarks = e.values(&["remark"]).join("; ");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue(files: &str) -> String {
        format!(r#"{{"result": {{"distributions": [{files}]}}}}"#)
    }

    fn file(title: &str, form: &str, url: &str) -> String {
        format!(
            r#"{{"title": {{"en": "{title}", "de": "x"}}, "format": {{"id": "{form}", "label": "{form}"}}, "access_url": ["{url}"], "download_url": null}}"#
        )
    }

    const GOOD: &str = "https://webgate.ec.europa.eu/files/xmlFullSanctionsList_1_1/content?token=x";

    #[test]
    fn the_address_is_the_one_of_the_right_file_only() {
        let map = file("EU Sanctions Map", "XML", "https://webgate.ec.europa.eu/files/csvFull/xml");
        let old = file(
            "Consolidated Financial Sanctions File 1.0",
            "XML",
            "https://webgate.ec.europa.eu/files/xmlFullSanctionsList/content",
        );
        let csv = file(TITLE, "CSV", "https://webgate.ec.europa.eu/files/csvFullSanctionsList_1_1/content");
        let good = file(TITLE, "XML", GOOD);
        assert_eq!(address(&catalogue(&[map.as_str(), &old, &csv, &good].join(","))).unwrap(), GOOD);
        let elsewhere = file(TITLE, "XML", "https://webgate.ec.europa.eu.example.org/xml");
        for bad in [
            catalogue(&[map.as_str(), &old, &csv].join(",")),
            catalogue(&elsewhere),
            catalogue(""),
            "{}".into(),
            "<html>".into(),
        ] {
            assert!(address(&bad).is_err(), "{bad}");
        }
        let second = file(TITLE, "XML", &format!("{GOOD}2"));
        assert!(address(&catalogue(&[good, second].join(","))).unwrap_err().0.contains("two addresses"));
    }
}
