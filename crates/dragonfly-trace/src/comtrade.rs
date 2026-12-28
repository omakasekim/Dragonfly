//! UN Comtrade without a key: what it is asked, and how its answers are read.
//!
//! The public preview (<https://comtrade.un.org/en/api-docs>) answers one question about one month and one good with at most
//! 500 records, and does not say when there were more. So an answer with 500 records counts as cut, and the question is
//! asked again in parts. An answer takes the server about twenty seconds, and there is a limit for a day: what is stored
//! already is found again, also as a part of a larger question.
//!
//! With a key of one's own the same questions go to the other door, which answers with up to 100,000 records.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::time::Duration;

use dragonfly_core::jiff::{SignedDuration, civil::DateTime, tz::Offset};
use dragonfly_core::{
    Document, Failure, Fetch, FetchError, Hs6, HsRevision, Month, Provenance, Request, Secret, Side, Store, Timestamp,
    Valuation, now,
};
use serde::Deserialize;

use crate::Stop;

pub const SOURCE: &str = "un_comtrade";
pub const PUBLISHER: &str = "UN Comtrade";
pub const LICENCE: &str = "Source: UN Comtrade. For internal use; a few tables or graphs may be published, and the data must \
     not be passed on without the permission of the UN Statistics Division: \
     https://uncomtrade.org/docs/policy-on-comtrade-data-use/";

/// How many questions go to the public preview in 24 hours. It names no limit for a day; this is the one of a free account.
pub const DAILY: usize = 500;

/// The number of all partners together.
pub const WORLD: u16 = 0;
const API: &str = "https://comtradeapi.un.org/";
const PREVIEW: &str = "public/v1/preview";
const FULL: &str = "data/v1/get";
/// No answer of the preview has more records than this, and one that has as many was cut.
const PREVIEW_CAP: usize = 500;
const FULL_CAP: usize = 100_000;
/// Asks for the totals only. The preview gives nothing else and knows no such parameters.
const TOTALS: &str = "&partner2Code=0&customsCode=C00&motCode=0";
/// Which months every country has published.
pub const RELEASES: &str = "https://comtradeapi.un.org/public/v1/getDA/C/M/HS";
/// 27,646 records of 540 bytes in December 2026.
pub const RELEASES_MAX: u64 = 64 << 20;
/// Answers have been seen to take 45 seconds.
const PATIENCE: Duration = Duration::from_secs(180);
/// The published limit is one call per second. The next question waits this long after an answer.
const PAUSE: Duration = Duration::from_secs(2);
const DAY: i64 = 24;
/// The times of the releases have no time zone, and no two zones differ by more than this from UTC.
const ZONES: i64 = 14;

/// A month, or a year of the yearly data, which countries correct for longer than the months.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum When {
    Month(Month),
    Year(i16),
}

impl When {
    fn code(self) -> String {
        match self {
            When::Month(m) => m.compact(),
            When::Year(y) => y.to_string(),
        }
    }

    fn letter(self) -> &'static str {
        match self {
            When::Month(_) => "M",
            When::Year(_) => "A",
        }
    }
}

/// One question: what these reporters say about their trade in one good with these partners.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Question {
    pub when: When,
    pub good: Hs6,
    /// `None`: both sides.
    pub side: Option<Side>,
    /// Numbers of UN Comtrade. Empty: all.
    pub reporters: BTreeSet<u16>,
    /// Numbers of UN Comtrade. Empty: all, and the world as 0.
    pub partners: BTreeSet<u16>,
}

fn within(set: &BTreeSet<u16>, code: u16) -> bool {
    set.is_empty() || set.contains(&code)
}

impl Question {
    /// What two countries say about their trade with each other.
    pub fn pair(when: When, good: Hs6, a: u16, b: u16) -> Question {
        let both = BTreeSet::from([a, b]);
        Question { when, good, side: None, reporters: both.clone(), partners: both }
    }

    /// What these countries say about their trade with everybody.
    pub fn of(when: When, good: Hs6, reporters: impl IntoIterator<Item = u16>) -> Question {
        Question { when, good, side: None, reporters: reporters.into_iter().collect(), partners: BTreeSet::new() }
    }

