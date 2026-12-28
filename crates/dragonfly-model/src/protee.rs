//! CEPII's ProTEE: how strongly the trade in each of 5,050 kinds of goods reacts to duties, estimated from the duties and the
//! trade of 152 importing countries. Without a key.
//!
//! The column of the file is called `sigma`, but what stands in it is the trade elasticity `e = 1 - sigma`. The paper that
//! belongs to it (Fontagné, Guimbard and Orefice 2022) estimates by how much the value of the goods, without the duty, falls
//! when `1 + duty` rises: that number is `-sigma = e - 1`, and it is the one that is needed here, because a table has what
//! the seller gets and not what the customs office gets.

use std::collections::BTreeMap;

use dragonfly_core::{Document, Failure, Hs6, HsRevision, InEdition, Provenance, Request};

use crate::lines::number;
use crate::measure::Cases;

pub const SOURCE: &str = "protee";
pub const LICENCE: &str = "Etalab Open Licence 2.0. Source: CEPII, ProTEE. Fontagné, L., Guimbard, H. and Orefice, G. (2022), \
     Tariff-based product-level trade elasticities, Journal of International Economics 137, 103593";

/// 126 kB, of the only version there is.
pub fn request() -> Request {
    let url = "https://www.cepii.fr/DATA_DOWNLOAD/ProTEE/ProTEE_0_1.csv";
    Request::new(SOURCE, url, LICENCE).max_bytes(4 << 20).never_changes()
}

/// The edition of the HS to which its codes belong.
pub const REVISION: HsRevision = HsRevision::Hs2007;

/// Whose reaction a number describes. The later ones are guesses from goods that are less and less alike.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Basis {
    /// These goods.
    Own,
    /// The mean of the other goods with the same four digits, of which at least two have an estimate.
    Heading,
    /// The same two digits.
    Chapter,
    /// All goods.
    All,
}

/// How the trade in some goods reacts to a duty.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elasticity {
    /// As it stands in the source: `e`.
    pub value: f64,
    /// The value of the goods without the duty changes by `(1 + duty)^exponent - 1`, as long as the seller is a small one among
    /// many: at least, most likely, at most. See [`SEEN`].
    pub exponents: Cases,
    pub basis: Basis,
}

/// By what the source's exponent `e - 1` is divided: a tenth of it came true at least, a quarter most likely, and all of it at
/// most.
///
/// Its numbers are for the long run, for duties that are meant to stay. What the American duties of 2018 took away from the
/// Chinese, and the European ones from the Americans, was much less: between a tenth and a quarter of the exponent foretells
/// what was lost in the first whole year, about a quarter what was lost in the second, and a little more, with much around
/// it, from the third year on. Between a tenth and all of it lies what most industries lost, but only half of the single
/// goods. The trial is in docs/trade-trial.
pub const SEEN: Cases = [10.0, 4.0, 1.0];

/// The estimates of goods that belong together.
#[derive(Clone, Copy, Debug)]
struct Group {
    members: usize,
    mean: f64,
    /// The numbers that 5 % of them are beyond, on both sides; of a small group the first and the last.
    strongest: f64,
    weakest: f64,
}

impl Group {
    fn of(mut values: Vec<f64>) -> Group {
        values.sort_by(f64::total_cmp);
        let last = values.len() - 1;
        let margin = last / 20;
        Group {
            members: values.len(),
            mean: values.iter().sum::<f64>() / values.len() as f64,
            strongest: values[margin],
            weakest: values[last - margin],
        }
    }
}

/// What the source says of one of its codes: the likely number, and the weakest and the strongest that it could be.
#[derive(Clone, Copy, Debug)]
struct Estimate {
    weakest: f64,
    value: f64,
    strongest: f64,
    basis: Basis,
}

pub struct Elasticities {
    /// What the source has for a code, and whether it was estimated for this code.
    codes: BTreeMap<Hs6, (f64, bool)>,
    /// By the first four digits, the first two, and none.
    groups: BTreeMap<String, Group>,
    pub source: Provenance,
}

