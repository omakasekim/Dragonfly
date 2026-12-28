//! What one sentence of a notice says: whether it lays a measure down, takes something out of one, only proposes or reports
//! one, and for whom, how much and from when.
//!
//! The patterns know the language of the two journals and nothing else. A sentence that fits none of them lays nothing down,
//! and one that has a word of doubt in it neither.

use std::ops::Range;
use std::sync::LazyLock;

use dragonfly_core::{Date, Party};
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::codes::{self, Found};
use super::dates::{self, Role};
use super::text::{Low, PartName, mark, part_kind};
use crate::countries::{self, Group, Who};

/// What a measure does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// A duty on imports.
    Duty,
    /// Exports need a licence. That is no ban.
    Licence,
    ImportBan,
    ExportBan,
}

impl Act {
    pub fn is_export(self) -> bool {
        matches!(self, Act::Licence | Act::ExportBan)
    }

    pub fn words(self) -> &'static str {
        ["a duty on imports", "a licence for exports", "a ban on imports", "a ban on exports"][self as usize]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Says {
    LaysDown(Act),
    /// Takes goods, countries or cases out of a measure.
    Excepts,
    /// Takes codes out of a list, here or in another text.
    Deletes,
    /// Suspends, ends or lowers something.
    TakesBack,
    /// It is not decided, or somebody else says so.
    Proposes,
    /// What was before.
    Reports,
    /// It says "not" in a way that these patterns do not understand.
    Denies,
    Nothing,
}

impl Says {
    pub fn act(self) -> Option<Act> {
        match self {
            Says::LaysDown(a) => Some(a),
            _ => None,
        }
    }

    /// Whether what stands in a list under such a sentence cannot be the goods of a measure.
    pub fn spoils(self) -> bool {
        !matches!(self, Says::LaysDown(_) | Says::Nothing)
    }
}

/// How high a duty is, as one sentence or one row of a table says it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rate {
    /// On top of what was there before.
    Added(f64),
    /// From one duty to a higher one, both in the same sentence.
    Raised {
        from: f64,
        to: f64,
    },
    /// To this, and from what the sentence does not say.
    RaisedTo(f64),
    /// "A duty of 25 percent", and not whether it comes on top.
    Plain(f64),
    /// The usual duty is counted in.
    Total(f64),
    /// Which one holds for whom does not stand in the sentence.
    Several(Vec<f64>),
    /// Something else than a part of the value, such as EUR 95 a tonne.
    Compound,
    NotStated,
}

impl Rate {
    /// Every number in it, in percent.
    pub fn numbers(&self) -> Vec<f64> {
        match self {
            Rate::Added(v) | Rate::RaisedTo(v) | Rate::Plain(v) | Rate::Total(v) => vec![*v],
            Rate::Raised { from, to } => vec![*from, *to],
            Rate::Several(all) => all.clone(),
            Rate::Compound | Rate::NotStated => Vec::new(),
        }
    }
}

/// For which countries.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Whose {
    Named(Vec<Who>),
    All,
    Unnamed,
}

impl Whose {
    /// `None` if the sentence does not say. A member is not named by its Union, and the Union not by a member.
    pub fn has(&self, p: Party) -> Option<bool> {
        let is = |w: &Who| match (w, p) {
            (Who::Country(a), Party::Country(b)) => *a == b,
            (Who::Group(g), Party::Eu) => *g == Group::Eu,
            _ => false,
        };
        match self {
            Whose::Named(all) => Some(all.iter().any(is)),
            Whose::All => Some(true),
            Whose::Unnamed => None,
        }
    }
}

/// What one sentence says.
#[derive(Clone, Debug)]
pub struct Sentence {
    pub text: String,
    pub says: Says,
    /// The word because of which it lays nothing down, and where it stands in the text in small letters.
    pub word: String,
    pub word_at: usize,
    /// The words that lay something down, in `text`.
    pub laying: Range<usize>,
    pub whose: Whose,
    /// "All products of" the countries, without any narrowing.
    pub all_goods: bool,
    pub rate: Rate,
    pub begins: Vec<Date>,
    pub ends: Vec<Date>,
    /// Whether it says of something that it applies, takes effect or is in force. In "The Commission shall monitor the prices from
    /// 21 June 2025" the day is not that of a measure.
    pub takes_effect: bool,
    /// The codes of its goods.
    pub codes: Vec<Found>,
    /// Codes behind "except" and "other than".
    pub excepted: Vec<Found>,
    /// Exceptions that it makes in words.
    pub exceptions: Vec<String>,
    /// Headings of chapter 99, which stand for an extra duty.
    pub headings: Vec<Found>,
    /// Those behind "except".
    pub excepted_headings: Vec<Found>,
    /// The parts of this notice that it points at, with the place in the text in small letters.
    pub parts: Vec<(PartName, usize)>,
    /// Of a sentence that takes something out: the countries behind "does not apply to", if nothing narrows them.
    pub out: Vec<Who>,
}

/// `<80>` stands for at most 80 signs without a colon or a semicolon.
fn pattern(p: &str) -> Regex {
    static GAP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<([0-9]+)>").expect("a pattern"));
    Regex::new(&GAP.replace_all(p, "[ -9<-~]{0,$1}?")).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn patterns(all: &[&str]) -> Vec<Regex> {
    all.iter().map(|p| pattern(p)).collect()
}

static LAYS_DOWN: LazyLock<Vec<(Act, Regex)>> = LazyLock::new(|| {
    let of = |act: Act, all: &[&str]| all.iter().map(|p| (act, pattern(p))).collect::<Vec<_>>();
    [
        of(
            Act::ImportBan,
            &[
                r"\bprohibited to\b<40>\b(?:purchase|import)\b",
                r"\b(?:shall be|are|is|be)(?: hereby)? excluded from (?:importation|entry|import)\b",
                r"\bimport(?:s|ation)?\b<160>\b(?:is|are|shall be)(?: hereby)? (?:prohibited|banned|barred|forbidden)\b",
            ],
        ),
        of(
            Act::ExportBan,
            &[
                r"\bprohibited to\b<30>\b(?:sell|supply|export)\b",
                r"\bexport(?:s|ation)?\b<160>\b(?:is|are|shall be)(?: hereby)? (?:prohibited|banned|barred|forbidden)\b",
            ],
        ),
        of(
            Act::Licence,
            &[
                r"\blicen[sc]e (?:is|are|shall be|will be) required\b",
                r"\brequires? an? (?:export )?licen[sc]e\b",
                r"\b(?:is|are|shall be|will be) subject to (?:the |an? |these )?(?:new )?(?:export )?licen[sc]e requirements?\b",
                r"\bimpos(?:e|es|ing|ition of) (?:an? |the )?(?:new )?(?:export )?licen[sc]e requirements?\b",
            ],
        ),
        of(
            Act::Duty,
            &[
                r"\b(?:shall|will)\b<90>\bsubject to\b<200>\b(?:dut(?:y|ies)|tariffs?)\b",
                r"\b(?:determin(?:e|es|ed)|decid(?:e|es|ed)|determination|hereby|shall|will|taking action)\b<200>\b(?:impos(?:e|es|ing|ition)|levy|levies|collect)\b<80>\b(?:dut(?:y|ies)|tariffs?)\b",
                r"\b(?:tak(?:e|es|ing)|took) action in the form of\b<60>\b(?:dut(?:y|ies)|tariffs?)\b",
                r"\b(?:dut(?:y|ies)|tariffs?)\b<200>\b(?:is|are|shall be|will be)(?: hereby| also| further)? (?:imposed|applied|levied|collected|charged) (?:on|upon|to|in respect of|with respect to)\b",
                r"\b(?:shall|will) apply\b<80>\bdut(?:y|ies)\b<60>\b(?:on|to)\b",
                r"\b(?:dut(?:y|ies)|tariffs?)\b<120>\b(?:shall|will) apply (?:to|on|for|with respect to|in respect of)\b<40>\b(?:products?|articles?|goods|imports?)\b",
                r"\bheadings? 99[0-9][0-9]\.[0-9][0-9](?:\.[0-9][0-9])?\b<40>\b(?:applies|imposes)\b",
                r"\b(?:determin(?:e|es|ed)|decid(?:e|es|ed)|hereby|shall|will)\b<80>\bincreas(?:e|es|ed|ing)\b<120>\b(?:dut(?:y|ies)|tariffs?)\b",
                r"\b(?:dut(?:y|ies)|tariffs?)\b<160>\b(?:is|are|shall be|will be)(?: hereby| further)? (?:increased|raised)\b",
            ],
        ),
    ]
    .concat()
});

/// Between "shall" and "subject to": what is subject already lays nothing new down, and neither does "shall not be".
static ALREADY: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:remains?|continues?|also|likewise|only|already|currently|presently|otherwise subject|not|never|no longer)\b",
    )
});

