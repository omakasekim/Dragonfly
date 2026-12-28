//! Tries the detector of tension on real days. `docs/tension-trial/README.md` says what for, and what came out.
//!
//! ```text
//! tension_trial fetch STORE FIRST LAST [FOLDER]    the events of these days into a store of their own; files that lie in
//!                                                  FOLDER/YYYYMMDD/ already are taken from there
//! tension_trial judge STORE NAME FIRST LAST EVENTS OUT
//!                                                  judges the days from the 21st on and writes three tables into OUT
//! tension_trial count STORE DAY A B                how many different articles there are, in all and between two
//! tension_trial keep STORE OUT                     what is needed to count anew in another way, as Parquet files
//! ```

use std::collections::{BTreeMap, HashMap, HashSet};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::time::Instant;

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{Channel, Date, Document, Failure, Fetch, FetchError, Folder, Request, Store, Web};
use dragonfly_sense::gdelt::{self, Stream};
use dragonfly_sense::tension::{self, Count, FEW, Party, Score, THRESHOLD, TensionQuery, WINDOW};

type Any<T> = Result<T, Box<dyn Error>>;

/// The trial was written for these.
const _: () = assert!(FEW == 10 && WINDOW == 30);

const STREAM: Stream = Stream::English;
/// The first days of a window only say what is usual.
const RUN_UP: i32 = 20;
const PAIRS: usize = 50;

/// Files that are on the disk already, and the network for all others.
struct Both<'s> {
    web: Web<'s>,
    folder: Option<PathBuf>,
}

impl Fetch for Both<'_> {
    fn fetch(&self, r: &Request) -> Result<Document, FetchError> {
        let name = r.url.rsplit('/').next().unwrap_or_default();
        if let Some(path) =
            self.folder.as_ref().and_then(|f| Some(f.join(name.get(..8)?).join(name))).filter(|p| p.is_file())
        {
            return Folder::new().with(&r.url, path, dragonfly_core::now()).fetch(r);
        }
        self.web.fetch(r)
    }
}

fn fetch(store: &Store, first: Date, last: Date, folder: Option<PathBuf>) -> Any<()> {
    let both = Both { web: Web::new(store), folder };
    let listing = gdelt::list(&both, STREAM, first, last)?;
    let plan = gdelt::plan(store, &listing)?;
    println!("{} files, {:?} bytes, {} lines of the list are broken", plan.questions, plan.bytes, listing.broken);
    let begin = Instant::now();
    let mut said = 0;
    let report = gdelt::sync(store, &both, &listing, &mut |done, all| {
        if done * 20 / all.max(1) > said {
            said = done * 20 / all.max(1);
            println!("{}% after {} s", said * 5, begin.elapsed().as_secs());
        }
    })?;
    println!("{report:#?}");
    for d in gdelt::days(store, STREAM, first, last)? {
        println!(
            "{} listed {} loaded {} articles {} {}",
            d.day,
            d.listed,
            d.loaded,
            d.articles,
            d.problem().unwrap_or_default()
        );
    }
    Ok(())
}

fn days(first: Date, last: Date) -> impl Iterator<Item = Date> {
    first.series(1.day()).take_while(move |d| *d <= last)
}

fn cell(v: &dragonfly_core::Maybe<f64>) -> String {
    v.known().map_or("unknown".into(), |v| format!("{v:.2}"))
}

fn verdict(s: &Score) -> String {
    s.verdict.known().map_or("unknown".into(), |v| serde_json::to_string(v).expect("a word").replace('"', ""))
}

/// What happened, written down before anything was computed.
struct Expected {
    first: Date,
    last: Date,
    a: Party,
    b: Party,
    channel: Channel,
    alarm: bool,
    what: String,
}

