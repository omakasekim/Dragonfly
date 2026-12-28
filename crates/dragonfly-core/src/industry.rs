//! Industries of the input-output tables, by the codes of ISIC Rev. 4, and short names for them.

use std::fmt;
use std::str::FromStr;

use crate::{Failure, as_text};

/// An industry as an input-output table names it, such as `C26` or `C10T12`: a capital letter of ISIC Rev. 4 and up to 15
/// more capital letters, digits, `_` or `-`.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Sector(String);

impl Sector {
    pub fn code(&self) -> &str {
        &self.0
    }

    /// A short name in our own words for an industry of FIGARO or of the OECD's tables. `None` for any other.
    pub fn name(&self) -> Option<&'static str> {
        // The tables write the same industry as `C10-12` and `C10T12`.
        let code = self.0.replace('T', "-");
        let code = if self.0 == "T" { "T" } else { &code };
        NAMES.iter().find(|(codes, _)| codes.split(' ').any(|c| c == code)).map(|n| n.1)
    }
}

const NAMES: [(&str, &str); 86] = [
    ("A01", "crops and livestock"),
    ("A01_02", "crops, livestock and forestry"),
    ("A02", "forestry"),
    ("A03", "fishing"),
    ("B", "mining"),
    ("B05", "coal"),
    ("B05_06", "coal, oil and gas"),
    ("B06", "oil and gas"),
    ("B07", "metal ores"),
    ("B07_08", "ores and other mining"),
    ("B08", "stone, sand and other mining"),
    ("B09", "services for mining"),
    ("C10-12", "food, drinks and tobacco"),
    ("C13-15", "textiles, clothing and leather"),
    ("C16", "wood products"),
    ("C17", "paper"),
    ("C17_18", "paper and printing"),
    ("C18", "printing"),
    ("C19", "refined petroleum and coke"),
    ("C20", "chemicals"),
    ("C21", "medicines"),
    ("C22", "rubber and plastics"),
    ("C23", "glass, cement and ceramics"),
    ("C24", "metals"),
    ("C24A C241_2431", "iron and steel"),
    ("C24B C242_2432", "other metals"),
    ("C25", "metal products"),
    ("C26", "computers and electronics"),
    ("C27", "electrical equipment"),
    ("C28", "machinery"),
    ("C29", "motor vehicles"),
    ("C30", "ships, aircraft and trains"),
    ("C301", "ships"),
    ("C302-309", "aircraft, trains and other vehicles"),
    ("C31_32", "furniture and other goods"),
    ("C31-33", "furniture, other goods and repair"),
    ("C33", "repair of machinery"),
    ("D D35", "electricity and gas"),
    ("E", "water and waste"),
    ("E36", "water supply"),
    ("E37-39", "sewerage and waste"),
    ("F", "construction"),
    ("G", "wholesale and retail trade"),
    ("G45", "trade and repair of vehicles"),
    ("G46", "wholesale trade"),
    ("G47", "retail trade"),
    ("H49", "land transport and pipelines"),
    ("H50", "water transport"),
    ("H51", "air transport"),
    ("H52", "warehouses and transport services"),
    ("H53", "post and couriers"),
    ("I", "hotels and restaurants"),
    ("J58", "publishing"),
    ("J58-60", "publishing, film and broadcasting"),
    ("J59_60", "film and broadcasting"),
    ("J61", "telecommunications"),
    ("J62_63", "software and information services"),
    ("K", "finance and insurance"),
    ("K64", "banking"),
    ("K65", "insurance"),
    ("K66", "services for finance"),
    ("L", "real estate"),
    ("M", "professional and scientific services"),
    ("M69_70", "law, accounting and consulting"),
    ("M71", "architecture and engineering"),
    ("M72", "research"),
    ("M73", "advertising"),
    ("M74_75", "design, veterinary and other services"),
    ("N", "administrative services"),
    ("N77", "rental and leasing"),
    ("N78", "employment agencies"),
    ("N79", "travel agencies"),
    ("N80-82", "security, cleaning and office services"),
    ("O O84", "public administration"),
    ("P P85", "education"),
    ("Q", "health and social work"),
    ("Q86", "health"),
    ("Q87_88", "care and social work"),
    ("R", "arts and sports"),
    ("R90-92", "arts, museums and gambling"),
    ("R93", "sports and recreation"),
    ("S", "other services"),
    ("S94", "membership organizations"),
    ("S95", "repair of household goods"),
    ("S96", "personal services"),
    ("T U", "households and foreign organizations"),
];

impl fmt::Display for Sector {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&self.0)
    }
}

impl FromStr for Sector {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Sector, Failure> {
        let plain = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
        if (1..=16).contains(&s.len()) && s.as_bytes()[0].is_ascii_uppercase() && s.bytes().all(plain) {
            Ok(Sector(s.to_string()))
        } else {
            Err(Failure(format!("{:?} is no code of an industry", crate::number::short(s))))
        }
    }
}

as_text!(Sector);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sectors() {
        for good in ["C26", "C10T12", "C10-12", "A01", "L", "C31_32"] {
            assert_eq!(good.parse::<Sector>().unwrap().code(), good);
        }
        for bad in ["", "c26", "26", "C26 ", "C".repeat(17).as_str(), "C/26", "Ç"] {
            assert!(bad.parse::<Sector>().is_err(), "{bad}");
        }
    }

    /// Those of FIGARO, and of the OECD's tables of 2023, 2025 and 2026.
    #[test]
    fn every_industry_of_the_tables_has_a_name_and_no_two_share_one() {
        let tables = [
            "A01 A02 A03 B C10-12 C13-15 C16 C17 C18 C19 C20 C21 C22 C23 C24 C25 C26 C27 C28 C29 C30 C31_32 C33 D35 E36 E37-39 \
             F G45 G46 G47 H49 H50 H51 H52 H53 I J58 J59_60 J61 J62_63 K64 K65 K66 L M69_70 M71 M72 M73 M74_75 N77 N78 N79 \
             N80-82 O84 P85 Q86 Q87_88 R90-92 R93 S94 S95 S96 T",
            "A01_02 A03 B05_06 B07_08 B09 C10T12 C13T15 C16 C17_18 C19 C20 C21 C22 C23 C24 C25 C26 C27 C28 C29 C30 C31T33 D E \
             F G H49 H50 H51 H52 H53 I J58T60 J61 J62_63 K L M N O P Q R S T",
            "A01 A02 A03 B05 B06 B07 B08 B09 C10T12 C13T15 C16 C17_18 C19 C20 C21 C22 C23 C24A C24B C25 C26 C27 C28 C29 C301 \
             C302T309 C31T33 D E F G H49 H50 H51 H52 H53 I J58T60 J61 J62_63 K L M N O P Q R S T",
            "C241_2431 C242_2432",
        ];
        for table in tables {
            let name = |c: &str| c.parse::<Sector>().unwrap().name().unwrap_or_else(|| panic!("{c}"));
            let names: Vec<&str> = table.split_whitespace().map(name).collect();
            assert_eq!(names.iter().collect::<std::collections::BTreeSet<_>>().len(), names.len());
        }
        let name = |c: &str| c.parse::<Sector>().unwrap().name();
        assert_eq!((name("C10T12"), name("U"), name("Z99")), (name("C10-12"), name("T"), None));
    }
}
