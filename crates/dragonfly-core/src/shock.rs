//! What stage 1 hands to stage 2: a measure that a country has taken, with the evidence for it.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::{ContentHash, Country, Failure, Hs6, HsRevision, Party, Timestamp, as_text};

/// `shk_` and up to 56 small letters, digits and `_`. It is also the name of a folder.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShockId(String);

impl ShockId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ShockId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.pad(&self.0)
    }
}

impl FromStr for ShockId {
    type Err = Failure;
    fn from_str(s: &str) -> Result<ShockId, Failure> {
        match s.strip_prefix("shk_") {
            Some(rest) if safe_name(rest) && rest.len() <= 56 => Ok(ShockId(s.to_string())),
            _ => Err(Failure(format!(
                "{:?} is no shock_id: it is shk_ and then small letters, digits and _, such as shk_2026_001",
                crate::number::short(s)
            ))),
        }
    }
}

as_text!(ShockId);

/// Whether a name can stand in a path on every system: small letters, digits and `_`, 1 to 64 of them.
pub fn safe_name(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// One of the four series into which the events between two countries are taken apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    Kinetic,
    MilitaryPosture,
    Diplomatic,
    EconomicTrade,
}

impl Channel {
    pub const ALL: [Channel; 4] =
        [Channel::Kinetic, Channel::MilitaryPosture, Channel::Diplomatic, Channel::EconomicTrade];

    pub fn as_str(self) -> &'static str {
        ["kinetic", "military_posture", "diplomatic", "economic_trade"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Instrument {
    /// A duty on goods that `source_country` imports from `target_country`.
    Tariff,
    /// `source_country` forbids or licenses its exports to `target_country`.
    ExportControl,
    /// `source_country` forbids dealings with `target_country` or with somebody there.
    Sanction,
    /// A way of transport is closed or in danger.
    Chokepoint,
}

impl Instrument {
    pub const ALL: [Instrument; 4] =
        [Instrument::Tariff, Instrument::ExportControl, Instrument::Sanction, Instrument::Chokepoint];

    pub fn as_str(self) -> &'static str {
        ["tariff", "export_control", "sanction", "chokepoint"][self as usize]
    }

    /// Which trade it touches if the shock does not say.
    pub fn usual_direction(self) -> TradeDirection {
        match self {
            Instrument::Tariff => TradeDirection::Imports,
            Instrument::ExportControl => TradeDirection::Exports,
            Instrument::Sanction | Instrument::Chokepoint => TradeDirection::Both,
        }
    }
}

/// Which trade between the two countries is touched, as seen from `source_country`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TradeDirection {
    /// What `source_country` buys from `target_country`.
    Imports,
    /// What `source_country` sells to `target_country`.
    Exports,
    Both,
}

/// Goods that go from one country to another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub origin: Country,
    pub destination: Country,
}

/// How strong the measure is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", try_from = "RawMagnitude")]
pub enum Magnitude {
    /// A duty in percent of the value, on top of what was there before. Negative if a duty is taken away.
    AdValoremPct { value: f64 },
    /// A change of the quantity in percent that the measure itself lays down, such as a quota: -40 is a cut by 40 %.
    VolumeChangePct { value: f64 },
    /// Nothing may pass any more.
    Ban,
    /// The evidence names none, or not the same for all goods and producers. Stage 2 can then say who is exposed, and not how
    /// much is lost.
    NotStated,
}

/// Read by hand, because serde drops the `value` of a ban without a word, and somebody has meant something by it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMagnitude {
    r#type: String,
    value: Option<f64>,
}

