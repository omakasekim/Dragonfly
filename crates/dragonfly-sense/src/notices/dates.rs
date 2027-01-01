//! Days in the text of a notice, and whether something begins or ends on them.

use std::ops::Range;
use std::sync::LazyLock;

use dragonfly_core::Date;
use regex::Regex;

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

static DAY: LazyLock<Regex> = LazyLock::new(|| {
    let month = r"(?P<MONTH>jan(?:uary)?|feb(?:ruary)?|mar(?:ch)?|apr(?:il)?|may|june?|july?|aug(?:ust)?|sept?(?:ember)?|oct(?:ober)?|nov(?:ember)?|dec(?:ember)?)\.?";
    let us =
        format!(r"\b{}\s+(?P<d1>[0-9]{{1,2}})(?:st|nd|rd|th)?,?\s+(?P<y1>[0-9]{{4}})\b", month.replace("MONTH", "m1"));
    let eu =
        format!(r"\b(?P<d2>[0-9]{{1,2}})(?:st|nd|rd|th)?\s+{}\s+(?P<y2>[0-9]{{4}})\b", month.replace("MONTH", "m2"));
    let points = r"\b(?P<d3>[0-9]{1,2})\.(?P<m3>[0-9]{1,2})\.(?P<y3>[0-9]{4})\b";
    let iso = r"\b(?P<y4>[0-9]{4})-(?P<m4>[0-9]{2})-(?P<d4>[0-9]{2})\b";
    Regex::new(&format!("(?i){us}|{eu}|{points}|{iso}")).expect("a pattern")
});

/// What happens on a day, by the words before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Begins,
    /// Something ends there, or must have happened before.
    Ends,
    Other,
}

static BEGIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:on or after|effective(?: date)?|asof|from|beginning|starting|commencing|applicable|appl(?:y|ies)(?: from| on)?|(?:into|in) force(?: on| from)?|takes? effect)\b[^.;]*$",
    )
    .expect("a pattern")
});

static END: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:until|through|thru|expir\w*|before|prior to|no later than|not later than|by|ends?|ending|dated|of|published|signed|issued|pursuant to)\b[^.;]*$",
    )
    .expect("a pattern")
});

/// "The rule that became effective February 24, 2023", "a rule which takes effect on": the day is that of another document, or of
/// what was before. The first day of what a notice lays down itself is never told like that.
static ELSEWHERE: LazyLock<Regex> = LazyLock::new(|| {
    let paper = r"(?:rules?|orders?|notices?|regulations?|proclamations?|directives?|decisions?|determinations?|acts?|agreements?|amendments?|laws?)";
    let old = r"(?:became|was|were|went|came|took|had been|has been|have been)";
    let state = r"(?:effective|applicable|applied|imposed|effect|(?:in|into) (?:force|effect))";
    Regex::new(&format!(
        r"(?i)(?:\b{old} (?:\w+ )?{state}\b|\bentered into (?:force|effect)\b|\b(?:that|which|duty|duties|tariffs?|rates?|it|they) (?:applied|began|started|commenced)\b|\b{paper},? (?:that|which) (?:is|are|will|shall|becomes?|takes?|enters?|comes?|applies|apply)\b)[^.;]*$"
    ))
    .expect("a pattern")
});

/// "30 days after July 1, 2025", "one year from July 1, 2025", "after July 1, 2025": what happens then happens on another day.
static ANOTHER_DAY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:\b(?:days?|weeks?|months?|years?) (?:after|following|from)|\bafter)(?: the)?\s*$")
        .expect("a pattern")
});
static ON_OR_AFTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b(?:on|at),? (?:or|and),? after\s*$").expect("a pattern"));