static EXCEPTS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    patterns(&[
        r"\b(?:shall|do|does|will|should|did) not (?:\w+ )?apply\b",
        r"\bnot (?:\w+ ){0,2}subject to\b",
        r"\b(?:shall|do|does|will) not (?:include|cover|affect)\b",
        r"\b(?:is|are|be|shall be|will be|were|was) (?:\w+ )?(?:excluded|exempt|exempted|excepted) (?:from|under)\b",
        r"\b(?:shall|will) exclude\b",
        r"\b(?:exempts?|exempting|excludes?|excluding)\b<100>\bfrom\b<60>\b(?:dut|tariff|licen|prohib|action|measure)",
        r"\bfollowing\b<60>\b(?:exemptions?|exclusions?|exceptions?)\b",
        r"\b(?:exemptions?|exclusions?|exceptions?)\b<60>\b(?:following|as follows)\b",
        r"\blicen[sc]e (?:is|are) not required\b",
        r"\bno licen[sc]e (?:is|shall be|will be)\b",
    ])
});

static DELETES: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:by |are |is |shall be )?(?:delet(?:e|es|ed|ing)|struck|striking)\b"));

static TAKES_BACK: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    patterns(&[
        r"\b(?:suspend(?:s|ed|ing)?|suspension|terminat(?:e|es|ed|ing|ion)|rescind(?:s|ed|ing)?|rescission|revok(?:e|es|ed|ing)|revocation|repeal(?:s|ed|ing)?|postpon(?:e|es|ed|ing|ement)|ceas(?:e|es|ed)|no longer|expir(?:e|es|ed|ing))\b",
        r"\bwithdr(?:aw|aws|ew|awing|awal)\b",
        r"\b(?:reduc(?:e|es|ed|ing|tion)|lower(?:s|ed|ing)|eliminat(?:e|es|ed|ing|ion)|remov(?:e|es|ed|ing|al)|delay(?:s|ed|ing)?|decreas(?:e|es|ed|ing))\b<60>\b(?:dut(?:y|ies)|tariffs?|rates?)\b",
    ])
});

static PROPOSES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    patterns(&[
        r"\b(?:propos(?:e|es|ed|ing|al|als)|would|may|might|could|should|if|recommend(?:s|ed|ing|ation|ations)?|potential|potentially|intends?|intended|intention|plans?|planned|expects?|expected|threat(?:en|ens|ened))\b",
        r"\b(?:is|are|was|were) considering\b|\bconsiders?\b|\bunder consideration\b",
        r"\brequest(?:s|ed|ing)? (?:for )?(?:public )?(?:comments?|that|the|higher|an?)\b|\binvit(?:e|es|ed|ing) comments?\b",
        r"\bcommenters?\b|\bcomments? (?:\w+ )?(?:support|oppos|suggest|request|assert|not(?:e|ed)\b|stat|argu|alleg|urg|seek|sought|call)",
        r"\b(?:authoriz(?:e|es|ed)|authoris(?:e|es|ed)|empower(?:s|ed)?) to\b",
        r"\b(?:up to|not to exceed|at least|no less than|not less than|no more than|not more than|a minimum of|a maximum of) \$?[0-9]",
        r"\bdirect(?:s|ed|ing)? (?:the|that)\b",
        r"\b(?:whether|unless and until|in the event)\b",
        r"\b(?:said|says|wrote|argued|asserted|alleged|claims?|claimed)\b|\bstated(?: that\b|:)",
    ])
});

static REPORTS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:was|were|had|had been|has been|have been|previously|formerly|originally)\b<60>\b(?:impos(?:e|ed|ition)|subject|increased|applied|levied|collected|proclaimed|established|modified|required|prohibited)\b",
    )
});

static NOT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\b(?:not|nor|neither|never|nobody|without|cannot|none|no)\b|n't\b"));

/// Words that look like a doubt or a "not" and are none. They are taken out before the others are looked for.
static HARMLESS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\bwhether or not\b|\b(?:not|declin(?:e|es|ed|ing)|refus(?:e|es|ed|ing)) to (?:exempt|exclude)\b|\bnot (?:limited to|only|elsewhere|otherwise|later than|exceeding)\b|\bno later than\b|\bnos?\.? ?[0-9]|\bwithout (?:regard|prejudice|limitation)\b|\bif (?:they|it) (?:originates?|(?:are|is) exported|(?:are|is) originating)\b|\bif applicable\b|\b(?:unless|until) (?:such |the |these |this |those )?(?:actions?|dut(?:y|ies)|tariffs?|modifications?|they|it) (?:is|are) (?:expressly )?(?:reduced|modified|terminated|suspended|amended|revoked|superseded|rescinded)(?:,? (?:or |and )?(?:reduced|modified|terminated|suspended|amended|revoked|superseded|rescinded))*|\binconsistent with\b<240>\b(?:superseded|terminated|suspended|modified)(?:,? (?:or |and )?(?:superseded|terminated|suspended|modified))*|\bremoval, modification, continuance, or imposition of any\b|\bas (?:may be |it may be )?(?:further )?amended\b|\b(?:which|that) (?:could|may|might|would) (?:contribute|be used|enable|allow|generate)\b|\bwithdrawn from (?:a )?warehouse\b|\bwithdrawal from (?:a )?warehouse\b|\bmay [0-9]{1,2}\b|\b[0-9]{1,2} may [0-9]{4}\b|\bmay [0-9]{4}\b",
    )
});

