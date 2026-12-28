//! The parts on what trade really did: where the goods went, and whether two countries tell the same about them.

use dragonfly_core::{
    AlertKind, Country, EvasionAlert, Maybe, Month, Period, Provenance, Range, Side, Strength, TradeSeries,
};
use dragonfly_trace::search::{Search, Verdict};
use dragonfly_trace::trace::{Corridor, Discrepancy, Traced, YearTotal};
use serde_json::Value;

use super::{ROWS, Said, fact, head, text};
use crate::chart::Line;
use crate::doc::{Block, Lines, Span, Table, Text, t};
use crate::facts::{Facts, Show};
use crate::format::{self, maybe, number, percent};
use crate::goods::Goods;
use crate::text::{and, count, line};
use crate::words::{self, the};

fn usd(v: f64) -> String {
    format::money(v, "USD")
}

/// The share of a drop, from 0 to 1.
fn share(r: &Range) -> String {
    format::range(r, |v| percent(v * 100.0))
}

/// From next to nothing to next to all: then the middle value says no more than any other one.
pub fn can_be_anything(share: &Range) -> bool {
    share.low <= 0.05 && share.high >= 0.95
}

fn from_to(s: &Search) -> String {
    format!("from {} to {}", the(s.origin), the(s.destination))
}

/// What a search is about: `854231 from Tokelau to the United States`.
fn case_of(s: &Search) -> String {
    format!("{} {}", s.hs_code, from_to(s))
}

/// What the searches do not know, each for its own goods and way.
pub fn notes_of(r: &Traced) -> Vec<Said<'_>> {
    fn all(notes: &[String]) -> Vec<&str> {
        notes.iter().map(String::as_str).collect()
    }
    let one = |s| (case_of(s), all(&s.notes));
    [(String::new(), all(&r.notes))].into_iter().chain(r.searches.iter().map(one)).collect()
}

/// Under which name the numbers of a search stand: `trace.854231.TKL_USA`.
fn place(s: &Search) -> String {
    format!("trace.{}.{}_{}", s.hs_code, s.origin, s.destination)
}

/// The numbers of stage 3 that a text may use.
pub fn trace_facts(facts: &mut Facts, traced: &Traced, at: (&str, &Value)) {
    facts.add(
        "trace.absorption",
        "share of the lost direct trade in all these goods that came back through third countries",
        at,
        "/absorption_range",
        &Show::Share,
    );
    for (i, s) in traced.searches.iter().take(ROWS).enumerate() {
        let (id, what) = (place(s), case_of(s));
        let mut add = |name: &str, about: String, pointer: String, show: Show| {
            facts.add(&format!("{id}.{name}"), &about, at, &format!("/searches/{i}{pointer}"), &show);
        };
        let direct = |when: &str| format!("{what}: direct trade a month, {when} the measure");
        add("before", direct("before"), "/direct/before_usd".into(), Show::Usd);
        add("after", direct("after"), "/direct/after_usd".into(), Show::Usd);
        let about = format!("{what}: share of the lost trade that came back through third countries");
        add("absorption", about, "/absorption_range".into(), Show::Share);
        add("tested", format!("{what}: third countries that were looked at"), "/tested".into(), Show::Number);
        let mut seen = vec![];
        for (j, a) in s.alerts.iter().enumerate() {
            // There can be a surge and a gap for one country: the ids keep them apart.
            let Some(c) = a.intermediary_country else {
                let about =
                    format!("{what}: what one of the two reports and the other does not, all judged months together");
                add("gap", about, format!("/alerts/{j}/mirror_gap_usd"), Show::Usd);
                continue;
            };
            if seen.len() >= ROWS && !seen.contains(&c) {
                continue;
            }
            seen.push(c);
            let through = format!("{what} through {}", the(c));
            if a.kind == AlertKind::IntermediarySurge {
                let about = format!("{through}: share of the lost direct trade that came back this way");
                add(&format!("{c}.absorption"), about, format!("/alerts/{j}/absorption_range"), Show::Share);
                let about = format!("{through}: standard deviations above what is usual");
                add(&format!("{c}.z"), about, format!("/alerts/{j}/z_score_vs_baseline"), Show::Number);
            } else {
                let (from, to) = (the(s.origin), the(c));
                let about =
                    format!("{from} to {to}: what one reports and the other does not, all judged months together");
                add(&format!("{c}.gap"), about, format!("/alerts/{j}/mirror_gap_usd"), Show::Usd);
            }
        }
    }
}

