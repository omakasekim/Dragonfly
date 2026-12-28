//! Sentences for a brief that somebody else has written: a language model, or a person.
//!
//! They may say what the numbers of a run mean, and they can bring in none. Where a number belongs, the name of a fact
//! stands in double braces, and the program puts the number there. Digits, numbers in words, dates, units, addresses and
//! names that do not occur in the run are refused, all at once and with the reason, so that they can be written anew. So is
//! what makes another number of one that is right: `more than` before it, a second one that touches it, or `a day` behind a
//! loss that takes a year.
//!
//! What no program can check is whether a sentence draws the right conclusion. So a brief says who has written it, and
//! this check knows English only.

use std::collections::HashSet;

use dragonfly_core::Country;

use crate::doc::{Span, Text};
use crate::facts::{Fact, Facts, valid_id};
use crate::text::line;

/// Of one paragraph, in characters.
pub const MAX: usize = 1000;
/// Of one sentence, in words, and how many numbers it can have. More than that nobody takes in at once.
pub const WORDS: usize = 35;
pub const NUMBERS_AT_ONCE: usize = 2;
/// Reasons that are told at once.
const REASONS: usize = 12;

/// What the sentences may speak of.
pub struct Known<'f> {
    facts: &'f Facts,
    /// The words that occur in the run, as they are written there.
    words: HashSet<String>,
}

impl<'f> Known<'f> {
    /// `texts` is what the program itself says about the run.
    pub fn new<'t>(facts: &'f Facts, texts: impl IntoIterator<Item = &'t str>) -> Known<'f> {
        let mut words = HashSet::new();
        let mut take = |t: &str| {
            words.extend(words_of(t).map(String::from));
        };
        texts.into_iter().for_each(&mut take);
        for f in facts.all() {
            take(&f.text);
            take(&f.what);
        }
        Known { facts, words }
    }

    fn has(&self, word: &str) -> bool {
        self.words.contains(word)
    }
}

// The lists are words with a space between them.

/// Numbers in words that are one wherever they stand.
const NUMBERS: &str = "\
    zero nil three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen \
    nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred hundreds thousand thousands million millions \
    billion billions trillion trillions dozen dozens half halves halve halved halving quarter quarters thirds fourth fourths \
    fifth fifths sixth sixths seventh sevenths eighth eighths ninth ninths tenth tenths eleventh twelfth hundredth \
    hundredths thousandth thousandths millionth millionths billionth billionths trillionth trillionths doubled doubles \
    doubling twice thrice treble trebled trebles trebling triple tripled triples tripling quadruple quadrupled quadruples \
    quadrupling quintuple quintupled quintuples quintupling sextuple sextupled sextuples sextupling septuple septupled \
    octuple octupled nought naught couple trio quartet quintet myriad myriads umpteen lakh lakhs crore crores halfway digit \
    digits bn mn mln bln trn fortnight fortnights decade decades century centuries";

/// What is counted or measured. After a fact it says the unit once more, and after `one` or `two` it makes a number of them.
const UNITS: &str = "\
    dollar dollars euro euros usd eur pound pounds yen yuan renminbi rouble roubles rubles ton tons tonne tonnes kilogram \
    kilograms kg point points times fold plus minus minute minutes hour hours day days week weeks month months year years job \
    jobs worker workers people persons households firms factories ships containers barrels thousand million billion trillion \
    percent percentage percentages cent cents basis pp bps k m b t tn";

const PERCENT: &str = "percent percentage percentages cent cents";

const MONTHS: &str = "January February March April May June July August September October November December";

/// Before a number these say something else than the number does. The first ones do so across any mark, the next ones not
/// across a comma or a dash (`when it is over, ...`), and the last ones only right before it (`it loses most: ...`).
const BOUNDS: &str = "than nearly almost minus plus exceeding approaching";
const LIMITS: &str = "over under above below beyond between within past toward towards";
const CHANGES: &str = "\
    least most another further additional extra added next other first last more less fewer many several few not no times \
    negative positive";
/// With `of` behind them they make a part or a multiple of a number, or a bound.
const PARTS: &str = "\
    multiple multiples fraction fractions part parts portion portions piece pieces bit rest remainder most much many bulk \
    majority minority none some any lot lots plenty short shy north south excess upwards upward ahead root";
/// With `to` behind them they make a bound.
const TOWARDS: &str = "up close closer near nearer next";
/// Between one of these words and a number they change nothing.
const HEDGES: &str = "\
    about around roughly approximately some circa perhaps maybe probably only just merely even still already exactly \
    precisely the a an this that these those its their full whole total good well far very quite";
/// Right after a number these make another one of it.
const DIFFERENCES: &str = "\
    more less fewer higher lower greater smaller larger bigger extra additional apiece each squared cubed upwards upward \
    above below";
/// The same after `or`, `and` or `if`.
const OPEN_ENDS: &str =
    "more less fewer higher lower larger smaller greater beyond above below counting rising falling up";

