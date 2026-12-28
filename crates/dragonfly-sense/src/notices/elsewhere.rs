//! What a notice says of the claimed goods, or of the country, in a sentence that is no part of the measure.
//!
//! A list in an annex puts goods under a measure, and a sentence ten pages before it can say that they are exempt, that their duty
//! is another one, or that it begins later. No program understands every such sentence. This one puts the same word for the goods,
//! or for the country, into the clause that names them, and looks at what the clause says of this word. What frees them stands
//! against the claim, and what makes something depend on something is told.

use std::ops::Range;
use std::sync::LazyLock;

use dragonfly_core::{Date, Hs6};
use regex::Regex;

use super::clauses;
use super::codes::{Cover, Found};
use super::dates::{self, Role};
use super::phrases::{HARMLESS, NARROWED, NEXT_ONE, PARTS, Rate, SOME_BEFORE, Says, Sentence, blanked, rate_in};
use super::text::Low;
use crate::countries::{self, Who};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Stance {
    /// Nothing against the claim.
    Silent,
    /// It depends on something.
    Open,
    Against,
}

/// What stands in a clause for the goods or for the country. A made-up word, which the patterns below can take for a name.
const HERE: &str = "claimedhere";

fn pattern(p: &str) -> Regex {
    Regex::new(p).expect("a pattern")
}

/// What a clause can say of the word.
struct Patterns {
    /// "Tokelau is exempt", "goods of 8542 may continue to enter free of duty".
    is_free: Regex,
    /// "The duties do not apply to Tokelau."
    not_on_it: Regex,
    /// "No duty is due on goods of 8542."
    no_duty: Regex,
    /// "This order exempts Tokelau."
    frees_it: Regex,
    /// "8542.31.00 was listed by mistake."
    by_mistake: Regex,
    /// "The duty on products of Tokelau", "for products of Tokelau the duty".
    duty_on_it: Regex,
    /// "Applies to products of Tokelau", which may go on with "only if".
    on_it: Regex,
}

impl Patterns {
    /// `goods`: how the word can stand in a clause, with what belongs to it.
    fn new(goods: &str) -> Patterns {
        const BE: &str = r"(?:is|are|was|were|be|has been|have been|shall be|will be|remains?|shall remain|will remain|stays?|continues? to|may continue to|shall|will|may|should)";
        const DUTY: &str = r"(?:dut(?:y|ies)|tariffs?|rates?)";
        Patterns {
            is_free: pattern(&format!(
                r"{HERE}(?:,? [\w-]+){{0,6}}?,? {BE} (?:(?:\w+ ){{0,4}}?(?:exempt|exempted|excluded|excepted|spared|removed|deleted|struck|free(?: of| from|[,.;]|$)|duty-free)|(?:\w+ ){{0,2}}?(?:not|no longer|never|neither) (?:\w+ ){{0,3}}?(?:subject|covered|included|affected|concerned|among|listed|named|meant|part|liable|within|hit|taxed|targeted|dutiable))(?:\W|$)"
            )),
            not_on_it: pattern(&format!(
                r"\b(?:not|no longer|never|neither|nor|nothing|none)\b(?: \w+){{0,5}}? (?:appl(?:y|ies|ied|icable)|extends?|extended|concerns?|covers?|includes?|affects?|reach(?:es)?|relates?|address(?:es)?|targets?|imposed?|levied|due|payable|collected|charged|owed|assessed)(?: \w+){{0,2}}? {goods}"
            )),
            no_duty: pattern(&format!(
                r"\bno (?:\w+ ){{0,3}}?(?:dut(?:y|ies)|tariffs?|prohibitions?|bans?)\b(?: \w+){{0,6}}? {goods}"
            )),
            frees_it: pattern(&format!(
                r"\b(?:exempt(?:s|ing)?|exclud(?:es?|ing)|remov(?:es?|ing)|delet(?:es?|ing)|strik(?:es?|ing)|free(?:s|ing)|spar(?:es?|ing)|reliev(?:es?|ing)) {goods}"
            )),
            by_mistake: pattern(&format!(
                r"{HERE}\b.{{0,80}}\b(?:by mistake|mistakenly|in error|erroneously|inadvertently)\b"
            )),
            duty_on_it: pattern(&format!(
                r"\b{DUTY}\b(?: \w+){{0,6}}? (?:on|for|to|against|of) {goods}|\b{goods}(?:,? \w+){{0,8}}?,? (?:\w+ )?{DUTY}\b"
            )),
            on_it: pattern(&format!(
                r"\b(?:appl(?:y|ies)|extends?|covers?|imposed|due|subject to)\b(?: \w+){{0,4}}? {goods}"
            )),
        }
    }
}