/// That something applies from a day on, and not only "prices applicable in the Union" or "persons who apply for a licence".
static TAKES_EFFECT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:shall|will|does|do|also) (?:also |only |likewise |hereby )?apply\b(?: [^f]| f[^o]|[,.:]|$)|\bapplies (?:to|from|on|as of|with|in|until|only|also|for (?:goods|products|imports|entries))\b|\beffect(?:ive)?\b|\b(?:in|into) (?:force|effect)\b|\b(?:is|are|be|become|becomes|made) applicable\b|\bentered(?: for consumption)?,? (?:or withdrawn|on or after|into the customs territory)\b|\b(?:dut(?:y|ies)|tariffs?|rates?|measures?|prohibitions?|bans?|requirements?|restrictions?)\b<40>\b(?:begins?|commences?|starts?)\b",
    )
});

/// "The Union suspends the application to the trade of the United States of obligations in relation to import duty concessions":
/// so the acts of trade law say that a duty begins, and not that one ends.
static CONCESSIONS: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\bsuspen(?:d|ds|ded|ding|sion)\b<240>\b(?:concessions?|obligations?)\b"));
static OF_DUTIES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:duties|additional dut|tariffs)\b"));

/// Where an exception begins.
static CUE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:with the exception of|except(?:ing| that| for| as| those| where| when| in)?|excluding|exclusive of|other than|unless|notwithstanding|provided that|provided, however|apart from|save for)\b",
    )
});

/// "excluding L category vehicles, currently falling under CN code ...": the acts against dumping write so, and behind the comma
/// stand the codes of the goods of the measure.
static SHORT_EXCEPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^excluding [^;:]{3,900}?, (?:currently |presently )falling (?:under|within)\b").expect("a pattern")
});

static PERCENT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"([0-9]+(?:[.,][0-9]+)?) ?(?:%|per ?cent\b|percentage points?\b)"));
static FROM_TO: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\bfrom ([0-9]+(?:\.[0-9]+)?) ?(?:%|percent) to ([0-9]+(?:\.[0-9]+)?) ?(?:%|percent)"));
static ON_TOP: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\badditional\b|\bin addition to\b|\bon top of\b|\bsupplementary\b|\bcountervailing\b|\banti-?dumping\b|\+ ?[0-9]",
    )
});
static RAISED: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(?:increas(?:e|es|ed|ing)|rais(?:e|es|ed|ing))\b"));
static TOTAL: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:sum of|net of|inclusive of|in lieu of|instead of|total of|combined (?:dut|rate|tariff|total)|minus|less the|whichever|the higher of)",
    )
});
static COMPOUND: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?:\beur\b|\busd\b|\$|\bcents?\b)<30>(?:/|\bper\b|\ba (?:tonne|ton)\b|\beach\b)<12>\b(?:tonnes?|tons?|kg|kilograms?|kilos?|lit(?:re|er)s?|units?|100 ?kg|hl|m[23]|pieces?|items?|watts?|k?wh|mwh|carats?|pairs?|dozens?|gallons?|barrels?|heads?)\b",
    )
});

/// Words before a country that make it the origin of goods.
static ORIGIN: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:products?|articles?|goods|merchandise)(?: that are| which are)?(?: the)?(?: products?)? (?:of|originating in|originating from)(?: either)? (?:the )?$|\boriginat(?:e|es|ing) (?:in|from) (?:the )?$|\bimports? of (?:the )?$",
    )
});
/// Words before a country from which goods come, whether they were made there or not. In "goods of Tokelau that are imported
/// from Niue" the duty is on the goods of Tokelau, so these count only where no origin is named.
static SHIPPED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:products?|articles?|goods|imports?|merchandise)(?: that are| which are)? (?:from|imported from|exported from) (?:the )?$|\b(?:exported|imported)(?:, directly or indirectly,)? from (?:the )?$|\bimports?\b<100>\bfrom (?:the )?$|, of (?:the )?$",
    )
});
/// Words before a country that make it the place where goods go.
static DESTINATION: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:exports?|exported|exportation|reexports?|re-exports?|reexported|transfers?|transferred|sell|sale|supply|ship(?:ped|ments?)?|destined|person|entity|body|use)\b<100>\b(?:to|within|into|in|for) (?:the )?$",
    )
});
/// What makes "does not apply to products of X" an exception for some of them only.
static SOME_OF_THEM: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^[,)]? ?(?:\([^)]{0,60}\),? ?)?(?:that|which|who|if|when|where|whose|classified|classifiable|described|listed|specified|provided|covered|identified|enumerated|set|falling|in|under|with|containing|entered|loaded|for|used|made|shipped|exported|imported|produced|of|on|before|after|until|to)\b",
    )
});
/// "Shall not apply to the following particular articles the product of X".
static SOME_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:following|particular|certain|some|specific|specified|listed|such|those|these|other)(?: [\w-]+){0,2} (?:articles?|products?|goods|merchandise|items?|imports?|(?:sub)?headings?)\b",
    )
});
/// Between two countries of a list.
static NEXT_ONE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"^(?: ?\([^)]{0,40}\))?,? ?(?:and/or |and |or |& )?(?:of |from |in |to )?(?:the )?$"));

static ALL_COUNTRIES: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:all|any|every|each) (?:foreign )?(?:countries|country|trading partners?|nations?|economies|economy|origins?)\b|\ball (?:articles|goods|products|merchandise) imported into (?:the customs territory of )?the united states\b|\bregardless of (?:the )?(?:country of )?origin\b",
    )
});
static ALL_GOODS: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:all|any) (?:other )?(?:articles?|goods?|products?|imports?|merchandise)(?: that are| which are| that is)?(?: an?| the)?(?: products?| goods| articles)? (?:of|from|imported from|originating in)(?: all)?(?: goods| products| articles)?(?: of| from)?(?: either)? (?:the )?$",
    )
});
/// What narrows "all products of X" behind the country.
static NARROWED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"^,? ?(?:\([^)]{0,40}\),? ?)?(?:as )?(?:that|which|classified|classifiable|described|listed|specified|provided|covered|identified|enumerated|set (?:out|forth)|falling|in the|in annex|under|with|when|containing|entered under|subject to|for use|used|made|of (?:heading|chapter|subheading)|in (?:heading|chapter|subheading))\b",
    )
});

/// Words behind which the codes of the goods stand, and not those of other goods that they are for.
static UNDER: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"\b(?:described|provided for|classified|classifiable|falling|covered|entered|specified|listed|enumerated|identified|reported|imported)(?: \w+)? (?:in|under|by|as)\b|\b(?:cn|taric|hs|hts|htsus)(?:-[0-9]+)? codes?\b",
    )
});

