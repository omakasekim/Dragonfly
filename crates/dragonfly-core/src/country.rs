//! Countries by one name, whatever a source calls them.
//!
//! The table is `data/crosswalks/countries.csv`; `data/crosswalks/README.md` says where its columns come from.

use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;
use std::sync::LazyLock;

use crate::{Failure, as_text};

struct Row {
    iso3: &'static str,
    iso2: &'static str,
    m49: Option<u16>,
    comtrade: Option<u16>,
    cameo: Option<&'static str>,
    eurostat: &'static str,
    figaro: bool,
    icio: bool,
    name: &'static str,
}

static ROWS: LazyLock<Vec<Row>> = LazyLock::new(|| {
    include_str!("../../../data/crosswalks/countries.csv")
        .lines()
        .skip(1)
        .map(|line| {
            let c: Vec<&'static str> = line.splitn(9, ',').collect();
            Row {
                iso3: c[0],
                iso2: c[1],
                m49: c[2].parse().ok(),
                comtrade: c[3].parse().ok(),
                cameo: Some(c[4]).filter(|s| !s.is_empty()),
                eurostat: c[5],
                figaro: c[6] == "1",
                icio: c[7] == "1",
                name: c[8].trim_matches('"'),
            }
        })
        .collect()
});

/// From any of the codes in one column to the place in the table.
type Index = HashMap<&'static str, u16>;

fn index(of: impl Fn(&'static Row) -> Option<&'static str>) -> Index {
    ROWS.iter().enumerate().filter_map(|(i, r)| Some((of(r)?, i as u16))).collect()
}

static BY_ISO3: LazyLock<Index> = LazyLock::new(|| index(|r| Some(r.iso3)));
static BY_ISO2: LazyLock<Index> = LazyLock::new(|| index(|r| Some(r.iso2)));
static BY_CAMEO: LazyLock<Index> = LazyLock::new(|| index(|r| r.cameo));
static BY_EUROSTAT: LazyLock<Index> = LazyLock::new(|| index(|r| Some(r.eurostat)));

/// A country or territory of ISO 3166-1, or Kosovo (`XKX`). Written as its alpha-3 code, and ordered by it.
///
/// There is no value for a code that is not in the table: `parse` refuses it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Country(u16);

impl Country {
    /// Every one, in the order of the codes.
    pub fn all() -> impl Iterator<Item = Country> {
        (0..ROWS.len() as u16).map(Country)
    }

    fn row(self) -> &'static Row {
        &ROWS[self.0 as usize]
    }

    pub fn iso3(self) -> &'static str {
        self.row().iso3
    }

    pub fn iso2(self) -> &'static str {
        self.row().iso2
    }

    /// The short English name.
    pub fn name(self) -> &'static str {
        self.row().name
    }

    /// The number in the list M49 of the United Nations. Kosovo has none; Taiwan's 158 is the one of ISO 3166-1.
    pub fn m49(self) -> Option<u16> {
        self.row().m49
    }

    /// The number that UN Comtrade uses. It is not always the one of M49: France is 251, Norway 579, Switzerland 757, the
    /// United States 842, India 699, and Taiwan is published as 490, "Other Asia, nes".
    pub fn comtrade(self) -> Option<u16> {
        self.row().comtrade
    }

    /// The code of the CAMEO codebook, which GDELT uses. Where it differs from ISO: `ROM`, `TMP`, `MTN`, `IMY`. In real files
    /// `ROM` and `MTN` never occur: see `from_cameo`.
    pub fn cameo(self) -> Option<&'static str> {
        self.row().cameo
    }

    /// The code of Eurostat: the two letters of ISO, but `EL` for Greece and `UK` for the United Kingdom.
    pub fn eurostat(self) -> &'static str {
        self.row().eurostat
    }

    /// Whether Eurostat's FIGARO tables have it as a country of its own.
    pub fn in_figaro(self) -> bool {
        self.row().figaro
    }

    /// Whether the inter-country tables of the OECD (edition of 2025) have it as a country of its own.
    pub fn in_icio(self) -> bool {
        self.row().icio
    }

    pub fn from_iso2(code: &str) -> Option<Country> {
        BY_ISO2.get(code).copied().map(Country)
    }

    /// For a country code of GDELT, or for the first three letters of an actor code. Those of Romania begin with `ROU`, and
    /// GDELT leaves the country code beside them empty, because its table of countries has only the `ROM` of the codebook.
    pub fn from_cameo(code: &str) -> Option<Country> {
        BY_CAMEO.get(if code == "ROU" { "ROM" } else { code }).copied().map(Country)
    }

    pub fn from_eurostat(code: &str) -> Option<Country> {
        BY_EUROSTAT.get(code).copied().map(Country)
    }

    pub fn from_m49(number: u16) -> Option<Country> {
        ROWS.iter().position(|r| r.m49 == Some(number)).map(|i| Country(i as u16))
    }

    /// For a number of UN Comtrade, as reporter or as partner. `None` for what is no country of today: "Areas, nes",
    /// "Bunkers", the world, a country that has ended.
    pub fn from_comtrade(number: u16) -> Option<Country> {
        // Partners also appear with their numbers of M49, and Taiwan with that of ISO.
        let again = match number {
            158 => 490,
            250 => 251,
            578 => 579,
            756 => 757,
            840 => 842,
            n => n,
        };
        ROWS.iter().position(|r| r.comtrade == Some(again)).map(|i| Country(i as u16))
    }
}

