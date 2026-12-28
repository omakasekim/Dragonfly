//! Sentences that take a measure back or put it off.
//!
//! "The duties are suspended, so that the parties may negotiate" has a word of doubt in it, and still nothing about the act is
//! doubtful. So this does not ask which words a sentence has, but what the verb of a clause does, and to what. All texts are in
//! small letters.

use std::ops::Range;
use std::sync::LazyLock;

use dragonfly_core::Date;
use regex::{Captures, Regex};

use super::{How, clauses, dates};

/// What a sentence does to a measure that is there, or that the same notice lays down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Undoes {
    Now(How),
    /// It ends on this day.
    From(Date),
    /// It does not begin before this day.
    Until(Date),
    /// It will end when something has happened, or after some time.
    OneDay,
}

impl Undoes {
    /// Whether what it says stands against a measure that is said to begin on this day.
    pub fn on(self, day: Date) -> bool {
        match self {
            Undoes::Now(_) => true,
            Undoes::From(d) => d <= day,
            Undoes::Until(d) => d > day,
            Undoes::OneDay => false,
        }
    }

    pub fn how(self) -> Option<How> {
        match self {
            Undoes::Now(h) => Some(h),
            Undoes::From(_) => Some(How::Ends),
            Undoes::Until(_) => Some(How::Suspends),
            Undoes::OneDay => None,
        }
    }
}

static REASON: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:because|since|although|whereas|while|but)\b"));
/// What only describes the object of a verb.
static BEHIND_IT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:that|which|who|whom|whose|from|in order to|so as to|because|to reflect)\b"));
static BEGINS_WITH_TIME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:for|in|on|at|as|until|by|with|from|effective|immediately|temporarily|partially|entirely|fully|wholly)\b",
    )
});

/// So far before the verb its subject is looked for, and so far behind it what it does something to.
const SUBJECT: usize = 200;
const OBJECT: usize = 140;
/// So far behind the verb a day belongs to it.
const DAY: usize = 90;
/// Within so many bytes from the beginning of a long clause its subject has been named.
const FIRST: usize = 120;
/// So many items of a list are looked at.
const MOST_ITEMS: usize = 50;
/// So far around a verb a condition is looked for.
const NEAR: usize = 400;

const ADVERBS: &str = r"(?: (?:[a-z]+ly|also|further|now|hereby|herewith|therefore|thus|then|again)\b,?){0,3}";

fn pattern(p: &str) -> Regex {
    Regex::new(&p.replace("<ADV>", ADVERBS)).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// What can be suspended or ended, so that the measure is.
static MEASURE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:counter)?measures?|actions?|dut(?:y|ies)|tariffs?|prohibitions?|requirements?|restrictions?|bans?|embargo(?:es)?|lev(?:y|ies)|surcharges?|rates?|application of|collection|enforcement|imposition|effective dates?|entry into force|modifications?|increases?|this (?:regulation|order|notice|rule|proclamation|decision|annex|section|article|paragraph)|(?:annex(?:es)?|sections?|articles?|paragraphs?|(?:sub)?headings?) (?:\([a-z0-9]{1,4}\)|[0-9]|[ivx]+\b|[a-z]\b))",
    )
});

/// Their end ends no measure. It can even be the beginning of one.
static OTHER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:exclusions?|exemptions?|exceptions?|waivers?|drawbacks?|refunds?|liquidation|treatment|preferences?|benefits?|eligibility|process(?:es)?|procedures?|program(?:me)?s?|investigations?|reviews?|quotas?|concessions?|obligations?|negotiations?|talks|consultations?|proceedings?|agreements?|hearings?|deadlines?|periods?|references?|entr(?:y|ies)|entit(?:y|ies)|persons?|words?|phrases?|sentences?|definitions?|names?)\b",
    )
});
static PREPOSITION: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:of|on|for|from|to|under|in|by|with|against|upon|concerning|regarding)\b"));

