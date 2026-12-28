//! `dragonfly sync`: gets the sources that are too large to be fetched without a word.
//!
//! First it says what would come, from whom, how much of it and under which licence. Nothing is fetched before somebody has
//! said yes. What is there already is not fetched again, and what was broken off goes on where it stopped.

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{Date, Failure, Fetch, Maybe, Planned, Request, Store, now};
use dragonfly_model::{baci, figaro, protee};
use dragonfly_sense::gdelt::{self, Listing, Stream};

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

pub const SOURCES: [Source; 5] = [
    Source { name: "gdelt", about: "events in news articles in English, for tension between countries", usual: true },
    Source { name: "gdelt_translated", about: "the same from articles in 65 other languages", usual: false },
    Source { name: "figaro", about: "Eurostat's input-output tables, for the spread of a loss", usual: true },
    Source { name: "baci", about: "who sold which goods to whom in a year, from CEPII", usual: true },
    Source { name: "protee", about: "how strongly trade reacts to duties, from CEPII", usual: true },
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
    /// The year of the input-output table.
    pub year: i16,
}

/// How the size of a document is found out before it is fetched.
pub type SizeOf<'s> = dyn Fn(&Request) -> Maybe<u64> + 's;

enum Work {
    Events(Box<Listing>),
    /// They are only kept: whoever needs them reads them from the store.
    Documents(Vec<Request>),
}

/// One source, ready to be fetched.
pub struct Offer {
    pub planned: Planned,
    work: Work,
}

/// The most and the fewest days of events that make sense.
pub const DAYS: (u16, u16) = (22, 97);

/// Finds out what there is to fetch. Only lists and sizes are asked for.
pub fn offers(store: &Store, fetch: &dyn Fetch, size_of: &SizeOf, wish: &Wish) -> Result<Vec<Offer>, Failure> {
    if let Some(no) = wish.sources.iter().find(|s| !SOURCES.iter().any(|k| k.name == **s)) {
        let names: Vec<String> = SOURCES.iter().map(|s| s.name.into()).collect();
        return Err(Failure(format!("there is no source {:?}. There are {}", crate::text::line(no, 60), and(&names))));
    }
    let wanted = |s: &Source| if wish.sources.is_empty() { s.usual } else { wish.sources.iter().any(|w| w == s.name) };
    SOURCES.iter().filter(|s| wanted(s)).map(|s| offer(store, fetch, size_of, wish, s)).collect()
}

fn offer(store: &Store, fetch: &dyn Fetch, size_of: &SizeOf, wish: &Wish, s: &Source) -> Result<Offer, Failure> {
    match s.name {
        "gdelt" => events(store, fetch, Stream::English, wish),
        "gdelt_translated" => events(store, fetch, Stream::Translated, wish),
        "figaro" => {
            let years = format!("input-output tables between 50 economies with 64 industries each, with {}", wish.year);
            documents(store, size_of, s.name, &years, figaro::LICENCE, figaro::requests(wish.year, figaro::Way::Whole)?)
        }
        "baci" => documents(
            store,
            size_of,
            s.name,
            "yearly trade between all countries in 5,000 goods, the years from 2022 on",
            baci::LICENCE,
            vec![baci::request()],
        ),
        _ => documents(
            store,
            size_of,
            s.name,
            "trade elasticities of 5,000 goods",
            protee::LICENCE,
            vec![protee::request()],
        ),
    }
}

fn events(store: &Store, fetch: &dyn Fetch, stream: Stream, wish: &Wish) -> Result<Offer, Failure> {
    let (low, high) = DAYS;
    if !(low..=high).contains(&wish.days) {
        return Err(Failure(format!(
            "{} days of events: it has to be {low} to {high}. A day is compared with at least 14 days before it, and spikes are \
             looked for in the week before",
            wish.days
        )));
    }
    let yesterday = dragonfly_core::day(now()).checked_sub(1.day()).map_err(|e| Failure(e.to_string()))?;
    let last = wish.until.unwrap_or(yesterday);
    let first = last.checked_sub(i64::from(wish.days - 1).days()).map_err(|e| Failure(e.to_string()))?;
    let listing = gdelt::list(fetch, stream, first, last)?;
    let planned = gdelt::plan(store, &listing)?;
    Ok(Offer { planned, work: Work::Events(Box::new(listing)) })
}

