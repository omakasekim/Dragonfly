//! What the goods behind the six digits are called.
//!
//! The names come with CEPII's trade data, which stage 2 needs anyway. Without them everything works, with codes alone.

use std::collections::BTreeMap;
use std::io::BufReader;

use dragonfly_core::{Document, Failure, Hs6, HsRevision, Store};
use dragonfly_model::baci;
use serde::{Deserialize, Serialize};

use crate::text::{line, read_all};

/// Of the list with the names. The real one has 630 kB.
const MAX_LIST: u64 = 8 << 20;
/// A longer name is cut.
const LONGEST: usize = 90;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Goods(BTreeMap<Hs6, String>);

impl Goods {
    /// The names of these codes of an edition, as far as they are known. A code whose goods have changed until the edition
    /// of the list has none: the name would be that of other goods.
    pub fn of(store: &Store, codes: &[(Hs6, HsRevision)]) -> Result<Goods, Failure> {
        let Some(archive) = store.latest(&baci::request().name())? else { return Ok(Goods::default()) };
        let Some(List { edition, names }) = list(&archive.document)? else { return Ok(Goods::default()) };
        let same = |(code, from): &(Hs6, HsRevision)| {
            *from == edition || code.in_edition(*from, edition) == dragonfly_core::InEdition::Same
        };
        let named = codes.iter().filter(|c| same(c)).filter_map(|c| Some((c.0, names.get(&c.0)?.clone())));
        Ok(Goods(named.collect()))
    }

    pub fn name(&self, code: Hs6) -> Option<&str> {
        self.0.get(&code).map(String::as_str)
    }

    /// Such as `854232 (integrated circuits: memories)`.
    pub fn called(&self, code: Hs6) -> String {
        self.name(code).map_or_else(|| code.to_string(), |n| format!("{code} ({n})"))
    }
}

struct List {
    /// The edition of the HS to which the codes belong.
    edition: HsRevision,
    names: BTreeMap<Hs6, String>,
}

/// The names in an archive of BACI. `None`: it has no list of them.
fn list(archive: &Document) -> Result<Option<List>, Failure> {
    let fail = |e: &dyn std::fmt::Display| Failure(format!("{}: {e}", archive.provenance.url));
    let mut zip = zip::ZipArchive::new(BufReader::new(archive.open()?)).map_err(|e| fail(&e))?;
    let found = zip.file_names().flatten().find_map(|n| Some((edition(&n)?, n.into_owned())));
    let Some((edition, name)) = found else { return Ok(None) };
    let text = read_all(zip.by_name(&name).map_err(|e| fail(&e))?, MAX_LIST).map_err(|e| fail(&e))?;
    let mut names = BTreeMap::new();
    // One bad line leaves one code without a name.
    for row in csv::ReaderBuilder::new().flexible(true).from_reader(&text[..]).byte_records().flatten() {
        let (Some(code), Some(text)) = (row.get(0), row.get(1)) else { continue };
        let (code, text) = (String::from_utf8_lossy(code), String::from_utf8_lossy(text));
        if let (Ok(code), false) = (code.trim().parse(), text.trim().is_empty()) {
            names.insert(code, short(&text));
        }
    }
    Ok(Some(List { edition, names }))
}

/// Of `product_codes_HS22_V202601.csv`.
fn edition(name: &str) -> Option<HsRevision> {
    let year: i16 = name.strip_prefix("product_codes_HS")?.strip_suffix(".csv")?.split('_').next()?.parse().ok()?;
    let year = if year > 80 { 1900 + year } else { 2000 + year };
    HsRevision::ALL.into_iter().find(|r| r.year() == year)
}

/// The first letter small, as it stands in a sentence, and cut at a word if it is long.
fn short(text: &str) -> String {
    let text = line(text, 400);
    let mut letters = text.chars();
    let first = letters.next().map(|c| c.to_lowercase().to_string()).unwrap_or_default();
    // Not of an abbreviation.
    let text = if letters.clone().next().is_some_and(char::is_lowercase) { first + letters.as_str() } else { text };
    if text.chars().count() <= LONGEST {
        return text;
    }
    let cut: String = text.chars().take(LONGEST).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", cut[..end].trim_end_matches([',', ';', ':', ' ']))
}

#[cfg(test)]
mod tests {
    use dragonfly_core::Fetch;
    use dragonfly_core::world::World;

    use super::*;

    fn code(s: &str) -> Hs6 {
        s.parse().unwrap()
    }

    #[test]
    fn names_come_with_the_trade_data() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let ask = |rev| Goods::of(&store, &["854231", "854232", "010121"].map(|c| (code(c), rev))).unwrap();
        assert_eq!(ask(HsRevision::Hs2022), Goods::default(), "nothing is fetched for them");
        World::new(&store).fetch(&baci::request()).unwrap();
        let g = ask(HsRevision::Hs2022);
        assert_eq!(g.called(code("854232")), "854232 (integrated circuits: memories)");
        assert_eq!(g.called(code("010121")), "010121", "a code without a name stays a code");
        let long = "integrated circuits: processors and controllers, also with memories, amplifiers or clocks…";
        assert_eq!(g.name(code("854231")), Some(long));
        assert_eq!(serde_json::from_str::<Goods>(&serde_json::to_string(&g).unwrap()).unwrap(), g);
    }

    #[test]
    fn a_code_that_meant_other_goods_has_no_name() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        World::new(&store).fetch(&baci::request()).unwrap();
        // Smartphones have a code of their own since 2022.
        assert_eq!(
            code("851713").in_edition(HsRevision::Hs2017, HsRevision::Hs2022),
            dragonfly_core::InEdition::NoSuchCode
        );
        let of = |rev| Goods::of(&store, &[(code("851713"), rev)]).unwrap();
        assert_eq!(of(HsRevision::Hs2022).name(code("851713")), Some("telephones: smartphones"));
        assert_eq!(of(HsRevision::Hs2017).name(code("851713")), None);
    }

    #[test]
    fn names_are_made_short_and_harmless() {
        assert_eq!(short("Asses: live"), "asses: live");
        assert_eq!(short("DVD players"), "DVD players");
        assert_eq!(short("\u{1b}[31mRed\n paint"), "\u{fffd}[31mRed paint");
        let long = "Vehicles: with only compression-ignition internal combustion piston engine (diesel or semi-diesel), cylinder";
        assert_eq!(
            short(long),
            "vehicles: with only compression-ignition internal combustion piston engine (diesel or…"
        );
        assert_eq!(edition("product_codes_HS92_V202601.csv"), Some(HsRevision::Hs1992));
        assert_eq!((edition("product_codes_HS23_V1.csv"), edition("country_codes_V202601.csv")), (None, None));
    }
}
