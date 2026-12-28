//! The brief of a run: BRIEF.md and report.html, and numbers.json with the place of every number in them.
//!
//! They are made from the files of the run and from nothing else, so they can be made again at any time.

use std::path::PathBuf;

use dragonfly_core::{ContagionReport, Date, Failure, Maybe, PolicyShock, Reading, Store};
use dragonfly_model::report::Feedback;
use dragonfly_sense::gate::{Check, Verdict};
use dragonfly_sense::tension::Tension;
use dragonfly_trace::trace::{NO_PROOF, Traced};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::advise::{self, Part};
use crate::doc::{self, Block, Span, Text, t};
use crate::facts::Facts;
use crate::goods::Goods;
use crate::runs::{Run, pretty};
use crate::story::Said;
use crate::text::{and, line, sentence};
use crate::words::{self, the};
use crate::{flow, story};

pub const BRIEF: &str = "BRIEF.md";
pub const REPORT: &str = "report.html";
pub const NUMBERS: &str = "numbers.json";
const GOODS: &str = "goods.json";

/// What the steps of a run have found.
pub struct Findings {
    pub shock: PolicyShock,
    pub published: Option<Date>,
    /// What the check of the evidence has found, and what it has to say.
    pub checks: Vec<Check>,
    pub gate: Vec<String>,
    pub news: Vec<Maybe<Tension>>,
    pub demand: Maybe<ContagionReport>,
    pub supply: Maybe<ContagionReport>,
    pub traced: Maybe<Traced>,
    pub left: Maybe<Feedback>,
    pub left_supply: Maybe<Feedback>,
    pub goods: Goods,
    pub facts: Facts,
    /// What an agent has added, if one was asked.
    pub part: Option<Part>,
}

/// The result of a step with the name of its file. A step that has not been done is unknown.
fn step<T: DeserializeOwned>(run: &Run, name: &str) -> Result<(Maybe<T>, String, Value), Failure> {
    let Some(s) = run.step(name) else {
        return Ok((Maybe::unknown("this run has not come so far"), String::new(), Value::Null));
    };
    let v: Value = run.read(name)?.unwrap_or_default();
    // Read by hand: the error of an untagged enum does not say what is wrong.
    let result = match v.get("unknown").and_then(Value::as_str) {
        Some(why) => Maybe::unknown(why),
        None => {
            let read = serde_json::from_value(v.clone());
            Maybe::Known(read.map_err(|e| run.from_another_version(&s.file, e))?)
        }
    };
    Ok((result, s.file.clone(), v))
}

/// A file that was written beside the steps. `None` if the run has none.
fn beside<T: DeserializeOwned>(run: &Run, name: &str) -> Result<Option<T>, Failure> {
    let read = |bytes: Vec<u8>| serde_json::from_slice(&bytes).map_err(|e| Failure(format!("{name}: {e}")));
    run.file(name)?.map(read).transpose()
}

impl Findings {
    pub fn of(run: &Run) -> Result<Findings, Failure> {
        let mut facts = Facts::default();
        let (gate, file, v) = step::<Verdict>(run, flow::SHOCK)?;
        let Verdict { shock: Some(shock), published, checks, notes: gate, .. } =
            gate.into_known().ok_or("this run has no shock")?
        else {
            return Err("the shock of this run was refused".into());
        };
        story::shock_facts(&mut facts, (&file, &v));
        let mut news = vec![];
        for name in flow::NEWS {
            let (day, file, v) = step::<Tension>(run, name)?;
            if let Maybe::Known(day) = &day {
                story::news_facts(&mut facts, day, (&file, &v));
            }
            news.push(day);
        }
        let mut report = |name: &str| {
            let (r, file, v) = step::<ContagionReport>(run, name)?;
            if let Maybe::Known(r) = &r {
                story::report_facts(&mut facts, name, r, (&file, &v));
            }
            Ok::<_, Failure>(r)
        };
        let (demand, supply) = (report(flow::DEMAND)?, report(flow::SUPPLY)?);
        let (traced, file, v) = step::<Traced>(run, flow::TRACE)?;
        if let Maybe::Known(r) = &traced {
            story::trace_facts(&mut facts, r, (&file, &v));
        }
        let mut left = |name: &str, step_name: &str| {
            let (f, file, v) = step::<Feedback>(run, name)?;
            if let Maybe::Known(f) = &f {
                story::feedback_facts(&mut facts, step_name, f, (&file, &v));
            }
            Ok::<_, Failure>(f)
        };
        let (left, left_supply) = (left(flow::FEEDBACK, flow::DEMAND)?, left(flow::FEEDBACK_SUPPLY, flow::SUPPLY)?);
        let goods = beside(run, GOODS)?.unwrap_or_default();
        let part = beside(run, advise::FILE)?;
        Ok(Findings {
            shock,
            published: published.into_known(),
            checks,
            gate,
            news,
            demand,
            supply,
            traced,
            left,
            left_supply,
            goods,
            facts,
            part,
        })
    }

