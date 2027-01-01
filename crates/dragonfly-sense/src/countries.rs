//! Names that official texts give to countries, and where they stand in a text.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;

use dragonfly_core::{Country, Date};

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

/// How titles write a country, in small letters: the shortest names that all others contain.
pub fn names_of(country: Country) -> Vec<String> {
    let more = MORE.iter().filter(|(_, iso3)| *iso3 == country.iso3()).map(|(name, _)| *name);
    let mut all: Vec<String> = std::iter::once(country.name())
        .chain(more)
        .filter(|n| n.len() > 3 && !n.contains([',', '(']))
        .map(str::to_lowercase)
        .collect();
    all.sort_by_key(String::len);
    let mut out: Vec<String> = Vec::new();
    for n in all {
        if !out.iter().any(|o| n.contains(o.as_str())) {
            out.push(n);
        }
    }
    out
}

/// Several countries that a text names in one word.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    Eu,
    Usmca,
    CaftaDr,
    Asean,
    Efta,
    Gcc,
    Mercosur,
    Nato,
    G7,
    /// The countries for which the American tariff has a second column with higher rates.
    ColumnTwo,
    /// "Korea" alone: one of the two.
    Korea,
}

const EU: &str =
    "AUT BEL BGR CYP CZE DEU DNK ESP EST FIN FRA GRC HRV HUN IRL ITA LTU LUX LVA MLT NLD POL PRT ROU SVK SVN SWE";

impl Group {
    fn members(self) -> &'static str {
        match self {
            Group::Eu => EU,
            Group::Usmca => "CAN MEX USA",
            Group::CaftaDr => "CRI DOM GTM HND NIC SLV USA",
            Group::Asean => "BRN IDN KHM LAO MMR MYS PHL SGP THA TLS VNM",
            Group::Efta => "CHE ISL LIE NOR",
            Group::Gcc => "ARE BHR KWT OMN QAT SAU",
            Group::Mercosur => "ARG BOL BRA PRY URY",
            Group::Nato => {
                "ALB BEL BGR CAN CZE DEU DNK ESP EST FIN FRA GBR GRC HRV HUN ISL ITA LTU LUX LVA MKD MNE NLD NOR POL PRT ROU \
                 SVK SVN SWE TUR USA"
            }
            Group::G7 => "CAN DEU FRA GBR ITA JPN USA",
            Group::ColumnTwo => "BLR CUB PRK RUS",
            Group::Korea => "KOR PRK",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Group::Eu => "the European Union",
            Group::Usmca => "the USMCA",
            Group::CaftaDr => "the CAFTA-DR",
            Group::Asean => "the ASEAN",
            Group::Efta => "the EFTA",
            Group::Gcc => "the Gulf Cooperation Council",
            Group::Mercosur => "the Mercosur",
            Group::Nato => "the NATO",
            Group::G7 => "the G7",
            Group::ColumnTwo => "the countries of column 2 of the American tariff",
            Group::Korea => "Korea, without saying which one",
        }
    }

    /// Whether a country belongs to it. The United Kingdom applied the duties of the European Union until the end of 2020.
    pub fn has(self, country: Country, day: Date) -> bool {
        self.members().split(' ').any(|m| m == country.iso3())
            || (self == Group::Eu && country.iso3() == "GBR" && day < Date::constant(2021, 1, 1))
    }
}

const GROUPS: &[(&str, Group)] = &[
    ("European Union", Group::Eu),
    ("EU", Group::Eu),
    ("USMCA", Group::Usmca),
    ("CAFTA-DR", Group::CaftaDr),
    ("CAFTA", Group::CaftaDr),
    ("ASEAN", Group::Asean),
    ("EFTA", Group::Efta),
    ("Gulf Cooperation Council", Group::Gcc),
    ("MERCOSUR", Group::Mercosur),
    ("Mercosur", Group::Mercosur),
    ("NATO", Group::Nato),
    ("G7", Group::G7),
    ("Column 2", Group::ColumnTwo),
    ("column 2", Group::ColumnTwo),
    ("Korea", Group::Korea),
];

/// Places that bear the name of a country and are not that country.
const OTHER_PLACES: &[&str] = &["Inner Mongolia", "New Jersey", "New Mexico", "Northern Ireland", "State of Georgia"];

