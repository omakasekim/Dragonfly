//! Made-up notices for tests, written in a few lines and stored in the form of the Federal Register.

use dragonfly_core::{
    ContentHash, Date, Evidence, Hs6, Instrument, Magnitude, Party, PolicyShock, Store, TradeDirection,
};
use serde_json::{Value, json};

use super::{europe, federal};

/// A notice. Its text is written line by line: `# Heading`, `| a | b |` for the rows of a table with the titles of the columns
/// first, `~ footnote`, `{picture}`, and everything else is a paragraph.
#[derive(Clone)]
pub(crate) struct Draft {
    pub text: String,
    pub about: Value,
    pub later: Vec<Value>,
    /// Whether the President proclaims it.
    pub proclaimed: bool,
}

/// What the European catalogue answers when it is asked for a made-up act, and the act itself: address and content.
pub(crate) fn act(celex: &str) -> Vec<(String, String)> {
    let text = r#"<html xmlns="http://www.w3.org/1999/xhtml"><body><p class="oj-doc-ti">Made up</p>
        <p class="oj-normal">HAS ADOPTED THIS DECISION:</p><p class="oj-ti-art">Article 1</p>
        <p class="oj-normal">Nothing is laid down.</p></body></html>"#;
    let item = format!("https://publications.europa.eu/resource/cellar/{celex}/DOC_1");
    let [celex_is, title, day, item_is] = [celex, "Made up", "2025-06-24", &item].map(|v| json!({ "value": v }));
    let row = json!({ "celex": celex_is, "title": title, "published": day, "item": item_is });
    let json = rows(&[row]);
    let about = europe::about(&json).expect("the form of the catalogue");
    vec![(europe::about_request(celex).url, json), (item, text.into()), (europe::later_request(&about).url, rows(&[]))]
}

/// What it answers if there is no such act.
pub(crate) fn no_act(celex: &str) -> Vec<(String, String)> {
    vec![(europe::about_request(celex).url, rows(&[]))]
}

fn rows(all: &[Value]) -> String {
    json!({ "results": { "bindings": all } }).to_string()
}

/// Comes out on the 24th of June 2025, a week before what it lays down begins.
pub(crate) fn notice(text: &str) -> Draft {
    Draft {
        text: text.into(),
        about: json!({
            "document_number": "2025-99001",
            "type": "Notice",
            "title": "Notice of Action: Something (Made Up)",
            "action": "Notice of action.",
            "abstract": "Nothing of this exists.",
            "dates": null,
            "publication_date": "2025-06-24",
            "citation": "90 FR 199001",
            "html_url": "https://www.federalregister.gov/documents/2025/06/24/2025-99001/made-up",
            "full_text_xml_url": "https://www.federalregister.gov/documents/full_text/xml/2025/06/24/2025-99001.xml",
            "disposition_notes": null,
            "corrections": []
        }),
        later: Vec::new(),
        proclaimed: false,
    }
}

impl Draft {
    pub fn with(mut self, field: &str, value: impl Into<Value>) -> Draft {
        self.about[field] = value.into();
        self
    }

    pub fn proclaimed(mut self) -> Draft {
        self.proclaimed = true;
        self
    }

    /// Another number, and with it other addresses.
    pub fn called(self, number: &str, published: &str) -> Draft {
        let last = number.rsplit('-').next().unwrap_or(number).to_string();
        let path = format!("{}/{number}", published.replace('-', "/"));
        self.with("document_number", number)
            .with("publication_date", published)
            .with("citation", format!("90 FR 1{last}"))
            .with("html_url", format!("https://www.federalregister.gov/documents/{path}/made-up"))
            .with("full_text_xml_url", format!("https://www.federalregister.gov/documents/full_text/xml/{path}.xml"))
    }

    /// The journal finds these later documents that name it.
    pub fn named_by(mut self, others: &[&Draft]) -> Draft {
        self.later.extend(others.iter().map(|d| d.about.clone()));
        self
    }

    fn field(&self, name: &str) -> &str {
        self.about[name].as_str().unwrap_or_default()
    }

    pub fn number(&self) -> &str {
        self.field("document_number")
    }