/// The part on where the goods went.
pub fn traced(r: &Traced, facts: &Facts, goods: &Goods) -> Vec<Block> {
    let mut out = vec![Block::Heading("Where the goods went".into())];
    out.push(Block::Paragraph(match &r.absorption_range {
        Maybe::Known(all) if can_be_anything(all) => t(
            "How much of the lost trade came back through third countries cannot be told: by the trade statistics it can be \
             nothing, and it can be all of it.",
        ),
        Maybe::Known(_) => vec![
            text("Of what the direct trade has lost, "),
            fact(facts, "trace.absorption"),
            text(
                " came back through third countries, as far as the trade statistics show it. The lowest value counts only what \
                 can be seen on both legs of the way, the highest everything that is unusual.",
            ),
        ],
        Maybe::Unknown(why) => t(format!(
            "How much of the lost trade came back through third countries is not known: {}.",
            why.unknown.trim_end_matches('.')
        )),
    }));
    out.extend(overview(&r.searches));
    // One after the other, those with the most to say first.
    let mut order: Vec<&Search> = r.searches.iter().filter(|s| !s.alerts.is_empty()).collect();
    order.sort_by_key(|s| std::cmp::Reverse(s.alerts.first().map(|a| a.strength)));
    for s in order.iter().take(ROWS) {
        out.extend(search(s, facts, goods));
    }
    // A search without any alert has no part of its own, but nobody shall take its silence for an answer.
    for s in r.searches.iter().filter(|s| s.alerts.is_empty()) {
        out.extend(not_told(s).map(|why| {
            Block::Paragraph(vec![Span::Strong(format!("{} {}. ", goods.called(s.hs_code), from_to(s))), text(why)])
        }));
    }
    if order.is_empty() && !r.searches.is_empty() {
        out.push(Block::Paragraph(t(
            "No way around was found. That is no proof that there is none: see below what this could not see.",
        )));
        out.extend(r.searches.first().and_then(|s| {
            let direct = std::slice::from_ref(&s.direct.series);
            chart(direct, Month::of(s.since))
                .map(|c| Block::More(format!("The direct trade in {}", s.hs_code), vec![c]))
        }));
    }
    if !r.not_searched.is_empty() {
        out.push(Block::Smaller("What could not be searched for".into()));
        let one = |n: &dragonfly_trace::trace::NotSearched| {
            let (i, why) = (&n.item, line(&n.why, 400));
            t(format!("{} from {} to {}: {why}", goods.called(i.hs_code), the(i.origin), the(i.destination)))
        };
        out.push(Block::List(r.not_searched.iter().map(one).collect()));
    }
    out
}

/// Whether every check that could be made speaks for an alert.
fn clear(a: &&EvasionAlert) -> bool {
    a.strength > Strength::Weak
}

/// Through whom the goods go now, in a few words. That it is nobody is only said if somebody could have been seen.
fn through(s: &Search) -> String {
    let surges = || s.alerts.iter().filter(|a| a.kind == AlertKind::IntermediarySurge);
    let named =
        |a: &EvasionAlert| Some(format!("{} ({})", the(a.intermediary_country?), words::strength_name(a.strength)));
    let sure: Vec<String> = surges().filter(clear).filter_map(named).collect();
    // Next to a name everybody would take a weak sign for a finding.
    let weak = surges().filter(|a| !clear(a)).count();
    // They sell clearly more to the destination, and nobody can see where it came from.
    let mut half: Vec<String> = s.half_seen.iter().take(3).map(|h| the(h.country)).collect();
    if s.half_seen.len() > half.len() {
        half.push(format!("{} more", s.half_seen.len() - half.len()));
    }
    let silent = if half.len() == 1 { "does not publish what it bought" } else { "do not publish what they bought" };
    let said = if !sure.is_empty() {
        and(&sure)
    } else if s.direct.after_usd >= s.direct.before_usd {
        // Then no country can be flagged, whatever it has got.
        return "the direct trade did not fall".into();
    } else if weak > 0 {
        format!("nothing clear, {}", count(weak, "weak sign"))
    } else if !half.is_empty() {
        return format!("perhaps {}, which {silent}", and(&half));
    } else if s.tested + s.without_trade == 0 {
        "not known".into()
    } else {
        "nothing unusual".into()
    };
    if half.is_empty() { said } else { format!("{said}, and perhaps {}, which {silent}", and(&half)) }
}

