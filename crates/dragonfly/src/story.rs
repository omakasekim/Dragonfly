//! What a run has found, told in sentences, tables and charts.
//!
//! Every sentence here was written by hand beforehand. The program puts in names and numbers of the run, and leaves a part
//! out only if there is nothing in it; what could not be computed is said together with the reason.

use std::collections::{BTreeMap, BTreeSet};

use dragonfly_core::{
    AlertKind, ContagionReport, Date, EvasionAlert, Evidence, Hs6, Impact, Maybe, Mode, Month, PolicyShock, Provenance,
    Range, Reading, Side, TradeSeries,
};
use dragonfly_sense::tension::{Tension, Verdict};

use crate::chart::{Bar, Line};
use crate::doc::{Bars, Block, Lines, Span, Table, Text, Tile, t};
use crate::facts::{Facts, Show};
use crate::format::{self, maybe, number, percent};
use crate::text::{and, count, line, size};
use crate::words::{self, the};

/// How many rows of a long table stand in a brief. The files of the run have all of them.
const ROWS: usize = 10;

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

/// `million EUR` for `MIO_EUR`.
fn unit(table: &str) -> String {
    match table {
        "MIO_EUR" => "million EUR".into(),
        "MIO_USD" => "million USD".into(),
        other => other.into(),
    }
}

fn goods(codes: &[Hs6]) -> String {
    let all: Vec<String> = codes.iter().take(12).map(Hs6::to_string).collect();
    if codes.len() > all.len() { format!("{} and {} more", all.join(", "), codes.len() - all.len()) } else { and(&all) }
}

/// The part that says what was done, by whom, and where that can be read.
pub fn what_happened(s: &PolicyShock, published: Option<Date>) -> Vec<Block> {
    let when = words::day(dragonfly_core::day(s.timestamp_utc));
    let mut first = format!(
        "{}, since {when}. It touches {}: {} {} of the Harmonized System ({}).",
        words::capital(&words::measure(s)),
        words::touched(s),
        if s.hs_codes.len() == 1 { "code" } else { "codes" },
        goods(&s.hs_codes),
        s.revision()
    );
    if let Some(day) = published {
        first.push_str(&format!(" It was published on {}.", words::day(day)));
    }
    let mut out = vec![Block::Heading("What happened".into()), Block::Paragraph(t(first))];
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
            first.country_a.name(),
            first.country_b.name(),
            first.window_days,
            dragonfly_sense::tension::THRESHOLD,
            dragonfly_sense::tension::FEW,
        ))));
    }
    for d in days {
        let d = match d {
            Maybe::Known(d) => d,
            Maybe::Unknown(why) => {
                out.push(Block::Note(t(format!("A day could not be judged. {}", words::capital(&why.unknown)))));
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

fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |p| p.1);
    line(rest.split(['/', '?', '#']).next().unwrap_or(rest), 80)
}

/// Whether a report speaks of less output or of more, and with which words.
struct Way {
    less: bool,
    exposed: bool,
}

impl Way {
    fn of(r: &ContagionReport) -> Way {
        Way { less: r.total.output_delta.central <= 0.0, exposed: r.reading == Reading::Exposure }
    }

    fn noun(&self) -> &'static str {
        match (self.exposed, self.less) {
            (true, _) => "Exposed output",
            (false, true) => "Lost output",
            (false, false) => "Gained output",
        }
    }

    /// A change of output as an amount: what is lost is positive if the report speaks of losses.
    fn amount(&self, r: &Range) -> Range {
        if self.less { Range { low: -r.high, central: -r.central, high: -r.low } } else { *r }
    }

    fn show(&self, unit: &str) -> Show {
        if self.less { Show::LostTable(unit.into()) } else { Show::Table(unit.into()) }
    }

    fn show_percent(&self) -> Show {
        if self.less { Show::LostPercent } else { Show::Percent }
    }
}

fn ends(r: &Range) -> String {
    if r.low == r.high { "exact".into() } else { format!("{} to {}", number(r.low, 4), number(r.high, 4)) }
}

