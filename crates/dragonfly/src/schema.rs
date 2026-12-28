//! What the tools take and give, as JSON Schema.
//!
//! The schemas are written by hand, for the reader on the other side. What counts is the Rust type behind each tool, which
//! refuses everything that it does not know; the tests hold the two against each other.

use dragonfly_core::{Channel, HsRevision, Instrument, Registry};
use serde_json::{Map, Value, json};

/// An object that takes these properties and no others.
pub fn object(required: &[&str], properties: Value) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// An object of which only the most important properties are described.
pub fn result(required: &[&str], properties: Value) -> Value {
    json!({"type": "object", "properties": properties, "required": required})
}

pub fn text(about: &str, longest: usize) -> Value {
    json!({"type": "string", "description": about, "minLength": 1, "maxLength": longest})
}

pub fn pattern(about: &str, pattern: &str) -> Value {
    json!({"type": "string", "description": about, "pattern": pattern})
}

pub fn one_of(about: &str, names: &[&str]) -> Value {
    json!({"type": "string", "description": about, "enum": names})
}

pub fn country(about: &str) -> Value {
    pattern(&format!("{about}: three letters of ISO 3166, such as USA"), "^[A-Z]{3}$")
}

pub fn party(about: &str) -> Value {
    pattern(
        &format!("{about}: three letters of ISO 3166, such as USA, or EU for the European Union"),
        "^([A-Z]{3}|EU)$",
    )
}

pub fn hs() -> Value {
    pattern("Six digits of the Harmonized System without a point, such as 854231", "^[0-9]{6}$")
}

pub fn day(about: &str) -> Value {
    pattern(&format!("{about}, such as 2026-12-28"), "^[0-9]{4}-[0-9]{2}-[0-9]{2}$")
}

pub fn period() -> Value {
    pattern(
        "A year such as 2025, a month such as 2025-07, or the first and the last month such as 2025-01..2025-06",
        "^[0-9]{4}(-[0-9]{2})?(\\.\\.[0-9]{4}(-[0-9]{2})?)?$",
    )
}

pub fn shock_id() -> Value {
    pattern("The id that emit_policy_shock gave back, such as shk_2026_001", "^shk_[a-z0-9_]{1,56}$")
}

pub fn registry() -> Value {
    one_of("The official list or journal to look in", &Registry::ALL.map(Registry::as_str))
}