fn overview(all: &[Search]) -> Vec<Block> {
    let Some(first) = all.first() else { return vec![] };
    let alike = all.iter().all(|s| (s.origin, s.destination) == (first.origin, first.destination));
    let row = |s: &Search| {
        let mut row = vec![s.hs_code.to_string()];
        if !alike {
            row.push(from_to(s));
        }
        row.extend([
            words::capital(&through(s)),
            usd(s.direct.before_usd),
            usd(s.direct.after_usd),
            maybe(&s.absorption_range, |r| if can_be_anything(r) { "cannot be told".into() } else { share(r) }),
        ]);
        row
    };
    let mut names =
        head(&["Goods", "Goes through others now", "Direct, a month before", "After", "Share that came back"]);
    let mut said = "What the statistics say about each of them:".to_string();
    if alike {
        said = format!("All of it is about goods {}. {said}", from_to(first));
    } else {
        names.insert(1, "Way".into());
    }
    let left = if alike { 2 } else { 3 };
    vec![Block::Paragraph(t(said)), Block::Table(Table { head: names, rows: all.iter().map(row).collect(), left })]
}

/// A value, or why it is not known: for tables of names and values, where there is room for a sentence.
fn because<T>(m: &Maybe<T>, show: impl Fn(&T) -> String) -> String {
    match m {
        Maybe::Known(v) => show(v),
        Maybe::Unknown(why) => format!("not known: {}", line(&why.unknown, 300)),
    }
}

/// Names on the left and what belongs to them on the right.
fn pairs(rows: Vec<Vec<String>>) -> Block {
    Block::Table(Table { head: vec![], rows, left: 2 })
}

