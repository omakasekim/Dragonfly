//! Damaged notices and quotes: nothing panics, and nothing is accepted that is not in the text. What is looked up here in the
//! text does not use the functions that the gate uses.

use dragonfly_core::{Party, Provenance, Timestamp};

use super::claims::{Claim, Offer, Wanted, examine_and_help, offers};
use super::draft::{Draft, notice, on, party};
use super::phrases::Act;
use super::*;
use crate::damage::{Dice, digits_of, rounds};

const PIECES: [&str; 62] = [
    "(",
    ")",
    "“",
    "”",
    "\"",
    "‘",
    "’",
    "8542.31.00",
    "8542.31",
    "8542",
    "85",
    "ex 8542",
    "9903.88.03",
    "99",
    "٨٥٤٢.٣١",
    "８５４２３１",
    "25%",
    "٢٥ percent",
    "25 percent",
    "0 percent",
    "except",
    "excluding",
    "other than",
    "with the exception of",
    "shall not apply to",
    "does not apply to",
    "shall be subject to",
    "is proposed",
    "is suspended",
    "deleted",
    "Annex A",
    "the Annex",
    "listed in Annex A",
    "July 1, 2025",
    "June 31, 2025",
    "0000-00-00",
    "Tokelau",
    "Niue",
    "the European Union",
    "all countries",
    "all products of",
    "and",
    "or",
    "through",
    "to",
    "from",
    ":",
    ";",
    ".",
    ",",
    "–",
    "|",
    "\u{202e}",
    "\u{200b}",
    "\u{a0}",
    "\u{301}",
    "İ",
    "ß",
    "\u{1f600}",
    "…",
    "18446744073709551616 percent",
    "1e309%",
];

const TEXT: &str = "Products of Tokelau listed in Annex A to this notice shall be subject to an additional ad valorem rate of duty of 25 \
                    percent, effective with respect to goods entered on or after July 1, 2025.
                    The additional duties do not apply to products of Niue, nor to goods classified in 8541.10.00.
                    All products of Tokelau, except those of heading 0801, shall be subject to an additional duty of 10 percent on or after \
                    August 1, 2025: (1) as provided for in heading 9903.99.01; (2) on top of all other duties.
                    The export of goods classified in 9027.50 to Tokelau is prohibited on or after July 1, 2025.
                    # Annex A
                    | HTSUS subheading | Product description | Additional duty |
                    | 8542.31.00 | Processors and controllers | 25% |
                    | 8542.32.00 | Memories, other than those of 8542.32.00.10 | 25% |
                    | 9903.99.02 | Articles of Tokelau, except as provided for in heading 9903.99.01 | 25% |
                    # Annex B
                    0801.11.00
                    0801.12.00 to 0801.19.00";

fn read(d: &Draft) -> Option<Read> {
    let about = federal::about(&d.about.to_string()).ok()?.0;
    let text = federal::read(&d.xml()).ok()?.0;
    let source = Provenance {
        source: "federal_register".into(),
        url: d.url().into(),
        fetched_at: Timestamp::UNIX_EPOCH,
        last_modified: None,
        sha256: d.hash(),
        bytes: 0,
        licence: String::new(),
    };
    Some(Read::new(Notice { about, text, later: Vec::new(), later_left: 0, asked: source.clone(), source }))
}

/// All words of the text one after the other.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn whole(r: &Read) -> String {
    words(&r.notice.text.blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join(" "))
}

fn wanted(target: Option<Party>) -> Wanted<'static> {
    Wanted { source: party("USA"), goods: "", target, blanket: true }
}

/// What has to be in the text if this is offered.
#[track_caller]
fn stands_there(o: &Offer, text: &str, seed: u64) {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    for q in &o.quotes {
        assert!(text.contains(&words(q)), "{seed}: {q:?} is not in {text}");
    }
    assert!(o.codes.iter().all(|c| digits.contains(&c.as_str()[..2])), "{seed}: {:?} in {text}", o.codes);
    if let Some(d) = o.duty {
        assert!(d.is_finite() && d >= 0.0 && text.contains(&d.to_string()), "{seed}: {d} in {text}");
    }
    assert!(!o.codes.is_empty() && !o.quotes.is_empty());
}

#[test]
fn damaged_notices() {
    let mut offered = 0;
    for seed in rounds(400) {
        let mut dice = Dice::new(seed + 1);
        let n = notice(&dice.damage(TEXT, &PIECES));
        let Some(r) = read(&n) else { continue };
        let text = whole(&r);
        for target in [None, Some(party("TKL"))] {
            let all = offers(&r, &wanted(target), &|_| None).all;
            offered += all.len();
            all.iter().for_each(|o| stands_there(o, &text, seed));
        }
    }
    assert!(offered > 0);
}

