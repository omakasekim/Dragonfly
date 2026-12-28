//! CEPII's ProTEE: how strongly the trade in each of 5,050 kinds of goods reacts to duties, estimated from the duties and the
//! trade of 152 importing countries. Without a key.
//!
//! The column of the file is called `sigma`, but what stands in it is the trade elasticity `e = 1 - sigma`. The paper that
//! belongs to it (Fontagné, Guimbard and Orefice 2022) estimates by how much the value of the goods, without the duty, falls
//! when `1 + duty` rises: that number is `-sigma = e - 1`, and it is the one that is needed here, because a table has what
//! the seller gets and not what the customs office gets.

use std::collections::BTreeMap;

use dragonfly_core::{Document, Failure, Hs6, HsRevision, InEdition, Provenance, Range, Request};

use crate::lines::number;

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
    /// The mean of the other goods with the same four digits.
    Heading,
    /// The same two digits.
    Chapter,
    /// All goods.
    All,
}

/// How the trade in some goods reacts to a duty in the long run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elasticity {
    /// As it stands in the source: `e`.
    pub value: f64,
    /// The value of the goods without the duty changes by `(1 + duty)^exponent - 1`. The central one is `e - 1`.
    ///
    /// The source gives no margin of error. But it only keeps what differs from 0 with a certainty of 99 %, so its standard
    /// error is at most 1 / 2.576 of the number, and the true one lies with a certainty of 95 % between 0.24 and 1.76 times
    /// the number. That is the widest range that the source allows, and most of its numbers will be better than that.
    pub exponent: Range,
    pub basis: Basis,
}

/// Quantiles of the normal distribution for 99 % and 95 %, on both sides.
const WEAKEST: f64 = 1.0 - 1.959_963_984_540_054 / 2.575_829_303_548_901;
const STRONGEST: f64 = 1.0 + 1.959_963_984_540_054 / 2.575_829_303_548_901;

/// The estimates of goods that belong together.
#[derive(Clone, Copy, Debug)]
struct Group {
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
            mean: values.iter().sum::<f64>() / values.len() as f64,
            strongest: values[margin],
            weakest: values[last - margin],
        }
    }

    fn elasticity(&self, value: f64, basis: Basis) -> Option<Elasticity> {
        let exponent = Range::around(value - 1.0, (self.strongest - 1.0) * STRONGEST, (self.weakest - 1.0) * WEAKEST)?;
        Some(Elasticity { value, exponent, basis })
    }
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
    fn of(&self, code: Hs6) -> Option<Elasticity> {
        let found = self.codes.get(&code);
        if let Some((value, true)) = found {
            return Group { mean: *value, strongest: *value, weakest: *value }.elasticity(*value, Basis::Own);
        }
        let group = |digits: usize| self.groups.get(&code.as_str()[..digits]);
        if let Some(g) = group(4) {
            return g.elasticity(found.map_or(g.mean, |f| f.0), Basis::Heading);
        }
        if let Some(g) = group(2) {
            return g.elasticity(g.mean, Basis::Chapter);
        }
        group(0).and_then(|g| g.elasticity(g.mean, Basis::All))
    }

    /// For a code of any edition from 2007 on. If it was several codes in 2007, the mean of theirs.
    pub fn for_code(&self, code: Hs6, revision: HsRevision) -> Result<Elasticity, Failure> {
        let codes = match code.in_edition(revision, REVISION) {
            InEdition::Same => vec![code],
            InEdition::Changed(codes) => codes,
            InEdition::NoSuchCode => return Err(Failure(format!("{revision} has no code {code}"))),
            InEdition::NoTable => {
                return Err(Failure(format!(
                    "there is no table that says what a code of {revision} was in {REVISION}"
                )));
            }
        };
        let all: Vec<Elasticity> = codes.iter().filter_map(|c| self.of(*c)).collect();
        let n = all.len() as f64;
        let mean = |f: &dyn Fn(&Elasticity) -> f64| all.iter().map(f).sum::<f64>() / n;
        let value = mean(&|e| e.value);
        let ends = |f: &dyn Fn(&Elasticity) -> f64| all.iter().map(f).collect::<Vec<f64>>();
        let low = ends(&|e| e.exponent.low).into_iter().fold(f64::INFINITY, f64::min);
        let high = ends(&|e| e.exponent.high).into_iter().fold(f64::NEG_INFINITY, f64::max);
        let exponent = Range::around(value - 1.0, low, high);
        let basis = all.iter().map(|e| e.basis).max();
        exponent
            .zip(basis)
            .map(|(exponent, basis)| Elasticity { value, exponent, basis })
            .ok_or_else(|| Failure(format!("the source has no elasticity for {code} and nothing like it")))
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
        assert_eq!((chips.value, chips.exponent.central, chips.basis), (-4.0, -5.0, Basis::Own));
        // 1.96 / 2.576 = 0.761 on both sides.
        assert!((chips.exponent.high + 5.0 * 0.2391).abs() < 1e-3, "{chips:?}");
        assert!((chips.exponent.low + 5.0 * 1.7609).abs() < 1e-3, "{chips:?}");
    }

    #[test]
    fn what_has_no_estimate_of_its_own_says_so() {
        let lines =
            "854231,0,0,-4\r\n854232,0,0,-8\r\n854233,1,0,-6\r\n854239,0,1,\r\n854110,0,0,-3\r\n010110,1,0,\r\n";
        let e = read(lines).unwrap();
        assert_eq!(of(&e, "854231").basis, Basis::Own);
        let marked = of(&e, "854233");
        assert_eq!((marked.value, marked.basis), (-6.0, Basis::Heading));
        assert!(marked.exponent.low < -9.0 * 1.76 && marked.exponent.high > -5.0 * 0.24, "as wide as the heading");
        assert_eq!(of(&e, "854239"), marked, "marked and without a number: the mean is worked out here");
        assert_eq!(of(&e, "854290"), marked, "not in the file at all");
        let chapter = of(&e, "850110");
        assert_eq!((chapter.value, chapter.basis), (-5.0, Basis::Chapter));
        assert_eq!(of(&e, "010110").basis, Basis::All);
    }

    #[test]
    fn codes_of_other_editions() {
        // Telephones of 2022, 851713 and 851714, were 851712 in 2007.
        let e = read("851712,0,0,-9\r\n851711,0,0,-3\r\n").unwrap();
        let phone = e.for_code("851713".parse().unwrap(), HsRevision::Hs2022).unwrap();
        assert_eq!((phone.value, phone.basis), (-9.0, Basis::Own));
        let none = e.for_code("851713".parse().unwrap(), HsRevision::Hs2017).unwrap_err();
        assert!(none.0.contains("has no code 851713"), "{none}");
        assert!(e.for_code("851712".parse().unwrap(), HsRevision::Hs1996).is_err());
    }

    #[test]
    fn a_large_group_does_not_hang_on_its_extremes() {
        let g = Group::of((1..=100).map(|n| -f64::from(n)).collect());
        assert_eq!((g.mean, g.strongest, g.weakest), (-50.5, -96.0, -5.0));
        let g = Group::of(vec![-3.0]);
        assert_eq!((g.mean, g.strongest, g.weakest), (-3.0, -3.0, -3.0));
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
