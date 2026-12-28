//! The same texts, tables and charts for a terminal.

use crate::chart::Bar;
use crate::doc::{Block, Span, Table, Text};
use crate::text::line;

/// How wide a table may become before its texts are cut.
const WIDEST: usize = 220;

pub struct Terminal {
    pub width: usize,
    /// Whether it shows bold and pale text.
    pub styled: bool,
}

impl Terminal {
    /// As it is now: the width of the window, and styles only where somebody looks at it and has not refused them.
    pub fn of_stdout() -> Terminal {
        use std::io::IsTerminal;
        let there = std::io::stdout().is_terminal();
        let asked = std::env::var("COLUMNS").ok().and_then(|c| c.parse().ok());
        let seen =
            rustix::termios::tcgetwinsize(std::io::stdout()).ok().map(|s| usize::from(s.ws_col)).filter(|w| *w > 0);
        let quiet = |name: &str| std::env::var_os(name).is_some_and(|v| !v.is_empty());
        let plain = quiet("NO_COLOR") || std::env::var("TERM").is_ok_and(|t| t == "dumb");
        Terminal { width: asked.or(seen).unwrap_or(100).clamp(40, WIDEST), styled: there && !plain }
    }

    fn bold(&self, s: &str) -> String {
        if self.styled { format!("\x1b[1m{s}\x1b[0m") } else { s.into() }
    }

    fn pale(&self, s: &str) -> String {
        if self.styled { format!("\x1b[2m{s}\x1b[0m") } else { s.into() }
    }

    pub fn show(&self, blocks: &[Block]) -> String {
        let mut out: Vec<String> = vec![];
        for b in blocks {
            match b {
                Block::Heading(s) => out.push(self.heading(&line(s, usize::MAX), "=")),
                Block::Smaller(s) => out.push(self.heading(&line(s, usize::MAX), "-")),
                Block::Paragraph(p) => out.push(self.wrapped(&flat(p), "", "")),
                Block::Note(p) => out.push(self.wrapped(&format!("Note: {}", flat(p)), "", "      ")),
                Block::Quote(q, from) => {
                    out.push(format!(
                        "{}\n{}",
                        self.wrapped(&line(q, usize::MAX), "  | ", "  | "),
                        self.wrapped(&flat(from), "  | ", "  | ")
                    ));
                }
                Block::List(items) => {
                    out.push(items.iter().map(|i| self.wrapped(&flat(i), "- ", "  ")).collect::<Vec<_>>().join("\n"));
                }
                Block::Tiles(tiles) => {
                    let row = |t: &crate::doc::Tile| vec![t.label.clone(), t.value.clone(), t.note.clone()];
                    out.push(self.columns(&[], &tiles.iter().map(row).collect::<Vec<_>>(), 1));
                }
                Block::Table(t) => out.push(self.table(t)),
                Block::Bars(b) => {
                    out.push(format!("{}\n{}", self.bold(&line(&b.title, usize::MAX)), self.bars(&b.rows)));
                }
                // The lines of a chart need more dots than a terminal has, and what can be opened is in the report.
                Block::Lines(_) | Block::More(..) => {}
            }
        }
        out.retain(|s| !s.is_empty());
        let mut text = out.join("\n\n");
        text.push('\n');
        text
    }

    /// Bold, or underlined with `under` where nothing can be bold.
    fn heading(&self, s: &str, under: &str) -> String {
        let lines = fold(s, self.width.min(100));
        if self.styled {
            return lines.iter().map(|l| self.bold(l)).collect::<Vec<_>>().join("\n");
        }
        let long = lines.iter().map(|l| l.chars().count()).max().unwrap_or(0);
        format!("{}\n{}", lines.join("\n"), under.repeat(long))
    }

    fn table(&self, t: &Table) -> String {
        self.columns(&t.head, &t.rows, t.left)
    }

