//! `dragonfly sync` and `dragonfly import`.

use std::path::Path;

use dragonfly_core::{Failure, Maybe, Store, Web};
use dragonfly_model::{market, sources};
use serde_json::json;

use super::out::{Ticker, may_fetch, print_json, say, show};
use super::{CANNOT, NO, Own, YES};
use crate::doc::{Block, Table, t};
use crate::sync::{self, Offer, Wish};
use crate::text::{and, line, size};

/// Says what would come, asks, and fetches it.
pub fn fetch(store: &Store, wish: &Wish, yes: bool, json: bool) -> Result<u8, Failure> {
    let ticker = Ticker::new();
    let web = Web::new(store).watch(|p| match p {
        dragonfly_core::Progress::Received { .. } => {}
        dragonfly_core::Progress::Waiting { url, time, why } => {
            ticker.tell(&format!("waiting {} s for {url}: {why}", time.as_secs().max(1)));
        }
        dragonfly_core::Progress::Queued { url, what } => {
            ticker.tell(&format!("waiting for {url}: another Dragonfly is {what}"));
        }
    });
    ticker.tell("asking what there is and how large it is");
    let all = sync::offers(store, &web, &|r| web.size_of(r), wish)?;
    ticker.clear();
    let mut code = if all.iter().any(|(_, o)| o.is_err()) { CANNOT } else { YES };
    if json {
        let one = |(s, o): &sync::Offered| match o {
            Ok(o) => serde_json::to_value(&o.planned).unwrap_or_default(),
            Err(e) => json!({"source": s.name, "error": e.0}),
        };
        print_json(&all.iter().map(one).collect::<Vec<_>>());
    } else {
        show(&offered(&all));
    }
    let new: Vec<&Offer> = all.iter().filter_map(|(_, o)| o.as_ref().ok()).filter(|o| !o.is_here()).collect();
    if new.is_empty() {
        return Ok(code);
    }
    if !may_fetch(yes)? {
        return Ok(NO);
    }
    for o in new {
        let name = &o.planned.source;
        let from = |url: &str| line(url.split('/').nth(2).unwrap_or(url), 60);
        let web = Web::new(store).watch(|p| match p {
            dragonfly_core::Progress::Received { url, bytes, of } => {
                let of = of.map_or(String::new(), |n| format!(" of {}", size(n)));
                ticker.tell(&format!("{name}: {}{of} from {}", size(bytes), from(url)));
            }
            dragonfly_core::Progress::Waiting { url, time, why } => {
                ticker.tell(&format!("{name}: waiting {} s for {}: {why}", time.as_secs().max(1), from(url)));
            }
            dragonfly_core::Progress::Queued { url, what } => {
                ticker.tell(&format!("{name}: waiting for {}: another Dragonfly is {what}", from(url)));
            }
        });
        let came = o.take(store, &web, &|what| ticker.tell(&format!("{name}: {what}")));
        ticker.clear();
        let said = match came {
            Ok(said) => {
                store.audit("user", "sync", json!({"source": name, "came": said}))?;
                format!("{name}: {said}")
            }
            // The others can still be had.
            Err(e) => {
                store.audit("user", "sync", json!({"source": name, "error": e.0}))?;
                code = CANNOT;
                format!("{name}: {}", e.0)
            }
        };
        say(&said);
    }
    Ok(code)
}

fn offered(all: &[sync::Offered]) -> Vec<Block> {
    let much = |o: &Offer| match (&o.planned.bytes, o.is_here()) {
        (_, true) => "nothing new".into(),
        (Maybe::Known(b), _) => size(*b),
        (Maybe::Unknown(_), _) => format!("not said, at most {}", size(o.at_most())),
    };
    let row = |(s, o): &sync::Offered| match o {
        Ok(o) => vec![s.name.into(), much(o), o.planned.host.clone(), o.planned.what.clone()],
        Err(e) => vec![s.name.into(), "no answer".into(), String::new(), e.0.clone()],
    };
    let there = || all.iter().filter_map(|(_, o)| o.as_ref().ok());
    let known: u64 = there().filter(|o| !o.is_here()).filter_map(|o| o.planned.bytes.known()).sum();
    let mut out = vec![Block::Table(Table {
        head: ["Source", "Size", "From", "What"].map(String::from).to_vec(),
        rows: all.iter().map(row).collect(),
        left: 4,
    })];
    if known > 0 {
        let and = if there().any(|o| !o.is_here() && o.planned.bytes.known().is_none()) {
            ", and what the server does not say"
        } else {
            ""
        };
        out.push(Block::Paragraph(t(format!("Together about {}{and}.", size(known)))));
    }
    out.push(Block::List(there().map(|o| t(format!("{}: {}", o.planned.source, o.planned.licence))).collect()));
    out
}

/// Takes in a file of the user.
pub fn import(store: &Store, what: Own, file: &Path, json: bool) -> Result<u8, Failure> {
    let there = match what {
        Own::Icio => sources::import_icio(store, file)?,
        Own::Series => sources::import_series(store, file)?,
    };
    let of = json!({"source": there.provenance.source, "sha256": there.provenance.sha256});
    store.audit("user", "import", of)?;
    if json {
        print_json(&there.provenance);
        return Ok(YES);
    }
    let said = match what {
        Own::Icio => {
            let years: Vec<String> = dragonfly_model::icio::years(&there)?.iter().map(i16::to_string).collect();
            format!("The table of the OECD for {} is stored. --table icio computes with it.", and(&years))
        }
        Own::Series => {
            let names: Vec<String> = market::own(&there)?.iter().map(|l| line(&l.name, 60)).collect();
            format!("Stored: {}. The report of a shock shows what they did around its day.", and(&names))
        }
    };
    show(&[Block::Paragraph(t(said))]);
    Ok(YES)
}
