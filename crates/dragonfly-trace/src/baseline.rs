//! What the trade of two countries came to in the last whole year before the months that somebody asks for, by CEPII's BACI.
//!
//! BACI makes one number of what seller and buyer report. That is good for countries that report late, badly or not at all,
//! and useless for gaps between two reports: it has closed them. So it gives the scale here, and nothing else is computed
//! from it. It is read if `dragonfly sync` has brought it. 300 MB are not fetched without a word.

use dragonfly_core::{Country, Failure, Hs6, HsRevision, InEdition, Maybe, Period, Provenance, Store};
use dragonfly_model::baci::{self, Trade};
use serde::{Deserialize, Serialize};

use crate::table::number;

/// A whole year between two countries, free on board.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct YearBefore {
    pub year: i16,
    /// What the reporter sold to the partner, and bought there.
    pub exports_usd: f64,
    pub imports_usd: f64,
    /// The same as a share of all that the reporter sold of this good, and of all that it bought. Unknown if that is nothing.
    pub share_of_exports: Maybe<f64>,
    pub share_of_imports: Maybe<f64>,
}

impl YearBefore {
    /// The last year of BACI that ended before the period, with the document that it is from.
    pub fn of(
        store: &Store,
        good: Hs6,
        revision: HsRevision,
        reporter: Country,
        partner: Country,
        period: Period,
    ) -> Result<Maybe<(YearBefore, Provenance)>, Failure> {
        let Some(archive) = store.latest(&baci::request().name())? else {
            return Ok(Maybe::unknown("BACI is not in the store: `dragonfly sync` can bring it"));
        };
        let years = baci::years(&archive.document)?;
        let Some(year) = years.iter().copied().filter(|y| *y < period.first().year()).max() else {
            let from = years.first().map_or_else(|| "nowhere".into(), i16::to_string);
            return Ok(Maybe::unknown(format!(
                "the stored BACI begins in {from}, and the period does not begin later"
            )));
        };
        // Under its number stand other goods too, and nothing stands under this one, which would look like no trade.
        let filed_under = baci::filed_under(good);
        if filed_under != good {
            return Ok(Maybe::unknown(format!("BACI has {good} only together with other goods, as {filed_under}")));
        }
        let (Some(a), Some(b)) = (number(reporter), number(partner)) else {
            return Ok(Maybe::unknown("BACI has no number for one of the two countries"));
        };
        let trade = Trade::open(store.tables()?, &archive.document, year)?;
        if good.in_edition(revision, trade.revision) != InEdition::Same {
            return Ok(Maybe::unknown(format!(
                "BACI has the codes of {}, where {good} is not the same",
                trade.revision
            )));
        }
        let (mut sold, mut bought, mut exports, mut imports) = (0.0, 0.0, 0.0, 0.0);
        for (country, from_reporter, to_reporter) in trade.partners(&[good], &[a], &[a])? {
            let (from_reporter, to_reporter) = (from_reporter as f64, to_reporter as f64);
            exports += from_reporter;
            imports += to_reporter;
            if country == b {
                (sold, bought) = (from_reporter, to_reporter);
            }
        }
        let share = |part: f64, all: f64| Maybe::finite(part / all, "the reporter has no such trade in that year");
        let found = YearBefore {
            year,
            exports_usd: sold,
            imports_usd: bought,
            share_of_exports: share(sold, exports),
            share_of_imports: share(bought, imports),
        };
        Ok(Maybe::Known((found, trade.source)))
    }
}