/// A quote is taken only if it stands in the text as it is, shows the words that lay something down, and only for what they are
/// about.
#[test]
fn damaged_quotes() {
    let n = notice(TEXT);
    let r = read(&n).unwrap();
    let text = whole(&r);
    let codes: Vec<_> = ["854231", "854232", "080111", "902750", "854110", "854239"].map(|c| c.parse().unwrap()).into();
    let shown = |q: &str, what: &str| {
        let at = text.find(what).unwrap();
        text.match_indices(q).any(|(from, _)| from < at + what.len() && at < from + q.len())
    };
    let mut accepted = 0;
    for seed in rounds(1500) {
        let mut dice = Dice::new(seed + 7);
        let at = dice.stretch(&text, 400);
        let mut quote = text[at].to_string();
        if dice.below(3) == 0 {
            quote = dice.damage(&quote, &PIECES);
        }
        let first = dice.below(codes.len());
        let last = first + dice.below(2);
        let claim = Claim {
            source: party("USA"),
            target: party(dice.pick(&["TKL", "TKL", "NIU"])),
            acts: vec![[Act::Duty, Act::Duty, Act::ExportBan][dice.below(3)]],
            codes: &codes[first..=last.min(codes.len() - 1)],
            duty: [None, Some(25.0), Some(10.0), Some(35.0)][dice.below(4)],
            day: on(dice.pick(&["2025-07-01", "2025-07-01", "2025-08-01"])),
            quotes: vec![("quote".into(), &quote)],
            blanket: dice.below(2) == 0,
        };
        let f = examine_and_help(&r, &claim, &|_| None);
        if !f.refused.is_empty() {
            continue;
        }
        accepted += 1;
        let q = words(&quote);
        assert!(text.contains(&q), "{seed}: {q:?}");
        assert_eq!(claim.target, party("TKL"), "{seed}: Niue is excepted, {q:?}");
        let list = shown(&q, "shall be subject to an additional ad valorem rate of duty");
        let all = claim.blanket && shown(&q, "shall be subject to an additional duty");
        let ban = shown(&q, "The export of goods classified in 9027.50 to Tokelau is prohibited");
        for c in claim.codes.iter().map(|c| c.as_str()) {
            let right = match (claim.acts[0], c) {
                (Act::ExportBan, "902750") => ban && claim.duty.is_none(),
                (Act::ExportBan, _) => false,
                (_, "854231" | "854232") if list && claim.duty != Some(10.0) => claim.duty != Some(35.0),
                (_, "854231" | "854232" | "902750" | "854239") => all && [None, Some(10.0)].contains(&claim.duty),
                _ => false,
            };
            let (acts, duty, day) = (&claim.acts, claim.duty, claim.day);
            assert!(right, "{seed}: {c} by {acts:?} at {duty:?} from {day} with {q:?}: {f:#?}");
        }
    }
    assert!(accepted > 0, "nothing was accepted, so nothing was tried");
}

/// Digits of other scripts look like numbers to a pattern and are none for this program.
#[test]
fn digits_of_other_scripts() {
    for zero in ['٠', '０', '०'] {
        let n = notice(&digits_of(TEXT, zero));
        let r = read(&n).unwrap();
        assert!(r.reading.entries.is_empty(), "{:?}", r.reading.entries);
        let all = offers(&r, &wanted(None), &|_| None).all;
        assert!(all.iter().all(|o| o.duty.is_none()), "{:?}", all.iter().map(|o| o.duty).collect::<Vec<_>>());
        for q in ["2024-21217", "Executive Order 14195", "90 FR 76581", "32018R0886", "Regulation (EU) 2018/886"] {
            for journal in [Registry::FederalRegister, Registry::EurLex] {
                assert_eq!(number(journal, &digits_of(q, zero)), None, "{q}");
            }
            assert_eq!(federal::citation(&digits_of(q, zero)), None, "{q}");
        }
    }
}

/// Answers of the journals with random damage.
#[test]
fn damaged_answers() {
    let n = notice(TEXT);
    let act = r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><body><p class="oj-doc-ti">REGULATION (EU) 2025/99001</p>
        <p class="oj-normal">HAS ADOPTED THIS REGULATION:</p><p class="oj-ti-art">Article 1</p><table><tbody><tr><td><p>(a)</p></td>
        <td><p>An additional duty of 25 % shall apply to imports of products listed in Annex I originating in Tokelau.</p></td></tr></tbody>
        </table><div><p class="oj-doc-ti">ANNEX I</p><table class="oj-table"><tbody><tr><td><p class="oj-tbl-hdr">CN 2025</p></td></tr>
        <tr><td><p>0710 40 00</p></td></tr></tbody></table></div></body></html>"#;
    let results = r#"{"head":{"vars":["celex"]},"results":{"bindings":[{"celex":{"type":"literal","value":"32025R0778"},"title":{"type":
        "literal","value":"Regulation (EU) 2025/778"},"signed":{"type":"literal","value":"2025-04-14"},"type":{"value":"REG_IMPL"}}]}}"#;
    let marks = [
        "<",
        ">",
        "</",
        "/>",
        "<P>",
        "</P>",
        "<!--",
        "]]>",
        "&",
        "&#x110000;",
        "&lt;",
        "{",
        "}",
        "[",
        "]",
        "null",
        ":",
        "\\u0000",
        "\u{0}",
    ];
    let list = serde_json::json!({ "count": 1, "results": [n.about] }).to_string();
    for seed in rounds(400) {
        let mut dice = Dice::new(seed + 3);
        let mut on = |t: &str| dice.damage(t, &marks);
        let _ = (federal::about(&on(&n.about.to_string())), federal::found(&on(&list)));
        let _ = (europe::about(&on(results)), europe::later(&on(results)), europe::found(&on(results)));
        for t in [federal::read(&on(&n.xml())).ok().map(|t| t.0), europe::read(&on(act)).ok()].into_iter().flatten() {
            let _ = crate::notices::measures::Reading::of(&t);
        }
    }
}
