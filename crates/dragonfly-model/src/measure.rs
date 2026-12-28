//! What a measure does to the trade that it touches, before any table comes in.
//!
//! Everything is worked out three times: what is lost at least, most likely and at most.

use std::collections::BTreeMap;

use dragonfly_core::{Country, Failure, Instrument, Magnitude, PolicyShock, Reading};

use crate::protee::{Basis, Elasticity};

/// At least, most likely, at most: parts of 1. A loss below 0 is a gain.
pub type Cases = [f64; 3];

pub const NOTHING: Cases = [0.0; 3];

/// Two losses of the same trade: the second one finds only what the first has left.
pub fn both(a: Cases, b: Cases) -> Cases {
    std::array::from_fn(|k| 1.0 - (1.0 - a[k]) * (1.0 - b[k]))
}

/// Whether anything says how much a shock stops.
///
/// Where nothing does, all that hangs on the trade is shown, as an exposure. That also holds for a strait that is closed:
/// the ships cannot pass, but the goods may take another way, and nobody has said how many do.
pub fn reading(shock: &PolicyShock) -> Reading {
    match (shock.instrument, shock.magnitude) {
        (_, Magnitude::NotStated) | (Instrument::Chokepoint, Magnitude::Ban) => Reading::Exposure,
        _ => Reading::Loss,
    }
}

/// The part that a ban stops, by what the bans on trade with Russia have stopped. Of the high priority goods that the
/// countries behind the export controls had sold there, 2.5 % was left in the first whole year and 0.6 % in the second. Of the
/// coal, oil, steel, gold, wood, spirits and seafood that they no longer wanted from there, between 3 % and 32 %: old
/// contracts, exceptions and licences. The numbers are in docs/method.md.
const BAN: Cases = [0.7, 0.9, 1.0];

/// What a measure does to the trade in one good.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    /// The part of the value, without the duty, that is gone. All of it if the reading is an exposure.
    pub lost: Cases,
    /// By how much the buyers pay more for one unit of this trade: 0.1 is a tenth. Of several duties each has its part.
    pub dearer: Cases,
    /// If it is a duty: how the trade in these goods reacts, as it stands in the source.
    pub elasticity: Option<f64>,
    /// One sentence.
    pub how: String,
}

/// One kind of goods on the market of one country, and the duties on it that change.
///
/// The buyers spend the same amount on these goods as before, and what each country sells is another variety to them. They
/// buy less of what becomes dearer, and a part of what they save there goes back to it, because it still sells the same
/// goods as the others. So the larger the part of the market that has to pay, the less each of its sellers loses: a duty on
/// one country alone does more to it than the same duty on all.
#[derive(Clone, Debug, Default)]
pub struct Market {
    sellers: BTreeMap<Country, Seller>,
}

#[derive(Clone, Copy, Debug, Default)]
struct Seller {
    /// Its part of the market, as far as the duties hit it.
    share: Cases,
    /// The duties that come and those that go, in parts of the price.
    comes: f64,
    goes: f64,
}

impl Seller {
    /// The logarithm of how many times as dear its goods become. Duties add up, because each is on the price without the
    /// others: 25 % and 10 % are 35 %. Those that go were there before.
    fn dearer(&self) -> f64 {
        libm::log1p(self.comes) - libm::log1p(self.goes)
    }
}

impl Market {
    /// Puts a duty of `pct` percent on the goods of a country that has the part `share` of the market. A negative one is
    /// taken away.
    pub fn duty(&mut self, seller: Country, share: Cases, pct: f64) {
        let s = self.sellers.entry(seller).or_default();
        s.share = std::array::from_fn(|k| s.share[k].max(share[k]));
        if pct > 0.0 { s.comes += pct / 100.0 } else { s.goes -= pct / 100.0 }
    }

    fn basket(&self, case: usize) -> Basket {
        let parts: Vec<(f64, f64)> = self.sellers.values().map(|s| (s.share[case].max(0.0), s.dearer())).collect();
        // Customs and table do not count the same way, so the parts can come out a little above the whole.
        let all = parts.iter().map(|p| p.0).sum::<f64>().max(1.0);
        Basket(parts.into_iter().map(|(share, dearer)| (share / all, dearer)).collect())
    }

