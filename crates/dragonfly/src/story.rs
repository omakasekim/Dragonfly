//! What a run has found, told in sentences, tables and charts.
//!
//! Every sentence here was written by hand beforehand. The program puts in names and numbers of the run, and leaves a part
//! out only if there is nothing in it; what could not be computed is said together with the reason.

use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::jiff::ToSpan;
use dragonfly_core::{Country, Date, Evidence, Maybe, PolicyShock, Provenance, Range};
use dragonfly_sense::gate::Check;
use dragonfly_sense::gdelt::Stream;
use dragonfly_sense::tension::{Party, Tension, Verdict};

use crate::doc::{Block, Span, Table, Text, Tile, t};
use crate::facts::{Facts, Show};
use crate::format::{maybe, number};
use crate::goods::Goods;
use crate::text::{and, count, line, sentence, size};
use crate::words;

mod contagion;
mod ways;

pub use contagion::{
    dampened, demand, feedback, feedback_facts, left_title, markets, noun, prices, report_facts, supply,
};
pub use ways::{alert, can_be_anything, corridor, discrepancy, notes_of, sources_of, trace_facts, traced};

/// How many rows of a long table stand in a brief. The files of the run have all of them.
pub const ROWS: usize = 10;

fn text(s: impl Into<String>) -> Span {
    Span::Text(s.into())
}

fn head(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).into()).collect()
}

/// The number with this name, or that it is not known: a text never breaks off because something is missing.
fn fact(facts: &Facts, id: &str) -> Span {
    facts.get(id).map_or_else(|| Span::Strong("not known".into()), |f| f.span())
}

/// The part that says what was done, by whom, and where that can be read.
pub fn what_happened(s: &PolicyShock, published: Option<Date>, goods: &Goods) -> Vec<Block> {
    let when = words::day(dragonfly_core::day(s.timestamp_utc));
    let mut first = format!("{}, since {when}.", words::capital(&words::measure(s)));
    if let Some(day) = published {
        first.push_str(&format!(" It was published on {}.", words::day(day)));
    }
    let codes = count(s.hs_codes.len(), "code");
    first.push_str(&format!(" It touches {}, {codes} of the Harmonized System ({}):", words::touched(s), s.revision()));
    let mut list: Vec<Text> = s.hs_codes.iter().take(ROWS).map(|c| t(goods.called(*c))).collect();
    if s.hs_codes.len() > list.len() {
        list.push(t(format!("and {} more", s.hs_codes.len() - list.len())));
    }
    let mut out = vec![Block::Heading("What happened".into()), Block::Paragraph(t(first)), Block::List(list)];
    for e in &s.evidence {
        let hash = e.sha256().to_string();
        let origin = |what: String| {
            vec![Span::Link(what, e.url().into()), text(format!(" (stored with the SHA-256 {}…)", &hash[..16]))]
        };
        out.push(match e {
            Evidence::Notice { quote, .. } => Block::Quote(line(quote, 1200), origin("The notice".into())),
            Evidence::RegistryEntry { registry, entry_id, .. } => {
                let mut p = vec![text("The entry "), Span::Strong(line(entry_id, 100)), text(" in ")];
                p.extend(origin(words::registry(*registry).into()));
                p.push(text("."));
                Block::Paragraph(p)
            }
        });
    }
    out
}

/// What the check of the evidence has found, claim by claim, in the words of the documents.
pub fn borne_out(checks: &[Check]) -> Vec<Block> {
    if checks.is_empty() {
        return vec![];
    }
    // Of the country behind a notice the journal itself is the proof, and its page is linked above.
    let place =
        |p: &str| if p.starts_with("https://") { "what the journal says about it".into() } else { line(p, 200) };
    // `REG_IMPL 32024R2754: ...` is how the catalogue of the European Union calls it.
    let says = |c: &Check| match c.words.split_once(' ') {
        Some((kind, rest)) if kind.len() > 2 && kind.chars().all(|c| c.is_ascii_uppercase() || c == '_') => {
            line(&format!("{} {rest}", words::act(kind)), 400)
        }
        _ => line(&c.words, 400),
    };
    let row = |c: &Check| vec![claim(&c.claim), says(c), place(&c.place)];
    vec![
        Block::Smaller("What bears it out".into()),
        Block::Table(Table {
            head: head(&["The shock says", "The document says", "Where"]),
            rows: checks.iter().map(row).collect(),
            left: 3,
        }),
    ]
}

/// `target_country: TKL` as a person would say it.
fn claim(s: &str) -> String {
    let (field, says) = s.split_once(": ").unwrap_or((s, ""));
    let name = match field {
        "source_country" => "Who took the measure",
        "target_country" => "At whom it is aimed",
        "timestamp_utc" => "Since",
        "magnitude" => "How strong",
        "hs_codes" => "Goods",
        "evidence" => "On a list",
        other => other,
    };
    let (first, rest) = says.split_at(says.find([',', ' ']).unwrap_or(says.len()));
    let says = match (first.parse::<Country>(), says.parse::<Date>()) {
        (Ok(c), _) => format!("{}{rest}", c.name()),
        (_, Ok(day)) => words::day(day),
        _ => says.into(),
    };
    line(&if says.is_empty() { name.to_string() } else { format!("{name}: {says}") }, 200)
}

fn verdict(v: Verdict) -> &'static str {
    match v {
        Verdict::Spike => "a spike",
        Verdict::New => "new: there was nothing before",
        Verdict::TooFewArticles => "too few articles to say",
        Verdict::Usual => "as usual",
    }
}

