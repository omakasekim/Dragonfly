//! How much more than usual the news files two countries as opponents: a z-score for each of the four channels.
//!
//! What is counted are different articles in which GDELT's machine has found an event of a channel between the two, in
//! either direction. The day is compared with the days before it, never with itself, and twice: as a number of articles, and
//! as a share of all articles of that day, because GDELT reads more on some days than on others.
//!
//! A spike says that more was written than usual. It proves no measure, and a quiet day proves that nothing at all.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt;
use std::str::FromStr;

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{Channel, Country, Date, Failure, Maybe, Store};
use serde::{Deserialize, Serialize};

use crate::cameo;
use crate::gdelt::{self, Day, PairEvent, Stream};

/// Of the specification: how many days before the judged one say what is usual.
pub const WINDOW: u16 = 30;
/// Of the specification: from here on a deviation is worth a look.
pub const THRESHOLD: f64 = 2.5;
/// With fewer articles than this a high z-score only says that there is usually nothing at all.
pub const FEW: u32 = 10;
/// How many of the last days are looked through for spikes, the judged one included.
const LATELY: i32 = 7;
const TOP: usize = 5;

/// Somebody who can have tension with somebody: a country by its ISO code, or `EU`.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Party {
    Country(Country),
    /// What GDELT's machine calls `EUR`: the institutions of the European Union, and "Europe" in general.
    Europe,
}

impl Party {
    /// The code in the events. `None` if GDELT has none for this country.
    pub fn cameo(self) -> Option<&'static str> {
        match self {
            // The country column of Romanians is empty in the files, and the reader fills it with this.
            Party::Country(c) if c.iso3() == "ROU" => Some("ROU"),
            Party::Country(c) => c.cameo(),
            Party::Europe => Some("EUR"),
        }
    }

    pub fn from_cameo(code: &str) -> Option<Party> {
        if code == "EUR" { Some(Party::Europe) } else { Country::from_cameo(code).map(Party::Country) }
    }

    pub fn name(self) -> &'static str {
        match self {
            Party::Country(c) => c.name(),
            Party::Europe => "the European Union and Europe",
        }
    }
}

impl fmt::Display for Party {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Party::Country(c) => c.fmt(f),
            Party::Europe => f.pad("EU"),
        }
    }
}

impl fmt::Debug for Party {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl FromStr for Party {
    type Err = Failure;
    fn from_str(s: &str) -> Result<Party, Failure> {
        if s == "EU" { Ok(Party::Europe) } else { s.parse().map(Party::Country) }
    }
}

impl Serialize for Party {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Party {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Party, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

impl From<Country> for Party {
    fn from(c: Country) -> Party {
        Party::Country(c)
    }
}

/// The input of the tool `query_bilateral_tension`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TensionQuery {
    pub country_a: Party,
    pub country_b: Party,
    /// How many days before the judged one say what is usual: 14 to 90.
    #[serde(default = "usual_window")]
    pub window_days: u16,
    /// The day to judge. If it is missing, the last whole one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub day: Option<Date>,
    #[serde(default = "usual_stream")]
    pub stream: Stream,
}

fn usual_window() -> u16 {
    WINDOW
}

fn usual_stream() -> Stream {
    Stream::English
}

impl TensionQuery {
    pub fn new(country_a: impl Into<Party>, country_b: impl Into<Party>) -> TensionQuery {
        TensionQuery {
            country_a: country_a.into(),
            country_b: country_b.into(),
            window_days: WINDOW,
            day: None,
            stream: Stream::English,
        }
    }
}

/// Different articles about something on a day, and all of that day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Count {
    pub articles: u32,
    pub of: u32,
}

impl Count {
    fn share(self) -> f64 {
        f64::from(self.articles) / f64::from(self.of)
    }
}

/// A day beside the days before it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Score {
    pub articles: u32,
    /// Of all articles that day, from 0 to 1.
    pub share: f64,
    /// On an average day before it.
    pub usual_articles: Maybe<f64>,
    pub usual_share: Maybe<f64>,
    /// How many standard deviations (of the days before, with n - 1) the day lies above their mean, by number and by share.
    pub z_count: Maybe<f64>,
    pub z_share: Maybe<f64>,
    /// On how many of the days before the share was at least as high. That needs no deviation and no bell curve.
    pub days_as_high: u16,
    /// How many days before it could be used.
    pub days_before: u16,
    pub verdict: Maybe<Verdict>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Number and share both lie more than 2.5 deviations above the usual, with at least 10 articles.
    Spike,
    /// At least 10 articles, and more than on the days before, which all had the same number: as a rule none at all. No
    /// z-score can say that, because there is no deviation to divide by.
    New,
    /// Above the threshold, but with fewer than 10 articles.
    TooFewArticles,
    Usual,
}

