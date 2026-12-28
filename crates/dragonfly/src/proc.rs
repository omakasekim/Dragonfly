//! Runs a program that the user has named: with limits of time, output and memory, and an end for all it has started.
//!
//! No shell is between, and the program gets nothing that is not in the [`Job`], apart from the environment of the user,
//! where it finds its own settings.

use std::collections::BTreeSet;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process, kill_process_group, waitid};

pub struct Job<'a> {
    pub argv: &'a [String],
    pub stdin: Vec<u8>,
    pub folder: &'a Path,
    pub env: Vec<(String, String)>,
    pub time: Duration,
    /// Of its output, in bytes.
    pub max_out: usize,
    /// Of it and all that it starts, together.
    pub memory_mb: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum End {
    Code(i32),
    Signal(i32),
    TimeOut,
    Flood,
    Memory,
    Stopped,
}

#[derive(Debug)]
pub struct Ended {
    pub how: End,
    pub out: Vec<u8>,
    /// The last part of it.
    pub err: String,
    pub millis: u64,
}

impl Ended {
    /// Why its output cannot be used. `None` if it came to a good end.
    pub fn problem(&self, job: &Job) -> Option<String> {
        let last = || {
            let said = crate::text::line(&self.err, 500);
            if said.is_empty() { String::new() } else { format!(": {said}") }
        };
        match self.how {
            End::Code(0) => None,
            End::Code(n) => Some(format!("it ended with the code {n}{}", last())),
            End::Signal(n) => Some(format!("it was ended by the signal {n}{}", last())),
            End::TimeOut => Some(format!("it took longer than {} s", job.time.as_secs())),
            End::Flood => Some(format!("it wrote more than {}", crate::text::size(job.max_out as u64))),
            End::Memory => Some(format!("it took more than {} MB of memory", job.memory_mb)),
            End::Stopped => Some("it was stopped".into()),
        }
    }
}

const ERR_KEPT: usize = 8 * 1024;

/// Ends a job when Dragonfly is gone. It is this process that keeps the limits, so after a crash nobody would, and a model
/// would go on answering at the user's cost.
///
/// The guard is `xargs`: it waits for the end of its input, which comes when this process ends, however it ends, and then
/// starts `kill` for its own process group. The job runs in that group. Dropped, it ends the group as well.
struct Guard(Child);

impl Guard {
    /// Nothing where the system has no `xargs`.
    fn start() -> Option<Guard> {
        let mut c = Command::new("/usr/bin/xargs");
        c.args(["/bin/kill", "-KILL", "--"]).env_clear().current_dir("/");
        c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut c, 0);
        let mut guard = Guard(c.spawn().ok()?);
        let group = guard.0.id();
        writeln!(guard.0.stdin.as_mut()?, "-{group}").ok()?;
        Some(guard)
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        // The whole group: if the function that started the job is left by a panic, nothing else ends it.
        if let Some(group) = pid(self.0.id()) {
            let _ = kill_process_group(group, Signal::KILL);
        }
        let _ = self.0.wait();
    }
}