/// Stretches of time. With `a`, `per`, `each` or `every` before them they make a rate of a number.
const TIMES: &str = "minute hour day night week weekend fortnight month quarter season year decade century";
const RATES: [(&str, &str); 12] = [
    ("hourly", "hour"),
    ("daily", "day"),
    ("nightly", "night"),
    ("weekly", "week"),
    ("fortnightly", "fortnight"),
    ("monthly", "month"),
    ("quarterly", "quarter"),
    ("yearly", "year"),
    ("annual", "year"),
    ("annually", "year"),
    ("annualised", "year"),
    ("annualized", "year"),
];
/// Can stand between `a` and such a time.
const KINDS: &str =
    "usual normal average typical ordinary quiet single given full whole working business calendar other";
/// Before a time they make a date that depends on the day of the reader.
const RELATIVE: &str = "this last next past previous coming current recent";

/// What follows `second` and `third` when they count nothing: steps of a chain, and countries beside two others.
const AFTER_ORDINAL: &str =
    "order orders country countries party parties step steps leg round place hand stage economy";

/// The numbers show what trade did, and never that anybody broke a law.
const ACCUSING: &str = "\
    illegal illegally unlawful unlawfully crime crimes criminal criminals smuggle smuggled smugglers smuggling laundered \
    laundering fraud fraudulent evade evades evaded evading evasion violate violates violated violating guilty culprit";

const ADVICE: &str = "invest investor investors portfolio portfolios bullish bearish undervalued overvalued";

/// Other names of countries, what belongs to them, and capitals that stand for governments. A sentence can begin with them,
/// and there every word has a capital letter. The names of the crosswalk are looked up there.
const COUNTRIES: &str = "\
    African America American Americans Ankara Arabian Armenian Asian Australian Austrian Azerbaijani Beijing Belarusian Belgian \
    Berlin Brazilian Britain British Brussels Bulgarian Burma Canadian Chilean Chinese Croatian Czech Danish Delhi Dutch \
    Egyptian Emirati England English Estonian European Europeans Finnish French Georgian German Germans Greek Hanoi Holland \
    Hungarian Indian Indonesian Iran Iranian Irish Israeli Italian Jakarta Japanese Kazakh Kiev Korea Korean Kyiv Kyrgyz Laos \
    Latvian Lithuanian London Macedonia Malaysian Mexican Moroccan Moscow Norwegian Ottawa Pakistani Paris Peruvian \
    Portuguese Riyadh Romanian Russia Russian Russians Saudi Seoul Serbian Slovak Slovenian Spanish Swedish Swiss Syria Taipei \
    Taiwan Taiwanese Tehran Thai Tokyo Tunisian Turkey Turkish Ukraine Ukrainian Uzbek Vietnam Vietnamese Washington";

