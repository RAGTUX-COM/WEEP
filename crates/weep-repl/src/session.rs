//! A console's process: the interpreter running its driver on pipes, under
//! the workspace's chosen toolchain (`weep_toolchain::resolve`, as every
//! process of a language's tools starts), in a process group of its own so
//! that Ctrl+C reaches it and what it started, and a restart ends them all
//! (on Windows a Job Object, which a restart ends whole; Ctrl+C has no
//! signal to send there).
//!
//! What it writes is read on worker threads into [`Event`]s, which the
//! owner takes with [`Session::poll`] when `wake` says something arrived.
//! What is sent goes through a writer thread, so a long text never blocks
//! the caller while the interpreter is busy.
//!
//! Two protocols ([`Protocol`]): a driver of WEEP's inside the interpreter
//! that frames everything (Python's), or the REPL as it is with a sentinel
//! after each entry ([`crate::sentinel`], F# Interactive's).

use crate::frame::{request, Event, Reader};
use crate::sentinel::{Crlf, Merge, PromptFilter, Sentinel};
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

/// What to start: a bare program is resolved by the toolchain for `cwd`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// Set over the toolchain's variables (these win).
    pub env: Vec<(String, String)>,
    pub protocol: Protocol,
}

/// How the console talks with the process.
#[derive(Clone, Copy, Debug)]
pub enum Protocol {
    /// A driver of WEEP's runs inside the interpreter and frames all it
    /// writes ([`crate::frame`]; Python's).
    Driver,
    /// The REPL as it is: entries written as its own input, a sentinel
    /// after each ([`crate::sentinel`]; F# Interactive's).
    Sentinel(&'static Sentinel),
}

impl PartialEq for Protocol {
    fn eq(&self, other: &Protocol) -> bool {
        match (self, other) {
            (Protocol::Driver, Protocol::Driver) => true,
            (Protocol::Sentinel(a), Protocol::Sentinel(b)) => std::ptr::eq(*a, *b),
            _ => false,
        }
    }
}

impl Eq for Protocol {}

type Wake = Arc<dyn Fn() + Send + Sync>;

pub struct Session {
    pid: u32,
    /// The program started, as the toolchain resolved it.
    program: PathBuf,
    child: Arc<Mutex<Child>>,
    input: Option<Sender<Vec<u8>>>,
    events: Receiver<Event>,
    protocol: Protocol,
    /// Windows: the job the process and all it starts run in (`None` where
    /// none could be made).
    #[cfg(windows)]
    job: Option<weep_toolchain::job::Job>,
    #[cfg(not(windows))]
    #[allow(dead_code)]
    job: Option<()>,
}

impl Session {
    /// Starts `spec`; `wake` runs on a worker thread whenever an event
    /// arrives.
    pub fn start(spec: &Spec, wake: impl Fn() + Send + Sync + 'static) -> Result<Session, String> {
        let wake: Wake = Arc::new(wake);
        let resolved = weep_toolchain::resolve(&spec.program, &spec.args, &spec.cwd);
        let own_path = spec
            .env
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
            .map(|(_, v)| std::ffi::OsStr::new(v));
        let program = resolved.spawned(own_path);
        let mut cmd = std::process::Command::new(&program);
        cmd.args(&spec.args)
            .envs(resolved.env.iter().map(|(k, v)| (k, v)))
            .envs(
                spec.env
                    .iter()
                    .map(|(k, v)| (OsString::from(k), OsString::from(v))),
            )
            .current_dir(&spec.cwd)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        weep_toolchain::no_window(&mut cmd);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            // A group of its own: Ctrl+C goes to it alone, a restart ends
            // what its code started. SIGINT is taken back to its default: a
            // WEEP started with it ignored (`weep &` in a script) hands that
            // on, and F# Interactive then never sees a Ctrl+C. setsid and
            // signal are async-signal-safe.
            unsafe {
                cmd.pre_exec(|| {
                    if libc::signal(libc::SIGINT, libc::SIG_DFL) == libc::SIG_ERR
                        || libc::setsid() == -1
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
        // Windows: a Job Object stands for the group, so a restart ends what
        // the code started too; the console of its own that CREATE_NO_WINDOW
        // gives it is where Ctrl+C goes ([`Session::interrupt`]).
        #[cfg(windows)]
        let spawned = weep_toolchain::job::Job::spawn(&mut cmd, CREATE_NO_WINDOW);
        #[cfg(not(windows))]
        let spawned = cmd.spawn().map(|child| (child, None::<()>));
        let (mut child, job) = spawned.map_err(|e| {
            if spec.cwd.is_dir() {
                format!("could not start {}: {e}", program.display())
            } else {
                format!(
                    "the working directory {} does not exist",
                    spec.cwd.display()
                )
            }
        })?;
        let pid = child.id();
        let (tx, rx) = channel();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let stdin = child.stdin.take();
        let child = Arc::new(Mutex::new(child));

        let mut readers = Vec::new();
        // The sentinel's two streams meet here before their events go out.
        let merge = Arc::new(Mutex::new(Merge::default()));
        if let Some(out) = stdout {
            let (tx, wake, merge) = (tx.clone(), wake.clone(), merge.clone());
            let protocol = spec.protocol;
            readers.push(std::thread::spawn(move || {
                let mut prompt = match protocol {
                    Protocol::Sentinel(s) => Some(PromptFilter::new(s.prompt)),
                    Protocol::Driver => None,
                };
                let crlf = matches!(protocol, Protocol::Sentinel(_));
                read_frames(out, false, crlf, &tx, &wake, |events, end| {
                    let Protocol::Sentinel(s) = protocol else {
                        return events;
                    };
                    let mut events = match prompt.as_mut() {
                        Some(p) => p.feed(events),
                        None => events,
                    };
                    if end {
                        events.extend(
                            prompt
                                .as_mut()
                                .map(PromptFilter::finish)
                                .unwrap_or_default(),
                        );
                    }
                    lock(&merge).feed(events, false, s.status)
                });
            }));
        }
        if let Some(err) = stderr {
            let (tx, wake) = (tx.clone(), wake.clone());
            let protocol = spec.protocol;
            readers.push(std::thread::spawn(move || match protocol {
                Protocol::Driver => read_text(err, &tx, &wake),
                // The sentinel's done frame comes on this stream too.
                Protocol::Sentinel(s) => read_frames(err, true, true, &tx, &wake, |events, _| {
                    lock(&merge).feed(events, true, s.status)
                }),
            }));
        }
        let input = stdin.map(|mut stdin| {
            let (itx, irx) = channel::<Vec<u8>>();
            std::thread::spawn(move || {
                for bytes in irx {
                    if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                        break;
                    }
                }
            });
            itx
        });
        // The exit, after the pipes are drained: no output comes after it.
        let waited = child.clone();
        std::thread::spawn(move || {
            for r in readers {
                let _ = r.join();
            }
            let code = loop {
                let status = waited.lock().unwrap_or_else(|e| e.into_inner()).try_wait();
                match status {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
                    Err(_) => break None,
                }
            };
            let _ = tx.send(Event::Exited(code));
            wake();
        });
        let session = Session {
            pid,
            program,
            child,
            input,
            events: rx,
            protocol: spec.protocol,
            job,
        };
        if let Protocol::Sentinel(s) = spec.protocol {
            // The REPL says it is up through the ready frame this prints.
            session.send(s.prelude.as_bytes().to_vec())?;
        }
        Ok(session)
    }

    pub fn pid(&self) -> u32 {
        self.pid
    }

    /// The interpreter that runs, as the toolchain resolved the program.
    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The events that arrived since the last poll.
    pub fn poll(&mut self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Sends `source` to be run.
    pub fn execute(&self, source: &str) -> Result<(), String> {
        match self.protocol {
            Protocol::Driver => self.send(request('x', source)),
            Protocol::Sentinel(s) => self.send((s.entry)(source).into_bytes()),
        }
    }

    /// Answers an `input()` with `line`. A REPL with no driver reads its
    /// entries from the same pipe, so it is never asked.
    pub fn answer(&self, line: &str) -> Result<(), String> {
        match self.protocol {
            Protocol::Driver => self.send(request('l', line)),
            Protocol::Sentinel(_) => Err("this console reads no input".into()),
        }
    }

    /// Whether the process can be asked what completes a text
    /// ([`Session::complete`]): a driver can, a REPL as it is cannot.
    pub fn completes(&self) -> bool {
        matches!(self.protocol, Protocol::Driver)
    }

    /// Asks what completes `text` (the field's, up to the caret), from the
    /// running interpreter's own names; the answer is
    /// [`Event::Completions`]. The driver answers between runs and while
    /// the code waits for a line, so one asked while an entry runs is
    /// answered when it ends.
    pub fn complete(&self, text: &str) -> Result<(), String> {
        match self.protocol {
            Protocol::Driver => self.send(request('t', text)),
            Protocol::Sentinel(_) => Err("this console completes nothing".into()),
        }
    }

    fn send(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.input
            .as_ref()
            .ok_or("the console has no input")?
            .send(bytes)
            .map_err(|_| "the console has ended".to_string())
    }

    /// Ctrl+C: SIGINT to the process group. The driver turns it into a
    /// `KeyboardInterrupt` in the running code; idle, it ignores it.
    /// Windows has no such signal for a process without a console of
    /// WEEP's: the driver is asked by a frame, and sends the Ctrl+C event
    /// to the console it has of its own, which its code's processes share.
    /// A REPL without a driver cannot be asked there: `Err`.
    pub fn interrupt(&self) -> Result<(), String> {
        #[cfg(windows)]
        {
            let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(child.try_wait(), Ok(None)) {
                return Err("the console has ended".into());
            }
            drop(child);
            match self.protocol {
                Protocol::Driver => self.send(request('c', "")),
                Protocol::Sentinel(_) => {
                    Err("interrupting is not possible here; restart the console".into())
                }
            }
        }
        #[cfg(unix)]
        {
            // Under the lock the waiter cannot reap it meanwhile, so the id
            // is still this process's (never a reused one's).
            let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
            if !matches!(child.try_wait(), Ok(None)) {
                return Err("the console has ended".into());
            }
            let pid = self.pid as libc::pid_t;
            // The group first (what the code started too), else the process.
            if unsafe { libc::kill(-pid, libc::SIGINT) } == 0
                || unsafe { libc::kill(pid, libc::SIGINT) } == 0
            {
                return Ok(());
            }
            Err(std::io::Error::last_os_error().to_string())
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err("interrupting is not possible here; restart the console".into())
        }
    }

    /// Ends the process and its group now (a restart, the tab closed). The
    /// exit still arrives as an event.
    pub fn kill(&mut self) {
        self.input = None;
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        // Reaped already: its id may be another's now.
        if !matches!(child.try_wait(), Ok(None)) {
            // What its code left running lives on, as a group's does.
            #[cfg(windows)]
            if let Some(job) = self.job.take() {
                job.let_go();
            }
            return;
        }
        #[cfg(unix)]
        unsafe {
            libc::kill(-(self.pid as libc::pid_t), libc::SIGKILL);
        }
        #[cfg(windows)]
        if let Some(job) = &self.job {
            job.kill();
        }
        let _ = child.kill();
    }
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

impl Drop for Session {
    fn drop(&mut self) {
        self.kill();
    }
}

fn lock(merge: &Mutex<Merge>) -> std::sync::MutexGuard<'_, Merge> {
    merge.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads a stream of frames and raw bytes (raw bytes as the error stream's
/// output when `error`; each CRLF made LF first when `crlf`, [`Crlf`]),
/// each piece's events through `map` (`true` at the stream's end) and on
/// to the owner.
fn read_frames(
    mut stream: impl Read,
    error: bool,
    crlf: bool,
    tx: &Sender<Event>,
    wake: &Wake,
    mut map: impl FnMut(Vec<Event>, bool) -> Vec<Event>,
) {
    let mut reader = Reader::default();
    let mut lines = Crlf::default();
    let mut buf = [0u8; 8192];
    let as_stream = |events: Vec<Event>| -> Vec<Event> {
        events
            .into_iter()
            .map(|e| match e {
                Event::Output { text, .. } if error => Event::Output { text, error: true },
                e => e,
            })
            .collect()
    };
    loop {
        let n = match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        let events = if crlf {
            reader.feed(&lines.feed(&buf[..n]))
        } else {
            reader.feed(&buf[..n])
        };
        for e in map(as_stream(events), false) {
            let _ = tx.send(e);
        }
        wake();
    }
    let mut events = reader.feed(&lines.finish());
    events.extend(reader.finish());
    for e in map(as_stream(events), true) {
        let _ = tx.send(e);
    }
}

/// Reads the error stream as text, whole characters at a time.
fn read_text(mut err: impl Read, tx: &Sender<Event>, wake: &Wake) {
    let mut buf = [0u8; 8192];
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let n = match err.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => n,
        };
        pending.extend_from_slice(&buf[..n]);
        // Whole characters only.
        let cut = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            Err(e) if e.error_len().is_none() => e.valid_up_to(),
            Err(_) => pending.len(),
        };
        let text = String::from_utf8_lossy(&pending[..cut]).into_owned();
        pending.drain(..cut);
        if !text.is_empty() {
            let _ = tx.send(Event::Output { text, error: true });
            wake();
        }
    }
    if !pending.is_empty() {
        let text = String::from_utf8_lossy(&pending).into_owned();
        let _ = tx.send(Event::Output { text, error: true });
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A WEEP started with SIGINT ignored (`weep &` in a script) starts a
    /// console that Ctrl+C reaches all the same.
    #[test]
    fn a_console_takes_sigint_whatever_weep_inherited() {
        let spec = Spec {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), "kill -INT $$; exit 0".into()],
            cwd: std::env::temp_dir(),
            env: Vec::new(),
            protocol: Protocol::Driver,
        };
        // SAFETY: the disposition is put back below; no handler is set.
        let before = unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
        let started = Session::start(&spec, || {});
        unsafe { libc::signal(libc::SIGINT, before) };
        let mut session = started.unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let code = loop {
            let ended = session.poll().into_iter().find_map(|e| match e {
                Event::Exited(code) => Some(code),
                _ => None,
            });
            if let Some(code) = ended {
                break code;
            }
            assert!(std::time::Instant::now() < deadline, "no end");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert_eq!(code, None, "ended by the signal");
    }
}