impl fmt::Display for Country {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(self.iso3())
    }
}

impl FromStr for Country {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Country, Failure> {
        BY_ISO3
            .get(s)
            .copied()
            .map(Country)
            .ok_or_else(|| Failure(format!("{:?} is no ISO 3166-1 alpha-3 code of a country", crate::number::short(s))))
    }
}

as_text!(Country);

/// What a table has only as a group, such as `ROW` for the rest of the world. Capital letters, digits and `_`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Region(String);

impl Region {
    pub fn code(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Region {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&self.0)
    }
}

impl FromStr for Region {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Region, Failure> {
        let plain = s.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_');
        if !plain || !(2..=24).contains(&s.len()) || BY_ISO3.contains_key(s) {
            return Err(Failure(format!("{:?} is no name for a group of countries", crate::number::short(s))));
        }
        Ok(Region(s.to_string()))
    }
}

as_text!(Region);

/// A row and column of an input-output table: a country, or a group that the table does not take apart.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Economy {
    Country(Country),
    Region(Region),
}

impl Economy {
    /// `ROW`, the one name for the rest of the world whatever the table calls it (`WRL_REST` in FIGARO).
    pub fn rest_of_world() -> Economy {
        Economy::Region(Region("ROW".into()))
    }

    pub fn country(&self) -> Option<Country> {
        match self {
            Economy::Country(c) => Some(*c),
            Economy::Region(_) => None,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Economy::Country(c) => c.name(),
            Economy::Region(r) if r.0 == "ROW" => "Rest of the world",
            Economy::Region(r) => &r.0,
        }
    }
}

impl From<Country> for Economy {
    fn from(c: Country) -> Economy {
        Economy::Country(c)
    }
}

impl fmt::Display for Economy {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Economy::Country(c) => c.fmt(f),
            Economy::Region(r) => r.fmt(f),
        }
    }
}

impl FromStr for Economy {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Economy, Failure> {
        match s.parse() {
            Ok(c) => Ok(Economy::Country(c)),
            Err(_) => s.parse().map(Economy::Region),
        }
    }
}

as_text!(Economy);

#[cfg(test)]
mod tests {
    use super::*;

    fn c(s: &str) -> Country {
        s.parse().unwrap()
    }