fn expected(path: &Path, window: &str) -> Any<Vec<Expected>> {
    let mut out = Vec::new();
    for r in csv::Reader::from_path(path)?.records() {
        let r = r?;
        if &r[0] == window {
            let channel = Channel::ALL.into_iter().find(|c| c.as_str() == &r[5]).ok_or("no channel")?;
            let (a, b) = (r[3].parse()?, r[4].parse()?);
            out.push(Expected {
                first: r[1].parse()?,
                last: r[2].parse()?,
                a,
                b,
                channel,
                alarm: &r[6] == "alarm",
                what: r[7].into(),
            });
        }
    }
    Ok(out)
}

fn judge(store: &Store, name: &str, first: Date, last: Date, list: &Path, out: &Path) -> Any<()> {
    let expected = expected(list, name)?;
    let whole: BTreeMap<Date, u32> = gdelt::days(store, STREAM, first, last)?
        .into_iter()
        .filter(|d| d.problem().is_none())
        .map(|d| (d.day, d.articles))
        .collect();
    let judged: Vec<Date> = days(first.saturating_add(RUN_UP.days()), last).filter(|d| whole.contains_key(d)).collect();

    let mut events = csv::Writer::from_path(out.join(format!("{name}-events.csv")))?;
    events.write_record([
        "what",
        "country_a",
        "country_b",
        "channel",
        "expected",
        "day",
        "articles",
        "z_count",
        "z_share",
        "verdict",
        "any_event_articles",
        "any_event_z_share",
        "any_event_verdict",
    ])?;
    let (mut hits, mut alarms_wanted, mut quiet, mut quiet_wanted) = (0, 0, 0, 0);
    for e in &expected {
        let mut heard = false;
        for day in days(e.first, e.last) {
            let q = TensionQuery { day: Some(day), stream: STREAM, ..TensionQuery::new(e.a, e.b) };
            let t = tension::query_bilateral_tension(store, &q)?;
            let c = t.channels.iter().find(|c| c.channel == e.channel).ok_or("no channel")?;
            heard |= c.score.verdict.known().is_some_and(|v| v.is_alarm());
            events.write_record([
                e.what.as_str(),
                &e.a.to_string(),
                &e.b.to_string(),
                e.channel.as_str(),
                if e.alarm { "alarm" } else { "quiet" },
                &day.to_string(),
                &c.score.articles.to_string(),
                &cell(&c.score.z_count),
                &cell(&c.score.z_share),
                &verdict(&c.score),
                &t.any_event.articles.to_string(),
                &cell(&t.any_event.z_share),
                &verdict(&t.any_event),
            ])?;
        }
        if e.alarm {
            alarms_wanted += 1;
            hits += usize::from(heard);
        } else {
            quiet_wanted += 1;
            quiet += usize::from(!heard);
        }
        println!(
            "{} {} {} {} {}: {}",
            e.first,
            e.a,
            e.b,
            e.channel.as_str(),
            if e.alarm { "alarm" } else { "quiet" },
            if heard { "alarm" } else { "nothing" }
        );
    }
    events.flush()?;

    // The pairs that are named together most before the first judged day.
    type Seen = HashMap<(Party, Party), HashSet<(Date, u64)>>;
    let mut usual: Seen = HashMap::new();
    let mut by: HashMap<(Party, Party, Channel, Date), HashSet<u64>> = HashMap::new();
    gdelt::each_between_two(store, STREAM, first, last, |e| {
        let (Some(a), Some(b)) = (Party::from_cameo(e.one), Party::from_cameo(e.two)) else { return };
        let (a, b) = (a.min(b), a.max(b));
        if e.day < first.saturating_add(RUN_UP.days()) {
            usual.entry((a, b)).or_default().insert((e.day, e.article));
        }
        if let Some(c) = dragonfly_sense::cameo::channel(e.code) {
            by.entry((a, b, c, e.day)).or_default().insert(e.article);
        }
    })?;
    let mut pairs: Vec<_> = usual.iter().map(|(p, s)| (std::cmp::Reverse(s.len()), *p)).collect();
    pairs.sort();
    pairs.truncate(PAIRS);
    println!(
        "the pairs: {}",
        pairs.iter().map(|(n, (a, b))| format!("{a}-{b} {}", n.0)).collect::<Vec<_>>().join(", ")
    );

    type Rule = fn(&Score) -> bool;
    let rules: [(&str, Rule); 4] = [
        ("number only", |s| s.z_count.known().is_some_and(|z| *z > THRESHOLD)),
        ("share only", |s| s.z_share.known().is_some_and(|z| *z > THRESHOLD)),
        ("both", |s| {
            s.z_count.known().is_some_and(|z| *z > THRESHOLD) && s.z_share.known().is_some_and(|z| *z > THRESHOLD)
        }),
        ("both and ten articles", |s| s.verdict.known().is_some_and(|v| v.is_alarm())),
    ];
    let mut found = csv::Writer::from_path(out.join(format!("{name}-alarms.csv")))?;
    found.write_record([
        "day",
        "country_a",
        "country_b",
        "channel",
        "articles",
        "usual_articles",
        "z_count",
        "z_share",
        "verdict",
        "listed_before",
        "most_told",
    ])?;
    let mut rates = csv::Writer::from_path(out.join(format!("{name}-rates.csv")))?;
    rates.write_record(["channel", "rule", "pairs_and_days", "alarms", "percent"])?;
    for channel in Channel::ALL {
        let (mut n, mut raised) = (0u32, [0u32; 4]);
        for day in &judged {
            // The detector of the program has to find the same as this count.
            let theirs: HashSet<(Party, Party)> = tension::alarms(store, STREAM, Some(*day), WINDOW)?
                .into_iter()
                .filter(|a| a.channel == channel)
                .map(|a| (a.country_a, a.country_b))
                .collect();
            for (_, (a, b)) in &pairs {
                let count = |d: Date| Count {
                    articles: by.get(&(*a, *b, channel, d)).map_or(0, |s| s.len() as u32),
                    of: whole[&d],
                };
                let from = day.saturating_sub(i32::from(WINDOW).days());
                let before: Vec<Count> = whole.range(from..*day).map(|(d, _)| count(*d)).collect();
                let s = tension::score(&before, count(*day), WINDOW);
                n += 1;
                for (r, (_, rule)) in raised.iter_mut().zip(&rules) {
                    *r += u32::from(rule(&s));
                }
                if rules[3].1(&s) != theirs.contains(&(*a, *b)) {
                    return Err(format!("{day} {a} {b} {}: two ways to count, two results", channel.as_str()).into());
                }
                if rules[3].1(&s) {
                    let listed = expected.iter().any(|e| {
                        e.alarm
                            && e.channel == channel
                            && (e.a.min(e.b), e.a.max(e.b)) == (*a, *b)
                            && (e.first..=e.last).contains(day)
                    });
                    let q = TensionQuery { day: Some(*day), stream: STREAM, ..TensionQuery::new(*a, *b) };
                    let t = tension::query_bilateral_tension(store, &q)?;
                    let top = t.channels.iter().find(|c| c.channel == channel).and_then(|c| c.top_events.first());
                    found.write_record([
                        day.to_string().as_str(),
                        &a.to_string(),
                        &b.to_string(),
                        channel.as_str(),
                        &s.articles.to_string(),
                        &cell(&s.usual_articles),
                        &cell(&s.z_count),
                        &cell(&s.z_share),
                        &verdict(&s),
                        if listed { "yes" } else { "no" },
                        top.map_or("", |e| &e.url),
                    ])?;
                }
            }
        }
        for ((rule, _), r) in rules.iter().zip(raised) {
            let percent = format!("{:.2}", 100.0 * f64::from(r) / f64::from(n.max(1)));
            println!("{} | {rule}: {r} of {n} pairs and days ({percent} %)", channel.as_str());
            rates.write_record([channel.as_str(), rule, &n.to_string(), &r.to_string(), &percent])?;
        }
    }
    found.flush()?;
    rates.flush()?;
    println!(
        "{name}: {hits} of {alarms_wanted} events with an alarm, {quiet} of {quiet_wanted} quiet ones without, {} judged days",
        judged.len()
    );
    Ok(())
}