    fn fact(&self, id: &str) -> Span {
        self.facts.get(id).map_or_else(|| Span::Strong("not known".into()), |f| f.span())
    }

    /// For somebody who reads nothing else.
    pub fn in_short(&self) -> Vec<Text> {
        let text = |s: &str| Span::Text(s.into());
        let mut out: Vec<Text> = Vec::new();
        match &self.demand {
            Maybe::Known(r) => {
                let less = r.total.output_delta.central <= 0.0;
                out.push(match (r.reading, less) {
                    (Reading::Exposure, _) => vec![
                        text("Which part of the trade the measure stops is not known here. Output of "),
                        self.fact("demand.total"),
                        text(" a year hangs on all of it."),
                    ],
                    (Reading::Loss, _) => vec![
                        text("By the model, the suppliers of these goods and all who supply them "),
                        text(if less { "lose " } else { "gain " }),
                        self.fact("demand.total"),
                        text(" of output a year, with "),
                        self.fact("demand.value_added"),
                        text(" of value added in it."),
                    ],
                });
                if let Some(first) = r.ranking.first() {
                    let id = format!("demand.{}_{}.output", first.economy, first.sector.code().replace('-', "_"));
                    let most = match (r.reading, less) {
                        (Reading::Exposure, _) => "Most exposed",
                        (Reading::Loss, true) => "Hit hardest",
                        (Reading::Loss, false) => "Gains most",
                    };
                    let industry = first.sector.name().unwrap_or(first.sector.code());
                    out.push(vec![
                        text(&format!("{most}: {industry} in {}, ", words::economy(&first.economy))),
                        self.fact(&id),
                        text(" a year."),
                    ]);
                }
            }
            Maybe::Unknown(why) => {
                out.push(t(format!("What the measure costs is not known: {}", sentence(&why.unknown))))
            }
        }
        match &self.traced {
            Maybe::Known(r) => {
                out.push(match &r.absorption_range {
                    Maybe::Known(all) if story::can_be_anything(all) => {
                        t("How much of the lost trade came back through third countries cannot be told: by the trade \
                         statistics it can be nothing, and it can be all of it.")
                    }
                    Maybe::Known(_) => vec![
                        text("In the trade statistics, "),
                        self.fact("trace.absorption"),
                        text(" of the lost direct trade came back through third countries."),
                    ],
                    Maybe::Unknown(why) => t(format!(
                        "How much of the lost trade came back through third countries is not known: {}",
                        sentence(&why.unknown)
                    )),
                });
                let strong: Vec<String> =
                    r.through.iter().filter(|c| !c.strong.is_empty()).map(|c| the(c.country)).collect();
                if !strong.is_empty() {
                    let what = if strong.len() == 1 { "The sign is" } else { "The signs are" };
                    out.push(t(format!("{what} strong for {}.", and(&strong))));
                }
            }
            Maybe::Unknown(why) => {
                out.push(t(format!("Where the goods went was not found out: {}", sentence(&why.unknown))));
            }
        }
        if self.told_what_came_back()
            && let Some(left) = self.left.known()
        {
            let what = if left.report.reading == Reading::Exposure { "what hangs on it" } else { "the loss" };
            out.push(vec![
                text(&format!("Without what came back, {what} is ")),
                self.fact("left.demand.total"),
                text(" a year."),
            ]);
        }
        out
    }

    /// Whether the search has narrowed down how much of the lost trade came back.
    fn told_what_came_back(&self) -> bool {
        self.traced.known().and_then(|r| r.absorption_range.known()).is_some_and(|r| !story::can_be_anything(r))
    }

    /// The whole text. `run` says when and with what it was computed.
    pub fn blocks(&self, run: &Run) -> Vec<Block> {
        let mut out = self.beginning(run);
        out.extend(self.details());
        // What was found comes first, and what somebody makes of it after that.
        if let Some(p) = &self.part {
            out.extend(p.blocks(&self.facts, &self.own_text(run)));
        }
        out.extend(self.end(run));
        out
    }

    /// Everything that the program itself says, as Markdown and without the part of an agent.
    pub fn own_text(&self, run: &Run) -> String {
        let all: Vec<Block> = self.beginning(run).into_iter().chain(self.details()).chain(self.end(run)).collect();
        doc::markdown(&words::headline(&self.shock), &all)
    }

