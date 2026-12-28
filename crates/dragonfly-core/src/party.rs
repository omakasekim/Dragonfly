//! Who takes a measure, and at whom it is aimed: a country, or the European Union as one.

use std::fmt;
use std::str::FromStr;

use jiff::civil::{Date, date};

use crate::{Country, Failure, as_text};

/// A country, or the European Union, whose members have one customs tariff, one set of trade rules and one set of sanctions.
/// Written as the three letters of ISO 3166-1, or as `EU`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Party {
    Country(Country),
    /// Not in ISO 3166-1 alpha-3 and not in the specification, but the United States put duties on "products of the European
    /// Union", and only the Union can put duties on anything in the name of its members.
    Eu,
}

/// The members, with the day on which each came in, if that was after 2003. The United Kingdom left in 2020, but its customs
/// did so at the end of that year.
const MEMBERS: [(&str, Option<Date>, Option<Date>); 28] = {
    const Y2004: Option<Date> = Some(date(2004, 5, 1));
    const Y2007: Option<Date> = Some(date(2007, 1, 1));
    [
        ("AUT", None, None),
        ("BEL", None, None),
        ("BGR", Y2007, None),
        ("CYP", Y2004, None),
        ("CZE", Y2004, None),
        ("DEU", None, None),
        ("DNK", None, None),
        ("ESP", None, None),
        ("EST", Y2004, None),
        ("FIN", None, None),
        ("FRA", None, None),
        ("GBR", None, Some(date(2021, 1, 1))),
        ("GRC", None, None),
        ("HRV", Some(date(2013, 7, 1)), None),
        ("HUN", Y2004, None),
        ("IRL", None, None),
        ("ITA", None, None),
        ("LTU", Y2004, None),
        ("LUX", None, None),
        ("LVA", Y2004, None),
        ("MLT", Y2004, None),
        ("NLD", None, None),
        ("POL", Y2004, None),
        ("PRT", None, None),
        ("ROU", Y2007, None),
        ("SVK", Y2004, None),
        ("SVN", Y2004, None),
        ("SWE", None, None),
    ]
};

impl Party {
    pub fn country(self) -> Option<Country> {
        match self {
            Party::Country(c) => Some(c),
            Party::Eu => None,
        }
    }

    /// The countries that it speaks for on a day, in the order of their codes. For the Union those in its customs territory.
    pub fn members(self, on: Date) -> Vec<Country> {
        match self {
            Party::Country(c) => vec![c],
            Party::Eu => MEMBERS
                .iter()
                .filter(|(_, from, until)| from.is_none_or(|d| on >= d) && until.is_none_or(|d| on < d))
                .map(|(code, _, _)| code.parse().expect("a code of the table"))
                .collect(),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Party::Country(c) => c.name(),
            Party::Eu => "European Union",
        }
    }
}

impl From<Country> for Party {
    fn from(c: Country) -> Party {
        Party::Country(c)
    }
}

impl fmt::Display for Party {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Party::Country(c) => c.fmt(f),
            Party::Eu => f.pad("EU"),
        }
    }
}

impl FromStr for Party {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Party, Failure> {
        if s == "EU" {
            return Ok(Party::Eu);
        }
        s.parse().map(Party::Country).map_err(|e: Failure| Failure(format!("{e}, or EU for the European Union")))
    }
}

as_text!(Party);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_union_has_its_members_of_the_day() {
        let on = |y, m, d| Party::Eu.members(date(y, m, d)).len();
        assert_eq!((on(2003, 1, 1), on(2004, 5, 1), on(2007, 1, 1)), (15, 25, 27));
        assert_eq!((on(2013, 6, 30), on(2013, 7, 1), on(2020, 12, 31), on(2021, 1, 1)), (27, 28, 28, 27));
        let now = Party::Eu.members(date(2026, 12, 28));
        assert!(now.is_sorted() && now.contains(&"HRV".parse().unwrap()) && !now.contains(&"GBR".parse().unwrap()));
        let usa: Country = "USA".parse().unwrap();
        assert_eq!(Party::from(usa).members(date(2026, 1, 1)), [usa]);
    }

    #[test]
    fn it_is_written_as_a_code() {
        for code in ["USA", "EU"] {
            let p: Party = code.parse().unwrap();
            assert_eq!((p.to_string().as_str(), serde_json::to_string(&p).unwrap()), (code, format!("\"{code}\"")));
            assert_eq!(serde_json::from_str::<Party>(&format!("\"{code}\"")).unwrap(), p);
        }
        for no in ["eu", "EUR", "European Union", "", "US"] {
            assert!(no.parse::<Party>().is_err(), "{no}");
        }
        assert!("Europe".parse::<Party>().unwrap_err().0.ends_with("or EU for the European Union"));
    }
}
