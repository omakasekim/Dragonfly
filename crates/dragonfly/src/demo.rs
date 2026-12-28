//! The made-up world: everything can be tried in it in seconds, without the network and without a real country being
//! accused of anything.
//!
//! The United States put a duty on chips from Tokelau, three atolls in the Pacific, and Niue suddenly buys many chips there.

use std::path::{Path, PathBuf};

use dragonfly_core::{Failure, Maybe, Request, Store};
use dragonfly_model::prices;
use dragonfly_sense::made_up;
use dragonfly_sense::verify::{Match, RegistryAnswer};
use serde_json::{Value, json};

use crate::engine::{Engine, Origin};
use crate::flow;
use crate::mcp::Job;
use crate::sync::{self, SOURCES, Wish};

/// Where the made-up world of a version has its store, inside the folder of the real data. Another version may have made up
/// another world, and the runs of this one shall still be computed again.
pub fn folder(data: &Path, version: &str) -> PathBuf {
    data.join(format!("made-up-{version}"))
}

/// Opens the made-up world with all its sources in a store of its own. The first time that takes some seconds.
pub fn open(folder: &Path, actor: &str, job: &Job) -> Result<Engine, Failure> {
    let files = folder.join("files");
    std::fs::create_dir_all(&files).map_err(|e| Failure(format!("{}: {e}", files.display())))?;
    let events = made_up::world(&files)?;
    let mut engine = Engine::new(Store::open_scratch(&folder.join("data"))?, Origin::MadeUp(events), actor);
    let days = made_up::FIRST_DAY.until(made_up::LAST_DAY).map_err(|e| Failure(e.to_string()))?.get_days() + 1;
    let wish = Wish {
        // Nobody has made up prices of raw materials: chips have none.
        sources: SOURCES.iter().filter(|s| s.usual && s.name != prices::SOURCE).map(|s| s.name.into()).collect(),
        days: u16::try_from(days).map_err(|e| Failure(e.to_string()))?,
        until: Some(made_up::LAST_DAY),
        year: None,
    };
    engine.with(job, |c| {
        let size_of = |_: &Request| Maybe::unknown("it does not come over a network");
        for (source, offer) in sync::offers(c.store, c.fetch, &size_of, &wish)? {
            let offer = offer.map_err(|e| Failure(format!("{}: {e}", source.name)))?;
            if !offer.is_here() {
                offer.take(c.store, c.fetch, &|what| job.tell(&format!("{}: {what}", source.name)))?;
            }
        }
        Ok::<_, Failure>(())
    })?;
    engine.store.close_tables();
    Ok(engine)
}

/// The name of the shock of the made-up world.
pub const SHOCK: &str = "shk_2025_islands";

/// The duty of the made-up world, found as everybody finds a measure: in the notice that announces it.
pub fn proposal(e: &mut Engine, job: &Job) -> Result<Value, Failure> {
    let q = json!({"entity_or_hs_code": made_up::NOTICE_NUMBER, "registry": "federal_register"});
    let answer: RegistryAnswer = e.call("verify_policy_registry", q, job)?.read()?;
    let Maybe::Known(Some(Match::Notices(found))) = answer.r#match else {
        return Err("the journal of the made-up world has no notice".into());
    };
    let mut shock = found
        .into_iter()
        .flat_map(|n| n.shocks)
        .map(|r| r.shock)
        .next()
        .ok_or("the notice of the made-up world bears nothing out")?;
    shock.shock_id = SHOCK.parse()?;
    flow::proposal(&shock)
}