/// "Products of Tokelau", "Tokelau".
static COUNTRY: LazyLock<Patterns> = LazyLock::new(|| {
    Patterns::new(&format!(
        r"(?:(?:any|all|the|such) )*(?:(?:goods|products?|articles?|imports?|merchandise|items)(?: (?:that|which) are)?(?:,? the| a)?(?: products?)?(?: (?:of|from|originating in|imported from))? (?:the |either )?)?{HERE}(?: (?:goods|products|articles|imports|merchandise|items))?"
    ))
});
/// "Processors of subheading 8542.31.00", "goods classified in 8542.31.00".
static GOODS: LazyLock<Patterns> = LazyLock::new(|| {
    Patterns::new(&format!(
        r"(?:(?:any|all|the|such) )*(?:(?:[\w-]+ ){{1,4}}?(?:of|in|under|within|by|from|to) )?(?:the )?(?:(?:htsus|hts|hts-6|cn|tariff|harmonized) )*(?:(?:(?:sub)?headings?|codes?|chapters?|numbers?|items?|lines?|provisions?) )?\(?{HERE}"
    ))
});

static DEPENDS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\b(?:only|if|unless|provided that|as long as|so long as|to the extent|until|instead|rather than)\b")
});
static OF_DUTIES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:dut(?:y|ies)|tariffs?|rates?)\b"));
static ZERO: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:zero|nil|waived|lifted|0(?:\.0+)? ?(?:%|per ?cent))(?:\W|$)"));
/// "Are 10 percent". What only speaks of a duty of 10 percent does not say that this is the duty.
static IT_IS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:is|are|be|read|amounts? to|equals?|stands? at|remains?)\b(?: \w+){0,4}? [0-9]+(?:[.,][0-9]+)? ?(?:%|per ?cent)",
    )
});
/// What somebody asks for.
static ASKED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:request|ask|propos|suggest|recommend|urg|argu|petition|consider)(?:e|s|es|ed|ing)? (?:that|for|to|whether)\b",
    )
});
/// What was there before the notice.
static SO_FAR: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:presently|currently|already|existing|former|formerly|previous|previously|so far|until now|were|was)\b",
    )
});
/// Between two codes of a list.
static NEXT_CODE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^[ ,;/&-]*(?:(?:and|or|to|through|and/or)[ ,]+)?(?:(?:sub)?headings? |codes? |ex )?$"));

/// What a sentence says of codes that the claim names, for each group of them that stands in the same places.
pub(super) fn of_goods(
    s: &Sentence,
    claimed: impl IntoIterator<Item = Hs6>,
    duty: Option<f64>,
    day: Date,
) -> Vec<(Stance, Vec<Hs6>)> {
    let mut all: Vec<&Found> = s.codes.iter().chain(&s.excepted).chain(&s.named).collect();
    all.sort_by_key(|f| f.at.start);
    all.dedup_by_key(|f| f.at.start);
    let mut groups: Vec<(Vec<Option<Cover>>, Vec<Hs6>)> = Vec::new();
    for hs in claimed {
        let at: Vec<Option<Cover>> = all.iter().map(|f| f.cover(hs)).collect();
        if at.iter().all(Option::is_none) {
            continue;
        }
        match groups.iter_mut().find(|g| g.0 == at) {
            Some(g) => g.1.push(hs),
            None => groups.push((at, vec![hs])),
        }
    }
    groups
        .into_iter()
        .map(|(at, codes)| {
            let spans = all.iter().zip(&at).map(|(f, c)| (f.at.clone(), c.is_some())).collect();
            // Of eight digits that are exempt six can still be hit.
            let whole = at.contains(&Some(Cover::Whole));
            let stance = weigh(s, &marked(s, spans, &NEXT_CODE), &GOODS, whole, duty, day);
            (if whole { stance } else { stance.min(Stance::Open) }, codes)
        })
        .collect()
}