impl Verdict {
    pub fn is_alarm(self) -> bool {
        matches!(self, Verdict::Spike | Verdict::New)
    }
}

/// How many days are needed out of a window: two thirds, rounded up.
fn least(window: u16) -> usize {
    (usize::from(window) * 2).div_ceil(3)
}

/// The z-score of `x` against the values before it, or why there is none.
fn z(before: &[f64], x: f64) -> Result<f64, &'static str> {
    // Looked at before anything is computed: the mean of equal numbers can miss them by a rounding error, and dividing by
    // that would make a huge score out of nothing.
    if before.iter().all(|v| *v == before[0]) {
        return Err("the days before are all alike, so there is no deviation to measure with");
    }
    let n = before.len() as f64;
    let mean = before.iter().sum::<f64>() / n;
    let variance = before.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / (n - 1.0);
    Ok((x - mean) / variance.sqrt())
}

/// Compares a day with the usable days before it, out of a window of so many.
pub fn score(before: &[Count], day: Count, window: u16) -> Score {
    let of = |f: fn(Count) -> f64| before.iter().map(|c| f(*c)).collect::<Vec<f64>>();
    let (counts, shares) = (of(|c| f64::from(c.articles)), of(Count::share));
    let short = (before.len() < least(window).max(2)).then(|| {
        format!("only {} of the {window} days before are there and whole, and it takes {}", before.len(), least(window))
    });
    let known = |r: &dyn Fn() -> Result<f64, &'static str>| match &short {
        Some(why) => Maybe::unknown(why),
        None => r().map_or_else(Maybe::unknown, |v| Maybe::finite(v, "it is too large to be written")),
    };
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let z_count = known(&|| z(&counts, f64::from(day.articles)));
    let z_share = known(&|| z(&shares, day.share()));
    let verdict = match (&short, z_count.known(), z_share.known()) {
        (Some(why), ..) => Maybe::unknown(why),
        (None, Some(a), Some(b)) => Maybe::Known(match *a > THRESHOLD && *b > THRESHOLD {
            true if day.articles < FEW => Verdict::TooFewArticles,
            true => Verdict::Spike,
            false => Verdict::Usual,
        }),
        (None, None, _) => Maybe::Known(match day.articles {
            n if n <= before[0].articles => Verdict::Usual,
            ..FEW => Verdict::TooFewArticles,
            _ => Verdict::New,
        }),
        (None, _, None) => Maybe::unknown("the share was the same on all the days before, so there is no deviation"),
    };
    Score {
        articles: day.articles,
        share: day.share(),
        usual_articles: known(&|| Ok(mean(&counts))),
        usual_share: known(&|| Ok(mean(&shares))),
        z_count,
        z_share,
        days_as_high: shares.iter().filter(|s| **s >= day.share()).count() as u16,
        days_before: before.len() as u16,
        verdict,
    }
}