fn search(s: &Search, facts: &Facts, goods: &Goods) -> Vec<Block> {
    let id = place(s);
    let went = if s.direct.after_usd < s.direct.before_usd { "fell" } else { "rose" };
    let clearly = if s.direct.fell {
        " That is more than it goes up and down all the time."
    } else {
        " It goes up and down by as much all the time, so nothing can be said about where a loss went."
    };
    let mut out = vec![
        Block::Smaller(format!("{} {}", goods.called(s.hs_code), from_to(s))),
        Block::Paragraph(vec![
            text(format!("The direct trade {went} from ")),
            fact(facts, &format!("{id}.before")),
            text(" to "),
            fact(facts, &format!("{id}.after")),
            text(format!(" a month ({} against {}).{clearly}", words::months(s.judged), words::months(s.baseline))),
        ]),
    ];
    let since = Month::of(s.since);
    let shown = s.alerts.iter().filter(clear).find(|a| a.kind == AlertKind::IntermediarySurge);
    out.extend(match shown {
        Some(a) => chart(&legs(a), since),
        None => chart(std::slice::from_ref(&s.direct.series), since),
    });
    out.extend(not_told(s).map(|why| Block::Paragraph(t(why))));
    if s.absorption_range.known().is_some_and(can_be_anything) {
        out.push(Block::Paragraph(t(
            "How much of the lost trade came back this way cannot be told: it can be nothing, and it can be all of it.",
        )));
    } else if let Maybe::Known(back) = &s.absorption_range {
        // Without what chance gives nobody can tell whether the share is large.
        let chance = match &s.by_chance {
            Maybe::Known(chance) => format!(
                "Where nothing has happened, a search like this one gives {} in the mean{}.",
                percent(chance.absorption_ratio_moderate * 100.0),
                if back.central < chance.absorption_ratio_moderate { ", so this is no more than chance" } else { "" }
            ),
            Maybe::Unknown(why) => {
                format!("How much chance alone gives is not known: {}.", line(why.unknown.trim_end_matches('.'), 300))
            }
        };
        out.push(Block::Paragraph(vec![
            text("Share of the lost trade that came back this way: "),
            fact(facts, &format!("{id}.absorption")),
            text(format!(". {chance}")),
        ]));
    }
    let (sure, doubtful): (Vec<_>, Vec<_>) = s.alerts.iter().partition(clear);
    for a in sure.iter().take(4) {
        out.extend(alert(a, false));
    }
    if sure.len() > 4 {
        out.push(Block::More(
            format!("{} for this good", count(sure.len() - 4, "more alert")),
            sure[4..].iter().flat_map(|a| alert(a, false)).collect(),
        ));
    }
    out.extend(weak(&doubtful, s));
    let mut looked: Vec<Text> = s
        .likely_intermediaries
        .iter()
        .filter(|l| l.verdict != Verdict::Alert)
        .map(|l| vec![Span::Strong(format!("{}: ", words::capital(&the(l.country)))), text(line(&l.detail, 400))])
        .collect();
    let tested = format!(
        "{} and {} without earlier trade were tested.",
        count(s.tested as usize, "third country").replace("countrys", "countries"),
        s.without_trade
    );
    looked.push(match &s.by_chance {
        Maybe::Known(c) => t(format!(
            "{tested} Where nothing has happened, such a search flags {} of them. {} pass every check on the way to the \
             third country, and {} also those on the way from there.",
            number(c.flagged, 2),
            number(c.moderate, 2),
            number(c.strong, 2),
        )),
        Maybe::Unknown(why) => t(format!(
            "{tested} How many alerts chance alone gives is not known: {}.",
            line(why.unknown.trim_end_matches('.'), 300)
        )),
    });
    if !looked.is_empty() {
        out.push(Block::More("Who else was looked at".into(), vec![Block::List(looked)]));
    }
    let mut unseen: Vec<Text> = s
        .unseen
        .iter()
        .map(|u| {
            let all = if u.share_of_drop >= 1.0 {
                "all of the lost trade".into()
            } else {
                format!("{} of the lost trade", percent(u.share_of_drop * 100.0))
            };
            t(format!("Through {} up to {} a month could go, {all}.", the(u.country), usd(u.up_to_usd)))
        })
        .collect();
    unseen.extend(
        s.not_known
            .iter()
            .take(20)
            .map(|n| t(format!("{} is not known: {}", words::capital(&the(n.country)), line(&n.why, 300)))),
    );
    if s.not_known.len() > 20 {
        unseen.push(t(format!("{} more are not known either.", s.not_known.len() - 20)));
    }
    if !unseen.is_empty() {
        out.push(Block::More("Where goods could have gone without being noticed".into(), vec![Block::List(unseen)]));
    }
    out
}

/// The alerts of which at least one check says that they have nothing to do with the lost trade, each in a line.
fn weak(all: &[&EvasionAlert], s: &Search) -> Option<Block> {
    let first = all.first()?;
    let against = |a: &EvasionAlert| -> Vec<String> {
        a.checks.iter().filter(|c| c.passed.known() == Some(&false)).map(|c| line(&c.detail, 400)).collect()
    };
    // What speaks against all of them is said once.
    let mut common = against(first);
    common.retain(|c| all.len() > 1 && all.iter().all(|a| against(a).contains(c)));
    let row = |a: &&EvasionAlert| {
        let own: Vec<String> = against(a).into_iter().filter(|c| !common.contains(c)).collect();
        vec![
            words::capital(&a.intermediary_country.map_or_else(|| from_to(s), the)),
            words::capital(words::alert(a.kind)),
            maybe(&a.z_score_vs_baseline, |z| number(*z, 3)),
            if own.is_empty() { "What is said above".into() } else { own.join(" ") },
        ]
    };
    let chance = match s.by_chance.known() {
        Some(c) => {
            format!(" Where nothing has happened, a search like this one flags {} countries.", number(c.flagged, 2))
        }
        None => String::new(),
    };
    let above = if common.is_empty() { String::new() } else { format!(" Against all of them: {}", common.join(" ")) };
    let said = format!("Something is unusual here, and at least one check speaks against a way around.{chance}{above}");
    let table = Table {
        head: head(&["Country", "What is unusual", "Standard deviations", "What speaks against it"]),
        rows: all.iter().map(row).collect(),
        left: 2,
    };
    Some(Block::More(
        format!("{}, no finding", count(all.len(), "weak sign")),
        vec![Block::Paragraph(t(said)), Block::Table(table)],
    ))
}