enum Token<'t> {
    /// Letters, and whether they begin a sentence.
    Word(&'t str, bool),
    /// `None` if there is no such number.
    Fact(Option<&'t Fact>),
    /// Anything between two words that is more than a space or a hyphen: they do not belong together.
    Break(char),
    /// Of a sentence.
    End,
}

/// One paragraph with its numbers put in, or everything that is wrong with it.
pub fn read(text: &str, known: &Known) -> Result<Text, Vec<String>> {
    let text = line(text, usize::MAX);
    let mut wrong = Reasons::default();
    if text.chars().count() > MAX {
        wrong.add(format!("it is longer than {MAX} characters"));
    }
    if text.is_empty() {
        return Err(vec!["it is empty".into()]);
    }
    let (mut out, mut tokens): (Text, Vec<Token>) = (Vec::new(), Vec::new());
    let mut begins = true;
    let (mut facts, mut behind) = (0, false);
    let mut rest = text.as_str();
    loop {
        let (before, after) = match rest.split_once("{{") {
            Some((before, after)) => (before, Some(after)),
            None => (rest, None),
        };
        characters(before, &mut wrong);
        joints(before, behind, after.is_some(), &mut wrong);
        words(before, &mut begins, &mut tokens);
        if !before.is_empty() {
            out.push(Span::Text(before.into()));
        }
        let Some(after) = after else { break };
        let Some((id, after)) = after.split_once("}}") else {
            wrong.add("a number is not closed: it has to look like {{name}}".into());
            break;
        };
        let id = id.trim();
        let fact = known.facts.get(id);
        match fact {
            Some(f) => {
                facts += 1;
                out.push(f.span());
            }
            None => wrong.add(no_such_fact(id, known.facts)),
        }
        tokens.push(Token::Fact(fact));
        (begins, behind) = (false, true);
        rest = after;
    }
    check(&tokens, known, &mut wrong);
    rates(&tokens, &mut wrong);
    easy(&tokens, &mut wrong);
    if facts == 0 {
        wrong.add("it stands on no number of the run: every paragraph has to have at least one, as {{name}}".into());
    }
    if wrong.0.is_empty() { Ok(out) } else { Err(wrong.0) }
}

/// The names of the numbers in such a text, each once.
pub fn numbers_in(text: &str) -> Vec<&str> {
    let mut out: Vec<&str> = vec![];
    for part in text.split("{{").skip(1) {
        if let Some((id, _)) = part.split_once("}}")
            && !out.contains(&id.trim())
        {
            out.push(id.trim());
        }
    }
    out
}

#[derive(Default)]
struct Reasons(Vec<String>);

impl Reasons {
    fn add(&mut self, why: String) {
        if self.0.len() < REASONS && !self.0.contains(&why) {
            self.0.push(why);
        }
    }
}

fn no_such_fact(id: &str, facts: &Facts) -> String {
    let near = if valid_id(id) { facts.near(id) } else { vec![] };
    let near = if near.is_empty() { String::new() } else { format!(". Near to it are {}", near.join(", ")) };
    format!("there is no number {:?}{near}", line(id, 100))
}

/// Letters of the Latin alphabet, with whatever stands above or below them.
fn latin(c: char) -> bool {
    c.is_alphabetic() && (c < '\u{250}' || ('\u{1e00}'..='\u{1eff}').contains(&c)) && !matches!(c, 'ª' | 'º')
}

fn characters(s: &str, wrong: &mut Reasons) {
    let all: Vec<char> = s.chars().collect();
    for (i, c) in all.iter().enumerate() {
        let c = *c;
        match c {
            c if c.is_numeric() || matches!(c, 'ª' | 'º') => {
                wrong.add(format!("it has the digit {c:?}: numbers, years and codes stand only as {{{{name}}}}"));
            }
            '%' | '‰' | '$' | '€' | '£' | '¥' | '°' => {
                wrong.add(format!("it has the sign {c:?}: the unit comes with the number"));
            }
            '{' | '}' => wrong.add("a brace belongs only to a number, as in {{name}}".into()),
            '.' if i > 0 && all[i - 1].is_alphanumeric() && all.get(i + 1).is_some_and(|c| c.is_alphanumeric()) => {
                wrong.add("a point stands between two letters: no addresses, and no abbreviations with points".into());
            }
            ' ' | '.' | ',' | ';' | ':' | '?' | '!' | '(' | ')' | '"' | '\'' | '’' | '‘' | '“' | '”' | '…' => {
            }
            '-' | '\u{2010}'..='\u{2015}' | '/' | '&' => {}
            c if latin(c) => {}
            c if c.is_alphabetic() => {
                wrong.add(format!("the letter {c:?} is of another alphabet: this check reads English only"))
            }
            c => wrong.add(format!("the character {c:?} has no place here: plain sentences, without any markup")),
        }
    }
}

/// What touches a number can make another one of it: `7` and `th`, a minus, or a second number. `s` is what stands between
/// two of them, or before the first or behind the last one.
fn joints(s: &str, behind: bool, before: bool, wrong: &mut Reasons) {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphabetic);
    if behind && letter(s.chars().next()) || before && letter(s.chars().next_back()) {
        wrong.add("letters touch a number: a space is missing".into());
    }
    let (first, last) = (s.trim_start().chars().next(), s.trim_end().chars().next_back());
    if before && last.is_some_and(|c| hyphen(c) || c == '\u{2013}') {
        wrong.add("a dash right before a number can be read as a minus: use a comma or another word".into());
    }
    if behind && first == Some('/') || before && last == Some('/') {
        wrong.add("a stroke beside a number makes another one of it: use words".into());
    }
    let ends = s.ends_with(' ') && first.is_some_and(|c| matches!(c, '.' | '!' | '?'));
    if behind && before && !ends && !s.chars().any(char::is_alphabetic) {
        wrong.add("two numbers stand side by side: a word has to say what the second one is".into());
    }
}

fn hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{2010}'..='\u{2012}')
}

/// Splits a text into words. `begins` tells whether the next one begins a sentence.
fn words<'t>(s: &'t str, begins: &mut bool, out: &mut Vec<Token<'t>>) {
    let mut from = 0;
    while from < s.len() {
        let rest = &s[from..];
        let end = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
        if end > 0 {
            out.push(Token::Word(&rest[..end], *begins));
            *begins = false;
            from += end;
            continue;
        }
        let c = rest.chars().next().expect("there is one more");
        let end = matches!(c, '.' | '!' | '?');
        *begins |= end || c == ':';
        if end {
            out.push(Token::End);
        } else if !(c == ' ' || hyphen(c) || matches!(c, '\'' | '’')) {
            out.push(Token::Break(c));
        }
        from += c.len_utf8();
    }
}

fn among(list: &str, word: &str) -> bool {
    list.split_whitespace().any(|w| w == word)
}

fn check(tokens: &[Token], known: &Known, wrong: &mut Reasons) {
    // Nothing is in no list.
    let word = |i: Option<usize>| match i.and_then(|i| tokens.get(i)) {
        Some(Token::Word(w, _)) => w.to_lowercase(),
        _ => String::new(),
    };
    for (i, t) in tokens.iter().enumerate() {
        let (before, after) = (word(i.checked_sub(1)), word(Some(i + 1)));
        let (w, begins) = match t {
            Token::Word(w, begins) => (*w, *begins),
            Token::Fact(_) => {
                around(&tokens[..i], &tokens[i + 1..], wrong);
                continue;
            }
            Token::Break(_) | Token::End => continue,
        };
        let low = w.to_lowercase();
        let number = match low.as_str() {
            "one" => among(UNITS, &after) || among(NUMBERS, &after),
            "two" => !matches!(before.as_str(), "the" | "these" | "those" | "between") || among(UNITS, &after),
            // What the method is called, and nothing that has become twice as much.
            "double" => !matches!(after.as_str(), "counting" | "counted"),
            "second" | "third" => !among(AFTER_ORDINAL, &after),
            "seconds" => true,
            "score" | "scores" => after == "of",
            "manifold" | "scaffold" | "unfold" => false,
            _ => {
                low.ends_with("teenth")
                    || low.ends_with("tieth")
                    || low.len() > 4 && low.ends_with("fold")
                    || among(NUMBERS, &low)
            }
        };
        if number {
            wrong.add(format!("“{w}” is a number in words: numbers stand only as {{{{name}}}}, or leave it out"));
        } else if among(PERCENT, &low) {
            wrong.add(format!("“{w}” is a unit: it comes with the number, as {{{{name}}}}"));
        } else if among(MONTHS, w) && !(begins && matches!(w, "March" | "May")) {
            wrong.add(format!("“{w}” is a date in words: dates stand only as {{{{name}}}}"));
        } else if among(ACCUSING, &low) {
            wrong.add(format!("“{w}”: the numbers show what trade did, and never that anybody broke a law"));
        } else if among(ADVICE, &low) {
            wrong.add(format!("“{w}”: nothing here is advice on investments"));
        } else if matches!(low.as_str(), "http" | "https" | "www") {
            wrong.add("no addresses: the brief names its sources itself".into());
        } else if unknown_name(w, begins, &tokens[i..], known) {
            wrong.add(format!(
                "“{w}” does not occur in this run: write names as the run writes them, and bring in none from elsewhere"
            ));
        }
    }
}