/// The input of `emit_policy_shock`: the shock itself.
pub fn policy_shock() -> Value {
    let evidence = json!({
        "type": "array", "minItems": 1, "maxItems": dragonfly_core::PolicyShock::MAX_EVIDENCE,
        "description": "What proves it. The program looks up each item in the document that it has stored itself.",
        "items": {"oneOf": [
            object(&["kind", "quote", "url", "sha256"], json!({
                "kind": {"const": "notice", "description": "Words of an official notice"},
                "quote": text("Exactly as they stand in the document", dragonfly_core::PolicyShock::MAX_QUOTE),
                "url": text("The address of the document, as a tool gave it", 2000),
                "sha256": pattern("The hash of the document, as a tool gave it", "^[0-9a-f]{64}$"),
            })),
            object(&["kind", "registry", "entry_id", "url", "sha256"], json!({
                "kind": {"const": "registry_entry", "description": "An entry of an official list"},
                "registry": registry(),
                "entry_id": text("The number or name that the list itself gives to the entry", 200),
                "url": text("The address of the list, as a tool gave it", 2000),
                "sha256": pattern("The hash of the list, as a tool gave it", "^[0-9a-f]{64}$"),
            })),
        ]},
    });
    let value = |about: &str| json!({"type": "number", "description": about});
    let kind = |name: &str| json!({"const": name});
    object(
        &[
            "shock_id",
            "timestamp_utc",
            "source_country",
            "target_country",
            "channel",
            "instrument",
            "hs_codes",
            "magnitude",
            "confidence",
            "evidence_urls",
            "evidence",
        ],
        json!({
            "shock_id": pattern("A new name for it: shk_ and then small letters, digits and _, such as shk_2026_001", "^shk_[a-z0-9_]{1,56}$"),
            "timestamp_utc": text("When it takes effect, such as 2026-12-28T00:00:00Z", 40),
            "source_country": party("Who has taken the measure"),
            "target_country": party("At whom it is aimed"),
            "channel": one_of("The kind of tension that it belongs to", &Channel::ALL.map(Channel::as_str)),
            "instrument": one_of("What kind of measure it is", &Instrument::ALL.map(Instrument::as_str)),
            "direction": one_of(
                "Only if other trade is touched than usual, seen from source_country: a tariff touches its imports, an \
                 export control its exports, a sanction and a chokepoint both",
                &["imports", "exports", "both"],
            ),
            "hs_codes": {"type": "array", "items": hs(), "minItems": 1, "maxItems": dragonfly_core::PolicyShock::MAX_CODES,
                "uniqueItems": true, "description": "The goods. Each code has to stand in the evidence."},
            "hs_revision": {"enum": HsRevision::ALL,
                "description": "The edition of the codes, only if it is another than the one in force on that day"},
            "magnitude": {"description": "How strong it is, as the evidence says it", "oneOf": [
                object(&["type", "value"], json!({"type": kind("ad_valorem_pct"),
                    "value": value("Percent of the value, on top of what was there before. Only for a tariff")})),
                object(&["type", "value"], json!({"type": kind("volume_change_pct"),
                    "value": value("Percent of the quantity: -40 is a cut by 40 %")})),
                object(&["type"], json!({"type": {"enum": ["ban", "not_stated"],
                    "description": "ban: nothing may pass. not_stated: the evidence names no strength, or not the same for all of \
                                    these goods"}})),
            ]},
            "confidence": {"type": "number", "minimum": 0, "maximum": 1,
                "description": "Give 0. The program works it out from the kind of evidence, and what stands here does not count"},
            "evidence_urls": {"type": "array", "items": text("An address", 2000), "minItems": 1,
                "description": "The addresses in evidence, each once"},
            "evidence": evidence,
        }),
    )
}

/// What is wrong with a value, by the few words of JSON Schema that are used here. `None` if it conforms.
///
/// The server does not use it, the types do that better. It is for the tests, and for whoever wants to check a file.
pub fn problem(schema: &Value, v: &Value, at: &str) -> Option<String> {
    let s = schema.as_object()?;
    let no = |what: String| Some(format!("{}: {what}", if at.is_empty() { "/" } else { at }));
    let kind = match v {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    };
    let is = |t: &Value| t == kind || (t == "integer" && v.as_f64().is_some_and(|n| n.fract() == 0.0));
    match s.get("type") {
        Some(Value::Array(some)) if !some.iter().any(is) => return no(format!("{kind} is not one of {}", json!(some))),
        Some(one @ Value::String(_)) if !is(one) => return no(format!("{kind} instead of {one}")),
        _ => {}
    }
    if s.get("const").is_some_and(|c| c != v) {
        return no(format!("not {}", s["const"]));
    }
    if s.get("enum").and_then(Value::as_array).is_some_and(|e| !e.contains(v)) {
        return no(format!("not one of {}", s["enum"]));
    }
    if let Some(some) = s.get("oneOf").and_then(Value::as_array) {
        let fit = some.iter().filter(|o| problem(o, v, at).is_none()).count();
        if fit != 1 {
            return no(format!("{fit} of the {} forms fit", some.len()));
        }
    }
    let number = |key: &str| s.get(key).and_then(Value::as_f64);
    let size =
        |low: &str, high: &str, n: f64| number(low).is_some_and(|m| n < m) || number(high).is_some_and(|m| n > m);
    match v {
        Value::Number(n) if size("minimum", "maximum", n.as_f64()?) => no(format!("{n} is out of bounds")),
        Value::String(t) if size("minLength", "maxLength", t.chars().count() as f64) => {
            no("too short or too long".into())
        }
        Value::String(t) => {
            let p = s.get("pattern").and_then(Value::as_str)?;
            if fits(p, t) { None } else { no(format!("{t:?} is not like {p}")) }
        }
        Value::Array(a) => {
            if size("minItems", "maxItems", a.len() as f64) {
                return no(format!("{} items", a.len()));
            }
            let items = s.get("items")?;
            a.iter().enumerate().find_map(|(i, x)| problem(items, x, &format!("{at}/{i}")))
        }
        Value::Object(o) => {
            let nothing = Map::new();
            let known = s.get("properties").and_then(Value::as_object).unwrap_or(&nothing);
            let required = s.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
            if let Some(missing) = required.into_iter().find(|r| !o.contains_key(*r)) {
                return no(format!("{missing} is missing"));
            }
            if s.get("additionalProperties") == Some(&Value::Bool(false))
                && let Some(extra) = o.keys().find(|k| !known.contains_key(*k))
            {
                return no(format!("{extra} is not known"));
            }
            o.iter().find_map(|(k, x)| problem(known.get(k)?, x, &format!("{at}/{k}")))
        }
        _ => None,
    }
}