/// "Are hereby suspended", "shall be terminated", "remains without effect".
static PASSIVE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?P<will>shall|will|is to|are to)<ADV> be|(?P<be>be)|is being|are being|is|are|has been|have been|remains?|stands?)<ADV> (?:(?P<s>suspended|postponed|delayed|deferred|paused|stayed|held in abeyance|(?:put )?on hold)|(?P<e>terminated|revoked|rescinded|repealed|withdrawn|lifted|discontinued|cancell?ed|annulled|abolished|vacated|voided|nullified|abrogated|set aside|eliminated|removed|ended|(?:null and )?void|without (?:any |legal )?effect|of no (?:force|(?:legal |further )?effect)|no longer (?:in (?:force|effect)|effective|applicable|applied|collected|imposed|levied|charged|enforced|required|due)))\b",
    )
});
static NO_EFFECT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:has|have|shall have|will have) no (?:legal |further )?(?:force|effect)\b"));

/// "I hereby suspend", "is suspending", "has determined to suspend", "shall suspend", "suspends".
static ACTIVE: LazyLock<Regex> = LazyLock::new(|| {
    let s = r"suspend|postpon|delay|defer|paus|stay";
    let e = r"terminat|revok|rescind|repeal|withdr|lift|discontinu|cancel|annul|abolish|vacat|void|nullif|abrogat|sets? aside|eliminat|remov|end(?:s|ed|ing)?\b|ceas|stop";
    let to = r"(?:determin(?:ed|es)|decid(?:ed|es)|agree(?:d|s)|necessary|appropriate|advisable|(?:direct|order|instruct)(?:s|ed)?(?: [a-z.]+){1,12}?) to";
    pattern(&format!(
        r"\b(?:(?:hereby|(?P<me>i|we)|is|are|am|has|have|(?P<will>shall|will|must)|{to})<ADV> (?:(?P<s>{s})|(?P<e>{e}))[a-z]*|(?:(?P<s2>suspends|postpones)|(?P<e2>terminates|revokes|rescinds|repeals|withdraws|discontinues|annuls|abolishes|nullifies|abrogates))|(?P<noun>(?:delays|defers|pauses|stays|lifts|cancels|vacates|sets aside|eliminates|removes|ends|stops) (?:the|all|any|its|their|these|those|this|such|both|additional)))\b",
    ))
});

/// "Shall cease to apply", "expires", "shall no longer be subject to".
static CEASES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?:(?P<will>shall|will)<ADV> )?(?P<v>ceases?\b|expires?\b|lapses?\b|no longer (?:appl(?:y|ies)|ha(?:s|ve) (?:any )?effect|takes? effect|be [a-z]+))|(?:shall|will)<ADV> end|ends? (?:on|as of|at))\b",
    )
});

/// "Shall not take effect until".
static NOT_YET: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:shall|will|do|does|is|are)<ADV> not(?: yet)?(?: be| become)?<ADV> (?:(?P<force>takes? effect|(?:enter|come) into (?:force|effect)|in(?:to)? (?:force|effect)|effective|enforced|operative)|(?P<use>apply|applied|applicable|imposed|collected|levied|charged|due|payable|owed))\b",
    )
});
static NO_DUTY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\bno (?:(?:such|additional|further|extra|new|ad valorem|import|customs) )*(?:dut(?:y|ies)|tariffs?|surcharges?|measures?|actions?)\b[^;:]{0,100}?\b(?:shall|will|may|must|is|are)(?: be)? (?P<use>collected|imposed|levied|charged|due|payable|owed|applied|apply|taken)\b",
    )
});
/// What makes "shall not apply" speak of time and not of goods that are excepted.
static OF_TIME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^(?:\W*$|\W{0,2}\b(?:until|till|before|prior to|earlier than|as of|from|on or after|after|during|pending|while|any (?:more|longer)|at (?:this|the|present)|now|yet|for (?:a |an |the )?(?:further |additional |initial )?(?:[0-9]+|period|time|duration|moment|next|ninety|thirty|sixty)|unless and until|in the meantime)\b)",
    )
});
static NOT_BEFORE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^\W{0,2}(?:until|till|before|prior to|earlier than|unless and until)\b"));

