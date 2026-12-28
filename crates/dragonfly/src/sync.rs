//! `dragonfly sync`: gets the sources that are too large to be fetched without a word.
//!
//! First it says what would come, from whom, how much of it and under which licence. Nothing is fetched before somebody has
//! said yes. What is there already is not fetched again, and what was broken off goes on where it stopped.

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{Date, Document, Failure, Fetch, Maybe, Planned, Registry, Request, Store, Timestamp, now};
use dragonfly_model::prices::{self, Prices};
use dragonfly_model::protee::{self, Elasticities};
use dragonfly_model::rates::{self, Rates};
use dragonfly_model::{baci, figaro, sources};
use dragonfly_sense::gdelt::{self, Listing, Stream};
use dragonfly_sense::registry::{self, Edition};

use crate::format::number;
use crate::text::{and, count, size};

/// A source that can be asked for by its name.
pub struct Source {
    pub name: &'static str,
    /// What it is good for, in one line.
    pub about: &'static str,
    /// Whether it comes if no source is named.
    pub usual: bool,
}

pub const SOURCES: [Source; 11] = [
    Source { name: "gdelt", about: "events in news articles in English, for tension between countries", usual: true },
    Source { name: "gdelt_translated", about: "the same from articles in 65 other languages", usual: false },
    Source { name: "ofac_sdn", about: "the sanctions list of the US Treasury", usual: true },
    Source { name: "ofac_consolidated", about: "the other sanctions lists of the US Treasury", usual: true },
    Source { name: "eu_sanctions", about: "the list of financial sanctions of the European Union", usual: true },
    Source { name: "uk_sanctions", about: "the sanctions list of the United Kingdom", usual: true },
    Source { name: "figaro", about: "Eurostat's input-output tables, for the spread of a loss", usual: true },
    Source { name: "baci", about: "who sold which goods to whom in a year, from CEPII", usual: true },
    Source { name: "protee", about: "how strongly trade reacts to duties, from CEPII", usual: true },
    Source { name: "ecb", about: "exchange rates of the euro, from the European Central Bank", usual: true },
    Source { name: "world_bank_prices", about: "prices of raw materials month by month", usual: true },
];

/// What somebody wants.
#[derive(Clone, Debug)]
pub struct Wish {
    /// Names of [`SOURCES`]. If there are none, the usual ones.
    pub sources: Vec<String>,
    /// How many days of events, up to and including `until`.
    pub days: u16,
    /// The last day of events. `None`: yesterday.
    pub until: Option<Date>,
    /// The year of the input-output table. `None`: the last one that there is.
    pub year: Option<i16>,
}

/// How the size of a document is found out before it is fetched.
pub type SizeOf<'s> = dyn Fn(&Request) -> Maybe<u64> + 's;

enum Work {
    Events(Box<Listing>),
    /// With the most that it can have.
    List(Registry, u64),
    /// Files that stage 2 reads, and those of them that have to come.
    Files {
        all: Vec<Request>,
        missing: Vec<Request>,
    },
    /// The World Bank's workbook, whose address stands on a page.
    Prices,
}

/// One source, ready to be fetched.
pub struct Offer {
    pub planned: Planned,
    work: Work,
}

/// The most and the fewest days of events that make sense.
pub const DAYS: (u16, u16) = (22, 97);

