//! Tries the gate on real notices. `docs/gate-trial/README.md` says what for, and what came out.
//!
//! ```text
//! gate_trial fetch STORE CLAIMS          the notices that the claims name, with what the journals say about them
//! gate_trial judge STORE CLAIMS [WORD]   judges every claim, or those with this word in their name
//! ```

use std::collections::BTreeMap;
use std::error::Error;
use std::path::Path;
use std::time::Instant;

use dragonfly_core::{
    Channel, Date, Evidence, HsRevision, Instrument, Magnitude, Party, PolicyShock, Registry, Store, TradeDirection,
    Web,
};
use dragonfly_sense::gate::{self, Outcome, Rules, Verdict};
use dragonfly_sense::notices;
use serde::Deserialize;

type Any<T> = Result<T, Box<dyn Error>>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Try {
    name: String,
    notice: String,
    quotes: Vec<String>,
    /// USA or EU, by the journal, if it is missing.
    source: Option<Party>,
    target: Party,
    instrument: Instrument,
    direction: Option<TradeDirection>,
    hs: Vec<String>,
    revision: Option<HsRevision>,
    /// Percent, if the claim gives a rate.
    pct: Option<f64>,
    #[serde(default)]
    ban: bool,
    day: Date,
    expect: Outcome,
    /// If it has to be refused: the fields for which there has to be a reason.
    #[serde(default)]
    because: Vec<String>,
}

fn journal(number: &str) -> Registry {
    if notices::number(Registry::FederalRegister, number).is_some() {
        Registry::FederalRegister
    } else {
        Registry::EurLex
    }
}

fn fetch(store: &Store, all: &[Try]) -> Any<()> {
    let web = Web::new(store);
    let mut done: Vec<&str> = Vec::new();
    for t in all {
        if done.contains(&t.notice.as_str()) {
            continue;
        }
        done.push(&t.notice);
        let begin = Instant::now();
        match notices::fetch(&web, journal(&t.notice), &t.notice) {
            Ok(n) => println!(
                "{} {:?} {} blocks {} pictures {} later, {} more, {:.1} s: {}",
                t.notice,
                n.about.published,
                n.text.blocks.len(),
                n.text.pictures(),
                n.later.len(),
                n.later_left,
                begin.elapsed().as_secs_f64(),
                n.about.title
            ),
            Err(e) => println!("{}: {e}", t.notice),
        }
    }
    Ok(())
}

fn judge(store: &Store, t: &Try, where_: &(String, dragonfly_core::ContentHash)) -> Any<Verdict> {
    let (url, sha256) = where_;
    let source = if journal(&t.notice) == Registry::EurLex { "EU" } else { "USA" };
    let shock = PolicyShock {
        shock_id: "shk_trial".parse()?,
        timestamp_utc: format!("{}T00:00:00Z", t.day).parse()?,
        source_country: t.source.unwrap_or(source.parse()?),
        target_country: t.target,
        channel: Channel::EconomicTrade,
        instrument: t.instrument,
        direction: t.direction,
        hs_codes: t.hs.iter().map(|c| c.parse()).collect::<Result<_, _>>()?,
        hs_revision: t.revision,
        magnitude: match t.pct {
            Some(value) => Magnitude::AdValoremPct { value },
            None if t.ban => Magnitude::Ban,
            None => Magnitude::NotStated,
        },
        confidence: 1.0,
        evidence_urls: vec![url.clone()],
        evidence: t
            .quotes
            .iter()
            .map(|q| Evidence::Notice { quote: q.clone(), url: url.clone(), sha256: *sha256 })
            .collect(),
        conditions: Vec::new(),
    };
    Ok(gate::judge(store, &shock, &Rules::default())?)
}

fn main() -> Any<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (what, store, claims, word) = match &args[..] {
        [a, b, c] => (a, b, c, ""),
        [a, b, c, d] => (a, b, c, d.as_str()),
        _ => return Err("gate_trial fetch|judge STORE CLAIMS [WORD]".into()),
    };
    let store = Store::open(Path::new(store))?;
    let all: Vec<Try> = serde_json::from_str(&std::fs::read_to_string(claims)?)?;
    if what == "fetch" {
        return fetch(&store, &all);
    }
    let mut texts: BTreeMap<String, (String, dragonfly_core::ContentHash)> = BTreeMap::new();
    for source in ["federal_register", "eur_lex"] {
        let registry = if source == "eur_lex" { Registry::EurLex } else { Registry::FederalRegister };
        for d in store.documents_of(source)? {
            if let Some(n) = notices::stored(&store, registry, &d.provenance.sha256, &d.provenance.url)? {
                texts.insert(n.about.number, (d.provenance.url, d.provenance.sha256));
            }
        }
    }
    let (mut good, mut bad) = (0, 0);
    for t in all.iter().filter(|t| t.name.contains(word) || t.notice.contains(word)) {
        let begin = Instant::now();
        let Some(place) = texts.get(&t.notice) else {
            println!("?? {}: {} is not here", t.name, t.notice);
            bad += 1;
            continue;
        };
        let v = judge(&store, t, place)?;
        let fields: Vec<&str> = v.refused.iter().map(|r| r.field.as_str()).collect();
        let fits = v.outcome == t.expect && t.because.iter().all(|b| fields.iter().any(|f| f.contains(b.as_str())));
        if fits {
            good += 1
        } else {
            bad += 1
        }
        println!(
            "{} {} {}: {:?} {:?} {:?} {} ms",
            if fits { "ok" } else { "NO" },
            t.notice,
            t.name,
            v.outcome,
            v.goods,
            v.countries,
            begin.elapsed().as_millis()
        );
        if !fits || !word.is_empty() || std::env::var_os("ALL").is_some() {
            println!("{}", serde_json::to_string_pretty(&v)?);
        }
    }
    println!("{good} as expected, {bad} not");
    Ok(())
}
