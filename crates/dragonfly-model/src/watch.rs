//! Which goods stage 3 should look at, and through which countries they could go instead.
//!
//! The rule for the countries was chosen on what happened after the bans on Russia, for goods of high priority and for cars,
//! and after the American duties on goods from China. By the average over the goods it was the best of 16 simple rules in all
//! three cases. Its ten countries had between 73 and 96 % of the new trade that went through a third country. See
//! docs/method.md.

use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::{Country, Failure, Hs6, Maybe, WatchItem};

use crate::baci::{self, Trade};
use crate::cuts::{Places, Touched};

/// How many countries stand beside each good.
const COUNTRIES: usize = 10;

/// The goods with the largest direct trade, and the countries through which they could go.
///
/// A country can be a way around if it already bought such goods from the origin and sold such goods to the destination: the
/// smaller of the two amounts counts, of all goods in the same chapter, because in the good itself there is often next to
/// nothing before. That is multiplied by the part of all its exports that goes to the destination: neighbours that live on
/// this one customer have the lorries, the firms and the banks for it. Whoever is hit on one of the two legs itself is no
/// way around: the other members of a customs union that puts the duty on, or a second country on which there is one too.
pub fn watchlist(trade: &Trade, places: &Places, touched: &[Touched], most: usize) -> Result<Vec<WatchItem>, Failure> {
    let hit: BTreeSet<(Country, Country, Hs6)> = touched.iter().map(|t| (t.origin, t.destination, t.code)).collect();
    let mut all: Vec<&Touched> = touched.iter().filter(|t| t.loses()).collect();
    all.sort_by_key(|t| (Reverse(t.usd), t.code, t.origin, t.destination));
    let mut ways: BTreeMap<(Country, Country, u8), Vec<Country>> = BTreeMap::new();
    let mut out = Vec::new();
    for (n, t) in all.into_iter().take(most).enumerate() {
        let way = match ways.entry((t.origin, t.destination, t.code.chapter())) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                let found = between(trade, places, *new.key())?;
                new.insert(found)
            }
        };
        let free =
            |c: &&Country| !hit.contains(&(t.origin, **c, t.code)) && !hit.contains(&(**c, t.destination, t.code));
        let countries: Vec<Country> = way.iter().filter(free).take(COUNTRIES).copied().collect();
        let direct = if baci::behind(t.code, trade.revision).len() > 1 {
            Maybe::unknown("BACI puts all oil products of heading 2710 together")
        } else {
            Maybe::Known(t.usd as f64)
        };
        for code in &t.named {
            out.push(WatchItem {
                hs_code: *code,
                hs_revision: trade.revision,
                origin: t.origin,
                destination: t.destination,
                likely_intermediaries: countries.clone(),
                direct_usd: direct.clone(),
                why: format!(
                    "By its direct trade in {} it is number {} among the goods of the shock. The countries already traded goods \
                     of chapter {:02} with both sides then, and those that send much of their exports to {} come first.",
                    trade.year,
                    n + 1,
                    t.code.chapter(),
                    t.destination.iso3()
                ),
            });
        }
    }
    out.truncate(most);
    Ok(out)
}