/// Every day that a text names, where it stands, and what happens on it.
pub fn days(text: &str) -> Vec<(Range<usize>, Date, Role)> {
    let mut out: Vec<(Range<usize>, Date, Role)> = Vec::new();
    for c in DAY.captures_iter(text) {
        let get = |n: &str| c.name(n).map(|m| m.as_str());
        let month = |m: &str| match m.parse::<i8>() {
            Ok(n) => Some(n),
            Err(_) => MONTHS.iter().position(|x| m.to_ascii_lowercase().starts_with(x)).map(|i| i as i8 + 1),
        };
        let found = (1..=4).find_map(|i| {
            let (y, m, d) = (get(&format!("y{i}"))?, get(&format!("m{i}"))?, get(&format!("d{i}"))?);
            Date::new(y.parse().ok()?, month(m)?, d.parse().ok()?).ok()
        });
        let at = c.get(0).expect("the whole match").range();
        let Some(day) = found else { continue };
        // Of the words before it only those behind the last day count.
        let from = out.last().map_or(0, |l| l.0.end);
        let before = &text[from..at.start];
        let mut start = before.len().saturating_sub(160);
        while !before.is_char_boundary(start) {
            start += 1;
        }
        // These points end no sentence, and this "of" does not stand for itself.
        let before =
            before[start..].to_lowercase().replace("a.m.", "am").replace("p.m.", "pm").replace("as of", "asof");
        let before = before.as_str();
        let last = |r: &Regex| {
            // The last place at which it fits: the pattern itself takes the first one.
            let mut at = None;
            let mut from = 0;
            while let Some(m) = r.find_at(before, from) {
                at = Some(m.start());
                from = m.start() + before[m.start()..].chars().next().map_or(1, char::len_utf8);
            }
            at
        };
        let role = match (last(&BEGIN), last(&END)) {
            (Some(b), Some(e)) if b < e => Role::Ends,
            (Some(_), _) if ELSEWHERE.is_match(before) => Role::Other,
            (Some(_), _) if ANOTHER_DAY.is_match(before) && !ON_OR_AFTER.is_match(before) => Role::Other,
            (Some(_), _) => Role::Begins,
            (None, Some(_)) => Role::Ends,
            (None, None) => Role::Other,
        };
        // "July 6, 2018 and August 23, 2018": the same happens on the second.
        let role = match (role, out.last()) {
            (Role::Other, Some(l)) if matches!(before.trim(), "," | "and" | "or" | ", and" | "through" | "to") => l.2,
            (r, _) => r,
        };
        out.push((at, day, role));
    }
    out
}

/// The day in a text such as `March 3, 2025`.
pub(super) fn us(text: &str) -> Option<Date> {
    days(text).first().map(|d| d.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_in_a_text() {
        for (text, all) in [
            (
                "entered for consumption, or withdrawn from warehouse for consumption, on or after 12:01 a.m. eastern time on \
                 February 4, 2025, except those loaded before February 1, 2025",
                vec![("2025-02-04", Role::Begins), ("2025-02-01", Role::Ends)],
            ),
            ("This rule is effective on May 19, 2023.", vec![("2023-05-19", Role::Begins)]),
            ("It shall apply from 16 May 2025.", vec![("2025-05-16", Role::Begins)]),
            ("effective 30 days after July 1, 2025", vec![("2025-07-01", Role::Other)]),
            ("effective one year from July 1, 2025", vec![("2025-07-01", Role::Other)]),
            ("effective on a day to be announced after July 1, 2025", vec![("2025-07-01", Role::Other)]),
            ("effective for goods entered on and after July 1, 2025", vec![("2025-07-01", Role::Begins)]),
            ("until 31 December 2025", vec![("2025-12-31", Role::Ends)]),
            ("an omission in the rule that became effective February 24, 2023", vec![("2023-02-24", Role::Other)]),
            ("the order which takes effect on March 4, 2025", vec![("2025-03-04", Role::Other)]),
            ("the duties that applied from July 6, 2018", vec![("2018-07-06", Role::Other)]),
            ("the Agreement entered into force on 1 July 2020", vec![("2020-07-01", Role::Other)]),
            ("goods that were entered for consumption on or after July 6, 2018", vec![("2018-07-06", Role::Begins)]),
            ("a duty that takes effect on July 6, 2018", vec![("2018-07-06", Role::Begins)]),
            ("the notice of April 6, 2018 (83 FR 14906)", vec![("2018-04-06", Role::Ends)]),
            (
                "Regulation (EU) 2018/724 of 16 May 2018 (OJ L 122, 17.5.2018, p. 14)",
                vec![("2018-05-16", Role::Ends), ("2018-05-17", Role::Other)],
            ),
            (
                "as of 12:01 a.m. on Sept. 27, 2024 through January 1, 2025",
                vec![("2024-09-27", Role::Begins), ("2025-01-01", Role::Ends)],
            ),
            ("in 2025 on February 30, 2025", vec![]),
        ] {
            let got: Vec<_> = days(text).into_iter().map(|(_, d, r)| (d.to_string(), r)).collect();
            let want: Vec<_> = all.into_iter().map(|(d, r)| (d.to_string(), r)).collect();
            assert_eq!(got, want, "{text}");
        }
        assert_eq!(us("March 3, 2025"), Some(Date::constant(2025, 3, 3)));
        assert_eq!(us("soon"), None);
    }
}
