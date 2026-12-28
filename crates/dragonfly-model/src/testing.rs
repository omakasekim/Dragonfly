//! What the tests of several parts need.

use std::sync::LazyLock;

use dragonfly_core::{ContentHash, Document, Provenance};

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

/// What one industry sells to another, both as `USA_C26`.
pub fn sector_value(t: &Table, from: &str, to: &str) -> f64 {
    let row = |label: &str| (0..t.names.len()).find(|i| t.names.label(*i) == label).expect("a row");
    t.inputs[(row(from), row(to))]
}