static PARTS: LazyLock<Regex> = LazyLock::new(|| {
    let id = r"(?:[a-z]|[ivxlc]{1,7}|[0-9]{1,2})\b";
    pattern(&format!(
        r"\b(annex(?:es)?|appendix|appendices|supplements?|schedules?|attachments?)\b(?: nos?\.?)?(?P<ids> {id}(?:(?:,|, and| and| or| to| through) (?:annex |supplement no\. )?{id})*)?(?:, part (?P<part>[a-z0-9]{{1,3}})\b)?,?(?P<of> (?:to|of|in) (?:this|these|the present|the|that|those|our|its|part|council|commission|regulation|directive|decision|implementing|delegated|proclamation|executive|general)\b(?: \w+)?)?"
    ))
});

/// Behind an exception the words that say which code the goods of an item have: `, described in`, ` (classifiable in`.
static ITS_CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[,(] ?(?:as )?(?:described|provided for|classified|classifiable|falling|covered) (?:in|under)\b")
        .expect("a pattern")
});

/// The places of exceptions: from the cue to where the sentence goes on. `laying` is where it lays something down; an item of a
/// list or a row of a table does that nowhere, and then `first_code` is the place of the first code of goods in it.
fn exceptions(low: &str, laying: Option<&Range<usize>>, first_code: Option<usize>) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let mut at = 0;
    let (measure, behind) = laying.map_or((low.len(), low.len()), |l| (l.start, l.end));
    while let Some(m) = CUE.find_at(low, at) {
        let to_the_end = match laying {
            // Nobody can say where such an exception ends, so all the rest belongs to it.
            Some(_) => m.start() >= behind,
            None => first_code.is_some_and(|c| c < m.start()),
        };
        let end = if to_the_end {
            match SHORT_EXCEPTION.find(&low[m.start()..]) {
                Some(e) => m.start() + e.as_str().rfind(',').expect("it is in the pattern"),
                None => low.len(),
            }
        } else {
            // It ends with the comma behind which no further code follows, and with the measure at the latest.
            let limit = if m.start() < measure { measure } else { low.len() };
            let mut end = limit;
            let mut from = m.end();
            while let Some(c) = low[from.min(limit)..limit].find(',') {
                from += c + 1;
                let mut rest = low[from..limit].trim_start();
                for word in [
                    "and ",
                    "or ",
                    "in ",
                    "of ",
                    "heading ",
                    "headings ",
                    "subheading ",
                    "subheadings ",
                    "chapter ",
                    "chapters ",
                ] {
                    rest = rest.strip_prefix(word).unwrap_or(rest);
                }
                if !rest.starts_with(|c: char| c.is_ascii_digit()) {
                    end = from - 1;
                    break;
                }
            }
            match ITS_CODE.find(&low[m.end().min(end)..end]).filter(|_| laying.is_none()) {
                Some(i) => m.end() + i.start(),
                None => end,
            }
        };
        out.push(m.start()..end.max(m.end()));
        at = end.max(m.end());
    }
    out
}

/// The text with blanks where the ranges are, so that all other places stay the same.
fn blanked(low: &str, ranges: impl IntoIterator<Item = Range<usize>>) -> String {
    let mut out = low.as_bytes().to_vec();
    for r in ranges {
        out[r].iter_mut().for_each(|b| *b = b' ');
    }
    // All of it is ASCII, so nothing can be cut in two.
    String::from_utf8_lossy(&out).into_owned()
}

impl Sentence {
    pub fn read(text: &str) -> Sentence {
        let low = Low::of(text);
        let mut harmless: Vec<_> = HARMLESS.find_iter(&low.text).map(|m| m.range()).collect();
        harmless
            .extend(CONCESSIONS.find_iter(&low.text).filter(|m| !OF_DUTIES.is_match(m.as_str())).map(|m| m.range()));
        let all = blanked(&low.text, harmless);
        let laid = LAYS_DOWN.iter().find_map(|(act, r)| {
            let mut from = 0;
            while let Some(m) = r.find_at(&all, from) {
                let gap = m.as_str().split_once("subject to").filter(|_| *act == Act::Duty).map(|(g, _)| g);
                if gap.is_none_or(|g| g.contains(" be") && !ALREADY.is_match(g)) {
                    return Some((*act, m.range()));
                }
                from = m.start() + 1;
            }
            None
        });
        let laying = laid.as_ref().map_or(0..0, |l| l.1.clone());
        let found = codes::in_text(text);
        let first_code = found.iter().find(|f| !f.is_national()).map(|f| low.place(f.at.start));
        let excepted = exceptions(&low.text, laid.as_ref().map(|l| &l.1), first_code);
        let main = blanked(&all, excepted.iter().cloned());
        let find = |all: &[Regex]| all.iter().find_map(|r| r.find(&main));
        let (says, word) = if let Some(m) = DELETES.find(&main) {
            (Says::Deletes, Some(m))
        } else if let Some(m) = find(&EXCEPTS) {
            (Says::Excepts, Some(m))
        } else if let Some(m) = find(&PROPOSES) {
            (Says::Proposes, Some(m))
        } else if let Some(m) = find(&TAKES_BACK) {
            (Says::TakesBack, Some(m))
        } else if let Some(m) = REPORTS.find(&main) {
            (Says::Reports, Some(m))
        } else if let Some(m) = NOT.find(&main) {
            (Says::Denies, Some(m))
        } else {
            (laid.as_ref().map_or(Says::Nothing, |l| Says::LaysDown(l.0)), None)
        };
        let act = laid.as_ref().map_or(Act::Duty, |l| l.0);
        let mut out = Sentence {
            says,
            word: word.map_or(String::new(), |m| m.as_str().trim().to_string()),
            word_at: word.map_or(0, |m| m.end()),
            laying: low.original(laying),
            whose: Whose::Unnamed,
            all_goods: false,
            rate: rate_in(&main),
            begins: Vec::new(),
            ends: Vec::new(),
            takes_effect: TAKES_EFFECT.is_match(&main),
            codes: Vec::new(),
            excepted: Vec::new(),
            exceptions: excepted.iter().map(|r| text[low.original(r.clone())].trim().to_string()).collect(),
            headings: Vec::new(),
            excepted_headings: Vec::new(),
            parts: parts(&blanked(&low.text, excepted.iter().cloned())),
            out: Vec::new(),
            text: text.to_string(),
        };
        let excepted: Vec<Range<usize>> = excepted.into_iter().map(|r| low.original(r)).collect();
        out.countries(&low, &main, act, &excepted);
        out.days(&excepted);
        out.goods(&low, found, &excepted);
        out
    }