    /// What everybody says about the trade with these countries.
    pub fn with(when: When, good: Hs6, partners: impl IntoIterator<Item = u16>) -> Question {
        Question { when, good, side: None, reporters: BTreeSet::new(), partners: partners.into_iter().collect() }
    }

    fn query(&self) -> String {
        let list = |name: &str, codes: &BTreeSet<u16>| {
            if codes.is_empty() {
                return String::new();
            }
            let codes: Vec<String> = codes.iter().map(u16::to_string).collect();
            format!("&{name}={}", codes.join(","))
        };
        format!(
            "/C/{}/HS?period={}&cmdCode={}&flowCode={}{}{}",
            self.when.letter(),
            self.when.code(),
            self.good,
            match self.side {
                Some(Side::Importer) => "M",
                Some(Side::Exporter) => "X",
                None => "M,X",
            },
            list("reporterCode", &self.reporters),
            list("partnerCode", &self.partners),
        )
    }

    /// The address at the public preview. The same question has always the same one, so that a stored answer is found.
    pub fn url(&self) -> String {
        format!("{API}{PREVIEW}{}", self.query())
    }

    /// The question that an address asks, and how many records its answer can have. `None` if it is not one of ours.
    pub fn read(url: &str) -> Option<(Question, usize)> {
        let rest = url.strip_prefix(API)?;
        let (query, cap) = match rest.strip_prefix(PREVIEW) {
            Some(q) => (q, PREVIEW_CAP),
            None => (rest.strip_prefix(FULL)?.strip_suffix(TOTALS)?, FULL_CAP),
        };
        let (path, parameters) = query.split_once('?')?;
        let mut given: BTreeMap<&str, &str> = parameters.split('&').filter_map(|p| p.split_once('=')).collect();
        let mut codes = |name: &str| match given.remove(name) {
            None => Some(BTreeSet::new()),
            Some(list) => list.split(',').map(|c| c.parse().ok()).collect(),
        };
        let (reporters, partners) = (codes("reporterCode")?, codes("partnerCode")?);
        let period = given.remove("period")?;
        let question = Question {
            when: match path {
                "/C/M/HS" => When::Month(period.parse().ok()?),
                "/C/A/HS" => When::Year(period.parse().ok()?),
                _ => return None,
            },
            good: given.remove("cmdCode")?.parse().ok()?,
            side: match given.remove("flowCode")? {
                "M" => Some(Side::Importer),
                "X" => Some(Side::Exporter),
                "M,X" => None,
                _ => return None,
            },
            reporters,
            partners,
        };
        // A parameter that is not known here could leave something out of the answer.
        (question.query() == query).then_some((question, cap))
    }

    /// Whether the answer tells what this reporter says about this partner.
    pub fn asks(&self, reporter: u16, side: Side, partner: u16) -> bool {
        self.side.is_none_or(|s| s == side) && within(&self.reporters, reporter) && within(&self.partners, partner)
    }

    /// Whether an answer to this one is an answer to all of the other one.
    fn covers(&self, other: &Question) -> bool {
        let all = |mine: &BTreeSet<u16>, theirs: &BTreeSet<u16>| {
            mine.is_empty() || (!theirs.is_empty() && theirs.is_subset(mine))
        };
        self.when == other.when
            && self.good == other.good
            && (self.side.is_none() || self.side == other.side)
            && all(&self.reporters, &other.reporters)
            && all(&self.partners, &other.partners)
    }

    /// The question in two parts. `None` if it is about one reporter, one partner and one side.
    fn halves(&self) -> Option<[Question; 2]> {
        let mut parts = [self.clone(), self.clone()];
        if self.side.is_none() {
            parts[0].side = Some(Side::Importer);
            parts[1].side = Some(Side::Exporter);
            return Some(parts);
        }
        let cut = |set: &BTreeSet<u16>| {
            let mut low = set.clone();
            let high = low.split_off(set.iter().nth(set.len() / 2)?);
            (!low.is_empty()).then_some([low, high])
        };
        if let Some([low, high]) = cut(&self.partners) {
            (parts[0].partners, parts[1].partners) = (low, high);
        } else {
            let [low, high] = cut(&self.reporters)?;
            (parts[0].reporters, parts[1].reporters) = (low, high);
        }
        Some(parts)
    }
}