/// Why nobody can say how much of a loss came back. `None` if that is known, or if there was no loss.
fn not_told(s: &Search) -> Option<String> {
    let why = s.absorption_range.why().filter(|_| s.direct.fell)?;
    let why = line(why, 800);
    Some(format!("How much of the lost trade came back this way is not known: {}.", why.trim_end_matches('.')))
}

/// The direct trade, the first leg, and the second as whoever reports it.
fn legs(a: &EvasionAlert) -> Vec<TradeSeries> {
    let known = |s: &&TradeSeries| s.months.iter().any(|m| m.usd.known().is_some());
    let mut out: Vec<TradeSeries> = a.basis.series.iter().take(2).cloned().collect();
    out.extend(a.basis.series.iter().skip(2).take(2).find(known).cloned());
    out
}

fn way_of(s: &TradeSeries) -> String {
    match s.side {
        Side::Exporter => format!("{} to {}", s.reporter.name(), s.partner.name()),
        Side::Importer => format!("{} from {}", s.reporter.name(), s.partner.name()),
    }
}

/// Up to three series as lines over the months, with the month of the measure.
fn chart(series: &[TradeSeries], since: Option<Month>) -> Option<Block> {
    let known = |s: &&TradeSeries| s.months.iter().any(|m| m.usd.known().is_some());
    let series: Vec<&TradeSeries> = series.iter().filter(known).take(3).collect();
    let first = series.iter().filter_map(|s| s.period()).map(|p| p.first()).min()?;
    let last = series.iter().filter_map(|s| s.period()).map(|p| p.last()).max()?;
    let all: Vec<Month> = Period::new(first, last)?.months().collect();
    let lines = series
        .iter()
        .map(|s| Line {
            name: way_of(s),
            points: all.iter().map(|m| s.at(*m).and_then(|m| m.usd.known().copied())).collect(),
        })
        .collect();
    Some(Block::Lines(Lines {
        title: format!("{} in USD a month, as reported", series.first()?.hs_code),
        steps: all.iter().map(Month::to_string).collect(),
        lines,
        mark: all.iter().position(|m| Some(*m) == since).map(|i| (i, "the measure".into())),
        show: usd,
    }))
}

/// One alert. With `picture` the series that it was computed from are drawn.
pub fn alert(a: &EvasionAlert, picture: bool) -> Vec<Block> {
    let way = match (a.kind, a.intermediary_country) {
        (AlertKind::MirrorGap, Some(c)) => format!("On the way from {} to {}", the(a.origin), the(c)),
        (_, Some(c)) => format!("Through {}", the(c)),
        (_, None) => format!("Between {} and {}", the(a.origin), the(a.destination)),
    };
    let mut out = vec![Block::Paragraph(vec![
        Span::Strong(format!("{way}: {}.", words::alert(a.kind))),
        text(format!(" {}.", words::capital(words::strength(a.strength)))),
    ])];
    let mut rows = vec![vec![
        "Judged months".to_string(),
        format!("{}, against {}", words::months(a.basis.judged), words::months(a.basis.baseline)),
    ]];
    if a.kind == AlertKind::IntermediarySurge {
        rows.push(vec!["Share of the lost direct trade".into(), because(&a.absorption_range, share)]);
    }
    rows.push(vec![
        "Sent and not arrived, in all these months".into(),
        because(&a.mirror_gap_usd, |r| format::range(r, usd)),
    ]);
    let z = |z: &f64| format!("{} standard deviations", number(*z, 3));
    rows.push(vec!["Away from the usual by".into(), because(&a.z_score_vs_baseline, z)]);
    // For a gap only one span of months is looked at, so nothing can be said about it.
    if a.kind == AlertKind::IntermediarySurge || a.first_seen.known().is_some() {
        let since = because(&a.first_seen, |m| format!("the numbers of {}", words::month(*m)));
        rows.push(vec!["To be seen since".into(), since]);
    }
    let tested = count(a.tested as usize, "country").replace("countrys", "countries");
    let chance = because(&a.expected_by_chance, |v| format!("{} where nothing has happened", number(*v, 2)));
    rows.push(vec!["Tested in this search".into(), format!("{tested}. Alerts like this one by chance: {chance}")]);
    out.push(pairs(rows));
    if picture {
        out.extend(chart(&legs(a), None));
    }
    if !a.checks.is_empty() {
        let one = |c: &dragonfly_core::Check| {
            let (answer, why) = match &c.passed {
                Maybe::Known(true) => ("Speaks for it", None),
                Maybe::Known(false) => ("Speaks against it", None),
                Maybe::Unknown(why) => ("Not known", Some(line(&why.unknown, 400))),
            };
            let detail = line(&c.detail, 600);
            let mut said = vec![Span::Strong(format!("{answer}: ")), text(detail.clone())];
            // Often the detail is already the reason.
            if let Some(why) = why.filter(|w| !detail.contains(w.trim_end_matches('.'))) {
                said.push(text(format!(" It is not known because of this: {}.", why.trim_end_matches('.'))));
            }
            said
        };
        out.push(Block::More("What was asked of it".into(), vec![Block::List(a.checks.iter().map(one).collect())]));
    }
    if !a.notes.is_empty() {
        let notes = a.notes.iter().map(|n| t(line(n, 600))).collect();
        out.push(Block::More("What else can lie behind it".into(), vec![Block::List(notes)]));
    }
    out
}