impl Elasticities {
    pub fn read(file: &Document) -> Result<Elasticities, Failure> {
        let fail = |what: String| Failure(format!("{}: {what}", file.provenance.url));
        let text = file.text(4 << 20)?;
        let mut lines = text.lines();
        if lines.next().map(str::trim_end) != Some("HS6,zero,positive,sigma") {
            return Err(fail("the file does not begin with HS6,zero,positive,sigma".into()));
        }
        let mut codes = BTreeMap::new();
        let mut members: BTreeMap<String, Vec<f64>> = BTreeMap::new();
        for (i, line) in lines.enumerate() {
            let bad = |what: &str| fail(format!("line {}: {what}", i + 2));
            let [code, zero, positive, value] = line.trim_end().split(',').collect::<Vec<_>>()[..] else {
                return Err(bad("it has not four fields"));
            };
            let code: Hs6 = code.parse().map_err(|e: Failure| bad(&e.0))?;
            let flag = |f: &str| match f {
                "0" => Ok(false),
                "1" => Ok(true),
                _ => Err(bad("a mark is neither 0 nor 1")),
            };
            // One of the marks: no estimate of its own that differs from 0, or one that says that duties increase trade. If
            // there is a number then, it is the mean of the goods with the same four digits.
            let own = !(flag(zero)? | flag(positive)?);
            if value.is_empty() {
                continue;
            }
            let value = number(value.as_bytes()).filter(|v| *v < 0.0).ok_or_else(|| bad("this is no elasticity"))?;
            if codes.insert(code, (value, own)).is_some() {
                return Err(bad("the code is there twice"));
            }
            if own {
                for digits in [4, 2, 0] {
                    members.entry(code.as_str()[..digits].to_string()).or_default().push(value);
                }
            }
        }
        if members.is_empty() {
            return Err(fail("there is no estimate in it".into()));
        }
        let groups = members.into_iter().map(|(k, v)| (k, Group::of(v))).collect();
        Ok(Elasticities { codes, groups, source: file.provenance.clone() })
    }

    /// For a code of the edition 2007.
    ///
    /// Where the source has no estimate for a code, it gives the mean of the other codes with the same four digits, even if
    /// that is a single one: all chips have the number that was estimated for parts of chips. After the American duties the
    /// mean of the chapter foretold such goods better in every year, so a single neighbour is not enough here.
    fn of(&self, code: Hs6) -> Option<Estimate> {
        if let Some((value, true)) = self.codes.get(&code) {
            return Some(Estimate { weakest: *value, value: *value, strongest: *value, basis: Basis::Own });
        }
        let group = |digits: usize, basis: Basis| {
            let g = self.groups.get(&code.as_str()[..digits]).filter(|g| g.members > 1 || digits == 0)?;
            Some(Estimate { weakest: g.weakest, value: g.mean, strongest: g.strongest, basis })
        };
        group(4, Basis::Heading).or_else(|| group(2, Basis::Chapter)).or_else(|| group(0, Basis::All))
    }

