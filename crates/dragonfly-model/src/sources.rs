//! How what stage 2 needs from outside gets from the store into the model.
//!
//! Everything that is computed comes from the stored documents alone. A solved table is kept beside them, because it takes
//! seconds to solve; without that file the result is the same.

use std::fs::{self, File};
use std::io::BufWriter;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use dragonfly_core::{ContentHash, Document, Failure, Fetch, Provenance, Request, Store, Timestamp, now};

use crate::baci::{self, Trade};
use crate::market::{self, Markets};
use crate::prices::{self, Prices};
use crate::protee::{self, Elasticities};
use crate::rates::{self, Rates};
use crate::table::Solved;
use crate::{dense, figaro, icio};

/// Whose input-output table is used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// Eurostat's, which anybody can fetch.
    #[default]
    Figaro,
    /// The OECD's, from a file that the user has downloaded.
    Icio,
}

/// Which table to compute with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Choice {
    pub table: Kind,
    /// The last one that is there, if nothing is said.
    pub year: Option<i16>,
}

/// The questions for the tables of the years around `year`, for whoever fetches them.
///
/// They are some 75 MB, and Eurostat changes them once or twice a year. When it did so last stands in a few kilobytes: these
/// are asked for first, and if the stored tables are younger, they do not have to come again.
pub fn table_requests(store: &Store, fetch: &dyn Fetch, year: i16) -> Result<Vec<Request>, Failure> {
    let mut out = figaro::requests(year, figaro::Way::Whole)?;
    let Ok(answer) = fetch.fetch(&figaro::release_request(year)?) else {
        // Then the age of the stored tables decides.
        return Ok(out);
    };
    let Ok(changed) = answer.text(1 << 20).map_err(Failure::from).and_then(|t| figaro::release(&t)?.changed()) else {
        return Ok(out);
    };
    for r in &mut out {
        if let Some(s) = store.latest(&r.name())? {
            r.fresh_for = if s.document.provenance.fetched_at > changed { Duration::MAX } else { Duration::ZERO };
        }
    }
    Ok(out)
}

/// Copies a file of the user into the store, if `check` has nothing against it.
fn import(
    store: &Store,
    path: &Path,
    (source, licence): (&str, &str),
    url: impl Fn(&str) -> String,
    check: impl Fn(&Document) -> Result<(), Failure>,
) -> Result<Document, Failure> {
    let say = |e: std::io::Error| Failure(format!("{}: {e}", path.display()));
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("the file has no name that can be read")?;
    let mut to = tempfile::NamedTempFile::new_in(store.partial()).map_err(say)?;
    std::io::copy(&mut File::open(path).map_err(say)?, &mut to).map_err(say)?;
    let (sha256, bytes) = ContentHash::of_reader(File::open(to.path()).map_err(say)?).map_err(say)?;
    let provenance = Provenance {
        source: source.into(),
        // The folder in which it was is nobody's business.
        url: url(name),
        fetched_at: now(),
        last_modified: None,
        sha256,
        bytes,
        licence: licence.into(),
    };
    check(&Document { provenance: provenance.clone(), path: to.path().to_path_buf(), total: None })?;
    let (_, path) = to.keep().map_err(|e| say(e.error))?;
    store.keep(&path, &provenance, None, None)
}

/// Takes a table of the OECD into the store, from a file that the user has downloaded: a CSV file with the year in its name,
/// or the archive with several of them.
pub fn import_icio(store: &Store, path: &Path) -> Result<Document, Failure> {
    import(
        store,
        path,
        (icio::SOURCE, icio::LICENCE),
        |name| format!("{}#{name}", icio::PAGE),
        |file| {
            if icio::years(file)?.is_empty() {
                return Err("the file has no table with a year in its name, such as 2022_SML.csv: keep the names that the OECD \
                        gives"
                .into());
            }
            Ok(())
        },
    )
}

/// Takes a file with series of one's own into the store, to be looked at beside the model: see [`market::own`]. A file with
/// the same name takes the place of the one before.
pub fn import_series(store: &Store, path: &Path) -> Result<Document, Failure> {
    let licence = "Your own file: whether it may be passed on is for you to know";
    import(store, path, (market::OWN, licence), |name| format!("file:{name}"), |file| market::own(file).map(drop))
}