    /// What all these duties together do to the trade of one seller, and of that the part of one duty of `pct` percent that
    /// was put on it. The parts of all duties on one seller, one after the other, are the whole.
    pub fn effect(&self, seller: Country, pct: f64, elasticity: &Elasticity) -> Effect {
        let s = self.sellers.get(&seller).copied().unwrap_or_default();
        let (size, sum) = (pct.abs() / 100.0, s.comes + s.goes);
        // Its part in how much dearer the seller becomes, and its part in what happens to the whole market.
        let own = match () {
            () if pct > 0.0 && s.comes > 0.0 => libm::log1p(s.comes) * (size / s.comes),
            () if pct < 0.0 && s.goes > 0.0 => -libm::log1p(s.goes) * (size / s.goes),
            () => 0.0,
        };
        let part = if sum > 0.0 { size / sum } else { 0.0 };
        let of = |case: usize| {
            let (basket, exponent) = (self.basket(case), elasticity.exponents[case]);
            let left = libm::exp(exponent * own - part * basket.log(exponent + 1.0));
            (1.0 - left, part * basket.dearer(s.dearer(), exponent + 1.0))
        };
        let of = [of(0), of(1), of(2)];
        let basis = match elasticity.basis {
            Basis::Own => "",
            Basis::Heading => ", the mean of similar goods with the same four digits",
            Basis::Chapter => ", the mean of its chapter",
            Basis::All => ", the mean of all goods",
        };
        let share: f64 = self.basket(1).0.iter().map(|p| p.0).sum();
        let how = format!(
            "A duty of {pct} % on goods whose trade elasticity is {:.2}{basis}. The countries whose duties change have {:.0} % \
             of the market.",
            elasticity.value,
            share * 100.0
        );
        Effect { lost: of.map(|o| o.0), dearer: of.map(|o| o.1), elasticity: Some(elasticity.value), how }
    }
}

/// The parts of a market, each with the logarithm of how many times as dear it becomes. The rest of the market stays as it
/// is.
struct Basket(Vec<(f64, f64)>);

impl Basket {
    /// The logarithm of `1 - w + w1 q1^e + w2 q2^e + ...`. The e-th root of that sum is how many times as dear the whole
    /// basket becomes.
    fn log(&self, e: f64) -> f64 {
        let change: f64 = self.0.iter().map(|(w, q)| w * libm::expm1(e * q)).sum();
        if (-0.5..1e100).contains(&change) {
            return libm::log1p(change);
        }
        // Nearly the whole market becomes dearer and the buyers react strongly, or it becomes cheaper: the sum is so small or
        // so large that it only fits into a number beside its largest part.
        let rest = 1.0 - self.0.iter().map(|p| p.0).sum::<f64>();
        let parts = self.0.iter().map(|(w, q)| libm::log(*w) + e * q);
        let parts: Vec<f64> = parts.chain([libm::log(rest.max(0.0))]).collect();
        let largest = parts.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        largest + libm::log(parts.iter().map(|p| libm::exp(p - largest)).sum())
    }

    /// By how much one unit of the trade of a seller, who becomes `q` times as dear by the logarithm, is dearer for the
    /// buyers, who buy less of it because it is dearer. What the whole basket costs more is dealt out to the sellers by what
    /// each would add alone.
    fn dearer(&self, q: f64, e: f64) -> f64 {
        let largest = self.0.iter().map(|p| e * p.1).fold(e * q, f64::max);
        let alone = |q: f64| match () {
            () if e.abs() < 1e-9 => q,
            () if largest < 1.0 => libm::expm1(e * q) / e,
            // The same without the factor e^largest, which would be too large for a number and drops out below.
            () => (libm::exp(e * q - largest) - libm::exp(-largest)) / e,
        };
        let all: f64 = self.0.iter().map(|(w, q)| w * alone(*q)).sum();
        if all == 0.0 {
            return if e.abs() < 1e-9 { q } else { libm::expm1(e * q) / e };
        }
        let basket = libm::expm1(if e.abs() < 1e-9 { all } else { self.log(e) / e });
        basket * (alone(q) / all)
    }
}