/// `stop` ends the job early. `started` learns the number of the process.
pub fn run(job: &Job, stop: &dyn Fn() -> bool, started: impl FnOnce(u32)) -> Result<Ended, String> {
    let begun = Instant::now();
    let program = job.argv.first().ok_or("there is no program to start")?;
    let mut cmd = Command::new(program);
    cmd.args(&job.argv[1..]).current_dir(job.folder);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("DRAGONFLY_") {
            cmd.env_remove(name);
        }
    }
    cmd.envs(job.env.iter().map(|(k, v)| (k, v)));
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let guard = Guard::start();
    let group = guard.as_ref().and_then(|g| i32::try_from(g.0.id()).ok());
    std::os::unix::process::CommandExt::process_group(&mut cmd, group.unwrap_or(0));
    let mut child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("the program {program:?} is not there"),
        std::io::ErrorKind::ArgumentListTooLong => "the command line is too long for this system: give the prompt on \
             standard input (leave {prompt} out) or as a file ({file})"
            .to_string(),
        _ => format!("cannot start {program:?}: {e}"),
    })?;
    started(child.id());

    let (mut to, input) = (child.stdin.take().expect("piped"), job.stdin.clone());
    // A program that does not read, or is gone, must not hold us up.
    std::thread::spawn(move || {
        let _ = to.write_all(&input);
    });
    let flood = Arc::new(AtomicBool::new(false));
    let out = reader(child.stdout.take().expect("piped"), job.max_out, false, flood.clone());
    let err = reader(child.stderr.take().expect("piped"), ERR_KEPT, true, flood.clone());

    let mut next_look = begun + Duration::from_millis(250);
    let how = loop {
        if exited(&child) {
            break None;
        }
        if flood.load(Ordering::Relaxed) {
            break Some(End::Flood);
        }
        if stop() {
            break Some(End::Stopped);
        }
        if begun.elapsed() > job.time {
            break Some(End::TimeOut);
        }
        if Instant::now() >= next_look {
            if memory_kb(&table(), group.and_then(|g| u32::try_from(g).ok()), child.id()) / 1024 > job.memory_mb {
                break Some(End::Memory);
            }
            // `ps` costs a little, too: a model can take minutes.
            next_look = Instant::now() + Duration::from_millis(1000);
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    let millis = begun.elapsed().as_millis() as u64;
    // Not yet waited for, so its number cannot belong to another process.
    if how.is_some() {
        kill_tree(child.id());
    }
    if let Some(g) = group.and_then(Pid::from_raw).or_else(|| pid(child.id())) {
        let _ = kill_process_group(g, Signal::KILL);
    }
    let status = child.wait().map_err(|e| format!("cannot wait for {program:?}: {e}"))?;
    // Somebody who left the group may still hold the pipe.
    let out = out.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    let err = err.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    let how = match how {
        Some(h) => h,
        // It may have written too much in its last moment.
        None if flood.load(Ordering::Relaxed) => End::Flood,
        None => {
            use std::os::unix::process::ExitStatusExt;
            status.code().map(End::Code).or(status.signal().map(End::Signal)).unwrap_or(End::Code(-1))
        }
    };
    Ok(Ended { how, out, err: String::from_utf8_lossy(&err).into_owned(), millis })
}

/// Reads up to `max` bytes. After that it says so in `flood`, or if `tail` it forgets the beginning.
fn reader(
    mut from: impl Read + Send + 'static,
    max: usize,
    tail: bool,
    flood: Arc<AtomicBool>,
) -> mpsc::Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0; 16 * 1024];
        while let Ok(n) = from.read(&mut buf) {
            if n == 0 {
                break;
            }
            kept.extend_from_slice(&buf[..n]);
            if kept.len() > max {
                if !tail {
                    kept.truncate(max);
                    flood.store(true, Ordering::Relaxed);
                    break;
                }
                kept.drain(..kept.len() - max);
            }
        }
        let _ = tx.send(kept);
    });
    rx
}

fn exited(child: &Child) -> bool {
    let Some(p) = pid(child.id()) else { return true };
    let look = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
    match waitid(WaitId::Pid(p), look) {
        Ok(None) => false,
        Ok(Some(_)) => true,
        Err(rustix::io::Errno::INTR) => false,
        Err(_) => true,
    }
}

fn pid(n: u32) -> Option<Pid> {
    i32::try_from(n).ok().and_then(Pid::from_raw)
}

struct Process {
    id: u32,
    parent: u32,
    group: u32,
    kb: u64,
    /// When it began, which together with its number names it for good.
    start: String,
}

/// Every process, as `ps` tells it on macOS and Linux. Empty where the system does not say.
fn table() -> Vec<Process> {
    let mut ps = Command::new("/bin/ps");
    ps.args(["-axo", "pid=,ppid=,pgid=,rss=,lstart="]).env("LC_ALL", "C").stdin(Stdio::null());
    let Ok(o) = ps.output() else { return vec![] };
    let read = |l: &str| {
        let mut w = l.split_whitespace();
        let mut n = || w.next()?.parse::<u64>().ok();
        let (id, parent, group, kb) = (n()?, n()?, n()?, n()?);
        let start = w.collect::<Vec<_>>().join(" ");
        Some(Process { id: id as u32, parent: parent as u32, group: group as u32, kb, start })
    };
    String::from_utf8_lossy(&o.stdout).lines().filter_map(read).collect()
}

/// `root` and everything below it, and everything in its group.
fn family(all: &[Process], group: Option<u32>, root: u32) -> BTreeSet<u32> {
    let mut ours: BTreeSet<u32> = all.iter().filter(|p| p.id == root || Some(p.group) == group).map(|p| p.id).collect();
    ours.insert(root);
    loop {
        let below: Vec<u32> =
            all.iter().filter(|p| ours.contains(&p.parent) && !ours.contains(&p.id)).map(|p| p.id).collect();
        if below.is_empty() {
            return ours;
        }
        ours.extend(below);
    }
}

