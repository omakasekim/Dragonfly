//! Prints what is read out of official notices that lie in files.
//!
//! read_notices blocks FILE...        every block of the text
//! read_notices parts FILE...         the parts with a name, and the pictures

use std::error::Error;
use std::io::Write;

use dragonfly_sense::notices::{self, Text};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (what, files) = args.split_first().ok_or("read_notices blocks|parts FILE...")?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for f in files {
        let text: Text = notices::from_file(&std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?)
            .map_err(|e| format!("{f}: {e}"))?;
        writeln!(
            out,
            "===== {f}: {} blocks, {} tables, {} pictures",
            text.blocks.len(),
            text.tables.len(),
            text.pictures()
        )?;
        match what.as_str() {
            "blocks" => {
                for (i, b) in text.blocks.iter().enumerate() {
                    writeln!(out, "{i} {:?}{} {}", b.kind, if b.binding { "" } else { " (binds nobody)" }, b.text)?;
                }
            }
            "parts" => {
                for p in &text.parts {
                    let pictures =
                        text.blocks[p.blocks.clone()].iter().filter(|b| b.kind == notices::text::Kind::Picture).count();
                    writeln!(out, "{:?} {} | {pictures} pictures | {}", p.blocks, p.name, p.title)?;
                }
            }
            other => return Err(format!("{other:?} is neither blocks nor parts").into()),
        }
    }
    Ok(())
}
