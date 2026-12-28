//! Which part of a sentence says what.
//!
//! "Goods for which a licence is required shall be reported from July 1" asks for a report and for no licence, and in "goods of
//! Annex A shall be labelled, and goods of Annex B shall be subject to a duty" the duty is not on Annex A. All of this looks at
//! texts in small letters and only ever takes something away: what is not understood here stays as it is.

use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;

/// So far back a verb looks for the word that makes its clause a side clause.
const BACK: usize = 400;
/// So far behind an "and" the verb of a clause of its own is looked for.
const AHEAD: usize = 200;

fn pattern(p: &str) -> Regex {
    Regex::new(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

/// What can stand between a verb and its subject.
static BEFORE_VERB: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:\b(?:has|have|had|is|are|shall|will|be|been|also|now|hereby|then|thereafter|thereby|therefore|thus|further|currently|already|presently|previously|formerly|originally|initially|temporarily|subsequently|expressly|only|still|never|otherwise|each|all|both|not)\b[ ,]*)+$",
    )
});

/// "Goods that | are subject to", "a duty which, after July 1, 2025, | shall be imposed".
static RELATIVE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:that|which|who)(?:, ?[^,;:]{1,120}(?:,[^,;:]{1,60}){0,2},)? *$"));

/// Words with which a side clause begins that has a subject of its own.
static SIDE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:(?P<of>(?:for|on|to|under|of|in|by|with|from|at|upon|against|through|regarding|concerning) (?:which|whom|what)|whose|what|if|unless|how|whether)|(?P<which>which|whom)|(?P<that>that)|(?P<when>when|whenever|where|wherever|once|while|because|since|until|till|before|after|as))\b",
    )
});

static VERB: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:is|are|was|were|has|have|had|shall|will|does|do|did|can|may|must|would|should|could|might|applies|imposes|requires|enters|takes|provides|begins|expires)\b",
    )
});

/// The verb with which a clause of its own can be told.
static PREDICATE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:is|are|was|were|has|have|had|shall|will|does|do|did|can|may|must)\b"));

/// What a side clause that is about a measure or its goods begins with. "When entered for consumption, products of" does not.
static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^ *(?:they|it|there|(?:(?:an?|the|any|all|each|such|this|these|those|its|their|additional|new|further|extra|export|import|customs|ad valorem|anti-?dumping|countervailing|certain|following|said|same) )*(?:dut|tariff|licen|import|export|heading|product|article|good|item|merchandise|measure|prohibition|ban\b|rate|term|union\b|commission\b|united states|president|secretary|trade representative|bureau|department|regulation|rule|order|notice|proclamation|part\b|section|paragraph))",
    )
});

/// "The duties that | the Union shall impose": behind such a word "that" does not tell what somebody has decided.
static THING: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:dut(?:y|ies)|tariffs?|rates?|products?|goods|articles?|items?|measures?|merchandise|imports?|exports?|licen[sc]es?|requirements?|prohibitions?|actions?)[ ,]*$",
    )
});

/// "It is recalled that": somebody tells what is so already.
static TELLS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:recall|remind|inform|acknowledg|observ|explain|report|understand|assum|suppos|believ|alert|advis|emphasi[sz]|stress|mention|warn|clarif|confirm|aware|consider|whereas|given|mean|ensur|show|indicat|suggest|evidence|fact|concern|not(?:e|es|ed|ing)\b)\w*(?: [\w']+){0,6} *$",
    )
});

static GOES_ON: LazyLock<Regex> = LazyLock::new(|| pattern(r",? \b(?:and|or|but) *$"));
static JOINT: LazyLock<Regex> = LazyLock::new(|| pattern(r";|,? ?\b(?:and|but|while|whereas|so)\b"));
/// In "from 16 May 2025" there is no verb.
static MONTH_OF_MAY: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\bmay [0-9]{1,4}\b|\b[0-9]{1,2}(?:st|nd|rd|th)? may\b"));
static IN_BRACKETS: LazyLock<Regex> = LazyLock::new(|| pattern(r"\([^()]{0,400}\)"));

/// "The President has determined that A and B shall be": the "and" joins no two clauses.
static DECIDES_THAT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:determin|decid|find|found|proclaim|order|declar|conclud|announc|provid|direct)\w*\b[^;]{0,200}?\bthat\b",
    )
});

/// Whether a side clause with a verb of its own ends before `g` does, so that what follows belongs to another one.
fn is_closed(g: &str) -> bool {
    if let Some(v) = VERB.find_iter(g).last() {
        // "If all terms are met and the restrictions | do not apply": it goes on behind the "and".
        let rest = &g[v.end()..];
        let joint = [" and ", " or "].iter().filter_map(|w| rest.rfind(w)).max();
        return joint.is_none_or(|j| rest.contains(',') || rest[j..].trim().len() <= 3);
    }
    // "On which, after July 1, a duty": a comma right at the beginning opens an insertion and closes no clause.
    let g = g.trim_start();
    let g = g.strip_prefix(',').map_or(g, |rest| rest.split_once(", ").map_or("", |(_, r)| r));
    let Some((_, last)) = g.rsplit_once(',') else { return false };
    let last = last.trim();
    !last.is_empty() && !["and ", "or "].iter().any(|w| last.starts_with(w))
}

