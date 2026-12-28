//! Text and files.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use dragonfly_core::Failure;

/// Text from outside for a terminal: without what could move the cursor, set colours or turn the direction of writing, and
/// so make one thing look like another.
pub fn clean(s: &str) -> String {
    let harmless = |c: char| match c {
        '\n' | '\t' => c,
        '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' => '\u{fffd}',
        c if c.is_control() => '\u{fffd}',
        c => c,
    };
    s.chars().map(harmless).collect()
}

/// `clean`, and all on one line of at most `max` characters.
pub fn line(s: &str, max: usize) -> String {
    let s: String = clean(s).split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max { s } else { s.chars().take(max.saturating_sub(1)).collect::<String>() + "…" }
}

/// Either the old content is there afterwards or the new one, also after a loss of power.
pub fn write(path: &Path, bytes: &[u8]) -> Result<(), Failure> {
    let go = || -> std::io::Result<()> {
        let folder = path.parent().ok_or_else(|| std::io::Error::other("it has no folder"))?;
        fs::create_dir_all(folder)?;
        let mut t = tempfile::Builder::new().prefix(".new-").tempfile_in(folder)?;
        t.write_all(bytes)?;
        t.as_file().sync_all()?;
        // Files of a run are for whoever may read the folder, not for the owner alone.
        #[cfg(unix)]
        t.as_file().set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o644))?;
        t.persist(path).map_err(|e| e.error)?;
        fs::File::open(folder)?.sync_all()
    };
    go().map_err(|e| Failure(format!("{}: {e}", path.display())))
}

/// The content of an ordinary file with at most `max` bytes.
pub fn read(path: &Path, max: u64) -> Result<Vec<u8>, Failure> {
    let say = |e: &dyn std::fmt::Display| Failure(format!("{}: {e}", path.display()));
    if !fs::metadata(path).map_err(|e| say(&e))?.is_file() {
        return Err(say(&"it is no ordinary file"));
    }
    read_all(fs::File::open(path).map_err(|e| say(&e))?, max).map_err(|e| say(&e))
}

/// Everything that comes, if it is at most `max` bytes.
pub fn read_all(from: impl Read, max: u64) -> Result<Vec<u8>, Failure> {
    let mut out = Vec::new();
    from.take(max + 1).read_to_end(&mut out).map_err(|e| Failure(e.to_string()))?;
    if out.len() as u64 > max { Err(Failure(format!("it has more than {max} bytes"))) } else { Ok(out) }
}

/// Such as `12 MB`, for a person.
pub fn size(bytes: u64) -> String {
    let b = bytes as f64;
    match bytes {
        0..1000 => format!("{bytes} bytes"),
        1000..1_000_000 => format!("{:.0} kB", b / 1e3),
        1_000_000..10_000_000 => format!("{:.1} MB", b / 1e6),
        10_000_000..1_000_000_000 => format!("{:.0} MB", b / 1e6),
        _ => format!("{:.1} GB", b / 1e9),
    }
}

/// Such as `a, b and c`.
pub fn and(parts: &[String]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.clone(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// `1 month`, `2 months`.
pub fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_outside_is_harmless() {
        assert_eq!(clean("a\x1b[32mfine\u{202e}\r"), "a\u{fffd}[32mfine\u{fffd}\u{fffd}");
        assert_eq!(line(" a\n b  c", 4), "a b…");
        assert_eq!(line("äöü", 3), "äöü");
    }

    #[test]
    fn files_are_whole_and_ordinary() {
        let d = tempfile::tempdir().unwrap();
        let path = d.path().join("a/b.txt");
        write(&path, b"one").unwrap();
        write(&path, b"two").unwrap();
        assert_eq!(read(&path, 3).unwrap(), b"two");
        assert!(read(&path, 2).unwrap_err().0.contains("more than 2 bytes"));
        assert!(read(d.path(), 2).is_err());
        assert_eq!(fs::read_dir(d.path().join("a")).unwrap().count(), 1, "nothing is left behind");
    }

    #[test]
    fn for_a_person() {
        assert_eq!(
            [0, 999, 1000, 1_500_000, 312_400_000, 2_000_000_000].map(size).join(", "),
            "0 bytes, 999 bytes, 1 kB, 1.5 MB, 312 MB, 2.0 GB"
        );
        let v = |s: &[&str]| and(&s.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!((v(&[]), v(&["a"]), v(&["a", "b", "c"])), ("".into(), "a".into(), "a, b and c".into()));
        assert_eq!((count(1, "month"), count(0, "month")), ("1 month".into(), "0 months".into()));
    }
}