/// What one reporter says about one month, partner and side.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// Number of UN Comtrade, as `partner`. The world is 0.
    pub reporter: u16,
    pub partner: u16,
    pub side: Side,
    /// The edition of the Harmonized System in which it was reported.
    pub revision: HsRevision,
    pub usd: f64,
    pub valuation: Valuation,
    /// The value of an import without freight and insurance, where the reporter gives it beside the one with them.
    pub usd_fob: Option<f64>,
    /// Net weight, if there is one.
    pub kg: Option<f64>,
    /// Whether UN Comtrade has worked the weight out from the value.
    pub kg_estimated: bool,
}

#[derive(Deserialize)]
struct Envelope<T> {
    count: Option<i64>,
    data: Option<Vec<T>>,
    error: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    type_code: String,
    freq_code: String,
    period: String,
    reporter_code: u16,
    flow_code: String,
    partner_code: u16,
    partner2_code: i32,
    classification_code: String,
    cmd_code: String,
    customs_code: String,
    mot_code: i32,
    mos_code: String,
    net_wgt: Option<f64>,
    is_net_wgt_estimated: Option<bool>,
    #[serde(rename = "cifvalue")]
    cif_value: Option<f64>,
    #[serde(rename = "fobvalue")]
    fob_value: Option<f64>,
    primary_value: Option<f64>,
}

fn open<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<Vec<T>, Failure> {
    let e: Envelope<T> =
        serde_json::from_slice(bytes).map_err(|e| Failure(format!("UN Comtrade answers in another form: {e}")))?;
    if let Some(error) = e.error.filter(|e| !e.is_empty()) {
        let error: String = error.chars().take(200).collect();
        return Err(Failure(format!("UN Comtrade says: {error:?}")));
    }
    let data = e.data.ok_or("UN Comtrade answers without data")?;
    if e.count != Some(data.len() as i64) {
        return Err("an answer of UN Comtrade has not as many records as it says".into());
    }
    Ok(data)
}

/// Reads the answer to a question. `None`: it was cut.
pub fn read(question: &Question, cap: usize, bytes: &[u8]) -> Result<Option<Vec<Row>>, Failure> {
    let records: Vec<Record> = open(bytes)?;
    if records.len() >= cap {
        return Ok(None);
    }
    let mut rows = Vec::with_capacity(records.len());
    let mut seen = BTreeSet::new();
    for r in records {
        let side = match r.flow_code.as_str() {
            "M" => Side::Importer,
            "X" => Side::Exporter,
            // Re-exports and the like are part of the exports, and the same goods again.
            _ => return Err("UN Comtrade answers with a flow that nobody asked for".into()),
        };
        let asked = r.type_code == "C"
            && r.freq_code == question.when.letter()
            && r.period == question.when.code()
            && r.cmd_code == question.good.as_str()
            && question.asks(r.reporter_code, side, r.partner_code);
        if !asked {
            return Err("UN Comtrade answers another question than the one that was asked".into());
        }
        // The same goods stand once in the total and again under each way of transport, customs procedure and country of
        // consignment.
        if r.partner2_code != 0 || r.customs_code != "C00" || r.mot_code != 0 || r.mos_code != "0" {
            continue;
        }
        if !seen.insert((r.reporter_code, r.partner_code, side)) {
            return Err(Failure(format!(
                "UN Comtrade has two totals for reporter {} and partner {} in {}: one of them would count twice",
                r.reporter_code, r.partner_code, r.period
            )));
        }
        rows.push(row(&r, side)?);
    }
    Ok(Some(rows))
}

fn row(r: &Record, side: Side) -> Result<Row, Failure> {
    let bad = |what: &str| {
        Failure(format!("UN Comtrade, reporter {}, partner {}, {}: {what}", r.reporter_code, r.partner_code, r.period))
    };
    if [r.primary_value, r.cif_value, r.fob_value, r.net_wgt].into_iter().flatten().any(|v| v < 0.0) {
        return Err(bad("a value or a weight below zero"));
    }
    // Where there is nothing, some records have a 0 and others a null.
    let some = |v: Option<f64>| v.filter(|v| *v > 0.0);
    let usd = r.primary_value.ok_or_else(|| bad("a record without a value"))?;
    // The main value of an import is the one with freight, unless the country does not report that.
    let with_freight = side == Side::Importer && some(r.cif_value) == Some(usd);
    Ok(Row {
        reporter: r.reporter_code,
        partner: r.partner_code,
        side,
        revision: HsRevision::from_comtrade(&r.classification_code)
            .ok_or_else(|| bad("an edition of the Harmonized System that is not known here"))?,
        usd,
        valuation: if with_freight { Valuation::Cif } else { Valuation::Fob },
        usd_fob: some(r.fob_value).filter(|_| with_freight),
        kg: some(r.net_wgt),
        kg_estimated: r.is_net_wgt_estimated == Some(true),
    })
}