    /// Columns under each other: the first `left` begin at the same place, the others end there. What does not fit is cut,
    /// but a text in the last column goes on in the next line.
    fn columns(&self, head: &[String], rows: &[Vec<String>], left: usize) -> String {
        const BETWEEN: usize = 2;
        let head: Vec<String> = head.iter().map(|h| line(h, usize::MAX)).collect();
        let rows: Vec<Vec<String>> = rows.iter().map(|r| r.iter().map(|c| line(c, usize::MAX)).collect()).collect();
        let n = rows.iter().map(Vec::len).chain([head.len()]).max().unwrap_or(0);
        let long = |r: &Vec<String>, i: usize| r.get(i).map_or(0, |c| c.chars().count());
        // A long title of a column is written over several lines instead of making the column wide.
        let word = |i: usize| head.get(i).map_or(0, |h| h.split(' ').map(|w| w.chars().count()).max().unwrap_or(0));
        let mut widths: Vec<usize> =
            (0..n).map(|i| rows.iter().map(|r| long(r, i)).max().unwrap_or(0).max(word(i)).max(1)).collect();
        let goes_on = |i: usize| i + 1 == n && n <= left;
        while widths.iter().sum::<usize>() + BETWEEN * n.saturating_sub(1) > self.width {
            let widest = (0..n)
                .max_by_key(|i| if goes_on(*i) && widths[*i] > 40 { usize::MAX } else { widths[*i] })
                .expect("more than nothing is too wide");
            if widths[widest] <= 12 {
                break;
            }
            widths[widest] -= 1;
        }
        // Where there is room, no title is deeper than two lines.
        while widths.iter().sum::<usize>() + BETWEEN * n.saturating_sub(1) < self.width.min(100) {
            let deep = |i: &usize| head.get(*i).map_or(0, |h| fold(h, widths[*i]).len());
            match (0..n).max_by_key(deep).filter(|i| deep(i) > 2) {
                Some(deepest) => widths[deepest] += 1,
                None => break,
            }
        }
        let one = |cells: &[String]| {
            let cell = |i: usize| {
                let c = cells.get(i).map_or(String::new(), |c| line(c, widths[i]));
                let gap = " ".repeat(widths[i].saturating_sub(c.chars().count()));
                if i < left { format!("{c}{gap}") } else { format!("{gap}{c}") }
            };
            (0..n).map(cell).collect::<Vec<_>>().join(&" ".repeat(BETWEEN)).trim_end().to_string()
        };
        let mut out = vec![];
        if !head.is_empty() {
            let folded: Vec<Vec<String>> = head.iter().zip(&widths).map(|(h, w)| fold(h, *w)).collect();
            let deep = folded.iter().map(Vec::len).max().unwrap_or(0);
            for k in 0..deep {
                // At the bottom, next to their numbers.
                let cell = |f: &Vec<String>| (k + f.len()).checked_sub(deep).map_or(String::new(), |j| f[j].clone());
                out.push(self.pale(&one(&folded.iter().map(cell).collect::<Vec<_>>())));
            }
        }
        for mut r in rows {
            let long = if r.len() == n && goes_on(n - 1) { r.pop() } else { None };
            let mut parts = long.map(|c| fold(&c, widths[n - 1])).unwrap_or_default().into_iter();
            r.extend(parts.next());
            out.push(one(&r));
            for part in parts {
                let mut below = vec![String::new(); n - 1];
                below.push(part);
                out.push(one(&below));
            }
        }
        out.join("\n")
    }

