//! Which goods an industry of a table makes. The tables name their industries after ISIC Rev. 4 (NACE Rev. 2 has the same
//! divisions), but each puts them together in its own way: `C10-12`, `C10T12`, `C17_18`, `D`, `C24A`, `C302T309`.

use dragonfly_core::{Failure, Hs6, Sector};

/// The industries in which a division is split by some tables, and whose goods can be told apart by the first two digits of
/// their HS code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    Whole,
    /// ISIC 241 and 2431, of division 24: chapters 72 and 73 of the HS.
    Iron,
    /// ISIC 242 and 2432, of division 24: all its other chapters.
    OtherMetals,
    /// ISIC 301, of division 30: chapter 89.
    Ships,
    /// ISIC 302 to 309, of division 30: all its other chapters.
    OtherVehicles,
}

/// What an industry of a table covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Covers {
    /// The divisions of ISIC Rev. 4, in two digits.
    divisions: Vec<u8>,
    part: Part,
}

/// The sections of ISIC Rev. 4 with their first and last division.
const SECTIONS: [(u8, u8, u8); 21] = [
    (b'A', 1, 3),
    (b'B', 5, 9),
    (b'C', 10, 33),
    (b'D', 35, 35),
    (b'E', 36, 39),
    (b'F', 41, 43),
    (b'G', 45, 47),
    (b'H', 49, 53),
    (b'I', 55, 56),
    (b'J', 58, 63),
    (b'K', 64, 66),
    (b'L', 68, 68),
    (b'M', 69, 75),
    (b'N', 77, 82),
    (b'O', 84, 84),
    (b'P', 85, 85),
    (b'Q', 86, 88),
    (b'R', 90, 93),
    (b'S', 94, 96),
    (b'T', 97, 98),
    (b'U', 99, 99),
];

impl Covers {
    /// Reads the code of an industry.
    pub fn of(sector: &Sector) -> Result<Covers, Failure> {
        parse(sector.code())
            .ok_or_else(|| Failure(format!("{sector} is no industry of ISIC Rev. 4 in a form that Dragonfly knows")))
    }

    /// Whether this industry makes the goods, which belong to the given division.
    pub fn makes(&self, code: Hs6, division: u8) -> bool {
        let (iron, ships) = (matches!(code.chapter(), 72 | 73), code.chapter() == 89);
        self.divisions.contains(&division)
            && match self.part {
                Part::Whole => true,
                Part::Iron => iron,
                Part::OtherMetals => !iron,
                Part::Ships => ships,
                Part::OtherVehicles => !ships,
            }
    }

    /// Whether two industries would make the same goods.
    pub fn overlaps(&self, other: &Covers) -> bool {
        let same = self.part == other.part || self.part == Part::Whole || other.part == Part::Whole;
        same && self.divisions.iter().any(|d| other.divisions.contains(d))
    }
}

