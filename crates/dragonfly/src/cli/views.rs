//! Results as blocks of text and tables.

use dragonfly_core::{Audit, Maybe, PolicyShock};
use dragonfly_sense::gate::Check;
use dragonfly_sense::tension;
use serde_json::Value;

use crate::doc::{Block, Span, Table, t};
use crate::format::{maybe, number};
use crate::goods::Goods;
use crate::runs::{Manifest, Run};
use crate::talk::Outline;
use crate::text::line;
use crate::{replay, story, words};

fn head(names: &[&str]) -> Vec<String> {
    names.iter().map(|n| (*n).into()).collect()
}

pub fn log(some: &[Audit]) -> Vec<Block> {
    let row =
        |a: &Audit| vec![a.n.to_string(), a.at.to_string(), a.actor.clone(), a.action.clone(), a.detail.to_string()];
    let head = head(&["", "Time", "Who", "What", "Detail"]);
    vec![Block::Table(Table { head, rows: some.iter().map(row).collect(), left: 5 })]
}

pub fn runs(all: &[(String, Manifest)]) -> Vec<Block> {
    if all.is_empty() {
        return vec![Block::Paragraph(t("There is no run yet: try dragonfly demo."))];
    }
    let row = |(name, m): &(String, Manifest)| {
        let state = if m.ended.is_some() { "done" } else { "broken off" };
        let world = if m.made_up { "made up" } else { "" };
        let begun = m.begun.strftime("%Y-%m-%d %H:%M").to_string();
        vec![name.clone(), begun, state.into(), m.steps.len().to_string(), m.dragonfly.clone(), world.into()]
    };
    let head = head(&["Run", "Begun (UTC)", "State", "Steps", "Version", ""]);
    vec![Block::Table(Table { head, rows: all.iter().map(row).collect(), left: 6 })]
}

/// The searches of agents. Nothing if there are none: not everybody works with one.
pub fn searches(all: &[(String, Outline)]) -> Vec<Block> {
    if all.is_empty() {
        return vec![];
    }
    let row = |(name, o): &(String, Outline)| {
        let state = match &o.ended {
            None => "broken off".into(),
            Some((true, shock)) => format!("led to {}", line(shock, 80)),
            Some((false, _)) => "nothing proven".into(),
        };
        let begun = o.begun.strftime("%Y-%m-%d %H:%M").to_string();
        vec![name.clone(), begun, state, o.asked.to_string(), o.agent.clone()]
    };
    let head = head(&["Search", "Begun (UTC)", "State", "Questions", "Agent"]);
    vec![Block::Table(Table { head, rows: all.iter().map(row).collect(), left: 3 })]
}

pub fn shocks(all: &[PolicyShock]) -> Vec<Block> {
    if all.is_empty() {
        return vec![Block::Paragraph(t("No shock has been accepted yet. dragonfly shock FILE checks one."))];
    }
    let row = |s: &PolicyShock| {
        let since = dragonfly_core::day(s.timestamp_utc).to_string();
        vec![s.shock_id.to_string(), since, words::headline(s), s.hs_codes.len().to_string(), number(s.confidence, 2)]
    };
    let head = head(&["Shock", "Since", "What", "Goods", "Confidence"]);
    vec![Block::Table(Table { head, rows: all.iter().map(row).collect(), left: 3 })]
}

pub fn spikes(all: &[tension::Alarm]) -> Vec<Block> {
    let Some(first) = all.first() else {
        return vec![Block::Paragraph(t(
            "No pair of countries was in the news as opponents much more than usual on that day. That does not mean that \
             nothing happened.",
        ))];
    };
    let score = |v: &Maybe<f64>| maybe(v, |v| number(*v, 3));
    let row = |a: &tension::Alarm| {
        vec![
            format!("{}, {}", a.country_a.name(), a.country_b.name()),
            words::channel(a.channel).into(),
            a.score.articles.to_string(),
            score(&a.score.usual_articles),
            score(&a.score.z_count),
            score(&a.score.z_share),
        ]
    };
    vec![
        Block::Heading(format!("Spikes on {}", words::day(first.day))),
        Block::Table(Table {
            head: ["Between", "Channel", "Articles", "On a usual day", "z by number", "z by share"]
                .map(String::from)
                .to_vec(),
            rows: all.iter().map(row).collect(),
            left: 2,
        }),
        Block::Paragraph(t(
            "A spike says that more was written than usual, and proves no measure. Look at two of them with dragonfly sense A B.",
        )),
    ]
}

pub fn replayed(run: &Run, r: &replay::Replay) -> Vec<Block> {
    let row = |c: &replay::Compared| {
        let (mark, detail) = match &c.outcome {
            replay::Outcome::Same => ("same", String::new()),
            replay::Outcome::HadNone(why) => ("had none", why.clone()),
            replay::Outcome::Different(what) => ("DIFFERENT", what.clone()),
        };
        vec![c.step.clone(), c.tool.clone(), mark.into(), detail]
    };
    let mut out = vec![
        Block::Heading(format!("Replay of {}", run.manifest.shock_id)),
        Block::Table(Table { head: vec![], rows: r.steps.iter().map(row).collect(), left: 4 }),
    ];
    out.push(Block::Paragraph(t(if r.same() {
        "Every step gives the same bytes again."
    } else {
        "Not every step gives the same bytes again. Do not rely on this run before you know why."
    })));
    if let Some(v) = &r.other_version {
        out.push(Block::Note(t(format!("The run was made by version {v} of Dragonfly, and this is another."))));
    }
    out
}

/// The answer of `emit_policy_shock`.
pub fn judged(v: &Value) -> Vec<Block> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let word = |v: &Value| line(v.as_str().unwrap_or_default(), 1000);
    let id = word(&v["shock_id"]);
    let checks: Vec<Check> = serde_json::from_value(v["checks"].clone()).unwrap_or_default();
    let mut out = Vec::new();
    if v["shock"].is_null() {
        out.push(Block::Heading(format!("Refused: {id}")));
        let one = |r: &Value| {
            let to_do = word(&r["to_do"]);
            let gap = if to_do.is_empty() { "" } else { " " };
            vec![
                Span::Strong(format!("{}: ", word(&r["field"]))),
                Span::Text(format!("{}{gap}{to_do}", word(&r["reason"]))),
            ]
        };
        out.push(Block::List(list(&v["refused"]).iter().map(one).collect()));
        // Whoever corrects the proposal wants to know what was right in it.
        out.extend(story::borne_out(&checks));
        return out;
    }
    out.push(Block::Heading(format!("Accepted: {id}")));
    if let Ok(s) = serde_json::from_value::<PolicyShock>(v["shock"].clone()) {
        let published = v["published"].as_str().and_then(|d| d.parse().ok());
        out.extend(story::conditions(&s));
        // Without its heading: this is the answer to one question, and not a chapter.
        out.extend(story::what_happened(&s, published, &Goods::default()).into_iter().skip(1));
        out.extend(story::borne_out(&checks));
        out.push(Block::Paragraph(t(format!(
            "Confidence {}, from the kind of evidence. dragonfly run {id} follows it to the end.",
            number(s.confidence, 2)
        ))));
    }
    let notes: Vec<Value> = list(&v["notes"]);
    out.extend(story::unknowns(&[("", notes.iter().filter_map(Value::as_str).collect())]));
    out
}