impl TryFrom<RawMagnitude> for Magnitude {
    type Error = String;
    fn try_from(raw: RawMagnitude) -> Result<Magnitude, String> {
        match (raw.r#type.as_str(), raw.value) {
            ("ad_valorem_pct", Some(value)) => Ok(Magnitude::AdValoremPct { value }),
            ("volume_change_pct", Some(value)) => Ok(Magnitude::VolumeChangePct { value }),
            ("ban", None) => Ok(Magnitude::Ban),
            ("not_stated", None) => Ok(Magnitude::NotStated),
            ("ad_valorem_pct" | "volume_change_pct", None) => Err(format!("magnitude: {} needs a value", raw.r#type)),
            ("ban" | "not_stated", Some(_)) => Err(format!("magnitude: {} has no value", raw.r#type)),
            (other, _) => Err(format!(
                "magnitude: {:?} is none of ad_valorem_pct, volume_change_pct, ban, not_stated",
                crate::number::short(other)
            )),
        }
    }
}

impl Magnitude {
    fn problem(self) -> Option<String> {
        let within = |v: f64, low: f64, high: f64| {
            (!(low..=high).contains(&v) || v == 0.0)
                .then(|| format!("magnitude: {v} is not a number from {low} to {high} other than 0"))
        };
        match self {
            // Duties against dumping have gone above 3,000 %.
            Magnitude::AdValoremPct { value } => within(value, -100.0, 10_000.0),
            Magnitude::VolumeChangePct { value } => within(value, -100.0, 1000.0),
            Magnitude::Ban | Magnitude::NotStated => None,
        }
    }
}

/// Where a measure or a name can be looked up.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Registry {
    /// The Specially Designated Nationals of the US Treasury.
    OfacSdn,
    /// The other lists of the US Treasury in one file, such as the sectoral sanctions. Being on it means less than being on the
    /// first.
    OfacConsolidated,
    /// The consolidated list of persons, groups and entities under EU financial sanctions.
    EuSanctions,
    /// The UK sanctions list.
    UkSanctions,
    /// Rules and notices in the US Federal Register.
    FederalRegister,
    /// Legal acts of the European Union.
    EurLex,
    /// Needs an account of one's own: Dragonfly only links to it.
    GlobalTradeAlert,
}

impl Registry {
    pub const ALL: [Registry; 7] = [
        Registry::OfacSdn,
        Registry::OfacConsolidated,
        Registry::EuSanctions,
        Registry::UkSanctions,
        Registry::FederalRegister,
        Registry::EurLex,
        Registry::GlobalTradeAlert,
    ];

    pub fn as_str(self) -> &'static str {
        [
            "ofac_sdn",
            "ofac_consolidated",
            "eu_sanctions",
            "uk_sanctions",
            "federal_register",
            "eur_lex",
            "global_trade_alert",
        ][self as usize]
    }
}

/// Something that code can look up again. Whoever proposes a shock gives these; whether they are true is checked against
/// the stored document with this hash, and a document that Dragonfly has not fetched itself does not count.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Evidence {
    /// An entry of an official list.
    RegistryEntry {
        registry: Registry,
        /// The number or name that the list itself gives to the entry.
        entry_id: String,
        url: String,
        sha256: ContentHash,
    },
    /// Words of an official notice.
    Notice {
        /// Exactly as they stand in the document, apart from white space.
        quote: String,
        url: String,
        sha256: ContentHash,
    },
}

impl Evidence {
    pub fn url(&self) -> &str {
        match self {
            Evidence::RegistryEntry { url, .. } | Evidence::Notice { url, .. } => url,
        }
    }

    /// The stored document that it is in.
    pub fn sha256(&self) -> ContentHash {
        match self {
            Evidence::RegistryEntry { sha256, .. } | Evidence::Notice { sha256, .. } => *sha256,
        }
    }
}

/// A concrete measure that one country has taken and that touches trade with another.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyShock {
    pub shock_id: ShockId,
    /// When it takes effect; midnight if only the day is known.
    pub timestamp_utc: Timestamp,
    /// Who has taken the measure.
    pub source_country: Party,
    /// At whom it is aimed.
    pub target_country: Party,
    pub channel: Channel,
    pub instrument: Instrument,
    /// Which trade is touched, if it is another than [`Instrument::usual_direction`]. Not in the specification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<TradeDirection>,
    pub hs_codes: Vec<Hs6>,
    /// The edition of the codes, if it is another than the one in force on the day. Not in the specification.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hs_revision: Option<HsRevision>,
    pub magnitude: Magnitude,
    /// From 0 to 1. The program works it out from the kind of evidence; what an agent writes here does not count.
    pub confidence: f64,
    /// The addresses in `evidence`.
    pub evidence_urls: Vec<String>,
    /// What stands behind `evidence_urls`. Not in the specification, so it may be missing in the JSON; but then the shock
    /// is refused, because an address alone proves nothing.
    #[serde(default)]
    pub evidence: Vec<Evidence>,
    /// What has to be true for anything that is computed from this shock to hold, one plain sentence each. Such as: none of
    /// the exceptions that the notice gives only in words covers the goods. The program writes it when it accepts the shock,
    /// and nobody else may; whoever computes or tells something from the shock has to repeat it. Not in the specification.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conditions: Vec<String>,
}

