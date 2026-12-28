//! What stage 3 hands back to stage 2: trade that moved where the shock would make it move.

use serde::{Deserialize, Serialize};

use crate::{Country, Hs6, HsRevision, Maybe, Period, Provenance, Range, ShockId};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertKind {
    /// A third country suddenly gets much more of the goods while the direct trade falls.
    IntermediarySurge,
    /// Two countries report the same trade differently, by more than freight and insurance explain.
    MirrorGap,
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
    /// When it was seen.
    pub period: Period,
    /// What one side reports and the other does not, after freight and insurance. A range, because the margin is one.
    pub mirror_gap_usd: Maybe<Range>,
    pub z_score_vs_baseline: Maybe<f64>,
    /// From 0 to 1: how much of the direct drop came back through the intermediary. Unknown if nothing dropped.
    pub rerouting_absorption_ratio: Maybe<f64>,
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
            mirror_gap_usd: Maybe::unknown("no mirror was asked for"),
            z_score_vs_baseline: Maybe::Known(4.2),
            rerouting_absorption_ratio: Maybe::Known(0.4),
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