/// A question with its answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub question: Question,
    pub rows: Vec<Row>,
    pub provenance: Provenance,
}

/// When a reporter has published a month, and in which edition of the Harmonized System.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Release {
    pub revision: HsRevision,
    pub first: Timestamp,
    pub last: Timestamp,
}

/// Which months every country has published. A month that is not in it was not reported, and that is not zero.
#[derive(Clone, Debug, PartialEq)]
pub struct Releases {
    months: BTreeMap<(u16, Month), Release>,
    pub provenance: Provenance,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReleaseRecord {
    freq_code: String,
    period: u32,
    reporter_code: u16,
    classification_code: String,
    first_released: String,
    last_released: String,
}

impl Releases {
    pub fn read(bytes: &[u8], provenance: Provenance) -> Result<Releases, Failure> {
        let mut months = BTreeMap::new();
        for r in open::<ReleaseRecord>(bytes)? {
            let bad = |what: &str| {
                Failure(format!("UN Comtrade, the release of reporter {} for {}: {what}", r.reporter_code, r.period))
            };
            let time = |s: &str| {
                let t: Option<DateTime> = s.parse().ok();
                t.and_then(|t| Offset::UTC.to_timestamp(t).ok()).ok_or_else(|| bad("no time"))
            };
            let month: Month = r.period.to_string().parse().map_err(|_| bad("no month"))?;
            let release = Release {
                revision: HsRevision::from_comtrade(&r.classification_code)
                    .ok_or_else(|| bad("an edition of the Harmonized System that is not known here"))?,
                first: time(&r.first_released)?,
                last: time(&r.last_released)?,
            };
            if r.freq_code != "M" || months.insert((r.reporter_code, month), release).is_some() {
                return Err(bad("it stands there twice, or is not about a month"));
            }
        }
        Ok(Releases { months, provenance })
    }

    pub fn of(&self, reporter: u16, month: Month) -> Option<&Release> {
        self.months.get(&(reporter, month))
    }

    /// The last month that a country has published.
    pub fn latest(&self, reporter: u16) -> Option<Month> {
        let all = (reporter, Month::new(1900, 1)?)..=(reporter, Month::new(2199, 12)?);
        self.months.range(all).next_back().map(|((_, month), _)| *month)
    }

    /// Whether an answer from this time already has what the reporter has published for the month. If there is no row in such
    /// an answer, there was nothing to report.
    pub fn seen_by(&self, answer: Timestamp, reporter: u16, month: Month) -> bool {
        self.of(reporter, month).is_some_and(|r| {
            // Whatever is in the list was there for everybody who asked after it.
            answer >= self.provenance.fetched_at || answer >= later(r.first, ZONES)
        })
    }
}

fn later(t: Timestamp, hours: i64) -> Timestamp {
    t.saturating_add(SignedDuration::from_hours(hours)).unwrap_or(Timestamp::MAX)
}

/// A stored document with an answer.
struct Kept {
    question: Question,
    cap: usize,
    document: Document,
    /// `None`: it was cut.
    answer: OnceCell<Option<Rc<Answer>>>,
}

impl Kept {
    fn of(document: Document) -> Option<Kept> {
        let (question, cap) = Question::read(&document.provenance.url)?;
        Some(Kept { question, cap, document, answer: OnceCell::new() })
    }

