//! The OECD's Inter-Country Input-Output tables, as an alternative with more countries. The page that offers them refuses
//! automatic readers, so the user downloads the file and Dragonfly reads it:
//! <https://www.oecd.org/en/data/datasets/inter-country-input-output-tables.html>.
//!
//! This reader is written from public descriptions of the files, not tried on one of them: the OECD's notes on its edition of
//! 2025, the structure of the edition of 2026, and the open source parser of pymrio. What it does not know it refuses, and a
//! table that does not add up is refused as well.

use std::collections::HashSet;
use std::io::BufRead;
use std::path::Path;

use dragonfly_core::{Country, Document, Economy, Failure, Sector};

use crate::Covers;
use crate::dense::Matrix;
use crate::lines::{AtMost, Lines, number, unpacked};
use crate::table::{FinalUse, Names, Table};

pub const SOURCE: &str = "icio";
pub const PAGE: &str = "https://www.oecd.org/en/data/datasets/inter-country-input-output-tables.html";
pub const LICENCE: &str = "Source: OECD, Inter-Country Input-Output Tables. Downloaded by the user under the OECD's terms: \
     https://www.oecd.org/en/about/terms-conditions.html";

/// The groups of countries in the edition of 2026, with the countries that it does not name. The groups are those of the UN's
/// standard M49.
const REGIONS: [(&str, &str); 12] = [
    ("A2_O", "BMU GRL SPM"),
    ("A7_O", "BOL BVT ECU FLK GUF GUY PRY SGS SUR URY VEN"),
    (
        "A9_O",
        "ABW AIA ATG BES BHS BLM BLZ BRB CUB CUW CYM DMA DOM GLP GRD GTM HND HTI JAM KNA LCA MAF MSR MTQ NIC PAN PRI SLV \
         SXM TCA TTO VCT VGB VIR",
    ),
    ("E_O", "ALA ALB AND BIH FRO GGY GIB IMN JEY LIE MCO MDA MKD MNE SJM SMR SRB VAT XKX"),
    ("F4_O", "DZA ESH LBY SDN"),
    (
        "F6_O",
        "ATF BDI BEN BFA BWA CAF COG COM CPV DJI ERI ETH GAB GHA GIN GMB GNB GNQ IOT LBR LSO MDG MLI MOZ MRT MWI MYT NAM \
         NER REU RWA SHN SLE SOM SSD SWZ SYC TCD TGO TZA UGA ZWE",
    ),
    (
        "O_O",
        "ASM CCK COK CXR FJI FSM GUM HMD KIR MHL MNP NCL NFK NIU NRU PCN PLW PNG PYF SLB TKL TON TUV UMI VUT WLF WSM",
    ),
    ("S2_O", "MAC MNG PRK"),
    ("S3_O", "ARM AZE BHR GEO IRQ KWT LBN OMN PSE QAT SYR YEM"),
    ("S4_O", "KGZ TJK TKM UZB"),
    ("S7_O", "AFG BTN IRN LKA MDV NPL"),
    ("S8_O", "TLS"),
];
/// What the edition of 2026 cannot give to any country.
const NOBODY: &str = "WXD";

/// Which economy of a table a country is in: itself, or a group. `None` if the table does not say.
pub fn place(names: &Names, country: Country) -> Option<usize> {
    let region = |code: &str| names.economies.iter().position(|e| e.country().is_none() && e.to_string() == code);
    names
        .economy(&Economy::Country(country))
        .or_else(|| {
            let group = REGIONS.iter().find(|r| r.1.split(' ').any(|c| c == country.iso3()))?;
            region(group.0)
        })
        .or_else(|| region("ROW"))
}

const FINAL_USES: [(&str, FinalUse); 6] = [
    ("HFCE", FinalUse::Consumption),
    ("NPISH", FinalUse::Consumption),
    ("GGFC", FinalUse::Consumption),
    ("GFCF", FinalUse::Investment),
    ("INVNT", FinalUse::Stocks),
    // What the residents buy abroad.
    ("DPABR", FinalUse::Consumption),
];
/// Taxes less subsidies on products, and value added.
const PRIMARY: [(&str, bool); 2] = [("TLS", false), ("VA", true)];
const OUTPUT: &str = "OUT";

