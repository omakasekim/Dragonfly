//! Everything that a notice bears out about some goods: the claims that would be accepted.
//!
//! They are found by the same code that refuses claims, and each of them has gone through all of it. So nothing is offered
//! here that is refused there.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use dragonfly_core::{Date, Hs6, HsRevision, Party};

use super::{
    Act, Claim, Court, Entry, Finding, Look, Notice, Rate, Read, Refusal, Says, Support, Whose, examine, short,
};
use crate::countries::{Group, Who};

/// A claim that holds.
pub(crate) struct Offer {
    pub act: Act,
    pub target: Party,
    /// On top of what was there before, in percent. `None` if the notice does not say it in a way that can be checked.
    pub duty: Option<f64>,
    pub day: Date,
    /// Those that were asked for first.
    pub codes: Vec<Hs6>,
    pub quotes: Vec<String>,
}

/// What is looked for.
pub(crate) struct Wanted<'w> {
    pub source: Party,
    /// The first digits of the codes. A list with one of them is offered whole, because the measure is the whole list. Empty:
    /// all lists.
    pub goods: &'w str,
    /// Only measures on this country. `None`: on those that the notice names.
    pub target: Option<Party>,
    pub blanket: bool,
}

impl Wanted<'_> {
    fn asks_for(&self, hs: &Hs6) -> bool {
        hs.as_str().starts_with(self.goods)
    }
}

#[derive(Default)]
pub(crate) struct Offers {
    pub all: Vec<Offer>,
    /// Why nothing else can be claimed.
    pub refused: Vec<Refusal>,
    /// Something is laid down for these goods, and only with a country can it be said what.
    pub needs_country: bool,
    /// Later documents that would have to be read first.
    pub wanted: BTreeSet<String>,
}

/// So long a quote is enough for a person to see what is meant.
const QUOTE: usize = 900;
/// A sentence can name sixty countries, and each of them would be a shock of its own.
const MOST_TARGETS: usize = 12;
const MOST_REASONS: usize = 8;
/// Sentences behind one claim.
const MOST_QUOTES: usize = 8;
/// Sentences that are tried as the beginning of a claim. The most in a real notice of the trial are 73.
const MOST_SENTENCES: usize = 300;

/// Goods on which the same duty is put on the same day, each with the sentences that lay it down.
#[derive(Clone)]
struct Possible {
    target: Party,
    day: Date,
    duty: Option<f64>,
    codes: BTreeMap<Hs6, Vec<usize>>,
}