/// `TKL: sent to USA`, as the title of a column.
fn reported(reporter: Country, side: Side, partner: Country) -> String {
    let way = if side == Side::Exporter { "sent to" } else { "got from" };
    format!("{reporter}: {way} {partner}")
}

/// For a table of months: the value, or that it is not known.
fn cell(s: &TradeSeries, m: Month) -> String {
    s.at(m).map_or("not known".into(), |v| maybe(&v.usd, |v| number(*v, 6)))
}

/// Trade between two countries as both report it.
pub fn corridor(c: &Corridor, goods: &Goods) -> Vec<Block> {
    let title = format!("{} between {} and {}", goods.called(c.hs_code), the(c.reporter), the(c.partner));
    let mut out = vec![Block::Heading(title)];
    // Only what is known to be nothing can be left out: every month is, and no year has something else. The yearly data are
    // corrected for longer.
    let of = |s: &TradeSeries, y: &&YearTotal| (s.reporter, s.side, s.partner) == (y.reporter, y.side, y.partner);
    let nothing = |s: &&TradeSeries| {
        c.period.months().all(|m| s.at(m).is_some_and(|m| m.usd.known() == Some(&0.0)))
            && c.years.iter().filter(|y| of(s, y)).all(|y| y.usd.known().is_none_or(|v| *v == 0.0))
    };
    let (none, used): (Vec<&TradeSeries>, Vec<&TradeSeries>) = c.series.iter().partition(nothing);
    if used.is_empty() {
        out.push(Block::Paragraph(t(format!(
            "Both have published their trade for {}, and neither reports any in this good with the other.",
            words::months(c.period)
        ))));
    } else {
        out.push(Block::Paragraph(t(
            "What each of the two reports, in US dollars. What somebody has got is usually counted with freight and insurance, \
             and what somebody has sent without them.",
        )));
        let own: Vec<TradeSeries> = used.iter().map(|s| (*s).clone()).collect();
        out.extend(chart(&own, None));
        let mut names = vec!["Month".to_string()];
        names.extend(used.iter().map(|s| reported(s.reporter, s.side, s.partner)));
        let row = |m: Month| {
            let mut r = vec![m.to_string()];
            r.extend(used.iter().map(|s| cell(s, m)));
            r
        };
        let rows = c.period.months().map(row).collect();
        out.push(Block::Table(Table { head: names, rows, left: 1 }));
        if !none.is_empty() {
            let which = |s: &&TradeSeries| {
                let way = if s.side == Side::Exporter { "sent to" } else { "got from" };
                format!("what {} {way} {}", the(s.reporter), the(s.partner))
            };
            out.push(Block::Paragraph(t(format!(
                "Left out, because every month is published and shows nothing: {}.",
                and(&none.iter().map(which).collect::<Vec<_>>())
            ))));
        }
    }
    let years: Vec<Vec<String>> = c
        .years
        .iter()
        .filter(|y| used.iter().any(|s| of(s, y)))
        .map(|y| {
            let way = reported(y.reporter, y.side, y.partner);
            let money = |v: &Maybe<f64>| maybe(v, |v| number(*v, 6));
            vec![way, y.year.to_string(), money(&y.usd), money(&y.months_usd)]
        })
        .collect();
    if !years.is_empty() {
        out.push(Block::Table(Table {
            head: head(&["As reported by", "Year", "In the yearly data", "Sum of the months"]),
            rows: years,
            left: 2,
        }));
    }
    out.push(Block::Paragraph(t(match &c.year_before {
        Maybe::Known(y) => {
            // Without a share there was no such trade at all.
            let of = |share: &Maybe<f64>, all: &str, none: &str| {
                share.known().map_or(none.to_string(), |s| format!("{} of all that it {all}", percent(s * 100.0)))
            };
            format!(
                "For scale: in {} {} sold goods for {} to {} ({}), and bought goods for {} there ({}). This is by CEPII's BACI, \
                 which makes one number of what both report.",
                y.year,
                the(c.reporter),
                usd(y.exports_usd),
                the(c.partner),
                of(&y.share_of_exports, "sold of this good", "it sold this good to nobody"),
                usd(y.imports_usd),
                of(&y.share_of_imports, "bought of it", "it bought it from nobody"),
            )
        }
        Maybe::Unknown(why) => {
            format!("How much it was in the year before is not known: {}.", line(why.unknown.trim_end_matches('.'), 300))
        }
    })));
    out
}

