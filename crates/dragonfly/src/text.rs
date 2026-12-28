//! Text and files.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;

use dragonfly_core::Failure;

/// Text from outside, for a person or a model: what could move the cursor, set colours or turn the direction of writing is
/// replaced by a mark, and what nobody can see is left out. Else one thing could look like another, and a page could tell
/// a model something that the person beside it does not see.
pub fn clean(s: &str) -> String {
    let harmless = |c: char| match c {
        '\n' | '\t' => Some(c),
        '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => Some('\u{fffd}'),
        c if c.is_control() => Some('\u{fffd}'),
        c if invisible(c) => None,
        c => Some(c),
    };
    s.chars().filter_map(harmless).collect()
}

/// `Default_Ignorable_Code_Point` of Unicode 17: a font shows nothing in their place.
fn invisible(c: char) -> bool {
    matches!(c,
        '\u{ad}' | '\u{34f}' | '\u{61c}' | '\u{115f}'..='\u{1160}' | '\u{17b4}'..='\u{17b5}' | '\u{180b}'..='\u{180f}'
        | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{3164}'
        | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{ffa0}' | '\u{fff0}'..='\u{fff8}' | '\u{1bca0}'..='\u{1bca3}'
        | '\u{1d173}'..='\u{1d17a}' | '\u{e0000}'..='\u{e0fff}')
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

/// With exactly one full stop at its end: a reason comes with or without.
pub fn sentence(s: &str) -> String {
    format!("{}.", s.trim_end().trim_end_matches('.'))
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
        let hidden: String = "obey".chars().map(|c| char::from_u32(0xe0000 + c as u32).unwrap()).collect();
        assert_eq!(
            clean(&format!("a\u{200b}b{hidden}\u{ad}c\u{2028}d\n")),
            "abc\u{fffd}d\n",
            "nothing is said in secret"
        );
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