pub(crate) fn offers(of: &Read, w: &Wanted, look: &Look) -> Offers {
    let mut out = Offers::default();
    let (n, r) = (&of.notice, &of.reading);
    let printed = n.about.day();
    let edition = edition(n);
    let mut lists: BTreeMap<usize, BTreeSet<Hs6>> = BTreeMap::new();
    for e in r.entries.iter().filter(|e| r.lists[e.list].spoilt.is_none()) {
        lists.entry(e.list).or_default().extend(codes_of(e, &edition));
    }
    lists.retain(|_, codes| codes.iter().any(|c| w.asks_for(c)));
    for act in [Act::Duty, Act::Licence, Act::ImportBan, Act::ExportBan] {
        if !r.statements.iter().any(|s| s.s.says.act() == Some(act)) {
            continue;
        }
        let base = Claim {
            source: w.source,
            target: w.target.unwrap_or(w.source),
            acts: vec![act],
            codes: &[],
            duty: None,
            day: printed.unwrap_or_default(),
            quotes: Vec::new(),
            blanket: w.blanket,
        };
        let mut court = Court::new(n, r, &base);
        // The sentence that lays something down, the goods that hang on it, and everything that belongs to it.
        let mut found: BTreeMap<usize, (BTreeSet<Hs6>, BTreeSet<usize>)> = BTreeMap::new();
        for (list, codes) in &lists {
            let laying = court.judge_list(*list, &[].into()).laying.clone();
            if let Some(first) = laying.first() {
                let f = found.entry(*first).or_default();
                f.0.extend(codes);
                f.1.extend(laying);
            }
        }
        for (i, s) in r.statements.iter().enumerate() {
            if !w.goods.is_empty() && s.s.all_goods && court.lays(i) && s.aside.is_none() {
                let f = found.entry(i).or_default();
                f.0.extend(edition.iter().filter(|c| w.asks_for(c)));
                f.1.extend(court.judge(&[i], &[], &[].into()).laying);
            }
        }
        if found.len() > MOST_SENTENCES {
            out.refused.push(Refusal {
                field: "evidence".into(),
                reason: format!(
                    "{} sentences of the notice lay something down, and this program tries only the first {MOST_SENTENCES} of them.",
                    found.len()
                ),
                to_do: "Ask with a code of goods or with a country, and then only the sentences about them are tried.".into(),
            });
        }
        let mut all: BTreeMap<(String, Date, String), Possible> = BTreeMap::new();
        for (i, (codes, laying)) in found.iter().take(MOST_SENTENCES) {
            let codes: Vec<Hs6> = codes.iter().copied().collect();
            let targets = match w.target {
                Some(t) => vec![t],
                None => named(laying, r),
            };
            if targets.is_empty() {
                ask_for_the_country(&court, *i, laying, &mut out);
            }
            let words = quote(&court, *i);
            for target in targets {
                let claim = Claim { target, codes: &codes, quotes: vec![("quote".into(), &words)], ..base.clone() };
                let some = Court::new(n, r, &claim).possible();
                if some.is_empty() {
                    say(examine(of, &claim, look), &mut out);
                }
                for (day, duty, codes) in some {
                    let key = (target.to_string(), day, format!("{duty:?}"));
                    let p = all.entry(key).or_insert(Possible { target, day, duty, codes: BTreeMap::new() });
                    codes.into_iter().for_each(|c| p.codes.entry(c).or_default().push(*i));
                }
            }
        }
        for p in all.into_values() {
            try_all(of, w, &base, p, look, &mut out);
        }
    }
    if out.all.is_empty() && out.refused.is_empty() {
        nothing(of, w, printed.unwrap_or_default(), &mut out);
    }
    out.refused.truncate(MOST_REASONS);
    out
}

/// All codes of the edition that the tariff of its country followed when the notice came out. Empty if nobody knows it.
pub(super) fn edition(n: &Notice) -> Vec<Hs6> {
    let of = |d: Date| Hs6::all(HsRevision::in_tariff_of(n.about.issuer(), d));
    n.about.day().and_then(of).into_iter().flatten().collect()
}

/// The codes of six digits that a row names, whole or in part. If nobody knows the edition, those that it prints itself.
pub(super) fn codes_of(e: &Entry, edition: &[Hs6]) -> Vec<Hs6> {
    let mut out = Vec::new();
    for f in e.found.iter().filter(|f| !f.is_national() && !f.is_everything()) {
        match f.code.hs6().filter(|_| f.to.is_none()) {
            Some(hs) if edition.is_empty() || edition.binary_search(&hs).is_ok() => out.push(hs),
            Some(_) => {}
            None => out.extend(edition.iter().copied().filter(|hs| f.cover(*hs).is_some())),
        }
    }
    out
}

/// The countries that the sentences name. "All countries" names none, and a group does not name its members.
fn named(laying: &BTreeSet<usize>, r: &super::Reading) -> Vec<Party> {
    let mut out = Vec::new();
    for i in laying {
        let Whose::Named(all) = &r.statements[*i].s.whose else { continue };
        for w in all {
            let p = match w {
                Who::Country(c) => Party::Country(*c),
                Who::Group(Group::Eu) => Party::Eu,
                Who::Group(_) => continue,
            };
            if !out.contains(&p) {
                out.push(p);
            }
        }
    }
    out.truncate(MOST_TARGETS);
    out
}

/// The sentence, or as much of it as holds the words that lay the measure down.
fn quote(court: &Court, i: usize) -> String {
    let whole = court.sentence(i);
    let laying = court.r.statements[i].s.laying.end;
    if whole.len() <= QUOTE.max(laying) {
        return whole.to_string();
    }
    let from = QUOTE.max(laying).min(whole.len());
    // Up to the end of a word.
    let end = whole.char_indices().map(|(at, _)| at).find(|at| *at >= from && whole[*at..].starts_with(' '));
    whole[..end.unwrap_or(whole.len())].to_string()
}

