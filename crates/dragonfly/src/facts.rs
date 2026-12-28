//! The numbers of a run that may stand in a text.
//!
//! Each has a name, the text as a person reads it, and the place in the files of the run where it stands. The text is made
//! from the value at that place and from nothing else, so nobody can get a number into a brief that is not in the run.

use std::collections::HashMap;

use dragonfly_core::{Date, Range};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::doc::Span;
use crate::format;

/// How the value at a place is to be written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Show {
    /// Money in the unit of the table, such as `MIO_EUR`.
    Table(String),
    /// The same with the sign turned: a loss of 5 is a change of -5.
    LostTable(String),
    Usd,
    Percent,
    /// A percentage that somebody has decided, with every digit.
    Exact,
    LostPercent,
    /// From 0 to 1, written in percent.
    Share,
    Number,
    /// The day of a moment.
    Day,
    Text,
}

/// A number, or a short text, with its origin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Fact {
    /// Such as `demand.total`.
    pub id: String,
    pub text: String,
    /// What it is, for somebody who looks for one.
    pub what: String,
    /// The file of the run, and the place in it as a JSON pointer.
    pub file: String,
    pub pointer: String,
}

impl Fact {
    pub fn span(&self) -> Span {
        Span::Fact(self.text.clone(), format!("{} {}", self.file, self.pointer))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    list: Vec<Fact>,
    places: HashMap<String, usize>,
}

impl Facts {
    /// Takes the value at `pointer` in a file of the run. Nothing happens if there is none, or if it has another form.
    pub fn add(&mut self, id: &str, what: &str, (file, json): (&str, &Value), pointer: &str, show: &Show) {
        let text = json.pointer(pointer).and_then(|v| written(v, show));
        let Some(text) = text.filter(|_| valid_id(id) && !self.places.contains_key(id)) else { return };
        self.places.insert(id.into(), self.list.len());
        let (id, what, file, pointer) = (id.into(), what.into(), file.into(), pointer.into());
        self.list.push(Fact { id, text, what, file, pointer });
    }

    pub fn get(&self, id: &str) -> Option<&Fact> {
        self.places.get(id).map(|i| &self.list[*i])
    }

    /// In the order in which they were added.
    pub fn all(&self) -> &[Fact] {
        &self.list
    }

    /// The names that are nearest to one that does not exist, for whoever has mistyped it.
    pub fn near(&self, id: &str) -> Vec<&str> {
        let parts = |s: &str| s.split(['.', '_']).map(str::to_lowercase).collect::<Vec<_>>();
        let wanted = parts(&crate::text::line(id, 200));
        let shared = |f: &Fact| parts(&f.id).iter().filter(|p| wanted.contains(p)).count();
        let mut found: Vec<(usize, &str)> =
            self.list.iter().map(|f| (shared(f), f.id.as_str())).filter(|f| f.0 > 0).collect();
        found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        found.into_iter().take(5).map(|f| f.1).collect()
    }
}

/// Letters, digits, `_` and `.`, and nothing that would mean something in Markdown or HTML.
pub fn valid_id(id: &str) -> bool {
    (1..=100).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'.')
}

fn written(v: &Value, show: &Show) -> Option<String> {
    if v.as_object().is_some_and(|o| o.len() == 1 && o.get("unknown").is_some_and(Value::is_string)) {
        return Some("not known".into());
    }
    let turned = matches!(show, Show::LostTable(_) | Show::LostPercent);
    let one = |x: f64| {
        let x = if turned { -x } else { x };
        match show {
            Show::Table(unit) | Show::LostTable(unit) => format::in_millions(x, unit),
            Show::Usd => format::money(x, "USD"),
            Show::Percent | Show::LostPercent => format::percent(x),
            Show::Exact => format::exact(x),
            Show::Share => format::percent(x * 100.0),
            _ => format::number(x, 4),
        }
    };
    match (v, show) {
        (Value::String(s), Show::Text) => Some(crate::text::line(s, 200)),
        (Value::String(s), Show::Day) => {
            let day = s.get(..10)?.parse::<Date>().ok()?;
            Some(day.to_string())
        }
        (_, Show::Text | Show::Day) => None,
        (Value::Number(n), _) => n.as_f64().map(one),
        (Value::Object(_), _) => {
            let r: Range = serde_json::from_value(v.clone()).ok()?;
            let r = if turned { Range { low: r.high, central: r.central, high: r.low } } else { r };
            Some(format::range(&r, one))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_text_says_what_stands_at_its_place() {
        let v = json!({
            "total": {"low": -250.0, "central": -219.9168, "high": -190.25},
            "gap": {"unknown": "nobody has looked"},
            "ratio": 0.4, "usd": 5300000, "day": "2025-07-01T00:00:00Z", "name": "a\nb", "list": [1]
        });
        let mut f = Facts::default();
        let mut add = |id: &str, pointer: &str, show: Show| f.add(id, "", ("steps/01-x.json", &v), pointer, &show);
        add("lost", "/total", Show::LostTable("MIO_EUR".into()));
        add("change", "/total", Show::Table("MIO_EUR".into()));
        add("gap", "/gap", Show::Usd);
        add("ratio", "/ratio", Show::Share);
        add("usd", "/usd", Show::Usd);
        add("day", "/day", Show::Day);
        add("name", "/name", Show::Text);
        add("list", "/list", Show::Number);
        add("not_there", "/nothing", Show::Number);
        add("bad id", "/ratio", Show::Number);
        add("ratio", "/usd", Show::Usd);
        let texts: Vec<_> = f.all().iter().map(|f| (f.id.as_str(), f.text.as_str())).collect();
        assert_eq!(
            texts,
            [
                ("lost", "220 million EUR (190 to 250)"),
                ("change", "−220 million EUR (−250 to −190)"),
                ("gap", "not known"),
                ("ratio", "40 %"),
                ("usd", "5.3 million USD"),
                ("day", "2025-07-01"),
                ("name", "a b"),
            ]
        );
        assert_eq!(f.get("ratio").unwrap().pointer, "/ratio", "the first one stays");
    }

    #[test]
    fn near_names_help_after_a_mistake() {
        let v = json!({"x": 1});
        let mut f = Facts::default();
        for id in ["demand.total", "demand.TKL_C26.lost", "supply.total", "trace.absorption"] {
            f.add(id, "", ("f", &v), "/x", &Show::Number);
        }
        assert_eq!(f.near("demand.totals"), ["demand.TKL_C26.lost", "demand.total"]);
        assert_eq!(f.near("demand.tkl_c26"), ["demand.TKL_C26.lost", "demand.total"]);
        assert!(f.near("?").is_empty() && f.get("demand.totals").is_none());
    }
}