/// What is said of the goods and people of a country.
const ADJECTIVES: &[(&str, &str)] = &[
    ("Afghan", "AFG"),
    ("Algerian", "DZA"),
    ("Angolan", "AGO"),
    ("Argentine", "ARG"),
    ("Argentinian", "ARG"),
    ("Armenian", "ARM"),
    ("Australian", "AUS"),
    ("Austrian", "AUT"),
    ("Azerbaijani", "AZE"),
    ("Bahraini", "BHR"),
    ("Bangladeshi", "BGD"),
    ("Belarusian", "BLR"),
    ("Belgian", "BEL"),
    ("Bolivian", "BOL"),
    ("Brazilian", "BRA"),
    ("British", "GBR"),
    ("Bulgarian", "BGR"),
    ("Burmese", "MMR"),
    ("Cambodian", "KHM"),
    ("Canadian", "CAN"),
    ("Chilean", "CHL"),
    ("Chinese", "CHN"),
    ("Colombian", "COL"),
    ("Costa Rican", "CRI"),
    ("Croatian", "HRV"),
    ("Cuban", "CUB"),
    ("Cypriot", "CYP"),
    ("Czech", "CZE"),
    ("Danish", "DNK"),
    ("Dominican", "DOM"),
    ("Dutch", "NLD"),
    ("Ecuadorian", "ECU"),
    ("Egyptian", "EGY"),
    ("Emirati", "ARE"),
    ("Estonian", "EST"),
    ("Ethiopian", "ETH"),
    ("Filipino", "PHL"),
    ("Finnish", "FIN"),
    ("French", "FRA"),
    ("Georgian", "GEO"),
    ("German", "DEU"),
    ("Greek", "GRC"),
    ("Guatemalan", "GTM"),
    ("Honduran", "HND"),
    ("Hungarian", "HUN"),
    ("Icelandic", "ISL"),
    ("Indian", "IND"),
    ("Indonesian", "IDN"),
    ("Iranian", "IRN"),
    ("Iraqi", "IRQ"),
    ("Irish", "IRL"),
    ("Israeli", "ISR"),
    ("Italian", "ITA"),
    ("Japanese", "JPN"),
    ("Jordanian", "JOR"),
    ("Kazakh", "KAZ"),
    ("Kenyan", "KEN"),
    ("Korean", "KOR"),
    ("Kuwaiti", "KWT"),
    ("Kyrgyz", "KGZ"),
    ("Latvian", "LVA"),
    ("Lebanese", "LBN"),
    ("Libyan", "LBY"),
    ("Lithuanian", "LTU"),
    ("Malaysian", "MYS"),
    ("Mexican", "MEX"),
    ("Moldovan", "MDA"),
    ("Mongolian", "MNG"),
    ("Moroccan", "MAR"),
    ("Nicaraguan", "NIC"),
    ("Nigerian", "NGA"),
    ("North Korean", "PRK"),
    ("Norwegian", "NOR"),
    ("Omani", "OMN"),
    ("Pakistani", "PAK"),
    ("Panamanian", "PAN"),
    ("Paraguayan", "PRY"),
    ("Peruvian", "PER"),
    ("Philippine", "PHL"),
    ("Polish", "POL"),
    ("Portuguese", "PRT"),
    ("Qatari", "QAT"),
    ("Romanian", "ROU"),
    ("Russian", "RUS"),
    ("Salvadoran", "SLV"),
    ("Saudi", "SAU"),
    ("Serbian", "SRB"),
    ("Singaporean", "SGP"),
    ("Slovak", "SVK"),
    ("Slovenian", "SVN"),
    ("South African", "ZAF"),
    ("South Korean", "KOR"),
    ("Spanish", "ESP"),
    ("Sri Lankan", "LKA"),
    ("Swedish", "SWE"),
    ("Swiss", "CHE"),
    ("Syrian", "SYR"),
    ("Taiwanese", "TWN"),
    ("Tajik", "TJK"),
    ("Thai", "THA"),
    ("Tunisian", "TUN"),
    ("Turkish", "TUR"),
    ("Turkmen", "TKM"),
    ("Ukrainian", "UKR"),
    ("Uruguayan", "URY"),
    ("Uzbek", "UZB"),
    ("Venezuelan", "VEN"),
    ("Vietnamese", "VNM"),
    ("Yemeni", "YEM"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Who {
    Country(Country),
    Group(Group),
}

impl std::fmt::Display for Who {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Who::Country(c) => c.fmt(f),
            Who::Group(g) => f.pad(g.name()),
        }
    }
}