/// The text without the month of May, and as long as before.
fn without_may(text: &str) -> String {
    let mut out = text.to_string();
    for m in MONTH_OF_MAY.find_iter(text) {
        out.replace_range(m.range(), &m.as_str().replace("may", "jun"));
    }
    out
}

/// Whether a verb belongs to what the sentence says, and not to a side clause that only describes something. `before` is the
/// text up to the verb.
pub(super) fn is_main(before: &str) -> bool {
    let mut from = before.len().saturating_sub(BACK);
    while !before.is_char_boundary(from) {
        from += 1;
    }
    let near = without_may(&before[from..]);
    let mut b = near.rsplit(';').next().unwrap_or_default();
    if let Some(m) = BEFORE_VERB.find(b) {
        b = &b[..m.start()];
    }
    if RELATIVE.is_match(b) {
        return false;
    }
    // "Users that were on the list and | are removed": the second verb belongs where the first one does.
    if let Some(first) = GOES_ON.find(b).and_then(|j| VERB.find_iter(&b[..j.start()]).last()) {
        return is_main(&b[..first.start()]);
    }
    while let Some(c) = SIDE.captures_iter(b).last() {
        let m = c.get(0).expect("the whole match");
        let g = &b[m.end()..];
        let outside = &b[..m.start()];
        if is_closed(g) {
            b = outside;
            continue;
        }
        let side = if c.name("of").is_some() {
            true
        } else if c.name("that").is_some() {
            TELLS.is_match(outside) || (THING.is_match(outside) && SUBJECT.is_match(g))
        } else {
            SUBJECT.is_match(g)
        };
        if side {
            return false;
        }
        b = outside;
    }
    true
}

/// Like `is_main`, but what somebody recalls, informs others of or gives as a reason is said too: "importers are informed that
/// the duties | are suspended", "as the duties | are suspended, nothing has to be paid".
pub(super) fn is_said(before: &str) -> bool {
    static FACT: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"\b(?:that|as|because|since|while|although|though|whereas)\b"));
    if is_main(before) {
        return true;
    }
    let mut from = before.len().saturating_sub(BACK);
    while !before.is_char_boundary(from) {
        from += 1;
    }
    let near = &before[from..];
    let Some(w) = FACT.find_iter(near).last() else { return false };
    let behind = &near[w.end()..];
    let subject = BEFORE_VERB.find(behind).map_or(behind, |m| &behind[..m.start()]);
    // "The duties that | are suspended" says nothing of its own, and "as described below" gives no reason.
    let told = match w.as_str() {
        "that" => TELLS.is_match(&near[..w.start()]),
        _ => SUBJECT.is_match(behind),
    };
    told && !subject.trim().is_empty() && is_main(behind)
}

/// Whether something is said in a text, beside what only describes its things.
pub(super) fn has_verb(text: &str) -> bool {
    PREDICATE.find_iter(text).any(|v| is_main(&text[..v.start()]))
}