/// The part on the news around the day of the measure.
pub fn news(days: &[Maybe<Tension>]) -> Vec<Block> {
    let mut out = vec![Block::Heading("In the news".into())];
    let known: Vec<&Tension> = days.iter().filter_map(Maybe::known).collect();
    if let Some(first) = known.first() {
        out.push(Block::Paragraph(t(format!(
            "How many articles GDELT's machine files as a conflict between {} and {}, beside the {} days before. A z-score says \
             how many standard deviations a day lies above them; above {} in both columns, with at least {} articles, is a \
             spike. It says that more was written, and proves no measure.",
            party(first.country_a),
            party(first.country_b),
            first.window_days,
            dragonfly_sense::tension::THRESHOLD,
            dragonfly_sense::tension::FEW,
        ))));
    }
    for d in days {
        let d = match d {
            Maybe::Known(d) => d,
            Maybe::Unknown(why) => {
                out.push(Block::Note(t(sentence(&words::capital(&why.unknown)))));
                continue;
            }
        };
        out.push(Block::Smaller(format!("News of {}", words::day(d.day))));
        let score = |v: &Maybe<f64>| maybe(v, |v| number(*v, 3));
        let row = |name: &str, s: &dragonfly_sense::tension::Score| {
            vec![
                name.to_string(),
                maybe(&s.verdict, |v| verdict(*v).into()),
                s.articles.to_string(),
                score(&s.usual_articles),
                score(&s.z_count),
                score(&s.z_share),
            ]
        };
        let mut rows: Vec<_> = d.channels.iter().map(|c| row(words::channel(c.channel), &c.score)).collect();
        rows.push(row("Any news about the two", &d.any_event));
        out.push(Block::Table(Table {
            head: head(&["Channel", "The day was", "Articles", "On a usual day", "z by number", "z by share"]),
            rows,
            left: 2,
        }));
        let events: Vec<Text> = d
            .channels
            .iter()
            .filter(|c| c.score.verdict.known().is_some_and(|v| v.is_alarm()))
            .flat_map(|c| c.top_events.iter().take(3))
            .map(|e| {
                let what = format!("{}: {}", line(&e.meaning, 120), host(&e.url));
                vec![Span::Link(what, e.url.clone()), text(format!(", {}", count(e.articles as usize, "article")))]
            })
            .collect();
        if !events.is_empty() {
            out.push(Block::Paragraph(t("Most read behind the spikes, as the machine has understood them:")));
            out.push(Block::List(events));
        }
    }
    out
}

fn party(p: Party) -> String {
    match p {
        Party::Country(c) => words::the(c),
        // Its machine does not tell the two apart.
        Party::Europe => "“Europe” (the European Union and the continent)".into(),
    }
}

fn ends(r: &Range) -> String {
    if r.low == r.high { "exact".into() } else { format!("{} to {}", number(r.low, 3), number(r.high, 3)) }
}

fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |p| p.1);
    line(rest.split(['/', '?', '#']).next().unwrap_or(rest), 80)
}

/// The conditions under which a shock was accepted. Everything that is computed from it hangs on them, so they stand
/// before the first number.
pub fn conditions(s: &PolicyShock) -> Vec<Block> {
    let one = |c: &String| Block::Note(t(line(c, 2000)));
    s.conditions.iter().map(one).collect()
}

/// The numbers of the shock itself, from the answer of `emit_policy_shock`.
pub fn shock_facts(facts: &mut Facts, at: (&str, &serde_json::Value)) {
    facts.add("shock.strength", "how strong the measure is", at, "/shock/magnitude/value", &Show::Exact);
    facts.add("shock.since", "the day from which the measure holds", at, "/shock/timestamp_utc", &Show::Day);
    facts.add("shock.published", "the day on which it was published", at, "/published", &Show::Day);
}

/// The numbers of a day of news.
pub fn news_facts(facts: &mut Facts, day: &Tension, at: (&str, &serde_json::Value)) {
    let id = day.day.to_string().replace('-', "_");
    for (i, c) in day.channels.iter().enumerate() {
        let of = format!("{} on {}", words::channel(c.channel).to_lowercase(), words::day(day.day));
        let mut add = |name: &str, what: &str| {
            let (id, what) = (format!("news.{id}.{}.{name}", c.channel.as_str()), format!("{of}: {what}"));
            facts.add(&id, &what, at, &format!("/channels/{i}/{name}"), &Show::Number);
        };
        add("articles", "articles that speak of a conflict between the two");
        add("usual_articles", "articles on a usual day");
        add("z_count", "z-score by number");
        add("z_share", "z-score by share of all articles");
    }
}

/// Everything that the results say they do not know or take for granted, by the part that says it, each sentence once.
pub fn unknowns(parts: &[(&str, Vec<&str>)]) -> Vec<Block> {
    let parts: Vec<_> = parts.iter().map(|(name, notes)| (*name, vec![(String::new(), notes.clone())])).collect();
    unknowns_of(&parts)
}

/// What a result is about, and what it says it does not know. Without a name it speaks for all under the same heading.
pub type Said<'a> = (String, Vec<&'a str>);