    fn answer(&self) -> Result<Option<Rc<Answer>>, Failure> {
        if let Some(a) = self.answer.get() {
            return Ok(a.clone());
        }
        let rows = read(&self.question, self.cap, &self.document.bytes(max_bytes(self.cap))?)?;
        let answer = rows.map(|rows| {
            Rc::new(Answer { question: self.question.clone(), rows, provenance: self.document.provenance.clone() })
        });
        Ok(self.answer.get_or_init(|| answer).clone())
    }
}

/// A record has about 900 bytes.
fn max_bytes(cap: usize) -> u64 {
    cap as u64 * 4096
}

/// Reads the answers among stored documents again, without asking anybody.
pub fn answers_in(documents: &[Document]) -> Result<Vec<Rc<Answer>>, Failure> {
    let mut out = Vec::new();
    for kept in documents.iter().cloned().filter_map(Kept::of) {
        let url = &kept.document.provenance.url;
        out.push(kept.answer()?.ok_or_else(|| Failure(format!("{url}: the answer was cut")))?);
    }
    Ok(out)
}

/// Asks UN Comtrade, or finds the answer in the store.
///
/// Which stored answer is taken depends on what is stored and on the list of releases, never on the clock: of all answers
/// that are good enough it is the oldest. So a computation takes the same ones when it is done again, although more has
/// been stored since.
pub struct Comtrade<'a> {
    fetch: &'a dyn Fetch,
    key: Option<Secret>,
    /// The oldest first.
    kept: RefCell<Vec<Rc<Kept>>>,
    releases: OnceCell<Rc<Releases>>,
    asked: Cell<usize>,
}