/// The stored documents of the chosen table, and the year that is taken from them.
fn table_documents(store: &Store, choice: &Choice) -> Result<(Vec<Document>, i16), Failure> {
    match choice.table {
        Kind::Figaro => {
            let of = choice.year.unwrap_or(figaro::NEWEST);
            let there = |way| -> Result<Vec<Document>, Failure> {
                let all = figaro::requests(of, way)?;
                let found: Vec<Option<Document>> = all
                    .iter()
                    .map(|r| Ok(store.latest(&r.name())?.map(|s| s.document)))
                    .collect::<Result<_, Failure>>()?;
                Ok(found.into_iter().collect::<Option<_>>().unwrap_or_default())
            };
            let whole = there(figaro::Way::Whole)?;
            let missing = |what: String| Failure(format!("{what} is not stored here: fetch it with dragonfly sync"));
            if let Some(file) = whole.first() {
                let years = figaro::years(file)?;
                let year = choice.year.or(years.last().copied()).filter(|y| years.contains(y));
                return Ok((whole, year.ok_or_else(|| missing(format!("the FIGARO table of {of}")))?));
            }
            match choice.year.map(|y| Ok::<_, Failure>((there(figaro::Way::Slices)?, y))).transpose()? {
                Some((slices, year)) if !slices.is_empty() => Ok((slices, year)),
                _ => Err(missing("Eurostat's FIGARO table".into())),
            }
        }
        Kind::Icio => {
            let mut best: Option<(i16, Timestamp, Document)> = None;
            for d in store.documents_of(icio::SOURCE)? {
                let at = d.provenance.fetched_at;
                for year in icio::years(&d)? {
                    let wanted = choice.year.is_none_or(|y| y == year);
                    if wanted && best.as_ref().is_none_or(|b| (year, at) > (b.0, b.1)) {
                        best = Some((year, at, d.clone()));
                    }
                }
            }
            let (year, _, file) = best.ok_or_else(|| {
                let which = choice.year.map_or(String::new(), |y| format!(" for {y}"));
                Failure(format!(
                    "no table of the OECD{which} is stored here. Its page refuses automatic readers, so download the file by hand \
                     from {} and give it to Dragonfly",
                    icio::PAGE
                ))
            })?;
            Ok((vec![file], year))
        }
    }
}

/// Goes up when the readers make something else of the same file, so that no old table is taken for a new one.
const MAKE: u32 = 1;
/// A table with its inverse has some 180 MB.
const KEPT: usize = 4;

/// The chosen table with its inverse, from the file in which it was kept or from the documents. Every check is made again
/// in both cases.
pub fn table(store: &Store, choice: &Choice) -> Result<Solved, Failure> {
    let (documents, year) = table_documents(store, choice)?;
    let mut key = format!("dragonfly {MAKE} {:?} {year}", choice.table);
    documents.iter().for_each(|d| key.push_str(&format!(" {}", d.provenance.sha256)));
    let folder = store.root().join("solved");
    let path = folder.join(format!("{}.table", ContentHash::of(key.as_bytes())));
    if path.is_file()
        && let Ok(mut solved) = Solved::open(&path)
    {
        // The same content may have been fetched again since.
        solved.table.sources = documents.into_iter().map(|d| d.provenance).collect();
        return Ok(solved);
    }
    let table = match choice.table {
        Kind::Figaro => figaro::read(&documents, year)?,
        Kind::Icio => icio::read(documents.first().ok_or("there is no table")?, year)?,
    };
    let solved = table.solve(dense::threads())?;
    // If the disk is full, the next run solves it again: the result does not hang on this file.
    let _ = keep(store, &solved, &folder, &path);
    Ok(solved)
}

fn keep(store: &Store, solved: &Solved, folder: &Path, path: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let mut to = tempfile::NamedTempFile::new_in(store.partial())?;
    solved.write(BufWriter::new(&mut to))?;
    to.as_file().sync_all()?;
    to.persist(path).map_err(|e| e.error)?;
    // The oldest go.
    let mut all: Vec<(std::time::SystemTime, PathBuf)> =
        fs::read_dir(folder)?.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    all.sort();
    let old = all.len().saturating_sub(KEPT);
    all.iter().take(old).try_for_each(|(_, p)| fs::remove_file(p))
}

fn stored(store: &Store, request: &Request) -> Result<Option<Document>, Failure> {
    Ok(store.latest(&request.name())?.map(|s| s.document))
}

/// The trade data of the year that is nearest to the one of the table.
pub fn trade(store: &Store, year: i16) -> Result<Trade<'_>, Failure> {
    let file = stored(store, &baci::request())?
        .ok_or("the trade data of CEPII's BACI are not stored here: fetch them with dragonfly sync")?;
    let years = baci::years(&file)?;
    let nearest = years.into_iter().min_by_key(|y| ((y - year).abs(), std::cmp::Reverse(*y)));
    let nearest = nearest.ok_or("the archive of BACI has no year")?;
    Trade::open(store.tables()?, &file, nearest)
}

pub fn elasticities(store: &Store) -> Result<Option<Elasticities>, Failure> {
    stored(store, &protee::request())?.map(|d| Elasticities::read(&d)).transpose()
}

/// Everything about markets that is stored. A file that cannot be read any more is no reason to have no report.
pub fn markets(store: &Store) -> Result<Markets, Failure> {
    let rates = stored(store, &rates::request())?.map(|d| Rates::read(&d)).transpose()?;
    let books = store.documents_of(prices::SOURCE)?.into_iter().filter(prices::is_workbook);
    let prices = books.max_by_key(|d| d.provenance.fetched_at).map(|d| Prices::read(&d)).transpose()?;
    let mut own = Vec::new();
    for d in store.documents_of(market::OWN)? {
        own.push((market::own(&d)?, d.provenance));
    }
    Ok(Markets { rates, prices, own })
}