/// What a sentence says of the goods in another annex, in which the claimed ones stand too: "goods listed in Annex B are exempt".
/// `at`: where it names the annex, in small letters.
pub(super) fn of_annex(s: &Sentence, at: usize, duty: Option<f64>, day: Date) -> Stance {
    // What the sentence above names is weighed there.
    let Some(at) = at.checked_sub(s.shift) else { return Stance::Silent };
    let low = Low::of(&s.text);
    let Some(m) = PARTS.find_at(&low.text, at).filter(|m| m.start() == at) else { return Stance::Silent };
    let all = blanked(&low.text, HARMLESS.find_iter(&low.text).map(|m| m.range()));
    let text = format!("{}{HERE}{}", &all[..m.start()], &all[m.end()..]);
    let clauses: Vec<String> =
        clauses::split(&text).into_iter().map(|c| text[c].to_string()).filter(|c| c.contains(HERE)).collect();
    // One that puts this annex under a measure from a later day on is a further step.
    weigh(s, &clauses, &GOODS, s.says.act().is_none(), duty, day)
}

/// What a sentence says of a country as a whole.
pub(super) fn of_country(s: &Sentence, is: impl Fn(Who) -> bool, duty: Option<f64>, day: Date) -> Stance {
    let spans: Vec<_> = countries::mentions(&s.text).into_iter().map(|m| (m.at, is(m.who))).collect();
    if s.says.act().is_some() || !spans.iter().any(|s| s.1) {
        return if spans.iter().any(|s| s.1) && applies_only_if(&marked(s, spans, &NEXT_ONE), &COUNTRY) {
            Stance::Open
        } else {
            Stance::Silent
        };
    }
    weigh(s, &marked(s, spans, &NEXT_ONE), &COUNTRY, true, duty, day)
}

fn applies_only_if(clauses: &[String], p: &Patterns) -> bool {
    clauses.iter().any(|c| p.on_it.is_match(c) && DEPENDS.is_match(c))
}

/// `whole`: it speaks of all goods that the claim means, and not only of some under the same six digits.
fn weigh(s: &Sentence, clauses: &[String], p: &Patterns, whole: bool, duty: Option<f64>, day: Date) -> Stance {
    if s.says.act().is_some() {
        return of_another_measure(s, clauses, p, whole, duty, day);
    }
    let proposes = s.says == Says::Proposes;
    // "If Tokelau answers with duties of its own, the rate may be 50 percent": that is no rate of today.
    let duty = duty.filter(|_| !proposes || s.word.starts_with("should"));
    let mut out = Stance::Silent;
    for clause in clauses {
        let free = [&p.is_free, &p.not_on_it, &p.no_duty, &p.frees_it, &p.by_mistake].into_iter().find_map(|p| {
            let m = p.find(clause)?;
            // "May request that goods of chapter 84 be excluded" frees nothing. "Goods of chapter 84 may enter free of duty" does.
            let is_said = !ASKED.is_match(&clause[..m.start()])
                && (!proposes || s.word.starts_with("if") || m.as_str().contains(&s.word));
            is_said.then(|| some_or_all(clause, m.range()))
        });
        let stance = match free {
            Some(all) => {
                if on_condition(s) {
                    Stance::Open
                } else {
                    all
                }
            }
            None => match p.duty_on_it.find(clause) {
                Some(m)
                    if ZERO.is_match(clause)
                        || IT_IS.is_match(clause) && other_rate(clause, duty)
                        || begins_later(clause, day) =>
                {
                    if SO_FAR.is_match(clause) {
                        Stance::Open
                    } else {
                        some_or_all(clause, m.range())
                    }
                }
                _ if applies_only_if(std::slice::from_ref(clause), p) => Stance::Open,
                _ => Stance::Silent,
            },
        };
        out = out.max(stance);
    }
    out
}

/// A second sentence that lays something down for the same goods. One with a later day of its own and a rate is a further step.
fn of_another_measure(
    s: &Sentence,
    clauses: &[String],
    p: &Patterns,
    whole: bool,
    duty: Option<f64>,
    day: Date,
) -> Stance {
    let from_then = s.begins.is_empty() || s.begins.contains(&day);
    let later = !s.begins.is_empty() && s.begins.iter().all(|d| *d > day);
    if from_then && clauses.iter().any(|c| other_rate(c, duty)) || later && whole && s.rate == Rate::NotStated {
        Stance::Against
    } else if applies_only_if(clauses, p) {
        Stance::Open
    } else {
        Stance::Silent
    }
}