fn count(store: &Store, day: Date, a: Party, b: Party) -> Any<()> {
    let all = gdelt::days(store, STREAM, day, day)?.first().map_or(0, |d| d.articles);
    let mut by: BTreeMap<&str, HashSet<u64>> = BTreeMap::new();
    gdelt::each_between_two(store, STREAM, day, day, |e| {
        let two = (Party::from_cameo(e.one), Party::from_cameo(e.two));
        if two == (Some(a), Some(b)) || two == (Some(b), Some(a)) {
            by.entry(dragonfly_sense::cameo::channel(e.code).map_or("none", Channel::as_str))
                .or_default()
                .insert(e.article);
        }
    })?;
    println!("{day} articles {all} {a}-{b} {:?}", by.iter().map(|(c, s)| (*c, s.len())).collect::<Vec<_>>());
    Ok(())
}

fn keep(store: &Store, out: &Path) -> Any<()> {
    std::fs::create_dir_all(out)?;
    let c = store.tables()?;
    let path = |name: &str| format!("'{}'", out.join(name).display().to_string().replace('\'', "''"));
    for (name, sql) in [
        (
            "events.parquet",
            r#"select stream, day, "SQLDATE" as happened, "Actor1CountryCode" as one, "Actor2CountryCode" as two, "Actor1Code" as actor1,
               "Actor2Code" as actor2, "IsRootEvent" as root, "EventCode" as code, "GoldsteinScale" as goldstein, "NumMentions" as mentions,
               "NumSources" as sources, "NumArticles" as articles, "AvgTone" as tone, article, "GLOBALEVENTID" as id, "SOURCEURL" as url
               from sense_gdelt_event order by stream, day, id"#,
        ),
        (
            "days.parquet",
            "select d.*, (select count(distinct article) from sense_gdelt_article a where a.stream = d.stream and a.day = d.day) as articles from sense_gdelt_day d order by stream, day",
        ),
        ("files.parquet", "select * from sense_gdelt_file order by stream, stamp"),
        ("flaws.parquet", "select * from sense_gdelt_flaw order by stream, stamp, line"),
    ] {
        c.execute_batch(&format!("copy ({sql}) to {} (format parquet, compression zstd)", path(name)))?;
        // The store will be deleted after this, so look whether the file says the same.
        let differ =
            format!("(from ({sql}) except all from {f}) union all (from {f} except all from ({sql}))", f = path(name));
        let differ: i64 = c.query_row(&format!("select count(*) from ({differ})"), [], |r| r.get(0))?;
        let rows: i64 = c.query_row(&format!("select count(*) from {}", path(name)), [], |r| r.get(0))?;
        if differ != 0 {
            return Err(format!("{name}: {differ} rows are not those of the store").into());
        }
        println!("{name}: {rows} rows, {} bytes, the same as in the store", std::fs::metadata(out.join(name))?.len());
    }
    Ok(())
}

fn main() -> Any<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let open = |p: &str| -> Result<Store, Failure> { Store::open(Path::new(p)) };
    match args[..] {
        ["fetch", store, first, last] => fetch(&open(store)?, first.parse()?, last.parse()?, None),
        ["fetch", store, first, last, folder] => {
            fetch(&open(store)?, first.parse()?, last.parse()?, Some(folder.into()))
        }
        ["judge", store, name, first, last, events, out] => {
            judge(&open(store)?, name, first.parse()?, last.parse()?, Path::new(events), Path::new(out))
        }
        ["count", store, day, a, b] => count(&open(store)?, day.parse()?, a.parse()?, b.parse()?),
        ["keep", store, out] => keep(&open(store)?, Path::new(out)),
        _ => Err("fetch STORE FIRST LAST [FOLDER] | judge STORE NAME FIRST LAST EVENTS OUT | count STORE DAY A B | keep STORE OUT".into()),
    }
}