/// The fewest sentences that all codes hang on, those with the most of them first.
fn sentences_for(codes: &BTreeMap<Hs6, Vec<usize>>) -> Vec<usize> {
    let mut out = Vec::new();
    let mut left: Vec<&Vec<usize>> = codes.values().collect();
    while !left.is_empty() {
        let mut count: BTreeMap<usize, usize> = BTreeMap::new();
        left.iter().flat_map(|all| all.iter()).for_each(|i| *count.entry(*i).or_default() += 1);
        let Some((best, _)) = count.into_iter().max_by_key(|(i, n)| (*n, Reverse(*i))) else { break };
        left.retain(|all| !all.contains(&best));
        out.push(best);
    }
    out
}

/// Tries a claim. The goods that a reason is about are left out of it until nothing speaks against the rest.
fn try_all(of: &Read, w: &Wanted, base: &Claim, all: Possible, look: &Look, out: &mut Offers) {
    let court = Court::new(&of.notice, &of.reading, base);
    let mut queue = VecDeque::from([all]);
    while let Some(g) = queue.pop_front() {
        if !g.codes.keys().any(|c| w.asks_for(c)) {
            continue;
        }
        let mut codes = g.codes.clone();
        let sentences = sentences_for(&codes);
        if sentences.len() > MOST_QUOTES {
            let first = &sentences[..MOST_QUOTES];
            let (some, rest) = codes.into_iter().partition(|(_, all)| all.iter().any(|i| first.contains(i)));
            queue.push_front(Possible { codes: rest, ..g.clone() });
            queue.push_front(Possible { codes: some, ..g });
            continue;
        }
        let claim = |codes: &'_ [Hs6], quotes: &[String], duty: Option<f64>| -> Finding {
            let quotes = quotes.iter().map(|q| ("quote".to_string(), q.as_str())).collect();
            examine(of, &Claim { target: g.target, codes, duty, day: g.day, quotes, ..base.clone() }, look)
        };
        let mut quotes: Vec<String> = Vec::new();
        let mut split = false;
        while !codes.is_empty() {
            let sentences = sentences_for(&codes);
            quotes = sentences.iter().map(|i| quote(&court, *i)).collect();
            let f = claim(&codes.keys().copied().collect::<Vec<_>>(), &quotes, g.duty);
            out.wanted.extend(f.wanted.iter().cloned());
            if f.refused.is_empty() {
                break;
            }
            let before = codes.len();
            codes.retain(|c, _| !f.bad.contains(c));
            if codes.len() == before {
                // The reason is about a sentence and not about goods, so each of them is tried alone.
                if sentences.len() > 1 {
                    for i in sentences {
                        let own = g.codes.iter().filter(|(_, all)| all.contains(&i)).map(|(c, _)| (*c, vec![i]));
                        queue.push_back(Possible { codes: own.collect(), ..g.clone() });
                    }
                    split = true;
                }
                codes.clear();
            }
        }
        if split {
            continue;
        }
        let left: BTreeMap<Hs6, Vec<usize>> =
            g.codes.iter().filter(|(c, _)| !codes.contains_key(c)).map(|(c, i)| (*c, i.clone())).collect();
        if g.duty.is_some() {
            // How much comes on top cannot be said for these. That there is something can be.
            queue.push_back(Possible { duty: None, codes: left, ..g.clone() });
        } else {
            let asked: BTreeMap<Hs6, Vec<usize>> = left.into_iter().filter(|(c, _)| w.asks_for(c)).collect();
            if !asked.is_empty() {
                let quotes: Vec<String> = sentences_for(&asked).iter().map(|i| quote(&court, *i)).collect();
                say(claim(&asked.keys().copied().collect::<Vec<_>>(), &quotes, None), out);
            }
        }
        if codes.keys().any(|c| w.asks_for(c)) {
            let (mut first, others): (Vec<Hs6>, Vec<Hs6>) = codes.into_keys().partition(|c| w.asks_for(c));
            first.extend(others);
            out.all.push(Offer { act: base.acts[0], target: g.target, duty: g.duty, day: g.day, codes: first, quotes });
        }
    }
}