/// What comes only with something else.
static CONDITION: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\b(?:if|should|would|whenever|in the event|on (?:the )?condition|provided that|only)\b")
});
/// "Will be terminated four years after", but "will be suspended for two months" is a suspension from now on.
static AFTER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:after|following|at the end|at the latest|no later than|within|(?:one|two|three|four|five|six|ten|[0-9]+) (?:days|weeks|months|years))\b",
    )
});
/// "Commenters noted that the duties are suspended": they decide nothing.
static OTHERS_SAY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:commenters?|comments?|respondents?|petitioners?|stakeholders?|witness(?:es)?|submissions?|interested parties)\b[^;]{0,80}?\b(?:not|stat|argu|assert|claim|alleg|said|say|suggest|request|urg|ask|submit|contend|maintain|support|oppos|express|recommend|propos|want|believ|explain)[a-z]*\b[^;]{0,40}?\bthat\b",
    )
});
/// "The application of Article 2 shall be suspended", "suspension of the additional duties". In a sentence without any doubt in
/// it these words are enough.
static IN_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    let what = r"(?:actions?|dut(?:y|ies)|tariffs?|(?:counter)?measures?|prohibitions?|requirements?|application)";
    let verb = r"(?:suspen(?:d|ds|ded|ding|sion)|postpon(?:e|es|ed|ing|ement)|delay(?:s|ed|ing)?|terminat(?:e|es|ed|ing|ion)|revok(?:e|es|ed|ing)|revocation|rescind(?:s|ed|ing)?|repeal(?:s|ed|ing)?|withdraw(?:s|n|ing)?)";
    pattern(&format!(
        r"\b(?P<before>{verb})\b[^;:]{{0,140}}?\b{what}\b|\b{what}\b[^;:]{{0,200}}?\b(?P<behind>{verb})\b"
    ))
});
static WHEN: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:when|once|as soon as|upon)\b"));
/// "Upon the President's determination, the tariffs will be removed", but not "upon publication of this notice".
static UPON: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:upon|when|once|as soon as)\b[^;,]*"));
static UPON_THIS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:publication|signature|sign(?:ing|ed)|entry into force|enters? into force|effective date|date of|issu(?:ance|ed)|adopt(?:ion|ed)|this (?:order|notice|rule|proclamation|regulation|decision))\b",
    )
});
static BY_DECISION: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"\b(?:determin|decid|order|direct|proclaim|declar|requir)[a-z]*\b[^;]{0,200}\bthat\b[^;]*$")
});
static MODAL: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:may|might|could|would|should|can|cannot|must|to|not|never|and|or|nor)\s*$"));

/// The last `most` bytes of a text, cut where a character begins.
fn tail(text: &str, most: usize) -> &str {
    let mut from = text.len().saturating_sub(most);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    &text[from..]
}

fn head(text: &str, most: usize) -> &str {
    let mut to = text.len().min(most);
    while !text.is_char_boundary(to) {
        to -= 1;
    }
    &text[..to]
}

/// "The exclusions from the duties": what is spoken of are no duties.
fn is_other(phrase: &str) -> bool {
    OTHER.find(phrase).is_some_and(|o| {
        let before = &phrase[..o.start()];
        before.split_whitespace().count() <= 4 && !PREPOSITION.is_match(before)
    })
}