    fn beginning(&self, run: &Run) -> Vec<Block> {
        let mut out = Vec::new();
        if run.manifest.made_up {
            out.push(Block::Note(t(
                "All of this is made up. The countries exist, but this measure, these tables and this trade do not: it shows \
                 what Dragonfly does.",
            )));
        }
        out.extend(story::conditions(&self.shock));
        let output = format!("{} a year", self.demand.known().map_or("Lost output", story::noun));
        let mut tiles = vec![("demand.total", output.as_str()), ("demand.value_added", "Value added in it")];
        if self.told_what_came_back() {
            tiles.extend([("trace.absorption", "Came back another way"), ("left.demand.total", "Left of it")]);
        }
        out.push(story::tiles(&self.facts, &tiles));
        out.push(Block::Heading("In short".into()));
        out.push(Block::List(self.in_short()));
        out.push(Block::Note(t(format!("{NO_PROOF} Nothing here is investment advice."))));
        out
    }

    fn details(&self) -> Vec<Block> {
        let mut out = story::what_happened(&self.shock, self.published, &self.goods);
        out.extend(story::borne_out(&self.checks));
        out.extend(story::news(&self.news));
        let missing = |title: &str, why: Option<&str>| {
            why.into_iter()
                .flat_map(|w| {
                    let why = sentence(&format!("Not known: {}", line(w, 800)));
                    [Block::Heading(title.into()), Block::Paragraph(t(why))]
                })
                .collect::<Vec<_>>()
        };
        out.extend(match &self.demand {
            Maybe::Known(r) => story::demand(r, &self.facts, &self.goods),
            Maybe::Unknown(_) => missing("Who sells less", self.demand.why()),
        });
        out.extend(match &self.supply {
            Maybe::Known(r) => story::supply(r, &self.facts),
            Maybe::Unknown(_) => missing("Who lacks the goods", self.supply.why()),
        });
        out.extend(self.demand.known().map(story::prices).unwrap_or_default());
        out.extend(match &self.traced {
            Maybe::Known(r) => story::traced(r, &self.facts, &self.goods),
            Maybe::Unknown(_) => missing("Where the goods went", self.traced.why()),
        });
        out.extend(match (&self.left, &self.left_supply) {
            (Maybe::Unknown(_), Maybe::Unknown(_)) => missing(story::left_title(self.demand.known()), self.left.why()),
            (a, b) => story::feedback(a.known(), b.known(), &self.facts),
        });
        out.extend(self.demand.known().map(story::markets).unwrap_or_default());
        out
    }

    fn end(&self, run: &Run) -> Vec<Block> {
        let mut out = self.unknowns();
        out.extend(story::sources(&run.manifest.inputs));
        out.extend(story::news_source(&self.news));
        out.extend(checked(run));
        out
    }

    fn unknowns(&self) -> Vec<Block> {
        fn said(who: impl Into<String>, notes: &[String]) -> Said<'_> {
            (who.into(), notes.iter().map(String::as_str).filter(|n| *n != NO_PROOF).collect())
        }
        let days = self.news.iter().filter_map(Maybe::known);
        let news: Vec<(String, Vec<String>)> =
            days.map(|d| (words::day(d.day), d.notes.iter().map(|n| words::channels_in(n)).collect())).collect();
        let model = [("Who sells less", &self.demand), ("Who lacks the goods", &self.supply)];
        let mut trade = self.traced.known().map(story::notes_of).unwrap_or_default();
        trade.iter_mut().for_each(|(_, notes)| notes.retain(|n| *n != NO_PROOF));
        story::unknowns_of(&[
            ("On the evidence", vec![said("", &self.gate)]),
            ("On the news", news.iter().map(|(day, notes)| said(day.as_str(), notes)).collect()),
            ("On the model", model.iter().filter_map(|(who, r)| Some(said(*who, &r.known()?.notes))).collect()),
            ("On the trade statistics", trade),
        ])
    }
}

/// The part that says how to compute all of it again.
fn checked(run: &Run) -> Vec<Block> {
    let m = &run.manifest;
    let day = words::day(dragonfly_core::day(m.begun));
    vec![
        Block::Heading("How to check this".into()),
        Block::Paragraph(t(format!(
            "Version {} of Dragonfly computed this on {day}. No number was written by a person or by a language model: each \
             stands in the files of the run, and {NUMBERS} says where. The command dragonfly replay {} computes every step again \
             from the stored documents and compares every byte.",
            m.dragonfly, m.shock_id
        ))),
    ]
}

