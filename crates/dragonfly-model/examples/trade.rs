//! Reads a year of BACI from an archive that was downloaded before into a store, and says how much there is.
//!
//! `cargo run --release --example trade -- BACI_HS22_V202601.zip 2024 STORE`

use std::fs::File;
use std::path::PathBuf;
use std::time::Instant;

use dragonfly_core::{ContentHash, Country, Document, Provenance, Store, now};
use dragonfly_model::baci::{self, Trade};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, year, store] = &args[..] else { return Err("usage: trade ARCHIVE YEAR STORE".into()) };
    let path = PathBuf::from(file);
    let (sha256, bytes) = ContentHash::of_reader(File::open(&path)?)?;
    let provenance = Provenance {
        source: baci::SOURCE.into(),
        url: baci::request().url,
        fetched_at: now(),
        last_modified: None,
        sha256,
        bytes,
        licence: baci::LICENCE.into(),
    };
    let archive = Document { provenance, path, total: None };
    let store = Store::open(store.as_ref())?;
    let start = Instant::now();
    let trade = Trade::open(store.tables()?, &archive, year.parse()?)?;
    println!("read in {:.1} s", start.elapsed().as_secs_f64());
    let start = Instant::now();
    let areas = trade.areas()?;
    let all: Vec<u16> = areas.iter().map(|a| a.0).collect();
    let total: u64 = trade.between(&all, &all)?.values().sum();
    println!(
        "{} areas, {:.1} billion dollars, asked in {:.3} s",
        areas.len(),
        total as f64 / 1e9,
        start.elapsed().as_secs_f64()
    );
    let number = |iso3: &str| iso3.parse::<Country>().ok().and_then(|c| c.comtrade()).ok_or("no country");
    let start = Instant::now();
    let direct = trade.between(&[number("CHN")?], &[number("USA")?])?;
    println!(
        "China to the United States: {} codes, {:.1} billion dollars, asked in {:.3} s",
        direct.len(),
        direct.values().sum::<u64>() as f64 / 1e9,
        start.elapsed().as_secs_f64()
    );
    let start = Instant::now();
    let chips = trade.of("854231".parse()?)?;
    println!("854231: {} pairs, asked in {:.3} s", chips.len(), start.elapsed().as_secs_f64());
    Ok(())
}