/// The clauses of a sentence that could each stand alone. Mostly it is one.
pub(super) fn split(text: &str) -> Vec<Range<usize>> {
    let mut plain = without_may(text);
    for m in IN_BRACKETS.find_iter(text) {
        // As long as what it takes the place of, so that all other places stay the same.
        plain.replace_range(m.range(), &" ".repeat(m.len()));
    }
    let edge = |mut at: usize| {
        while !plain.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let mut out = Vec::new();
    let mut start = 0;
    // How far the text has been looked through, where what is said begins there, and whether it has a verb yet. "The President
    // has determined that" is only the beginning of what is said.
    let (mut done, mut said, mut verb) = (0usize, 0usize, false);
    for m in JOINT.find_iter(&plain) {
        let from = edge(done.saturating_sub(AHEAD)).max(start);
        if let Some(d) = DECIDES_THAT.find_iter(&plain[from..m.start()]).last().filter(|d| from + d.end() > done) {
            (said, verb) = (from + d.end(), false);
            done = said;
        }
        verb = verb || PREDICATE.find_iter(&plain[done..m.start()]).any(|v| is_main(&plain[said..done + v.start()]));
        done = m.start();
        if !verb {
            continue;
        }
        let ahead = &plain[m.end()..edge((m.end() + AHEAD).min(plain.len()))];
        if has_verb(ahead.split(';').next().unwrap_or_default()) {
            out.push(start..m.start());
            (start, done, said, verb) = (m.end(), m.end(), m.end(), false);
        }
    }
    out.push(start..text.len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_verb_belongs_to_the_sentence_or_to_a_side_clause() {
        // The bar stands before the verb.
        for text in [
            "products of tokelau | shall be",
            "articles that are products of the prc, as defined by the notice described in section 2(d), | shall be",
            "goods for which a licence was granted | shall be",
            "products of tokelau, as provided for in annex a, | shall be",
            "when entered for consumption, products of tokelau | shall be",
            "the trade representative has determined that products of tokelau | shall be",
            "the trade representative | has determined",
            "this order provides that articles of tokelau that are listed in annex a | are",
            "on or after july 1, 2025, products of tokelau | shall be",
            "from the day on which this regulation enters into force, products of tokelau | shall be",
            "goods that entered before june 1, 2025, | shall be",
            "where such product's tariff is less than 12.5 percent, the trade representative has | determined",
            "products that meet the criteria of section 5 | shall be",
            "goods of that country | shall be",
            "it is known that a is b; imports of coal | shall be",
            "products of tokelau are listed in annex a and | shall be",
            "if the parties agree or are silent, the duties | are",
        ] {
            let at = text.find('|').unwrap();
            assert!(is_main(&text[..at]), "{text}");
        }
        for text in [
            "imports of products of tokelau that | are prohibited",
            "imports of goods, which | are prohibited",
            "a person who | is prohibited to export",
            "products of tokelau that will now | require a licence",
            "a duty which, after july 1, 2025, | shall be imposed",
            "items for which a licence | is required",
            "products on which an additional duty of 25 percent | shall be imposed",
            "goods whose importation | is prohibited",
            "the products to which heading 9903.01.24 | applies",
            "the duties that the union | shall impose",
            "the products which the president has | determined to impose duties on",
            "goods on which, after july 1, 2025, additional duties | shall be imposed",
            "goods on which the union, acting under article 5, | shall impose duties",
            "goods on which, after 2 may 2025, duties | shall be imposed",
            "where a licence | is required",
            "when an additional duty of 25 percent | will be applied",
            "after additional duties | are imposed",
            "the office shall publish which duties | are imposed",
            "it is recalled that it | is prohibited",
            "the commission notes that products of tokelau | shall be",
            "it is recalled that products which are listed in annex a | are prohibited",
            "products of tokelau that are listed in annex a and | are prohibited",
            "if all terms are met and the restrictions | do not apply",
            "as these terms | are defined",
            "if they originate in tokelau or | are exported",
            "the office shall say how the duty | is collected",
        ] {
            let at = text.find('|').unwrap();
            assert!(!is_main(&text[..at]), "{text}");
        }
    }

    #[test]
    fn clauses_that_could_stand_alone() {
        let parts = |text: &str| split(text).into_iter().map(|r| text[r].trim().to_string()).collect::<Vec<_>>();
        for (text, is) in [
            ("products of a and b shall be subject to a duty of 25 percent on steel and aluminum", 1),
            ("products that are listed in annex a and are of tokelau shall be subject to a duty", 1),
            ("the president has determined that products of a and products of b shall be subject to a duty", 1),
            (
                "the president has determined that products of a shall be subject to a duty, and importers shall register",
                2,
            ),
            (
                "goods entered for consumption, or withdrawn from warehouse, on or after july 1, 2025, and that are of a, shall pay",
                1,
            ),
            ("a duty shall apply to steel and aluminum (as these terms are defined in annex a) from july 1, 2025", 1),
            (
                "it shall be prohibited to import coal and other fuels, as listed in annex a, if they originate in a or are exported from a",
                1,
            ),
            ("a duty shall apply to goods listed in annex a and specified therein, from 16 may 2025", 1),
            ("goods of a shall be labelled, and goods of b shall be subject to a duty", 2),
            ("goods of a shall be subject to a duty and shall be labelled from july 1, 2025", 2),
            ("goods of a shall be subject to a duty; importers shall register", 2),
            ("a shall be done, and b shall be done, but c is not done", 3),
        ] {
            assert_eq!(parts(text).len(), is, "{text}: {:?}", parts(text));
        }
        assert_eq!(
            parts("importers of a and b shall register on july 1, 2025, and goods of c shall be subject to a duty"),
            ["importers of a and b shall register on july 1, 2025", "goods of c shall be subject to a duty"]
        );
    }

    #[test]
    fn it_ends_with_every_text() {
        for piece in
            ["and ", "that ", "which are ", "; ", ", and it shall ", "for which ", "(", ") ", "as ", "é and ", "is "]
        {
            let text = piece.repeat(20_000);
            let begin = std::time::Instant::now();
            assert!(!split(&text).is_empty());
            is_main(&text);
            assert!(begin.elapsed().as_secs() < 20, "{piece:?} takes {:?}", begin.elapsed());
        }
    }
}