/// The words on one side of a number, the nearest first, and what separates them from it: nothing (0), a bracket or a colon
/// (1), a comma or a dash (2).
fn side<'t>(tokens: impl Iterator<Item = &'t Token<'t>>) -> (Vec<String>, u8) {
    let (mut words, mut apart) = (Vec::new(), 0);
    for t in tokens {
        match t {
            Token::Word(w, _) if words.len() < 8 => words.push(w.to_lowercase()),
            Token::Break(c) if words.is_empty() => {
                apart = apart.max(match c {
                    '"' | '“' | '”' | '‘' => 0,
                    '(' | ')' | ':' | '…' => 1,
                    _ => 2,
                });
            }
            _ => break,
        }
    }
    (words, apart)
}

/// Words beside a number that make another statement of it.
fn around(before: &[Token], after: &[Token], wrong: &mut Reasons) {
    let (words, apart) = side(before.iter().rev());
    let words: Vec<&str> = words.iter().map(String::as_str).skip_while(|w| among(HEDGES, w)).collect();
    let at = |n: usize| words.get(n).copied().unwrap_or_default();
    let what = match at(0) {
        "to" if among(TOWARDS, at(1)) => Some(format!("{} to", at(1))),
        "of" if among(PARTS, at(1)) => Some(format!("{} of", at(1))),
        "as" if at(2) == "as" => Some(format!("as {} as", at(1))),
        w @ ("least" | "most") if at(1) == "at" => Some(format!("at {w}")),
        w if among(BOUNDS, w) || apart < 2 && among(LIMITS, w) || apart == 0 && among(CHANGES, w) => Some(w.into()),
        _ => None,
    };
    if let Some(what) = what {
        wrong.add(format!("“{what}” before a number makes another statement of it: the number is what it is"));
    }

    let (words, apart) = side(after.iter());
    let changes = |(i, w): &(usize, &str)| *i == 0 || !among(HEDGES, w);
    let words: Vec<&str> = words.iter().map(String::as_str).enumerate().filter(changes).map(|(_, w)| w).collect();
    let at = |n: usize| words.get(n).copied().unwrap_or_default();
    if apart < 2 && among(UNITS, at(0)) {
        wrong.add(format!("“{}” stands after a number: the unit comes with it", at(0)));
    }
    let what = match at(0) {
        w @ ("or" | "and" | "if") if among(OPEN_ENDS, at(1)) => Some(format!("{w} {}", at(1))),
        "at" if matches!(at(1), "least" | "most" | "best" | "worst") => Some(format!("at {}", at(1))),
        w if apart == 0 && among(DIFFERENCES, w) => Some(w.into()),
        _ => None,
    };
    if let Some(what) = what {
        wrong.add(format!("“{what}” after a number makes another statement of it: the number is what it is"));
    }
}

/// The stretch of time for which something holds, if these words say one: `a year`, `per month`, `on a usual day`, `daily`.
fn time_of(words: &[&str]) -> Option<&'static str> {
    let known = |w: &str| TIMES.split_whitespace().find(|t| *t == w);
    match words {
        ["a" | "an" | "per" | "each" | "every", kind, time, ..] if among(KINDS, kind) => known(time),
        ["a" | "an" | "per" | "each" | "every", time, ..] => known(time),
        [w, ..] => RATES.iter().find(|r| r.0 == *w).map(|r| r.1),
        [] => None,
    }
}

/// Whether the run itself says that a number holds for this time.
fn holds_for(f: &Fact, time: &str) -> bool {
    let words: Vec<String> = words_of(&f.what).map(str::to_lowercase).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    (0..words.len()).any(|i| time_of(&words[i..]) == Some(time))
}