/// The same where several results stand under one heading, such as the searches for two destinations. What all of them say stands
/// there as it is. What only some of them say can be wrong for the others, so it is said for which ones it holds.
pub fn unknowns_of(parts: &[(&str, Vec<Said>)]) -> Vec<Block> {
    const NAMED: usize = 3;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (name, results) in parts {
        let all = results.iter().filter(|(who, _)| !who.is_empty()).count();
        let mut items: Vec<Text> = vec![];
        for n in results.iter().flat_map(|(_, notes)| notes) {
            if !seen.insert(*n) {
                continue;
            }
            let mut by: Vec<String> =
                results.iter().filter(|(_, notes)| notes.contains(n)).map(|(who, _)| who.clone()).collect();
            let said = text(line(n, 800));
            if by.len() >= all || by.iter().any(String::is_empty) {
                items.push(vec![said]);
                continue;
            }
            if by.len() > NAMED + 1 {
                let more = by.len() - NAMED;
                by.truncate(NAMED);
                by.push(format!("{more} more"));
            }
            items.push(vec![Span::Strong(format!("{}: ", and(&by))), said]);
        }
        if !items.is_empty() {
            out.extend((!name.is_empty()).then(|| Block::Smaller((*name).into())));
            out.push(Block::List(items));
        }
    }
    if !out.is_empty() {
        out.insert(0, Block::Heading("What this does not know".into()));
    }
    out
}

/// The part that names every source with its licence.
pub fn sources(all: &[Provenance]) -> Vec<Block> {
    if all.is_empty() {
        return vec![];
    }
    let mut groups: BTreeMap<(&str, &str), Vec<&Provenance>> = BTreeMap::new();
    for p in all {
        groups.entry((&p.source, &p.licence)).or_default().push(p);
    }
    let rows = groups
        .iter()
        .map(|((source, licence), docs)| {
            let days: BTreeSet<_> = docs.iter().map(|d| dragonfly_core::day(d.fetched_at)).collect();
            let (first, last) = (days.first().expect("a group"), days.last().expect("a group"));
            let when = if first == last { first.to_string() } else { format!("{first} to {last}") };
            vec![
                words::source(source),
                line(licence, 300),
                when,
                docs.len().to_string(),
                size(docs.iter().map(|d| d.bytes).sum()),
            ]
        })
        .collect();
    let every = all
        .iter()
        .map(|p| {
            vec![
                Span::Link(line(&p.url, 160), p.url.clone()),
                text(format!(", {}, SHA-256 {}", size(p.bytes), p.sha256)),
            ]
        })
        .collect();
    vec![
        Block::Heading("Where it comes from".into()),
        Block::Table(Table { head: head(&["Source", "Licence", "Fetched", "Documents", "Size"]), rows, left: 3 }),
        Block::More("Every document with its hash".into(), vec![Block::List(every)]),
    ]
}

/// GDELT wants to be named wherever its data are used. It has a file for every quarter of an hour, which would be thousands of
/// lines in the list of documents.
pub fn news_source(days: &[Maybe<Tension>]) -> Option<Block> {
    let known: Vec<&Tension> = days.iter().filter_map(Maybe::known).collect();
    let (first, last) = (known.iter().map(|d| d.day).min()?, known.iter().map(|d| d.day).max()?);
    let first = first.checked_sub(i64::from(known[0].window_days).days()).ok()?;
    let read = if known[0].stream == Stream::English {
        "in English"
    } else {
        "in 65 other languages, translated by a machine"
    };
    Some(Block::Paragraph(vec![
        text("The numbers on the news: events that the machine of "),
        Span::Link("The GDELT Project".into(), "https://www.gdeltproject.org/".into()),
        text(format!(" has read out of articles {read} from {} to {}.", words::day(first), words::day(last))),
    ]))
}

/// What stands on top: the few numbers for somebody who reads nothing else.
pub fn tiles(facts: &Facts, ids: &[(&str, &str)]) -> Block {
    let tile = |(id, label): &(&str, &str)| {
        let f = facts.get(id)?;
        let (value, note) =
            f.text.split_once(" (").map_or((f.text.as_str(), ""), |(v, n)| (v, n.trim_end_matches(')')));
        Some(Tile { label: (*label).into(), value: value.into(), note: note.into() })
    };
    Block::Tiles(ids.iter().filter_map(tile).collect())
}

#[cfg(test)]
pub mod tests {
    use dragonfly_core::world::World;
    use dragonfly_core::{ContagionReport, EvasionAlert, Month, Store, Strength, WatchItem};
    use dragonfly_model::report::Feedback;
    use dragonfly_trace::search::{HalfSeen, Search};
    use dragonfly_trace::trace::{self, Corridor, Traced, YearTotal};
    use serde_json::{Value, json};

    use super::*;
    use crate::doc;

    fn around(v: f64) -> Value {
        json!({"low": v - v.abs() * 0.12, "central": v, "high": v + v.abs() * 0.1})
    }

    /// The shock of the made-up world.
    pub fn shock() -> PolicyShock {
        serde_json::from_value(json!({
            "shock_id": "shk_2025_islands", "timestamp_utc": "2025-07-01T00:00:00Z", "source_country": "USA",
            "target_country": "TKL", "channel": "economic_trade", "instrument": "tariff", "hs_codes": ["854231", "854232"],
            "magnitude": {"type": "ad_valorem_pct", "value": 25.0}, "confidence": 0.9,
            "evidence_urls": ["https://example.org/notice"],
            "evidence": [{"kind": "notice", "quote": "articles of Tokelau, as provided for in subheadings 8542.31 and 8542.32, \
                shall be subject to an additional ad valorem rate of duty of 25 percent",
                "url": "https://example.org/notice", "sha256": "ab".repeat(32)}]
        }))
        .unwrap()
    }