/// The notes of the OECD do not say how well the tables add up.
const TOLERANCE: f64 = 1e-3;

/// A row or a column. The parts into which some editions split China and Mexico have the name of the whole.
#[derive(Clone, Debug, PartialEq)]
enum Label {
    Industry(Economy, Sector),
    Final(Economy, usize),
    Primary(usize),
    Output,
}

fn economy(code: &str) -> Option<Economy> {
    match code {
        "CN1" | "CN2" => Some(Economy::Country("CHN".parse().ok()?)),
        "MX1" | "MX2" => Some(Economy::Country("MEX".parse().ok()?)),
        "ROW" => Some(Economy::rest_of_world()),
        _ if code == NOBODY || REGIONS.iter().any(|r| r.0 == code) => code.parse().ok(),
        _ => code.parse::<Country>().ok().map(Economy::Country),
    }
}

/// A name without what stands around it.
fn bare(text: &str) -> &str {
    text.trim().trim_matches('"').trim()
}

fn label(text: &str) -> Option<Label> {
    let text = bare(text);
    if text == OUTPUT {
        return Some(Label::Output);
    }
    if let Some(p) = PRIMARY.iter().position(|p| p.0 == text) {
        return Some(Label::Primary(p));
    }
    // Names of groups and of industries have underscores too, as in S8_O_C17_18: the longest group that is known counts.
    let cuts = text.char_indices().rev().filter(|c| c.1 == '_').map(|c| c.0);
    cuts.filter_map(|at| Some((economy(&text[..at])?, &text[at + 1..]))).find_map(|(e, rest)| {
        if let Some(u) = FINAL_USES.iter().position(|u| u.0 == rest) {
            return Some(Label::Final(e, u));
        }
        let sector: Sector = rest.parse().ok()?;
        Covers::of(&sector).ok()?;
        Some(Label::Industry(e, sector))
    })
}

/// Reads one table. `file` is a CSV file, or an archive with several of them of which the year is taken.
pub fn read(file: &Document, year: i16) -> Result<Table, Failure> {
    file.check()?;
    let fail = |what: String| Failure(format!("{}: {what}", file.provenance.url));
    // An edition of 100 economies with 50 industries has half a gigabyte.
    const MOST: u64 = 4 << 30;
    let table = if packed(file)? {
        let zip = std::io::BufReader::new(file.open()?);
        let mut zip = zip::ZipArchive::new(zip).map_err(|e| fail(e.to_string()))?;
        let names: Vec<String> = zip.file_names().flatten().map(|n| n.into_owned()).collect();
        let mut right = names.iter().filter(|n| year_of(n) == Some(year));
        let name = right.next().ok_or_else(|| fail(format!("the archive has no table of {year}")))?;
        if right.next().is_some() {
            return Err(fail(format!("the archive has several tables of {year}: unpack it and choose one")));
        }
        let text = zip.by_name(name).map_err(|e| fail(e.to_string()))?;
        parse(std::io::BufReader::with_capacity(1 << 18, AtMost::new(text, MOST)), year, file)
    } else {
        parse(unpacked(file.open()?, MOST).map_err(|e| fail(e.to_string()))?, year, file)
    };
    table.map_err(|e| fail(e.0))
}

/// The years of which a file has a table: from the names in an archive, or from the name of the file itself, which stands
/// behind the last `#` or `/` of its address.
pub fn years(file: &Document) -> Result<Vec<i16>, Failure> {
    let url = &file.provenance.url;
    let mut years: Vec<i16> = if packed(file)? {
        let zip = zip::ZipArchive::new(std::io::BufReader::new(file.open()?));
        let zip = zip.map_err(|e| Failure(format!("{url}: {e}")))?;
        zip.file_names().flatten().filter_map(|n| year_of(&n)).collect()
    } else {
        year_of(url.rsplit(['#', '/']).next().unwrap_or(url)).into_iter().collect()
    };
    years.sort_unstable();
    years.dedup();
    Ok(years)
}