/// The numbers of a report that a text may use. `step` is `demand` or `supply`.
pub fn report_facts(facts: &mut Facts, step: &str, r: &ContagionReport, at: (&str, &serde_json::Value)) {
    let way = Way::of(r);
    let (noun, unit) = (way.noun().to_lowercase(), &r.table.unit);
    let mode = match r.mode {
        Mode::Demand => "of the suppliers",
        Mode::Supply => "of those who use the goods",
    };
    let mut add = |id: &str, what: String, pointer: &str, show: &Show| {
        facts.add(&format!("{step}.{id}"), &what, at, pointer, show);
    };
    let money = way.show(unit);
    add("total", format!("{noun} of all industries {mode} together"), "/total/output_delta", &money);
    add(
        "total_once",
        "the same, with the lost deliveries taken out of the table so that nothing counts twice".into(),
        "/total/without_double_counting",
        &money,
    );
    add(
        "value_added",
        "value added in it: wages, profits and taxes on production".into(),
        "/total/value_added_delta",
        &money,
    );
    for (i, e) in r.economies.iter().take(ROWS).enumerate() {
        let (id, name) = (e.economy.to_string(), e.economy.name());
        add(&format!("{id}.output"), format!("{noun} of {name}"), &format!("/economies/{i}/output_delta"), &money);
        add(
            &format!("{id}.value_added"),
            format!("value added in it, {name}"),
            &format!("/economies/{i}/value_added_delta"),
            &money,
        );
        add(
            &format!("{id}.value_added_share"),
            format!("the same as a share of all value added of {name}"),
            &format!("/economies/{i}/value_added_pct"),
            &way.show_percent(),
        );
    }
    for (i, x) in r.ranking.iter().take(ROWS).enumerate() {
        let id = format!("{}_{}", x.economy, x.sector.code().replace('-', "_"));
        let who = words::who(&x.economy, &x.sector);
        add(&format!("{id}.output"), format!("{noun}, {who}"), &format!("/ranking/{i}/total_output_delta"), &money);
        for (part, what) in [("direct", "first step"), ("indirect", "all further steps")] {
            add(
                &format!("{id}.{part}"),
                format!("{noun} in the {what} as a share of its whole output, {who}"),
                &format!("/ranking/{i}/{part}_impact_pct"),
                &way.show_percent(),
            );
        }
    }
    for (i, c) in r.trade.iter().take(ROWS).enumerate() {
        let id = format!("trade.{}.{}_{}", c.hs_code, c.origin, c.destination);
        let what = format!("{} from {} to {}", c.hs_code, the(c.origin), the(c.destination));
        let base = format!("{what}: worth of this trade in {}", r.trade_year);
        add(&format!("{id}.base"), base, &format!("/trade/{i}/base_usd"), &Show::Usd);
        add(
            &format!("{id}.change"),
            format!("{what}: change of this trade"),
            &format!("/trade/{i}/change_pct"),
            &Show::Percent,
        );
    }
    for (i, b) in r.bottlenecks.iter().take(ROWS).enumerate() {
        let id =
            format!("scarce.{}_{}.{}", b.economy, b.sector.code().replace('-', "_"), b.input.code().replace('-', "_"));
        let what = format!(
            "how much of the {} that {} buys is missing",
            b.input.name().unwrap_or(b.input.code()),
            words::who(&b.economy, &b.sector)
        );
        add(&id, what, &format!("/bottlenecks/{i}/lost_pct"), &Show::Percent);
    }
    for (i, p) in r.prices.iter().take(ROWS).enumerate() {
        let id = format!("price.{}_{}", p.economy, p.sector.code().replace('-', "_"));
        let what = format!("how much dearer it gets if all pass the duty on: {}", words::who(&p.economy, &p.sector));
        add(&id, what, &format!("/prices/{i}/pct"), &Show::Percent);
    }
    add(
        "hidden",
        "share of it that falls on groups of countries that the table does not take apart".into(),
        "/hidden/share_pct",
        &Show::Percent,
    );
}

fn ranking(r: &ContagionReport, way: &Way) -> Block {
    let unit = unit(&r.table.unit);
    let title = format!("{}, {unit}", way.noun());
    let share = |v: &Maybe<Range>| maybe(v, |v| number(way.amount(v).central, 3));
    let bar = |x: &Impact| {
        let a = way.amount(&x.total_output_delta);
        // The code of the country where its name would not leave room for the industry.
        let whole = words::who(&x.economy, &x.sector);
        let fits = whole.chars().count() <= 36;
        let name = if fits { whole } else { format!("{}: {}", x.economy, x.sector.name().unwrap_or(x.sector.code())) };
        Bar {
            name,
            low: a.low.max(0.0),
            central: a.central.max(0.0),
            high: a.high.max(0.0),
            label: number(a.central, 4),
            more: vec![
                (x.economy.name().into(), "economy".into()),
                (ends(&a), "lowest to highest".into()),
                (share(&x.direct_impact_pct), "first step, % of its output".into()),
                (share(&x.indirect_impact_pct), "further steps, % of its output".into()),
            ],
        }
    };
    let row = |x: &Impact| {
        let a = way.amount(&x.total_output_delta);
        vec![
            x.economy.name().to_string(),
            words::industry(&x.sector),
            number(a.central, 4),
            ends(&a),
            share(&x.direct_impact_pct),
            share(&x.indirect_impact_pct),
            number(way.amount(&x.without_double_counting).central, 4),
        ]
    };
    let head = vec![
        "Economy".into(),
        "Industry".into(),
        title.clone(),
        "Lowest to highest".into(),
        "First step, % of its output".into(),
        "Further steps, %".into(),
        "If nothing counts twice".into(),
    ];
    let some = || r.ranking.iter().take(ROWS);
    Block::Bars(Bars {
        title,
        rows: some().map(bar).collect(),
        table: Table { head, rows: some().map(row).collect(), left: 2 },
    })
}

