//! The parts on what the model computes: who sells less, who lacks the goods, and what gets dearer.

use dragonfly_core::{ContagionReport, Impact, Maybe, Mode, Range, Reading};
use dragonfly_model::report::Feedback;

use super::{ROWS, can_be_anything, ends, fact, head, text};
use crate::chart::Bar;
use crate::doc::{Bars, Block, Table, t};
use crate::facts::{Facts, Show};
use crate::format::{self, maybe, number, percent};
use crate::goods::Goods;
use crate::text::and;
use crate::words::{self, the};

/// `million EUR` for `MIO_EUR`.
fn unit(table: &str) -> String {
    match table {
        "MIO_EUR" => "million EUR".into(),
        "MIO_USD" => "million USD".into(),
        other => other.into(),
    }
}

/// Whether a report speaks of less output or of more, and with which words.
struct Way {
    less: bool,
    exposed: bool,
}

impl Way {
    fn of(r: &ContagionReport) -> Way {
        // Along the forward links nothing is a forecast, however strong the measure is.
        let exposed = r.reading == Reading::Exposure || r.mode == Mode::Supply;
        Way { less: r.total.output_delta.central <= 0.0, exposed }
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

/// What a report speaks of: `Lost output`, or exposed or gained.
pub fn noun(r: &ContagionReport) -> &'static str {
    Way::of(r).noun()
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
    // The table is that of a year, so every amount is one for a year, and its name says so.
    add("total", format!("{noun} of all industries {mode} together, a year"), "/total/output_delta", &money);
    add(
        "total_once",
        format!(
            "{noun} of all industries {mode} together, a year, with the lost deliveries taken out so that nothing counts \
             twice"
        ),
        "/total/without_double_counting",
        &money,
    );
    add(
        "value_added",
        format!("wages, profits and taxes on production in the {noun} of all industries {mode}, a year"),
        "/total/value_added_delta",
        &money,
    );
    for (i, e) in r.economies.iter().take(ROWS).enumerate() {
        let (id, name) = (e.economy.to_string(), words::economy(&e.economy));
        let whole = format!("{noun} of {name}, a year");
        add(&format!("{id}.output"), whole, &format!("/economies/{i}/output_delta"), &money);
        add(
            &format!("{id}.value_added"),
            format!("wages, profits and taxes on production in the {noun} of {name}, a year"),
            &format!("/economies/{i}/value_added_delta"),
            &money,
        );
        add(
            &format!("{id}.value_added_share"),
            format!("the value added in the {noun} of {name}, as a share of all value added there"),
            &format!("/economies/{i}/value_added_pct"),
            &way.show_percent(),
        );
    }
    for (i, x) in r.ranking.iter().take(ROWS).enumerate() {
        let id = format!("{}_{}", x.economy, x.sector.code().replace('-', "_"));
        let who = words::who(&x.economy, &x.sector);
        let whole = format!("{noun} a year, {who}");
        add(&format!("{id}.output"), whole, &format!("/ranking/{i}/total_output_delta"), &money);
        for (part, what) in [("direct", "the first step"), ("indirect", "all further steps")] {
            add(
                &format!("{id}.{part}"),
                format!("{noun} in {what} as a share of its whole output, {who}"),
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
            "share of the {} it buys that is missing, {}",
            b.input.name().unwrap_or(b.input.code()),
            words::who(&b.economy, &b.sector)
        );
        add(&id, what, &format!("/bottlenecks/{i}/lost_pct"), &Show::Percent);
    }
    for (i, p) in r.prices.iter().take(ROWS).enumerate() {
        let id = format!("price.{}_{}", p.economy, p.sector.code().replace('-', "_"));
        let what = format!("rise of the price if all pass the duty on, {}", words::who(&p.economy, &p.sector));
        add(&id, what, &format!("/prices/{i}/pct"), &Show::Percent);
    }
    add(
        "hidden",
        format!("share of the {noun} that falls on groups of countries that the table does not take apart"),
        "/hidden/share_pct",
        &Show::Percent,
    );
}

/// The numbers on what is left of a loss after the trade that went around. `step` is `demand` or `supply`.
pub fn feedback_facts(facts: &mut Facts, step: &str, f: &Feedback, at: (&str, &serde_json::Value)) {
    let way = Way::of(&f.report);
    let (noun, money) = (way.noun().to_lowercase(), way.show(&f.report.table.unit));
    let mut add = |id: &str, what: String, pointer: &str| {
        facts.add(&format!("left.{step}.{id}"), &format!("{what}, without what went around"), at, pointer, &money);
    };
    let whom = if f.report.mode == Mode::Demand { "of the suppliers" } else { "of those who use the goods" };
    add("total", format!("{noun} of all industries {whom} together, a year"), "/after/output_delta");
    let once = format!("{noun} of all industries {whom} together, a year, so that nothing counts twice");
    add("total_once", once, "/after/without_double_counting");
    let added = format!("wages, profits and taxes on production in the {noun} of all industries {whom}, a year");
    add("value_added", added, "/after/value_added_delta");
    for (i, x) in f.report.ranking.iter().take(ROWS).enumerate() {
        let id = format!("{}_{}.output", x.economy, x.sector.code().replace('-', "_"));
        let what = format!("{noun} a year, {}", words::who(&x.economy, &x.sector));
        add(&id, what, &format!("/report/ranking/{i}/dampened/total_output_delta"));
    }
}

/// The same for a report that stands alone, if ways around have been measured before it was made.
pub fn dampened(r: &ContagionReport) -> Vec<Block> {
    let (Some(ratio), Some(left)) = (r.absorption_ratio.known(), r.total_dampened.known()) else { return vec![] };
    let (way, unit) = (Way::of(r), &r.table.unit);
    let (before, left) = (way.amount(&r.total.output_delta), way.amount(&left.output_delta));
    if left.low <= 0.05 * before.low && left.high >= 0.95 * before.high {
        return vec![Block::Note(t(NOTHING_OFF))];
    }
    vec![Block::Note(t(format!(
        "{} of the lost trade was seen to come back through third countries. Without that part it is {}.",
        percent(ratio * 100.0),
        format::range(&left, |v| format::in_millions(v, unit)),
    )))]
}

/// Where the range of the share goes from nothing to all, the rest does too, and its middle would look like a result.
const NOTHING_OFF: &str = "Nothing is taken off for ways around, because it cannot be told how much of the lost trade came back \
                           through third countries: it can be nothing, and it can be all of it.";

/// What the part on what is left is called. Without a strength of the measure there is no loss.
pub fn left_title(r: Option<&ContagionReport>) -> &'static str {
    match r.map(|r| r.reading) {
        Some(Reading::Exposure) => "What still hangs on it",
        Some(Reading::Loss) | None => "What is left of the loss",
    }
}

/// The part on what is left of the loss.
pub fn feedback(demand: Option<&Feedback>, supply: Option<&Feedback>, facts: &Facts) -> Vec<Block> {
    let Some(first) = demand.or(supply) else { return vec![] };
    let title = Block::Heading(left_title(Some(&first.report)).into());
    if can_be_anything(&first.absorption_ratio) {
        return vec![title, Block::Paragraph(t(NOTHING_OFF))];
    }
    let cell = |id: &str| facts.get(id).map_or("not known".to_string(), |f| f.text.clone());
    let row = |what: &str, id: &str| vec![what.to_string(), cell(id), cell(&format!("left.{id}"))];
    let mut rows = Vec::new();
    if demand.is_some() {
        rows.push(row("Output of the suppliers", "demand.total"));
        rows.push(row("The same, so that nothing counts twice", "demand.total_once"));
        rows.push(row("Value added in it", "demand.value_added"));
    }
    if supply.is_some() {
        rows.push(row("Output that hangs on the missing goods", "supply.total"));
    }
    vec![
        title,
        Block::Paragraph(vec![
            text("The trade that came back through third countries, "),
            fact(facts, "trace.absorption"),
            text(
                " of what was lost, is taken off here. It is taken off evenly from all goods, because the statistics do not \
                 say whom it has reached.",
            ),
        ]),
        Block::Table(Table { head: head(&["A year", "As if nothing went around", "What is left"]), rows, left: 1 }),
    ]
}

fn ranking(r: &ContagionReport, way: &Way) -> Block {
    let unit = unit(&r.table.unit);
    let title = format!("{} a year, {unit}", way.noun());
    let share = |v: &Maybe<Range>| maybe(v, |v| number(way.amount(v).central, 3));
    let bar = |x: &Impact| {
        let a = way.amount(&x.total_output_delta);
        Bar {
            name: x.economy.name().into(),
            what: x.sector.name().unwrap_or(x.sector.code()).into(),
            low: a.low.max(0.0),
            central: a.central.max(0.0),
            high: a.high.max(0.0),
            label: number(a.central, 3),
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
            number(a.central, 3),
            ends(&a),
            share(&x.direct_impact_pct),
            share(&x.indirect_impact_pct),
            number(way.amount(&x.without_double_counting).central, 3),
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
pub fn demand(r: &ContagionReport, facts: &Facts, goods: &Goods) -> Vec<Block> {
    let way = Way::of(r);
    let verb = if way.less { "less" } else { "more" };
    let mut out = vec![Block::Heading(format!("Who sells {verb}"))];
    let sentence = if way.exposed {
        vec![
            text(
                "There is no single strength of this measure to compute with: a notice can name none, or more than one, such as \
                 a rate for each producer. So nothing here says what will be lost, but what hangs on the trade that is touched: \
                 output of ",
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
                format!("{} from {} to {}", goods.called(c.hs_code), the(c.origin), the(c.destination)),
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
        let which = match (way.exposed, way.less) {
            (true, _) => "are most exposed",
            (_, true) => "lose most",
            _ => "gain most",
        };
        out.push(Block::Smaller(format!("The industries that {which}")));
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
                number(v.central, 3),
                ends(&v),
                maybe(&e.value_added_pct, |p| number(way.amount(p).central, 3)),
                number(way.amount(&e.output_delta).central, 3),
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
                format!("{} a year, {}", way.noun(), unit(&r.table.unit)),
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
    if r.total.output_delta.low == 0.0 && r.total.output_delta.high == 0.0 && r.bottlenecks.is_empty() {
        return vec![
            Block::Heading("Who lacks the goods".into()),
            Block::Paragraph(t(
                "No industry, as far as the table knows: these goods are bought to be used as they are, and not to make \
                 others of them.",
            )),
        ];
    }
    let mut out = vec![
        Block::Heading("Who lacks the goods".into()),
        Block::Paragraph(vec![
            text("Output of "),
            fact(facts, "supply.total"),
            text(
                " hangs on these goods along the forward links: from those who buy them to those who buy what is made of them. \
                 Read this as an exposure and not as a forecast: it takes for granted that nobody finds a replacement, and \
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
                number(b.lost.central, 3),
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