/// All countries between two others for the goods of a chapter, the likeliest first.
fn between(
    trade: &Trade,
    places: &Places,
    (origin, destination, chapter): (Country, Country, u8),
) -> Result<Vec<Country>, Failure> {
    let mut sums: BTreeMap<Country, [u64; 4]> = BTreeMap::new();
    for (number, sums_of) in trade.middlemen(&places.numbers(origin), &places.numbers(destination), chapter)? {
        // Some countries have more than one number.
        if let Some(c) = places.country(number).filter(|c| *c != origin && *c != destination) {
            let there = sums.entry(c).or_default();
            (0..4).for_each(|i| there[i] += sums_of[i]);
        }
    }
    let score = |[bought, sold, there, exports]: [u64; 4]| {
        if exports == 0 { 0.0 } else { bought.min(sold) as f64 * (there as f64 / exports as f64) }
    };
    let mut found: Vec<(f64, Country)> =
        sums.into_iter().map(|(c, s)| (score(s), c)).filter(|(s, _)| *s > 0.0).collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    Ok(found.into_iter().map(|(_, c)| c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cuts::Places;
    use crate::measure::NOTHING;
    use crate::table::Names;
    use crate::testing::archive;
    use dragonfly_core::HsRevision;
    use dragonfly_core::duckdb::Connection;

    fn country(c: &str) -> Country {
        c.parse().unwrap()
    }

    fn touched(code: &str, named: &[&str], usd: u64, lost: f64) -> Touched {
        let hs = |c: &str| c.parse::<Hs6>().unwrap();
        Touched {
            origin: country("CHN"),
            destination: country("USA"),
            code: hs(code),
            named: named.iter().map(|c| hs(c)).collect(),
            usd,
            lost: [lost; 3],
            less: [lost; 3],
            dearer: NOTHING,
        }
    }

    /// From, to, code, thousand dollars.
    fn list(rows: &[(&str, &str, &str, u32)], touched: &[Touched], most: usize) -> Vec<WatchItem> {
        let number = |c: &str| country(c).comtrade().unwrap();
        let lines: String =
            rows.iter().map(|(i, j, k, v)| format!("2024,{},{},{k},{v}.000,1.0\n", number(i), number(j))).collect();
        let zip = archive(&[("BACI_HS22_Y2024_V202601.csv", &format!("t,i,j,k,v,q\n{lines}"))]);
        let db = Connection::open_in_memory().unwrap();
        let trade = Trade::open(&db, &zip, 2024).unwrap();
        let names = Names {
            name: "made up".into(),
            year: 2024,
            unit: "MIO_EUR".into(),
            economies: vec!["USA".parse().unwrap(), "CHN".parse().unwrap(), "ROW".parse().unwrap()],
            sectors: vec!["C26".parse().unwrap()],
            final_uses: vec![],
            primary: vec![],
        };
        watchlist(&trade, &Places::of(&names, &trade).unwrap(), touched, most).unwrap()
    }

    fn names(w: &WatchItem) -> Vec<&str> {
        w.likely_intermediaries.iter().map(|c| c.iso3()).collect()
    }

    const TRADE: &[(&str, &str, &str, u32)] = &[
        ("CHN", "USA", "854231", 5000),
        // Mexico could pass on 100 and sends 225 of 250 to the United States: 90.
        ("CHN", "MEX", "851713", 100),
        ("MEX", "USA", "853400", 200),
        ("MEX", "USA", "610910", 25),
        ("MEX", "DEU", "610910", 25),
        // Viet Nam could pass on 300 of these goods, but sends 500 of 2000 there: 75.
        ("CHN", "VNM", "851713", 300),
        ("VNM", "USA", "851713", 400),
        ("VNM", "USA", "610910", 100),
        ("VNM", "DEU", "610910", 1500),
        // Germany 900, but 900 of 18000: 45.
        ("CHN", "DEU", "854231", 1000),
        ("DEU", "USA", "854231", 900),
        ("DEU", "MEX", "870323", 17_100),
        // Canada has none of these goods from China, and Korea sends none of them to the United States.
        ("CAN", "USA", "854231", 9000),
        ("CHN", "KOR", "854231", 9000),
        ("KOR", "USA", "870323", 9000),
    ];

    #[test]
    fn those_that_could_pass_on_much_and_live_on_the_customer() {
        let w = list(TRADE, &[touched("854231", &["854231"], 5_000_000, 0.5)], 10);
        assert_eq!(w.len(), 1);
        assert_eq!(names(&w[0]), ["MEX", "VNM", "DEU"]);
        assert_eq!((w[0].direct_usd.clone(), w[0].hs_revision), (Maybe::Known(5e6), HsRevision::Hs2022));
        assert!(w[0].why.contains("trade in 2024 it is number 1 ") && w[0].why.contains("chapter 85"), "{}", w[0].why);
    }

    #[test]
    fn the_largest_trade_first_and_only_what_loses() {
        let all = [
            touched("854231", &["854231"], 5_000_000, 0.5),
            touched("851713", &["851713"], 7_000_000, 0.1),
            touched("610910", &["610910"], 9_000_000, 0.0),
            touched("870323", &["870323"], 0, 1.0),
            touched("870324", &["870324"], 9_000_000, -0.2),
        ];
        let codes = |most| list(TRADE, &all, most).iter().map(|w| w.hs_code.to_string()).collect::<Vec<_>>();
        assert_eq!(codes(10), ["851713", "854231"], "a trade that grows or that was not there needs no way around");
        assert_eq!(codes(1), ["851713"]);
        assert!(codes(0).is_empty());
    }

    /// Goods that come into the European Union through another member pay the same duty, and a second country with a duty of
    /// its own is no way around either.
    #[test]
    fn who_is_hit_is_no_way_around() {
        let one = touched("854231", &["854231"], 5_000_000, 0.5);
        let from_mexico = Touched { origin: country("MEX"), usd: 0, ..one.clone() };
        let w = list(TRADE, &[one.clone(), from_mexico], 10);
        assert_eq!((w.len(), names(&w[0])), (1, vec!["VNM", "DEU"]));
        let to_germany = Touched { destination: country("DEU"), usd: 0, ..one.clone() };
        assert_eq!(names(&list(TRADE, &[one.clone(), to_germany], 10)[0]), ["MEX", "VNM"]);
        // Other goods from there are another matter.
        let cars = Touched { origin: country("MEX"), code: "870323".parse().unwrap(), usd: 0, ..one.clone() };
        assert_eq!(names(&list(TRADE, &[one, cars], 10)[0]), ["MEX", "VNM", "DEU"]);
    }

    #[test]
    fn nobody_between_is_an_empty_list() {
        let w = list(&[("CHN", "USA", "854231", 5000)], &[touched("854231", &["854231"], 5_000_000, 0.5)], 10);
        assert!(w[0].likely_intermediaries.is_empty(), "{w:?}");
    }

    /// The trade data have one number for all oil products, but UN Comtrade can only be asked for the codes of the HS.
    #[test]
    fn oil_products_are_named_as_the_customs_know_them() {
        let trade = &[("CHN", "USA", "271000", 5000), ("CHN", "MEX", "271000", 70), ("MEX", "USA", "271000", 80)];
        let w = list(trade, &[touched("271000", &["271012", "271019"], 5_000_000, 0.5)], 10);
        let codes: Vec<String> = w.iter().map(|w| w.hs_code.to_string()).collect();
        assert_eq!(codes, ["271012", "271019"]);
        assert!(w.iter().all(|w| names(w) == ["MEX"] && w.direct_usd.known().is_none()), "{w:?}");
    }
}
