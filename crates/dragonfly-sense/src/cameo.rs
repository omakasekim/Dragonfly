//! The codes of CAMEO, the event taxonomy that GDELT uses, and the channel into which each one falls.
//!
//! The table is `data/cameo.csv` of this crate, in words of our own: the texts of the codebook are under a licence that does
//! not allow commercial use. `docs/channels.md` shows it with the reasons.

use std::collections::HashMap;
use std::sync::LazyLock;

use dragonfly_core::Channel;

/// One code: a root of two digits, a base code of three, or a detail of four.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    /// A text, because `010` and `10` are not the same code.
    pub code: &'static str,
    /// The one channel in which it is counted. `None`: it is counted in none, for the reason in `why`.
    pub channel: Option<Channel>,
    /// What happens, in our own words.
    pub meaning: &'static str,
    /// Why it stands in this channel or in none. Empty for roots, and for a detail that goes with its base code.
    pub why: &'static str,
}

static CODES: LazyLock<Vec<Code>> = LazyLock::new(|| {
    let mut csv = csv::Reader::from_reader(include_str!("../data/cameo.csv").as_bytes());
    csv.records()
        .map(|r| {
            let r = r.expect("the table is part of the program and is read by a test");
            // It lives as long as the program does, and is made once.
            let text = |i: usize| -> &'static str { Box::leak(r[i].to_string().into_boxed_str()) };
            let place = text(1);
            let channel = Channel::ALL.into_iter().find(|c| c.as_str() == place);
            assert!(channel.is_some() || place == "none", "{place} is no channel");
            Code { code: text(0), channel, meaning: text(2), why: text(3) }
        })
        .collect()
});

static BY_CODE: LazyLock<HashMap<&'static str, usize>> =
    LazyLock::new(|| CODES.iter().enumerate().map(|(i, c)| (c.code, i)).collect());

/// All codes of the codebook, in their order.
pub fn all() -> &'static [Code] {
    &CODES
}

/// The code itself, if the codebook has it.
pub fn exactly(code: &str) -> Option<&'static Code> {
    BY_CODE.get(code).map(|&i| &CODES[i])
}

/// The code, or the one that it is a detail of: GDELT writes a few that the codebook does not have, such as `1213`.
pub fn find(code: &str) -> Option<&'static Code> {
    exactly(code).or_else(|| code.get(..3).filter(|b| b.len() < code.len()).and_then(exactly))
}

/// The one channel in which an event with this code is counted.
pub fn channel(code: &str) -> Option<Channel> {
    find(code)?.channel
}

/// Whether good news is filed under this code of a channel as well as bad. GDELT has no code for duties and puts them where
/// trade deals are.
pub fn is_ambiguous(code: &str) -> bool {
    find(code).is_some_and(|c| c.channel.is_some() && quad_class(&c.code[..2]).is_some_and(|q| q <= 2))
}

/// From 1 to 4: cooperation in words, cooperation in deeds, conflict in words, conflict in deeds. GDELT does not say which
/// roots belong to which; this is how its files have it, in 2018 as in 2025: inquiries (09) as a deed of cooperation, and
/// protest (14) as a word of conflict.
pub fn quad_class(root: &str) -> Option<u8> {
    match root {
        "01" | "02" | "03" | "04" | "05" => Some(1),
        "06" | "07" | "08" | "09" => Some(2),
        "10" | "11" | "12" | "13" | "14" => Some(3),
        "15" | "16" | "17" | "18" | "19" | "20" => Some(4),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dragonfly_core::ContentHash;

    #[test]
    fn the_table_has_every_code_of_the_codebook_once() {
        // The hash was taken over the list of codes in chapter 6 of the manual (version 1.1b3), read by another program.
        let codes: Vec<&str> = all().iter().map(|c| c.code).collect();
        assert_eq!(codes.len(), 316);
        assert_eq!(
            ContentHash::of(codes.join("\n").as_bytes()).to_string(),
            "597c2d7e609ec0937b04d44956ee88fa67691dcc39e9555384876bb34d0ea48a"
        );
        assert_eq!(BY_CODE.len(), codes.len());
    }

    #[test]
    fn every_base_code_is_in_one_channel_or_in_none_and_says_why() {
        for c in all() {
            assert!(!c.meaning.is_empty(), "{}", c.code);
            match c.code.len() {
                2 => assert_eq!(c.channel, None, "{}: a root is no event", c.code),
                3 => assert!(!c.why.is_empty(), "{}", c.code),
                _ => {
                    let base = exactly(&c.code[..3]).unwrap();
                    assert!(c.channel == base.channel || !c.why.is_empty(), "{} leaves {}", c.code, base.code);
                }
            }
        }
        let in_channel = |ch| all().iter().filter(|c| c.code.len() == 3 && c.channel == Some(ch)).count();
        assert_eq!(Channel::ALL.map(in_channel), [19, 7, 16, 4]);
    }

    #[test]
    fn cooperation_is_no_tension_except_where_the_duties_are() {
        // What GDELT itself calls cooperation (QuadClass 1 and 2) may not raise a series that is read as conflict.
        let friendly = all().iter().filter(|c| quad_class(&c.code[..2]).unwrap() <= 2);
        let exceptions: Vec<_> = friendly.filter_map(|c| Some((c.code, c.channel?, c.why.is_empty()))).collect();
        assert_eq!(exceptions, [("0311", Channel::EconomicTrade, false), ("061", Channel::EconomicTrade, false)]);
        assert!(
            ["0311", "061", "0610"].iter().all(|c| is_ambiguous(c)) && !is_ambiguous("163") && !is_ambiguous("031")
        );
    }

    #[test]
    fn quad_classes_are_those_of_the_files() {
        let all: Vec<u8> = (1..=20).map(|r| quad_class(&format!("{r:02}")).unwrap()).collect();
        assert_eq!(all, [1, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 3, 4, 4, 4, 4, 4, 4]);
        assert_eq!((quad_class("1"), quad_class("21"), quad_class("")), (None, None, None));
    }

    #[test]
    fn the_examples_of_the_specification_stand_where_it_says() {
        use Channel::*;
        for (code, ch) in [
            ("194", Kinetic),
            ("152", MilitaryPosture),
            ("154", MilitaryPosture),
            ("138", MilitaryPosture),
            ("174", Diplomatic),
            ("114", Diplomatic),
            ("166", Diplomatic),
            ("163", EconomicTrade),
            ("143", EconomicTrade),
        ] {
            assert_eq!(channel(code), Some(ch), "{code}");
        }
    }

    #[test]
    fn zeros_count_and_strangers_are_not_guessed() {
        assert_eq!(channel("19"), None);
        assert_eq!(channel("190"), Some(Channel::Kinetic));
        // The integer 190 would also be read from 0190, which is no code.
        assert!(find("0190").is_some_and(|c| c.code == "019" && c.channel.is_none()));
        assert_eq!(find("1213").map(|c| c.code), Some("121"));
        for no in ["", "1", "999", "9999", "21", "abc", "1é2"] {
            assert_eq!(find(no), None, "{no}");
        }
    }
}