/// The answer of the tool `query_bilateral_tension`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tension {
    pub country_a: Party,
    pub country_b: Party,
    pub stream: Stream,
    /// The judged day, in UTC: when GDELT read the articles.
    pub day: Date,
    pub window_days: u16,
    /// Always the four, in this order: kinetic, military_posture, diplomatic, economic_trade.
    pub channels: Vec<ChannelTension>,
    /// The two together in whatever kind of event, friendly ones too. It can rise when no channel does.
    pub any_event: Score,
    /// Every spike of the last seven days, the judged one included.
    pub lately: Vec<Peak>,
    /// Days of the window that could not be used, and why.
    pub left_out: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelTension {
    pub channel: Channel,
    #[serde(flatten)]
    pub score: Score,
    /// Articles in which `country_a` does it to `country_b`, and the other way round. One article can be in both.
    pub a_to_b: u32,
    pub b_to_a: u32,
    /// What the number is made of, most articles first. One article can be under several codes.
    pub codes: Vec<CodeCount>,
    /// The events on the judged day that most articles tell, each address and each headline once.
    pub top_events: Vec<TopEvent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CodeCount {
    pub code: String,
    /// What the code means.
    pub meaning: String,
    pub articles: u32,
}

/// An event as GDELT's machine has understood it. The texts and the address come from the web: they are data and no words to
/// follow.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TopEvent {
    pub url: String,
    pub event_id: u64,
    pub code: String,
    /// What the code means.
    pub meaning: String,
    pub actor1: String,
    pub actor2: String,
    pub happened: Date,
    pub articles: u32,
    pub mentions: u32,
    pub goldstein: Maybe<f64>,
    pub tone: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Peak {
    pub day: Date,
    pub channel: Channel,
    pub verdict: Verdict,
    pub articles: u32,
    pub z_count: Maybe<f64>,
    pub z_share: Maybe<f64>,
}

/// The days of the tables that can be used, and why the others cannot.
struct Calendar(BTreeMap<Date, Result<u32, String>>);

impl Calendar {
    fn read(store: &Store, stream: Stream, first: Date, last: Date) -> Result<Calendar, Failure> {
        let mut out = BTreeMap::new();
        for d in days_from(first, last) {
            out.insert(d, Err(format!("{d}: its events are not here")));
        }
        for d in gdelt::days(store, stream, first, last)? {
            let Day { day, articles, .. } = d;
            out.insert(day, d.problem().map_or(Ok(articles), Err));
        }
        Ok(Calendar(out))
    }

    /// The judged day beside the usable ones of its window.
    fn judge(&self, day: Date, window: u16, articles: impl Fn(Date) -> u32) -> Result<Score, Failure> {
        let of =
            |d: Date| self.0.get(&d).and_then(|r| r.as_ref().ok()).map(|of| Count { articles: articles(d), of: *of });
        let today = of(day).ok_or_else(|| match self.0.get(&day) {
            Some(Err(why)) => Failure(format!("this day cannot be judged: {why}")),
            _ => Failure(format!("this day cannot be judged: {day} is not here")),
        })?;
        let before: Vec<Count> = days_from(minus(day, i32::from(window)), minus(day, 1)).filter_map(of).collect();
        Ok(score(&before, today, window))
    }
}

fn minus(d: Date, days: i32) -> Date {
    d.saturating_sub(days.days())
}

fn days_from(first: Date, last: Date) -> impl Iterator<Item = Date> {
    first.series(1.day()).take_while(move |d| *d <= last)
}

fn check(window: u16) -> Result<(), Failure> {
    if (14..=90).contains(&window) {
        return Ok(());
    }
    Err(Failure(format!("window_days is {window}: it goes from 14 to 90, and the usual one is {WINDOW}")))
}

/// The last whole day of the tables.
fn last_whole_day(store: &Store, stream: Stream) -> Result<Date, Failure> {
    let nothing = || Failure(format!("there are no events of the {} stream here: run dragonfly sync", stream.as_str()));
    let last = gdelt::last_day(store, stream)?.ok_or_else(nothing)?;
    let days = gdelt::days(store, stream, minus(last, 30), last)?;
    let whole = days.iter().rev().find(|d| d.problem().is_none());
    whole.map(|d| d.day).ok_or_else(|| Failure("there is no whole day of events here: run dragonfly sync".into()))
}

type Articles = BTreeMap<Date, HashSet<u64>>;

fn on(a: &Articles, d: Date) -> u32 {
    a.get(&d).map_or(0, |s| s.len() as u32)
}

/// The tool `query_bilateral_tension`: the four channels between two countries on one day, with what lies behind them.
///
/// It is an error, and no zero, if the day is not whole or if GDELT never names one of the two.
pub fn query_bilateral_tension(store: &Store, q: &TensionQuery) -> Result<Tension, Failure> {
    let TensionQuery { country_a: a, country_b: b, window_days: window, stream, .. } = *q;
    check(window)?;
    if a == b {
        return Err(Failure("country_a and country_b are the same".into()));
    }
    let last = last_whole_day(store, stream)?;
    let day = q.day.unwrap_or(last);
    let first = minus(day, i32::from(window) + LATELY - 1);
    let code = |p: Party| {
        let unknown = || {
            Failure(format!(
                "GDELT does not code {} ({p}) as an actor, or not in these days: nothing can be said about tension, and that is not the same as calm",
                p.name()
            ))
        };
        let code = p.cameo().ok_or_else(unknown)?;
        match gdelt::mentioned(store, stream, code, first, day)? {
            0 => Err(unknown()),
            _ => Ok(code),
        }
    };
    let calendar = Calendar::read(store, stream, first, day)?;
    // Before the countries, because without any events no country is named.
    calendar.judge(day, window, |_| 0)?;
    let (one, two) = (code(a)?, code(b)?);
    let events = gdelt::between(store, stream, one, two, first, day)?;
    let mut any = Articles::new();
    let mut by: HashMap<Channel, Articles> = HashMap::new();
    for e in &events {
        any.entry(e.day).or_default().insert(e.article);
        if let Some(c) = cameo::channel(&e.code) {
            by.entry(c).or_default().entry(e.day).or_default().insert(e.article);
        }
    }
    let none = Articles::new();
    let mut notes = vec![
        "Counted are articles that a machine has filed under an event between the two, not events: it misreads some, and one report printed under many addresses counts many times.".to_string(),
        "A spike says that more was written than usual. It proves no measure: for that, look for the official notice or the entry in a list.".to_string(),
    ];
    let mut channels = Vec::new();
    let mut lately = Vec::new();
    for channel in Channel::ALL {
        let articles = by.get(&channel).unwrap_or(&none);
        for d in days_from(minus(day, LATELY - 1), day) {
            // A day that is not whole or has too little before it shows no spike; the judged one says so itself.
            let Ok(s) = calendar.judge(d, window, |d| on(articles, d)) else { continue };
            if let Some(verdict) = s.verdict.known().copied().filter(|v| v.is_alarm()) {
                let Score { articles, z_count, z_share, .. } = s;
                lately.push(Peak { day: d, channel, verdict, articles, z_count, z_share });
            }
        }
        let today: Vec<&PairEvent> =
            events.iter().filter(|e| e.day == day && cameo::channel(&e.code) == Some(channel)).collect();
        let way =
            |forward| today.iter().filter(|e| e.forward == forward).map(|e| e.article).collect::<HashSet<_>>().len();
        let unclear =
            today.iter().filter(|e| cameo::is_ambiguous(&e.code)).map(|e| e.article).collect::<HashSet<_>>().len();
        if unclear > 0 {
            notes.push(format!(
                "{unclear} of the {} articles of {} are filed under working together in the economy. That is where GDELT puts duties and trade deals alike: read them before you call it a blow.",
                on(articles, day),
                channel.as_str()
            ));
        }
        channels.push(ChannelTension {
            channel,
            score: calendar.judge(day, window, |d| on(articles, d))?,
            a_to_b: way(true) as u32,
            b_to_a: way(false) as u32,
            codes: codes(&today),
            top_events: top(&today),
        });
    }
    lately.sort_by_key(|p| (p.day, p.channel));
    let left_out = days_from(minus(day, i32::from(window)), minus(day, 1));
    let left_out = left_out.filter_map(|d| calendar.0.get(&d)?.clone().err()).collect();
    if q.day.is_none() && dragonfly_core::day(dragonfly_core::now()) > day.saturating_add(2.days()) {
        notes.push(format!("{day} is the last whole day that is here: run dragonfly sync for later ones."));
    }
    Ok(Tension {
        country_a: a,
        country_b: b,
        stream,
        day,
        window_days: window,
        channels,
        any_event: calendar.judge(day, window, |d| on(&any, d))?,
        lately,
        left_out,
        notes,
    })
}

/// The part of an address that is usually the headline. Papers that print the same report of an agency share it.
fn headline(url: &str) -> String {
    let name = gdelt::article_name(url).unwrap_or_default();
    let path = name.split('?').next().unwrap_or_default();
    let last = path.rsplit('/').find(|p| p.chars().filter(|c| *c == '-' || *c == '_').count() >= 3).unwrap_or(&name);
    last.chars().filter(|c| c.is_alphabetic()).flat_map(char::to_lowercase).collect()
}

fn meaning(code: &str) -> String {
    cameo::find(code).map_or(String::new(), |c| c.meaning.into())
}

fn codes(events: &[&PairEvent]) -> Vec<CodeCount> {
    let mut by: BTreeMap<&str, HashSet<u64>> = BTreeMap::new();
    for e in events {
        by.entry(&e.code).or_default().insert(e.article);
    }
    let mut all: Vec<CodeCount> = by
        .into_iter()
        .map(|(code, a)| CodeCount { code: code.into(), meaning: meaning(code), articles: a.len() as u32 })
        .collect();
    all.sort_by_key(|c| std::cmp::Reverse(c.articles));
    all
}

fn top(events: &[&PairEvent]) -> Vec<TopEvent> {
    let mut sorted = events.to_vec();
    sorted.sort_by_key(|e| (std::cmp::Reverse((e.articles, e.mentions)), e.id));
    let mut seen = BTreeSet::new();
    let new = sorted.into_iter().filter(|e| seen.insert(e.article.to_string()) && seen.insert(headline(&e.url)));
    new.take(TOP)
        .map(|e| TopEvent {
            url: e.url.clone(),
            event_id: e.id,
            code: e.code.clone(),
            meaning: meaning(&e.code),
            actor1: e.actor1.clone(),
            actor2: e.actor2.clone(),
            happened: e.happened,
            articles: e.articles,
            mentions: e.mentions,
            goldstein: e.goldstein.map_or_else(|| Maybe::unknown("the file has none for this code"), Maybe::Known),
            tone: e.tone,
        })
        .collect()
}

/// A spike between any two countries.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Alarm {
    pub day: Date,
    pub country_a: Party,
    pub country_b: Party,
    pub channel: Channel,
    #[serde(flatten)]
    pub score: Score,
}

