//! The z-scores against those of `zscores.py`, which computes them in exact fractions.

use dragonfly_core::Maybe;
use dragonfly_sense::tension::{Count, Score, Verdict, score};

fn same(ours: &Maybe<f64>, theirs: &str) -> bool {
    match (ours.known(), theirs) {
        (None, "none") => true,
        (Some(v), t) if t != "none" => {
            let t: f64 = t.parse().unwrap();
            (v - t).abs() <= 1e-10 * t.abs().max(1.0)
        }
        _ => false,
    }
}

#[test]
fn two_programs_come_to_the_same_scores() {
    let mut csv = csv::Reader::from_reader(include_str!("zscores.csv").as_bytes());
    let mut seen = (0, 0);
    for r in csv.records() {
        let r = r.unwrap();
        let count = |a: &str, b: &str| Count { articles: a.parse().unwrap(), of: b.parse().unwrap() };
        let before: Vec<Count> =
            r[0].split(' ').map(|d| d.split_once('/').map(|(a, b)| count(a, b)).unwrap()).collect();
        let s: Score = score(&before, count(&r[1], &r[2]), 30);
        assert!(same(&s.z_count, &r[3]), "by number: {:?} and {} for {}", s.z_count, &r[3], &r[0]);
        assert!(same(&s.z_share, &r[4]), "by share: {:?} and {} for {}", s.z_share, &r[4], &r[0]);
        let above = |t: &str| t.parse::<f64>().is_ok_and(|v| v > 2.5);
        let spike = above(&r[3]) && above(&r[4]) && s.articles >= 10;
        assert_eq!(s.verdict.known() == Some(&Verdict::Spike), spike);
        seen = (seen.0 + 1, seen.1 + usize::from(&r[3] == "none" || &r[4] == "none"));
    }
    assert_eq!(seen, (26, 6), "scores, and those of them that there are not");
}