    fn bars(&self, rows: &[Bar]) -> String {
        const EIGHTHS: [&str; 8] =
            ["", "\u{258f}", "\u{258e}", "\u{258d}", "\u{258c}", "\u{258b}", "\u{258a}", "\u{2589}"];
        let max = rows.iter().map(|r| r.central).fold(0.0, f64::max);
        let names = rows.iter().map(|r| r.whole_name().chars().count()).max().unwrap_or(0).min(self.width / 2);
        let labels = rows.iter().map(|r| r.label.chars().count()).max().unwrap_or(0);
        let room = self.width.saturating_sub(names + labels + 4).min(60) as f64;
        let bar = |v: f64| {
            let eighths = if max > 0.0 { (v / max * room * 8.0).round() as usize } else { 0 };
            // What is more than nothing can be seen.
            let eighths = if v > 0.0 { eighths.max(1) } else { eighths };
            format!("{}{}", "\u{2588}".repeat(eighths / 8), EIGHTHS[eighths % 8])
        };
        rows.iter()
            .map(|r| {
                let name = line(&r.whole_name(), names);
                format!("{}{name}  {} {}", " ".repeat(names - name.chars().count()), bar(r.central), line(&r.label, 40))
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn wrapped(&self, s: &str, first: &str, next: &str) -> String {
        let width = self.width.min(100).saturating_sub(next.chars().count());
        let lines = fold(s, width);
        let mark = |i: usize| if i == 0 { first } else { next };
        lines.iter().enumerate().map(|(i, l)| format!("{}{l}", mark(i))).collect::<Vec<_>>().join("\n")
    }
}

/// Breaks a text at its spaces. A longer word stands alone and sticks out.
fn fold(s: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    for word in s.split(' ').filter(|w| !w.is_empty()) {
        let last = out.last_mut().expect("never empty");
        if last.is_empty() {
            last.push_str(word);
        } else if last.chars().count() + 1 + word.chars().count() <= width {
            last.push(' ');
            last.push_str(word);
        } else {
            out.push(word.into());
        }
    }
    out
}

/// Without styles, and with the address of a link behind it.
fn flat(t: &Text) -> String {
    let one = |s: &Span| match s {
        Span::Text(s) | Span::Strong(s) | Span::Fact(s, _) => s.clone(),
        Span::Link(s, url) => format!("{s} ({url})"),
    };
    let all: String = t.iter().map(one).collect();
    line(&all, usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Bars, t};

    fn plain(width: usize) -> Terminal {
        Terminal { width, styled: false }
    }

    fn table(rows: &[[&str; 3]]) -> Table {
        Table {
            head: ["Economy", "Industry", "Lost output, million EUR"].map(String::from).to_vec(),
            rows: rows.iter().map(|r| r.map(String::from).to_vec()).collect(),
            left: 2,
        }
    }

    #[test]
    fn a_table_is_aligned() {
        let t = table(&[["Tokelau", "metals (C24)", "14.01"], ["Côte d'Ivoire", "metals (C24)", "−1,252.2"]]);
        assert_eq!(
            plain(100).table(&t),
            "                             Lost output,\nEconomy        Industry       million EUR\n\
             Tokelau        metals (C24)         14.01\nCôte d'Ivoire  metals (C24)      −1,252.2"
        );
        // In a narrow window the title goes down instead of cutting the numbers.
        let narrow = plain(40).table(&t);
        assert!(narrow.lines().count() > 4 && narrow.lines().all(|l| l.chars().count() <= 40), "{narrow}");
        assert!(narrow.ends_with("−1,252.2"), "{narrow}");
    }

    #[test]
    fn a_long_text_in_the_last_column_goes_on_below() {
        let rows = [["missing", "source baci", "not here: who sold which goods to whom in a year, from CEPII. Get it"]];
        let t = Table { head: vec![], rows: rows.map(|r| r.map(String::from).to_vec()).to_vec(), left: 3 };
        assert_eq!(
            plain(63).table(&t),
            "missing  source baci  not here: who sold which goods to whom in\n                      a year, from CEPII. Get it"
        );
    }

    #[test]
    fn nothing_is_wider_than_the_window() {
        let long = "computers, electronics and everything else with a very long name (C26)";
        let t = table(&[["Saint Pierre and Miquelon", long, "1.21"]]);
        let text = plain(60).table(&t);
        assert!(text.lines().all(|l| l.chars().count() <= 60), "{text}");
        assert!(text.ends_with("1.21"), "numbers are not cut: {text}");
        let p = plain(50).show(&[Block::Paragraph(t_long()), Block::List(vec![t_long()])]);
        assert!(p.lines().all(|l| l.chars().count() <= 50) && p.contains("\n- word"), "{p}");
    }

    fn t_long() -> Text {
        t("word ".repeat(40))
    }

    #[test]
    fn bars_and_hostile_text() {
        let bar = |name: &str, v: f64| Bar {
            name: name.into(),
            what: String::new(),
            low: v,
            central: v,
            high: v,
            label: v.to_string(),
            more: vec![],
        };
        let rows = vec![bar("a", 10.0), bar("bb", 5.0), bar("c", 0.001), bar("d", 0.0)];
        let text = plain(40).bars(&rows);
        let long: Vec<usize> =
            text.lines().map(|l| l.chars().filter(|c| ('\u{2580}'..='\u{259f}').contains(c)).count()).collect();
        assert_eq!(long[0], 29, "{text}");
        assert_eq!((long[1], long[2], long[3]), (15, 1, 0), "{text}");
        let evil = "\x1b[2J\x1b]0;title\x07 red";
        let blocks = [
            Block::Heading(evil.into()),
            Block::Paragraph(t(evil)),
            Block::Table(table(&[[evil, evil, evil]])),
            Block::Bars(Bars { title: evil.into(), rows: vec![bar(evil, 1.0)], table: table(&[]) }),
        ];
        let text = Terminal { width: 80, styled: false }.show(&blocks);
        assert!(!text.contains('\x1b') && !text.contains('\x07'), "{text:?}");
    }
}