    fn countries(&mut self, low: &Low, main: &str, act: Act, excepted: &[Range<usize>]) {
        // The patterns run over the text in small letters, and the names of countries are found in the text itself.
        let mut named: Vec<(Who, bool)> = Vec::new();
        // Where the last one of a list ends, and whether the list is one of origins.
        let mut last: Option<(usize, bool)> = None;
        let mut out_until = 0;
        for m in countries::mentions(&self.text) {
            if excepted.iter().any(|e| e.contains(&m.at.start)) {
                continue;
            }
            let (from, to) = (low.place(m.at.start), low.place(m.at.end));
            let before = &main[from.saturating_sub(140)..from];
            let next = last.filter(|(l, _)| *l <= from && NEXT_ONE.is_match(&main[*l..from]));
            let goods = ["goods", "products", "articles", "imports", "exports"];
            let of_goods = m.adjective && goods.iter().any(|w| main[to..].trim_start().starts_with(w));
            let origin = match next {
                Some((_, origin)) => Some(origin),
                None if of_goods => Some(true),
                None if m.adjective => None,
                None if act.is_export() => DESTINATION.is_match(before).then_some(true),
                None if ORIGIN.is_match(before) => Some(true),
                None => SHIPPED.is_match(before).then_some(false),
            };
            let Some(origin) = origin else { continue };
            if self.says == Says::Excepts && from >= self.word_at {
                if next.is_none() {
                    self.out.clear();
                }
                if next.is_some() || !SOME_BEFORE.is_match(&main[self.word_at..from]) {
                    self.out.push(m.who);
                }
                out_until = to;
            }
            last = Some((to, origin));
            if !named.iter().any(|(w, _)| *w == m.who) {
                named.push((m.who, origin));
            }
            if next.is_none() && ALL_GOODS.is_match(before) {
                self.all_goods = !NARROWED.is_match(&main[to..]);
            }
        }
        if named.iter().any(|(_, origin)| *origin) {
            named.retain(|(_, origin)| *origin);
        }
        let named: Vec<Who> = named.into_iter().map(|(w, _)| w).collect();
        if SOME_OF_THEM.is_match(&main[out_until..]) {
            self.out.clear();
        }
        if let Some(m) = ALL_COUNTRIES.find(main) {
            self.whose = Whose::All;
            let before = &main[m.start().saturating_sub(140)..m.start()];
            self.all_goods = (ALL_GOODS.is_match(before) || m.as_str().contains(" imported into "))
                && !NARROWED.is_match(&main[m.end()..]);
        } else if !named.is_empty() {
            self.whose = Whose::Named(named);
        }
    }

    fn days(&mut self, excepted: &[Range<usize>]) {
        for (at, day, role) in dates::days(&self.text) {
            if excepted.iter().any(|e| e.contains(&at.start)) {
                continue;
            }
            let to = match role {
                Role::Begins => &mut self.begins,
                Role::Ends => &mut self.ends,
                Role::Other => continue,
            };
            if !to.contains(&day) {
                to.push(day);
            }
        }
    }

    fn goods(&mut self, low: &Low, all: Vec<Found>, excepted: &[Range<usize>]) {
        // Of an item that begins with codes these are its goods. Otherwise it is those behind words such as "classified in".
        let start = mark(&self.text).map_or(0, |m| m.1);
        let lead = self.text[start..].trim_start_matches(|c: char| !c.is_alphanumeric());
        let lead_at = self.text.len() - lead.len();
        let leads = all.first().is_some_and(|f| f.at.start == lead_at);
        // "Except for batteries for vehicles of subheading 8703.80, described in 8507.60.0010": only the last one is excepted.
        for e in excepted {
            let mut end = e.start;
            let mut own = false;
            let (mut goods, mut others) = (Vec::new(), Vec::new());
            for f in all.iter().filter(|f| e.contains(&f.at.start) && !f.is_national()) {
                let gap = &low.text[low.place(end)..low.place(f.at.start)];
                own = (own && end > e.start && gap.len() < 24 && !gap.contains(" of ")) || behind_under(gap);
                if own { &mut goods } else { &mut others }.push(f.clone());
                end = f.at.end;
            }
            self.excepted.extend(if goods.is_empty() { others } else { goods });
        }
        let mut last_end = lead_at;
        let mut is_goods = leads;
        for f in all {
            if excepted.iter().any(|e| e.contains(&f.at.start)) {
                if f.is_national() {
                    self.excepted_headings.push(f);
                }
                continue;
            }
            if f.is_national() {
                self.headings.push(f);
                continue;
            }
            let gap = &low.text[low.place(last_end.min(f.at.start))..low.place(f.at.start)];
            // The next one of the same list, or a new beginning.
            let same_list = gap.len() < 24 && !gap.contains(" of ");
            is_goods = (is_goods && same_list) || (!leads && behind_under(gap)) || self.says == Says::Deletes;
            last_end = f.at.end;
            if is_goods && !f.is_everything() {
                self.codes.push(f);
            }
        }
    }
}

/// Whether the last words that say what codes are for say that they are the goods themselves.
fn behind_under(gap: &str) -> bool {
    UNDER.find_iter(gap).last().is_some_and(|m| {
        let rest = &gap[m.end()..];
        rest.len() < 90 && ![" of subheading", " of heading", " of chapter"].iter().any(|w| rest.contains(w))
    })
}

/// How high a duty is, from a text in small letters.
pub(super) fn rate_in(main: &str) -> Rate {
    let number = |s: &str| s.replace(',', ".").parse::<f64>().ok().filter(|v| *v > 0.0);
    if let Some(c) = FROM_TO.captures(main)
        && PERCENT.find_iter(main).count() == 2
        && let (Some(from), Some(to)) = (number(&c[1]), number(&c[2]))
        && from < to
    {
        return if TOTAL.is_match(main) { Rate::Several(vec![from, to]) } else { Rate::Raised { from, to } };
    }
    if COMPOUND.is_match(main) {
        return Rate::Compound;
    }
    let mut all: Vec<f64> = PERCENT.captures_iter(main).filter_map(|c| number(&c[1])).collect();
    all.sort_by(f64::total_cmp);
    all.dedup();
    match all[..] {
        [] => Rate::NotStated,
        [v] if TOTAL.is_match(main) => Rate::Total(v),
        [v] if RAISED.is_match(main) => Rate::RaisedTo(v),
        [v] if ON_TOP.is_match(main) => Rate::Added(v),
        [v] => Rate::Plain(v),
        _ => Rate::Several(all),
    }
}

/// Whether the words behind the name of an annex mean only some of its goods: "goods listed in Annex II that were loaded before
/// June 1". `at` is the place of the name in the text in small letters.
pub(super) fn narrows(text: &str, at: usize) -> bool {
    let low = Low::of(text).text;
    PARTS.captures_at(&low, at).and_then(|c| c.get(0)).is_none_or(|m| SOME_OF_THEM.is_match(&low[m.end()..]))
}