/// The part on those who sell less because the buyers buy less.
pub fn demand(r: &ContagionReport, facts: &Facts) -> Vec<Block> {
    let way = Way::of(r);
    let verb = if way.less { "less" } else { "more" };
    let mut out = vec![Block::Heading(format!("Who sells {verb}"))];
    let sentence = if way.exposed {
        vec![
            text(
                "The notice does not say how strong the measure is, so nobody can say what will be lost. What hangs on the \
                  trade that it could stop is output of ",
            ),
            fact(facts, "demand.total"),
            text(", with "),
            fact(facts, "demand.value_added"),
            text(" of wages, profits and taxes in it."),
        ]
    } else {
        vec![
            text("All industries together produce "),
            fact(facts, "demand.total"),
            text(format!(" {verb}, with ")),
            fact(facts, "demand.value_added"),
            text(
                " of wages, profits and taxes in it. If the lost deliveries are taken out of the table, so that nothing \
                  counts twice, it is ",
            ),
            fact(facts, "demand.total_once"),
            text("."),
        ]
    };
    out.push(Block::Paragraph(sentence));
    out.push(Block::Paragraph(t(format!(
        "This is what the model says from the table \"{}\" for {}, which has {} economies with {} industries each. It is \
         computed, not measured. In brackets stand the lowest and the highest value that the sources allow.",
        r.table.name, r.table.year, r.table.economies, r.table.sectors,
    ))));
    let trade: Vec<Vec<String>> = r
        .trade
        .iter()
        .take(ROWS)
        .map(|c| {
            vec![
                format!("{} from {} to {}", c.hs_code, the(c.origin), the(c.destination)),
                maybe(&c.base_usd, |v| format::money(*v, "USD")),
                maybe(&c.change_pct, |r| format::range(r, percent)),
                c.elasticity.map_or("none".into(), |e| number(e, 3)),
            ]
        })
        .collect();
    if !trade.is_empty() {
        out.push(Block::Smaller("The trade that it touches".into()));
        out.push(Block::Table(Table {
            head: vec!["Goods".into(), format!("Worth in {}", r.trade_year), "Change".into(), "Elasticity".into()],
            rows: trade,
            left: 1,
        }));
        let mut hows: Vec<&str> = Vec::new();
        for c in r.trade.iter().take(ROWS) {
            if !hows.contains(&c.how.as_str()) {
                hows.push(&c.how);
            }
        }
        out.push(Block::More(
            "How each change was computed".into(),
            vec![Block::List(hows.into_iter().map(t).collect())],
        ));
    }
    if !r.ranking.is_empty() {
        out.push(Block::Smaller(format!("The industries that {}", if way.less { "lose most" } else { "gain most" })));
        out.push(ranking(r, &way));
    }
    let economies: Vec<Vec<String>> = r
        .economies
        .iter()
        .take(ROWS)
        .map(|e| {
            let v = way.amount(&e.value_added_delta);
            vec![
                e.economy.name().into(),
                number(v.central, 4),
                ends(&v),
                maybe(&e.value_added_pct, |p| number(way.amount(p).central, 3)),
                number(way.amount(&e.output_delta).central, 4),
            ]
        })
        .collect();
    if !economies.is_empty() {
        out.push(Block::Smaller("By economy".into()));
        out.push(Block::Table(Table {
            head: vec![
                "Economy".into(),
                format!("Value added, {}", unit(&r.table.unit)),
                "Lowest to highest".into(),
                "% of all its value added".into(),
                format!("{}, {}", way.noun(), unit(&r.table.unit)),
            ],
            rows: economies,
            left: 1,
        }));
    }
    if !r.hidden.countries.is_empty() {
        let names: Vec<String> = r.hidden.countries.iter().take(12).map(|c| the(*c)).collect();
        out.push(Block::Paragraph(vec![
            text("The table does not name every country. "),
            fact(facts, "demand.hidden"),
            text(format!(
                " of all this falls on groups. {} trade these goods too, and stand in such a group.",
                words::capital(&and(&names))
            )),
        ]));
    }
    out
}

