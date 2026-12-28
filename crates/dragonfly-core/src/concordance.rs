//! What a code of the Harmonized System stands for: in another edition, which industry makes the goods, who uses them.
//!
//! The tables are `data/crosswalks/hs6.csv` and `hs6-editions.csv`; `data/crosswalks/README.md` says where they come from.

use std::sync::LazyLock;

use crate::{Hs6, HsRevision};

/// The editions for which there are tables.
const EDITIONS: [HsRevision; 4] = [HsRevision::Hs2007, HsRevision::Hs2012, HsRevision::Hs2017, HsRevision::Hs2022];

/// What a code of one edition is in another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InEdition {
    /// The same code holds the same goods.
    Same,
    /// Its goods have these codes there. The code itself can be among them: then it holds more or less than before.
    Changed(Vec<Hs6>),
    /// The first edition has no such code.
    NoSuchCode,
    /// There is no table for one of the two editions. They begin with HS2007 and end with HS2022.
    NoTable,
}

/// How much of a good goes to which use, in parts of 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Uses {
    /// Used up by firms that make something else of it.
    pub intermediate: f64,
    /// Bought by firms and the state to be used for years.
    pub investment: f64,
    /// Bought by households.
    pub consumption: f64,
}

/// What the goods under a code are.
#[derive(Clone, Debug, PartialEq)]
pub struct Goods {
    /// The divisions of ISIC Rev. 4 whose firms make them, in parts of 1. They have the same two digits and the same content
    /// in NACE Rev. 2 and CPA 2.1. Nearly always one.
    ///
    /// Where a code has several, the parts are the numbers of codes of eight digits below it in the European nomenclature,
    /// not of their trade.
    pub industries: Vec<(u8, f64)>,
    /// `None` for some codes that ended before 2012.
    pub uses: Option<Uses>,
}

/// By code, one table for each of `EDITIONS`.
static GOODS: LazyLock<[Vec<(Hs6, Goods)>; 4]> = LazyLock::new(|| {
    let mut tables: [Vec<(Hs6, Goods)>; 4] = Default::default();
    for line in include_str!("../../../data/crosswalks/hs6.csv").lines().skip(1) {
        let cells: Vec<&str> = line.split(',').collect();
        let [code, first, last, industry, uses] = cells[..] else { panic!("hs6.csv: {line}") };
        let parts = |text: &'static str| -> Vec<(&'static str, f64)> {
            let one = |p: &'static str| p.split_once(':').map_or((p, 1.0), |(k, n)| (k, number(n)));
            let all: Vec<_> = text.split(' ').map(one).collect();
            let sum: f64 = all.iter().map(|p| p.1).sum();
            all.into_iter().map(|(k, n)| (k, n / sum)).collect()
        };
        let industries = parts(industry).into_iter().map(|(k, n)| (k.parse().expect("two digits"), n)).collect();
        let uses = (!uses.is_empty()).then(|| {
            let found = parts(uses);
            let of = |key| found.iter().find(|p| p.0 == key).map_or(0.0, |p| p.1);
            Uses { intermediate: of("i"), investment: of("c"), consumption: of("f") }
        });
        let goods = Goods { industries, uses };
        let (first, last): (i16, i16) = (first.parse().expect("a year"), last.parse().expect("a year"));
        for (table, edition) in tables.iter_mut().zip(EDITIONS) {
            if (first..=last).contains(&edition.year()) {
                table.push((code.parse().expect("a code"), goods.clone()));
            }
        }
    }
    tables
});

fn number(text: &str) -> f64 {
    text.parse().expect("a number")
}

struct Change {
    from: HsRevision,
    code: Hs6,
    to: HsRevision,
    becomes: Vec<Hs6>,
}

/// Only the codes that do not hold the same goods in both editions. The earlier edition is always `from`.
static CHANGES: LazyLock<Vec<Change>> = LazyLock::new(|| {
    let edition = |y: &str| EDITIONS.into_iter().find(|e| e.year().to_string() == y).expect("an edition");
    let read = |line: &str| {
        let cells: Vec<&str> = line.split(',').collect();
        let [from, code, to, becomes] = cells[..] else { panic!("hs6-editions.csv: {line}") };
        Change {
            from: edition(from),
            code: code.parse().expect("a code"),
            to: edition(to),
            becomes: becomes.split(' ').map(|c| c.parse().expect("a code")).collect(),
        }
    };
    include_str!("../../../data/crosswalks/hs6-editions.csv").lines().skip(1).map(read).collect()
});

fn table(edition: HsRevision) -> Option<&'static [(Hs6, Goods)]> {
    EDITIONS.iter().position(|e| *e == edition).map(|i| GOODS[i].as_slice())
}

impl Hs6 {
    /// All codes of an edition, in order. `None` if there is no table for it.
    pub fn all(edition: HsRevision) -> Option<impl Iterator<Item = Hs6>> {
        table(edition).map(|t| t.iter().map(|(code, _)| *code))
    }