/// Writes the texts of a run into its folder, and gives back what is in them. `store` has the names of the goods.
pub fn write(run: &mut Run, store: &Store) -> Result<Findings, Failure> {
    let mut found = Findings::of(run)?;
    if run.file(GOODS)?.is_none() {
        found.goods = Goods::of(store, &codes(&found))?;
        run.write(GOODS, &pretty(&found.goods))?;
    }
    run.write(NUMBERS, &pretty(&found.facts.all()))?;
    let (title, blocks) = (words::headline(&found.shock), found.blocks(run));
    run.write(REPORT, doc::html(&title, &blocks).as_bytes())?;
    run.write(BRIEF, doc::markdown(&title, &with_hints(blocks)).as_bytes())?;
    Ok(found)
}

/// What somebody can open in the page stands nowhere else. So each part of a text says at its end what the page has in addition.
pub fn with_hints(blocks: Vec<Block>) -> Vec<Block> {
    let (mut out, mut more) = (Vec::new(), Vec::<String>::new());
    let small = |s: String| s.chars().take(1).flat_map(char::to_lowercase).chain(s.chars().skip(1)).collect();
    for b in blocks.into_iter().map(Some).chain([None]) {
        if matches!(b, None | Some(Block::Heading(_))) && !more.is_empty() {
            out.push(Block::Paragraph(t(format!("{REPORT} has more on this: {}.", more.join("; ")))));
            more.clear();
        }
        match b {
            Some(Block::More(what, _)) => {
                let what = small(what);
                if !more.contains(&what) {
                    more.push(what);
                }
            }
            b => out.extend(b),
        }
    }
    out
}

/// Where the texts of a run are.
pub fn paths(run: &Run) -> [PathBuf; 2] {
    [BRIEF, REPORT].map(|f| run.path.join(f))
}

/// Every good that is named anywhere in a run, with the edition of its code.
fn codes(f: &Findings) -> Vec<(dragonfly_core::Hs6, dragonfly_core::HsRevision)> {
    let mut all: std::collections::BTreeSet<_> = f.shock.hs_codes.iter().map(|c| (*c, f.shock.revision())).collect();
    for r in [&f.demand, &f.supply].into_iter().filter_map(Maybe::known) {
        all.extend(r.trade.iter().map(|t| (t.hs_code, t.hs_revision)));
        all.extend(r.watchlist.iter().map(|w| (w.hs_code, w.hs_revision)));
    }
    all.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use dragonfly_core::Moment;
    use serde_json::json;

    use super::*;
    use crate::runs::Held;

    /// What was checked would be missing from the brief, and nobody would know.
    #[test]
    fn checks_that_cannot_be_read_are_not_left_out() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::open_scratch(d.path()).unwrap();
        let shock = story::tests::shock();
        let with = |checks: Value| {
            let held = Held::take(d.path(), shock.shock_id.as_str()).unwrap();
            let mut run = Run::begin(&held, &store, &shock.shock_id, true, json!({})).unwrap();
            let gate = json!({"outcome": "verified", "shock_id": shock.shock_id, "shock": shock, "goods": "listed",
                "countries": "named", "published": "2025-06-24", "refused": [], "checks": checks, "notes": []});
            run.add(flow::SHOCK, "emit_policy_shock", json!({}), Moment::default(), gate.to_string().as_bytes())
                .unwrap();
            Findings::of(&run).map(|f| f.checks.len())
        };
        let check = json!({"claim": "hs_codes: 854231", "words": "8542.31.00 Processors.", "place": "Annex"});
        assert_eq!(with(json!([check])).unwrap(), 1);
        let why = with(json!([{"question": "Does it name the goods?"}])).unwrap_err().0;
        assert!(why.contains("01-shock.json: ") && why.ends_with("computes it anew"), "{why}");
    }

    #[test]
    fn the_text_names_what_only_the_page_has() {
        let more = |s: &str| Block::More(s.into(), vec![Block::Paragraph(t("Hidden."))]);
        let heading = |s: &str| Block::Heading(s.into());
        let blocks = vec![
            heading("Trade"),
            more("Who else was looked at"),
            Block::Smaller("870380".into()),
            more("20 weak signs, no finding"),
            more("Who else was looked at"),
            heading("Prices"),
            Block::Paragraph(t("None.")),
            heading("Sources"),
            more("Every document with its hash"),
        ];
        let md = doc::markdown("x", &with_hints(blocks));
        let hint = "report.html has more on this: who else was looked at; 20 weak signs, no finding.\n\n## Prices";
        assert!(md.contains(hint), "{md}");
        assert!(md.ends_with("report.html has more on this: every document with its hash.\n"), "{md}");
        assert_eq!(md.matches(REPORT).count(), 2, "{md}");
    }
}
