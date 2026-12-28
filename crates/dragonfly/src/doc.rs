//! A text with tables and charts that can be written as Markdown and as one HTML page.
//!
//! Much of what stands in it comes from the web. Neither form lets such a text become anything but text.

use std::fmt::Write;

use crate::chart::{self, Bar, Line, esc};
use crate::text::{clean, line};

#[derive(Clone, Debug, PartialEq)]
pub enum Span {
    Text(String),
    Strong(String),
    /// Only `https://` and `http://` become a link, whatever else is given stays text.
    Link(String, String),
    /// A number of the run, and where it stands in its files.
    Fact(String, String),
}

/// Text on one line, with emphasis and links.
pub type Text = Vec<Span>;

/// Plain text.
pub fn t(s: impl Into<String>) -> Text {
    vec![Span::Text(s.into())]
}

pub struct Tile {
    pub label: String,
    pub value: String,
    pub note: String,
}

pub struct Table {
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// How many of the first columns are text and not numbers.
    pub left: usize,
}

pub struct Bars {
    pub title: String,
    pub rows: Vec<Bar>,
    /// The same numbers.
    pub table: Table,
}

pub struct Lines {
    pub title: String,
    pub steps: Vec<String>,
    pub lines: Vec<Line>,
    /// A step at which something happened, and what.
    pub mark: Option<(usize, String)>,
    pub show: fn(f64) -> String,
}

pub enum Block {
    Heading(String),
    Smaller(String),
    Paragraph(Text),
    /// What somebody should not overlook.
    Note(Text),
    Quote(String, Text),
    List(Vec<Text>),
    Tiles(Vec<Tile>),
    Table(Table),
    Bars(Bars),
    Lines(Lines),
    /// In the page something to open, and not in the Markdown.
    More(String, Vec<Block>),
}

fn is_link(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && url.len() <= 2000
        && !url.contains(|c: char| c.is_whitespace() || c.is_control())
        && clean(url) == url
}

