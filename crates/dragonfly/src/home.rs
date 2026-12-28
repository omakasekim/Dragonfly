//! Where things are on this computer.

use std::path::PathBuf;

use dragonfly_core::Failure;

/// The folder with the documents, the tables and the audit log: what was asked for, or else the usual place of the system.
pub fn data(given: Option<PathBuf>) -> Result<PathBuf, Failure> {
    find(given, &|name| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from), cfg!(target_os = "macos"))
}

fn find(given: Option<PathBuf>, get: &dyn Fn(&str) -> Option<PathBuf>, mac: bool) -> Result<PathBuf, Failure> {
    // The specification of these folders says that a relative one is to be ignored.
    let shared = || get("XDG_DATA_HOME").filter(|p| p.is_absolute()).map(|p| p.join("dragonfly"));
    let usual = || {
        let home = get("HOME")?;
        Some(home.join(if mac { "Library/Application Support/dragonfly" } else { ".local/share/dragonfly" }))
    };
    let found = given.or_else(|| get("DRAGONFLY_HOME")).or_else(shared).or_else(usual);
    found.ok_or_else(|| "there is no home folder here: say with --data where the data shall be".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_that_is_named_counts() {
        let at = |given: Option<&str>, set: &[(&str, &str)], mac| {
            let get = |n: &str| set.iter().find(|s| s.0 == n).map(|s| PathBuf::from(s.1));
            find(given.map(PathBuf::from), &get, mac).map(|p| p.display().to_string())
        };
        let all = [("DRAGONFLY_HOME", "/d"), ("XDG_DATA_HOME", "/x"), ("HOME", "/h")];
        assert_eq!(at(Some("here"), &all, true).unwrap(), "here");
        assert_eq!(at(None, &all, true).unwrap(), "/d");
        assert_eq!(at(None, &all[1..], true).unwrap(), "/x/dragonfly");
        assert_eq!(at(None, &all[2..], true).unwrap(), "/h/Library/Application Support/dragonfly");
        assert_eq!(at(None, &all[2..], false).unwrap(), "/h/.local/share/dragonfly");
        assert_eq!(at(None, &[("XDG_DATA_HOME", "x"), ("HOME", "/h")], false).unwrap(), "/h/.local/share/dragonfly");
        assert!(at(None, &[], false).unwrap_err().0.contains("--data"));
    }
}