    /// A report on it with the numbers of `data/fixtures/world/expected.json`, rounded, and ranges that are made up.
    pub fn report(mode: &str) -> ContagionReport {
        let industries = [
            ("TKL", "C26", -252.23, -219.92, -21.99, 1100.0),
            ("NFK", "C24", -60.51, 0.0, -43.98, 600.0),
            ("USA", "C26", -15.49, 0.0, -11.0, 700.0),
            ("TKL", "C24", -14.01, 0.0, -11.0, 300.0),
            ("USA", "C24", -1.72, 0.0, 0.0, 300.0),
            ("SPM", "C26", -1.21, 0.0, 0.0, 250.0),
            ("SPM", "C24", -0.13, 0.0, 0.0, 250.0),
        ];
        let ranking: Vec<Value> = industries
            .iter()
            .map(|(e, s, all, first, second, x)| {
                json!({"economy": e, "sector": s, "direct_impact_pct": around(first / x * 100.0),
                    "indirect_impact_pct": around((all - first) / x * 100.0), "total_output_delta": around(*all),
                    "orders": {"first": around(*first), "second": around(*second), "later": around(all - first - second)},
                    "without_double_counting": around(all * 0.98), "dampened": {"unknown": "nobody has looked"}})
            })
            .collect();
        let economy = |e: &str, x: f64, v: f64, p: f64| {
            json!({"economy": e, "output_delta": around(x), "without_double_counting": around(x * 0.98),
                "value_added_delta": around(v), "value_added_pct": around(p)})
        };
        serde_json::from_value(json!({
            "shock_id": "shk_2025_islands", "mode": mode,
            "table": {"name": "the made-up world", "year": 2023, "economies": 5, "sectors": 2, "unit": "MIO_EUR",
                "sha256": "cd".repeat(32)},
            "ranking": ranking,
            "watchlist": [{"hs_code": "854231", "hs_revision": "HS2022", "origin": "TKL", "destination": "USA",
                "likely_intermediaries": ["NIU"], "direct_usd": 24e7, "why": "It is made up."}],
            "absorption_ratio": {"unknown": "nobody has looked"},
            "notes": ["Everything in this world is made up.", "Everything in this world is made up."],
            "sources": [{"source": "figaro", "url": "https://example.org/table", "fetched_at": "2026-12-28T00:00:00Z",
                "sha256": "ef".repeat(32), "bytes": 1234567, "licence": "CC BY 4.0, Eurostat"}],
            "reading": "loss", "together_with": [],
            "total": {"output_delta": around(-345.3), "without_double_counting": around(-338.0),
                "value_added_delta": around(-219.9)},
            "total_dampened": {"unknown": "nobody has looked"},
            "economies": [economy("TKL", -266.2, -180.0, -32.0), economy("NFK", -60.5, -30.0, -9.0),
                economy("USA", -17.2, -9.0, -0.9)],
            "trade_year": 2023,
            "trade": [{"shock_id": "shk_2025_islands", "hs_code": "854231", "hs_revision": "HS2022", "origin": "TKL",
                "destination": "USA", "base_usd": 26e7, "change_pct": around(-67.23), "elasticity": -4.0,
                "how": "A duty of 25 % with an elasticity of -4."}],
            "cuts": [], "hidden": {"share_pct": 12.5, "countries": ["NIU", "VUT"]},
            "bottlenecks": [{"economy": "USA", "sector": "C26", "input": "C26", "lost_pct": around(8.4), "lost": around(21.0)}],
            "prices": [{"economy": "USA", "sector": "C26", "pct": around(2.75)}],
            "benchmarks": [{"name": "Copper", "unit": "USD/t", "before": {"at": "2025-06", "value": 9834.0},
                "after": {"at": "2025-07", "value": 9770.0}, "change_pct": -0.65, "usual_pct": 5.1, "why": "Chips need it."}]
        }))
        .unwrap()
    }

