//! Eurostat's FIGARO tables, industry by industry: the default table. 49 countries and the rest of the world with 64
//! industries each, every year from 2010 on, to be had without a key.

use std::collections::HashMap;

use dragonfly_core::{Country, Document, Economy, Failure, Request, Sector, Timestamp};

use crate::Covers;
use crate::dense::Matrix;
use crate::lines::{Lines, number, unpacked};
use crate::table::{FinalUse, Names, Table};

pub const SOURCE: &str = "figaro";
pub const LICENCE: &str = "CC BY 4.0. Source: Eurostat, FIGARO tables. Eurostat keeps the data for countries outside the EU, \
     EFTA and the candidates for the EU from commercial use: https://ec.europa.eu/eurostat/web/main/help/copyright-notice";

const API: &str = "https://ec.europa.eu/eurostat/api/dissemination/sdmx/2.1";

/// The data sets with the first year in each. The last one grows by a year every summer.
const SETS: [(i16, &str); 4] =
    [(2010, "NAIO_10_FCP_II1"), (2014, "NAIO_10_FCP_II2"), (2018, "NAIO_10_FCP_II3"), (2022, "NAIO_10_FCP_II4")];

/// The data set that has a year.
pub fn data_set(year: i16) -> Result<&'static str, Failure> {
    let set = SETS.iter().rev().find(|s| s.0 <= year);
    set.map(|s| s.1).ok_or_else(|| Failure(format!("FIGARO begins with 2010 and has no year {year}")))
}

/// The first year of the data set that has the newest tables.
pub const NEWEST: i16 = SETS[SETS.len() - 1].0;

/// The first and the last year in the same data set as `year`. The newest data set still grows: it has no last year.
pub fn neighbours(year: i16) -> Result<(i16, Option<i16>), Failure> {
    data_set(year)?;
    let at = SETS.iter().rposition(|s| s.0 <= year).unwrap_or(0);
    Ok((SETS[at].0, SETS.get(at + 1).map(|next| next.0 - 1)))
}

/// The years that a file has.
pub fn years(file: &Document) -> Result<Vec<i16>, Failure> {
    let fail = |what: String| Failure(format!("{}: {what}", file.provenance.url));
    let text = unpacked(file.open()?, 1 << 20).map_err(|e| fail(e.to_string()))?;
    let mut lines = Lines::new(text, 4096);
    let head = lines.next().map_err(|e| fail(e.to_string()))?.unwrap_or_default();
    let head = String::from_utf8_lossy(head).into_owned();
    let mut years: Vec<i16> = head.split('\t').skip(1).filter_map(crate::lines::year).collect();
    years.sort_unstable();
    Ok(years)
}

/// How to ask for a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The data set as one packed file: 75 MB for the three years from 2022 on. One question, which the server answers from
    /// a file that it has ready; but if the line breaks, everything has to come again.
    Whole,
    /// One year, in 50 answers of about 1 MB, one for each buying country. The server has to put each of them together.
    Slices,
}

/// The questions to the server for one year.
pub fn requests(year: i16, way: Way) -> Result<Vec<Request>, Failure> {
    let set = data_set(year)?;
    let form = "format=TSV&compressed=true";
    let ask = |url: String, max: u64| {
        let week = std::time::Duration::from_secs(7 * 24 * 3600);
        Request::new(SOURCE, url, LICENCE).max_bytes(max).fresh_for(week).timeout(std::time::Duration::from_secs(180))
    };
    Ok(match way {
        Way::Whole => vec![ask(format!("{API}/data/{set}/?{form}"), 300 << 20)],
        Way::Slices => {
            let countries = Country::all().filter(|c| c.in_figaro()).map(|c| c.eurostat());
            let slice = |to: &str| {
                let of = format!("startPeriod={year}&endPeriod={year}&{form}");
                ask(format!("{API}/data/{set}/A...{to}.MIO_EUR.?{of}"), 32 << 20)
            };
            countries.chain([REST]).map(slice).collect()
        }
    })
}