fn memory_kb(all: &[Process], group: Option<u32>, root: u32) -> u64 {
    let ours = family(all, group, root);
    all.iter().filter(|p| ours.contains(&p.id)).map(|p| p.kb).sum()
}

fn kill_tree(root: u32) {
    for p in family(&table(), None, root).into_iter().filter_map(pid) {
        let _ = kill_process(p, Signal::KILL);
    }
}

pub fn start_of(p: u32) -> Option<String> {
    table().into_iter().find(|x| x.id == p).map(|x| x.start)
}

/// Ends a program that a killed Dragonfly has left behind. Only if it is that very process.
pub fn kill_left_over(p: u32, start: &str) -> bool {
    if start.is_empty() || start_of(p).as_deref() != Some(start) {
        return false;
    }
    kill_tree(p);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sh(script: &str, time_ms: u64, max_out: usize, memory_mb: u64) -> Ended {
        let argv = ["/bin/sh", "-c", script].map(String::from);
        let job = Job {
            argv: &argv,
            stdin: b"hello".to_vec(),
            folder: Path::new("/"),
            env: vec![("DRAGONFLY_X".into(), "y".into())],
            time: Duration::from_millis(time_ms),
            max_out,
            memory_mb,
        };
        let e = run(&job, &|| false, |_| {}).unwrap();
        assert_eq!(e.problem(&job).is_none(), e.how == End::Code(0));
        e
    }

    #[test]
    fn gives_input_and_takes_output() {
        let e = sh("cat; echo \" $DRAGONFLY_X\"; echo no >&2; exit 3", 10_000, 100, 1000);
        assert_eq!((e.how, e.out.as_slice(), e.err.as_str()), (End::Code(3), b"hello y\n".as_slice(), "no\n"));
    }

    #[test]
    fn a_flood_ends() {
        let e = sh("yes", 20_000, 5000, 1000);
        assert_eq!((e.how, e.out.len()), (End::Flood, 5000));
        assert!(e.millis < 10_000);
    }

    fn gone(p: u32) -> bool {
        // Killed, it stays in the table until its new parent has looked.
        (0..50).any(|_| {
            std::thread::sleep(Duration::from_millis(100));
            start_of(p).is_none()
        })
    }

    #[test]
    fn a_stall_ends_with_its_children() {
        let e = sh("sleep 977 & echo $!; sleep 977", 400, 100, 1000);
        assert_eq!(e.how, End::TimeOut);
        assert!(gone(String::from_utf8(e.out).unwrap().trim().parse().unwrap()));
    }

    #[test]
    fn what_is_left_in_the_background_ends_too() {
        let e = sh("sleep 976 & echo $!", 20_000, 100, 1000);
        assert_eq!(e.how, End::Code(0));
        assert!(e.millis < 10_000);
        assert!(gone(String::from_utf8(e.out).unwrap().trim().parse().unwrap()));
    }

    /// Takes 256 MB and keeps them.
    #[test]
    fn a_glutton_ends() {
        let script = "a=xxxxxxxxxxxxxxxx; for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24; do a=$a$a; done; \
                      sleep 30; echo ${#a}";
        assert_eq!(sh(script, 25_000, 100, 150).how, End::Memory);
    }

    #[test]
    fn somebody_can_stop_it() {
        let argv = ["/bin/sleep", "975"].map(String::from);
        let job = Job {
            argv: &argv,
            stdin: vec![],
            folder: Path::new("/"),
            env: vec![],
            time: Duration::from_secs(20),
            max_out: 10,
            memory_mb: 1000,
        };
        let (since, seen) = (Instant::now(), std::cell::Cell::new(0));
        let e = run(&job, &|| since.elapsed() > Duration::from_millis(200), |p| seen.set(p)).unwrap();
        assert_eq!(e.how, End::Stopped);
        assert!(seen.get() > 0 && gone(seen.get()));
        let nothing = Job { argv: &["/no/such/program".to_string()], ..job };
        assert!(run(&nothing, &|| false, |_| {}).unwrap_err().contains("is not there"));
    }

    #[test]
    fn only_the_same_process_is_a_left_over() {
        let mut c = Command::new("sleep").arg("974").spawn().unwrap();
        let start = start_of(c.id()).unwrap();
        assert!(!kill_left_over(c.id(), "Mon Jan 1 00:00:00 2001"));
        assert!(!kill_left_over(c.id(), ""));
        assert!(c.try_wait().unwrap().is_none());
        assert!(kill_left_over(c.id(), &start));
        c.wait().unwrap();
    }
}