/// A source with what it offers, or why it could not be asked.
pub type Offered = (&'static Source, Result<Offer, Failure>);

/// Finds out what there is to fetch. Only lists and sizes are asked for. A source that does not answer does not keep the
/// others from being fetched.
pub fn offers(store: &Store, fetch: &dyn Fetch, size_of: &SizeOf, wish: &Wish) -> Result<Vec<Offered>, Failure> {
    if let Some(no) = wish.sources.iter().find(|s| !SOURCES.iter().any(|k| k.name == **s)) {
        let names: Vec<String> = SOURCES.iter().map(|s| s.name.into()).collect();
        return Err(Failure(format!("there is no source {:?}. There are {}", crate::text::line(no, 60), and(&names))));
    }
    let (low, high) = DAYS;
    if !(low..=high).contains(&wish.days) {
        return Err(Failure(format!(
            "{} days of events: it has to be {low} to {high}. A day is compared with at least 14 days before it, and spikes are \
             looked for in the week before",
            wish.days
        )));
    }
    let wanted = |s: &Source| if wish.sources.is_empty() { s.usual } else { wish.sources.iter().any(|w| w == s.name) };
    Ok(SOURCES.iter().filter(|s| wanted(s)).map(|s| (s, offer(store, fetch, size_of, wish, s))).collect())
}

fn offer(store: &Store, fetch: &dyn Fetch, size_of: &SizeOf, wish: &Wish, s: &Source) -> Result<Offer, Failure> {
    match s.name {
        "gdelt" => return events(store, fetch, Stream::English, wish),
        "gdelt_translated" => return events(store, fetch, Stream::Translated, wish),
        _ => {}
    }
    if let Some(r) = Registry::ALL.into_iter().find(|r| registry::source(*r) == s.name) {
        return list(store, size_of, r, &registry::request(fetch, r)?);
    }
    // The sizes were read off the servers in December 2026, because half of them do not say how much will come.
    let (what, requests, bytes) = match s.name {
        "figaro" => {
            let year = wish.year.unwrap_or(figaro::NEWEST);
            let (first, last) = figaro::neighbours(year)?;
            let until = last.map_or("the last year there is".to_string(), |y| y.to_string());
            let years = last.map_or(3, |l| u64::try_from(l - first + 1).unwrap_or(1));
            let what = format!("input-output tables of 50 economies with 64 industries each, from {first} to {until}");
            (what, sources::table_requests(store, fetch, year)?, years * 25_000_000)
        }
        "baci" => {
            let what = "trade between all countries in 5,600 kinds of goods, each year from 2022 to 2024";
            (what.into(), vec![baci::request()], 301_386_611)
        }
        "protee" => {
            let what = "how strongly the trade in each kind of goods reacts to duties";
            (what.into(), vec![protee::request()], 111_000)
        }
        "ecb" => {
            let what = "exchange rates of the euro on every working day since 1999";
            (what.into(), vec![rates::request()], 650_000)
        }
        "world_bank_prices" => return raw_materials(store),
        name => return Err(Failure(format!("nobody knows how to fetch {name}"))),
    };
    files(store, what, requests, bytes)
}

/// When the answer to a question was last looked at, and whether it is still as good as a new one. One that was damaged on
/// the disk is not.
fn there(store: &Store, r: &Request) -> Result<(Option<Timestamp>, bool), Failure> {
    let last = store.latest(&r.name())?;
    let good = last.as_ref().is_some_and(|s| r.is_fresh(s.checked_at, now()) && s.document.check().is_ok());
    Ok((last.map(|s| s.checked_at), good))
}

fn host(r: &Request) -> String {
    r.url.split('/').nth(2).unwrap_or_default().into()
}

fn files(store: &Store, what: String, requests: Vec<Request>, bytes: u64) -> Result<Offer, Failure> {
    let first = requests.first().ok_or("a source without a file")?;
    let (source, host, licence) = (first.source.clone(), host(first), first.licence.clone());
    let (mut missing, mut stored) = (Vec::new(), None);
    for r in &requests {
        let (at, good) = there(store, r)?;
        stored = stored.map_or(at, |s: Timestamp| Some(at.map_or(s, |at| s.min(at))));
        if !good {
            missing.push(r.clone());
        }
    }
    let questions = missing.len() as u64;
    let bytes = Maybe::Known(if questions == 0 { 0 } else { bytes });
    let planned = Planned { source, what, host, licence, bytes, questions, stored };
    Ok(Offer { planned, work: Work::Files { all: requests, missing } })
}

/// Where the workbook of the World Bank is stands on a page, so there are two questions, and the page is the first.
fn raw_materials(store: &Store) -> Result<Offer, Failure> {
    let page = prices::page_request();
    let (stored, good) = there(store, &page)?;
    let here = good && store.documents_of(prices::SOURCE)?.iter().any(|d| prices::is_workbook(d) && d.check().is_ok());
    let planned = Planned {
        source: prices::SOURCE.into(),
        what: "some 70 prices of raw materials, month by month since 1960".into(),
        host: host(&page),
        licence: page.licence.clone(),
        bytes: Maybe::Known(if here { 0 } else { 1_000_000 }),
        questions: if here { 0 } else { 2 },
        stored,
    };
    Ok(Offer { planned, work: Work::Prices })
}

fn events(store: &Store, fetch: &dyn Fetch, stream: Stream, wish: &Wish) -> Result<Offer, Failure> {
    let yesterday = dragonfly_core::day(now()).checked_sub(1.day()).map_err(|e| Failure(e.to_string()))?;
    let last = wish.until.unwrap_or(yesterday);
    let first = last.checked_sub(i64::from(wish.days - 1).days()).map_err(|e| Failure(e.to_string()))?;
    let listing = gdelt::list(fetch, stream, first, last)?;
    let planned = gdelt::plan(store, &listing)?;
    Ok(Offer { planned, work: Work::Events(Box::new(listing)) })
}

fn list(store: &Store, size_of: &SizeOf, registry: Registry, request: &Request) -> Result<Offer, Failure> {
    let (stored, here) = there(store, request)?;
    let bytes = match (here, size_of(request), registry) {
        (true, ..) => Maybe::Known(0),
        // The American server does not say it.
        (_, Maybe::Unknown(_), Registry::OfacSdn) => Maybe::Known(29_700_000),
        (_, Maybe::Unknown(_), Registry::OfacConsolidated) => Maybe::Known(1_100_000),
        (_, said, _) => said,
    };
    let planned = Planned {
        source: registry::source(registry).into(),
        what: "the edition of today".into(),
        host: host(request),
        licence: request.licence.clone(),
        bytes,
        questions: u64::from(!here),
        stored,
    };
    Ok(Offer { planned, work: Work::List(registry, request.max_bytes) })
}

impl Offer {
    /// Whether all of it is there and still good.
    pub fn is_here(&self) -> bool {
        self.planned.questions == 0
    }

    /// The most that can come over the network, by the limits of the requests, if the server does not say how much it is.
    pub fn at_most(&self) -> u64 {
        match &self.work {
            Work::Events(l) => l.files.iter().map(|f| f.bytes).sum(),
            Work::List(_, most) => *most,
            Work::Files { .. } | Work::Prices => self.planned.bytes.known().copied().unwrap_or(0),
        }
    }

    /// Fetches it, and says in a sentence what came. `told` hears how far it is.
    pub fn take(&self, store: &Store, fetch: &dyn Fetch, told: &dyn Fn(String)) -> Result<String, Failure> {
        match &self.work {
            Work::List(r, _) => Ok(edition(&registry::sync(fetch, *r)?)),
            Work::Files { all, missing } => {
                let mut bytes = 0;
                for r in missing {
                    bytes += fetch.fetch(r)?.provenance.bytes;
                }
                let here = all.iter().map(|r| Ok(store.latest(&r.name())?.map(|s| s.document)));
                let here: Vec<Document> =
                    here.collect::<Result<Option<_>, Failure>>()?.ok_or("it came and is not there")?;
                Ok(format!("{}, {}", look(&self.planned.source, &here)?, size(bytes)))
            }
            Work::Prices => {
                let file = prices::fetch(fetch)?;
                Ok(format!(
                    "{}, {}",
                    look(&self.planned.source, std::slice::from_ref(&file))?,
                    size(file.provenance.bytes)
                ))
            }
            Work::Events(listing) => {
                let mut tell = |done, all| told(format!("{} of {} of events", size(done), size(all)));
                let r = gdelt::sync(store, fetch, listing, &mut tell)?;
                if let Some(why) = r.stopped {
                    return Err(Failure(format!(
                        "it ended early after {} new files: {why}. What is there stays: run it again to go on",
                        r.files
                    )));
                }
                let mut said = format!("{} new files with {} events", r.files, number(r.rows as f64, 12));
                if r.missing > 0 {
                    said.push_str(&format!("; {} files could not be had, so their days are incomplete", r.missing));
                }
                if r.broken > 0 {
                    said.push_str(&format!("; {} rows could not be read", r.broken));
                }
                Ok(said)
            }
        }
    }
}

fn edition(e: &Edition) -> String {
    let day = e.published.known().map_or("without a date".into(), |d| format!("of {}", crate::words::day(*d)));
    format!("the edition {day} with {} entries", number(e.entries as f64, 12))
}

/// What is stored of a source, and since when: read, and not only counted. `None` if there is nothing to compute with, even if
/// a page on the way to it is there.
pub fn stored(store: &Store, source: &str) -> Result<Option<(String, Timestamp)>, Failure> {
    if let Some(r) = Registry::ALL.into_iter().find(|r| registry::source(*r) == source) {
        return Ok(registry::newest(store, r)?.map(|(_, e)| (edition(&e), e.fetched_at)));
    }
    let mut files = store.documents_of(source)?;
    match source {
        // The answer to the question which years there are has the same source.
        figaro::SOURCE => files.retain(|d| !d.provenance.url.contains("/dataflow/")),
        prices::SOURCE => files.retain(prices::is_workbook),
        _ => {}
    }
    let Some(last) = files.iter().map(|d| d.provenance.fetched_at).max() else { return Ok(None) };
    Ok(Some((look(source, &files)?, last)))
}

/// Whether what came is what it should be, and what there is in it. A file that cannot be read shall be noticed now, and not
/// on the day on which it is needed.
fn look(source: &str, files: &[Document]) -> Result<String, Failure> {
    let years = |all: Vec<i16>| match (all.iter().min(), all.iter().max()) {
        (Some(a), Some(b)) if a == b => Ok(format!("the year {a}")),
        (Some(a), Some(b)) => Ok(format!("the years {a} to {b}")),
        _ => Err(Failure("it came, but there is no year in it".into())),
    };
    let first = files.first().ok_or("nothing came")?;
    match source {
        // One file for some years, and the next one for later ones.
        figaro::SOURCE => {
            let each: Result<Vec<String>, Failure> = files.iter().map(|d| years(figaro::years(d)?)).collect();
            Ok(and(&each?))
        }
        baci::SOURCE => years(baci::years(first)?),
        protee::SOURCE => Elasticities::read(first).map(|_| "it can be read".into()),
        rates::SOURCE => Rates::read(first).map(|_| "it can be read".into()),
        prices::SOURCE => {
            let last = Prices::read(first)?.all.iter().filter_map(|p| p.months.last().map(|m| m.0)).max();
            last.map(|m| format!("prices until {}", crate::words::month(m))).ok_or("it came, but has no prices".into())
        }
        _ => Ok(count(files.len(), "document")),
    }
}

#[cfg(test)]
mod tests {
    use dragonfly_core::world::World;
    use dragonfly_sense::made_up;

    use super::*;

    fn wish(sources: &[&str]) -> Wish {
        Wish {
            sources: sources.iter().map(|s| s.to_string()).collect(),
            days: 40,
            until: Some(made_up::LAST_DAY),
            year: None,
        }
    }

    fn all(store: &Store, fetch: &dyn Fetch, size_of: &SizeOf, sources: &[&str]) -> Vec<Offer> {
        offers(store, fetch, size_of, &wish(sources)).unwrap().into_iter().map(|(_, o)| o.unwrap()).collect()
    }

    #[test]
    fn it_says_everything_before_it_fetches_and_nothing_twice() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(&d.path().join("data")).unwrap();
        let world = World::new(&store).and(made_up::world(d.path()).unwrap());
        let size_of = |_: &Request| Maybe::Known(1000);
        let first = all(&store, &world, &size_of, &[]);
        let names: Vec<&str> = first.iter().map(|o| o.planned.source.as_str()).collect();
        let usual: Vec<&str> = SOURCES.iter().filter(|s| s.usual).map(|s| s.name).collect();
        assert_eq!(names, usual);
        for o in &first {
            assert!(!o.is_here() && !o.planned.licence.is_empty() && !o.planned.host.is_empty(), "{:?}", o.planned);
            assert!(o.planned.bytes.known().is_some_and(|b| *b > 0) && o.at_most() > 0);
        }
        assert!(gdelt::last_day(&store, Stream::English).unwrap().is_none(), "nothing has come yet");
        let take = |name: &str| all(&store, &world, &size_of, &[name])[0].take(&store, &world, &|_| {}).unwrap();
        // 40 days of 96 files, but half of them are missing on one day.
        let said = take("gdelt");
        assert!(said.starts_with(&format!("{} new files with ", 40 * 96 - 48)), "{said}");
        let said = take("ofac_sdn");
        assert!(said.starts_with("the edition of ") && said.ends_with(" entries"), "{said}");
        let again = all(&store, &world, &size_of, &["gdelt", "protee"]);
        assert!(again[0].is_here() && !again[1].is_here());
        take("protee");
        // The made-up world was fetched on a day of its own, and this file never changes.
        let here = || all(&store, &world, &size_of, &["protee"])[0].is_here();
        assert!(here());
        // But it can be damaged on the disk. `dragonfly doctor` sends whoever finds that here.
        let file = store.latest(&protee::request().name()).unwrap().unwrap().document;
        let whole = file.bytes(1 << 20).unwrap();
        let mut other = whole.clone();
        other[whole.len() / 2] ^= 1;
        for damaged in [&other[..], &whole[..whole.len() / 2]] {
            std::fs::remove_file(&file.path).unwrap();
            std::fs::write(&file.path, damaged).unwrap();
            assert!(!here(), "it is offered again");
        }
        take("protee");
        assert!(here() && file.check().is_ok());
    }

    #[test]
    fn a_source_that_does_not_answer_does_not_stop_the_others() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        // It has no news and no lists.
        let world = World::new(&store);
        let some = offers(&store, &world, &|_| Maybe::unknown("nobody knows"), &wish(&["gdelt", "protee"])).unwrap();
        assert!(some[0].1.is_err());
        assert!(some[1].1.as_ref().unwrap().at_most() > 100_000);
    }

    #[test]
    fn the_terms_of_every_source_are_in_the_documents() {
        let page = include_str!("../../../docs/sources.md");
        for s in &SOURCES {
            assert!(page.contains(&format!("`{}`", s.name)), "docs/sources.md says nothing about {}", s.name);
        }
        // What does not come with sync.
        for name in
            ["Federal Register", "EUR-Lex", "OECD", "UN Comtrade", "Comext", "Global Trade Alert", "import series"]
        {
            assert!(page.contains(name), "docs/sources.md says nothing about {name}");
        }
    }

    #[test]
    fn wrong_wishes() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let world = World::new(&store);
        let no = |w: &Wish| offers(&store, &world, &|_| Maybe::Known(1), w).err().unwrap().0;
        assert!(no(&wish(&["gdelt", "bloomberg"])).contains("there is no source \"bloomberg\". There are gdelt"));
        assert!(no(&Wish { days: 10, ..wish(&["gdelt"]) }).contains("22 to 97"));
        let figaro =
            offers(&store, &world, &|_| Maybe::Known(1), &Wish { year: Some(2005), ..wish(&["figaro"]) }).unwrap();
        assert!(figaro[0].1.as_ref().err().unwrap().0.contains("2010"));
    }
}