impl PolicyShock {
    /// More would be a whole tariff schedule, and the prompt of an agent has to hold it.
    pub const MAX_CODES: usize = 2000;
    pub const MAX_EVIDENCE: usize = 50;
    /// Of a quote, in bytes.
    pub const MAX_QUOTE: usize = 4000;

    /// The edition that its codes are from: the one that it names, or that of the tariff of its source on its day.
    pub fn revision(&self) -> HsRevision {
        self.hs_revision
            .unwrap_or_else(|| HsRevision::in_tariff_of(self.source_country, crate::day(self.timestamp_utc)))
    }

    pub fn touched(&self) -> TradeDirection {
        self.direction.unwrap_or(self.instrument.usual_direction())
    }

    /// The trade that it touches: from where to where the goods go. All stages take it from here. A measure of the European
    /// Union, or against it, touches the trade of every member of that day.
    pub fn flows(&self) -> Vec<Flow> {
        let on = crate::day(self.timestamp_utc);
        let (here, there) = (self.source_country.members(on), self.target_country.members(on));
        let ways = |from: &[Country], to: &[Country]| -> Vec<Flow> {
            from.iter().flat_map(|o| to.iter().map(|d| Flow { origin: *o, destination: *d })).collect()
        };
        match self.touched() {
            TradeDirection::Imports => ways(&there, &here),
            TradeDirection::Exports => ways(&here, &there),
            TradeDirection::Both => [ways(&here, &there), ways(&there, &here)].concat(),
        }
    }

    /// Everything that is wrong with its form, one sentence each. Whether the evidence says what it should is another
    /// question, which stage 1 answers from the stored documents.
    pub fn problems(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut no = |wrong: bool, what: &str| {
            if wrong {
                out.push(what.to_string());
            }
        };
        let (here, there) = (self.source_country, self.target_country);
        no(here == there, "source_country and target_country are the same");
        let on = crate::day(self.timestamp_utc);
        no(
            here != there && here.members(on).iter().any(|c| there.members(on).contains(c)),
            "one side of the measure is a member of the European Union, and the other is the Union itself",
        );
        no(!(0.0..=1.0).contains(&self.confidence), "confidence is not a number from 0 to 1");
        no(self.hs_codes.is_empty(), "hs_codes is empty: without goods there is no trade to look at");
        no(self.hs_codes.len() > PolicyShock::MAX_CODES, "hs_codes has more than 2000 codes");
        no(
            self.hs_codes.iter().collect::<BTreeSet<_>>().len() != self.hs_codes.len(),
            "hs_codes has a code twice: it would be counted twice",
        );
        no(
            self.instrument == Instrument::Tariff && matches!(self.magnitude, Magnitude::Ban),
            "a tariff is no ban: use the instrument that forbids it",
        );
        no(
            self.instrument != Instrument::Tariff && matches!(self.magnitude, Magnitude::AdValoremPct { .. }),
            "only a tariff has a magnitude of the type ad_valorem_pct",
        );
        no(
            self.evidence.is_empty(),
            "there is no evidence: a shock has to cite an entry of an official list or a notice",
        );
        no(self.evidence.len() > PolicyShock::MAX_EVIDENCE, "evidence has more than 50 items");
        let urls: BTreeSet<&str> = self.evidence.iter().map(Evidence::url).collect();
        no(
            urls != self.evidence_urls.iter().map(String::as_str).collect(),
            "evidence_urls are not the addresses in evidence",
        );
        no(
            self.evidence.iter().any(|e| !e.url().starts_with("https://") || e.url().len() > 2000),
            "the address of a piece of evidence does not begin with https:// or is too long",
        );
        let words = |e: &Evidence| match e {
            Evidence::RegistryEntry { entry_id, .. } => (entry_id.trim().len(), 200),
            Evidence::Notice { quote, .. } => (quote.trim().len(), PolicyShock::MAX_QUOTE),
        };
        no(
            self.evidence.iter().map(words).any(|(len, max)| len == 0 || len > max),
            "a piece of evidence has an empty or overlong entry_id or quote",
        );
        out.extend(self.magnitude.problem());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Word for word from the specification, apart from the choice of one instrument.
    const SPEC: &str = r#"{
        "shock_id": "shk_2026_001",
        "timestamp_utc": "2026-12-27T00:00:00Z",
        "source_country": "USA",
        "target_country": "CHN",
        "channel": "economic_trade",
        "instrument": "tariff",
        "hs_codes": ["854231", "854232"],
        "magnitude": { "type": "ad_valorem_pct", "value": 25.0 },
        "confidence": 0.92,
        "evidence_urls": ["https://example.org/notice"]
    }"#;