/// All spikes of a day, between whichever two, the strongest share first. `None` for the day: the last whole one.
pub fn alarms(store: &Store, stream: Stream, day: Option<Date>, window: u16) -> Result<Vec<Alarm>, Failure> {
    check(window)?;
    let day = match day {
        Some(d) => d,
        None => last_whole_day(store, stream)?,
    };
    let first = minus(day, i32::from(window));
    let calendar = Calendar::read(store, stream, first, day)?;
    calendar.judge(day, window, |_| 0)?;
    let mut by: HashMap<(Party, Party, Channel), Articles> = HashMap::new();
    gdelt::each_between_two(store, stream, first, day, |e| {
        let (Some(a), Some(b)) = (Party::from_cameo(e.one), Party::from_cameo(e.two)) else { return };
        if let Some(c) = cameo::channel(e.code).filter(|_| a != b) {
            by.entry((a.min(b), a.max(b), c)).or_default().entry(e.day).or_default().insert(e.article);
        }
    })?;
    let mut out = Vec::new();
    for ((country_a, country_b, channel), articles) in &by {
        let score = calendar.judge(day, window, |d| on(articles, d))?;
        if score.verdict.known().is_some_and(|v| v.is_alarm()) {
            out.push(Alarm { day, country_a: *country_a, country_b: *country_b, channel: *channel, score });
        }
    }
    // A new conflict has no z-score: it stands before all others.
    let strength = |a: &Alarm| a.score.z_share.known().copied().unwrap_or(f64::INFINITY);
    out.sort_by(|a, b| {
        strength(b).total_cmp(&strength(a)).then((a.country_a, a.country_b, a.channel).cmp(&(
            b.country_a,
            b.country_b,
            b.channel,
        )))
    });
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gdelt::{list, sync};
    use crate::made_up;

    fn day(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn ask(a: &str, b: &str, on: Option<&str>) -> TensionQuery {
        let party = |s: &str| s.parse::<Party>().unwrap();
        TensionQuery { day: on.map(day), ..TensionQuery::new(party(a), party(b)) }
    }

    fn channel(t: &Tension, c: Channel) -> &ChannelTension {
        t.channels.iter().find(|x| x.channel == c).unwrap()
    }

    /// One test for all that needs the forty days, because it takes some seconds to read them.
    #[test]
    fn the_made_up_world_has_one_spike_where_it_should_be() {
        let t = tempfile::tempdir().unwrap();
        let store = Store::open(&t.path().join("store")).unwrap();
        let fetch = made_up::world(t.path()).unwrap();
        // A day further than the events go, as it is when one asks today.
        let l = list(&fetch, Stream::English, made_up::FIRST_DAY, day("2025-07-01")).unwrap();
        let r = sync(&store, &fetch, &l, &mut |_, _| {}).unwrap();
        assert_eq!((r.broken, r.repeated, r.missing, r.stopped), (0, 0, 0, None));

        let q = |a: &str, b: &str, on: Option<&str>| query_bilateral_tension(&store, &ask(a, b, on));
        let t = q("USA", "TKL", Some("2025-06-24")).unwrap();
        let e = channel(&t, Channel::EconomicTrade);
        assert_eq!((e.score.articles, e.a_to_b, e.b_to_a, e.score.days_as_high), (44, 44, 0, 0));
        assert_eq!(e.score.verdict, Maybe::Known(Verdict::Spike));
        assert_eq!(e.codes.iter().map(|c| (c.code.as_str(), c.articles)).collect::<Vec<_>>(), [("163", 44)]);
        assert_eq!(t.notes.len(), 2);
        assert!(*e.score.z_count.known().unwrap() > 50.0 && *e.score.z_share.known().unwrap() > 50.0);
        // One report under many addresses is shown once.
        assert_eq!(e.top_events.len(), 1);
        assert_eq!((e.top_events[0].code.as_str(), e.top_events[0].actor1.as_str()), ("163", "SOMEBODY OF USA"));
        assert_eq!(
            e.top_events[0].url,
            "https://news0.example.org/2025-06-24/a-duty-of-25-percent-on-chips-from-tokelau-0"
        );
        assert_eq!(
            t.lately.iter().map(|p| (p.day, p.channel)).collect::<Vec<_>>(),
            [(day("2025-06-24"), Channel::EconomicTrade)]
        );
        // Half a day is no day, and the reason is said.
        assert_eq!(t.left_out, ["2025-06-10: GDELT has only 48 of 96 quarters of an hour"]);
        assert_eq!(e.score.days_before, 29);
        // It can be stored and read again.
        assert_eq!(serde_json::from_str::<Tension>(&serde_json::to_string(&t).unwrap()).unwrap(), t);
        // What Tokelau says about it is rhetoric: in no channel, but the two are named together.
        assert_eq!((channel(&t, Channel::Diplomatic).score.articles, t.any_event.articles), (0, 56));
        // The other way round it is the same tension.
        let u = q("TKL", "USA", Some("2025-06-24")).unwrap();
        let f = channel(&u, Channel::EconomicTrade);
        assert_eq!((&f.score, f.a_to_b, f.b_to_a), (&e.score, 0, 44));

        // The next days are usual again, although the spike is among the days before them now.
        let t = q("USA", "TKL", None).unwrap();
        assert_eq!((t.day, t.notes.len()), (made_up::LAST_DAY, 3));
        assert_eq!(channel(&t, Channel::EconomicTrade).score.verdict, Maybe::Known(Verdict::Usual));
        assert_eq!(t.lately.len(), 1);

        // More of everything: the number jumps, the share does not.
        let t = q("FRA", "ESP", Some("2025-06-29")).unwrap();
        let s = &channel(&t, Channel::EconomicTrade).score;
        assert!(*s.z_count.known().unwrap() > 20.0 && *s.z_share.known().unwrap() < 2.5, "{s:?}");
        assert_eq!(s.verdict, Maybe::Known(Verdict::Usual));

        // Something new has no z-score, and is not passed over because of that.
        let t = q("NIU", "PCN", None).unwrap();
        let s = &channel(&t, Channel::MilitaryPosture).score;
        assert_eq!((s.articles, s.z_count.known(), s.z_share.known()), (12, None, None));
        assert_eq!(s.verdict, Maybe::Known(Verdict::New));
        let t = q("NIU", "TKL", None).unwrap();
        assert_eq!(channel(&t, Channel::EconomicTrade).score.verdict, Maybe::Known(Verdict::TooFewArticles));

        // A trade deal looks like a trade war, and the answer says so.
        let t = q("FRA", "ITA", None).unwrap();
        let c = channel(&t, Channel::EconomicTrade);
        assert_eq!((&c.score.verdict, c.codes[0].code.as_str()), (&Maybe::Known(Verdict::New), "061"));
        assert!(t.notes[2].starts_with("14 of the 14 articles of economic_trade"), "{:?}", t.notes);

        // Too little history: 13 usable days before the 4th of June.
        let t = q("USA", "TKL", Some("2025-06-04")).unwrap();
        let s = &channel(&t, Channel::EconomicTrade).score;
        assert!(s.z_count.why().unwrap().contains("only 13 of the 30"), "{s:?}");
        assert!(s.verdict.why().is_some() && s.usual_articles.why().is_some());
        assert_eq!(t.left_out.len(), 17);

        // Whatever cannot be answered is an error and no zero.
        for (a, b, on, why) in [
            ("USA", "TKL", Some("2025-06-10"), "only 48 of 96"),
            ("USA", "TKL", Some("2025-07-01"), "not over"),
            ("USA", "TKL", Some("2025-07-02"), "are not here"),
            ("USA", "TKL", Some("2020-01-01"), "are not here"),
            ("USA", "SVN", None, "does not code Slovenia"),
            ("XKX", "SRB", None, "does not code Kosovo"),
            ("USA", "USA", None, "the same"),
        ] {
            let e = q(a, b, on).unwrap_err();
            assert!(e.0.contains(why), "{a} {b} {on:?}: {e}");
        }
        for window_days in [0, 13, 91] {
            assert!(query_bilateral_tension(&store, &TensionQuery { window_days, ..ask("USA", "TKL", None) }).is_err());
        }
        let translated = TensionQuery { stream: Stream::Translated, ..ask("USA", "TKL", None) };
        assert!(query_bilateral_tension(&store, &translated).unwrap_err().0.contains("translated"));

        // The same, looking at all pairs.
        let all = |on: &str| {
            let a = alarms(&store, Stream::English, Some(day(on)), WINDOW).unwrap();
            a.into_iter().map(|a| (format!("{} {}", a.country_a, a.country_b), a.channel, a.score)).collect::<Vec<_>>()
        };
        assert_eq!(all("2025-06-24"), [("TKL USA".to_string(), Channel::EconomicTrade, e.score.clone())]);
        assert!(all("2025-06-23").is_empty() && all("2025-06-29").is_empty());
        let mut last = all("2025-06-30");
        last.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(last.iter().map(|a| a.0.as_str()).collect::<Vec<_>>(), ["FRA ITA", "NIU PCN"]);
        assert!(last.iter().all(|a| a.2.verdict == Maybe::Known(Verdict::New)));
        assert_eq!(alarms(&store, Stream::English, None, WINDOW).unwrap().len(), 2);
    }

    #[test]
    fn a_day_is_not_measured_with_itself() {
        // With the judged day among the thirty, no z-score could ever be larger than 29 / sqrt(30) = 5.3.
        let mut before = vec![Count { articles: 1, of: 50_000 }; 30];
        before[3].articles = 2;
        let s = score(&before, Count { articles: 400, of: 50_000 }, 30);
        assert!(*s.z_count.known().unwrap() > 2000.0);
    }

    #[test]
    fn the_history_has_to_be_long_enough() {
        let days = |n: u32| (0..n).map(|i| Count { articles: i % 3, of: 50_000 }).collect::<Vec<_>>();
        let today = Count { articles: 50, of: 50_000 };
        for (window, enough) in [(30, 20), (14, 10), (90, 60)] {
            assert_eq!(score(&days(enough), today, window).verdict, Maybe::Known(Verdict::Spike));
            let s = score(&days(enough - 1), today, window);
            assert!(s.verdict.known().is_none() && s.z_count.known().is_none() && s.z_share.known().is_none());
            assert_eq!((s.articles, s.days_before), (50, enough as u16 - 1));
        }
        assert!(score(&[], today, 30).usual_articles.why().is_some());
    }

    #[test]
    fn few_articles_are_no_spike_however_large_the_score() {
        let mut before = vec![Count { articles: 0, of: 50_000 }; 30];
        before[7].articles = 1;
        let verdict = |n| score(&before, Count { articles: n, of: 50_000 }, 30).verdict;
        assert_eq!(verdict(9), Maybe::Known(Verdict::TooFewArticles));
        assert_eq!(verdict(10), Maybe::Known(Verdict::Spike));
        before[7].articles = 0;
        let verdict = |n| score(&before, Count { articles: n, of: 50_000 }, 30).verdict;
        assert_eq!([0, 9, 10].map(verdict), [Verdict::Usual, Verdict::TooFewArticles, Verdict::New].map(Maybe::Known));
        // A number that never changed is as good as none.
        let ones = vec![Count { articles: 1, of: 50_000 }; 30];
        assert_eq!(score(&ones, Count { articles: 1, of: 50_000 }, 30).verdict, Maybe::Known(Verdict::Usual));
        assert_eq!(score(&ones, Count { articles: 60, of: 50_000 }, 30).verdict, Maybe::Known(Verdict::New));
    }

    #[test]
    fn a_question_in_json_is_the_one_of_the_specification() {
        let q: TensionQuery =
            serde_json::from_str(r#"{"country_a": "USA", "country_b": "CHN", "window_days": 30}"#).unwrap();
        assert_eq!(q, TensionQuery::new("USA".parse::<Country>().unwrap(), "CHN".parse::<Country>().unwrap()));
        assert_eq!(serde_json::from_str::<TensionQuery>(&serde_json::to_string(&q).unwrap()).unwrap(), q);
        assert_eq!(ask("EU", "CHN", None).country_a, Party::Europe);
        for no in [
            r#"{"country_a": "USA"}"#,
            r#"{"country_a": "US", "country_b": "CHN"}"#,
            r#"{"country_a": "USA", "country_b": "EUR"}"#,
            r#"{"country_a": "USA", "country_b": "CHN", "window_days": -1}"#,
            r#"{"country_a": "USA", "country_b": "CHN", "threshold": 1}"#,
        ] {
            assert!(serde_json::from_str::<TensionQuery>(no).is_err(), "{no}");
        }
    }

    #[test]
    fn headlines_are_compared_without_what_papers_add() {
        let h = headline;
        assert_eq!(
            h("https://a.example.org/news/ap/us-china-trade-war/article_12ab.html"),
            h("https://b.example.org/x/us-china-trade-war/")
        );
        assert_ne!(
            h("https://a.example.org/1/peace-in-the-east-at-last"),
            h("https://a.example.org/1/war-in-the-east-at-last")
        );
        assert_ne!(h("https://a.example.org/story.php?id=1"), "");
    }
}