/// Whether the words before a verb name a measure as what it speaks of.
fn is_about(before: &str, clauses: &[Range<usize>]) -> bool {
    let near = tail(before, SUBJECT);
    let near = near.rsplit([';', ':']).next().unwrap_or_default();
    // "The duties remain because the policy | will no longer apply": the subject stands behind the last such word.
    let near = match REASON.find_iter(near).last().map(|m| &near[m.end()..]) {
        Some(rest) if !rest.trim().is_empty() => rest,
        _ => near,
    };
    let alone = near.trim_matches(|c: char| !c.is_alphanumeric());
    if ["they", "it", "these", "those", "both", "all of these", "all of them", "the same"].contains(&alone) {
        return true;
    }
    // "Under the agreement, the duties". But in "copper, steel, and the exemptions" the last one is one of a list.
    let last = match near.rsplit_once(',') {
        Some((others, last)) => {
            let joined = ["and ", "or ", "nor ", "as well as "].iter().any(|w| last.trim_start().starts_with(w));
            if joined && !clauses::has_verb(others) { near } else { last }
        }
        None => near,
    };
    if MEASURE.is_match(near) {
        return !is_other(last);
    }
    // "The duties on products of Austria, Belgium, ... and Sweden | are terminated": between the two stands a long list.
    let own = clauses.iter().rev().find(|c| c.start < before.len()).map_or(0, |c| c.start);
    let first = head(before[own..].trim_start(), FIRST);
    before.len() - own > SUBJECT && MEASURE.is_match(first) && !is_other(first)
}

/// Whether the words behind a verb name a measure as what it does something to.
fn does_it_to(behind: &str) -> bool {
    let near = head(behind, OBJECT);
    let near = near.split([';', ':']).next().unwrap_or_default();
    // "I hereby suspend, until July 9, 2025, the enforcement of"
    if let Some(rest) = near.trim_start().strip_prefix(',') {
        return MEASURE.is_match(near) && !is_other(rest.rsplit(", ").next().unwrap_or(rest));
    }
    // "Removing entities that were listed prior to this rule", "remove these entries from the list, as the requirements say".
    // In "suspends from 16 May the application" nothing has been named yet.
    let object = BEHIND_IT
        .find_iter(near)
        .find(|m| {
            let named = near[..m.start()].trim();
            !named.is_empty() && !BEGINS_WITH_TIME.is_match(named)
        })
        .map_or(near, |m| &near[..m.start()]);
    MEASURE.is_match(object) && !is_other(object)
}

/// "Suspension of Action", "Regulation (EU) 2025/786 of 14 April 2025 suspending rebalancing measures": whether the end of a
/// measure is what a notice is mainly for, by its title.
pub(super) fn is_an_end(title: &str) -> bool {
    static ENDS: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"^\W*(?:notice of (?:the |an? )?|.{0,90}?\bof [0-9]{1,2} [a-z]+ [0-9]{4} )?(?:(?:temporary|temporarily|partial|partially|immediate|further) )?(?:suspen(?:sion|ding)|terminati(?:on|ng)|withdraw(?:al|ing)|revo(?:cation|king)|resci(?:ssion|nding)|repeal(?:ing)?|postpon(?:ement|ing)|delay(?:ing)?|paus(?:e|ing)|deferr(?:al|ing)|lifting|ending|remov(?:al|ing)|cancell?(?:ation|ing)|discontinu(?:ation|ing))\b",
        )
    });
    let low = title.to_lowercase();
    ENDS.find(&low).is_some_and(|m| {
        let behind = low[m.end()..].trim_start();
        does_it_to(behind.strip_prefix("of ").unwrap_or(behind))
    })
}