    fn cited() -> PolicyShock {
        let mut s: PolicyShock = serde_json::from_str(SPEC).unwrap();
        s.evidence = vec![Evidence::Notice {
            quote: "an additional duty of 25 percent".into(),
            url: "https://example.org/notice".into(),
            sha256: ContentHash::of(b"the notice"),
        }];
        s
    }

    #[test]
    fn the_json_of_the_specification_is_read_and_refused_for_want_of_evidence() {
        let s: PolicyShock = serde_json::from_str(SPEC).unwrap();
        assert_eq!(s.magnitude, Magnitude::AdValoremPct { value: 25.0 });
        assert_eq!(s.revision(), HsRevision::Hs2022);
        assert!(s.problems().iter().any(|p| p.contains("there is no evidence")), "{:?}", s.problems());
        assert_eq!(cited().problems(), Vec::<String>::new());
        let back = serde_json::to_value(&s).unwrap();
        for (key, value) in serde_json::from_str::<serde_json::Value>(SPEC).unwrap().as_object().unwrap() {
            assert_eq!(&back[key], value, "{key}");
        }
    }

    #[test]
    fn conditions_are_carried_on() {
        let mut s = cited();
        assert!(!serde_json::to_string(&s).unwrap().contains("conditions"), "nothing is said where nothing is open");
        s.conditions = vec!["it holds only if the goods are not for aircraft".into()];
        assert_eq!(s.problems(), Vec::<String>::new());
        assert_eq!(serde_json::from_str::<PolicyShock>(&serde_json::to_string(&s).unwrap()).unwrap(), s);
    }

    #[test]
    fn a_registry_has_one_name() {
        for r in Registry::ALL {
            assert_eq!(serde_json::to_value(r).unwrap(), r.as_str());
        }
    }

    #[test]
    fn which_way_the_goods_go() {
        let flow = |a: &str, b: &str| Flow { origin: a.parse().unwrap(), destination: b.parse().unwrap() };
        let mut s = cited();
        assert_eq!(s.flows(), [flow("CHN", "USA")], "a tariff is paid on imports");
        s.instrument = Instrument::ExportControl;
        assert_eq!(s.flows(), [flow("USA", "CHN")]);
        s.instrument = Instrument::Sanction;
        assert_eq!(s.flows(), [flow("USA", "CHN"), flow("CHN", "USA")]);
        s.direction = Some(TradeDirection::Imports);
        assert_eq!(s.flows(), [flow("CHN", "USA")]);
        // The Union is all of its members.
        s.source_country = Party::Eu;
        let all = s.flows();
        assert_eq!((all.len(), all[0], all[26]), (27, flow("CHN", "AUT"), flow("CHN", "SWE")));
        (s.source_country, s.target_country) = ("USA".parse().unwrap(), Party::Eu);
        assert_eq!(s.flows()[4], flow("CZE", "USA"));
        s.direction = None;
        assert_eq!(s.flows().len(), 54, "a sanction touches both ways");
    }

