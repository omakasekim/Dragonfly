//! Prints every entry of an official list, read from a file, as one line of JSON. Good for comparing with another program:
//!
//! list_entries ofac_sdn|ofac_consolidated|eu_sanctions|uk_sanctions FILE.XML
//! list_entries ofac_csv SDN.CSV ALT.CSV ADD.CSV SDN_COMMENTS.CSV
//! list_entries find REGISTRY FILE.XML QUESTION...        what matches and what is near

use std::error::Error;
use std::io::Write;
use std::time::Instant;

use dragonfly_core::Registry;
use dragonfly_sense::registry::{List, ofac_from_csv};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let file = |p: &str| -> Result<String, Box<dyn Error>> {
        // The files of OFAC as CSV are not all UTF-8.
        Ok(String::from_utf8_lossy(&std::fs::read(p).map_err(|e| format!("{p}: {e}"))?).into_owned())
    };
    let registry =
        |name: &str| Registry::ALL.into_iter().find(|r| r.as_str() == name).ok_or(format!("no registry {name:?}"));
    let begin = Instant::now();
    let (list, questions) = match args[..] {
        ["ofac_csv", sdn, alt, add, comments] => {
            (ofac_from_csv(&file(sdn)?, &file(alt)?, &file(add)?, &file(comments)?)?, &[][..])
        }
        ["find", r, path, ..] => (List::read(registry(r)?, &file(path)?)?, &args[3..]),
        [r, path] => (List::read(registry(r)?, &file(path)?)?, &[][..]),
        _ => {
            return Err(
                "list_entries REGISTRY FILE | ofac_csv SDN ALT ADD COMMENTS | find REGISTRY FILE QUESTION...".into()
            );
        }
    };
    eprintln!("{} entries, published {:?}, read in {:?}", list.entries.len(), list.published, begin.elapsed());
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    if questions.is_empty() {
        for e in &list.entries {
            writeln!(out, "{}", serde_json::to_string(e)?)?;
        }
    }
    for q in questions {
        let begin = Instant::now();
        let (found, (near, count)) = (list.exactly(q), list.near(q));
        writeln!(out, "{q:?}: {} found, {count} near, {:?}", found.len(), begin.elapsed())?;
        for (e, by) in found {
            writeln!(out, "  found {} {:?} {:?} {:?} by {by:?}", e.id, e.kind, e.title(), e.countries)?;
        }
        for n in near {
            writeln!(out, "  near  {} {:?} {:?} {:?} {}", n.entry_id, n.kind, n.name, n.how, n.similarity)?;
        }
    }
    Ok(())
}
