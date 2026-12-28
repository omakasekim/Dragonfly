//! What freight and insurance cost, measured for the eighty goods of the calibration.
//!
//! About one importer in three reports to UN Comtrade what its imports are worth with and without them. This asks for the
//! imports of all countries from the whole world in June 2022, one question for each good, and needs no key:
//!
//! ```text
//! cargo run --release -p dragonfly-trace --example freight -- FOLDER
//! ```
//!
//! FOLDER keeps the answers. Eighty of them take UN Comtrade about half an hour the first time. The table that comes out is in
//! docs/calibration.md, and the middle of its third line is the highest margin that the detector assumes where it cannot
//! measure one.

use std::collections::BTreeSet;
use std::path::Path;

use dragonfly_core::{Failure, Hs6, HsRevision, Side, Store, Web};
use dragonfly_trace::comtrade::{Comtrade, Question, WORLD, When};
use dragonfly_trace::freight::Freight;
use dragonfly_trace::table::Table;

const GOODS: &str = include_str!("goods.txt");
const MONTH: &str = "2022-06";

/// The value below which this share of them lies.
fn at(sorted: &[f64], share: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * share).round() as usize]
}

fn main() -> Result<(), Failure> {
    let folder = std::env::args().nth(1).ok_or("name a folder for the answers of UN Comtrade")?;
    let store = Store::open(Path::new(&folder))?;
    let web = Web::new(&store);
    let comtrade = Comtrade::new(&store, &web)?;
    let nobody = "ATA".parse()?;
    let goods: Vec<Hs6> = GOODS.lines().filter(|l| !l.starts_with('#')).map(str::parse).collect::<Result<_, _>>()?;
    let mut margins = [vec![], vec![], vec![]];
    for (n, good) in goods.iter().enumerate() {
        eprintln!("{good}, {} of {}", n + 1, goods.len());
        let q = Question {
            when: When::Month(MONTH.parse()?),
            good: *good,
            side: Some(Side::Importer),
            reporters: BTreeSet::new(),
            partners: BTreeSet::from([WORLD]),
        };
        let mut table = Table::new(*good, HsRevision::Hs2022);
        table.add_comtrade(comtrade.answers(&q).map_err(Failure::from)?, comtrade.releases().map_err(Failure::from)?);
        let freight = Freight::of(&table.freight_by_importer(), nobody);
        if freight.importers > 0 {
            let r = freight.range;
            margins.iter_mut().zip([r.low, r.central, r.high]).for_each(|(all, m)| all.push(m));
        }
    }
    println!("{} of {} goods had enough importers that report both values.\n", margins[0].len(), goods.len());
    println!("| Freight and insurance as a share of the value | Middle good | Half of the goods lie between |");
    println!("| --- | ---: | ---: |");
    for (what, mut m) in ["The lowest tenth of the importers of a good", "The middle importer", "The highest tenth"]
        .into_iter()
        .zip(margins)
    {
        m.sort_by(f64::total_cmp);
        let [low, middle, high] = [0.25, 0.5, 0.75].map(|share| 100.0 * at(&m, share));
        println!("| {what} | {middle:.1} % | {low:.1} and {high:.1} % |");
    }
    Ok(())
}