impl Who {
    pub fn has(self, country: Country, day: Date) -> bool {
        match self {
            Who::Country(c) => c == country,
            Who::Group(g) => g.has(country, day),
        }
    }
}

/// A place in a text that names a country or a group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    /// In bytes.
    pub at: Range<usize>,
    pub who: Who,
    /// `Chinese` instead of `China`.
    pub adjective: bool,
}

struct Named {
    words: Vec<String>,
    /// `None` for a place that only shares the name.
    who: Option<Who>,
    adjective: bool,
}

/// By the first word, the longest name first.
static IN_TEXTS: LazyLock<HashMap<String, Vec<Named>>> = LazyLock::new(|| {
    let country = |c: &str| Some(Who::Country(c.parse().expect("a code of the table")));
    let names = Country::all().map(|c| (c.name(), Some(Who::Country(c)), false));
    let more = MORE.iter().map(|(name, iso3)| (*name, country(iso3), false));
    let groups = GROUPS.iter().map(|(name, g)| (*name, Some(Who::Group(*g)), false));
    let adjectives = ADJECTIVES.iter().map(|(name, iso3)| (*name, country(iso3), true));
    let others = OTHER_PLACES.iter().map(|name| (*name, None, false));
    let mut out: HashMap<String, Vec<Named>> = HashMap::new();
    for (name, who, adjective) in names.chain(more).chain(groups).chain(adjectives).chain(others) {
        // Lists turn a name around, texts do not.
        if name.contains(", ") || name.contains('(') {
            continue;
        }
        let words: Vec<String> = words_of(name).into_iter().map(|w| w.plain).collect();
        if let Some(first) = words.first().cloned() {
            let all = out.entry(first).or_default();
            if !all.iter().any(|n| n.words == words && n.adjective == adjective) {
                all.push(Named { words, who, adjective });
            }
        }
    }
    out.values_mut().for_each(|v| v.sort_by_key(|n| std::cmp::Reverse(n.words.len())));
    out
});

struct Word {
    at: Range<usize>,
    /// Without accents and apostrophes, in small letters.
    plain: String,
    /// The same without the `s` of a genitive.
    bare: Option<String>,
    /// Whether it begins with a capital letter.
    capital: bool,
}

fn words_of(text: &str) -> Vec<Word> {
    let apostrophe = |c: char| matches!(c, '\'' | '’');
    let mut out: Vec<Word> = Vec::new();
    let mut from = None;
    for (i, c) in text.char_indices().chain([(text.len(), ' ')]) {
        match from {
            None if c.is_alphanumeric() => from = Some(i),
            Some(start) if !c.is_alphanumeric() && !apostrophe(c) => {
                let raw = text[start..i].trim_end_matches(apostrophe);
                let genitive = raw.strip_suffix('s').and_then(|r| r.strip_suffix(apostrophe));
                let plain = |w: &str| if w == "St" { "saint".into() } else { plain_key(w).replace(' ', "") };
                out.push(Word {
                    at: start..start + raw.len(),
                    plain: plain(raw),
                    bare: genitive.map(plain),
                    capital: raw.chars().next().is_some_and(|c| c.is_uppercase() || c.is_numeric()),
                });
                from = None;
            }
            _ => {}
        }
    }
    out
}