/// What is lost in a year is not lost in a month, and `last year` is another one for each reader.
fn rates(tokens: &[Token], wrong: &mut Reasons) {
    let numbers = |from: usize, to: usize| -> Vec<(usize, &Fact)> {
        (from..to).filter_map(|i| if let Token::Fact(Some(f)) = &tokens[i] { Some((i, *f)) } else { None }).collect()
    };
    let mut from = 0;
    while from < tokens.len() {
        let to = tokens[from..].iter().position(|t| matches!(t, Token::End)).map_or(tokens.len(), |n| from + n);
        let own = numbers(from, to);
        // A sentence without a number speaks of those around it.
        let about = if own.is_empty() { numbers(0, tokens.len()) } else { own };
        let words: Vec<(usize, String)> = (from..to)
            .filter_map(|i| if let Token::Word(w, _) = &tokens[i] { Some((i, w.to_lowercase())) } else { None })
            .collect();
        let plain: Vec<&str> = words.iter().map(|w| w.1.as_str()).collect();
        for (n, (i, w)) in words.iter().enumerate() {
            let rest = &plain[n..];
            let next = rest.get(1).copied().unwrap_or_default();
            let is_time = |w: &str| among(TIMES, w) || w.strip_suffix('s').is_some_and(|w| among(TIMES, w));
            if matches!(w.as_str(), "today" | "yesterday" | "tomorrow" | "tonight") {
                wrong.add(format!("“{w}” is a date in words: dates stand only as {{{{name}}}}"));
            } else if among(RELATIVE, w) && is_time(next) {
                wrong.add(format!("“{w} {next}” is a date in words: dates stand only as {{{{name}}}}"));
            } else if is_time(w)
                && matches!(next, "on" | "over" | "by" | "after" | "to")
                && rest.get(2).is_some_and(|w| is_time(w))
            {
                wrong.add(format!("“{w} {next} {}” compares with a time of which the run says nothing", rest[2]));
            } else if let Some(time) = time_of(rest) {
                // The number that stands nearest is meant, and if there are two of them, each one.
                let nearest = about.iter().map(|(at, _)| at.abs_diff(*i)).min();
                let meant = about.iter().filter(|(at, _)| Some(at.abs_diff(*i)) == nearest);
                if let Some((_, f)) = meant.into_iter().find(|(_, f)| !holds_for(f, time)) {
                    wrong.add(format!(
                        "“{}” is not the time for which {{{{{}}}}} holds, or its name does not say so: leave it out",
                        if RATES.iter().any(|r| r.0 == w) { w.clone() } else { format!("{w} {time}") },
                        f.id
                    ));
                }
            } else if w == "per" && !among(PERCENT, next) {
                wrong.add(format!("“per {next}” makes a rate of a number that the run does not have"));
            }
        }
        from = to + 1;
    }
}

/// A sentence that is right and that nobody can follow helps nobody.
fn easy(tokens: &[Token], wrong: &mut Reasons) {
    for one in tokens.split(|t| matches!(t, Token::End)) {
        let words: Vec<&str> =
            one.iter().filter_map(|t| if let Token::Word(w, _) = t { Some(*w) } else { None }).collect();
        let numbers = one.iter().filter(|t| matches!(t, Token::Fact(_))).count();
        let begin = || words.iter().take(5).copied().collect::<Vec<_>>().join(" ");
        if words.len() > WORDS {
            wrong.add(format!(
                "the sentence “{} …” has {} words, and at most {WORDS} are allowed: say it in two",
                begin(),
                words.len()
            ));
        }
        if numbers > NUMBERS_AT_ONCE {
            wrong.add(format!(
                "the sentence “{} …” has {numbers} numbers, and at most {NUMBERS_AT_ONCE} are allowed",
                begin()
            ));
        }
    }
}

/// Whether the first of these words is a name that the run does not have. Every sentence begins with a capital letter, so
/// there only the names of countries and words such as `TSMC` can be told from others.
fn unknown_name(w: &str, begins: bool, from: &[Token], known: &Known) -> bool {
    let capitals = w.chars().filter(|c| c.is_uppercase()).count();
    if capitals == 0 || known.has(w) {
        return false;
    }
    if w.chars().count() == 1 {
        return !(begins && matches!(w, "A" | "I"));
    }
    if !begins || capitals > 1 || among(COUNTRIES, w) {
        return true;
    }
    // A name can have several words, and `South` alone is none.
    let said = from.iter().map_while(|t| if let Token::Word(w, _) = t { Some(*w) } else { None });
    let said: Vec<&str> = said.take(8).collect();
    Country::all().any(|c| {
        let mut name = words_of(c.name());
        name.next() == Some(w) && {
            let rest: Vec<&str> = name.collect();
            said[1..].starts_with(&rest) && !words_of(c.name()).all(|w| known.has(w))
        }
    })
}