fn packed(file: &Document) -> Result<bool, Failure> {
    let mut start = [0; 4];
    Ok(std::io::Read::read_exact(&mut file.open()?, &mut start).is_ok() && start == *b"PK\x03\x04")
}

/// The year in the name of a file such as `2022_SML.csv` or `ICIO2023_2020.csv`: the last one.
pub fn year_of(name: &str) -> Option<i16> {
    let stem = Path::new(name).file_name()?.to_str()?.to_ascii_lowercase();
    let stem = stem.strip_suffix(".csv")?;
    let numbers = stem.split(|c: char| !c.is_ascii_digit()).filter(|n| n.len() == 4);
    numbers.filter_map(crate::lines::year).next_back()
}

fn parse(text: impl BufRead, year: i16, file: &Document) -> Result<Table, Failure> {
    let mut lines = Lines::new(text, 4 << 20);
    let bad = |e: std::io::Error| Failure(e.to_string());
    let unknown = |what: &str| Failure(format!("the table has a row or column {what:?} that Dragonfly does not know"));
    let short = |s: &str| s.chars().take(40).collect::<String>();
    let head = lines.next().map_err(bad)?.unwrap_or_default();
    let head = String::from_utf8_lossy(head).into_owned();
    let mut heads = head.trim_start_matches('\u{feff}').split(',');
    let corner = bare(heads.next().unwrap_or_default());
    if !matches!(corner, "" | "V1") {
        return Err(Failure(format!("the table does not begin with V1, but with {:?}", short(corner))));
    }
    if heads.clone().count() > Names::MAX_ROWS + 1000 {
        return Err(Failure("the table has more columns than any that is published".into()));
    }
    // Which of two with the same name is the right one, nobody can know. The parts of China and Mexico have names of their own.
    let mut there = HashSet::new();
    if let Some(h) = heads.clone().map(bare).find(|h| !there.insert(*h)) {
        return Err(Failure(format!("the column {} is there twice", short(h))));
    }
    let columns: Vec<Label> = heads.map(|h| label(h).ok_or_else(|| unknown(&short(h)))).collect::<Result<_, _>>()?;

    let mut economies: Vec<Economy> = Vec::new();
    let mut sectors: Vec<Sector> = Vec::new();
    for c in &columns {
        match c {
            Label::Industry(e, s) => {
                if !economies.contains(e) {
                    economies.push(e.clone());
                }
                if !sectors.contains(s) {
                    sectors.push(s.clone());
                }
            }
            Label::Primary(_) => return Err(Failure("the table has its value added in a column".into())),
            Label::Final(..) | Label::Output => {}
        }
    }
    economies.sort_by_key(|e| (e.country().is_none(), e.to_string()));
    sectors.sort();
    let covered: Vec<Covers> = sectors.iter().map(Covers::of).collect::<Result<_, _>>()?;
    for (i, c) in covered.iter().enumerate() {
        if let Some(j) = covered[i + 1..].iter().position(|d| c.overlaps(d)) {
            let other = &sectors[i + 1 + j];
            return Err(Failure(format!("the table has both {} and {other}, which are not apart", sectors[i])));
        }
    }
    let names = Names {
        name: "OECD Inter-Country Input-Output Tables".into(),
        year,
        unit: "MIO_USD".into(),
        economies,
        sectors,
        final_uses: FINAL_USES.iter().map(|(n, k)| (n.to_string(), *k)).collect(),
        primary: PRIMARY.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
    };
    let n = names.len();
    if n == 0 || n > Names::MAX_ROWS {
        return Err(Failure(format!("a table with {n} rows of industries is none that Dragonfly can use")));
    }
    let row_of = |e: &Economy, s: &Sector| Some(names.row(names.economy(e)?, names.sectors.binary_search(s).ok()?));
    enum Column {
        Industry(usize),
        Final(usize),
        Output,
    }
    let mut seen = vec![false; n];
    let mut columns_to = Vec::with_capacity(columns.len());
    for c in &columns {
        columns_to.push(match c {
            Label::Industry(e, s) => {
                let at = row_of(e, s).expect("the names were taken from the columns");
                seen[at] = true;
                Column::Industry(at)
            }
            Label::Final(e, u) => {
                let e = names
                    .economy(e)
                    .ok_or_else(|| Failure(format!("the table has final uses of {e}, and no industry")))?;
                Column::Final(e * FINAL_USES.len() + u)
            }
            Label::Primary(_) | Label::Output => Column::Output,
        });
    }
    if let Some(at) = seen.iter().position(|s| !s) {
        return Err(Failure(format!("the table has no column {}", names.label(at))));
    }

    let mut inputs = Matrix::zeros(n, n);
    let mut finals = Matrix::zeros(n, names.economies.len() * FINAL_USES.len());
    let mut primary = Matrix::zeros(PRIMARY.len(), n);
    let mut published = vec![0.0; n];
    // Which rows were there.
    let mut industries = vec![false; n];
    let mut others = [false; PRIMARY.len()];
    let mut rows = HashSet::new();
    let mut values = Vec::with_capacity(columns.len());
    loop {
        let number_of_line = lines.number + 1;
        let Some(line) = lines.next().map_err(bad)? else { break };
        if line.is_empty() {
            continue;
        }
        let mut fields = line.split(|b| *b == b',');
        let first = String::from_utf8_lossy(fields.next().unwrap_or_default()).into_owned();
        let row = label(&first).ok_or_else(|| unknown(&short(&first)))?;
        if !rows.insert(bare(&first).to_owned()) {
            return Err(Failure(format!("line {number_of_line}: the row {} is there twice", short(bare(&first)))));
        }
        values.clear();
        for f in fields {
            let f = f.trim_ascii();
            let f = f.strip_prefix(b"\"").and_then(|f| f.strip_suffix(b"\"")).unwrap_or(f);
            values.push(number(f).ok_or_else(|| Failure(format!("line {number_of_line}: a value is no number")))?);
        }
        if values.len() != columns.len() {
            let (has, should) = (values.len(), columns.len());
            return Err(Failure(format!("line {number_of_line} has {has} values and not {should}")));
        }
        match &row {
            Label::Industry(e, s) => {
                let at =
                    row_of(e, s).ok_or_else(|| Failure(format!("the table has a row {e}_{s} and no such column")))?;
                industries[at] = true;
                for (value, column) in values.iter().zip(&columns_to) {
                    match column {
                        Column::Industry(j) => inputs[(at, *j)] += value,
                        Column::Final(u) => finals[(at, *u)] += value,
                        Column::Output => published[at] += value,
                    }
                }
            }
            Label::Primary(p) => {
                others[*p] = true;
                for (value, column) in values.iter().zip(&columns_to) {
                    // The rest are taxes on what is bought for final use.
                    if let Column::Industry(j) = column {
                        primary[(*p, *j)] += value;
                    }
                }
            }
            // The sums of the columns. They are worked out again.
            Label::Output => {}
            Label::Final(..) => return Err(unknown(&short(&first))),
        }
    }
    if let Some(at) = industries.iter().position(|t| !t) {
        return Err(Failure(format!("the table has no row {}", names.label(at))));
    }
    if let Some(p) = others.iter().position(|t| !t) {
        return Err(Failure(format!("the table has no row {}", PRIMARY[p].0)));
    }
    let table = Table::new(names, inputs, finals, primary, vec![file.provenance.clone()], TOLERANCE)?;
    if columns.contains(&Label::Output) {
        let least = table.output.iter().sum::<f64>() * 1e-9;
        let off = |i: &usize| (table.output[*i] - published[*i]).abs() > TOLERANCE * table.output[*i].max(least);
        if let Some(i) = (0..n).find(off) {
            let (label, sum) = (table.names.label(i), table.output[i]);
            return Err(Failure(format!("{label} adds up to {sum}, and the table says {}", published[i])));
        }
    }
    Ok(table)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figaro;
    use crate::testing::{document, sector_value};
    use dragonfly_core::world;
    use std::io::Write;

    fn made_up() -> Table {
        read(&document(world::OECD.as_bytes()), 2024).unwrap()
    }

    #[test]
    fn the_made_up_world_is_the_same_in_both_forms() {
        let (oecd, eurostat) = (made_up(), figaro::read(&[document(world::FIGARO.as_bytes())], 2024).unwrap());
        assert_eq!(oecd.names.economies, eurostat.names.economies);
        assert_eq!(oecd.inputs, eurostat.inputs);
        assert_eq!(oecd.output, eurostat.output);
        assert_eq!(oecd.names.unit, "MIO_USD");
        let (a, b) = (oecd.solve(1).unwrap(), eurostat.solve(1).unwrap());
        assert_eq!(a.inverse, b.inverse);
    }

    #[test]
    fn names_with_underscores() {
        let of = |t: &str| label(t).unwrap_or_else(|| panic!("{t}"));
        let industry = |e: &str, s: &str| Label::Industry(e.parse().unwrap(), s.parse().unwrap());
        assert_eq!(of("S8_O_C17_18"), industry("S8_O", "C17_18"));
        assert_eq!(of("S8_O_C241_2431"), industry("S8_O", "C241_2431"));
        assert_eq!(of("E_O_E"), industry("E_O", "E"));
        assert_eq!(of("O_O_O"), industry("O_O", "O"));
        assert_eq!(of("AUS_J62_63"), industry("AUS", "J62_63"));
        assert_eq!(of("\"CN2_C302T309\""), industry("CHN", "C302T309"));
        assert_eq!(of("MX1_A01"), industry("MEX", "A01"));
        assert_eq!(of("WXD_T"), industry("WXD", "T"));
        assert_eq!(of("ROW_GFCF"), Label::Final(Economy::rest_of_world(), 3));
        assert_eq!(of("A9_O_HFCE"), Label::Final("A9_O".parse().unwrap(), 0));
        for bad in ["", "XXX_C26", "USA", "USA_", "_C26", "USA_X26", "S8_C26", "HFCE_USA", "DISC"] {
            assert_eq!(label(bad), None, "{bad}");
        }
    }

    #[test]
    fn china_in_two_parts_is_one_country() {
        // Tokelau plays China, and is split into thirds of its two industries.
        let whole = world::OECD.replace("TKL", "CHN");
        let mut lines = whole.lines();
        let head: Vec<&str> = lines.next().unwrap().split(',').collect();
        let mut out = vec![];
        let split = |cell: &str, share: f64| (cell.parse::<f64>().unwrap() * share).to_string();
        let widen = |cells: Vec<String>, titles: bool| -> String {
            let mut row = Vec::new();
            for (h, c) in head.iter().zip(cells) {
                match h.strip_prefix("CHN_").filter(|s| s.starts_with('C')) {
                    Some(s) if titles => row.extend([format!("CN1_{s}"), format!("CN2_{s}")]),
                    Some(_) => row.extend([split(&c, 0.25), split(&c, 0.75)]),
                    None => row.push(c),
                }
            }
            row.join(",")
        };
        out.push(widen(head.iter().map(|h| h.to_string()).collect(), true));
        for line in lines {
            let cells: Vec<String> = line.split(',').map(str::to_string).collect();
            match cells[0].strip_prefix("CHN_") {
                Some(s) => {
                    for (part, share) in [("CN1", 0.5), ("CN2", 0.5)] {
                        let mut some = vec![format!("{part}_{s}")];
                        some.extend(cells[1..].iter().map(|c| split(c, share)));
                        out.push(widen(some, false));
                    }
                }
                None => out.push(widen(cells, false)),
            }
        }
        let t = read(&document(out.join("\n").as_bytes()), 2024).unwrap();
        let one = read(&document(whole.as_bytes()), 2024).unwrap();
        assert_eq!(t.hash(), one.hash());
        assert_eq!(sector_value(&t, "CHN_C26", "USA_C26"), 360.0);
    }

    #[test]
    fn archives_have_a_table_for_each_year() {
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for name in ["ReadMe.txt", "2023_SML.csv", "2024_SML.csv"] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            let text = if name.starts_with("2024") { world::OECD } else { "nothing" };
            zip.write_all(text.as_bytes()).unwrap();
        }
        let zip = document(&zip.finish().unwrap().into_inner());
        assert_eq!(read(&zip, 2024).unwrap().hash(), made_up().hash());
        assert!(read(&zip, 2022).unwrap_err().0.contains("no table of 2022"));
        assert_eq!(years(&zip).unwrap(), [2023, 2024]);
        let mut one = document(world::OECD.as_bytes());
        assert!(years(&one).unwrap().is_empty());
        one.provenance.url = format!("{PAGE}#2024_SML.csv");
        assert_eq!(years(&one).unwrap(), [2024]);
        for (name, year) in [
            ("2022_SML.csv", Some(2022)),
            ("ICIO2023_2020.csv", Some(2020)),
            ("folder/2019.CSV", Some(2019)),
            ("ReadMe_2025.xlsx", None),
            ("table.csv", None),
        ] {
            assert_eq!(year_of(name), year, "{name}");
        }
    }

    #[test]
    fn what_it_does_not_know_it_refuses() {
        let good = world::OECD;
        let why = |text: &str| read(&document(text.as_bytes()), 2024).unwrap_err().0;
        assert!(why("").contains("no rows") || why("").contains("0 rows"), "{}", why(""));
        assert!(why("<html>Please prove that you are human</html>").contains("does not begin with V1"));
        assert!(why(&good.replacen("USA_C26", "USA_X26", 1)).contains("USA_X26"));
        assert!(why(&good.replacen("TKL_HFCE", "TKL_DISC", 1)).contains("TKL_DISC"));
        assert!(why(&good.replace("\nVA,", "\nTLS,")).contains("twice"));
        let without = |start: &str| good.lines().filter(|l| !l.starts_with(start)).collect::<Vec<_>>().join("\n");
        assert!(why(&without("VA,")).contains("no row VA"));
        assert!(why(&without("NIU_C26,")).contains("no row NIU_C26"));
        assert!(why(&good.replacen(",360,", ",361,", 1)).contains("does not add up"));
        assert!(why(&good.replacen(",360,", ",,", 1)).contains("a value is no number"));
        assert!(why(&good.replacen(",360,", ",", 1)).contains("values and not"));
        // The sums that the table itself gives.
        let line = good.lines().find(|l| l.starts_with("SPM_C24,")).unwrap();
        let wrong = format!("{}7", line);
        assert!(why(&good.replacen(line, &wrong, 1)).contains("and the table says"));
        let twice = good.replace("_C24", "_C24A").replace("_C26", "_C24");
        assert!(why(&twice).contains("not apart"), "{}", why(&twice));
        // A column that is there twice changes no sum if one of them is empty, but nobody knows which one is right.
        for column in ["USA_C26", "USA_HFCE", "OUT"] {
            let more = |(i, l): (usize, &str)| format!("{l},{}", if i == 0 { column } else { "0" });
            let twice = good.lines().enumerate().map(more).collect::<Vec<_>>().join("\n");
            let e = why(&twice);
            assert!(e.contains(&format!("the column {column} is there twice")), "{e}");
        }
    }

    #[test]
    fn a_country_that_the_table_does_not_name() {
        let mut names = made_up().names;
        let c = |s: &str| s.parse::<Country>().unwrap();
        assert_eq!(place(&names, c("USA")), Some(4));
        assert_eq!(place(&names, c("KGZ")), None, "this table has no rest of the world");
        names.economies.push("ROW".parse().unwrap());
        assert_eq!(place(&names, c("KGZ")), Some(5));
        names.economies.push("S4_O".parse().unwrap());
        assert_eq!(place(&names, c("KGZ")), Some(6));
        assert_eq!(place(&names, c("GEO")), Some(5));
        // Every country is in exactly one place of the edition of 2026.
        for country in Country::all() {
            let groups = REGIONS.iter().filter(|r| r.1.split_whitespace().any(|x| x == country.iso3())).count();
            let right = usize::from(!country.in_icio() && country.iso3() != "ATA");
            assert_eq!(groups, right, "{country}");
        }
    }
}