/// Whether a clause means all of the goods, or only "certain" ones, or those "that are listed below".
fn some_or_all(clause: &str, at: Range<usize>) -> Stance {
    let here = clause[at.start..].find(HERE).map_or(at.end, |n| at.start + n);
    let end = (here + HERE.len()).min(clause.len());
    if SOME_BEFORE.is_match(&clause[..here]) || NARROWED.is_match(&clause[end..]) {
        Stance::Open
    } else {
        Stance::Against
    }
}

/// "If a price undertaking is accepted, goods of 8542.31.00 are exempt."
fn on_condition(s: &Sentence) -> bool {
    static NO_CONDITION: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"\b(?:even|as|only as) if\b|\bif (?:any|applicable)\b|\bwhether or not\b"));
    static CONDITION: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"\b(?:if|unless|provided that|provided, however|in the event|in case|on condition|as long as|so long as|to the extent|only when|only where)\b",
        )
    });
    let low = Low::of(&s.text).text;
    CONDITION.is_match(&blanked(&low, NO_CONDITION.find_iter(&low).map(|m| m.range())))
}

fn other_rate(clause: &str, duty: Option<f64>) -> bool {
    let Some(duty) = duty.filter(|_| OF_DUTIES.is_match(clause)) else { return false };
    let rate = rate_in(clause);
    let all = rate.numbers();
    matches!(rate, Rate::Total(_)) || !all.is_empty() && !all.contains(&duty)
}

fn begins_later(clause: &str, day: Date) -> bool {
    let begins: Vec<Date> = dates::days(clause).into_iter().filter(|d| d.2 == Role::Begins).map(|d| d.1).collect();
    !begins.is_empty() && begins.iter().all(|d| *d > day)
}

/// The clauses that name what is looked for, in small letters, with the same word for it everywhere. "To Niue, Tokelau and Canada"
/// reads as if it stood there alone. `spans`: all names of this kind, and whether they are meant.
fn marked(s: &Sentence, spans: Vec<(Range<usize>, bool)>, next: &Regex) -> Vec<String> {
    let low = Low::of(&s.text);
    let all = blanked(&low.text, HARMLESS.find_iter(&low.text).map(|m| m.range()));
    let mut text = String::with_capacity(all.len());
    let mut done = 0;
    let mut spans = spans.into_iter().peekable();
    while let Some((at, mut here)) = spans.next() {
        let (from, mut end) = (low.place(at.start), low.place(at.end));
        while let Some((at, too)) = spans.next_if(|(at, _)| {
            let start = low.place(at.start);
            start >= end && start - end < 60 && next.is_match(&all[end..start])
        }) {
            here |= too;
            end = low.place(at.end);
        }
        if here && from >= done {
            text.push_str(&all[done..from]);
            text.push_str(HERE);
            done = end;
        }
    }
    text.push_str(&all[done..]);
    clauses::split(&text).into_iter().map(|c| text[c].to_string()).filter(|c| c.contains(HERE)).collect()
}