/// "The following are hereby suspended: (a) the additional duties": what is suspended stands in the items below.
pub(super) fn found_in_items<'t>(sentence: &str, items: impl Iterator<Item = &'t str>) -> Vec<Undoes> {
    static VERBS: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"\b(?:suspen|postpon|delay|defer|paus|stay|abeyance|terminat|revo[kc]|rescind|repeal|withdr|lift|discontinu|cancel|annul|abolish|vacat|void|nullif|abrogat|aside|eliminat|remov|end|ceas|stop|expir|laps|no longer|not)",
        )
    });
    // What takes something back stands right before the list.
    let low = tail(sentence, 2_000).to_lowercase();
    if !VERBS.is_match(&low) {
        return Vec::new();
    }
    let mut items: Vec<String> = items.map(|i| head(i, OBJECT).to_lowercase()).take(MOST_ITEMS).collect();
    items.retain(|i| MEASURE.is_match(i) && !is_other(i.trim_start_matches(|c: char| !c.is_alphabetic())));
    let low = low.trim_end().trim_end_matches([':', '—', '-', ' ']);
    items
        .iter()
        .flat_map(|i| {
            // The item once in front of the verb and once behind it: one of the two is how the sentence goes on.
            let first = low.replacen("the following", i, 1);
            let last = format!("{low} {i}");
            [found(&first, &first), found(&last, &last)]
        })
        .flatten()
        .fold(Vec::new(), |mut out, u| {
            if !out.contains(&u) {
                out.push(u);
            }
            out
        })
}

struct Found {
    at: Range<usize>,
    how: How,
    /// It speaks of what comes and not of what is.
    will: bool,
    /// From a day in the sentence on, and not at once.
    dated: bool,
}

/// Whether a sentence that has no doubt in it speaks of an end, in whatever form.
pub(super) fn in_words(all: &str, low: &str) -> Option<Undoes> {
    let mut from = 0;
    while let Some(c) = IN_WORDS.captures_at(all, from) {
        let m = c.get(0).expect("the whole match");
        let verb = c.name("before").or(c.name("behind")).expect("one of the two verbs");
        let other = ["exclusion", "exempt"].iter().any(|w| m.as_str().contains(w))
            || (c.name("behind").is_some() && is_other(head(&low[verb.end()..], OBJECT)));
        // "Goods for which the duty is suspended" only describes goods.
        if !other && clauses::is_said(&low[..verb.start()]) {
            let for_a_while = ["suspen", "postpon", "delay"].iter().any(|w| m.as_str().contains(w));
            return Some(Undoes::Now(if for_a_while { How::Suspends } else { How::Ends }));
        }
        from = m.end();
    }
    None
}