/// Every place at which a text names a country, a group or their goods and people, from the first to the last. A name inside
/// of a longer one does not count: in "People's Republic of China" there is no Republic of China. Small letters are no
/// country: china is made of clay.
pub fn mentions(text: &str) -> Vec<Mention> {
    let words = words_of(text);
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let fits = |n: &&Named| {
            let here = &words[i..];
            // A name goes on over spaces and hyphens, and not over the end of a sentence.
            let together = |k: usize| {
                let between = &text[here[k].at.end..here[k + 1].at.start];
                let between = if here[k].at.len() == 2 { between.trim_start_matches('.') } else { between };
                between.chars().all(|c| c.is_whitespace() || c == '-') && between.len() < 8
            };
            n.words.len() <= here.len()
                && (words[i].capital || n.words[0] == "column")
                && (0..n.words.len() - 1).all(|k| here[k].plain == n.words[k] && together(k))
                && n.words.last().is_some_and(|last| {
                    let w = &here[n.words.len() - 1];
                    w.plain == *last || w.bare.as_ref() == Some(last)
                })
        };
        let named = IN_TEXTS.get(&words[i].plain).or_else(|| IN_TEXTS.get(words[i].bare.as_ref()?));
        match named.and_then(|all| all.iter().find(fits)) {
            Some(n) => {
                let end = words[i + n.words.len() - 1].at.end;
                if let Some(who) = n.who {
                    out.push(Mention { at: words[i].at.start..end, who, adjective: n.adjective });
                }
                i += n.words.len();
            }
            None => i += 1,
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_in_a_text() {
        let found = |text: &str| -> Vec<String> {
            let one = |m: Mention| {
                let who = match m.who {
                    Who::Country(c) => c.to_string(),
                    Who::Group(g) => format!("{g:?}"),
                };
                format!("{}={who}{}", &text[m.at], if m.adjective { "~" } else { "" })
            };
            mentions(text).into_iter().map(one).collect()
        };
        assert_eq!(
            found("All articles that are products of the People's Republic of China (PRC), and China's own"),
            ["People's Republic of China=CHN", "PRC=CHN", "China's=CHN"]
        );
        assert_eq!(found("the People’s Republic of China"), ["People’s Republic of China=CHN"]);
        assert_eq!(
            found("goods of Argentina, Sri Lanka, Trinidad and Tobago, and the United Kingdom"),
            ["Argentina=ARG", "Sri Lanka=LKA", "Trinidad and Tobago=TTO", "United Kingdom=GBR"]
        );
        assert_eq!(
            found("from Papua New Guinea, Guinea-Bissau, St. Lucia, Côte d'Ivoire and Türkiye"),
            ["Papua New Guinea=PNG", "Guinea-Bissau=GNB", "St. Lucia=LCA", "Côte d'Ivoire=CIV", "Türkiye=TUR"]
        );
        assert_eq!(found("Japanese steel and South Korean cars"), ["Japanese=JPN~", "South Korean=KOR~"]);
        assert_eq!(
            found("a member nation of the European Union, EU member States, USMCA goods and the Column 2 rate"),
            ["European Union=Eu", "EU=Eu", "USMCA=Usmca", "Column 2=ColumnTwo"]
        );
        assert_eq!(found("Japan, Korea, or Switzerland"), ["Japan=JPN", "Korea=Korea", "Switzerland=CHE"]);
        let none: [&str; 0] = [];
        assert_eq!(
            found("Albuquerque, New Mexico, Trenton, New Jersey, Northern Ireland and the State of Georgia"),
            none
        );
        assert_eq!(found("New Zealand, Mexico, Jersey, Ireland and Georgia").len(), 5);
        assert_eq!(found("tableware of china, turkey meat and a jersey; it tells us"), none);
        assert_eq!(found("the Republic. Of China"), ["China=CHN"], "a sentence ends in between");
    }

    #[test]
    fn who_is_in_a_group() {
        let day = |y| Date::constant(y, 6, 1);
        let has = |g: Group, c: &str, y| g.has(c.parse().unwrap(), day(y));
        assert!(has(Group::Eu, "DEU", 2026) && !has(Group::Eu, "GBR", 2026) && has(Group::Eu, "GBR", 2018));
        assert!(has(Group::ColumnTwo, "RUS", 2025) && !has(Group::ColumnTwo, "CHN", 2025));
        let all = [Group::Eu, Group::Usmca, Group::CaftaDr, Group::Asean, Group::Efta, Group::Gcc, Group::Mercosur];
        for g in all.into_iter().chain([Group::Nato, Group::G7, Group::ColumnTwo, Group::Korea]) {
            assert!(g.members().split(' ').all(|m| m.parse::<Country>().is_ok()), "{g:?}");
        }
        assert_eq!(EU.split(' ').count(), 27);
    }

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