/// Whether a text fits one of the patterns above: `^`, `$`, `(a|b)`, `[..]`, `{n}`, `{a,b}`, `?`, `\.` and plain letters.
fn fits(pattern: &str, s: &str) -> bool {
    #[derive(Clone)]
    enum Part {
        Set(Vec<(char, char)>),
        Either(Vec<Vec<(Part, usize, usize)>>),
    }
    type Chain = Vec<(Part, usize, usize)>;
    fn read(c: &mut std::iter::Peekable<std::str::Chars>) -> Vec<Chain> {
        let mut out = vec![vec![]];
        while let Some(x) = c.next() {
            let part = match x {
                '^' | '$' => continue,
                ')' => break,
                '|' => {
                    out.push(vec![]);
                    continue;
                }
                '(' => Part::Either(read(c)),
                '[' => {
                    let mut set = vec![];
                    while let Some(a) = c.next().filter(|a| *a != ']') {
                        let mut ahead = c.clone();
                        if ahead.next() == Some('-') && ahead.next().is_some_and(|b| b != ']') {
                            c.next();
                            set.push((a, c.next().unwrap_or(a)));
                        } else {
                            set.push((a, a));
                        }
                    }
                    Part::Set(set)
                }
                '\\' => c.next().map_or(Part::Set(vec![]), |e| Part::Set(vec![(e, e)])),
                x => Part::Set(vec![(x, x)]),
            };
            let (low, high) = match c.peek() {
                Some('?') => {
                    c.next();
                    (0, 1)
                }
                Some('{') => {
                    c.next();
                    let inside: String = c.by_ref().take_while(|x| *x != '}').collect();
                    let (a, b) = inside.split_once(',').unwrap_or((&inside, &inside));
                    (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
                }
                _ => (1, 1),
            };
            out.last_mut().expect("never empty").push((part, low, high));
        }
        out
    }
    /// All places at which the chain can end if it begins at `from`.
    fn ends(chain: &[(Part, usize, usize)], s: &[char], from: usize) -> Vec<usize> {
        let mut at = vec![from];
        for (part, low, high) in chain {
            let mut done = if *low == 0 { at.clone() } else { vec![] };
            let mut now = at;
            for n in 1..=*high {
                now = now
                    .iter()
                    .flat_map(|i| match part {
                        Part::Set(set) => {
                            let hit = s.get(*i).is_some_and(|c| set.iter().any(|(a, b)| (a..=b).contains(&c)));
                            if hit { vec![i + 1] } else { vec![] }
                        }
                        Part::Either(some) => some.iter().flat_map(|c| ends(c, s, *i)).collect(),
                    })
                    .collect();
                now.sort_unstable();
                now.dedup();
                if n >= *low {
                    done.extend(&now);
                }
            }
            done.sort_unstable();
            done.dedup();
            at = done;
        }
        at
    }
    let s: Vec<char> = s.chars().collect();
    read(&mut pattern.chars().peekable()).iter().any(|c| ends(c, &s, 0).contains(&s.len()))
}

#[cfg(test)]
mod tests {
    use dragonfly_core::PolicyShock;

    use super::*;
    use crate::story::tests::shock;

    #[test]
    fn patterns() {
        for (p, yes, no) in [
            ("^[A-Z]{3}$", &["USA"][..], &["US", "USAA", "usa", ""][..]),
            ("^([A-Z]{3}|EU)$", &["USA", "EU"], &["E", "EUR1", "eu"]),
            ("^shk_[a-z0-9_]{1,56}$", &["shk_1", "shk_a_b"], &["", "a", "shk_", "shk_A", "shk_a-b"]),
            (
                "^[0-9]{4}(-[0-9]{2})?(\\.\\.[0-9]{4}-[0-9]{2})?$",
                &["2025", "2025-07", "2025-01..2025-06"],
                &["2025-7", "2025-01.2025-06", "25", "2025-01..2025"],
            ),
        ] {
            assert!(yes.iter().all(|s| fits(p, s)), "{p}");
            assert!(no.iter().all(|s| !fits(p, s)), "{p}");
        }
    }

    #[test]
    fn a_schema_finds_what_is_wrong() {
        let s = object(&["a"], json!({"a": hs(), "n": {"type": "integer", "minimum": 1, "maximum": 3}}));
        let p = |v: Value| problem(&s, &v, "");
        assert_eq!(p(json!({"a": "854231", "n": 3})), None);
        assert_eq!(p(json!({"n": 3})).unwrap(), "/: a is missing");
        assert_eq!(p(json!({"a": "854231", "b": 1})).unwrap(), "/: b is not known");
        assert_eq!(p(json!({"a": 854231})).unwrap(), "/a: number instead of \"string\"");
        assert!(p(json!({"a": "854231", "n": 4})).is_some() && p(json!({"a": "854231", "n": 1.5})).is_some());
        assert_eq!(p(json!([])).unwrap(), "/: array instead of \"object\"");
    }

    /// The schema and the type take the same shocks, in every form that there is.
    #[test]
    fn the_schema_of_a_shock_is_that_of_its_type() {
        let s = policy_shock();
        let good = serde_json::to_value(shock()).unwrap();
        let both = |v: &Value| (problem(&s, v, "").is_none(), serde_json::from_value::<PolicyShock>(v.clone()).is_ok());
        assert_eq!(both(&good), (true, true), "{:?}", problem(&s, &good, ""));
        let with = |pointer: &str, x: Value| {
            let mut v = good.clone();
            let (parent, key) = pointer.rsplit_once('/').unwrap();
            v.pointer_mut(parent).unwrap()[key] = x;
            v
        };
        for m in [
            json!({"type": "volume_change_pct", "value": -40.0}),
            json!({"type": "ban"}),
            json!({"type": "not_stated"}),
        ] {
            assert_eq!(both(&with("/magnitude", m.clone())), (true, true), "{m}");
        }
        for r in Registry::ALL {
            let e = json!([{"kind": "registry_entry", "registry": r, "entry_id": "1", "url": "https://a", "sha256": "0".repeat(64)}]);
            assert_eq!(both(&with("/evidence", e)), (true, true), "{r:?}");
        }
        for d in ["imports", "exports", "both"] {
            assert_eq!(both(&with("/direction", json!(d))), (true, true));
        }
        for edition in HsRevision::ALL {
            assert_eq!(both(&with("/hs_revision", json!(edition))), (true, true), "{edition}");
        }
        for (pointer, bad) in [
            ("/magnitude", json!({"type": "ban", "value": 1})),
            ("/magnitude", json!({"type": "not_stated", "value": 25})),
            ("/magnitude", json!({"type": "ban", "reason": "x"})),
            ("/magnitude", json!({"type": "embargo"})),
            ("/magnitude", json!({"type": "ad_valorem_pct"})),
            ("/magnitude", json!({"type": "ad_valorem_pct", "value": "25"})),
            ("/instrument", json!("war")),
            ("/channel", json!("Kinetic")),
            ("/source_country", json!("us")),
            ("/hs_codes", json!(["8542.31"])),
            ("/hs_codes", json!([854231])),
            ("/hs_revision", json!("HS2020")),
            ("/shock_id", json!("../x")),
            ("/evidence", json!([{"kind": "notice", "quote": "x", "url": "https://a"}])),
            ("/evidence", json!([{"kind": "rumour", "quote": "x", "url": "https://a", "sha256": "0".repeat(64)}])),
            ("/something", json!(1)),
        ] {
            assert_eq!(both(&with(pointer, bad.clone())), (false, false), "{pointer} {bad}");
        }
    }
}
