//! What the tests of several parts need.

use std::io::{Cursor, Write};
use std::sync::LazyLock;

use dragonfly_core::{Channel, ContentHash, Document, Evidence, Instrument, Magnitude, PolicyShock, Provenance};

use crate::table::Table;

static FOLDER: LazyLock<tempfile::TempDir> = LazyLock::new(|| tempfile::tempdir().expect("a folder for the tests"));

/// A document with this content, as if somebody had fetched it.
pub fn document(content: &[u8]) -> Document {
    let sha256 = ContentHash::of(content);
    let path = FOLDER.path().join(sha256.to_string());
    if !path.exists() {
        // Two tests may want the same document at the same time.
        let new = tempfile::NamedTempFile::new_in(FOLDER.path()).expect("a file");
        std::fs::write(new.path(), content).expect("a file");
        new.persist(&path).expect("a file");
    }
    let provenance = Provenance {
        source: "made_up".into(),
        url: "https://example.org/made-up".into(),
        fetched_at: "2026-09-01T00:00:00Z".parse().expect("a time"),
        last_modified: None,
        sha256,
        bytes: content.len() as u64,
        licence: "made up".into(),
    };
    Document { provenance, path, total: None }
}

/// A ZIP archive with these files.
pub fn archive(files: &[(&str, &str)]) -> Document {
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for (name, content) in files {
        zip.start_file(*name, zip::write::SimpleFileOptions::default()).expect("a file in an archive");
        zip.write_all(content.as_bytes()).expect("a file in an archive");
    }
    document(&zip.finish().expect("an archive").into_inner())
}

/// The United States against chips from Tokelau.
pub fn shock(instrument: Instrument, magnitude: Magnitude) -> PolicyShock {
    let url = "https://example.org/notice";
    let code = |c: &str| c.parse().expect("a code");
    PolicyShock {
        shock_id: "shk_made_up".parse().expect("an id"),
        timestamp_utc: "2025-07-01T00:00:00Z".parse().expect("a time"),
        source_country: "USA".parse().expect("a country"),
        target_country: "TKL".parse().expect("a country"),
        channel: Channel::EconomicTrade,
        instrument,
        direction: None,
        hs_codes: vec![code("854231"), code("854232")],
        hs_revision: None,
        magnitude,
        confidence: 0.9,
        evidence_urls: vec![url.into()],
        evidence: vec![Evidence::Notice {
            quote: "nothing of this is true".into(),
            url: url.into(),
            sha256: ContentHash::of(b"x"),
        }],
        conditions: vec![],
    }
}

/// What one industry sells to another, both as `USA_C26`.
pub fn sector_value(t: &Table, from: &str, to: &str) -> f64 {
    let row = |label: &str| (0..t.names.len()).find(|i| t.names.label(*i) == label).expect("a row");
    t.inputs[(row(from), row(to))]
}
