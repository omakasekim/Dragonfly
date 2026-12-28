//! Prints what is read out of official notices that lie in files.
//!
//! read_notices blocks FILE...        every block of the text
//! read_notices parts FILE...         the parts with a name, the pictures, and the titles of the tables
//! read_notices measures FILE...      every sentence that says something about a measure, and the lists of goods with the
//!                                    sentences that they hang on
//! read_notices sizes FILE...         how much of everything there is, and how long it takes to read

use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::io::Write;

use dragonfly_core::{Date, Hs6};
use dragonfly_sense::notices::measures::Reading;
use dragonfly_sense::notices::phrases::{Says, Whose};
use dragonfly_sense::notices::{self, Text};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (what, files) = args.split_first().ok_or("read_notices blocks|parts|measures|sizes FILE...")?;
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    for f in files {
        let text: Text = notices::from_file(&std::fs::read_to_string(f).map_err(|e| format!("{f}: {e}"))?)
            .map_err(|e| format!("{f}: {e}"))?;
        writeln!(
            out,
            "===== {f}: {} blocks, {} tables, {} pictures",
            text.blocks.len(),
            text.tables.len(),
            text.pictures()
        )?;
        match what.as_str() {
            "blocks" => {
                for (i, b) in text.blocks.iter().enumerate() {
                    writeln!(out, "{i} {:?}{} {}", b.kind, if b.binding { "" } else { " (binds nobody)" }, b.text)?;
                }
            }
            "parts" => {
                for p in &text.parts {
                    let pictures =
                        text.blocks[p.blocks.clone()].iter().filter(|b| b.kind == notices::text::Kind::Picture).count();
                    writeln!(out, "{:?} {} | {pictures} pictures | {}", p.blocks, p.name, p.title)?;
                }
                for (i, t) in text.tables.iter().enumerate() {
                    let rows = text.blocks.iter().filter(|b| b.table == Some(i));
                    let first = rows.clone().next().map_or("", |b| b.text.as_str());
                    let first: String = first.chars().take(120).collect();
                    writeln!(out, "table {i} | {} rows | {:?} | {:?} | {first}", rows.count(), t.title, t.columns)?;
                }
            }
            "measures" => measures(&mut out, &text)?,
            "sizes" => sizes(&mut out, &text)?,
            other => return Err(format!("{other:?} is neither blocks nor parts nor measures nor sizes").into()),
        }
    }
    Ok(())
}

fn sizes(out: &mut impl Write, text: &Text) -> std::io::Result<()> {
    let begin = std::time::Instant::now();
    let r = Reading::of(text);
    let time = begin.elapsed();
    let laying = r.statements.iter().filter(|s| matches!(s.s.says, Says::LaysDown(_))).count();
    let deep = r.statements.iter().map(|s| s.above.len()).max().unwrap_or(0);
    let mut places: BTreeMap<Hs6, usize> = BTreeMap::new();
    for e in &r.entries {
        let codes: BTreeSet<Hs6> = e.found.iter().chain(&e.excepted).filter_map(|f| f.code.hs6()).collect();
        codes.into_iter().for_each(|c| *places.entry(c).or_default() += 1);
    }
    let most = places.iter().max_by_key(|(_, n)| **n).map_or("none".to_string(), |(c, n)| format!("{c} in {n}"));
    let longest = text.blocks.iter().map(|b| b.text.len()).max().unwrap_or(0);
    writeln!(
        out,
        "{} sentences, {laying} of them lay something down, {deep} deep; {} lists, {} entries, {} codes, most often {most}; \
         longest paragraph {longest} bytes; read in {time:.1?}",
        r.statements.len(),
        r.lists.len(),
        r.entries.len(),
        places.len()
    )
}

fn measures(out: &mut impl Write, text: &Text) -> std::io::Result<()> {
    let r = Reading::of(text);
    let short = |s: &str, n: usize| {
        let cut: String = s.chars().take(n).collect();
        if cut.len() < s.len() { format!("{cut} ...") } else { cut }
    };
    for (i, s) in r.statements.iter().enumerate().filter(|(_, s)| s.s.says != Says::Nothing) {
        let whose = match &s.s.whose {
            Whose::All => "all countries".to_string(),
            Whose::Unnamed => "no country".to_string(),
            Whose::Named(all) => all.iter().map(|w| w.to_string()).collect::<Vec<_>>().join(", "),
        };
        let codes = |all: &[notices::codes::Found]| {
            let first: Vec<String> = all.iter().take(4).map(|f| f.code.to_string()).collect();
            format!(
                "{}{}",
                first.join(" "),
                if all.len() > 4 { format!(" and {} more", all.len() - 4) } else { String::new() }
            )
        };
        writeln!(
            out,
            "s{i} block {}{}{}{}{} | {:?} {} | {whose}{} | {:?} | from {:?} until {:?} | headings {} | codes {} | parts {} | {}",
            s.block,
            if s.row { " row" } else { "" },
            if s.quoted { " quoted" } else { "" },
            if s.aside.is_some() { " aside" } else { "" },
            if s.introduces { " introduces" } else { "" },
            s.s.says,
            s.s.word,
            if s.s.all_goods { ", all goods" } else { "" },
            s.s.rate,
            s.s.begins,
            s.s.ends,
            codes(&s.s.headings),
            codes(&s.s.codes),
            s.s.parts.iter().map(|p| p.0.to_string()).collect::<Vec<_>>().join(", "),
            short(&text.blocks[s.block].text[s.at.clone()], 700),
        )?;
    }
    let ends = r.undone_on(Date::MAX);
    for (what, i) in [("raises duties that are there", r.raises), ("suspends or ends something", ends)] {
        if let Some(i) = i {
            writeln!(out, "this notice {what}: s{i} {}", short(&r.statements[i].s.text, 300))?;
        }
    }
    for (i, l) in r.lists.iter().enumerate() {
        let all: Vec<_> = r.entries.iter().filter(|e| e.list == i).collect();
        let (Some(first), Some(last)) = (all.first(), all.last()) else { continue };
        let codes: Vec<String> = all.iter().flat_map(|e| &e.found).take(5).map(|f| f.code.to_string()).collect();
        writeln!(
            out,
            "l{i} blocks {}-{} | {} | {} rows: {} ... | direct {:?} | linked {:?} | excepting {:?} | {}",
            first.block,
            last.block,
            l.part.map_or("no part".to_string(), |p| text.parts[p].name.to_string()),
            all.len(),
            codes.join(" "),
            l.direct,
            l.linked,
            l.excepting,
            l.spoilt.as_ref().map_or("good".to_string(), |s| format!("{:?}: {}", s.0, short(&s.1, 200))),
        )?;
    }
    Ok(())
}
