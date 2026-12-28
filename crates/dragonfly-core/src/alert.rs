//! What stage 3 hands back to stage 2: trade that moved where the shock would make it move.

use serde::{Deserialize, Serialize};

use crate::{Country, Hs6, HsRevision, Maybe, Month, Period, Provenance, Range, ShockId, TradeSeries};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// A third country suddenly gets much more of the goods while the direct trade falls.
    IntermediarySurge,
    /// Two countries report the same trade differently, by more than freight and insurance explain.
    MirrorGap,
}

/// How much an alert is worth. How often each of them is raised where nothing has happened stands in docs/calibration.md.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strength {
    /// Above the threshold, and at least one check speaks against it.
    Weak,
    /// Every check that could be made speaks for it, but what the third country sent on is not known.
    Moderate,
    /// Every check that could be made speaks for it, and the goods can be seen on both legs of the way.
    Strong,
}

/// A question that was put to the numbers behind an alert.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// Such as `second_leg`. All of them are explained in docs/trade.md.
    pub name: String,
    /// Whether the answer speaks for the alert. Unknown if the numbers for it are missing.
    pub passed: Maybe<bool>,
    /// The answer in one sentence, with its numbers.
    pub detail: String,
}

/// What an alert was computed from. With it anybody can do the sums again, without the program and without the network.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Basis {
    /// The months that count as normal.
    pub baseline: Period,
    /// The months that are compared with them.
    pub judged: Period,
    /// From how many standard deviations on something counts as unusual.
    pub threshold: f64,
    /// Freight and insurance as a share of the value without them: 0.06 is 6 %. Unknown where no import was needed.
    pub freight: Maybe<Range>,
    /// What all other third countries together got from the origin. Unknown where nothing was compared with them.
    pub others: Maybe<BeforeAfter>,
    /// For a surge: the direct trade; origin to intermediary; intermediary to destination as each of the two reports it;
    /// and origin to intermediary once more, as the other side reports it. For a mirror gap: what the one says it has
    /// sent, and what the other says has arrived. A month that the reporter has not published stands there as unknown.
    pub series: Vec<TradeSeries>,
}

/// Dollars a month, in the mean of the baseline and of the judged months.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BeforeAfter {
    pub before: f64,
    pub after: f64,
}

/// Something unusual in the reported trade. It is no proof that anybody broke a law: trade moves for many reasons.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvasionAlert {
    /// The same input gives the same id.
    pub alert_id: String,
    pub kind: AlertKind,
    /// The shock whose watchlist led here, if one did.
    pub shock_id: Option<ShockId>,
    pub hs_code: Hs6,
    pub hs_revision: HsRevision,
    pub origin: Country,
    pub destination: Country,
    /// `None` for a gap between the two countries themselves.
    pub intermediary_country: Option<Country>,
    /// The months in which it was seen.
    pub period: Period,
    /// The numbers up to this month were the first to show it, and all later ones have shown it too. Unknown where only one
    /// span of months was looked at.
    pub first_seen: Maybe<Month>,
    /// What one side reports and the other does not, after freight and insurance. A range, because the margin is one.
    pub mirror_gap_usd: Maybe<Range>,
    pub z_score_vs_baseline: Maybe<f64>,
    /// From 0 to 1: how much of the direct drop came back through the intermediary. Unknown if nothing dropped.
    pub rerouting_absorption_ratio: Maybe<f64>,
    /// Between which values the ratio lies: from what both legs of the way show for certain to all that the first leg allows.
    pub absorption_range: Maybe<Range>,
    pub strength: Strength,
    pub checks: Vec<Check>,
    /// How many countries were looked at in the search that found this one.
    pub tested: u32,
    /// How many of them such a search flags with this strength or more where nothing has happened. It was measured at other
    /// times and goods, because trade does not follow a bell curve.
    pub expected_by_chance: Maybe<f64>,
    pub basis: Basis,
    /// What this result does not know, one plain sentence each.
    pub notes: Vec<String>,
    /// The answers of the sources that it was computed from, with address and time. Never empty.
    pub sources: Vec<Provenance>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ContentHash;

    #[test]
    fn the_names_of_the_specification() {
        let a = EvasionAlert {
            alert_id: "alr_1".into(),
            kind: AlertKind::IntermediarySurge,
            shock_id: Some("shk_2026_001".parse().unwrap()),
            hs_code: "854231".parse().unwrap(),
            hs_revision: HsRevision::Hs2022,
            origin: "CHN".parse().unwrap(),
            destination: "USA".parse().unwrap(),
            intermediary_country: Some("VNM".parse().unwrap()),
            period: "2026-01..2026-06".parse().unwrap(),
            first_seen: Maybe::Known("2026-02".parse().unwrap()),
            mirror_gap_usd: Maybe::unknown("no mirror was asked for"),
            z_score_vs_baseline: Maybe::Known(4.2),
            rerouting_absorption_ratio: Maybe::Known(0.4),
            absorption_range: Maybe::Known(Range::new(0.1, 0.4, 0.6).unwrap()),
            strength: Strength::Moderate,
            checks: vec![Check {
                name: "second_leg".into(),
                passed: Maybe::unknown("VNM has not published these months"),
                detail: "It is not known what VNM sent on to USA.".into(),
            }],
            tested: 80,
            expected_by_chance: Maybe::Known(2.4),
            basis: Basis {
                baseline: "2025".parse().unwrap(),
                judged: "2026-01..2026-06".parse().unwrap(),
                threshold: 3.0,
                freight: Maybe::unknown("no import was needed"),
                others: Maybe::Known(BeforeAfter { before: 7.5e6, after: 8e6 }),
                series: vec![],
            },
            notes: vec![],
            sources: vec![Provenance {
                source: "comtrade".into(),
                url: "https://example.org/".into(),
                fetched_at: "2026-12-28T00:00:00Z".parse().unwrap(),
                last_modified: None,
                sha256: ContentHash::of(b""),
                bytes: 0,
                licence: "none".into(),
            }],
        };
        let v = serde_json::to_value(&a).unwrap();
        for key in
            ["mirror_gap_usd", "z_score_vs_baseline", "intermediary_country", "hs_code", "rerouting_absorption_ratio"]
        {
            assert!(v.get(key).is_some(), "{key}");
        }
        assert_eq!(serde_json::from_value::<EvasionAlert>(v).unwrap(), a);
    }
}