/// Text for Markdown, in which nothing begins a link, emphasis, a table, a heading or HTML.
pub fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in line(s, usize::MAX).chars() {
        match c {
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\\' | '`' | '*' | '_' | '[' | ']' | '|' | '#' | '~' | '!' | '{' | '}' | '$' => {
                out.push('\\');
                out.push(c);
            }
            c => out.push(c),
        }
    }
    // At the beginning of a line these would make a list. Addresses without brackets become links on some sites.
    if out.starts_with(['-', '+', '=']) {
        out.insert(0, '\\');
    }
    let digits = out.bytes().take_while(u8::is_ascii_digit).count();
    let after = &out.as_bytes()[digits..];
    if digits > 0 && matches!(after, [b'.' | b')'] | [b'.' | b')', b' ', ..]) {
        out.insert(digits, '\\');
    }
    out.replace("://", ":&#47;&#47;").replace("www.", "www&#46;").replace('@', "&#64;")
}

/// `notes` are the places of the numbers so far: each gets a footnote, and the same place gets the same one.
fn markdown_text(text: &Text, notes: &mut Vec<String>) -> String {
    let mut one = |s: &Span| match s {
        Span::Text(s) => escape_within(s),
        Span::Strong(s) => around(s, "**", "**"),
        Span::Link(s, url) if is_link(url) => {
            let url: String = url
                .chars()
                .map(|c| match c {
                    '<' => "%3C".into(),
                    '>' => "%3E".into(),
                    '(' => "%28".into(),
                    ')' => "%29".into(),
                    '\\' => "%5C".into(),
                    c => c.to_string(),
                })
                .collect();
            format!("[{}](<{url}>)", escape_within(s))
        }
        Span::Link(s, url) => escape_within(&format!("{s} ({url})")),
        Span::Fact(s, from) => {
            let n = notes.iter().position(|n| n == from).unwrap_or_else(|| {
                notes.push(from.clone());
                notes.len() - 1
            });
            around(s, "**", &format!("**[^{}]", n + 1))
        }
    };
    text.iter().map(&mut one).collect()
}

/// `escape`, with the spaces at both ends as they were.
fn escape_within(s: &str) -> String {
    around(s, "", "")
}

/// The same between two marks. The spaces stay outside, because `** this **` is no emphasis.
fn around(s: &str, open: &str, close: &str) -> String {
    let (before, after) = (s.starts_with(char::is_whitespace), s.ends_with(char::is_whitespace));
    if s.trim().is_empty() {
        return if s.is_empty() { String::new() } else { " ".into() };
    }
    format!("{}{open}{}{close}{}", if before { " " } else { "" }, escape(s), if after { " " } else { "" })
}

pub fn markdown(title: &str, blocks: &[Block]) -> String {
    let mut out = format!("# {}\n", escape(title));
    let mut notes = vec![];
    for b in blocks {
        let mut line = |t: &Text| markdown_text(t, &mut notes);
        let text = match b {
            Block::Heading(s) => format!("## {}", escape(s)),
            Block::Smaller(s) => format!("### {}", escape(s)),
            Block::Paragraph(p) => line(p),
            Block::Note(p) => format!("> **Note.** {}", line(p)),
            Block::Quote(q, from) => format!("> {}\n>\n> {}", escape(q), line(from)),
            Block::List(items) => items.iter().map(|i| format!("- {}", line(i))).collect::<Vec<_>>().join("\n"),
            Block::Tiles(tiles) => {
                let one = |i: &Tile| {
                    let note = if i.note.is_empty() { String::new() } else { format!(" ({})", escape(&i.note)) };
                    format!("- {}: **{}**{note}", escape(&i.label), escape(&i.value))
                };
                tiles.iter().map(one).collect::<Vec<_>>().join("\n")
            }
            Block::Table(t) => markdown_table(t),
            Block::Bars(b) => markdown_table(&b.table),
            Block::Lines(_) | Block::More(..) => continue,
        };
        let _ = write!(out, "\n{text}\n");
    }
    for (i, n) in notes.iter().enumerate() {
        let _ = write!(out, "\n[^{}]: {}\n", i + 1, escape(n));
    }
    out
}

fn markdown_table(t: &Table) -> String {
    let row = |cells: &mut dyn Iterator<Item = String>| format!("| {} |", cells.collect::<Vec<_>>().join(" | "));
    // Without a line of heads and one of dashes it would be no table for anybody.
    let n = t.rows.iter().map(Vec::len).chain([t.head.len()]).max().unwrap_or(0);
    let mut out = vec![
        row(&mut (0..n).map(|i| t.head.get(i).map_or(String::new(), |h| escape(h)))),
        row(&mut (0..n).map(|i| if i < t.left { "---".into() } else { "---:".into() })),
    ];
    out.extend(t.rows.iter().map(|r| row(&mut r.iter().map(|c| escape(c)))));
    out.join("\n")
}

fn html_text(text: &Text) -> String {
    let one = |s: &Span| match s {
        Span::Text(s) => esc(s),
        Span::Strong(s) => format!("<strong>{}</strong>", esc(s)),
        Span::Link(s, url) if is_link(url) => {
            format!("<a href=\"{}\" rel=\"noopener noreferrer nofollow\">{}</a>", esc(url), esc(s))
        }
        Span::Link(s, url) => esc(&format!("{s} ({url})")),
        Span::Fact(s, from) => format!("<strong class=\"fact\" title=\"{}\">{}</strong>", esc(from), esc(s)),
    };
    text.iter().map(one).collect()
}

fn html_table(t: &Table) -> String {
    let head: Vec<&str> = t.head.iter().map(String::as_str).collect();
    chart::table(&head, &t.rows, t.left)
}

fn html_blocks(blocks: &[Block], out: &mut String) {
    let tables = |out: &mut String, table: String| {
        let _ = write!(out, "<details><summary>The same as a table</summary>{table}</details>");
    };
    for b in blocks {
        match b {
            Block::Heading(s) => {
                let _ = write!(out, "<h2>{}</h2>", esc(s));
            }
            Block::Smaller(s) => {
                let _ = write!(out, "<h3>{}</h3>", esc(s));
            }
            Block::Paragraph(p) => {
                let _ = write!(out, "<p>{}</p>", html_text(p));
            }
            Block::Note(p) => {
                let _ = write!(out, "<p class=\"note\"><strong>Note.</strong> {}</p>", html_text(p));
            }
            Block::Quote(q, from) => {
                let _ = write!(out, "<blockquote><p>{}</p><footer>{}</footer></blockquote>", esc(q), html_text(from));
            }
            Block::List(items) => {
                let items: String = items.iter().map(|i| format!("<li>{}</li>", html_text(i))).collect();
                let _ = write!(out, "<ul>{items}</ul>");
            }
            Block::Tiles(tiles) => {
                let one = |i: &Tile| {
                    format!(
                        "<div><dt>{}</dt><dd>{}</dd><dd class=\"soft\">{}</dd></div>",
                        esc(&i.label),
                        esc(&i.value),
                        esc(&i.note)
                    )
                };
                let _ = write!(out, "<dl class=\"tiles\">{}</dl>", tiles.iter().map(one).collect::<String>());
            }
            Block::Table(t) => out.push_str(&html_table(t)),
            Block::Bars(b) => {
                let _ =
                    write!(out, "<figure><figcaption>{}</figcaption>{}", esc(&b.title), chart::bars(&b.title, &b.rows));
                tables(out, html_table(&b.table));
                out.push_str("</figure>");
            }
            Block::Lines(l) => {
                let mark = l.mark.as_ref().map(|(at, what)| (*at, what.as_str()));
                let drawn = chart::lines(&l.title, &l.steps, &l.lines, mark, &l.show);
                let _ = write!(out, "<figure><figcaption>{}</figcaption>{drawn}", esc(&l.title));
                let mut head = vec!["Time"];
                head.extend(l.lines.iter().map(|s| s.name.as_str()));
                let cell = |s: &Line, i: usize| s.points.get(i).copied().flatten().map_or("not known".into(), l.show);
                let rows: Vec<Vec<String>> = l
                    .steps
                    .iter()
                    .enumerate()
                    .map(|(i, step)| std::iter::once(step.clone()).chain(l.lines.iter().map(|s| cell(s, i))).collect())
                    .collect();
                tables(out, chart::table(&head, &rows, 1));
                out.push_str("</figure>");
            }
            Block::More(s, inner) => {
                let _ = write!(out, "<details><summary>{}</summary>", esc(s));
                html_blocks(inner, out);
                out.push_str("</details>");
            }
        }
    }
}

/// One page that loads nothing, runs nothing but the script of the charts, and works without a network.
pub fn html(title: &str, blocks: &[Block]) -> String {
    let mut body = String::new();
    html_blocks(blocks, &mut body);
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{}\">\
         <meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><meta name=\"referrer\" content=\"no-referrer\">\
         <title>{1}</title><style>{2}{PAGE}</style></head><body><main><h1>{1}</h1>{body}</main>\
         <div id=\"tip\" role=\"status\" hidden></div><script>{3}</script></body></html>\n",
        chart::policy(),
        esc(title),
        chart::STYLE,
        chart::SCRIPT
    )
}

const PAGE: &str = "
*{box-sizing:border-box}body{margin:0;background:var(--page);color:var(--ink);
font:16px/1.55 system-ui,-apple-system,\"Segoe UI\",sans-serif}
main{max-width:860px;margin:0 auto;padding:2.5rem 1.25rem 5rem}
h1{font-size:1.75rem;line-height:1.25;margin:0 0 1rem;text-wrap:balance}
h2{font-size:1.2rem;margin:2.75rem 0 .5rem;padding-top:1.25rem;border-top:1px solid var(--grid)}
h3{font-size:1rem;margin:1.75rem 0 .25rem}p{margin:.6rem 0;max-width:70ch}ul{padding-left:1.2rem;max-width:70ch}li{margin:.25rem 0}
a{color:var(--s0);overflow-wrap:anywhere}
blockquote{margin:1rem 0;padding:.1rem 1rem;border-left:3px solid var(--base)}blockquote footer{color:var(--soft);font-size:.875rem;
margin-bottom:.6rem}
.note{padding:.75rem 1rem;border-radius:8px;background:var(--ground);box-shadow:0 0 0 1px var(--ring)}
.tiles{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:.75rem;margin:1.25rem 0}
.tiles div{padding:.9rem 1rem;border-radius:8px;background:var(--ground);box-shadow:0 0 0 1px var(--ring)}
.tiles dt{color:var(--soft);font-size:.85rem}.tiles dd{margin:0;font-size:1.15rem;font-weight:600;line-height:1.4}
.tiles dd.soft{color:var(--soft);font-size:.8rem;font-weight:400;margin-top:.2rem}
figure{margin:1.25rem 0;padding:1rem;border-radius:8px;background:var(--ground);box-shadow:0 0 0 1px var(--ring)}
figcaption{font-weight:600}details{margin:.75rem 0}summary{cursor:pointer;color:var(--soft);font-size:.9rem}
.wide{overflow-x:auto;margin:.75rem 0}table{border-collapse:collapse;width:100%;font-size:.875rem}
th,td{padding:.4rem .75rem .4rem 0;border-bottom:1px solid var(--grid);text-align:left;vertical-align:top}
th{color:var(--soft);font-weight:500}.n{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}
td{overflow-wrap:break-word;max-width:26rem}.fact{text-decoration:underline dotted var(--base);text-underline-offset:.2em}
@media print{body{background:none}main{max-width:none}figure,.note,.tiles div{box-shadow:none;border:1px solid #ccc}}
";

#[cfg(test)]
mod tests {
    use super::*;

    const EVIL: &str = "</p><script>x</script> [click](javascript:alert(1)) ![i](https://evil.example/p.png) | # `x` **b** {{id}}\n# Top";

    fn all_of(s: &str) -> Vec<Block> {
        let table = || Table { head: vec!["A".into(), s.into()], rows: vec![vec![s.into(), s.into()]], left: 1 };
        let bar = || Bar {
            name: s.into(),
            what: s.into(),
            low: 1.0,
            central: 1.0,
            high: 1.0,
            label: s.into(),
            more: vec![(s.into(), s.into())],
        };
        vec![
            Block::Heading(s.into()),
            Block::Smaller(s.into()),
            Block::Paragraph(vec![
                Span::Strong(s.into()),
                Span::Link(s.into(), s.into()),
                Span::Fact(s.into(), s.into()),
            ]),
            Block::Note(t(s)),
            Block::Quote(s.into(), t(s)),
            Block::List(vec![t(s)]),
            Block::Tiles(vec![Tile { label: s.into(), value: s.into(), note: s.into() }]),
            Block::Table(table()),
            Block::Bars(Bars { title: s.into(), rows: vec![bar()], table: table() }),
            Block::Lines(Lines {
                title: s.into(),
                steps: vec![s.into()],
                lines: vec![Line { name: s.into(), points: vec![Some(1.0)] }],
                mark: Some((0, s.into())),
                show: |v| v.to_string(),
            }),
            Block::More(s.into(), vec![Block::Paragraph(t(s))]),
        ]
    }

    #[test]
    fn hostile_text_stays_text_in_the_page() {
        let page = html(EVIL, &all_of(EVIL));
        assert_eq!(page.matches("<script").count(), 1, "only our own");
        assert!(!page.contains("href=\"javascript") && !page.contains("<img"));
        let clean = html("t", &all_of("x"));
        let tags = |p: &str| p.matches('<').count();
        assert_eq!(tags(&page), tags(&clean), "it adds no tag");
    }

    #[test]
    fn hostile_text_stays_text_in_markdown() {
        let m = markdown(EVIL, &all_of(EVIL));
        // Without what has a backslash before it, nothing is left that means something.
        assert_eq!(m.matches("[^1]").count(), 2, "one number and its footnote: {m}");
        let live = m.replace("\\]", "").replace("\\[", "").replace("\\!", "").replace("[^1]", "");
        assert!(!live.contains(['<', '[', ']', '!']) && !live.contains("://"), "{live}");
        assert_eq!(m.lines().filter(|l| l.starts_with('#')).count(), 3, "the headings that are ours: {m}");
        for row in m.lines().filter(|l| l.starts_with('|')) {
            let bars = row.replace("\\|", "").matches('|').count();
            assert_eq!(bars, 3, "{row}");
        }
    }

    #[test]
    fn what_is_harmless_can_be_read() {
        let blocks = [
            Block::Paragraph(vec![
                Span::Text("Tokelau loses ".into()),
                Span::Fact("219.9 million EUR".into(), "steps/03-demand.json /total".into()),
                Span::Text(", says ".into()),
                Span::Link("the notice".into(), "https://example.org/a(b)?x=1&y=2".into()),
                Span::Text(".".into()),
            ]),
            Block::List(vec![t("- one"), t("1. two"), vec![Span::Strong("so: ".into()), Span::Text("three".into())]]),
        ];
        let m = markdown("A tariff of 25 %", &blocks);
        assert_eq!(
            m,
            "# A tariff of 25 %\n\nTokelau loses **219.9 million EUR**[^1], says \
             [the notice](<https://example.org/a%28b%29?x=1&y=2>).\n\n- \\- one\n- 1\\. two\n- **so:** three\n\n\
             [^1]: steps/03-demand.json /total\n"
        );
        let h = html("A tariff of 25 %", &blocks);
        assert!(h.contains(
            "<a href=\"https://example.org/a(b)?x=1&amp;y=2\" rel=\"noopener noreferrer nofollow\">the notice</a>"
        ));
        for no in ["javascript:alert(1)", "https://a b", "data:text/html,x", "https://a\u{202e}b", "//x"] {
            assert!(!is_link(no), "{no}");
        }
    }
}