/// What a shock does to the trade in one good. `duty` is asked if it is one, because that hangs on the market.
pub fn effect(shock: &PolicyShock, duty: impl FnOnce(f64) -> Result<Effect, Failure>) -> Result<Effect, Failure> {
    let of = |lost: Cases, how: &str| Ok(Effect { lost, dearer: NOTHING, elasticity: None, how: how.into() });
    match shock.magnitude {
        Magnitude::NotStated => of([1.0; 3], "The shock does not say how strong it is: this is all of the trade."),
        Magnitude::Ban if shock.instrument == Instrument::Chokepoint => {
            of([1.0; 3], "The way is closed, but the goods may take another one: this is all of the trade.")
        }
        Magnitude::Ban => of(
            BAN,
            "A ban stops at most all of it. What was still traded after the bans on Russia gives the other two numbers.",
        ),
        Magnitude::VolumeChangePct { value } => {
            of([0.0 - value / 100.0; 3], &format!("The measure itself lays down a change of {value} %."))
        }
        Magnitude::AdValoremPct { value } => duty(value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::shock;

    /// What is left of the trade of the first seller, by the exponent of the source.
    fn left(parts: &[(f64, f64)], exponent: f64) -> f64 {
        let logs: Vec<(f64, f64)> = parts.iter().map(|(w, q)| (*w, q.ln())).collect();
        libm::exp(exponent * logs[0].1 - Basket(logs).log(exponent + 1.0))
    }

    fn dearer(parts: &[(f64, f64)], exponent: f64) -> f64 {
        let logs: Vec<(f64, f64)> = parts.iter().map(|(w, q)| (*w, q.ln())).collect();
        let first = logs[0].1;
        Basket(logs).dearer(first, exponent + 1.0)
    }

    /// Duties that come and that go, small and large, weak and strong reactions, small sellers and the only one.
    fn grid() -> impl Iterator<Item = (f64, f64, f64)> {
        let q = [1.0 / 101.0, 0.5, 0.8, 1.0 - 1e-12, 1.0 + 1e-12, 1.01, 1.1, 1.25, 2.0, 101.0];
        let e = [-1e-9, -0.1, -0.5, -0.999_999_999_999, -1.0, -1.000_000_000_001, -1.5, -4.0, -29.0, -400.0];
        let w = [0.0, 1e-15, 1e-6, 0.1, 0.5, 0.9, 1.0 - 1e-12, 1.0];
        q.into_iter().flat_map(move |q| e.into_iter().flat_map(move |e| w.into_iter().map(move |w| (q, e, w))))
    }

    /// What the formula stands for, not the formula: at the new prices the buyers have no reason to swap a little of one for a
    /// little of another, and they have spent the same amount as before.
    #[test]
    fn the_buyers_could_not_choose_better() {
        for exponent in [-0.1, -0.9, -1.0, -1.5, -4.0, -12.0] {
            for parts in [
                vec![(0.1, 1.25)],
                vec![(0.9, 2.0)],
                vec![(0.3, 0.8)],
                vec![(0.2, 1.25), (0.3, 1.25)],
                vec![(0.2, 1.1), (0.3, 2.45), (0.1, 0.7)],
            ] {
                let turned = |n: usize| -> Vec<(f64, f64)> { [&parts[n..], &parts[..n]].concat() };
                // The quantities, at prices that were 1 before.
                let bought: Vec<f64> = (0..parts.len()).map(|n| parts[n].0 * left(&turned(n), exponent)).collect();
                let spent: f64 = bought.iter().zip(&parts).map(|(x, p)| x * p.1).sum();
                let (rest, rest_share) = (1.0 - spent, 1.0 - parts.iter().map(|p| p.0).sum::<f64>());
                assert!(rest > 0.0, "{parts:?} {exponent}");
                for (x, (w, q)) in bought.iter().zip(&parts) {
                    // With the elasticity of substitution s, quantities stand to each other like prices to the power of -s.
                    let ratio = (x / w) / (rest / rest_share);
                    assert!((ratio.ln() - exponent * q.ln()).abs() < 1e-9, "{parts:?} {exponent}: {ratio}");
                }
            }
        }
    }

    #[test]
    fn known_cases() {
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-12, "{a} and not {b}");
        // A seller that nobody notices: 1.25^-5.
        near(left(&[(0.0, 1.25)], -5.0), 0.32768);
        // Half of the market and an exponent of -2: 0.64 / (0.5 + 0.5 * 0.8).
        near(left(&[(0.5, 1.25)], -2.0), 0.64 / 0.9);
        // The same half in two hands is the same.
        near(left(&[(0.1, 1.25), (0.4, 1.25)], -2.0), 0.64 / 0.9);
        // The basket costs 1 / 0.9 then, and this seller is half of it.
        near(dearer(&[(0.5, 1.25)], -2.0), 2.0 * (1.0 / 0.9 - 1.0));
        near(dearer(&[(0.1, 1.25), (0.4, 1.25)], -2.0), 2.0 * (1.0 / 0.9 - 1.0));
        // The only one: its buyers have nobody else to go to, spend the same and get a fifth less for it.
        for e in [-0.1, -1.0, -5.0, -400.0] {
            near(left(&[(1.0, 1.25)], e), 0.8);
            near(dearer(&[(1.0, 1.25)], e), 0.25);
        }
    }

    #[test]
    fn no_duty_does_more_than_it_can() {
        for (q, e, w) in grid() {
            let (kept, up) = (left(&[(w, q)], e), dearer(&[(w, q)], e));
            if q > 1.0 {
                assert!((0.0..=1.0).contains(&kept), "{q} {e} {w}: {kept} is left");
                // Not even buyers who cannot do without the goods pay more than the duty.
                assert!(up >= 0.0 && up <= (q - 1.0) * (1.0 + 1e-9), "{q} {e} {w}: dearer by {up}");
            } else {
                // The seller cannot win more than the whole market. One without any part of it has no such end.
                assert!(kept >= 1.0 && (w == 0.0 || w * kept * q <= 1.0 + 1e-9), "{q} {e} {w}: {kept}");
                assert!(up <= 0.0 && (w == 0.0 || up.is_finite()), "{q} {e} {w}: dearer by {up}");
            }
        }
    }

    #[test]
    fn a_larger_duty_a_stronger_reaction_and_a_smaller_share_lose_more() {
        for (q, e, w) in grid().filter(|(q, _, _)| *q > 1.001) {
            let kept = left(&[(w, q)], e) * (1.0 + 1e-12);
            assert!(left(&[(w, q * 1.1)], e) <= kept, "{q} {e} {w}: a larger duty");
            assert!(left(&[(w, q)], e * 1.1) <= kept, "{q} {e} {w}: a stronger reaction");
            assert!(left(&[(w * 0.9, q)], e) <= kept || e > -1.0, "{q} {e} {w}: a smaller share");
        }
    }

    fn elasticity(exponents: Cases) -> Elasticity {
        Elasticity { value: 1.0 + 3.0 * exponents[1], exponents, basis: Basis::Own }
    }

    fn country(c: &str) -> Country {
        c.parse().unwrap()
    }

    const E: Cases = [-0.5, -5.0 / 3.0, -5.0];

    #[test]
    fn one_duty() {
        let mut m = Market::default();
        m.duty(country("CHN"), [0.2; 3], 25.0);
        let up = m.effect(country("CHN"), 25.0, &elasticity(E));
        let [least, likely, most] = up.lost;
        assert!(0.0 < least && least < likely && likely < most && most < 1.0, "{up:?}");
        assert!((likely - (1.0 - left(&[(0.2, 1.25)], E[1]))).abs() < 1e-15);
        assert!(up.how.contains("25 %") && up.how.contains("-4.00") && up.how.contains("20 % of the market"), "{up:?}");
        // The dearer goods are the ones for which the buyers have the least choice.
        assert!(up.dearer[0] > up.dearer[1] && up.dearer[1] > up.dearer[2] && up.dearer[2] > 0.0);
        // A country without a duty in this market.
        assert_eq!(m.effect(country("MEX"), 25.0, &elasticity(E)).dearer, NOTHING);
    }

    /// What a duty has done is undone when it goes. The market has other parts then than before.
    #[test]
    fn a_duty_and_its_end() {
        for share in [0.01, 0.4, 0.95] {
            let of = |share: f64, pct: f64| {
                let mut m = Market::default();
                m.duty(country("CHN"), [share; 3], pct);
                m.effect(country("CHN"), pct, &elasticity([E[1]; 3])).lost[1]
            };
            let kept = 1.0 - of(share, 25.0);
            // What the buyers spend on these goods, duty included.
            let then = share * kept * 1.25;
            assert!((kept * (1.0 - of(then, -25.0)) - 1.0).abs() < 1e-12, "{share}");
        }
    }

    #[test]
    fn a_duty_on_many_sellers_does_less_to_each() {
        let mut alone = Market::default();
        alone.duty(country("DEU"), [0.2; 3], 25.0);
        let mut all = alone.clone();
        all.duty(country("FRA"), [0.3; 3], 25.0);
        all.duty(country("ITA"), [0.1; 3], 25.0);
        let of = |m: &Market, c: &str| m.effect(country(c), 25.0, &elasticity(E)).lost[1];
        assert!(of(&all, "DEU") < of(&alone, "DEU"));
        assert!((of(&all, "DEU") - of(&all, "ITA")).abs() < 1e-15, "the same duty, the same part");
        // Who pays much less than the others can win.
        let mut other = Market::default();
        other.duty(country("CHN"), [0.6; 3], 145.0);
        other.duty(country("MEX"), [0.1; 3], 1.0);
        assert!(other.effect(country("MEX"), 1.0, &elasticity(E)).lost[2] < 0.0);
    }

    #[test]
    fn several_duties_on_one_seller() {
        let of = |duties: &[f64]| {
            let mut m = Market::default();
            duties.iter().for_each(|d| m.duty(country("CHN"), [0.3; 3], *d));
            let parts: Vec<Effect> = duties.iter().map(|d| m.effect(country("CHN"), *d, &elasticity(E))).collect();
            let lost = parts.iter().fold(NOTHING, |a, e| both(a, e.lost));
            let dearer: Cases = std::array::from_fn(|k| parts.iter().map(|e| e.dearer[k]).sum());
            (lost, dearer)
        };
        let near = |a: (Cases, Cases), b: (Cases, Cases)| {
            (0..3).for_each(|k| {
                assert!((a.0[k] - b.0[k]).abs() < 1e-12 && (a.1[k] - b.1[k]).abs() < 1e-12, "{a:?} {b:?}")
            });
        };
        near(of(&[25.0, 10.0]), of(&[35.0]));
        near(of(&[10.0, 25.0]), of(&[35.0]));
        // One comes and one of the same size goes.
        near(of(&[25.0, -25.0]), (NOTHING, NOTHING));
        assert!(of(&[25.0, -10.0]).0[1] > 0.0 && of(&[10.0, -25.0]).0[1] < 0.0);
    }

    /// Customs and table do not count the same way, so the parts can come out a little above the whole.
    #[test]
    fn shares_beyond_the_whole() {
        let of = |share: f64| {
            let mut m = Market::default();
            m.duty(country("CHN"), [share; 3], 25.0);
            m.effect(country("CHN"), 25.0, &elasticity(E)).lost
        };
        assert_eq!(of(1.3), of(1.0));
        assert_eq!(of(-0.1), of(0.0));
    }

    #[test]
    fn what_the_other_measures_do() {
        let of = |i: Instrument, m: Magnitude| effect(&shock(i, m), |_| Err("no duty".into())).unwrap();
        let ban = of(Instrument::ExportControl, Magnitude::Ban);
        assert!(ban.lost == BAN && ban.dearer == NOTHING, "{ban:?}");
        assert_eq!(of(Instrument::Sanction, Magnitude::Ban), ban);
        let quota = of(Instrument::ExportControl, Magnitude::VolumeChangePct { value: -40.0 });
        assert_eq!(quota.lost, [0.4; 3]);
        assert_eq!(of(Instrument::Chokepoint, Magnitude::VolumeChangePct { value: 30.0 }).lost, [-0.3; 3]);
        for (i, m) in [
            (Instrument::Chokepoint, Magnitude::Ban),
            (Instrument::Chokepoint, Magnitude::NotStated),
            (Instrument::Sanction, Magnitude::NotStated),
        ] {
            assert_eq!((of(i, m).lost, reading(&shock(i, m))), ([1.0; 3], Reading::Exposure), "{i:?} {m:?}");
        }
        assert_eq!(reading(&shock(Instrument::Sanction, Magnitude::Ban)), Reading::Loss);
        let s = shock(Instrument::Tariff, Magnitude::AdValoremPct { value: 25.0 });
        let duty = effect(&s, |pct| Ok(Effect { lost: [pct / 250.0; 3], ..ban.clone() })).unwrap();
        assert_eq!(duty.lost, [0.1; 3]);
        assert_eq!(effect(&s, |_| Err("no elasticity".into())).unwrap_err().0, "no elasticity");
    }

    #[test]
    fn two_measures_on_the_same_trade() {
        assert_eq!(both([0.5; 3], [0.5, 0.0, 1.0]), [0.75, 0.5, 1.0]);
        assert_eq!(both(NOTHING, BAN), both(BAN, NOTHING));
        // One takes a half away and the other doubles what is left.
        assert_eq!(both([0.5; 3], [-1.0; 3]), NOTHING);
    }
}
