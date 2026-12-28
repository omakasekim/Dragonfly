//! Names that official texts give to countries.

use std::collections::HashMap;
use std::sync::LazyLock;

use dragonfly_core::Country;

use crate::registry::plain_key;

/// Names beside those in the table of countries.
const MORE: &[(&str, &str)] = &[
    ("Bahamas, The", "BHS"),
    ("The Bahamas", "BHS"),
    ("Republic of Belarus", "BLR"),
    ("Bolivia", "BOL"),
    ("Federative Republic of Brazil", "BRA"),
    ("Brunei", "BRN"),
    ("PRC", "CHN"),
    ("People's Republic of China", "CHN"),
    ("the PRC", "CHN"),
    ("Cote d Ivoire", "CIV"),
    ("Cote d'Ivoire", "CIV"),
    ("Ivory Coast", "CIV"),
    ("Congo (Democratic Republic)", "COD"),
    ("Congo, Democratic Republic of the", "COD"),
    ("Democratic Republic of the Congo", "COD"),
    ("Congo", "COG"),
    ("Congo, Republic of the", "COG"),
    ("Cabo Verde", "CPV"),
    ("Cape Verde", "CPV"),
    ("Curacao", "CUW"),
    ("Netherlands Antilles", "CUW"),
    ("Czech Republic", "CZE"),
    ("Falkland Islands", "FLK"),
    ("Micronesia, Federated States of", "FSM"),
    ("Great Britain", "GBR"),
    ("UK", "GBR"),
    ("United Kingdom", "GBR"),
    ("Gambia, The", "GMB"),
    ("The Gambia", "GMB"),
    ("Hong Kong", "HKG"),
    ("Isle of Man", "IMN"),
    ("Man, Isle of", "IMN"),
    ("Iran", "IRN"),
    ("Islamic Republic of Iran", "IRN"),
    ("Kyrgyz Republic", "KGZ"),
    ("Saint Kitts and Nevis", "KNA"),
    ("Korea, South", "KOR"),
    ("Republic of Korea", "KOR"),
    ("South Korea", "KOR"),
    ("Lao PDR", "LAO"),
    ("Lao People's Democratic Republic", "LAO"),
    ("Laos", "LAO"),
    ("Macao", "MAC"),
    ("Macau", "MAC"),
    ("Saint Martin", "MAF"),
    ("Moldova", "MDA"),
    ("Republic of Moldova", "MDA"),
    ("Macedonia", "MKD"),
    ("North Macedonia", "MKD"),
    ("North Macedonia, The Republic of", "MKD"),
    ("Northern Mali", "MLI"),
    ("Burma", "MMR"),
    ("Myanmar (Burma)", "MMR"),
    ("Holland", "NLD"),
    ("Republic of Palau", "PLW"),
    ("DPRK", "PRK"),
    ("Democratic People's Republic of Korea", "PRK"),
    ("Korea, North", "PRK"),
    ("North Korea", "PRK"),
    ("Gaza", "PSE"),
    ("North Gaza", "PSE"),
    ("Northern Gaza", "PSE"),
    ("Occupied Palestinian Territories", "PSE"),
    ("Palestinian", "PSE"),
    ("West Bank", "PSE"),
    ("Reunion", "REU"),
    ("Russia", "RUS"),
    ("Russian Federation", "RUS"),
    ("Kingdom of Saudi Arabia", "SAU"),
    ("Slovak Republic", "SVK"),
    ("Eswatini", "SWZ"),
    ("Swaziland", "SWZ"),
    ("Sint Maarten", "SXM"),
    ("Syria", "SYR"),
    ("Syrian Arab Republic", "SYR"),
    ("Republic of Turkiye", "TUR"),
    ("Turkey", "TUR"),
    ("Turkiye", "TUR"),
    ("Republic of China", "TWN"),
    ("Taiwan", "TWN"),
    ("Tanzania", "TZA"),
    ("Crimea", "UKR"),
    ("United States", "USA"),
    ("United States of America", "USA"),
    ("Vatican City State", "VAT"),
    ("Saint Vincent", "VCT"),
    ("Saint Vincent and Grenadines", "VCT"),
    ("Saint Vincent and the Grenadines", "VCT"),
    ("Bolivarian Republic of Venezuela", "VEN"),
    ("Venezuela", "VEN"),
    ("British Virgin Islands", "VGB"),
    ("Virgin Islands, British", "VGB"),
    ("Socialist Republic of Vietnam", "VNM"),
    ("Viet Nam", "VNM"),
    ("Vietnam", "VNM"),
    ("Kosovo", "XKX"),
    ("Republic of South Africa", "ZAF"),
];

fn key(name: &str) -> String {
    let name = plain_key(&name.trim_start_matches("Region: ").replace('&', " and "));
    name.split(' ').map(|w| if w == "st" { "saint" } else { w }).collect::<Vec<_>>().join(" ")
}

static BY_NAME: LazyLock<HashMap<String, Country>> = LazyLock::new(|| {
    let more = MORE.iter().map(|(name, iso3)| (key(name), iso3.parse().expect("a code of the table")));
    Country::all().map(|c| (key(c.name()), c)).chain(more).collect()
});

/// A country by its name. `None` for one that we do not know, for a region between two, and for a flag that a ship only
/// pretends to have ("Mozambique (False)"): nobody guesses.
pub fn by_name(name: &str) -> Option<Country> {
    BY_NAME.get(&key(name)).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_have_many_names_in_the_lists() {
        for (name, iso3) in [
            ("Korea, North", "PRK"),
            ("DPRK", "PRK"),
            ("Congo, Democratic Republic of the", "COD"),
            ("Congo", "COG"),
            ("Cote d Ivoire", "CIV"),
            ("Cote d'Ivoire", "CIV"),
            ("St. Kitts & Nevis", "KNA"),
            ("Antigua & Barbuda", "ATG"),
            ("St Lucia", "LCA"),
            ("Region: West Bank", "PSE"),
            ("Region: Iran", "IRN"),
            ("PANAMA", "PAN"),
            ("Tokelau", "TKL"),
        ] {
            assert_eq!(by_name(name).map(|c| c.to_string()), Some(iso3.to_string()), "{name}");
        }
        for no in ["", "Unknown", "None Identified", "Mozambique (False)", "Region: Kafia Kingi", "Korea", "Region: "] {
            assert_eq!(by_name(no), None, "{no}");
        }
    }
}