    #[test]
    fn the_table_is_whole() {
        assert_eq!(ROWS.len(), 250);
        assert!(
            ROWS.windows(2).all(|w| w[0].iso3 < w[1].iso3),
            "sorted, so that the order of countries is that of codes"
        );
        for (what, n) in [("iso2", BY_ISO2.len()), ("eurostat", BY_EUROSTAT.len()), ("iso3", BY_ISO3.len())] {
            assert_eq!(n, 250, "{what}: a code stands for two countries");
        }
        assert_eq!(BY_CAMEO.len(), ROWS.iter().filter(|r| r.cameo.is_some()).count());
        for r in ROWS.iter() {
            assert!(!r.name.is_empty() && !r.name.contains('"'), "{}", r.iso3);
            assert!(r.iso3.len() == 3 && r.iso2.len() == 2 && r.eurostat.len() == 2, "{}", r.iso3);
        }
        assert_eq!(Country::all().filter(|c| c.in_figaro()).count(), 49);
        assert_eq!(Country::all().filter(|c| c.in_icio()).count(), 83);
    }

    #[test]
    fn every_source_has_its_own_code_for_some() {
        assert_eq!(Country::from_eurostat("EL"), Some(c("GRC")));
        assert_eq!(Country::from_eurostat("GR"), None);
        assert_eq!(Country::from_eurostat("UK"), Some(c("GBR")));
        assert_eq!(Country::from_iso2("GB"), Some(c("GBR")));
        assert_eq!(Country::from_cameo("ROM"), Some(c("ROU")));
        assert_eq!(Country::from_cameo("ROU"), Some(c("ROU")));
        assert_eq!(Country::from_cameo("SSD"), Some(c("SSD")));
        for region in ["EUR", "AFR", "WST", "GOV", ""] {
            assert_eq!(Country::from_cameo(region), None);
        }
        assert_eq!(c("USA").comtrade(), Some(842));
        assert_eq!(Country::from_comtrade(840), Some(c("USA")));
        assert_eq!(Country::from_comtrade(490), Some(c("TWN")));
        assert_eq!(Country::from_comtrade(158), Some(c("TWN")));
        assert_eq!(Country::from_comtrade(699), Some(c("IND")));
        assert_eq!(Country::from_comtrade(356), None, "India before 1975");
        for nobody in [0, 837, 899, 975] {
            assert_eq!(Country::from_comtrade(nobody), None);
        }
        assert_eq!(Country::from_m49(4), Some(c("AFG")));
        assert_eq!(c("XKX").m49(), None);
    }

    #[test]
    fn every_country_comes_back_from_each_of_its_codes() {
        for c in Country::all() {
            assert_eq!(c.iso3().parse(), Ok(c));
            assert_eq!(Country::from_iso2(c.iso2()), Some(c));
            assert_eq!(Country::from_eurostat(c.eurostat()), Some(c));
            assert!(c.m49().is_none_or(|n| Country::from_m49(n) == Some(c)));
            assert!(c.comtrade().is_none_or(|n| Country::from_comtrade(n) == Some(c)), "{c}");
            assert!(c.cameo().is_none_or(|n| Country::from_cameo(n) == Some(c)));
        }
    }

    #[test]
    fn economies() {
        assert_eq!("DEU".parse(), Ok(Economy::Country(c("DEU"))));
        assert_eq!("ROW".parse(), Ok(Economy::rest_of_world()));
        assert_eq!(serde_json::to_string(&Economy::rest_of_world()).unwrap(), "\"ROW\"");
        for bad in ["", "R", "row", "R W", "../X", "Ä"] {
            assert!(bad.parse::<Economy>().is_err(), "{bad}");
        }
        assert!("usa".parse::<Country>().is_err());
        assert!(serde_json::from_str::<Country>("\"QQQ\"").is_err());
        assert_eq!(serde_json::from_str::<Country>("\"CHN\"").unwrap(), c("CHN"));
    }
}