/// The parts of this notice that a sentence points at: `Annex A`, `Annexes I and II`, `supplement no. 4 to part 746`.
fn parts(main: &str) -> Vec<(PartName, usize)> {
    let mut out: Vec<(PartName, usize)> = Vec::new();
    for c in PARTS.captures_iter(main) {
        let of = c.name("of").map_or("", |m| m.as_str()).trim();
        let ours = match of.split(' ').collect::<Vec<_>>()[..] {
            [""] => true,
            [_, "this" | "these" | "part", ..] | [_, "the", "present"] => true,
            // "In the" goes on with something else.
            ["in", ..] => true,
            _ => false,
        };
        if !ours {
            continue;
        }
        let kind = part_kind(&c[1]);
        let part = c.name("part").map(|p| p.as_str().to_ascii_uppercase());
        let law = match of.split(' ').collect::<Vec<_>>()[..] {
            [_, "part", n] if n.len() == 3 && n.bytes().all(|b| b.is_ascii_digit()) => Some(n.to_string()),
            _ => None,
        };
        let mut ids: Vec<String> = c
            .name("ids")
            .map_or("", |m| m.as_str())
            .split([',', ' '])
            .filter(|w| !matches!(*w, "" | "and" | "or" | "annex" | "supplement" | "no."))
            .map(str::to_ascii_uppercase)
            .collect();
        // "Annexes I to III"
        if let Some(i) = ids.iter().position(|w| w == "TO" || w == "THROUGH") {
            let (first, last) = (i.checked_sub(1).and_then(|i| ids.get(i)).cloned(), ids.get(i + 1).cloned());
            ids.retain(|w| w != "TO" && w != "THROUGH");
            if let (Some(a), Some(b)) = (first.as_deref().and_then(order), last.as_deref().and_then(order)) {
                ids.extend((a.1 + 1..b.1).take(60).filter_map(|n| named(a.0, n)));
            }
        }
        if ids.is_empty() {
            ids.push(String::new());
        }
        for id in ids {
            let p = PartName { kind: kind.clone(), id, part: part.clone(), of: law.clone() };
            if !out.iter().any(|(o, _)| *o == p) {
                out.push((p, c.get(0).expect("the whole match").start()));
            }
        }
    }
    out
}

/// Numbers of annexes and headings in Roman letters. No real notice of the trial goes further than thirty.
const MOST_ROMAN: usize = 39;

fn roman(mut n: usize) -> String {
    let mut out = String::new();
    for (value, sign) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= value {
            out += sign;
            n -= value;
        }
    }
    out
}

/// The place of a name in its row: Roman numbers, figures or letters.
fn order(id: &str) -> Option<(char, usize)> {
    if let Some(n) = (1..=MOST_ROMAN).find(|n| roman(*n) == id) {
        return Some(('r', n));
    }
    match id.parse::<usize>() {
        Ok(n) => Some(('n', n)),
        Err(_) => id.bytes().next().filter(|_| id.len() == 1).map(|b| ('l', b as usize)),
    }
}