    /// What is true of one search only is not said as if it were true of all.
    #[test]
    fn a_note_says_for_which_result_it_holds() {
        let to = |who: &str, notes: &[&'static str]| (who.to_string(), notes.to_vec());
        let md = |parts: &[(&str, Vec<Said>)]| doc::markdown("x", &unknowns_of(parts));
        let two = md(&[
            ("On the news", vec![to("1 July", &["Machines misread."])]),
            (
                "On the trade",
                vec![
                    to("", &["Trade moves for many reasons."]),
                    to("Cars to Niue", &["Late.", "It did not fall."]),
                    to("Cars to Norfolk", &["Late.", "Machines misread."]),
                ],
            ),
        ]);
        for line in ["- Trade moves for many reasons.", "- Late.", "- **Cars to Niue:** It did not fall."] {
            assert_eq!(two.matches(&format!("\n{line}\n")).count(), 1, "{line}: {two}");
        }
        // Said once above, where it is true of all.
        assert_eq!(two.matches("Machines misread.").count(), 1, "{two}");
        // Of many it names some.
        let many: Vec<Said> = (1..=8).map(|n| to(&format!("Way {n}"), if n < 7 { &["Few."] } else { &[] })).collect();
        assert!(md(&[("", many)]).contains("- **Way 1, Way 2, Way 3 and 3 more:** Few."));
        assert!(unknowns_of(&[("On the news", vec![to("1 July", &[])])]).is_empty());
    }

    /// An alert on the way around, over 18 months of which one is not known.
    pub fn surge() -> EvasionAlert {
        let months: Vec<Month> = "2025-01..2026-06".parse::<dragonfly_core::Period>().unwrap().months().collect();
        let series = |reporter: &str, partner: &str, before: f64, after: f64| {
            let month = |(i, m): (usize, &Month)| {
                let wave = 1.0 + 0.06 * ((i * 7 % 5) as f64 - 2.0);
                let usd = if i == 9 {
                    json!({"unknown": "not published"})
                } else {
                    json!(if i < 6 { before } else { after } * wave)
                };
                json!({"month": m, "usd": usd, "kg": {"unknown": "not reported"}})
            };
            json!({"reporter": reporter, "side": "exporter", "partner": partner, "hs_code": "854231", "valuation": "fob",
                "publisher": "UN Comtrade", "months": months.iter().enumerate().map(month).collect::<Vec<_>>()})
        };
        serde_json::from_value(json!({
            "alert_id": "alr_1", "kind": "intermediary_surge", "shock_id": "shk_2025_islands", "hs_code": "854231",
            "hs_revision": "HS2022", "origin": "TKL", "destination": "USA", "intermediary_country": "NIU",
            "period": "2025-07..2026-06", "mirror_gap_usd": {"unknown": "no mirror was asked for"},
            "z_score_vs_baseline": 58.4, "rerouting_absorption_ratio": 0.4,
            "absorption_range": {"low": 0.3667, "central": 0.4, "high": 0.4}, "strength": "strong",
            "checks": [
                {"name": "second_leg", "passed": true, "detail": "Niue sent 5.5 million USD more on to the United States."},
                {"name": "direct_drop", "passed": {"unknown": "x"}, "detail": "It is not known what was in October."},
                {"name": "weight", "passed": false, "detail": "The weight did not rise with the value."}],
            "tested": 4, "expected_by_chance": 0.05, "first_seen": "2025-08",
            "basis": {"baseline": "2025-01..2025-06", "judged": "2025-07..2026-06", "threshold": 3.0,
                "freight": {"unknown": "no import"}, "others": {"before": 5e4, "after": 5e4},
                "series": [series("TKL", "USA", 2e6, 75e4), series("TKL", "NIU", 17e4, 66e4), series("NIU", "USA", 1e4, 47e4)]},
            "notes": [], "sources": []
        }))
        .unwrap()
    }

    fn whole() -> (Facts, Vec<Block>) {
        let (d, s) = (report("demand"), report("supply"));
        let mut facts = Facts::default();
        for (step, r) in [("demand", &d), ("supply", &s)] {
            report_facts(&mut facts, step, r, (&format!("steps/{step}.json"), &serde_json::to_value(r).unwrap()));
        }
        let mut b = vec![tiles(
            &facts,
            &[
                ("demand.total", "Lost output"),
                ("demand.value_added", "Value added in it"),
                ("demand.TKL_C26.output", "Hit hardest: chips from Tokelau"),
            ],
        )];
        let goods = Goods::default();
        b.extend(what_happened(&shock(), Some(Date::constant(2025, 6, 24)), &goods));
        b.extend(demand(&d, &facts, &goods));
        b.extend(supply(&s, &facts));
        b.extend(prices(&d));
        b.push(Block::Heading("Ways around".into()));
        b.extend(alert(&surge(), true));
        b.extend(markets(&d));
        b.extend(unknowns(&[("", d.notes.iter().map(String::as_str).collect())]));
        b.extend(sources(&d.sources));
        (facts, b)
    }

    #[test]
    fn a_whole_story() {
        let (facts, b) = whole();
        let title = words::headline(&shock());
        let (m, h) = (doc::markdown(&title, &b), doc::html(&title, &b));
        for part in [
            "An extra duty of 25 %, since 1 July 2025. It was published on 24 June 2025. It touches goods from Tokelau to the \
             United States, 2 codes of the Harmonized System (HS2022):\n\n- 854231\n",
            "All industries together produce **345 million EUR (311 to 387)**",
            "| Tokelau | computers and electronics (C26) | 252 |",
            "What this does not know",
        ] {
            assert!(m.contains(part), "{part}\n{m}");
        }
        assert_eq!(m.matches("Everything in this world is made up.").count(), 1, "each note once");
        assert!(h.contains("Tokelau to Niue") && h.contains("not known"));
        assert_eq!(facts.get("demand.TKL_C26.output").unwrap().text, "252 million EUR (227 to 282)");
        assert_eq!(facts.get("demand.trade.854231.TKL_USA.change").unwrap().text, "−67.2 % (−75.3 to −60.5)");
        if let Some(to) = std::env::var_os("DRAGONFLY_SHOW") {
            std::fs::write(std::path::Path::new(&to).join("story.html"), h).unwrap();
            let mut drawn: Vec<Block> =
                b.into_iter().filter(|b| matches!(b, Block::Bars(_) | Block::Lines(_))).collect();
            drawn.reverse();
            let charts = doc::html(&title, &drawn);
            let light = charts.replace("prefers-color-scheme:dark", "prefers-color-scheme:none");
            std::fs::write(std::path::Path::new(&to).join("charts.html"), charts).unwrap();
            std::fs::write(std::path::Path::new(&to).join("charts-light.html"), light).unwrap();
            std::fs::write(std::path::Path::new(&to).join("story.md"), m).unwrap();
        }
    }

    /// A share from nothing to all takes nothing off, and where no strength is known there is no loss of which something is left.
    #[test]
    fn what_is_left_is_said_only_where_it_can_be_told() {
        let range = |low, central, high| Range { low, central, high };
        let part = |r: &ContagionReport, share: Range| {
            let (id, total) = (r.shock_id.clone(), r.total);
            let f = Feedback { shock_id: id, absorption_ratio: share, before: total, after: total, report: r.clone() };
            doc::markdown("x", &feedback(Some(&f), None, &Facts::default()))
        };
        let mut r = report("demand");
        let told = part(&r, range(0.2, 0.3, 0.4));
        assert!(told.contains("## What is left of the loss\n"), "{told}");
        assert!(told.contains("| A year | As if nothing went around | What is left |"), "{told}");
        let not_told = part(&r, range(0.0, 0.0, 1.0));
        assert!(not_told.contains("it cannot be told how much") && !not_told.contains('|'), "{not_told}");
        // The same in a report that stands alone.
        let lost = r.total.output_delta;
        r.absorption_ratio = Maybe::Known(0.0);
        for (left, said) in [(lost.high, "0 % of the lost trade was seen"), (0.0, "it cannot be told how much")] {
            let mut total = r.total;
            total.output_delta = range(lost.low, lost.central, left);
            r.total_dampened = Maybe::Known(total);
            let m = doc::markdown("x", &dampened(&r));
            assert!(m.contains(said), "{m}");
        }
        r.reading = dragonfly_core::Reading::Exposure;
        assert!(part(&r, range(0.2, 0.3, 0.4)).contains("## What still hangs on it\n"));
    }

    #[test]
    fn every_claim_stands_beside_the_words_that_bear_it_out() {
        let c = |claim: &str, words: &str| Check { claim: claim.into(), words: words.into(), place: "Annex A".into() };
        let checks = [
            c("target_country: TKL, as one of all countries", "from any country"),
            c("hs_codes: 854231", "8542.31 | **processors**"),
            c("magnitude: 25 % on top", "25 percent"),
            c("evidence: ofac_sdn entry 1", "x"),
            c("timestamp_utc: 2025-07-01", "on or after July 1, 2025"),
            Check { place: "https://example.org/2025-99001".into(), ..c("source_country: USA", "Notice 2025-99001") },
            c("something else", "x"),
        ];
        let m = doc::markdown("x", &borne_out(&checks));
        for part in [
            "| At whom it is aimed: Tokelau, as one of all countries | from any country | Annex A |",
            r"| Goods: 854231 | 8542.31 \| \*\*processors\*\* | Annex A |",
            "| How strong: 25 % on top |",
            r"| On a list: ofac\_sdn entry 1 |",
            "| Since: 1 July 2025 | on or after July 1, 2025 |",
            "| Who took the measure: United States | Notice 2025-99001 | what the journal says about it |",
            "| something else |",
        ] {
            assert!(m.contains(part), "{part}\n{m}");
        }
        assert!(borne_out(&[]).is_empty());
    }

    fn show(name: &str, title: &str, b: &[Block]) -> String {
        if let Some(to) = std::env::var_os("DRAGONFLY_SHOW") {
            std::fs::write(std::path::Path::new(&to).join(format!("{name}.html")), doc::html(title, b)).unwrap();
            std::fs::write(std::path::Path::new(&to).join(format!("{name}.md")), doc::markdown(title, b)).unwrap();
            let window = crate::terminal::Terminal { width: 100, styled: false };
            std::fs::write(std::path::Path::new(&to).join(format!("{name}.txt")), window.show(b)).unwrap();
        }
        doc::markdown(title, b)
    }

    #[test]
    fn what_trade_did_in_the_made_up_world() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(d.path()).unwrap();
        let world = World::new(&store);
        let item = |code: &str| {
            serde_json::from_value::<WatchItem>(json!({"hs_code": code, "hs_revision": "HS2022", "origin": "TKL",
                "destination": "USA", "likely_intermediaries": ["NIU", "NFK"], "direct_usd": 24e7, "why": "It is made up."}))
            .unwrap()
        };
        let items = [item("854232"), item("854231")];
        let r = trace::watch(&store, &world, &shock(), &items, None).unwrap();
        let mut facts = Facts::default();
        trace_facts(&mut facts, &r, ("steps/05-trace.json", &serde_json::to_value(&r).unwrap()));
        let m = show("ways", "Where the goods went", &traced(&r, &facts, &Goods::default()));
        for part in [
            "about goods from Tokelau to the United States",
            "| 854231 | Niue (strong) |",
            "| 854232 | Nothing unusual |",
            "**Through Niue: it suddenly gets more.** Strong: every check",
            "|  |  |\n| --- | --- |\n| Judged months |",
            "| To be seen since | the numbers of August 2025 |",
        ] {
            assert!(m.contains(part), "{part}\n{m}");
        }
        assert!(facts.get("trace.854231.TKL_USA.NIU.absorption").unwrap().text.starts_with("40 %"));
        let absorbed = &facts.get("trace.absorption").unwrap().text;
        let central = r.absorption_range.known().unwrap().central;
        assert!(absorbed.starts_with(&crate::format::percent(central * 100.0)), "{absorbed}");
        // A country that publishes nothing can hide what came back. Then the reason stands where the share would.
        let mut hidden = r.clone();
        for s in &mut hidden.searches {
            s.absorption_range = Maybe::unknown("NRU publishes nothing and sold USA clearly more than before.");
        }
        let m = show("hidden-ways", "Where the goods went", &traced(&hidden, &facts, &Goods::default()));
        let said = "How much of the lost trade came back this way is not known: NRU publishes nothing and sold USA clearly more \
                    than before.\n";
        assert_eq!(m.matches(said).count(), hidden.searches.iter().filter(|s| s.direct.fell).count(), "{m}");
        // Weak signs are no findings: nobody reads their names beside those that passed every check.
        let mut doubtful = r.clone();
        for a in doubtful.searches.iter_mut().flat_map(|s| &mut s.alerts) {
            a.strength = Strength::Weak;
        }
        let blocks = traced(&doubtful, &facts, &Goods::default());
        let m = show("weak-ways", "Where the goods went", &blocks);
        assert!(m.contains("| 854231 | Nothing clear, 1 weak sign |") && !m.contains("Through Niue"), "{m}");
        assert!(doc::html("x", &blocks).contains("weak signs, no finding"), "the surge and the gap");
        // From nothing to all: the number in the middle would look like a finding.
        let mut anything = r.clone();
        let wide = Maybe::Known(Range { low: 0.0, central: 0.0, high: 1.0 });
        anything.absorption_range = wide.clone();
        for s in &mut anything.searches {
            s.absorption_range = wide.clone();
        }
        let m = show("any-ways", "Where the goods went", &traced(&anything, &facts, &Goods::default()));
        assert_eq!(m.matches("USD | cannot be told |").count(), anything.searches.len(), "{m}");
        assert!(m.contains("came back this way cannot be told: it can be nothing") && !m.contains("0 to 100"), "{m}");
        assert!(
            m.contains("cannot be told: by the trade statistics it can be nothing, and it can be all of it."),
            "{m}"
        );
        assert!(!m.contains("came back through third countries, as far as"), "{m}");
        // Unknown stays unknown, and nothing in the text turns it into a number.
        let none = trace::watch(&store, &world, &shock(), &[], None).unwrap();
        let mut facts = Facts::default();
        trace_facts(&mut facts, &none, ("steps/05-trace.json", &serde_json::to_value(&none).unwrap()));
        let m = show("no-ways", "Where the goods went", &traced(&none, &facts, &Goods::default()));
        assert!(m.contains("is not known: nothing could be searched for."), "{m}");
        assert_eq!(facts.get("trace.absorption").unwrap().text, "not known");
    }