/// The question when a data set was last changed, and which years it has. The answer is small.
pub fn release_request(year: i16) -> Result<Request, Failure> {
    let set = data_set(year)?.to_ascii_lowercase();
    Ok(Request::new(SOURCE, format!("{API}/dataflow/ESTAT/{set}?references=none"), LICENCE).max_bytes(1 << 20))
}

/// What Eurostat says about a data set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    /// Such as `2026-07-20T11:00:00+0200`.
    pub updated: String,
    pub first_year: i16,
    pub last_year: i16,
}

impl Release {
    /// The moment of the last change.
    pub fn changed(&self) -> Result<Timestamp, Failure> {
        let at = Timestamp::strptime("%Y-%m-%dT%H:%M:%S%z", &self.updated);
        at.or_else(|_| self.updated.parse()).map_err(|_| Failure(format!("{:?} is no moment", self.updated)))
    }
}

/// Reads the answer to [`release_request`].
pub fn release(xml: &str) -> Result<Release, Failure> {
    // Each note is a title and then its type: `<c:AnnotationTitle>2024</...><c:AnnotationType>OBS_PERIOD_...</...>`.
    let note = |kind: &str| {
        let end = xml.find(&format!("AnnotationType>{kind}<"))?;
        let title = xml[..end].rsplit_once("AnnotationTitle>")?.0.rsplit_once("AnnotationTitle>")?.1;
        title.split_once('<').map(|t| t.0.trim())
    };
    let missing = |kind: &str| Failure(format!("Eurostat's description of the data set has no {kind}"));
    let year = |kind: &str| note(kind).and_then(|y| y.parse().ok()).ok_or_else(|| missing(kind));
    Ok(Release {
        updated: note("UPDATE_DATA").filter(|t| t.len() < 40).ok_or_else(|| missing("UPDATE_DATA"))?.to_string(),
        first_year: year("OBS_PERIOD_OVERALL_OLDEST")?,
        last_year: year("OBS_PERIOD_OVERALL_LATEST")?,
    })
}

/// The rest of the world in FIGARO.
const REST: &str = "WRL_REST";
/// The country itself, where the source of a payment is not another country. In the tables of 2026 only the primary inputs
/// have it; what an industry buys at home stands under the code of the country.
const DOMESTIC: &str = "DOM";

const FINAL_USES: [(&str, FinalUse); 5] = [
    ("P3_S13", FinalUse::Consumption),
    ("P3_S14", FinalUse::Consumption),
    ("P3_S15", FinalUse::Consumption),
    ("P51G", FinalUse::Investment),
    ("P5M", FinalUse::Stocks),
];

/// The primary inputs, and whether they are value added at basic prices. The others are taxes less subsidies on the products
/// that an industry uses, and purchases abroad, which only households have.
const PRIMARY: [(&str, bool); 6] =
    [("D21X31", false), ("OP_RES", false), ("OP_NRES", false), ("D1", true), ("D29X39", true), ("B2A3G", true)];

/// Eurostat gives three decimals, and the published tables add up to within a hundred millionth.
const TOLERANCE: f64 = 1e-6;

/// The names that occur in one column of the file, numbered as they come.
#[derive(Default)]
struct Labels {
    numbers: HashMap<Vec<u8>, u16>,
    names: Vec<String>,
    /// Most lines repeat the name of the line before.
    last: Option<(Vec<u8>, u16)>,
}

impl Labels {
    const MOST: usize = 1000;

    fn number(&mut self, name: &[u8]) -> Option<u16> {
        if let Some((last, n)) = &self.last
            && last == name
        {
            return Some(*n);
        }
        let n = match self.numbers.get(name) {
            Some(n) => *n,
            None => {
                let text = std::str::from_utf8(name).ok().filter(|t| (1..=40).contains(&t.len()))?;
                let n = u16::try_from(self.names.len()).ok().filter(|_| self.names.len() < Labels::MOST)?;
                self.names.push(text.to_string());
                self.numbers.insert(name.to_vec(), n);
                n
            }
        };
        self.last = Some((name.to_vec(), n));
        Some(n)
    }
}

