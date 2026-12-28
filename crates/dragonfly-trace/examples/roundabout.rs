//! How cars and parts went to Russia through its neighbours in 2022, found again from the sources:
//!
//! ```text
//! cargo run --release -p dragonfly-trace --example roundabout -- FOLDER
//! ```
//!
//! It needs no key. The first time it takes an hour, because UN Comtrade needs about twenty seconds for each of some 160
//! answers. It can be stopped at any moment: what is in FOLDER is not asked for again. At the end it writes there
//! `roundabout.md` and `roundabout.csv`, which are the two files in docs/, and `roundabout.json` with all numbers.

use std::path::Path;

use dragonfly_core::{Failure, Progress, Store, Web};
use dragonfly_trace::roundabout::roundabout;

fn main() -> Result<(), Failure> {
    let folder = std::env::args().nth(1).ok_or("name a folder for the answers")?;
    let folder = Path::new(&folder);
    let store = Store::open(folder)?;
    let web = Web::new(&store).watch(|p| {
        if let Progress::Waiting { time, why, .. } = p {
            eprintln!("  waiting {} s: {why}", time.as_secs().max(1));
        }
    });
    let found = roundabout(&store, &web, &|what| eprintln!("{what}"))?;
    let json = serde_json::to_string_pretty(&found).map_err(|e| Failure(e.to_string()))?;
    for (name, text) in [
        ("roundabout.md", found.markdown()),
        ("roundabout.csv", found.answers(&store)?),
        ("roundabout.json", json + "\n"),
    ] {
        let file = folder.join(name);
        std::fs::write(&file, text).map_err(|e| Failure(format!("{}: {e}", file.display())))?;
        println!("{}", file.display());
    }
    Ok(())
}