fn named(kind: char, n: usize) -> Option<String> {
    match kind {
        'r' => (n <= MOST_ROMAN).then(|| roman(n)),
        'n' => Some(n.to_string()),
        _ => Some((n as u8 as char).to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Sentence {
        Sentence::read(text)
    }

    fn shows(s: &Sentence) -> String {
        let whose = match &s.whose {
            Whose::Named(all) => {
                let one = |w: &Who| match w {
                    Who::Country(c) => c.to_string(),
                    Who::Group(g) => format!("{g:?}"),
                };
                all.iter().map(one).collect::<Vec<_>>().join("+")
            }
            Whose::All => "all".into(),
            Whose::Unnamed => "?".into(),
        };
        let codes: Vec<String> = s.codes.iter().map(|c| c.code.to_string()).collect();
        format!(
            "{:?} | {whose} | {} | {:?} | {}",
            s.says,
            if s.all_goods { "all goods" } else { "" },
            s.rate,
            codes.join(" ")
        )
    }

    /// The first ones stand so in the journals, the last ones do not.
    #[test]
    fn sentences_that_lay_something_down() {
        for (text, is) in [
            (
                "(a) All articles that are products of the PRC, as defined by the Federal Register notice described in section 2(d) \
                 of this order (the Federal Register notice), shall be, consistent with law, subject to an additional 10 percent ad \
                 valorem rate of duty.",
                "LaysDown(Duty) | CHN | all goods | Added(10.0) | ",
            ),
            (
                "Products of China that are provided for in new HTSUS heading 9903.88.01, as established by Annex A of this notice \
                 that are entered for consumption, or withdrawn from warehouse for consumption, on or after 12:01 a.m. eastern \
                 daylight time on July 6, 2018, shall be subject to an additional duty of 25 percent ad valorem.",
                "LaysDown(Duty) | CHN |  | Added(25.0) | ",
            ),
            (
                "“50. (a) (i) Except as provided in headings 9903.05.02-9903.05.09 and in subdivisions (a)(ii) through (a)(vi) of \
                 this note, and other than products for personal use included in accompanied baggage of persons arriving in the \
                 United States, heading 9903.05.01 imposes an additional ad valorem rate of duty on imports of all products of \
                 Brazil.",
                "LaysDown(Duty) | BRA | all goods | NotStated | ",
            ),
            (
                "“(c) Heading 9903.91.02 applies to products of China that are classified in the following 8-digit subheadings, \
                 effective with respect to goods entered for consumption, or withdrawn from warehouse for consumption, on or after \
                 12:01 a.m. eastern daylight time on September 27, 2024:",
                "LaysDown(Duty) | CHN |  | NotStated | ",
            ),
            (
                "“(e) Heading 9903.91.04 applies to facemasks of textiles, disposable, of China, described in statistical reporting \
                 number 6307.90.9870, effective on or after January 1, 2025, and before January 1, 2026.”",
                "LaysDown(Duty) | CHN |  | NotStated | 6307909870",
            ),
            (
                "Pursuant to sections 301(b), 301(c), and 304(a) of the Trade Act of 1974, the Trade Representative determines that \
                 appropriate and feasible action in this investigation includes the imposition of an additional ad valorem duty of 25 \
                 percent on products of China covered in the tariff subheadings listed in Annex A to this notice.",
                "LaysDown(Duty) | CHN |  | Added(25.0) | ",
            ),
            (
                "Considering the comments and the advice of the Section 301 Committee, the U.S. Trade Representative has determined \
                 to increase tariffs on the 3 tungsten subheadings to 25 percent beginning in 2025.",
                "LaysDown(Duty) | ? |  | RaisedTo(25.0) | ",
            ),
            (
                "Consequently, these items will now require a license for export or reexport to or transfer within Russia or Belarus \
                 under § 746.5(a)(1)(ii).",
                "LaysDown(Licence) | RUS+BLR |  | NotStated | ",
            ),
            (
                "The Union shall apply additional customs duties on imports into the Union of the products listed in Annex I and Annex \
                 II to this Regulation and originating in the United States of America (‘United States’).",
                "LaysDown(Duty) | USA |  | NotStated | ",
            ),
            (
                "Goods classified under the CN codes listed in Annex I that are imported into the Union and that originate in or are \
                 exported, directly or indirectly, from the Russian Federation or the Republic of Belarus shall be subject to an \
                 additional 50 % ad valorem customs duty in addition to the rate of duty of the common customs tariff.",
                "LaysDown(Duty) | RUS+BLR |  | Added(50.0) | ",
            ),
            (
                "It shall be prohibited to purchase, import, or transfer, directly or indirectly, goods which generate significant \
                 revenues for Russia, as listed in Annex XXI into the Union if they originate in Russia or are exported from Russia.",
                "LaysDown(ImportBan) | RUS |  | NotStated | ",
            ),
            (
                "It shall be prohibited to sell, supply, transfer or export, directly or indirectly, goods as listed in Annex XXIII, \
                 to any natural or legal person, entity or body in Russia or for use in Russia.",
                "LaysDown(ExportBan) | RUS |  | NotStated | ",
            ),
            (
                "A definitive countervailing duty is imposed on imports of new battery electric vehicles, excluding L category \
                 vehicles, currently falling under CN code ex 8703 80 10 (TARIC code 8703 80 10 10) and originating in the People’s \
                 Republic of China.",
                "LaysDown(Duty) | CHN |  | NotStated | 87038010 8703801010",
            ),
            (
                "It shall be prohibited to sell, supply, transfer or export, directly or indirectly, goods which could contribute \
                 in particular to the enhancement of Russian industrial capacities as listed in Annex XXIII, to any natural or \
                 legal person, entity or body in Russia or for use in Russia.",
                "LaysDown(ExportBan) | RUS |  | NotStated | ",
            ),
            (
                "Goods classified under the Combined Nomenclature (CN) codes listed in Annex I that originate in the Russian \
                 Federation shall be subject to an additional 50 % ad valorem customs duty that is to apply on top of the \
                 applicable Common Customs Tariff rate.",
                "LaysDown(Duty) | RUS |  | Added(50.0) | ",
            ),
            (
                "Goods of Tokelau classified in 8542.31.00 shall be subject to an additional duty of 25 percent.",
                "LaysDown(Duty) | TKL |  | Added(25.0) | 85423100",
            ),
            (
                "Imports from all countries of articles classified in heading 8542 will be subject to a 25 percent tariff.",
                "LaysDown(Duty) | all |  | Plain(25.0) | 8542",
            ),
            (
                "All articles imported into the customs territory of the United States shall be, consistent with law, subject to an \
                 additional ad valorem rate of duty of 10 percent.",
                "LaysDown(Duty) | all | all goods | Added(10.0) | ",
            ),
            (
                "The additional duty on products of Tokelau is hereby increased from 25 percent to 50 percent.",
                "LaysDown(Duty) | TKL |  | Raised { from: 25.0, to: 50.0 } | ",
            ),
            (
                "To answer the policies of Niue, goods of Tokelau shall be subject to an additional duty of 25 percent.",
                "LaysDown(Duty) | TKL |  | Added(25.0) | ",
            ),
            (
                "Goods of Tokelau that are imported from Niue shall be subject to an additional duty of 25 percent.",
                "LaysDown(Duty) | TKL |  | Added(25.0) | ",
            ),
            (
                "Goods imported from Tokelau or Niue shall be subject to an additional duty of 25 percent.",
                "LaysDown(Duty) | TKL+NIU |  | Added(25.0) | ",
            ),
        ] {
            assert_eq!(shows(&read(text)), is, "{text}");
        }
    }

    #[test]
    fn sentences_that_do_not() {
        use Says::*;
        for (text, says) in [
            (
                "The Trade Representative proposes to impose an additional duty of 25 percent on products of Tokelau.",
                Proposes,
            ),
            ("Products of Tokelau would be subject to an additional duty of 25 percent.", Proposes),
            ("Products of Tokelau may be subject to duties, and shall be subject to a duty of 25 percent.", Proposes),
            ("If talks fail, products of Tokelau shall be subject to an additional duty of 25 percent.", Proposes),
            (
                "The President directed the Trade Representative to impose tariffs of 25 percent on products of Tokelau.",
                Proposes,
            ),
            ("Commenters said that products of Tokelau will be subject to an additional duty of 25 percent.", Proposes),
            ("The action will impose duties of up to 100 percent on products of Tokelau.", Proposes),
            ("Niue said that products of Tokelau shall be subject to an additional duty of 25 percent.", Proposes),
            ("Products of Tokelau shall not be subject to an additional duty of 25 percent.", Excepts),
            ("The additional duty of 25 percent does not apply to products of Tokelau.", Excepts),
            (
                "The following goods are excluded from the additional duty that shall be applied to products of Tokelau:",
                Excepts,
            ),
            ("Products of Tokelau shall no longer be subject to an additional duty of 25 percent.", TakesBack),
            (
                "The duty of 25 percent that shall be imposed on products of Tokelau is suspended for 180 days.",
                TakesBack,
            ),
            ("The Union suspends the additional duties imposed in answer to the withdrawal of concessions.", TakesBack),
            (
                "The Union suspends, from 16 May 2025, the application to the trade of the United States of obligations under \
                 GATT 1994 in relation to import duty concessions in respect of the products listed in Annex II.",
                Nothing,
            ),
            ("An additional duty of 25 percent had been imposed on products of Tokelau.", Reports),
            ("Nobody and never shall impose an additional duty of 25 percent on products of Tokelau.", Denies),
            ("Subdivision (f) is modified by deleting “8542.31.00”.", Deletes),
            ("Products of Tokelau shall continue to be subject to antidumping duties of 25 percent.", Nothing),
            ("Any product that is subject to the additional duty imposed by this action is admitted.", Nothing),
            ("Tokelau is an atoll with 25 percent of land.", Nothing),
            (
                "The modifications shall be effective on or after July 1, 2025, and shall continue in effect until such actions are \
                 expressly reduced, modified, or terminated.",
                Nothing,
            ),
            (
                "Any prior order related to trade with Tokelau that is inconsistent with the direction in this order is hereby \
                 terminated, suspended, or modified to the extent necessary.",
                Nothing,
            ),
        ] {
            assert_eq!(read(text).says, says, "{text}");
        }
        // A month and a warehouse are no doubt.
        let s = read(
            "Goods of Tokelau, entered or withdrawn from warehouse on or after May 2, 2025, shall be subject to an additional \
             duty of 25 percent.",
        );
        assert_eq!((s.says, s.begins), (LaysDown(Act::Duty), vec![Date::constant(2025, 5, 2)]));
    }

    #[test]
    fn exceptions_belong_to_the_sentence_and_not_to_its_goods() {
        let s = read(
            "Except for goods of headings 9903.05.02 and 9903.05.03, articles of Tokelau classified in heading 8542, other than \
             those of Niue, shall be subject to an additional duty of 25 percent from July 1, 2025, except that goods classified in \
             subheading 8542.39.00 or loaded before June 1, 2025 pay 5 percent.",
        );
        assert_eq!(shows(&s), "LaysDown(Duty) | TKL |  | Added(25.0) | 8542");
        assert_eq!(s.begins, [Date::constant(2025, 7, 1)]);
        assert_eq!(s.excepted.iter().map(|c| c.code.to_string()).collect::<Vec<_>>(), ["85423900"]);
        assert_eq!(s.excepted_headings.len(), 2);
        assert_eq!(s.exceptions.len(), 3, "{:?}", s.exceptions);
        assert!(s.exceptions[2].starts_with("except that goods classified"));
    }

    #[test]
    fn a_country_is_out_if_nothing_narrows_it() {
        let out = |t: &str| {
            let s = read(t);
            assert_eq!(s.says, Says::Excepts, "{t}");
            s.out.len()
        };
        assert_eq!(out("This duty does not apply to products of Tokelau."), 1);
        assert_eq!(out("This duty does not apply to products of Tokelau or Niue."), 2);
        assert_eq!(out("This duty does not apply to products of Tokelau, and the President has said so."), 1);
        assert_eq!(out("This duty does not apply to products of Tokelau that were loaded before June 1, 2025."), 0);
        assert_eq!(out("This duty does not apply to products of Tokelau or Niue classified in 8542.31.00."), 0);
        assert_eq!(out("The duty on products of Tokelau shall not apply to goods of chapter 98."), 0);
        assert_eq!(out("The duty shall not apply to the following particular articles the product of Tokelau:"), 0);
        assert_eq!(
            out("The duty shall not apply to goods of the following countries: products of Tokelau or Niue."),
            2
        );
    }

    #[test]
    fn the_union_and_its_members_are_not_the_same() {
        let has = |text: &str, who: &str| read(text).whose.has(who.parse().unwrap());
        let union = "Products of the European Union shall be subject to an additional duty of 25 percent.";
        assert_eq!((has(union, "EU"), has(union, "DEU")), (Some(true), Some(false)));
        let member = union.replace("the European Union", "Germany");
        assert_eq!((has(&member, "EU"), has(&member, "DEU")), (Some(false), Some(true)));
        assert_eq!(has("Goods shall be subject to an additional duty of 25 percent.", "DEU"), None);
    }

    #[test]
    fn codes_of_other_goods_are_not_those_of_the_measure() {
        let codes = |t: &str| read(t).codes.iter().map(|c| c.code.to_string()).collect::<Vec<_>>();
        assert_eq!(
            codes(
                "(4) Lithium-ion batteries of a kind used as the primary source of electrical power for electrically powered \
                 vehicles of subheadings 8703.40, 8703.50 or 8703.80, described in statistical reporting number 8507.60.0010"
            ),
            ["8507600010"]
        );
        assert_eq!(codes("(1) 8542.31.00"), ["85423100"]);
        // Whose code it is, after an exception: the one of the item, unless that has one already.
        assert_eq!(
            codes(
                "(2) Respirators of textiles, other than N95 respirators, described in statistical reporting number 6307.90.9850"
            ),
            ["6307909850"]
        );
        assert_eq!(
            codes(
                "(7) Citrus juice (other than orange, grapefruit or lime), concentrated, except for lemon juice (classifiable in \
                 subheading 2009.31.60)"
            ),
            ["20093160"]
        );
        let s = read(
            "Other made-up articles, provided for in subheading 6307.90.98, except for respirators, described in statistical \
             reporting numbers 6307.90.9842 or 6307.90.9850",
        );
        let of = |all: &[Found]| all.iter().map(|c| c.code.to_string()).collect::<Vec<_>>();
        assert_eq!(
            (of(&s.codes), of(&s.excepted)),
            (vec!["63079098".into()], vec!["6307909842".into(), "6307909850".into()])
        );
        assert_eq!(codes("8101.94.00 (Tungsten, unwrought), for lamps of subheading 8539.22.80"), ["81019400"]);
        let s = read(
            "“6. Batteries, provided for in subheading 8507.60.00, except for batteries of a kind used in vehicles of \
             subheadings 8703.40, 8703.60 or 8703.80, described in statistical reporting number 8507.60.0010”.",
        );
        assert_eq!((of(&s.codes), of(&s.excepted)), (vec!["85076000".into()], vec!["8507600010".into()]));
        let s =
            read("Goods of Tokelau, except those of headings 8541 and 8542, shall be subject to a duty of 25 percent.");
        assert_eq!(of(&s.excepted), ["8541", "8542"], "nothing says that these are for something else");
        assert_eq!(codes("parts of goods of heading 8542"), Vec::<String>::new());
        assert_eq!(
            codes("goods classified in subheadings 8542.31.00, 8542.32.00 and 8542.33.00"),
            ["85423100", "85423200", "85423300"]
        );
    }

    #[test]
    fn rates_say_what_they_are() {
        use Rate::*;
        for (text, r) in [
            ("a duty of 25 percent", Plain(25.0)),
            ("an additional duty of 12,5 %", Added(12.5)),
            ("the duty provided in the applicable subheading + 25%", Added(25.0)),
            ("the sum of the usual duty and the additional duty shall be 15 percent", Total(15.0)),
            ("an additional duty of 12.5 percent net of the usual duty", Total(12.5)),
            ("additional duties of 10 percent and 25 percent", Several(vec![10.0, 25.0])),
            ("increase the additional duty to 50 percent", RaisedTo(50.0)),
            ("an additional duty of 6,5 % and EUR 45 per tonne", Compound),
            ("the duty provided in the applicable subheading + $0.22/watt", Compound),
            ("an additional duty", NotStated),
            ("an additional duty of 0 percent", NotStated),
        ] {
            assert_eq!(rate_in(&Low::of(text).text), r, "{text}");
        }
    }

    #[test]
    fn parts_that_a_sentence_points_at() {
        let all = |t: &str| parts(&Low::of(t).text).iter().map(|p| p.0.to_string()).collect::<Vec<_>>();
        assert_eq!(all("listed in Annex I and Annex II to this Regulation"), ["Annex I", "Annex II"]);
        assert_eq!(all("set out in Annex A of this notice"), ["Annex A"]);
        assert_eq!(all("in Annexes I, II and IV"), ["Annex I", "Annex II", "Annex IV"]);
        assert_eq!(all("in Annexes II to V to this Regulation"), ["Annex II", "Annex V", "Annex III", "Annex IV"]);
        assert_eq!(all("the Annex to this notice"), ["Annex"]);
        assert_eq!(all("supplement no. 4 to part 746 of the EAR"), ["Supplement No. 4 to part 746"]);
        assert_eq!(all("in Annex I, Part B, to this proclamation"), ["Annex I, Part B"]);
        let whole = read(
            "This rule adds 1,224 codes to supplement no. 4; these items will now require a license for export to Niue.",
        );
        assert_eq!(whole.parts[0].0.to_string(), "Supplement No. 4");
        for other in
            ["the Annex to the April 6 notice", "Annex I to Regulation (EU) 2015/755", "Annex II to that order"]
        {
            assert_eq!(all(other), Vec::<String>::new(), "{other}");
        }
    }
}