/// One value, with the numbers of its four names.
struct Cell {
    buyer: u16,
    seller: u16,
    to: u16,
    from: u16,
    value: f64,
}

const COLUMNS: [&str; 6] = ["freq", "ind_use", "ind_ava", "c_dest", "unit", "c_orig"];

/// Reads one year from the answers to [`requests`], in the form TSV. All of it has to be there: a cell without a value is
/// not a 0.
pub fn read(files: &[Document], year: i16) -> Result<Table, Failure> {
    let (mut buyers, mut sellers) = (Labels::default(), Labels::default());
    let (mut to, mut from) = (Labels::default(), Labels::default());
    let mut cells: Vec<Cell> = Vec::new();
    for file in files {
        file.check()?;
        let fail = |what: String| Failure(format!("{}: {what}", file.provenance.url));
        // Six times what the three years from 2022 on have.
        let text = unpacked(file.open()?, 4 << 30).map_err(|e| fail(e.to_string()))?;
        let mut lines = Lines::new(text, 4096);
        let head = lines.next().map_err(|e| fail(e.to_string()))?.unwrap_or_default();
        let head = String::from_utf8_lossy(head).into_owned();
        let mut heads = head.split('\t').map(str::trim);
        let names: Vec<&str> =
            heads.next().unwrap_or_default().split(',').map(|n| n.split('\\').next().unwrap()).collect();
        if names != COLUMNS {
            return Err(fail(format!("the file does not begin with {}", COLUMNS.join(","))));
        }
        let column = heads.position(|y| y.parse() == Ok(year));
        let column = column.ok_or_else(|| fail(format!("the file has no year {year}")))?;
        loop {
            let number_of_line = lines.number + 1;
            let bad = |what: &str| fail(format!("line {number_of_line}: {what}"));
            let Some(line) = lines.next().map_err(|e| fail(e.to_string()))? else { break };
            let mut fields = line.split(|b| *b == b'\t');
            let mut keys = fields.next().unwrap_or_default().split(|b| *b == b',');
            let mut key = || keys.next().unwrap_or_default();
            let (freq, buyer, seller, dest, unit, orig) = (key(), key(), key(), key(), key(), key());
            if keys.next().is_some() || freq != b"A" || unit != b"MIO_EUR" {
                return Err(bad("it is not about a year in millions of euros"));
            }
            let value = fields.nth(column).ok_or_else(|| bad("a value is missing"))?.trim_ascii();
            // A letter behind the number is a remark, such as `e` for estimated; a colon says that there is no number.
            let value = value.split(|b| *b == b' ').next().unwrap_or_default();
            let value = number(value).ok_or_else(|| bad("the value is no number"))?;
            let cell = (|| {
                let (buyer, seller) = (buyers.number(buyer)?, sellers.number(seller)?);
                Some(Cell { buyer, seller, to: to.number(dest)?, from: from.number(orig)?, value })
            })();
            cells.push(cell.ok_or_else(|| bad("a name is not one of Eurostat's codes"))?);
            if cells.len() > Names::MAX_ROWS * Names::MAX_ROWS {
                return Err(fail("the file has more values than any table".into()));
            }
        }
    }
    let sources = files.iter().map(|f| f.provenance.clone()).collect();
    build(&cells, [&buyers.names, &sellers.names, &to.names, &from.names], year, sources)
}

/// Where a value belongs.
#[derive(Clone, Copy)]
enum Place {
    Sector(usize),
    /// A final use, or a primary input.
    Other(usize),
}