    /// The picture of the README is the chart that the program draws of the made-up world, with its legend inside. To draw it anew:
    /// `DRAGONFLY_DRAW=1 cargo test -p dragonfly the_picture_of_the_readme`.
    #[test]
    fn the_picture_of_the_readme_is_what_the_program_draws() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(d.path()).unwrap();
        let world = World::new(&store);
        let item =
            serde_json::from_value::<WatchItem>(json!({"hs_code": "854231", "hs_revision": "HS2022", "origin": "TKL",
            "destination": "USA", "likely_intermediaries": ["NIU"], "direct_usd": 24e7, "why": "It is made up."}));
        let r = trace::watch(&store, &world, &shock(), &[item.unwrap()], None).unwrap();
        let page = doc::html("x", &traced(&r, &Facts::default(), &Goods::default()));
        let between = |from: &str, to: &str| {
            let rest = &page[page.find(from).expect("a chart") + from.len()..];
            rest[..rest.find(to).expect("an end")].to_string()
        };
        // What moves under the pointer has no place in a picture.
        let mut chart = between("class=\"chart\">", "</svg>");
        chart.truncate(chart.find("<g class=\"at\"").expect("something to point at"));
        let (mut legend, mut x) = (String::new(), 52);
        for (k, name) in
            ["Tokelau to the United States", "Tokelau to Niue", "Niue to the United States"].iter().enumerate()
        {
            let (line, begins) = (x + 18, x + 24);
            legend += &format!(
                "<line class=\"s{k} line\" x1=\"{x}\" x2=\"{line}\" y1=\"48\" y2=\"48\"/><text class=\"soft\" x=\"{begins}\" \
                 y=\"52\">{name}</text>\n"
            );
            x += 50 + 7 * name.len();
        }
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 760 350\" class=\"chart\" font-family=\"system-ui, \
             sans-serif\">\n<style>{}</style>\n<rect width=\"760\" height=\"350\" rx=\"8\" fill=\"var(--ground)\"/>\n<text \
             x=\"16\" y=\"26\" font-size=\"14\" font-weight=\"600\">Processors (854231) in USD a month, in the made-up \
             world</text>\n{legend}<g transform=\"translate(0 62)\">{chart}</g>\n</svg>\n",
            crate::chart::STYLE
        );
        assert_eq!(svg.matches(" line\" d=").count(), 3, "three lines: {svg}");
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/pictures/way-around.svg");
        if std::env::var_os("DRAGONFLY_DRAW").is_some() {
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, &svg).unwrap();
        }
        assert_eq!(
            std::fs::read_to_string(&file).unwrap_or_default(),
            svg,
            "docs/pictures/way-around.svg is old: see above how to draw it anew"
        );
    }

    /// What is not known looks like nothing as soon as somebody leaves it out.
    #[test]
    fn nothing_unusual_is_only_said_where_somebody_could_be_seen() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(d.path()).unwrap();
        let world = World::new(&store);
        let found = |code: &str| {
            let item = json!({"hs_code": code, "hs_revision": "HS2022", "origin": "TKL", "destination": "USA",
                "likely_intermediaries": ["NIU"], "direct_usd": 24e7, "why": "It is made up."});
            trace::watch(&store, &world, &shock(), &[serde_json::from_value(item).unwrap()], None).unwrap()
        };
        let (calm, alarm) = (found("854232"), found("854231"));
        let told = |r: &Traced, change: &dyn Fn(&mut Search)| {
            let mut r = r.clone();
            r.searches.iter_mut().for_each(change);
            doc::markdown("x", &traced(&r, &Facts::default(), &Goods::default()))
        };
        let m = told(&calm, &|_| ());
        assert!(m.contains("| 854232 | Nothing unusual |") && m.contains("No way around was found."), "{m}");
        let nobody = |s: &mut Search| (s.tested, s.without_trade) = (0, 0);
        let half = |s: &mut Search, all: &[&str]| {
            let one = |c: &&str| HalfSeen {
                country: c.parse().unwrap(),
                before_usd: 1e6,
                after_usd: 3e6,
                z_score_vs_baseline: Maybe::Known(9.0),
                share_of_drop: 0.2,
                series: s.direct.series.clone(),
            };
            s.half_seen = all.iter().map(one).collect();
        };
        type Change<'a> = &'a dyn Fn(&mut Search);
        let cases: [(&Traced, Change, &str); 5] = [
            (&calm, &nobody, "Not known"),
            (&calm, &|s| s.direct.after_usd = s.direct.before_usd, "The direct trade did not fall"),
            (&calm, &|s| half(s, &["NRU"]), "Perhaps Nauru, which does not publish what it bought"),
            (
                &calm,
                &|s| {
                    nobody(s);
                    half(s, &["NRU", "NFK", "VUT", "FJI", "WSM"]);
                },
                "Perhaps Nauru, Norfolk Island, Vanuatu and 2 more, which do not publish what they bought",
            ),
            (&alarm, &|s| half(s, &["NRU"]), "Niue (strong), and perhaps Nauru, which does not publish what it bought"),
        ];
        for (r, change, cell) in cases {
            let m = told(r, change);
            assert!(m.contains(&format!("| {cell} |")) && !m.to_lowercase().contains("nothing unusual"), "{cell}: {m}");
        }
        // A share without what chance gives is one of which nobody can tell whether it is large, and that is said.
        let m = told(&alarm, &|s| s.by_chance = Maybe::unknown("it was measured for 12 months at most."));
        let said = "Share of the lost trade that came back this way: ";
        assert!(
            m.contains(said) && m.contains("chance alone gives is not known: it was measured for 12 months at most.\n"),
            "{m}"
        );
        // An alert that is gone when the numbers end a month earlier.
        let m = told(&alarm, &|s| {
            s.alerts.iter_mut().for_each(|a| a.first_seen = Maybe::unknown("it is not found again"));
        });
        assert_eq!(m.matches("| To be seen since | not known: it is not found again |").count(), 1, "{m}");
    }

    #[test]
    fn a_corridor_leaves_out_only_what_is_known_to_be_nothing() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(d.path()).unwrap();
        let world = World::new(&store);
        let (good, tokelau, america) = ("854231".parse().unwrap(), "TKL".parse().unwrap(), "USA".parse().unwrap());
        let way = trace::corridor(&store, &world, good, tokelau, america, "2025".parse().unwrap()).unwrap();
        assert_eq!(way.series.len(), 4);
        let text = |c: &Corridor| doc::markdown("x", &corridor(c, &Goods::default()));
        // For some of the four ways all months are this.
        let with = |ways: std::ops::Range<usize>, usd: Maybe<f64>| {
            let mut c = way.clone();
            c.series[ways].iter_mut().flat_map(|s| &mut s.months).for_each(|m| m.usd = usd.clone());
            c.years.clear();
            c
        };
        let row = |cells: [&str; 4]| format!("| 2025-07 | {} |", cells.join(" | "));
        let unknown = Maybe::unknown("nobody has published it");
        let m = text(&with(0..4, unknown.clone()));
        assert!(m.contains(&row(["not known"; 4])) && !m.contains("neither reports"), "{m}");
        let m = text(&with(0..3, unknown));
        assert!(m.contains(&row(["not known", "not known", "not known", "12,720,000"])), "{m}");
        assert!(!m.contains("Left out"), "{m}");
        let nothing = with(0..4, Maybe::Known(0.0));
        let m = text(&nothing);
        assert!(m.contains("neither reports any in this good with the other") && !m.contains("| 2025-07 |"), "{m}");
        let m = text(&with(0..3, Maybe::Known(0.0)));
        assert!(m.contains("| 2025-07 | 12,720,000 |"), "{m}");
        let left = "shows nothing: what Tokelau sent to the United States, what Tokelau got from the United States and what the \
                    United States sent to Tokelau.";
        assert!(m.contains(left), "{m}");
        // The yearly data can have what the months do not.
        let mut corrected = nothing;
        let s = &corrected.series[0];
        let (reporter, side, partner) = (s.reporter, s.side, s.partner);
        let (usd, months_usd) = (Maybe::Known(5e6), Maybe::Known(0.0));
        corrected.years = vec![YearTotal { year: 2025, reporter, side, partner, usd, months_usd }];
        let m = text(&corrected);
        assert!(m.contains("| TKL: sent to USA | 2025 | 5,000,000 | 0 |") && !m.contains("neither reports"), "{m}");
    }

    #[test]
    fn a_corridor_and_a_gap() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(d.path()).unwrap();
        let world = World::new(&store);
        let c = |s: &str| s.parse().unwrap();
        let way =
            trace::corridor(&store, &world, "854231".parse().unwrap(), c("TKL"), c("USA"), "2025".parse().unwrap());
        let m = show("corridor", "x", &corridor(&way.unwrap(), &Goods::default()));
        assert!(m.contains("| 2025-07 | 12,000,000 | 12,720,000 |"), "{m}");
        let gap = |to: &str| {
            let p = "2026-01..2026-06".parse().unwrap();
            trace::mirror(&store, &world, "854231".parse().unwrap(), c("TKL"), c(to), p).unwrap()
        };
        let m = show("gap", "x", &discrepancy(&gap("NIU"), &Goods::default()));
        assert!(m.contains("Freight cannot explain the difference."), "{m}");
        let m = show("no-gap", "x", &discrepancy(&gap("USA"), &Goods::default()));
        assert!(m.contains("Freight can explain the difference, or it does not last."), "{m}");
    }
}