/// The part on those who lack the goods.
pub fn supply(r: &ContagionReport, facts: &Facts) -> Vec<Block> {
    let way = Way::of(r);
    let mut out = vec![
        Block::Heading("Who lacks the goods".into()),
        Block::Paragraph(vec![
            text(
                "Along the forward links, from those who buy the goods to those who buy what is made of them, hangs output \
                  of ",
            ),
            fact(facts, "supply.total"),
            text(
                ". Read this as an exposure and not as a forecast: it takes for granted that nobody finds a replacement, and \
                  this way of computing (Ghosh) is disputed.",
            ),
        ]),
    ];
    if !r.ranking.is_empty() {
        out.push(ranking(r, &way));
    }
    let rows: Vec<Vec<String>> = r
        .bottlenecks
        .iter()
        .take(ROWS)
        .map(|b| {
            vec![
                words::who(&b.economy, &b.sector),
                words::industry(&b.input),
                number(b.lost_pct.central, 3),
                ends(&b.lost_pct),
                number(b.lost.central, 4),
            ]
        })
        .collect();
    if !rows.is_empty() {
        out.push(Block::Smaller("What becomes scarce for whom".into()));
        out.push(Block::Table(Table {
            head: vec![
                "Buyer".into(),
                "Input".into(),
                "Missing, % of all it gets".into(),
                "Lowest to highest".into(),
                format!("Missing, {}", unit(&r.table.unit)),
            ],
            rows,
            left: 2,
        }));
    }
    out
}

/// The part on prices: only a duty has one.
pub fn prices(r: &ContagionReport) -> Vec<Block> {
    if r.prices.is_empty() {
        return vec![];
    }
    let row = |p: &dragonfly_core::PriceImpact| {
        vec![p.economy.name().into(), words::industry(&p.sector), number(p.pct.central, 3), ends(&p.pct)]
    };
    vec![
        Block::Heading("What gets dearer".into()),
        Block::Paragraph(t(
            "How much the price of an industry's products rises if everybody passes the duty on in full. Whoever does not, pays \
             it out of the profit.",
        )),
        Block::Table(Table {
            head: head(&["Economy", "Industry", "Dearer by, %", "Lowest to highest"]),
            rows: r.prices.iter().take(ROWS).map(row).collect(),
            left: 2,
        }),
    ]
}

/// The part on what the markets did at that time.
pub fn markets(r: &ContagionReport) -> Vec<Block> {
    if r.benchmarks.is_empty() {
        return vec![];
    }
    let row = |b: &dragonfly_core::Benchmark| {
        vec![
            b.name.clone(),
            format!("{} {} ({})", number(b.before.value, 5), b.unit, b.before.at),
            format!("{} ({})", number(b.after.value, 5), b.after.at),
            number(b.change_pct, 3),
            maybe(&b.usual_pct, |v| number(*v, 3)),
        ]
    };
    vec![
        Block::Heading("What the markets did".into()),
        Block::Paragraph(t(
            "To be held beside the model. Many things move a price, so this proves nothing, neither for nor against it.",
        )),
        Block::Table(Table {
            head: head(&["What", "Before", "After", "Change, %", "Usual change in that time, %"]),
            rows: r.benchmarks.iter().map(row).collect(),
            left: 1,
        }),
        Block::More(
            "What each has to do with it".into(),
            vec![Block::List(r.benchmarks.iter().map(|b| t(format!("{}: {}", b.name, b.why))).collect())],
        ),
    ]
}

fn way_of(s: &TradeSeries) -> String {
    match s.side {
        Side::Exporter => format!("{} to {}", s.reporter.name(), s.partner.name()),
        Side::Importer => format!("{} from {}", s.reporter.name(), s.partner.name()),
    }
}

/// The first three series of an alert as lines over the months, with the month of the measure.
fn months(a: &EvasionAlert, since: Month) -> Option<Block> {
    let series: Vec<&TradeSeries> = a.basis.series.iter().filter(|s| !s.months.is_empty()).take(3).collect();
    let first = series.iter().filter_map(|s| s.period()).map(|p| p.first()).min()?;
    let last = series.iter().filter_map(|s| s.period()).map(|p| p.last()).max()?;
    let all: Vec<Month> = dragonfly_core::Period::new(first, last)?.months().collect();
    let lines = series
        .iter()
        .map(|s| Line {
            name: way_of(s),
            points: all.iter().map(|m| s.at(*m).and_then(|m| m.usd.known().copied())).collect(),
        })
        .collect();
    Some(Block::Lines(Lines {
        title: format!("{} in USD a month, as reported", a.hs_code),
        steps: all.iter().map(Month::to_string).collect(),
        lines,
        mark: all.iter().position(|m| *m == since).map(|i| (i, "the measure".into())),
        show: |v| format::money(v, "USD"),
    }))
}

