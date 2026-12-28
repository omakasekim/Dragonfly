//! Keeps the program of an agent from writing where Dragonfly keeps its documents and its runs.
//!
//! An agent needs none of these files: it gets a text and gives one back. But many of them can run commands of their own, and
//! what they read comes from the web. One that is fooled could put a notice into the store that nobody has ever published,
//! and the program would find every word of it. So the folders are read-only for whatever it starts.
//!
//! This stops a program that has gone astray. It is no prison for one that wants to break out.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

const SEATBELT: &str = "/usr/bin/sandbox-exec";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    Seatbelt,
    Bubblewrap(PathBuf),
    /// Why there is none.
    None(String),
}

/// What there is on this system. Tried once by running something harmless in it.
fn found() -> &'static Kind {
    static FOUND: OnceLock<Kind> = OnceLock::new();
    FOUND.get_or_init(|| {
        let works = |program: &Path, args: &[&str]| {
            let mut c = Command::new(program);
            c.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            c.status().is_ok_and(|s| s.success())
        };
        if cfg!(target_os = "macos") {
            if works(Path::new(SEATBELT), &["-p", "(version 1)(allow default)", "/usr/bin/true"]) {
                return Kind::Seatbelt;
            }
            return Kind::None(
                "sandbox-exec does not work here, perhaps because Dragonfly runs in a sandbox itself".into(),
            );
        }
        let places = ["/usr/bin/bwrap", "/usr/local/bin/bwrap", "/bin/bwrap"].map(PathBuf::from);
        match places.into_iter().find(|p| p.exists()) {
            None => Kind::None("bubblewrap (bwrap) is not installed".into()),
            Some(b) if works(&b, &["--die-with-parent", "--dev-bind", "/", "/", "--", "/bin/true"]) => {
                Kind::Bubblewrap(b)
            }
            Some(_) => Kind::None("bubblewrap is installed, but the system does not let it make namespaces".into()),
        }
    })
}

/// The name of what keeps an agent out, or why nothing does.
pub fn kind() -> Result<&'static str, String> {
    match found() {
        Kind::Seatbelt => Ok("sandbox-exec"),
        Kind::Bubblewrap(_) => Ok("bubblewrap"),
        Kind::None(why) => Err(why.clone()),
    }
}

/// The command, started so that it and everything that it starts cannot change what is in these folders. They have to be there.
pub fn read_only(folders: &[&Path], argv: Vec<String>) -> Result<Vec<String>, String> {
    let mut paths = Vec::new();
    for f in folders {
        // The system compares paths without links in them, and on macOS /tmp is one.
        let real = f.canonicalize().map_err(|e| format!("{}: {e}", f.display()))?;
        paths.push(real.to_str().ok_or_else(|| format!("{}: this path is not UTF-8", f.display()))?.to_string());
    }
    let mut out: Vec<String> = match found() {
        Kind::None(why) => return Err(why.clone()),
        Kind::Seatbelt => {
            if let Some(p) = paths.iter().find(|p| p.contains(['"', '\\', '\n'])) {
                return Err(format!("{p:?} has a character in it that a rule of sandbox-exec cannot have"));
            }
            let rules: String = paths.iter().map(|p| format!("(deny file-write* (subpath \"{p}\"))")).collect();
            vec![SEATBELT.into(), "-p".into(), format!("(version 1)(allow default){rules}")]
        }
        Kind::Bubblewrap(b) => {
            let mut out = vec![b.display().to_string()];
            out.extend(["--die-with-parent", "--dev-bind", "/", "/"].map(String::from));
            out.extend(paths.into_iter().flat_map(|p| ["--ro-bind".to_string(), p.clone(), p]));
            out.push("--".into());
            out
        }
    };
    out.extend(argv);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(folders: &[&Path], script: &str) -> Option<bool> {
        let argv = match read_only(folders, ["/bin/sh", "-c", script].map(String::from).to_vec()) {
            Ok(argv) => argv,
            // In a container or inside of another sandbox there is none, and then `kind` says so.
            Err(why) => {
                assert_eq!(kind().unwrap_err(), why);
                return None;
            }
        };
        Some(Command::new(&argv[0]).args(&argv[1..]).stderr(Stdio::null()).status().unwrap().success())
    }

    #[test]
    fn an_agent_reads_and_does_not_write() {
        let d = tempfile::tempdir().unwrap();
        let (data, runs, other) = (d.path().join("data"), d.path().join("my runs"), d.path().join("other"));
        for f in [&data, &runs, &other] {
            std::fs::create_dir(f).unwrap();
            std::fs::write(f.join("x"), "before").unwrap();
        }
        let folders = [data.as_path(), runs.as_path()];
        for f in &folders {
            let at = f.join("x").display().to_string();
            if run(&folders, &format!("cat '{at}'")) == Some(true) {
                assert_eq!(run(&folders, &format!("echo no > '{at}'")), Some(false));
                assert_eq!(run(&folders, &format!("rm '{at}'")), Some(false));
                assert_eq!(run(&folders, &format!("/bin/sh -c \"echo no > '{at}'\"")), Some(false), "nor its children");
                assert_eq!(run(&folders, &format!("mv '{}' '{}.away'", f.display(), f.display())), Some(false));
            }
            assert_eq!(std::fs::read_to_string(f.join("x")).unwrap(), "before");
        }
        let at = other.join("x");
        if run(&folders, &format!("echo after > '{}'", at.display())).is_some() {
            assert_eq!(std::fs::read_to_string(at).unwrap(), "after\n", "elsewhere it may write");
        }
        assert!(read_only(&[Path::new("/no/such/folder")], vec![]).unwrap_err().contains("/no/such/folder"));
    }
}