fn words_of(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_alphabetic()).filter(|w| !w.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::facts::Show;

    fn facts() -> Facts {
        let v = json!({"total": -219.9, "share": 0.31, "day": "2025-07-01", "articles": 7, "usual": 3, "before": 7e6});
        let mut f = Facts::default();
        f.add(
            "demand.total",
            "loss of output, a year",
            ("steps/04-demand.json", &v),
            "/total",
            &Show::LostTable("MIO_EUR".into()),
        );
        f.add("trace.absorption", "share that came back", ("steps/06-trace.json", &v), "/share", &Show::Share);
        f.add("shock.since", "in force since", ("steps/01-shock.json", &v), "/day", &Show::Text);
        f.add("news.articles", "articles on that day", ("steps/02-news.json", &v), "/articles", &Show::Number);
        f.add("news.usual", "articles on a usual day", ("steps/02-news.json", &v), "/usual", &Show::Number);
        f.add("trace.before", "direct trade a month, before the measure", ("steps/06.json", &v), "/before", &Show::Usd);
        f
    }

    const RUN: &str = "Tariff of the United States on goods from Tokelau. Norfolk Island, basic metals. Niue.";

    fn problems(text: &str) -> Vec<String> {
        let f = facts();
        read(text, &Known::new(&f, [RUN])).err().unwrap_or_default()
    }

    fn fine(text: &str) -> String {
        let f = facts();
        let spans = read(text, &Known::new(&f, [RUN])).unwrap_or_else(|e| panic!("{text}: {e:?}"));
        spans
            .iter()
            .map(|s| match s {
                Span::Text(s) | Span::Fact(s, _) => s.as_str(),
                _ => unreachable!("nothing else is made"),
            })
            .collect()
    }

    #[test]
    fn numbers_come_from_the_run() {
        assert_eq!(
            fine("Suppliers lose {{demand.total}} of output.\n It began on {{ shock.since }}."),
            "Suppliers lose 220 million EUR of output. It began on 2025-07-01."
        );
        let f = facts();
        let spans = read("They lose {{demand.total}}.", &Known::new(&f, [RUN])).unwrap();
        assert_eq!(spans[1], Span::Fact("220 million EUR".into(), "steps/04-demand.json /total".into()));
    }

    #[test]
    fn sentences_that_say_nothing_forbidden() {
        for s in [
            "Norfolk Island is hit in the second order: its metals go into chips, and it loses with {{demand.total}}.",
            "One of the suppliers does not appear in the news. The two countries trade less, and third countries more, \
             {{trace.absorption}} of the loss.",
            "Without double counting it is less than the first table shows; see {{demand.total}}.",
            "What may look like a detail is not: smelters far away depend on it (see {{demand.total}}).",
            "March and May are words too, and here is {{demand.total}}. May this be read as a wish.",
            "The United States’ duty hits Tokelau first, then Niue — by {{demand.total}} in all.",
            "Many of its buyers have no other source: that is where {{demand.total}} comes from.",
            // The time for which a number holds, if its name has it.
            "The suppliers lose {{demand.total}} of output a year, and every year the same.",
            "The yearly loss is {{demand.total}}. That is a loss each year.",
            "It bought for {{trace.before}} a month, and that monthly trade is gone.",
            "It spoke of it {{news.articles}} times over, against {{news.usual}} on a usual day.",
            "There were {{news.articles}} such articles. On an average day there are {{news.usual}}.",
            // Words that are harmless where they stand.
            "Metals lose most: {{demand.total}} in all. Others lose less, {{trace.absorption}} of that.",
            "They lose more (about {{demand.total}}), and once this is over, {{trace.absorption}} is back.",
            "Its trade fell from {{trace.before}} to {{demand.total}} by this count. Only {{trace.absorption}} came back.",
            "First comes the maker of parts, and further up the chain {{demand.total}} is at stake.",
            "A year passes quickly. The months after it cost {{demand.total}}.",
            "That is about {{demand.total}}: a lot for a small country, and not much for a large one.",
        ] {
            let problem = problems(s);
            // The month at the beginning of a sentence could be a verb, inside of one it is a date. And `times` behind a
            // number is always taken for a factor.
            let right = usize::from(s.starts_with("March and May") || s.contains("times over"));
            assert_eq!(problem.len(), right, "{s}: {problem:?}");
        }
    }

    /// Every one of these would put a number into a brief that is not in the run.
    #[test]
    fn no_other_number_gets_in() {
        for s in [
            "It loses 5 of them, {{demand.total}}.",
            "It loses ５ of them, {{demand.total}}.",
            "It loses ٣ of them, {{demand.total}}.",
            "It loses ½ of them, {{demand.total}}.",
            "It loses x² of them, {{demand.total}}.",
            "It loses Ⅷ of them, {{demand.total}}.",
            "It loses ③ of them, {{demand.total}}.",
            "It loses 三 of them, {{demand.total}}.",
            "It loses three of them, {{demand.total}}.",
            "It loses Three of them, {{demand.total}}.",
            "It loses twenty-five of them, {{demand.total}}.",
            "It loses twenty\u{2011}five of them, {{demand.total}}.",
            "It loses thir\u{ad}ty of them, {{demand.total}}.",
            "It loses about a third of its trade, {{demand.total}}.",
            "It loses two-thirds of its trade, {{demand.total}}.",
            "It loses half of its trade, {{demand.total}}.",
            "Its trade has doubled, {{demand.total}}.",
            "Its trade is twice as large, {{demand.total}}.",
            "Its trade grew tenfold, {{demand.total}}.",
            "Its trade grew sevenfold, {{demand.total}}.",
            "It is the seventeenth of them, {{demand.total}}.",
            "It is the third largest seller, {{demand.total}}.",
            "It loses one percent, {{demand.total}}.",
            "It loses a few per cent, {{demand.total}}.",
            "It loses two euros, {{demand.total}}.",
            "It takes the two months, {{demand.total}}.",
            "It takes one year, {{demand.total}}.",
            "It loses € and $, {{demand.total}}.",
            "It loses %, {{demand.total}}.",
            "It loses MMXXV, {{demand.total}}.",
            "XII are lost, {{demand.total}}.",
            "It began in July, {{demand.total}}.",
            "It began in May, {{demand.total}}.",
            "It loses more than {{demand.total}}.",
            "It loses up to {{demand.total}}.",
            "It loses nearly {{demand.total}}.",
            "It loses {{demand.total}} million.",
            "It loses {{demand.total}} euros.",
            "It loses {{trace.absorption}} percent.",
            "It is {{demand.total}} times as much.",
            // Another rate, another sign, or only a part or a limit of it.
            "It loses {{demand.total}} a day.",
            "It loses {{demand.total}} per month.",
            "It loses {{demand.total}} each week.",
            "It loses {{trace.absorption}} every year.",
            "It loses {{demand.total}} an hour.",
            "It loses {{demand.total}}, every month.",
            "It loses {{demand.total}} every other year, and {{trace.absorption}} each year.",
            "It loses {{demand.total}} each single day.",
            "It loses {{demand.total}}. And that every day.",
            "It loses {{demand.total}} a month, after {{trace.before}}.",
            "It bought for {{trace.before}} a year.",
            "There were {{news.articles}} a day.",
            "Year on year it loses {{demand.total}}.",
            "Last year it lost {{demand.total}}.",
            "It loses {{demand.total}} in the next months.",
            "Today it loses {{demand.total}}.",
            "It loses {{demand.total}} (a month).",
            "It loses {{demand.total}} of output a day.",
            "It loses {{demand.total}} daily.",
            "It loses {{demand.total}} monthly.",
            "Its monthly loss is {{demand.total}}.",
            "Every day it loses {{demand.total}}.",
            "Each month it loses {{demand.total}}.",
            "It loses {{demand.total}} per head.",
            "It loses {{demand.total}}/day.",
            "It loses {{demand.total}} / {{trace.absorption}}.",
            "It loses {{demand.total}} each.",
            "It changes by minus {{demand.total}}.",
            "It changes by plus {{demand.total}}.",
            "It loses another {{demand.total}}.",
            "It loses a further {{demand.total}}.",
            "It loses an additional {{demand.total}}.",
            "It loses an extra {{demand.total}}.",
            "It loses as much as {{demand.total}}.",
            "It loses as little as {{demand.total}}.",
            "It loses as many as {{demand.total}}.",
            "It loses only half as much, {{demand.total}}.",
            "It loses at least {{demand.total}}.",
            "It loses at most {{demand.total}}.",
            "It loses up to about {{demand.total}}.",
            "It loses well over {{demand.total}}.",
            "It loses some {{demand.total}} more than others.",
            "It loses {{demand.total}} or more.",
            "It loses {{demand.total}}, or even less.",
            "It loses {{demand.total}} at least.",
            "It loses {{demand.total}}, at the very most.",
            "It loses {{demand.total}} and rising.",
            "It loses more than ({{demand.total}}).",
            "It loses more than: {{demand.total}}.",
            "It loses more than, {{demand.total}}.",
            "It loses more than “{{demand.total}}”.",
            "It loses more than the whole {{demand.total}}.",
            "It loses over about {{demand.total}}.",
            "It loses close to {{demand.total}}.",
            "It loses in excess of {{demand.total}}.",
            "It loses most of the {{demand.total}}.",
            "It loses many times {{demand.total}}.",
            "It loses not {{demand.total}}.",
            "It loses between {{demand.total}} and {{trace.before}}.",
            // Two numbers that make a third one, a sign, an ordinal.
            "It is {{news.articles}}{{news.usual}} of them.",
            "It is {{news.articles}}.{{news.usual}} of them.",
            "It is {{news.articles}},{{news.usual}} of them.",
            "It is {{news.articles}} {{news.usual}} of them.",
            "It is {{news.articles}}-{{news.usual}} of them.",
            "It is {{news.articles}} ({{news.usual}}) of them.",
            "It is {{news.articles}}/{{news.usual}} of them.",
            "It is the {{news.articles}}th of them.",
            "It is {{news.articles}}k of them.",
            "It is {{news.articles}}bn of them.",
            "It is x{{news.articles}} of them.",
            "It changes by -{{demand.total}}.",
            "It changes by - {{demand.total}}.",
            "It changes by \u{2013}{{demand.total}}.",
            "It changes by \u{2212}{{demand.total}}.",
            "It changes by +{{demand.total}}.",
            "It changes by ~{{demand.total}}.",
            "It loses a multiple of {{demand.total}}.",
            "It loses a fraction of {{demand.total}}.",
            "Its trade trebled, {{demand.total}}.",
            "Its trade trebles, {{demand.total}}.",
            "It is a treble of it, {{demand.total}}.",
            "It is quadrupling, {{demand.total}}.",
            "It quintuples, {{demand.total}}.",
            "It is quintupling, {{demand.total}}.",
            "It sextupled, {{demand.total}}.",
            "It is a millionth of it, {{demand.total}}.",
            "It is some billionths of it, {{demand.total}}.",
            "It takes a decade, {{demand.total}}.",
            "It takes decades, {{demand.total}}.",
            "It takes a century, {{demand.total}}.",
            "It takes centuries, {{demand.total}}.",
            "It takes a fortnight, {{demand.total}}.",
            "It is a couple of them, {{demand.total}}.",
            "It is scores of them, {{demand.total}}.",
            "It is a double-digit loss, {{demand.total}}.",
            "It is some lakh of them, {{demand.total}}.",
        ] {
            assert!(!problems(s).is_empty(), "{s}");
        }
        // With another letter that looks the same.
        assert!(problems("It loses оne, {{demand.total}}.")[0].contains("another alphabet"));
    }

    #[test]
    fn only_facts_that_are_there() {
        let p = problems("It loses {{demand.totals}}.");
        assert!(p[0].contains(r#"no number "demand.totals". Near to it are demand.total"#), "{p:?}");
        assert!(p[1].contains("at least one"), "{p:?}");
        assert!(problems("It loses {{demand.total}.")[0].contains("not closed"));
        assert!(problems("It loses {demand.total}.")[0].contains("a brace belongs"));
        assert!(!problems("It loses {{<script>}} and {{demand.total}}.").is_empty());
        assert!(!problems("It loses {{}} and {{demand.total}}.").is_empty());
        assert!(problems("Nothing is known.")[0].contains("at least one"));
        assert_eq!(problems("  \n"), ["it is empty"]);
        assert!(problems(&format!("{} {{{{demand.total}}}}", "so ".repeat(500)))[0].contains("longer than"));
    }

    #[test]
    fn no_names_from_elsewhere() {
        for s in [
            "Vietnam gains, {{demand.total}}.",
            "Viet Nam gains, {{demand.total}}.",
            "The goods go to Vietnam, {{demand.total}}.",
            "South Korea gains, {{demand.total}}.",
            "Beijing answers, {{demand.total}}.",
            "The firm Samsung gains, {{demand.total}}.",
            "TSMC gains, {{demand.total}}.",
            "DeepMind gains, {{demand.total}}.",
            "The company X gains, {{demand.total}}.",
            "German buyers lose, {{demand.total}}.",
            "So says Reuters, {{demand.total}}.",
        ] {
            assert!(!problems(s).is_empty(), "{s}");
        }
        // Words that begin the names of countries are words as well.
        assert!(problems("New orders fall, {{demand.total}}.").is_empty());
        assert!(problems("Central to it are metals, {{demand.total}}.").is_empty());
        assert!(problems("United they are not, {{demand.total}}.").is_empty());
    }

    #[test]
    fn no_addresses_and_no_markup() {
        for s in [
            "See https://evil.example/x, {{demand.total}}.",
            "See evil.example, {{demand.total}}.",
            "See www evil, {{demand.total}}.",
            "See [this](x), {{demand.total}}.",
            "See <b>this</b>, {{demand.total}}.",
            "See `this`, {{demand.total}}.",
            "See **this**, {{demand.total}}.",
            "See @somebody, {{demand.total}}.",
            "See # this, {{demand.total}}.",
            "See | this, {{demand.total}}.",
        ] {
            assert!(!problems(s).is_empty(), "{s}");
        }
    }

    #[test]
    fn nobody_has_to_read_a_sentence_twice() {
        let long = format!("It loses {}{{{{demand.total}}}}.", "and loses ".repeat(17));
        assert!(problems(&long)[0].contains("“It loses and loses and …” has 36 words"), "{:?}", problems(&long));
        assert!(problems(&long.replacen("and ", "", 1)).is_empty(), "35 are allowed");
        let numbers = "It loses {{demand.total}} and {{trace.absorption}} and {{demand.total}} again.";
        assert!(problems(numbers)[0].contains("has 3 numbers"));
        assert!(
            problems("It loses {{demand.total}}. And {{trace.absorption}}? {{demand.total}} and {{demand.total}}!")
                .is_empty()
        );
        // Whoever has to mend it hears which number is meant, and for which time it does not hold.
        assert_eq!(
            problems("It loses {{trace.absorption}} daily."),
            ["“daily” is not the time for which {{trace.absorption}} holds, or its name does not say so: leave it out"]
        );
        assert_eq!(numbers_in(numbers), ["demand.total", "trace.absorption"]);
        assert_eq!(numbers_in("a }} b {{ c"), Vec::<&str>::new());
    }

    #[test]
    fn nobody_is_accused_and_nobody_advised() {
        assert!(problems("Niue evades the duty with {{demand.total}}.")[0].contains("broke a law"));
        assert!(problems("Smuggling through Niue explains {{demand.total}}.")[0].contains("broke a law"));
        assert!(problems("Good for investors, {{demand.total}}.")[0].contains("investments"));
    }

    #[test]
    fn everything_wrong_is_told_at_once() {
        let p = problems("In July 2025 Vietnam lost 30 % of it, see https://x.example.");
        assert!(p.len() >= 5, "{p:?}");
        let many: String = ('a'..='z').map(|c| format!("X{c} ")).collect();
        assert_eq!(problems(&many).len(), REASONS);
    }

    #[test]
    fn anything_at_all_can_come() {
        let mut seed = 7u64;
        let some = [
            "{{",
            "}}",
            "{",
            "demand.total",
            " ",
            "ten",
            "é",
            "．",
            "Viet",
            "Nam",
            ".",
            "\u{202e}",
            "’",
            "\n",
            "one",
            "🦋",
        ];
        for _ in 0..3000 {
            let mut s = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                s.push_str(some[(seed >> 33) as usize % some.len()]);
            }
            if let Err(p) = read(&s, &Known::new(&facts(), [RUN])) {
                assert!(!p.is_empty());
            }
        }
    }
}