/// Whether what the sentence says can stand against a measure that another one lays down.
pub(super) fn is_said(s: &Sentence) -> bool {
    match s.says {
        Says::LaysDown(_) | Says::Nothing | Says::Denies | Says::TakesBack | Says::Deletes | Says::Excepts => true,
        // "May continue to enter free of duty" allows something, and "applies only if" is a condition.
        Says::Proposes => ["may", "should", "if"].iter().any(|w| s.word.starts_with(w)),
        Says::Reports => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: Date = Date::constant(2025, 7, 1);

    fn country(text: &str) -> Stance {
        of_country(&Sentence::read(text), |w| matches!(w, Who::Country(c) if c.to_string() == "TKL"), Some(25.0), DAY)
    }

    fn goods(text: &str) -> Stance {
        let s = Sentence::read(text);
        assert!(is_said(&s), "{text}: {:?} {}", s.says, s.word);
        let all = of_goods(&s, ["854231".parse().unwrap()], Some(25.0), DAY);
        all.first().map_or(Stance::Silent, |a| a.0)
    }

    #[test]
    fn against_a_country() {
        for text in [
            "No additional duty is due on products of Tokelau.",
            "The additional duty on products of Tokelau is zero.",
            "The additional duties on products of Tokelau are 10 percent.",
            "The additional duties on products of Niue, Tokelau, and Canada are 10 percent.",
            "The additional duty on products of Tokelau takes effect on December 1, 2025.",
            "For products of Tokelau the additional duty is 10 percent.",
            "Products of Tokelau may continue to enter free of the additional duty.",
            "Tokelau is not among the countries to which the duties apply.",
            "Tokelau has been removed from the list of countries in Annex A.",
            "The additional duties do not concern Tokelau.",
            "The Secretary exempts Tokelau from the additional duties.",
            "The sum of the usual duty on products of Tokelau and the additional duty shall be 25 percent.",
        ] {
            assert_eq!(country(text), Stance::Against, "{text}");
        }
    }

    #[test]
    fn against_goods() {
        for text in [
            "Processors of subheading 8542.31.00 are exempt from these duties.",
            "Goods of heading 8542 are exempt from these duties, so that producers may adapt.",
            "Goods classified in 8541.10.00, 8542.31.00 and 8542.39.00 may continue to enter free of the additional duty.",
            "No additional duty is due on goods of 8542.31.00.",
            "The additional duty on goods of 8542.31.00 is zero.",
            "The additional duty on goods of 8542.31.00 is 0 percent.",
            "Subheading 8542.31.00 was listed in Annex A by mistake.",
            "Subheading 8542.31.00 should not have been listed in Annex A.",
            "The additional duties on goods of 8542.31.00 take effect on December 1, 2025.",
            "For goods classified in 8542.31.00 the additional duty is 10 percent.",
            "The rate for goods of subheading 8542.31.00 should read 10 percent.",
            "Goods of subheading 8542.31.00 shall be subject to an additional duty of 10 percent.",
        ] {
            assert_eq!(goods(text), Stance::Against, "{text}");
        }
    }

    #[test]
    fn what_depends_on_something() {
        for text in [
            "The additional duty applies to products of Tokelau only if they contain coconut.",
            "No additional duty is due on products of Tokelau that are listed in Annex C.",
            "The duties on products of Tokelau are currently 10 percent.",
        ] {
            assert_eq!(country(text), Stance::Open, "{text}");
        }
        for text in [
            "The additional duty applies to goods of 8542.31.00 only if they contain coconut.",
            "If a price undertaking is accepted, goods of 8542.31.00 are exempt from the additional duty.",
            "Goods of statistical reporting number 8542.31.0040 are exempt from the additional duty.",
        ] {
            assert_eq!(goods(text), Stance::Open, "{text}");
        }
    }

    /// Real sentences are among them, with other names.
    #[test]
    fn nothing_against_it() {
        for text in [
            "Tokelau has not answered the letter of the Representative.",
            "The additional duties on products of Tokelau are 25 percent.",
            "The additional duties on products of Niue are 10 percent.",
            "Rather than end its practices, Tokelau has become more aggressive.",
            "Goods of Tokelau shall not be eligible for lower duties within the quotas.",
            "Imports from Tokelau grew by 10 percent in the last year.",
            "The measures are necessary, as the practices of Tokelau have not ended.",
        ] {
            assert_eq!(country(text), Stance::Silent, "{text}");
        }
        for text in [
            "Batteries of subheading 8507.60.00, except for batteries of a kind used for processors of subheading 8542.31.00.",
            "Interested persons may request that particular machinery classified under chapters 84 and 85 be temporarily excluded.",
            "They request that machinery classified within a subheading under chapter 85 of the HTSUS be excluded from these tariffs.",
            "On January 1, 2026, goods of statistical reporting number 8542.31.0040 shall be subject to the additional duty.",
            "This rule removes the wholesale price per unit in the exclusion text for the three codes 8541.10, 8542.31 and 8542.39.",
            "Goods of 8542.31.00 are subject to the additional duty of 25 percent.",
            "Goods of heading 8541 are exempt from the additional duty.",
        ] {
            assert_eq!(goods(text), Stance::Silent, "{text}");
        }
    }
}