/// What a sentence takes back or puts off. `all` is its text with blanks for the turns that are harmless, and `low` is all of it.
pub(super) fn found(all: &str, low: &str) -> Vec<Undoes> {
    let mut hits: Vec<Found> = Vec::new();
    let clauses = LazyLock::new(|| clauses::split(low));
    let how = |c: &Captures, s: &[&str]| {
        if s.iter().any(|n| c.name(n).is_some()) { How::Suspends } else { How::Ends }
    };
    for c in PASSIVE.captures_iter(all) {
        let at = c.get(0).expect("the whole match").range();
        let before = &low[..at.start];
        let decided =
            c.name("be").is_none() || (BY_DECISION.is_match(tail(before, NEAR)) && !MODAL.is_match(tail(before, 20)));
        if decided && is_about(before, &clauses) {
            let will = c.name("will").is_some();
            hits.push(Found { at, how: how(&c, &["s"]), will, dated: will && c.name("e").is_some() });
        }
    }
    for m in NO_EFFECT.find_iter(all).filter(|m| is_about(&low[..m.start()], &clauses)) {
        hits.push(Found { at: m.range(), how: How::Ends, will: false, dated: false });
    }
    for c in ACTIVE.captures_iter(all) {
        let at = c.get(0).expect("the whole match").range();
        // The article behind "lifts" is a part of what is lifted.
        let end = c.name("noun").and_then(|n| n.as_str().rfind(' ').map(|i| n.start() + i)).unwrap_or(at.end);
        // "I suspended" is a story.
        let past = c.name("me").is_some() && ["ed", "withdrew"].iter().any(|w| all[at.clone()].ends_with(w));
        if !past && does_it_to(&low[end..]) {
            let will = c.name("will").is_some();
            hits.push(Found { at, how: how(&c, &["s", "s2"]), will, dated: false });
        }
    }
    for c in CEASES.captures_iter(all) {
        let at = c.get(0).expect("the whole match").range();
        let to_goods =
            c.name("v").is_some_and(|v| v.as_str().starts_with("no longer") || v.as_str().starts_with("cease"));
        if is_about(&low[..at.start], &clauses) || (to_goods && does_it_to(&low[at.end..])) {
            hits.push(Found { at, how: How::Ends, will: c.name("will").is_some(), dated: true });
        }
    }
    let mut out: Vec<Undoes> = Vec::new();
    let mut add = |u: Undoes| {
        if !out.contains(&u) {
            out.push(u);
        }
    };
    let waits = NOT_YET.captures_iter(all).chain(NO_DUTY.captures_iter(all));
    for c in waits {
        let at = c.get(0).expect("the whole match").range();
        let behind = &low[at.end..];
        let of_time = c.name("use").is_none() || OF_TIME.is_match(behind);
        let about = c.get(0).is_some_and(|m| m.as_str().starts_with("no ")) || is_about(&low[..at.start], &clauses);
        if of_time && about && clauses::is_said(&low[..at.start]) && !depends(low, &at, &clauses) {
            add(match day_behind(behind) {
                Some(d) if NOT_BEFORE.is_match(behind) => Undoes::Until(d),
                Some(d) => Undoes::From(d),
                None => Undoes::Now(How::Suspends),
            });
        }
    }
    for f in hits {
        if !clauses::is_said(&low[..f.at.start]) || depends(low, &f.at, &clauses) {
            continue;
        }
        let (before, behind) = clause(low, &f.at, &clauses);
        let waits = || {
            (f.how == How::Ends && AFTER.is_match(behind))
                || WHEN.is_match(behind)
                || UPON.find(before).is_some_and(|m| !UPON_THIS.is_match(m.as_str()))
        };
        add(match day_behind(&low[f.at.end..]).filter(|_| f.dated) {
            Some(d) => Undoes::From(d),
            None if f.will && waits() => Undoes::OneDay,
            None => Undoes::Now(f.how),
        });
    }
    out
}

/// The day that stands right behind a verb.
fn day_behind(behind: &str) -> Option<Date> {
    dates::days(head(behind, DAY)).first().map(|d| d.1)
}

/// What stands before and behind a verb in its own clause.
fn clause<'t>(low: &'t str, at: &Range<usize>, clauses: &[Range<usize>]) -> (&'t str, &'t str) {
    let own = clauses.partition_point(|c| c.end <= at.start);
    let own = clauses.get(own).filter(|c| c.contains(&at.start)).cloned().unwrap_or(0..low.len());
    (tail(&low[own.start..at.start], NEAR), head(&low[at.end.min(own.end)..own.end], NEAR))
}