    pub fn xml(&self) -> String {
        let safe = |t: &str| t.trim().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let (begin, end) = match self.proclaimed {
            true => ("<PRESDOCU><PROCLA>", "</PROCLA></PRESDOCU>"),
            false => ("<NOTICE><PREAMB>", "</NOTICE>"),
        };
        let (from, to) = if self.proclaimed { ("", "") } else { ("</PREAMB><SUPLINF>", "</SUPLINF>") };
        let mut out = format!("{begin}<SUBJECT>{}</SUBJECT>{from}", safe(self.field("title")));
        let mut table = false;
        for line in self.text.lines().map(str::trim).filter(|l| !l.is_empty()) {
            if let Some(row) = line.strip_prefix('|') {
                let cells = row.trim_end_matches('|').split('|').map(safe);
                if table {
                    out += &format!("<ROW>{}</ROW>", cells.map(|c| format!("<ENT>{c}</ENT>")).collect::<String>());
                } else {
                    let heads: String = cells.map(|c| format!("<CHED H=\"1\">{c}</CHED>")).collect();
                    out += &format!("<GPOTABLE><BOXHD>{heads}</BOXHD>");
                    table = true;
                }
                continue;
            }
            if std::mem::take(&mut table) {
                out += "</GPOTABLE>";
            }
            out += &match (line, line.strip_prefix("# "), line.strip_prefix("~ ")) {
                ("{picture}", ..) => "<GPH SPAN=\"3\" DEEP=\"640\"><GID>EN24JN25.001</GID></GPH>".to_string(),
                (_, Some(h), _) => format!("<HD SOURCE=\"HD1\">{}</HD>", safe(h)),
                (_, _, Some(f)) => format!("<FTNT><P>{}</P></FTNT>", safe(f)),
                _ => format!("<P>{}</P>", safe(line)),
            };
        }
        if table {
            out += "</GPOTABLE>";
        }
        out + &format!("{to}<FRDOC>[FR Doc. {} Filed 6-23-25; 8:45 am]</FRDOC>{end}", self.number())
    }

    pub fn url(&self) -> &str {
        self.field("full_text_xml_url")
    }

    pub fn hash(&self) -> ContentHash {
        ContentHash::of(self.xml().as_bytes())
    }

    /// The answers of the journal about it: address and content.
    pub fn answers(&self) -> Vec<(&'static str, String, String)> {
        let json = self.about.to_string();
        let about = federal::about(&json).expect("the form of the journal").0;
        let later = json!({ "count": self.later.len(), "results": self.later }).to_string();
        vec![
            (federal::ABOUT, federal::about_request(&about.number).url, json),
            ("federal_register", self.url().to_string(), self.xml()),
            ("federal_register_later", federal::later_request(&about).url, later),
        ]
    }

    /// As if it had been fetched.
    pub fn put(&self, store: &Store) -> &Draft {
        for (source, url, content) in self.answers() {
            store.keep_bytes(content.as_bytes(), source, &url, "made up").expect("a store");
        }
        self
    }

    pub fn quote(&self, words: &str) -> Evidence {
        Evidence::Notice { quote: words.into(), url: self.url().into(), sha256: self.hash() }
    }

    /// A duty of the United States on goods of Tokelau from the 1st of July 2025.
    pub fn duty(&self, percent: f64, codes: &[&str], quotes: &[&str]) -> PolicyShock {
        self.shock(Instrument::Tariff, Magnitude::AdValoremPct { value: percent }, codes, quotes)
    }

    pub fn shock(&self, instrument: Instrument, magnitude: Magnitude, codes: &[&str], quotes: &[&str]) -> PolicyShock {
        PolicyShock {
            shock_id: "shk_test".parse().expect("an id"),
            timestamp_utc: "2025-07-01T00:00:00Z".parse().expect("a time"),
            source_country: party("USA"),
            target_country: party("TKL"),
            channel: dragonfly_core::Channel::EconomicTrade,
            instrument,
            direction: None,
            hs_codes: codes.iter().map(|c| c.parse::<Hs6>().expect("a code")).collect(),
            hs_revision: None,
            magnitude,
            confidence: 0.5,
            evidence_urls: vec![self.url().into()],
            evidence: quotes.iter().map(|q| self.quote(q)).collect(),
            conditions: Vec::new(),
        }
    }
}

pub(crate) fn party(code: &str) -> Party {
    code.parse().expect("a country")
}

pub(crate) fn on(day: &str) -> Date {
    day.parse().expect("a day")
}

/// The same shock with something else in it.
pub(crate) fn but(mut s: PolicyShock, change: impl FnOnce(&mut PolicyShock)) -> PolicyShock {
    change(&mut s);
    s
}

/// Only imports, or only exports.
pub(crate) fn towards(direction: TradeDirection) -> impl FnOnce(&mut PolicyShock) {
    move |s| s.direction = Some(direction)
}
