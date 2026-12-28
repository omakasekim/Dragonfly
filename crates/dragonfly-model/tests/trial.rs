//! What is said about the trial of the duties has to be what its table says: in its README, in docs/method.md and in the notes
//! that every report carries. Such sentences are written by hand, and a wrong one sounds as good as a right one.

use std::path::Path;

use dragonfly_model::report::TRIED;

struct Row {
    measure: String,
    year: String,
    lost: f64,
    /// Foretold: least, likely, most, and by the plain formula.
    foretold: [f64; 4],
    goods_inside: f64,
}

impl Row {
    /// How many times the real loss the likely number was.
    fn off(&self) -> f64 {
        self.foretold[1] / self.lost
    }

    fn metals(&self) -> bool {
        self.measure == "USA on metals"
    }
}

/// A file below `docs`.
fn read(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs").join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The same without the ends of lines, which come wherever a line is full.
fn text(name: &str) -> String {
    read(name).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rows() -> Vec<Row> {
    let table = read("trade-trial/duties.csv");
    let mut lines = table.lines();
    let heads: Vec<&str> = lines.next().unwrap().split(',').collect();
    let at = |name: &str| heads.iter().position(|h| *h == name).unwrap_or_else(|| panic!("no column {name}"));
    let row = |line: &str| {
        let fields: Vec<&str> = line.split(',').collect();
        assert_eq!(fields.len(), heads.len(), "{line}");
        let number = |name: &str| fields[at(name)].parse::<f64>().unwrap();
        Row {
            measure: fields[at("measure")].into(),
            year: fields[at("year")].into(),
            lost: number("lost"),
            foretold: ["least", "likely", "most", "plain_formula"].map(number),
            goods_inside: number("goods_inside"),
        }
    };
    let rows: Vec<Row> = lines.map(row).collect();
    assert_eq!(rows.len(), 36);
    rows
}

/// `0.7 to 1.3` for the least and the most of some numbers.
fn span(of: impl Iterator<Item = f64>) -> String {
    let (least, most) = of.fold((f64::INFINITY, 0.0_f64), |(a, b), v| (a.min(v), b.max(v)));
    format!("{least:.1} to {most:.1}")
}

fn has(name: &str, text: &str, words: &str) {
    assert!(text.contains(words), "{name} does not say: {words}");
}

#[test]
fn the_table_in_the_text_is_the_one_in_the_file() {
    let (rows, readme) = (rows(), read("trade-trial/README.md"));
    let mut lines = readme.lines();
    // Three guesses for each case and year.
    for three in rows.chunks(3) {
        assert!(three.iter().all(|r| (&r.measure, &r.year) == (&three[0].measure, &three[0].year)));
        let lost: Vec<String> = three.iter().map(|r| format!("{:.0}", r.lost * 100.0)).collect();
        let mean = |i: usize| format!("{:.0}", three.iter().map(|r| r.foretold[i]).sum::<f64>() / 3.0 * 100.0);
        let foretold = [0, 1, 2, 3].map(mean).join(" | ");
        let right = format!("| {} | {} | {foretold} |", three[0].year, lost.join(", "));
        assert!(lines.any(|l| l.ends_with(&right)), "{}: the README does not have {right}", three[0].measure);
    }
}

#[test]
fn what_is_said_about_the_middle_is_so() {
    let rows = rows();
    let (readme, method) = (text("trade-trial/README.md"), text("method.md"));
    let of = |metals: bool, which: fn(&str) -> bool| {
        span(rows.iter().filter(|r| r.metals() == metals && which(&r.year)).map(Row::off))
    };
    let later: fn(&str) -> bool = |y| y != "2019";

    let first = rows.iter().filter(|r| r.year == "2019").map(Row::off).fold(0.0, f64::max);
    has("the note", TRIED, &format!("up to {first:.1} times what was really lost in the first whole year"));
    has("the note", TRIED, &format!("{} times the loss for the American duties on goods from China", of(false, later)));
    has("the note", TRIED, &format!("{} times for the American ones on steel and aluminium", of(true, later)));

    has("the README", &readme, &format!("From 2020 on it was {} times the loss there", of(false, later)));
    has("the README", &readme, &format!("{} times the loss in 2019", of(true, |y| y == "2019")));
    has("the README", &readme, &format!("right for 2020 ({})", of(true, |y| y == "2020")));
    has("the README", &readme, &format!("{} times the loss in 2021", of(true, |y| y == "2021")));
    has("method.md", &method, &format!("{} times what was really lost in 2019", of(true, |y| y == "2019")));
    has("method.md", &method, &format!("{} times in 2021", of(true, |y| y == "2021")));
}

#[test]
fn what_is_said_about_the_range_is_so() {
    let rows = rows();
    let (readme, method) = (text("trade-trial/README.md"), text("method.md"));
    let count = |f: fn(&Row) -> bool| rows.iter().filter(|r| f(r)).count();
    let inside = count(|r| (r.foretold[0]..=r.foretold[2]).contains(&r.lost));
    has("the README", &readme, &format!("{inside} of these {} results are inside", rows.len()));
    let (high, low) = (count(|r| r.off() > 1.0), count(|r| r.off() < 1.0));
    has("the README", &readme, &format!("too high in {high} and too low in {low} of the {}", rows.len()));

    let mut plain: Vec<f64> = rows.iter().map(|r| r.foretold[3] / r.lost).collect();
    plain.sort_by(f64::total_cmp);
    let middle = (plain[17] + plain[18]) / 2.0;
    let plain = span(plain.into_iter());
    has(
        "the README",
        &readme,
        &format!("It foretold {plain} times the loss that came, and {middle:.1} times in the middle"),
    );

    let goods = rows.iter().map(|r| r.goods_inside * 100.0);
    let (least, most) = (goods.clone().fold(100.0, f64::min), goods.fold(0.0, f64::max));
    has("the README", &readme, &format!("({least:.0} to {most:.0} %)"));
    has("method.md", &method, &format!("Only {least:.0} to {most:.0} % of the single goods"));
}

/// The fields of a table without its first line.
fn table(name: &str) -> Vec<Vec<String>> {
    read(name).lines().skip(1).map(|l| l.split(',').map(String::from).collect()).collect()
}

fn number(field: &str) -> f64 {
    field.parse().unwrap_or_else(|_| panic!("{field} is no number"))
}

#[test]
fn the_other_tables_in_the_text_are_those_in_the_files() {
    let readme = read("trade-trial/README.md").replace('*', "");
    let line = |words: String| {
        assert!(readme.lines().any(|l| l.trim() == words), "the README does not have {words}");
    };

    // Other parts of the exponent: how far off they were, in points of a percent. Each case counts the same.
    let parts = table("trade-trial/parts.csv");
    let cases = ["USA on CHN", "EU on USA", "USA on metals"];
    let off = |part: &str, from: &str| {
        let of = |case: &str| -> Vec<f64> {
            let rows = parts.iter().filter(|r| r[0] == case && r[4] == part && r[1].as_str() >= from);
            rows.map(|r| (number(&r[5]) - number(&r[3])) * 100.0).collect()
        };
        let mean = |of: Vec<f64>| of.iter().sum::<f64>() / of.len() as f64;
        let miss = mean(cases.map(|c| mean(of(c).into_iter().map(f64::abs).collect())).to_vec());
        (miss, mean(cases.map(|c| mean(of(c))).to_vec()))
    };
    for (part, name) in [
        ("0.1", "1/10"),
        ("0.15", "15/100"),
        ("0.2", "1/5"),
        ("0.25", "1/4"),
        ("0.3", "3/10"),
        ("0.3333", "1/3"),
        ("1", "all of it"),
    ] {
        let (miss, side) = off(part, "2019");
        line(format!("| {name} | {miss:.1} | {side:+.1} |"));
    }
    let (quarter, fifth) = (off("0.25", "2020").0, off("0.2", "2020").0);
    has(
        "the README",
        &text("trade-trial/README.md"),
        &format!("({quarter:.1} points off, and {fifth:.1} with a fifth)"),
    );

    // What was left of the trade with Russia. The goods of high priority come with a decimal, because so little was left.
    let russia = table("trade-trial/russia.csv");
    let goods = russia.iter().filter(|r| r[2] == "2022");
    for r in goods {
        let left = russia.iter().filter(|o| o[..2] == r[..2]).map(|o| number(&o[4]) * 100.0);
        let left: Vec<String> =
            left.map(|v| if r[1].contains("priority") { format!("{v:.1}") } else { format!("{v:.0}") }).collect();
        assert_eq!(left.len(), 3);
        line(format!("| {}, {} | {:.1} | {} |", r[0], r[1], number(&r[3]), left.join(" | ")));
    }

    // The countries through which the goods went instead.
    let ways = table("trade-trial/ways-around.csv");
    for (case, name) in [
        ("high priority goods to Russia 2021-2023", "high priority goods to Russia, 2021 to 2023"),
        ("cars to Russia 2021-2023", "cars to Russia, 2021 to 2023"),
        ("300 goods from China to the USA 2017-2021", "300 goods from China to the USA, 2017 to 2021"),
    ] {
        let of: Vec<&Vec<String>> = ways.iter().filter(|r| r[0] == case).collect();
        let (ours, best) = ("smaller leg (chapter) x tie", "the best that ten countries could do");
        let rule = |name: &str| of.iter().find(|r| r[2] == name).unwrap_or_else(|| panic!("{case}: no rule {name}"));
        let others = of.iter().filter(|r| r[2] != ours && r[2] != best);
        assert_eq!(others.clone().count(), 15);
        let other = others.map(|r| number(&r[4])).fold(0.0, f64::max);
        let shown = [&rule(ours)[3], &rule(ours)[4], &other.to_string(), &rule(best)[3]];
        let shown: Vec<String> = shown.iter().map(|v| format!("{:.0} %", number(v) * 100.0)).collect();
        line(format!("| {name} | {:.1} bn USD | {} |", number(&of[0][1]), shown.join(" | ")));
    }
}
