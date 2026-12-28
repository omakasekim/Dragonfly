//! Reads a FIGARO file that was downloaded before, solves it and says what the checks found.
//!
//! `cargo run --release --example solve -- naio_10_fcp_ii4.tsv.gz 2024 out.table`

use std::fs::File;
use std::path::PathBuf;
use std::time::Instant;

use dragonfly_core::{ContentHash, Document, Provenance, now};
use dragonfly_model::{dense, figaro, table::Solved};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, year, out] = &args[..] else { return Err("usage: solve FILE YEAR OUT".into()) };
    let path = PathBuf::from(file);
    let (sha256, bytes) = ContentHash::of_reader(File::open(&path)?)?;
    let url = figaro::requests(year.parse()?, figaro::Way::Whole)?[0].url.clone();
    let provenance = Provenance {
        source: figaro::SOURCE.into(),
        url,
        fetched_at: now(),
        last_modified: None,
        sha256,
        bytes,
        licence: figaro::LICENCE.into(),
    };
    let start = Instant::now();
    let table = figaro::read(&[Document { provenance, path, total: None }], year.parse()?)?;
    println!("read in {:.1} s: {} rows", start.elapsed().as_secs_f64(), table.names.len());
    let start = Instant::now();
    let solved = table.solve(dense::threads())?;
    println!("solved in {:.1} s with {} threads", start.elapsed().as_secs_f64(), dense::threads());
    println!("{:#?}", solved.checks);
    println!("{}", solved.sha256);
    let start = Instant::now();
    solved.write(File::create(out)?)?;
    println!("written in {:.1} s", start.elapsed().as_secs_f64());
    let start = Instant::now();
    let again = Solved::open(out.as_ref())?;
    println!("read again in {:.1} s, the same: {}", start.elapsed().as_secs_f64(), again == solved);
    Ok(())
}