/// What one country says it has sent against what the other says has arrived.
pub fn discrepancy(d: &Discrepancy, goods: &Goods) -> Vec<Block> {
    let title = format!("{} from {} to {}, told by both", goods.called(d.hs_code), the(d.country_a), the(d.country_b));
    let gap = |r: &Range| format::range(r, usd);
    let mut out = vec![Block::Heading(title)];
    let verdict = match (&d.alert, &d.gap_usd) {
        (Some(a), _) => format!("Freight cannot explain the difference. It is {}.", words::strength(a.strength)),
        (None, Maybe::Known(_)) => "Freight can explain the difference, or it does not last.".into(),
        (None, Maybe::Unknown(why)) => {
            format!("Whether the two differ is not known: {}.", why.unknown.trim_end_matches('.'))
        }
    };
    out.push(Block::Paragraph(t(verdict)));
    out.push(pairs(vec![
        vec!["Judged months".into(), words::months(d.period)],
        vec!["The usual gap is that of".into(), words::months(d.baseline)],
        vec!["Sent and not arrived in all judged months, freight taken off".into(), because(&d.gap_usd, gap)],
        vec!["As a share of the larger report".into(), because(&d.gap_share, |v| percent(v * 100.0))],
        vec![
            "Away from the usual gap by".into(),
            because(&d.z_score_vs_baseline, |z| format!("{} standard deviations", number(*z, 3))),
        ],
        vec!["Freight and insurance".into(), format!("{} of the value", share(&d.freight))],
    ]));
    out.extend(chart(&[d.sent.clone(), d.arrived.clone()], None));
    let row = |m: &dragonfly_trace::trace::MonthGap| {
        vec![m.month.to_string(), cell(&d.sent, m.month), cell(&d.arrived, m.month), maybe(&m.gap_usd, gap)]
    };
    let names = vec![
        "Month".into(),
        format!("{} says it sent, USD", d.country_a),
        format!("{} says it got, USD", d.country_b),
        "Gap without freight".into(),
    ];
    out.push(Block::Table(Table { head: names, rows: d.months.iter().map(row).collect(), left: 1 }));
    if !d.innocent_explanations.is_empty() {
        out.push(Block::Smaller("What else can lie behind it".into()));
        out.push(Block::List(d.innocent_explanations.iter().map(|n| t(line(n, 600))).collect()));
    }
    out
}

/// Every source of the results of stage 3, each once.
pub fn sources_of(r: &Traced) -> Vec<Provenance> {
    let mut all: Vec<Provenance> = Vec::new();
    for p in r.searches.iter().flat_map(|s| &s.sources) {
        if !all.contains(p) {
            all.push(p.clone());
        }
    }
    all
}