/// The part on one alert.
pub fn alert(a: &EvasionAlert, since: Month) -> Vec<Block> {
    let way = match a.intermediary_country {
        Some(c) => format!("{} from {} to {} through {}", a.hs_code, the(a.origin), the(a.destination), the(c)),
        None => format!("{} from {} to {}", a.hs_code, the(a.origin), the(a.destination)),
    };
    let mut out = vec![
        Block::Smaller(way),
        Block::Paragraph(vec![
            Span::Strong(format!("{}.", words::alert(a.kind))),
            text(format!(" {}.", words::capital(words::strength(a.strength)))),
        ]),
    ];
    let mut rows = vec![vec!["Judged against".into(), format!("{} against {}", a.basis.judged, a.basis.baseline)]];
    rows.push(vec!["Standard deviations above the usual".into(), maybe(&a.z_score_vs_baseline, |z| number(*z, 3))]);
    if a.kind == AlertKind::IntermediarySurge {
        rows.push(vec![
            "Share of the lost direct trade that came back this way".into(),
            maybe(&a.rerouting_absorption_ratio, |r| percent(r * 100.0)),
        ]);
        rows.push(vec![
            "Lowest to highest".into(),
            maybe(&a.absorption_range, |r| format!("{} to {}", percent(r.low * 100.0), percent(r.high * 100.0))),
        ]);
    }
    let gap = |r: &Range| format::range(r, |v| format::money(v, "USD"));
    rows.push(vec!["What one side reports and the other does not".into(), maybe(&a.mirror_gap_usd, gap)]);
    rows.push(vec![
        "Countries looked at in this search, and false alarms to expect".into(),
        format!("{}, {}", a.tested, maybe(&a.expected_by_chance, |v| number(*v, 2))),
    ]);
    out.push(Block::Table(Table { head: head(&["", "Value"]), rows, left: 1 }));
    out.extend(months(a, since));
    if !a.checks.is_empty() {
        out.push(Block::Paragraph(t("What was asked of it:")));
        out.push(Block::List(
            a.checks
                .iter()
                .map(|c| {
                    let answer = match c.passed.known() {
                        Some(true) => "speaks for it",
                        Some(false) => "speaks against it",
                        None => "not known",
                    };
                    vec![Span::Strong(format!("{answer}: ")), text(line(&c.detail, 600))]
                })
                .collect(),
        ));
    }
    out
}

/// Everything that the results say they do not know, each sentence once.
pub fn unknowns<'a>(notes: impl IntoIterator<Item = &'a str>) -> Vec<Block> {
    let mut seen = BTreeSet::new();
    let items: Vec<Text> = notes.into_iter().filter(|n| seen.insert(*n)).map(|n| t(line(n, 800))).collect();
    if items.is_empty() {
        return vec![];
    }
    vec![Block::Heading("What this does not know".into()), Block::List(items)]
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
                source.to_string(),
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
        b.extend(what_happened(&shock(), Some(Date::constant(2025, 6, 24))));
        b.extend(demand(&d, &facts));
        b.extend(supply(&s, &facts));
        b.extend(prices(&d));
        b.push(Block::Heading("Ways around".into()));
        b.extend(alert(&surge(), "2025-07".parse().unwrap()));
        b.extend(markets(&d));
        b.extend(unknowns(d.notes.iter().map(String::as_str)));
        b.extend(sources(&d.sources));
        (facts, b)
    }

    #[test]
    fn a_whole_story() {
        let (facts, b) = whole();
        let title = words::headline(&shock());
        let (m, h) = (doc::markdown(&title, &b), doc::html(&title, &b));
        for part in [
            "An extra duty of 25 %, since 1 July 2025. It touches goods from Tokelau to the United States: codes 854231 and",
            "All industries together produce **345.3 million EUR (310.8 to 386.7)**",
            "| Tokelau | computers and electronics (C26) | 252.2 |",
            "What this does not know",
        ] {
            assert!(m.contains(part), "{part}\n{m}");
        }
        assert_eq!(m.matches("Everything in this world is made up.").count(), 1, "each note once");
        assert!(h.contains("Tokelau to Niue") && h.contains("not known"));
        assert_eq!(facts.get("demand.TKL_C26.output").unwrap().text, "252.2 million EUR (227 to 282.5)");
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
}
