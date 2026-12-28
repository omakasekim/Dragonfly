//! Names of countries, goods and measures as they stand in a sentence.

use dragonfly_core::{
    AlertKind, Channel, Date, Economy, Instrument, Magnitude, Month, Party, Period, PolicyShock, Registry, Sector,
    Strength, TradeDirection,
};

use crate::format::{exact, number};

/// The name with its article, if it has one: `the United States`, but `Tokelau`.
pub fn the(who: impl Into<Party>) -> String {
    const ARTICLE: [&str; 30] = [
        "ALA", "ARE", "ATF", "BHS", "CAF", "CCK", "COK", "COM", "CYM", "DOM", "FLK", "FRO", "GBR", "GMB", "HMD", "IOT",
        "MDV", "MHL", "MNP", "NLD", "PHL", "SGS", "SLB", "SYC", "TCA", "UMI", "USA", "VAT", "VGB", "VIR",
    ];
    let who = who.into();
    let with = who.country().is_none_or(|c| ARTICLE.contains(&c.iso3()));
    if with { format!("the {}", who.name()) } else { who.name().into() }
}

/// With a capital letter at the beginning.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// `1 July 2025`.
pub fn day(d: Date) -> String {
    d.strftime("%-d %B %Y").to_string()
}

/// `July 2025`.
pub fn month(m: Month) -> String {
    m.first_day().strftime("%B %Y").to_string()
}

/// `January to June 2026`, `July 2025 to June 2026`, `2025`.
pub fn months(p: Period) -> String {
    let (a, b) = (p.first(), p.last());
    if a == b {
        month(a)
    } else if Period::year(a.year()) == Some(p) {
        a.year().to_string()
    } else if a.year() == b.year() {
        format!("{} to {}", a.first_day().strftime("%B"), month(b))
    } else {
        format!("{} to {}", month(a), month(b))
    }
}

/// `computers and electronics (C26)`.
pub fn industry(s: &Sector) -> String {
    s.name().map_or_else(|| s.code().into(), |n| format!("{n} ({})", s.code()))
}

/// `the United States`, `the rest of the world`: as it stands inside of a sentence.
pub fn economy(e: &Economy) -> String {
    match e.country() {
        Some(c) => the(c),
        None if *e == Economy::rest_of_world() => "the rest of the world".into(),
        None => e.name().into(),
    }
}

/// `Tokelau: computers and electronics`.
pub fn who(e: &Economy, s: &Sector) -> String {
    format!("{}: {}", e.name(), s.name().unwrap_or(s.code()))
}

/// A duty that falls from 10 % by 5 % could be one of 9.5 % or one of 5 %.
fn points(n: f64) -> String {
    let n = number(n, 8);
    format!("{n} percentage point{}", if n == "1" { "" } else { "s" })
}

/// What the measure is, in a few words, without the countries.
pub fn measure(s: &PolicyShock) -> String {
    match (s.instrument, s.magnitude) {
        (Instrument::Tariff, Magnitude::AdValoremPct { value }) if value < 0.0 => {
            format!("a duty that falls by {}", points(-value))
        }
        (Instrument::Tariff, Magnitude::AdValoremPct { value }) => format!("an extra duty of {}", exact(value)),
        (Instrument::Tariff, _) => "a duty".into(),
        (i, m) => {
            let what = match i {
                Instrument::ExportControl => "controls on exports",
                Instrument::Sanction => "sanctions",
                _ => "a way of transport that is closed or in danger",
            };
            match m {
                Magnitude::Ban => format!("{what}, under which nothing may pass"),
                Magnitude::VolumeChangePct { value } if value < 0.0 => {
                    format!("{what}, which cut the quantity by {}", exact(-value))
                }
                Magnitude::VolumeChangePct { value } => {
                    format!("{what}, which raise the quantity by {}", exact(value))
                }
                _ => what.into(),
            }
        }
    }
}