impl<'a> Comtrade<'a> {
    pub fn new(store: &Store, fetch: &'a dyn Fetch) -> Result<Comtrade<'a>, Failure> {
        let mut kept: Vec<_> = store.documents_of(SOURCE)?.into_iter().filter_map(Kept::of).map(Rc::new).collect();
        // By time, and by address where the time is the same.
        kept.sort_by_key(|k| k.document.provenance.fetched_at);
        Ok(Comtrade {
            fetch,
            key: None,
            kept: RefCell::new(kept),
            releases: OnceCell::new(),
            asked: Cell::new(0),
        })
    }

    /// With the key of a free account answers are longer, and one question is enough where the preview needs several.
    pub fn with_key(mut self, key: &str) -> Result<Comtrade<'a>, Failure> {
        if key.is_empty() || key == "REPLACE_COMTRADE_API_KEY" || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err("this is no key of UN Comtrade. Without one the public preview is asked".into());
        }
        self.key = Some(Secret(key.into()));
        Ok(self)
    }

    fn cap(&self) -> usize {
        if self.key.is_some() { FULL_CAP } else { PREVIEW_CAP }
    }

    fn request(&self, q: &Question) -> Request {
        let url = match self.key {
            None => q.url(),
            Some(_) => format!("{API}{FULL}{}{TOTALS}", q.query()),
        };
        // Whether a stored answer is good enough was looked at before.
        let r = Request::new(SOURCE, url, LICENCE)
            .timeout(PATIENCE)
            .pause(PAUSE)
            .max_bytes(max_bytes(self.cap()))
            .fresh_for(Duration::ZERO);
        match &self.key {
            Some(key) => r.secret_header("Ocp-Apim-Subscription-Key", &key.0),
            None => r,
        }
    }

    /// Which months every country has published: one question about all of them.
    pub fn releases(&self) -> Result<Rc<Releases>, Stop> {
        if let Some(r) = self.releases.get() {
            return Ok(r.clone());
        }
        let three_days = Duration::from_secs(3 * 24 * 3600);
        let r = Request::new(SOURCE, RELEASES, LICENCE)
            .timeout(PATIENCE)
            .pause(PAUSE)
            .max_bytes(RELEASES_MAX)
            .fresh_for(three_days);
        let d = self.fetch.fetch(&r)?;
        let releases = Rc::new(Releases::read(&d.bytes(RELEASES_MAX)?, d.provenance)?);
        Ok(self.releases.get_or_init(|| releases).clone())
    }

    /// How many more questions can be asked now.
    pub fn left_today(&self) -> usize {
        let day_ago = now().saturating_sub(SignedDuration::from_hours(DAY)).unwrap_or(Timestamp::MIN);
        let before = self.kept.borrow().iter().filter(|k| k.document.provenance.fetched_at > day_ago).count();
        DAILY.saturating_sub(before.max(self.asked.get()))
    }

    /// An answer gets old when a country publishes the month after it, and slowly by corrections.
    fn is_good(&self, k: &Kept) -> Result<bool, Stop> {
        let at = k.document.provenance.fetched_at;
        let releases = self.releases()?;
        if later(at, 90 * DAY) < releases.provenance.fetched_at {
            return Ok(false);
        }
        let When::Month(month) = k.question.when else { return Ok(true) };
        let published_since = |(r, m): &(u16, Month)| {
            *m == month && within(&k.question.reporters, *r) && !releases.seen_by(at, *r, month)
        };
        Ok(!releases.months.keys().any(published_since))
    }

    /// The stored answers that together tell everything that a question asks. `None` if something is missing, or too old.
    fn stored(&self, q: &Question, old_too: bool) -> Result<Option<Vec<Rc<Answer>>>, Stop> {
        let mut good = Vec::new();
        for k in self.kept.borrow().iter().filter(|k| k.question.when == q.when && k.question.good == q.good) {
            if let Some(a) = k.answer()?
                && (old_too || self.is_good(k)?)
            {
                good.push(a);
            }
        }
        if old_too {
            good.reverse();
        }
        if q.reporters.is_empty() || q.partners.is_empty() {
            return Ok(good.into_iter().find(|a| a.question.covers(q)).map(|a| vec![a]));
        }
        let mut used: Vec<Rc<Answer>> = Vec::new();
        for (&reporter, &partner) in q.reporters.iter().flat_map(|r| q.partners.iter().map(move |p| (r, p))) {
            for side in [Side::Importer, Side::Exporter] {
                if reporter == partner || !q.asks(reporter, side, partner) {
                    continue;
                }
                let Some(a) = good.iter().find(|a| a.question.asks(reporter, side, partner)) else { return Ok(None) };
                if !used.contains(a) {
                    used.push(a.clone());
                }
            }
        }
        Ok(Some(used))
    }

    /// Whether the same question about this or another month was too large.
    fn was_cut(&self, q: &Question) -> Result<bool, Stop> {
        for k in self.kept.borrow().iter().filter(|k| k.cap == self.cap()) {
            let like = Question { when: k.question.when, ..q.clone() } == k.question;
            if like && k.question.when.letter() == q.when.letter() && k.answer()?.is_none() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The answers to a question: from the store, or from the network, in parts if it is too large for one answer.
    pub fn answers(&self, q: &Question) -> Result<Vec<Rc<Answer>>, Stop> {
        if let Some(a) = self.stored(q, false)? {
            return Ok(a);
        }
        if !self.was_cut(q)? {
            if self.key.is_none() && self.left_today() == 0 {
                return Err(Stop::Unknown(format!(
                    "{DAILY} questions went to UN Comtrade in the last 24 hours, and that is enough for a day. The answers \
                     are stored: tomorrow the same command goes on from here"
                )));
            }
            match self.fetch.fetch(&self.request(q)) {
                Ok(d) => {
                    self.asked.set(self.asked.get() + 1);
                    let kept = Kept::of(d).ok_or(Failure("the answer came from another address".into()))?;
                    self.kept.borrow_mut().push(Rc::new(kept));
                }
                // An old answer is better than none, and its age stands in the result.
                Err(e @ FetchError::Offline { .. }) => return self.stored(q, true)?.ok_or_else(|| e.into()),
                Err(e) => return Err(e.into()),
            }
            // Chosen from all that is stored now, as when it is computed again.
            if let Some(a) = self.stored(q, false)? {
                return Ok(a);
            }
            if !self.was_cut(q)? {
                // The network is off, and the last answer from this address is an old one.
                return self.stored(q, true)?.ok_or_else(|| Failure(format!("{}: no answer", q.url())).into());
            }
        }
        let halves = q
            .halves()
            .ok_or_else(|| Failure(format!("{}: the answer was cut, and the question cannot be divided", q.url())))?;
        let mut all = Vec::new();
        for half in &halves {
            all.extend(self.answers(half)?);
        }
        Ok(all)
    }

    /// How many of these questions the store cannot answer.
    pub fn missing(&self, questions: &[Question]) -> Result<usize, Stop> {
        let mut n = 0;
        for q in questions {
            n += usize::from(self.stored(q, false)?.is_none());
        }
        Ok(n)
    }
}