/// "If the parties agree, the duties will be suspended." What is done "hereby" depends on nothing.
fn depends(low: &str, at: &Range<usize>, clauses: &[Range<usize>]) -> bool {
    let hereby = |t: &str| t.contains("hereby") || t.contains("herewith");
    if hereby(&low[at.clone()]) || hereby(tail(&low[..at.start], 30)) {
        return false;
    }
    let (before, behind) = clause(low, at, clauses);
    CONDITION.is_match(before) || CONDITION.is_match(behind) || OTHERS_SAY.is_match(tail(&low[..at.start], NEAR))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Vec<Undoes> {
        let low = text.to_lowercase();
        found(&low, &low)
    }

    #[test]
    fn what_takes_a_measure_back() {
        use How::*;
        for (text, how) in [
            ("The duties on goods of Tokelau are hereby suspended, so that the two parties may negotiate.", Suspends),
            ("The additional duties are suspended for 90 days to see whether the parties can agree.", Suspends),
            ("I hereby suspend the additional duties, which should give the parties time to talk.", Suspends),
            ("I hereby suspend, until July 9, 2025, the enforcement of section 2.", Suspends),
            ("The Trade Representative has determined to suspend the additional duties.", Suspends),
            ("The Secretary shall suspend the collection of the additional duties.", Suspends),
            ("The President directs the Secretary of Commerce to terminate the action.", Ends),
            ("The Trade Representative has determined that the action be terminated.", Ends),
            ("The duties were imposed in May, and are now suspended.", Suspends),
            ("Under the agreement, the duties are terminated.", Ends),
            ("The duties on goods under the exclusion process are terminated.", Ends),
            ("They are hereby revoked.", Ends),
            ("Importers are informed that the additional duties are lifted.", Ends),
            ("As the additional duties are suspended, nothing has to be paid.", Suspends),
            ("The Union lifts the additional duties.", Ends),
            ("This action is withdrawn.", Ends),
            ("The measure is null and void.", Ends),
            ("The additional duties shall have no effect.", Ends),
            ("The duties shall not be collected.", Suspends),
            ("The duties shall not apply for a period of 90 days.", Suspends),
            ("No additional duties are imposed at this time.", Suspends),
            ("Unless the President decides otherwise, the duties are suspended.", Suspends),
            ("Upon publication of this notice, the additional duties shall be suspended.", Suspends),
            (
                "The action is no longer appropriate and will be further suspended for two months, until January 10, 2027.",
                Suspends,
            ),
            (
                "Certain products of Canada shall no longer be subject to the additional ad valorem duty of 50 percent.",
                Ends,
            ),
            ("The Union suspends from 16 May 2025 the application of the additional duties.", Suspends),
            (
                "The additional duties on products of Austria, Belgium, Bulgaria, Croatia, Cyprus, Czechia, Denmark, Estonia, Finland, \
                 France, Germany, Greece, Hungary, Ireland, Italy, Latvia, Lithuania, Luxembourg, Malta, the Netherlands, Poland, \
                 Portugal, Romania, Slovakia, Slovenia, Spain, Sweden or the United Kingdom are terminated as follows.",
                Ends,
            ),
        ] {
            assert_eq!(of(text), [Undoes::Now(how)], "{text}");
        }
    }

    #[test]
    fn what_does_so_on_a_day() {
        let day = |y, m, d| Date::constant(y, m, d);
        for (text, u) in [
            ("The additional duties cease to apply on July 1, 2025.", Undoes::From(day(2025, 7, 1))),
            ("This Regulation shall cease to apply on 31 December 2027.", Undoes::From(day(2027, 12, 31))),
            ("The action shall be terminated on December 31, 2027.", Undoes::From(day(2027, 12, 31))),
            ("The duties shall no longer apply as of July 1, 2025.", Undoes::From(day(2025, 7, 1))),
            ("This notice shall not take effect until December 1, 2025.", Undoes::Until(day(2025, 12, 1))),
            ("The duties shall not be collected before December 1, 2025.", Undoes::Until(day(2025, 12, 1))),
            ("No additional duty shall be collected before December 1, 2025.", Undoes::Until(day(2025, 12, 1))),
            ("The action shall be terminated when the threat no longer exists.", Undoes::OneDay),
            ("The action will be terminated four years after it was taken.", Undoes::OneDay),
            (
                "Upon the President's determination of sufficient action to alleviate the crisis, the tariffs described in section 2 \
                 of this order will be removed.",
                Undoes::OneDay,
            ),
        ] {
            assert_eq!(of(text), [u], "{text}");
        }
        let (before, after) = (day(2025, 6, 30), day(2025, 7, 2));
        assert_eq!([before, after].map(|d| Undoes::From(day(2025, 7, 1)).on(d)), [false, true]);
        assert_eq!([before, after].map(|d| Undoes::Until(day(2025, 7, 1)).on(d)), [true, false]);
        assert!(Undoes::Now(How::Ends).on(before) && !Undoes::OneDay.on(after));
    }

    #[test]
    fn what_takes_nothing_back() {
        for text in [
            "If the parties agree, the additional duties will be suspended.",
            "The additional duties will be suspended if the parties agree.",
            "The Trade Representative may suspend the additional duties at any time.",
            "The duties may be suspended or terminated.",
            "The section also authorizes the President to suspend, revoke or amend any duty.",
            "Goods for which the collection of duties is suspended under another program are not dealt with here.",
            "The products of Tokelau that are withdrawn from warehouse shall be subject to the duty.",
            "The exclusions from the additional duties are terminated.",
            "The duty exclusions will expire on August 31, 2025.",
            "The duty-free treatment of small parcels is suspended.",
            "The process for requesting exclusions from the duties is terminated.",
            "Liquidation of entries that are subject to these duties is suspended.",
            "The duties were suspended in 2019.",
            "The additional duties shall not apply to goods loaded before July 1, 2025.",
            "No additional duties shall be collected on goods loaded before July 1, 2025.",
            "Cranes, lifts, and other goods of Tokelau shall be subject to an additional duty of 25 percent.",
            "Rods with threaded ends are subject to an additional duty.",
            "The duties shall apply on and after July 1, 2025.",
            "The Secretary shall end the review of the measure.",
            "Commenters noted that the duties on seed are suspended elsewhere.",
            "The bureau is removing entities that were listed prior to this rule.",
            "The committee determined to remove these entries from the list to reflect the new scope of the requirements.",
            "The rule in paragraph (g) targets users that, as described below, were on the list and are being removed from it.",
            "Exceptions are available if all terms are met and the restrictions in section 740.2 do not apply.",
            "The policy set forth in the paragraph will no longer apply to Tokelau.",
            "",
        ] {
            assert_eq!(of(text), [], "{text}");
        }
    }

    #[test]
    fn what_takes_back_the_items_below_it() {
        let duty = "(a) the additional duties on products of Tokelau;";
        for (intro, item, all) in [
            ("The following are hereby suspended:", duty, vec![Undoes::Now(How::Suspends)]),
            ("The President hereby terminates:", duty, vec![Undoes::Now(How::Ends)]),
            ("The following shall no longer apply:", duty, vec![Undoes::Now(How::Ends)]),
            ("The following are hereby suspended:", "(b) the review of the exclusions;", vec![]),
            ("The following are hereby imposed:", duty, vec![]),
            ("The Secretary may suspend:", duty, vec![]),
        ] {
            assert_eq!(found_in_items(intro, [item].into_iter()), all, "{intro} {item}");
        }
    }

    #[test]
    fn titles() {
        for (title, end) in [
            ("Suspension of Action: Enforcement of U.S. WTO Rights in the Large Civil Aircraft Dispute", true),
            (
                "Notice of Termination of Action in the Section 301 Investigation of Tokelau's Digital Services Tax",
                true,
            ),
            (
                "Commission Implementing Regulation (EU) 2025/786 of 14 April 2025 suspending commercial rebalancing measures",
                true,
            ),
            ("Temporary Suspension of Additional Duties on Products of Tokelau", true),
            ("Suspending Duty-Free De Minimis Treatment for All Countries", false),
            ("Withdrawal of Exclusions From the Additional Duties", false),
            ("Notice of Modification of Section 301 Action: Suspension of Some Duties", false),
            ("Imposing Duties To Address the Situation in Tokelau", false),
            (
                "Implementing Regulation (EU) 2025/778 of 14 April 2025 on rebalancing measures and repealing another",
                false,
            ),
        ] {
            assert_eq!(is_an_end(title), end, "{title}");
        }
    }

    /// Hostile texts: whatever stands in them, it ends, and quickly.
    #[test]
    fn it_ends_with_every_text() {
        for word in [
            "the duties are hereby suspended ",
            "no duty ",
            "is not ",
            "lifts the ",
            "that ",
            "é duty is void, ",
            "shall ",
        ] {
            let text = word.repeat(20_000 / word.len());
            of(&text);
        }
    }
}
