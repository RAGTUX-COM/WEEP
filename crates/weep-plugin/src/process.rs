//! The processes a pack starts (`processes`): programs its manifest names,
//! never a shell line, each in a process group (Windows: a Job Object) of
//! its own that is killed
//! whole on its time limit, on [`Processes::stop`], and when the
//! [`Processes`] are dropped (the pack closed, the workspace closed, the
//! instance started again after a trap). Output waits here until the guest
//! polls it, so no call waits on a process.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::Path;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How a program named in the manifest becomes a command: the app passes
/// `weep_toolchain::command` here, so a pack's `cargo` is the toolchain's.
/// Given the program as the manifest writes it, the arguments and the
/// folder; the host sets the folder, the pipes and the process group.
pub type Resolver =
    dyn Fn(&str, &[String], &Path) -> Result<std::process::Command, String> + Send + Sync;

/// A resolver that starts the program as named, found on `PATH`.
pub fn plain_resolver() -> Arc<Resolver> {
    Arc::new(|program, args, _dir| {
        let mut command = std::process::Command::new(program);
        command.args(args);
        Ok(command)
    })
}

/// Called from a process's threads when it has news for the guest: the
/// app wakes its loop, which calls [`crate::Pack::pump`].
pub type Wake = dyn Fn() + Send + Sync;

/// How many processes of one pack may run at once.
pub const MAX_RUNNING: usize = 8;
/// Output kept for the guest beyond what it polled, in bytes; past it the
/// oldest lines go.
const MAX_PENDING: usize = 4 * 1024 * 1024;
/// A line longer than this is cut.
const MAX_LINE: usize = 64 * 1024;
/// How often a watchdog looks at its process (estimate).
const WATCH: Duration = Duration::from_millis(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    /// Unix only: Windows has no signals, so nothing makes it there.
    #[cfg_attr(not(unix), allow(dead_code))]
    Signal(i32),
    TimedOut,
    Stopped,
}

/// What a poll hands the guest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub lines: Vec<(Stream, String)>,
    pub exit: Option<Exit>,
}

#[derive(Default)]
struct Shared {
    lines: Vec<(Stream, String)>,
    bytes: usize,
    dropped: usize,
    exit: Option<Exit>,
    /// The readers still open: the exit is handed out after them.
    open_pipes: u8,
    /// Something arrived since the guest was last resumed.
    news: bool,
    /// The exit was handed to the guest.
    exit_told: bool,
}

struct Proc {
    /// The action that started it, resumed with its news.
    action: String,
    pid: u32,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    watchdog: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Proc {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.watchdog.take() {
            let _ = thread.join();
        }
    }
}

/// A pack's processes.
pub struct Processes {
    resolver: Arc<Resolver>,
    wake: Option<Arc<Wake>>,
    timeout: Duration,
    next: u32,
    running: BTreeMap<u32, Proc>,
}

impl Processes {
    pub fn new(resolver: Arc<Resolver>, wake: Option<Arc<Wake>>, timeout: Duration) -> Self {
        Processes {
            resolver,
            wake,
            timeout,
            next: 1,
            running: BTreeMap::new(),
        }
    }