/// The title of a brief.
pub fn headline(s: &PolicyShock) -> String {
    let (from, at) = (the(s.source_country), the(s.target_country));
    let text = match s.instrument {
        Instrument::Tariff => match s.magnitude {
            Magnitude::AdValoremPct { value } if value < 0.0 => {
                format!("{from} lowers its duty on goods from {at} by {}", points(-value))
            }
            Magnitude::AdValoremPct { value } => format!("{from} puts a duty of {} on goods from {at}", exact(value)),
            _ => format!("{from} puts a duty on goods from {at}"),
        },
        Instrument::ExportControl => format!("{from} controls its exports to {at}"),
        Instrument::Sanction => format!("{from} puts sanctions on {at}"),
        Instrument::Chokepoint => format!("A way of trade between {from} and {at} is closed or in danger"),
    };
    capital(&text)
}

/// Which trade is touched: `goods from Tokelau to the United States`.
pub fn touched(s: &PolicyShock) -> String {
    let (from, at) = (the(s.source_country), the(s.target_country));
    match s.touched() {
        TradeDirection::Imports => format!("goods from {at} to {from}"),
        TradeDirection::Exports => format!("goods from {from} to {at}"),
        TradeDirection::Both => format!("goods between {from} and {at}, both ways"),
    }
}

pub fn channel(c: Channel) -> &'static str {
    match c {
        Channel::Kinetic => "Fighting",
        Channel::MilitaryPosture => "Military posture",
        Channel::Diplomatic => "Diplomacy",
        Channel::EconomicTrade => "Economy and trade",
    }
}

/// The notes of stage 1 call the channels as the tools do: `articles of economic_trade`.
pub fn channels_in(note: &str) -> String {
    note.replace("economic_trade", "economy and trade").replace("military_posture", "military posture")
}

pub fn registry(r: Registry) -> &'static str {
    match r {
        Registry::OfacSdn => "the sanctions list of the US Treasury (OFAC SDN)",
        Registry::OfacConsolidated => "the other sanctions lists of the US Treasury (OFAC, not SDN)",
        Registry::EuSanctions => "the consolidated list of EU financial sanctions",
        Registry::UkSanctions => "the UK sanctions list",
        Registry::FederalRegister => "the US Federal Register",
        Registry::EurLex => "the Official Journal of the EU (EUR-Lex)",
        Registry::GlobalTradeAlert => "the Global Trade Alert",
    }
}

/// How everybody knows a source. The store and the tools have short names for them.
pub fn source(id: &str) -> String {
    let known = [
        ("gdelt", "GDELT"),
        ("federal_register", "US Federal Register"),
        ("eur_lex", "EUR-Lex, Official Journal of the EU"),
        ("ofac_sdn", "US Treasury, OFAC, SDN list"),
        ("ofac_consolidated", "US Treasury, OFAC, other lists"),
        ("eu_sanctions", "European Commission, sanctions list"),
        ("uk_sanctions", "UK sanctions list"),
        ("figaro", "Eurostat, FIGARO"),
        ("icio", "OECD, ICIO"),
        ("baci", "CEPII, BACI"),
        ("protee", "CEPII, ProTEE"),
        ("ecb", "European Central Bank"),
        ("ecb_rates", "European Central Bank"),
        ("world_bank_prices", "World Bank, prices"),
        ("un_comtrade", "UN Comtrade"),
        ("eurostat_comext", "Eurostat, Comext"),
    ];
    known.iter().find(|(short, _)| *short == id).map_or_else(|| id.into(), |(_, name)| name.to_string())
}

/// What a journal calls the kind of a document. The catalogue of the European Union has codes for them.
pub fn act(kind: &str) -> String {
    let known = [
        ("REG", "Regulation"),
        ("REG_IMPL", "Implementing regulation"),
        ("REG_DEL", "Delegated regulation"),
        ("DEC", "Decision"),
        ("DEC_IMPL", "Implementing decision"),
        ("DEC_DEL", "Delegated decision"),
        ("DIR", "Directive"),
    ];
    known.iter().find(|(code, _)| *code == kind).map_or_else(|| capital(kind), |(_, name)| name.to_string())
}