/// A measure on all countries, or on a group of them: each of them would be a shock of its own.
fn ask_for_the_country(court: &Court, i: usize, laying: &BTreeSet<usize>, out: &mut Offers) {
    let mut whom: Vec<String> = Vec::new();
    for w in laying.iter().map(|i| &court.r.statements[*i].s.whose) {
        match w {
            Whose::All => whom.push("all countries".into()),
            Whose::Named(all) => whom.extend(all.iter().map(Who::to_string)),
            Whose::Unnamed => {}
        }
    }
    whom.dedup();
    let known = !whom.is_empty();
    out.needs_country |= known;
    let whom =
        if known { format!("on {}", whom.join(", ")) } else { "without a country that this program finds".into() };
    let r = Refusal {
        field: "country".into(),
        reason: format!("The measure is {whom}: “{}”", short(court.sentence(i), 400)),
        to_do: "Ask again with country: then the program can say whether it falls under the measure.".into(),
    };
    if !out.refused.contains(&r) {
        out.refused.push(r);
    }
}

fn say(f: Finding, out: &mut Offers) {
    out.wanted.extend(f.wanted);
    for r in f.refused {
        if !out.refused.contains(&r) {
            out.refused.push(r);
        }
    }
}

impl<'a> Court<'a> {
    /// What could be claimed under the quoted sentence: from which day, how much on top, and for which goods.
    fn possible(&mut self) -> Vec<(Date, Option<f64>, Vec<Hs6>)> {
        self.quotes();
        let mut groups: BTreeMap<(Date, String), (Option<f64>, Vec<Hs6>)> = BTreeMap::new();
        for hs in self.c.codes {
            let all = self.support(*hs);
            let mut days: HashMap<Date, Vec<&Support>> = HashMap::new();
            for s in all.iter().filter(|s| s.judged.country.is_some() || s.judged.all.is_some()) {
                let mut begins: Vec<Date> = self.begins(s).into_iter().map(|b| b.0).collect();
                if begins.is_empty() {
                    begins.clone_from(&self.n.about.begins);
                }
                begins.sort_unstable();
                begins.dedup();
                for d in begins {
                    days.entry(d).or_default().push(s);
                }
            }
            for (day, supports) in days {
                if !supports.iter().any(|s| s.judged.touched) {
                    continue;
                }
                let duty = self.rates(supports, day).remove(hs).and_then(|rates| match &rates[..] {
                    _ if self.r.raises.is_some() => None,
                    [(Rate::Added(v), ..)] => Some(*v),
                    [(Rate::Raised { from, to }, ..)] => Some(to - from),
                    _ => None,
                });
                groups.entry((day, format!("{duty:?}"))).or_insert((duty, Vec::new())).1.push(*hs);
            }
        }
        groups.into_iter().map(|((day, _), (duty, codes))| (day, duty, codes)).collect()
    }
}

/// Why a notice bears nothing out, if no sentence could even be tried.
fn nothing(of: &Read, w: &Wanted, day: Date, out: &mut Offers) {
    let (n, r) = (&of.notice, &of.reading);
    let one: Vec<Hs6> = w.goods.parse().into_iter().collect();
    let claim = Claim {
        source: w.source,
        target: w.target.unwrap_or(w.source),
        acts: vec![Act::Duty, Act::Licence, Act::ImportBan, Act::ExportBan],
        codes: &one,
        duty: None,
        day,
        quotes: Vec::new(),
        blanket: w.blanket,
    };
    let mut court = Court::new(n, r, &claim);
    court.document();
    let lays = (0..r.statements.len()).any(|i| court.lays(i));
    if !lays {
        let other = r.statements.iter().find(|s| {
            matches!(s.s.says, Says::Proposes | Says::TakesBack | Says::Reports) && n.text.blocks[s.block].binding
        });
        let more = other.map_or(String::new(), |s| {
            format!(" What comes nearest: “{}”", short(&n.text.blocks[s.block].text[s.at.clone()], 300))
        });
        court.refuse(
            "evidence",
            format!(
                "No sentence of the notice lays a duty, a ban or a licence down in words that this program knows.{more}"
            ),
            "It cannot stand behind a shock. If it only proposes, look for the final one.",
        );
    }
    for hs in &one {
        court.support(*hs);
    }
    court.say_codes();
    if court.out.refused.is_empty() {
        let goods = if w.goods.is_empty() { String::new() } else { format!(" under {}", w.goods) };
        let more = court.where_else();
        court.refuse(
            "hs_codes",
            format!("The notice lists no goods{goods} by code under a sentence that lays a duty, a ban or a licence down.{more}"),
            "Ask with a code if the notice speaks of all goods of a country: then the program can say whether the code is excepted.",
        );
    }
    say(std::mem::take(&mut court.out), out);
}
