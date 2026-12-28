//! Asks an official list or journal, as the tool `verify_policy_registry` does, and prints the answer.
//!
//! ```text
//! registry_query STORE '{"entity_or_hs_code": "2024-21217", "registry": "federal_register", "country": "CHN"}' [offline]
//! ```

use std::error::Error;
use std::path::Path;
use std::time::Instant;

use dragonfly_core::{Store, Web};
use dragonfly_sense::verify::{RegistryQuery, verify_policy_registry};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (store, query, offline) = match &args[..] {
        [s, q] => (s, q, false),
        [s, q, o] if o == "offline" => (s, q, true),
        _ => return Err("registry_query STORE QUERY [offline]".into()),
    };
    let store = Store::open(Path::new(store))?;
    let query: RegistryQuery = serde_json::from_str(query)?;
    let web = Web::new(&store);
    let web = if offline { web.offline() } else { web };
    let begin = Instant::now();
    let answer = verify_policy_registry(&store, &web, &query)?;
    eprintln!("{:.2} s", begin.elapsed().as_secs_f64());
    println!("{}", serde_json::to_string_pretty(&answer)?);
    Ok(())
}