fn documents(
    store: &Store,
    size_of: &SizeOf,
    source: &str,
    what: &str,
    licence: &str,
    requests: Vec<Request>,
) -> Result<Offer, Failure> {
    let (mut bytes, mut questions, mut stored) = (Maybe::Known(0), 0, None);
    for r in &requests {
        let there = store.latest(&r.name())?;
        stored = stored.max(there.as_ref().map(|s| s.checked_at));
        let age = there.map(|s| u64::try_from(now().as_second() - s.checked_at.as_second()).unwrap_or(0));
        if age.is_some_and(|a| a < r.fresh_for.as_secs()) {
            continue;
        }
        questions += 1;
        bytes = match (bytes, size_of(r)) {
            (Maybe::Known(a), Maybe::Known(b)) => Maybe::Known(a + b),
            (Maybe::Unknown(why), _) | (_, Maybe::Unknown(why)) => Maybe::Unknown(why),
        };
    }
    let host = requests.first().and_then(|r| r.url.split('/').nth(2)).unwrap_or_default().to_string();
    let planned =
        Planned { source: source.into(), what: what.into(), host, licence: licence.into(), bytes, questions, stored };
    Ok(Offer { planned, work: Work::Documents(requests) })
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
            Work::Documents(r) => r.iter().map(|r| r.max_bytes).sum(),
        }
    }

    /// Fetches it, and says in a sentence what came. `told` hears how far it is.
    pub fn take(&self, store: &Store, fetch: &dyn Fetch, told: &dyn Fn(String)) -> Result<String, Failure> {
        match &self.work {
            Work::Documents(requests) => {
                let mut bytes = 0;
                for (i, r) in requests.iter().enumerate() {
                    if requests.len() > 1 {
                        told(format!("{} of {} documents", i + 1, requests.len()));
                    }
                    bytes += fetch.fetch(r)?.provenance.bytes;
                }
                Ok(format!("{}, {}", count(requests.len(), "document"), size(bytes)))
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
            year: 2023,
        }
    }

    #[test]
    fn it_says_everything_before_it_fetches_and_nothing_twice() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(&d.path().join("data")).unwrap();
        let world = World::new(&store).and(made_up::world(d.path()).unwrap());
        let asked = std::cell::Cell::new(0);
        let size_of = |_: &Request| {
            asked.set(asked.get() + 1);
            Maybe::Known(1000)
        };
        let all = offers(&store, &world, &size_of, &wish(&[])).unwrap();
        let names: Vec<&str> = all.iter().map(|o| o.planned.source.as_str()).collect();
        assert_eq!(names, ["gdelt", "figaro", "baci", "protee"], "the usual ones");
        for o in &all {
            assert!(!o.is_here() && !o.planned.licence.is_empty() && !o.planned.host.is_empty(), "{:?}", o.planned);
            assert!(o.planned.bytes.known().is_some_and(|b| *b > 0) && o.at_most() > 0);
        }
        assert!(gdelt::last_day(&store, Stream::English).unwrap().is_none(), "nothing has come yet");
        let events = offers(&store, &world, &size_of, &wish(&["gdelt"])).unwrap().remove(0);
        let said = events.take(&store, &world, &|_| {}).unwrap();
        // 40 days of 96 files, but half of them are missing on one day.
        assert!(said.starts_with(&format!("{} new files with ", 40 * 96 - 48)), "{said}");
        let again = offers(&store, &world, &size_of, &wish(&["gdelt", "protee"])).unwrap();
        assert!(again[0].is_here() && !again[1].is_here());
        again[1].take(&store, &world, &|_| {}).unwrap();
        // The made-up world was fetched on a day of its own, and this file never changes.
        assert!(offers(&store, &world, &size_of, &wish(&["protee"])).unwrap()[0].is_here());
    }

    #[test]
    fn wrong_wishes() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open(d.path()).unwrap();
        let world = World::new(&store);
        let no = |w: &Wish| offers(&store, &world, &|_| Maybe::Known(1), w).err().unwrap().0;
        assert!(no(&wish(&["gdelt", "bloomberg"])).contains("there is no source \"bloomberg\". There are gdelt"));
        assert!(no(&Wish { days: 10, ..wish(&["gdelt"]) }).contains("22 to 97"));
        assert!(no(&Wish { year: 2005, ..wish(&["figaro"]) }).contains("2010"));
    }
}