    #[test]
    fn what_is_wrong_is_said() {
        let wrong = |change: &dyn Fn(&mut PolicyShock), says: &str| {
            let mut s = cited();
            change(&mut s);
            let p = s.problems();
            assert!(p.iter().any(|p| p.contains(says)), "{says}: {p:?}");
        };
        wrong(&|s| s.target_country = s.source_country, "the same");
        wrong(
            &|s| (s.source_country, s.target_country) = (Party::Eu, "DEU".parse().unwrap()),
            "a member of the European Union, and the other is the Union itself",
        );
        wrong(&|s| s.confidence = f64::NAN, "confidence");
        wrong(&|s| s.confidence = 1.01, "confidence");
        wrong(&|s| s.hs_codes.clear(), "hs_codes is empty");
        wrong(&|s| s.hs_codes.push(s.hs_codes[0]), "twice");
        wrong(&|s| s.magnitude = Magnitude::AdValoremPct { value: 0.0 }, "other than 0");
        wrong(&|s| s.magnitude = Magnitude::AdValoremPct { value: f64::INFINITY }, "magnitude");
        wrong(&|s| s.magnitude = Magnitude::VolumeChangePct { value: -100.5 }, "magnitude");
        wrong(&|s| s.magnitude = Magnitude::Ban, "a tariff is no ban");
        wrong(&|s| s.instrument = Instrument::Sanction, "only a tariff");
        wrong(&|s| s.evidence_urls = vec!["https://example.org/another".into()], "evidence_urls");
        wrong(&|s| s.evidence_urls.clear(), "evidence_urls");
        wrong(
            &|s| {
                let Evidence::Notice { quote, .. } = &mut s.evidence[0] else { unreachable!() };
                *quote = "  \n".into();
            },
            "empty",
        );
    }

    #[test]
    fn nothing_else_is_taken_for_a_shock() {
        let read = |from: &str, to: &str| {
            assert!(SPEC.contains(from));
            serde_json::from_str::<PolicyShock>(&SPEC.replacen(from, to, 1))
        };
        assert!(read("\"USA\"", "\"US\"").is_err());
        assert!(read("shk_2026_001", "../../etc").is_err());
        assert!(read("shk_2026_001", "shk_").is_err());
        assert!(read("\"854231\"", "854231").is_err());
        assert!(read("\"tariff\"", "\"tax\"").is_err());
        assert!(read("\"confidence\"", "\"trust_me\": true, \"confidence\"").is_err(), "an unknown field");
        assert!(read("\"value\": 25.0", "\"value\": 25.0, \"unit\": \"x\"").is_err());
        assert!(read("\"type\": \"ad_valorem_pct\", \"value\": 25.0", "\"type\": \"not_stated\"").is_ok());
    }

    #[test]
    fn evidence_has_a_fixed_form() {
        let text = serde_json::to_string(&cited().evidence).unwrap();
        assert!(text.starts_with(r#"[{"kind":"notice","quote":"#), "{text}");
        assert_eq!(serde_json::from_str::<Vec<Evidence>>(&text).unwrap(), cited().evidence);
        let more = text.replacen("\"quote\"", "\"verified\":true,\"quote\"", 1);
        assert!(serde_json::from_str::<Vec<Evidence>>(&more).is_err(), "nobody may add that it is verified");
        for r in Registry::ALL {
            assert_eq!(serde_json::to_string(&r).unwrap(), format!("\"{}\"", r.as_str()));
        }
        for c in Channel::ALL {
            assert_eq!(serde_json::to_string(&c).unwrap(), format!("\"{}\"", c.as_str()));
        }
        for i in Instrument::ALL {
            assert_eq!(serde_json::to_string(&i).unwrap(), format!("\"{}\"", i.as_str()));
        }
    }
}