    /// For a code of any edition from 2007 on. If there was none with this number in 2007, the mean of those that its goods
    /// had then. If there was one, it speaks for the code alone: what has come in from other codes since is little, such as
    /// the parts of machines that count as chips since 2017.
    pub fn for_code(&self, code: Hs6, revision: HsRevision) -> Result<Elasticity, Failure> {
        let codes = match code.in_edition(revision, REVISION) {
            InEdition::Same => vec![code],
            InEdition::Changed(codes) if codes.contains(&code) => vec![code],
            InEdition::Changed(codes) => codes,
            InEdition::NoSuchCode => return Err(Failure(format!("{revision} has no code {code}"))),
            InEdition::NoTable => {
                return Err(Failure(format!(
                    "there is no table that says what a code of {revision} was in {REVISION}"
                )));
            }
        };
        let all: Vec<Estimate> = codes.iter().filter_map(|c| self.of(*c)).collect();
        let basis = all.iter().map(|e| e.basis).max();
        let basis =
            basis.ok_or_else(|| Failure(format!("the source has no elasticity for {code} and nothing like it")))?;
        let value = all.iter().map(|e| e.value).sum::<f64>() / all.len() as f64;
        let weakest = all.iter().map(|e| e.weakest).fold(value, f64::max);
        let strongest = all.iter().map(|e| e.strongest).fold(value, f64::min);
        let [least, likely, most] = SEEN;
        let exponents = [(weakest - 1.0) / least, (value - 1.0) / likely, (strongest - 1.0) / most];
        Ok(Elasticity { value, exponents, basis })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::document;
    use dragonfly_core::world;

    const HEAD: &str = "HS6,zero,positive,sigma\r\n";

    fn read(lines: &str) -> Result<Elasticities, Failure> {
        Elasticities::read(&document(format!("{HEAD}{lines}").as_bytes()))
    }

    fn of(e: &Elasticities, code: &str) -> Elasticity {
        e.for_code(code.parse().unwrap(), HsRevision::Hs2007).unwrap()
    }

    #[test]
    fn the_exponent_is_not_the_elasticity() {
        let e = Elasticities::read(&document(world::ELASTICITIES.as_bytes())).unwrap();
        let chips = of(&e, "854231");
        assert_eq!((chips.value, chips.basis), (-4.0, Basis::Own));
        assert_eq!(chips.exponents, [-0.5, -1.25, -5.0]);
    }

    #[test]
    fn what_has_no_estimate_of_its_own_says_so() {
        let lines =
            "854231,0,0,-4\r\n854232,0,0,-8\r\n854233,1,0,-6\r\n854239,0,1,\r\n854110,0,0,-3\r\n010110,1,0,\r\n";
        let e = read(lines).unwrap();
        assert_eq!(of(&e, "854231").basis, Basis::Own);
        let marked = of(&e, "854233");
        assert_eq!((marked.value, marked.basis), (-6.0, Basis::Heading));
        assert_eq!(marked.exponents, [-0.5, -1.75, -9.0], "as wide as the heading");
        assert_eq!(of(&e, "854239"), marked, "marked and without a number: the mean is worked out here");
        assert_eq!(of(&e, "854290"), marked, "not in the file at all");
        let chapter = of(&e, "850110");
        assert_eq!((chapter.value, chapter.basis), (-5.0, Basis::Chapter));
        assert_eq!(of(&e, "010110").basis, Basis::All);
    }

    #[test]
    fn one_neighbour_is_not_a_mean() {
        // As it is in the source: chips have the number of their parts.
        let e = read("854231,1,0,-28\r\n854290,0,0,-28\r\n854110,0,0,-6\r\n850110,0,0,-5\r\n").unwrap();
        let chips = of(&e, "854231");
        assert_eq!((chips.value, chips.basis), (-13.0, Basis::Chapter));
        assert!(chips.exponents[2] == -29.0 && (chips.exponents[0] + 0.6).abs() < 1e-12, "{chips:?}");
        assert_eq!(of(&e, "854290").value, -28.0);
        // Nothing but one estimate in the whole file: it has to do for all.
        let e = read("854290,0,0,-28\r\n").unwrap();
        assert_eq!((of(&e, "854231").basis, of(&e, "010110").basis), (Basis::All, Basis::All));
    }

    #[test]
    fn codes_of_other_editions() {
        // Telephones of 2022, 851713 and 851714, were 851712 in 2007.
        let e = read("851712,0,0,-9\r\n851711,0,0,-3\r\n").unwrap();
        let phone = e.for_code("851713".parse().unwrap(), HsRevision::Hs2022).unwrap();
        assert_eq!((phone.value, phone.basis), (-9.0, Basis::Own));
        // Chips have had this number since 2007, though goods of 55 other codes came to them in 2017.
        let e = read("854231,0,0,-9\r\n853400,0,0,-1\r\n854890,0,0,-1\r\n").unwrap();
        assert_eq!(e.for_code("854231".parse().unwrap(), HsRevision::Hs2022).unwrap().value, -9.0);
        let none = e.for_code("851713".parse().unwrap(), HsRevision::Hs2017).unwrap_err();
        assert!(none.0.contains("has no code 851713"), "{none}");
        assert!(e.for_code("851712".parse().unwrap(), HsRevision::Hs1996).is_err());
    }

    #[test]
    fn a_large_group_does_not_hang_on_its_extremes() {
        let g = Group::of((1..=100).map(|n| -f64::from(n)).collect());
        assert_eq!((g.members, g.mean, g.strongest, g.weakest), (100, -50.5, -96.0, -5.0));
        let g = Group::of(vec![-3.0]);
        assert_eq!((g.members, g.mean, g.strongest, g.weakest), (1, -3.0, -3.0, -3.0));
    }

    /// The least must stay the least and the most the most, whatever the numbers in a group are.
    #[test]
    fn the_three_cases_are_in_order() {
        let e = read("854231,0,0,-0.01\r\n854232,0,0,-400\r\n854110,0,0,-1\r\n010110,0,0,-0.5\r\n").unwrap();
        for code in ["854231", "854232", "854233", "850110", "020110"] {
            let [least, likely, most] = of(&e, code).exponents;
            assert!(0.0 > least && least > likely && likely > most, "{code}: {least} {likely} {most}");
        }
    }

    #[test]
    fn files_that_are_not_what_they_should_be() {
        for (lines, why) in [
            ("854231,0,0,4\r\n", "line 2: this is no elasticity"),
            ("854231,0,0,0\r\n", "no elasticity"),
            ("854231,0,0,nan\r\n", "no elasticity"),
            ("854231,2,0,-4\r\n", "neither 0 nor 1"),
            ("854231,0,-4\r\n", "four fields"),
            ("85423,0,0,-4\r\n", "line 2"),
            ("854231,0,0,-4\r\n854231,0,0,-4\r\n", "line 3: the code is there twice"),
            ("854231,1,0,\r\n", "no estimate in it"),
            ("", "no estimate in it"),
        ] {
            let e = read(lines).err().expect(lines).0;
            assert!(e.contains(why), "{lines}: {e}");
        }
        assert!(Elasticities::read(&document(b"<html></html>")).is_err());
    }
}