    /// Starts `program` (already checked against the manifest) in `dir`.
    pub fn start(
        &mut self,
        action: &str,
        program: &str,
        args: &[String],
        dir: &Path,
    ) -> Result<u32, String> {
        self.running
            .retain(|_, p| !p.shared.lock().unwrap().exit_told);
        if self.running.len() >= MAX_RUNNING {
            return Err(format!(
                "a pack runs at most {MAX_RUNNING} processes at once"
            ));
        }
        let mut command = (self.resolver)(program, args, dir)?;
        command
            .current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        // Windows: a job of its own, so a kill reaches what the program
        // started even once the program itself has ended (`taskkill /T`
        // finds a tree only through processes still running), and WEEP's
        // end, however it ends, ends them all.
        #[cfg(windows)]
        let spawned = weep_toolchain::job::Job::spawn(&mut command, CREATE_NO_WINDOW);
        #[cfg(not(windows))]
        let spawned = command.spawn().map(|child| (child, Tree));
        let (mut child, tree) = spawned.map_err(|e| format!("{program}: {e}"))?;
        let pid = child.id();
        let shared = Arc::new(Mutex::new(Shared {
            open_pipes: 2,
            ..Shared::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let wake = self.wake.clone();
        let out = child
            .stdout
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>);
        let err = child
            .stderr
            .take()
            .map(|p| Box::new(p) as Box<dyn Read + Send>);
        read_lines(out, Stream::Stdout, shared.clone(), wake.clone());
        read_lines(err, Stream::Stderr, shared.clone(), wake.clone());
        let watchdog = {
            let (shared, stop, timeout) = (shared.clone(), stop.clone(), self.timeout);
            std::thread::Builder::new()
                .name("weep-plugin-process".into())
                .spawn(move || watch(child, tree, shared, stop, timeout, wake))
                .map_err(|e| e.to_string())?
        };
        let id = self.next;
        self.next += 1;
        self.running.insert(
            id,
            Proc {
                action: action.to_string(),
                pid,
                shared,
                stop,
                watchdog: Some(watchdog),
            },
        );
        Ok(id)
    }

    /// The lines since the last poll, and the exit once every line is out.
    pub fn poll(&mut self, id: u32) -> Result<News, String> {
        let proc = self.running.get(&id).ok_or("no such process")?;
        let mut shared = proc.shared.lock().unwrap();
        let mut lines = std::mem::take(&mut shared.lines);
        if shared.dropped > 0 {
            lines.insert(
                0,
                (
                    Stream::Stderr,
                    format!("[{} lines dropped: not polled in time]", shared.dropped),
                ),
            );
            shared.dropped = 0;
        }
        shared.bytes = 0;
        let exit = if shared.open_pipes == 0 {
            shared.exit
        } else {
            None
        };
        if exit.is_some() {
            shared.exit_told = true;
        }
        Ok(News { lines, exit })
    }

    /// Kills the process's group.
    pub fn stop(&mut self, id: u32) {
        if let Some(proc) = self.running.get(&id) {
            proc.stop.store(true, Ordering::SeqCst);
        }
    }

    /// Kills every process's group and waits for each to be reaped.
    pub fn stop_all(&mut self) {
        self.running.clear();
    }

    /// The processes with news since they were last taken, each with the
    /// action that started it; marked as told.
    pub fn take_news(&mut self) -> Vec<(u32, String)> {
        let mut out = Vec::new();
        for (id, proc) in &self.running {
            let mut shared = proc.shared.lock().unwrap();
            if shared.news {
                shared.news = false;
                out.push((*id, proc.action.clone()));
            }
        }
        out
    }

    /// Forgets the processes that ended and whose exit the guest was told,
    /// or could have been: their last news was taken and nothing came since.
    pub fn forget_ended(&mut self) {
        self.running.retain(|_, p| {
            let s = p.shared.lock().unwrap();
            !(s.exit_told || (s.exit.is_some() && s.open_pipes == 0 && !s.news))
        });
    }

    /// The process group's id of a running process (for tests).
    pub fn pid(&self, id: u32) -> Option<u32> {
        self.running.get(&id).map(|p| p.pid)
    }

    pub fn len(&self) -> usize {
        self.running.len()
    }
}

fn read_lines(
    pipe: Option<Box<dyn Read + Send>>,
    stream: Stream,
    shared: Arc<Mutex<Shared>>,
    wake: Option<Arc<Wake>>,
) {
    let done = {
        let shared = shared.clone();
        let wake = wake.clone();
        move || {
            let mut s = shared.lock().unwrap();
            s.open_pipes = s.open_pipes.saturating_sub(1);
            s.news = true;
            drop(s);
            if let Some(wake) = &wake {
                wake();
            }
        }
    };
    let Some(pipe) = pipe else {
        done();
        return;
    };
    let fallback = shared.clone();
    let spawned = std::thread::Builder::new()
        .name("weep-plugin-pipe".into())
        .spawn(move || {
            let mut reader = BufReader::new(pipe);
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match reader.read_until(b'\n', &mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                buf.truncate(MAX_LINE);
                let line = String::from_utf8_lossy(&buf).into_owned();
                let mut s = shared.lock().unwrap();
                s.bytes += line.len();
                s.lines.push((stream, line));
                while s.bytes > MAX_PENDING && !s.lines.is_empty() {
                    let (_, old) = s.lines.remove(0);
                    s.bytes -= old.len();
                    s.dropped += 1;
                }
                let first = !s.news;
                s.news = true;
                drop(s);
                if first {
                    if let Some(wake) = &wake {
                        wake();
                    }
                }
            }
            done();
        });
    if spawned.is_err() {
        // `done` went with the closure; the pipe is left unread.
        let mut s = fallback.lock().unwrap();
        s.open_pipes = s.open_pipes.saturating_sub(1);
    }
}

/// Waits on the process: kills its group on the time limit or a stop,
/// and once it ended kills what it left in its group.
fn watch(
    mut child: Child,
    tree: Tree,
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    timeout: Duration,
    wake: Option<Arc<Wake>>,
) {
    let deadline = Instant::now() + timeout;
    let exit = loop {
        // The program ended: whatever it started in its group goes with it,
        // so nothing holds the pipes open past it. On Unix this is done
        // before the reap, while the ended leader keeps the group's id from
        // being given to another process.
        if ended_unreaped(&mut child) {
            kill_group(child.id(), &tree);
            match child.wait() {
                Ok(status) => break exit_of(status),
                Err(_) => break Exit::Stopped,
            }
        }
        let stopped = stop.load(Ordering::SeqCst);
        if stopped || Instant::now() >= deadline {
            kill_group(child.id(), &tree);
            let _ = child.kill();
            let _ = child.wait();
            break if stopped {
                Exit::Stopped
            } else {
                Exit::TimedOut
            };
        }
        std::thread::sleep(WATCH);
    };
    let mut s = shared.lock().unwrap();
    s.exit = Some(exit);
    s.news = true;
    drop(s);
    if let Some(wake) = &wake {
        wake();
    }
}

/// Whether the child has ended, without reaping it where the system allows
/// (Unix: `waitid` with `WNOWAIT`).
#[cfg(unix)]
fn ended_unreaped(child: &mut Child) -> bool {
    // SAFETY: `waitid` writes only into `info`, a zeroed `siginfo_t` of
    // ours; `WNOWAIT` leaves the child waitable for `Child::wait`.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let found = libc::waitid(
            libc::P_PID,
            child.id() as libc::id_t,
            &mut info,
            libc::WEXITED | libc::WNOHANG | libc::WNOWAIT,
        );
        // With nothing to report the zeroed `info` stays as it was.
        found == 0 && info.si_signo != 0
    }
}

/// Whether the child has ended (reaped: Windows has no group id to keep).
#[cfg(not(unix))]
fn ended_unreaped(child: &mut Child) -> bool {
    !matches!(child.try_wait(), Ok(None))
}

fn exit_of(status: std::process::ExitStatus) -> Exit {
    if let Some(code) = status.code() {
        return Exit::Code(code);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return Exit::Signal(signal);
        }
    }
    Exit::Stopped
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// What holds the program and all it starts: on Unix its process group
/// (the program's id names it), on Windows its job, when one could be made.
#[cfg(not(windows))]
struct Tree;
#[cfg(windows)]
type Tree = Option<weep_toolchain::job::Job>;

/// Kills the process group `pid` leads (Unix), or the job the program runs
/// in (Windows; without one, the tree under `pid`, `taskkill /T`), as
/// weep-format's run does.
fn kill_group(pid: u32, tree: &Tree) {
    #[cfg(not(windows))]
    let _ = tree;
    #[cfg(windows)]
    if let Some(job) = tree {
        job.kill();
        return;
    }
    #[cfg(unix)]
    if let Ok(group) = libc::pid_t::try_from(pid) {
        // SAFETY: a plain system call on a process group id; no memory is
        // shared with it.
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