fn parse(code: &str) -> Option<Covers> {
    let (section, rest) = (code.bytes().next()?, code.get(1..)?);
    let (_, first, last) = *SECTIONS.iter().find(|s| s.0 == section)?;
    let whole = |divisions: Vec<u8>| Covers { divisions, part: Part::Whole };
    let covers = match rest {
        "" => whole((first..=last).collect()),
        "24A" | "241_2431" => Covers { divisions: vec![24], part: Part::Iron },
        "24B" | "242_2432" => Covers { divisions: vec![24], part: Part::OtherMetals },
        "301" => Covers { divisions: vec![30], part: Part::Ships },
        "302T309" => Covers { divisions: vec![30], part: Part::OtherVehicles },
        _ => {
            let two =
                |s: &str| if s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()) { s.parse().ok() } else { None };
            let mut divisions = Vec::new();
            for some in rest.split('_') {
                let (from, to) = some.split_once(['T', '-']).unwrap_or((some, some));
                let (from, to): (u8, u8) = (two(from)?, two(to)?);
                if from > to || divisions.last().is_some_and(|d| *d >= from) {
                    return None;
                }
                divisions.extend(from..=to);
            }
            whole(divisions)
        }
    };
    covers.divisions.iter().all(|d| (first..=last).contains(d)).then_some(covers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dragonfly_core::HsRevision;

    /// All industries of FIGARO, and those of the OECD's tables of 2023, 2025 and 2026.
    const FIGARO: &str = "A01 A02 A03 B C10-12 C13-15 C16 C17 C18 C19 C20 C21 C22 C23 C24 C25 C26 C27 C28 C29 C30 C31_32 \
        C33 D35 E36 E37-39 F G45 G46 G47 H49 H50 H51 H52 H53 I J58 J59_60 J61 J62_63 K64 K65 K66 L M69_70 M71 M72 M73 \
        M74_75 N77 N78 N79 N80-82 O84 P85 Q86 Q87_88 R90-92 R93 S94 S95 S96 T U";
    const OECD_2023: &str = "A01_02 A03 B05_06 B07_08 B09 C10T12 C13T15 C16 C17_18 C19 C20 C21 C22 C23 C24 C25 C26 C27 C28 \
        C29 C30 C31T33 D E F G H49 H50 H51 H52 H53 I J58T60 J61 J62_63 K L M N O P Q R S T";
    const OECD_2025: &str = "A01 A02 A03 B05 B06 B07 B08 B09 C10T12 C13T15 C16 C17_18 C19 C20 C21 C22 C23 C24A C24B C25 \
        C26 C27 C28 C29 C301 C302T309 C31T33 D E F G H49 H50 H51 H52 H53 I J58T60 J61 J62_63 K L M N O P Q R S T";
    const OECD_2026: &str = "A01 A02 A03 B05 B06 B07 B08 B09 C10T12 C13T15 C16 C17_18 C19 C20 C21 C22 C23 C241_2431 \
        C242_2432 C25 C26 C27 C28 C29 C301 C302T309 C31T33 D E F G H49 H50 H51 H52 H53 I J58T60 J61 J62_63 K L M N O P Q R \
        S T";

    fn covers(code: &str) -> Covers {
        Covers::of(&code.parse().unwrap()).unwrap()
    }

    #[test]
    fn every_table_has_one_place_for_every_good() {
        for (table, industries) in [(FIGARO, 64), (OECD_2023, 45), (OECD_2025, 50), (OECD_2026, 50)] {
            let all: Vec<Covers> = table.split_whitespace().map(covers).collect();
            assert_eq!(all.len(), industries);
            for (i, a) in all.iter().enumerate() {
                assert!(all[i + 1..].iter().all(|b| !a.overlaps(b)), "{a:?}");
            }
            for edition in [HsRevision::Hs2007, HsRevision::Hs2012, HsRevision::Hs2017, HsRevision::Hs2022] {
                for code in Hs6::all(edition).unwrap() {
                    for (division, _) in &code.goods(edition).unwrap().industries {
                        let makers = all.iter().filter(|c| c.makes(code, *division)).count();
                        assert_eq!(makers, 1, "{code} of division {division}");
                    }
                }
            }
        }
    }

    #[test]
    fn divisions_that_are_split() {
        let makes = |sector: &str, code: &str, division: u8| covers(sector).makes(code.parse().unwrap(), division);
        assert!(makes("C24A", "720810", 24) && !makes("C24B", "720810", 24), "steel");
        assert!(!makes("C241_2431", "740311", 24) && makes("C242_2432", "740311", 24), "copper");
        assert!(makes("C301", "890120", 30) && !makes("C302T309", "890120", 30), "a tanker");
        assert!(!makes("C301", "880240", 30) && makes("C302T309", "880240", 30), "an aeroplane");
        assert!(!makes("C26", "854231", 27) && makes("C26", "854231", 26));
        assert!(covers("C24").overlaps(&covers("C24A")) && !covers("C24B").overlaps(&covers("C24A")));
    }

    #[test]
    fn codes_that_mean_nothing() {
        for bad in
            ["X", "C99", "A10", "C12T10", "C10T", "C281", "C28A", "C1", "C10_10", "C10-", "J62_", "D36", "C10T12T13"]
        {
            assert!(Covers::of(&bad.parse().unwrap()).is_err(), "{bad}");
        }
    }
}