    /// What this code stands for in an edition. `None` if the edition has no such code, or there is no table for it.
    pub fn goods(self, edition: HsRevision) -> Option<&'static Goods> {
        let table = table(edition)?;
        table.binary_search_by_key(&self, |row| row.0).ok().map(|i| &table[i].1)
    }

    /// Where the goods of this code of the edition `from` are in the edition `to`.
    ///
    /// A code that is missing in an edition never had "no trade" there: its goods had other codes.
    pub fn in_edition(self, from: HsRevision, to: HsRevision) -> InEdition {
        if table(from).is_none() || table(to).is_none() {
            return InEdition::NoTable;
        }
        if self.goods(from).is_none() {
            return InEdition::NoSuchCode;
        }
        let codes: Vec<Hs6> = if from <= to {
            let change = CHANGES.iter().find(|c| c.from == from && c.to == to && c.code == self);
            change.map(|c| c.becomes.clone()).unwrap_or_default()
        } else {
            let back = CHANGES.iter().filter(|c| c.from == to && c.to == from && c.becomes.contains(&self));
            back.map(|c| c.code).collect()
        };
        if codes.is_empty() { InEdition::Same } else { InEdition::Changed(codes) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use HsRevision::*;

    fn c(s: &str) -> Hs6 {
        s.parse().unwrap()
    }

    fn changed(codes: &[&str]) -> InEdition {
        InEdition::Changed(codes.iter().map(|s| c(s)).collect())
    }

    #[test]
    fn every_edition_has_as_many_codes_as_the_customs_organization_counts() {
        let count = |e| Hs6::all(e).unwrap().count();
        assert_eq!([Hs2007, Hs2012, Hs2017, Hs2022].map(count), [5052, 5205, 5387, 5612]);
        for e in EDITIONS {
            assert!(table(e).unwrap().windows(2).all(|w| w[0].0 < w[1].0), "{e}: sorted, and no code twice");
        }
        assert!(Hs6::all(Hs1996).is_none() && Hs6::all(Hs2028).is_none());
    }

    #[test]
    fn every_code_has_an_industry_that_makes_goods() {
        for e in EDITIONS {
            for code in Hs6::all(e).unwrap() {
                let g = code.goods(e).unwrap();
                let whole = |sum: f64| (sum - 1.0).abs() < 1e-12;
                assert!(whole(g.industries.iter().map(|i| i.1).sum()), "{e} {code}");
                // Farming to electricity and waste; and books, films, plans, art and hair, which services make.
                let made = |d: u8| (1..=38).contains(&d) || [58, 59, 71, 74, 90, 91, 96].contains(&d);
                assert!(g.industries.iter().all(|i| made(i.0) && i.1 > 0.0), "{e} {code} {g:?}");
                match g.uses {
                    Some(u) => assert!(whole(u.intermediate + u.investment + u.consumption), "{e} {code}"),
                    None => assert!(e <= Hs2012, "{e} {code}: nothing says who uses it"),
                }
            }
        }
        // Most goods of an industry are where everybody would look for them.
        let only = |code: &str| c(code).goods(Hs2022).unwrap().industries.clone();
        for (code, division) in [("854231", 26), ("270900", 6), ("870323", 29), ("100199", 1), ("730890", 25)] {
            assert!(only(code).iter().any(|i| i.0 == division && i.1 > 0.5), "{code}: {:?}", only(code));
        }
        assert_eq!(only("840820"), [(28, 0.375), (29, 0.625)], "diesel engines for tractors and for cars");
        let chips = c("854231").goods(Hs2022).unwrap().uses.unwrap();
        assert_eq!((chips.intermediate, chips.investment, chips.consumption), (1.0, 0.0, 0.0));
    }

    #[test]
    fn codes_that_moved() {
        // From the correlation tables of the World Customs Organization.
        assert_eq!(c("854231").in_edition(Hs2017, Hs2022), InEdition::Same);
        assert_eq!(c("851712").in_edition(Hs2017, Hs2022), changed(&["851713", "851714"]), "telephones");
        assert_eq!(c("851713").in_edition(Hs2022, Hs2017), changed(&["851712"]));
        assert_eq!(c("870380").in_edition(Hs2017, Hs2012), changed(&["870390"]), "electric cars were 'other'");
        assert_eq!(c("870380").in_edition(Hs2012, Hs2017), InEdition::NoSuchCode);
        assert_eq!(c("851712").goods(Hs2022), None);
        assert_eq!(c("851712").in_edition(Hs2022, Hs2017), InEdition::NoSuchCode);
        assert_eq!(c("851712").in_edition(Hs2017, Hs2028), InEdition::NoTable);
        assert_eq!(c("851712").in_edition(Hs1992, Hs2017), InEdition::NoTable);
        assert_eq!(c("851712").in_edition(Hs2017, Hs2017), InEdition::Same);
    }

    #[test]
    fn the_way_there_is_the_way_back() {
        for from in EDITIONS {
            for to in EDITIONS {
                let mut same = 0;
                for code in Hs6::all(from).unwrap() {
                    match code.in_edition(from, to) {
                        InEdition::Same => {
                            same += 1;
                            assert_eq!(code.in_edition(to, from), InEdition::Same, "{code} {from} {to}");
                        }
                        InEdition::Changed(codes) => {
                            assert!(from != to && !codes.is_empty(), "{code} {from} {to}");
                            for new in codes {
                                let back = new.in_edition(to, from);
                                let InEdition::Changed(back) = back else { panic!("{new} {to} {from}: {back:?}") };
                                assert!(back.contains(&code), "{code} {from} -> {new} {to}");
                            }
                        }
                        other => panic!("{code} {from} {to}: {other:?}"),
                    }
                }
                assert!(same > 4300, "{from} {to}: only {same} codes are the same");
            }
        }
    }
}