pub fn alert(k: AlertKind) -> &'static str {
    match k {
        AlertKind::IntermediarySurge => "it suddenly gets more",
        AlertKind::MirrorGap => "the two report the same trade differently",
    }
}

pub fn strength_name(s: Strength) -> &'static str {
    match s {
        Strength::Weak => "weak",
        Strength::Moderate => "moderate",
        Strength::Strong => "strong",
    }
}

pub fn strength(s: Strength) -> &'static str {
    match s {
        Strength::Weak => "weak: at least one check speaks against it",
        Strength::Moderate => "moderate: no check speaks against it, but not everything that matters is known",
        Strength::Strong => "strong: every check that could be made speaks for it",
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn shock(instrument: &str, magnitude: serde_json::Value) -> PolicyShock {
        serde_json::from_value(json!({
            "shock_id": "shk_1", "timestamp_utc": "2025-07-01T00:00:00Z", "source_country": "USA", "target_country": "TKL",
            "channel": "economic_trade", "instrument": instrument, "hs_codes": ["854231"], "magnitude": magnitude,
            "confidence": 0.5, "evidence_urls": []
        }))
        .unwrap()
    }

    #[test]
    fn sentences_about_a_measure() {
        let duty = shock("tariff", json!({"type": "ad_valorem_pct", "value": 25.0}));
        assert_eq!(headline(&duty), "The United States puts a duty of 25 % on goods from Tokelau");
        assert_eq!(measure(&duty), "an extra duty of 25 %");
        assert_eq!(touched(&duty), "goods from Tokelau to the United States");
        let less = shock("tariff", json!({"type": "ad_valorem_pct", "value": -7.5}));
        assert_eq!(headline(&less), "The United States lowers its duty on goods from Tokelau by 7.5 percentage points");
        assert_eq!(
            measure(&shock("tariff", json!({"type": "ad_valorem_pct", "value": -1}))),
            "a duty that falls by 1 percentage point"
        );
        let odd = shock("tariff", json!({"type": "ad_valorem_pct", "value": 17.375}));
        assert_eq!(measure(&odd), "an extra duty of 17.375 %", "a duty is not rounded");
        let ban = shock("export_control", json!({"type": "ban"}));
        assert_eq!(headline(&ban), "The United States controls its exports to Tokelau");
        assert_eq!(measure(&ban), "controls on exports, under which nothing may pass");
        assert_eq!(touched(&ban), "goods from the United States to Tokelau");
        let quota = shock("sanction", json!({"type": "volume_change_pct", "value": -40.0}));
        assert_eq!(measure(&quota), "sanctions, which cut the quantity by 40 %");
        assert!(touched(&quota).ends_with("both ways"));
        let union = PolicyShock { source_country: Party::Eu, ..duty };
        assert_eq!(headline(&union), "The European Union puts a duty of 25 % on goods from Tokelau");
        assert_eq!(touched(&union), "goods from Tokelau to the European Union");
        assert_eq!(
            measure(&shock("chokepoint", json!({"type": "not_stated"}))),
            "a way of transport that is closed or in danger"
        );
    }

    #[test]
    fn every_name_with_an_article_is_a_country() {
        let with: Vec<String> = dragonfly_core::Country::all().map(the).filter(|n| n.starts_with("the ")).collect();
        assert_eq!(with.len(), 30);
        assert!(with.iter().any(|n| n == "the Netherlands") && !with.iter().any(|n| n.contains("Tokelau")));
        assert_eq!(industry(&"C26".parse().unwrap()), "computers and electronics (C26)");
        assert_eq!(industry(&"Z9".parse().unwrap()), "Z9");
        let of = |e: &str| economy(&e.parse().unwrap());
        assert_eq!(
            (of("USA").as_str(), of("ROW").as_str(), of("FIGW1").as_str()),
            ("the United States", "the rest of the world", "FIGW1")
        );
        assert_eq!(day(Date::constant(2025, 7, 1)), "1 July 2025");
    }
}