fn build(
    cells: &[Cell],
    [buyers, sellers, to, from]: [&[String]; 4],
    year: i16,
    sources: Vec<dragonfly_core::Provenance>,
) -> Result<Table, Failure> {
    let economy = |code: &String| -> Result<Economy, Failure> {
        if code == REST {
            return Ok(Economy::rest_of_world());
        }
        let country = Country::from_eurostat(code);
        country
            .map(Economy::Country)
            .ok_or_else(|| Failure(format!("the table has an economy {code} that is no country")))
    };
    let mut economies: Vec<Economy> = to.iter().map(economy).collect::<Result<_, _>>()?;
    // By their codes, and the rest of the world at the end.
    economies.sort_by_key(|e| (e.country().is_none(), e.to_string()));
    let mut sectors: Vec<Sector> = Vec::new();
    for code in buyers.iter().filter(|b| FINAL_USES.iter().all(|u| u.0 != b.as_str())) {
        let sector: Sector = code.parse()?;
        Covers::of(&sector)?;
        sectors.push(sector);
    }
    sectors.sort();

    let names = Names {
        name: "Eurostat FIGARO, industry by industry".into(),
        year,
        unit: "MIO_EUR".into(),
        economies,
        sectors,
        final_uses: FINAL_USES.iter().map(|(n, k)| (n.to_string(), *k)).collect(),
        primary: PRIMARY.iter().map(|(n, v)| (n.to_string(), *v)).collect(),
    };
    let sector = |code: &String| names.sectors.iter().position(|s| s.code() == code).map(Place::Sector);
    let other = |list: &[&str], code: &String| list.iter().position(|n| n == code).map(Place::Other);
    let unknown = |code: &String| Failure(format!("the table has a row or column {code} that Dragonfly does not know"));
    let place = |list: &[&str], codes: &[String]| -> Result<Vec<Place>, Failure> {
        codes.iter().map(|c| sector(c).or_else(|| other(list, c)).ok_or_else(|| unknown(c))).collect()
    };
    let buyers = place(&FINAL_USES.map(|u| u.0), buyers)?;
    let sellers = place(&PRIMARY.map(|p| p.0), sellers)?;
    let at = |code: &String| -> Result<usize, Failure> {
        names.economy(&economy(code)?).ok_or_else(|| Failure(format!("the table sells from {code} and never to it")))
    };
    let to: Vec<usize> = to.iter().map(at).collect::<Result<_, _>>()?;
    let from: Vec<Option<usize>> =
        from.iter().map(|c| if c == DOMESTIC { Ok(None) } else { at(c).map(Some) }).collect::<Result<_, _>>()?;

    let n = names.len();
    if n > Names::MAX_ROWS {
        return Err(Failure(format!("a table with {n} rows is larger than any that is published")));
    }
    // What nobody has filled stays without a number.
    let empty = |rows: usize, cols: usize| {
        Matrix::from_columns(rows, cols, vec![f64::NAN; rows * cols]).expect("as many as it needs")
    };
    let mut inputs = empty(n, n);
    let mut finals = empty(n, names.economies.len() * FINAL_USES.len());
    let mut primary = empty(PRIMARY.len(), n);
    for c in cells {
        let to = to[c.to as usize];
        let slot = match (sellers[c.seller as usize], buyers[c.buyer as usize], from[c.from as usize]) {
            (Place::Sector(s), buyer, from) => {
                let row = names.row(from.unwrap_or(to), s);
                match buyer {
                    Place::Sector(b) => &mut inputs[(row, names.row(to, b))],
                    Place::Other(u) => &mut finals[(row, to * FINAL_USES.len() + u)],
                }
            }
            (Place::Other(p), Place::Sector(b), None) => &mut primary[(p, names.row(to, b))],
            // Taxes on what is bought for final use: no industry pays them.
            (Place::Other(_), Place::Other(_), None) => continue,
            (Place::Other(p), _, Some(from)) => {
                let (what, whose) = (PRIMARY[p].0, &names.economies[from]);
                return Err(Failure(format!(
                    "the table has {what} from {whose}, and it can only come from the country itself"
                )));
            }
        };
        if !slot.is_nan() {
            return Err(Failure("the table has a value twice".into()));
        }
        *slot = c.value;
    }
    let left = |m: &Matrix| m.data().iter().filter(|v| v.is_nan()).count();
    let missing = left(&inputs) + left(&finals) + left(&primary);
    if missing > 0 {
        return Err(Failure(format!("the table is not complete: {missing} values are missing, and that is not 0")));
    }
    Table::new(names, inputs, finals, primary, sources, TOLERANCE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{document, sector_value};
    use dragonfly_core::world;

    fn made_up() -> Table {
        read(&[document(world::FIGARO.as_bytes())], 2024).unwrap()
    }

    #[test]
    fn the_made_up_world() {
        let t = made_up();
        let labels: Vec<String> = (0..10).map(|i| t.names.label(i)).collect();
        let right = "NFK_C24 NFK_C26 NIU_C24 NIU_C26 SPM_C24 SPM_C26 TKL_C24 TKL_C26 USA_C24 USA_C26";
        assert_eq!(labels.join(" "), right);
        assert_eq!(t.output, [500.0, 100.0, 0.0, 200.0, 100.0, 400.0, 100.0, 1000.0, 200.0, 800.0]);
        assert_eq!(sector_value(&t, "TKL_C26", "USA_C26"), 360.0);
        // Households, investment and stocks of Tokelau.
        let row = 7;
        let own = 3 * FINAL_USES.len();
        assert_eq!((0..5).map(|u| t.finals[(row, own + u)]).sum::<f64>(), 280.0);
        assert_eq!(t.finals[(row, own + 4)], -10.0, "from the stocks");
        assert_eq!(t.balance, 0.0);
        let s = t.solve(2).unwrap();
        assert_eq!(s.checks.without_output, ["NIU_C24"]);
        assert!(s.checks.output < 1e-14 && s.checks.price < 1e-14, "{:?}", s.checks);
    }

    #[test]
    fn slices_are_the_same_table_whatever_their_order() {
        let mut lines = world::FIGARO.lines();
        let head = lines.next().unwrap();
        let mut parts: Vec<String> = Vec::new();
        for to in ["US", "PM", "TK", "NF", "NU"] {
            let some = world::FIGARO.lines().filter(|l| l.split(',').nth(3) == Some(to));
            parts.push(format!("{head}\n{}\n", some.collect::<Vec<_>>().join("\r\n")));
        }
        let files: Vec<Document> = parts.iter().map(|p| document(p.as_bytes())).collect();
        let (whole, sliced) = (made_up(), read(&files, 2024).unwrap());
        assert_eq!(whole.hash(), sliced.hash());
        assert_eq!(sliced.sources.len(), 5);
    }

    fn why(text: &str, year: i16) -> String {
        read(&[document(text.as_bytes())], year).unwrap_err().0
    }

    #[test]
    fn a_table_that_is_not_whole_or_not_right_is_refused() {
        let good = world::FIGARO;
        let line = good.lines().nth(8).unwrap();
        assert!(why(&good.replacen(&format!("{line}\n"), "", 1), 2024).contains("1 values are missing"));
        assert!(why(&good.replacen(line, &format!("{line}\n{line}"), 1), 2024).contains("a value twice"));
        assert!(why(good, 2023).contains("has no year 2023"));
        let key = line.split('\t').next().unwrap();
        let with = |rest: &str| why(&good.replacen(line, &format!("{key}{rest}"), 1), 2024);
        assert!(with("\t: ").contains("line 9: the value is no number"), "not known is not 0");
        assert!(with("\tNaN ").contains("no number"));
        assert!(with("\t ").contains("no number"));
        assert!(with("").contains("a value is missing"));
        assert!(with(",X\t1 ").contains("not about a year"));
        // One number is wrong: the table no longer adds up.
        assert!(with("\t17 ").contains("does not add up"), "{}", with("\t17 "));
        assert!(why(&good.replace("MIO_EUR", "MIO_NAC"), 2024).contains("millions of euros"));
        assert!(why(&good.replace(",NF", ",QQ"), 2024).contains("an economy QQ that is no country"));
        assert!(why(&good.replace(",C24,", ",X24,"), 2024).contains("X24"));
        assert!(why(&good.replace("P51G", "P51X"), 2024).contains("P51X"));
        assert!(why(&good.replace(",D1,", ",D9,"), 2024).contains("D9"));
        assert!(why("", 2024).contains("does not begin with"));
        assert!(why("<html>please sign in</html>", 2024).contains("does not begin with"));
        assert!(why(good.lines().next().unwrap(), 2024).contains("a table of 0 economies"));
    }

    #[test]
    fn what_the_country_buys_at_home_may_also_be_called_domestic() {
        let own = world::FIGARO.lines().map(|l| {
            let key: Vec<&str> = l.split('\t').next().unwrap().split(',').collect();
            if key[3] == key[5] {
                l.replacen(&format!(",MIO_EUR,{}", key[5]), ",MIO_EUR,DOM", 1)
            } else {
                l.to_string()
            }
        });
        let own = own.collect::<Vec<_>>().join("\n");
        assert_ne!(own, world::FIGARO.trim_end());
        assert_eq!(read(&[document(own.as_bytes())], 2024).unwrap().hash(), made_up().hash());
    }

    #[test]
    fn which_years_come_together() {
        assert_eq!(neighbours(2010).unwrap(), (2010, Some(2013)));
        assert_eq!(neighbours(2021).unwrap(), (2018, Some(2021)));
        assert_eq!(neighbours(2024).unwrap(), (NEWEST, None));
        assert!(neighbours(2009).is_err());
        assert_eq!(years(&document(world::FIGARO.as_bytes())).unwrap(), [2024]);
        assert!(years(&document(b"")).unwrap().is_empty());
        let odd = "freq,ind_use,ind_ava,c_dest,unit,c_orig\\TIME_PERIOD\t-32768\t0\t2024 \t32767\n";
        assert_eq!(years(&document(odd.as_bytes())).unwrap(), [2024]);
    }

    #[test]
    fn questions() {
        let whole = requests(2023, Way::Whole).unwrap();
        assert_eq!(whole.len(), 1);
        assert!(whole[0].url.contains("/data/NAIO_10_FCP_II4/?format=TSV"));
        let slices = requests(2021, Way::Slices).unwrap();
        assert_eq!(slices.len(), 50);
        assert!(slices.iter().any(|r| r.url.contains("II3/A...EL.MIO_EUR.?startPeriod=2021&endPeriod=2021&")));
        assert!(slices.iter().any(|r| r.url.contains("/A...WRL_REST.MIO_EUR.")));
        assert!(requests(2009, Way::Whole).is_err());
        assert_eq!(data_set(2010), Ok("NAIO_10_FCP_II1"));
        assert_eq!(data_set(2027), Ok("NAIO_10_FCP_II4"));
        assert!(release_request(2024).unwrap().url.ends_with("/dataflow/ESTAT/naio_10_fcp_ii4?references=none"));
    }

    #[test]
    fn what_eurostat_says_about_a_release() {
        let note = |title: &str, kind: &str| {
            format!(
                "<c:Annotation><c:AnnotationTitle>{title}</c:AnnotationTitle><c:AnnotationType>{kind}</c:AnnotationType>\
                 </c:Annotation>"
            )
        };
        let all = [
            note("2022", "OBS_PERIOD_OVERALL_OLDEST"),
            note("2024", "OBS_PERIOD_OVERALL_LATEST"),
            note("2026-07-20T11:00:00+0200", "UPDATE_DATA"),
        ];
        let right = Release { updated: "2026-07-20T11:00:00+0200".into(), first_year: 2022, last_year: 2024 };
        assert_eq!(release(&all.concat()), Ok(right));
        assert!(release(&all[..2].concat()).unwrap_err().0.contains("has no UPDATE_DATA"));
        assert!(release("<html>busy</html>").is_err());
    }
}
