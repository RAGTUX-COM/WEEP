//! One call of the `docker` program: its output within a time limit, or
//! why there is none. Every call blocks: a caller is never the main thread.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The longest a list or an inspection may take.
pub const READ_LIMIT: Duration = Duration::from_secs(15);
/// The longest a start, a stop or a deletion may take: a container has ten
/// seconds to stop unless it asks for more, a project several of them.
pub const ACT_LIMIT: Duration = Duration::from_secs(120);
/// The most one call may print.
const MAX_OUTPUT: u64 = 64 * 1024 * 1024;

/// The `docker` program: the one the user's `docker.executable.path` names,
/// else `docker` on `PATH`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Docker {
    pub program: PathBuf,
}

impl Default for Docker {
    fn default() -> Self {
        Docker::new(None)
    }
}

/// Why a call gave nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The program is not there (its name or path as asked for).
    Missing(String),
    /// The daemon's socket is not for this user, with what is known of why.
    Denied(Denied),
    /// No daemon answers; the CLI's own words.
    Down(String),
    /// No answer within the limit.
    TimedOut(Duration),
    /// Anything else, in the CLI's words.
    Said(String),
}

/// Why the socket refuses the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Denied {
    /// The user is in the `docker` group, but this session began before.
    LoginNeeded,
    /// The user is not in the group.
    NotAMember,
    /// Not known (no such group, another system).
    Unknown,
}

impl Error {
    /// A title and a sentence for the tool's empty state.
    pub fn words(&self) -> (&'static str, String) {
        match self {
            Error::Missing(program) => (
                "Docker is not installed",
                format!(
                    "{program} was not found. Install Docker, or name its program with docker.executable.path in your own settings"
                ),
            ),
            Error::Denied(Denied::LoginNeeded) => (
                "Log in again to use Docker",
                "You are in the docker group, but this session started before that. Log out and in again, then start WEEP from the new session".into(),
            ),
            Error::Denied(Denied::NotAMember) => (
                "No permission to use Docker",
                "Your user is not in the docker group, which may use Docker's socket. Add it (sudo usermod -aG docker <user>), then log out and in again. The group's members have the machine's root rights through Docker".into(),
            ),
            Error::Denied(Denied::Unknown) => (
                "No permission to use Docker",
                "Docker's socket is not open to your user. If you were just added to the docker group, log out and in again".into(),
            ),
            Error::Down(said) => (
                "Docker is not running",
                format!("No Docker daemon answered. Start it, then refresh. Docker said: {said}"),
            ),
            Error::TimedOut(limit) => (
                "Docker did not answer",
                format!("No answer in {} seconds", limit.as_secs()),
            ),
            Error::Said(said) => ("Docker failed", said.clone()),
        }
    }

    /// The error as one text, for a notification.
    pub fn text(&self) -> String {
        match self {
            Error::Said(said) => said.clone(),
            other => {
                let (title, text) = other.words();
                format!("{title}. {text}")
            }
        }
    }
}

/// What the CLI's error output says, told apart by its English words (it
/// has no other language), those of Docker 20 to 29.
pub fn classify(stderr: &str, denied: impl FnOnce() -> Denied) -> Error {
    let text = said(stderr);
    let lower = text.to_lowercase();
    let connecting = [
        "docker api",
        "docker daemon",
        "daemon socket",
        "docker.sock",
        "docker_engine",
        "docker client must be run",
    ]
    .iter()
    .any(|w| lower.contains(w));
    // A daemon that answered refused something of its own (a mount it may
    // not read says "permission denied" too).
    if lower.starts_with("error response from daemon") {
        return Error::Said(text);
    }
    if connecting && lower.contains("permission denied") {
        return Error::Denied(denied());
    }
    let down = [
        "cannot connect to the docker daemon",
        "failed to connect to the docker api",
        "is the docker daemon running",
        "error during connect",
    ];
    if down.iter().any(|w| lower.contains(w)) {
        return Error::Down(text);
    }
    Error::Said(text)
}

/// The CLI's error output as a sentence or few: its lines without the
/// blank ones and the hints to `--help`, bounded.
fn said(stderr: &str) -> String {
    let lines: Vec<&str> = stderr
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("Run 'docker") && !l.starts_with("See 'docker"))
        .collect();
    let text = lines.join("\n");
    if text.is_empty() {
        return "docker ended with an error and no words".into();
    }
    match text.char_indices().nth(2000) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text,
    }
}

/// Whether `user` is in the group `docker` by `/etc/group`'s text while
/// the running process, whose group ids are `mine`, is not.
pub fn denied_by_groups(group_file: &str, user: &str, mine: &[u32]) -> Denied {
    for line in group_file.lines() {
        let mut fields = line.split(':');
        if fields.next() != Some("docker") {
            continue;
        }
        let gid = fields.nth(1).and_then(|g| g.trim().parse::<u32>().ok());
        let member = fields
            .next()
            .is_some_and(|m| m.split(',').any(|m| m.trim() == user));
        return match (gid, member) {
            // In the group already: the socket is another group's.
            (Some(gid), _) if mine.contains(&gid) => Denied::Unknown,
            (_, true) => Denied::LoginNeeded,
            (Some(_), false) => Denied::NotAMember,
            (None, false) => Denied::Unknown,
        };
    }
    Denied::Unknown
}

/// [`denied_by_groups`] on this machine: Linux says a process' groups in
/// `/proc`; elsewhere Docker Desktop's socket is the user's own.
fn denied_here() -> Denied {
    if !cfg!(target_os = "linux") {
        return Denied::Unknown;
    }
    let user = std::env::var("USER").or_else(|_| std::env::var("LOGNAME"));
    let (Ok(user), Ok(groups), Ok(status)) = (
        user,
        std::fs::read_to_string("/etc/group"),
        std::fs::read_to_string("/proc/self/status"),
    ) else {
        return Denied::Unknown;
    };
    denied_by_groups(&groups, &user, &status_groups(&status))
}

/// The group ids of a `/proc/<pid>/status`: its own and the others.
fn status_groups(status: &str) -> Vec<u32> {
    status
        .lines()
        .filter_map(|l| l.strip_prefix("Gid:").or_else(|| l.strip_prefix("Groups:")))
        .flat_map(str::split_whitespace)
        .filter_map(|g| g.parse().ok())
        .collect()
}

impl Docker {
    /// The program `path` names (an empty text names none).
    pub fn new(path: Option<&str>) -> Docker {
        let named = path.map(str::trim).filter(|p| !p.is_empty());
        Docker {
            program: PathBuf::from(named.unwrap_or("docker")),
        }
    }

    pub(crate) fn command<S: AsRef<std::ffi::OsStr>>(&self, args: &[S]) -> Command {
        let mut command = Command::new(&self.program);
        command.args(args).stdin(Stdio::null());
        weep_toolchain::no_window(&mut command);
        command
    }

    /// Why the program did not start.
    pub(crate) fn not_started(&self, error: &std::io::Error) -> Error {
        match error.kind() {
            std::io::ErrorKind::NotFound => Error::Missing(self.program.display().to_string()),
            _ => Error::Said(format!("{}: {error}", self.program.display())),
        }
    }

    /// Runs `docker <args>` to its end and gives its standard output.
    pub fn run<S: AsRef<std::ffi::OsStr>>(
        &self,
        args: &[S],
        limit: Duration,
    ) -> Result<String, Error> {
        self.run_in(args, None, limit)
    }

    /// [`Docker::run`] in the folder `dir`.
    pub fn run_in<S: AsRef<std::ffi::OsStr>>(
        &self,
        args: &[S],
        dir: Option<&Path>,
        limit: Duration,
    ) -> Result<String, Error> {
        let mut command = self.command(args);
        if let Some(dir) = dir {
            command.current_dir(dir);
        }
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| self.not_started(&e))?;
        let deadline = Instant::now() + limit;
        // The pipes are read on threads of their own: what a killed client's
        // plugin still holds open is never waited for.
        let (tx, rx) = channel();
        read_all(child.stdout.take(), 0, tx.clone());
        read_all(child.stderr.take(), 1, tx);
        let mut texts = [None, None];
        while texts.iter().any(Option::is_none) {
            let left = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(left) {
                Ok((ix, bytes)) => {
                    let ix: usize = ix;
                    texts[ix] = Some(String::from_utf8_lossy(&bytes).into_owned());
                }
                Err(RecvTimeoutError::Timeout) => {
                    end(&mut child);
                    return Err(Error::TimedOut(limit));
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        // Its pipes are closed: the exit follows at once.
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Ok(None) => {
                    end(&mut child);
                    return Err(Error::TimedOut(limit));
                }
                Err(e) => return Err(Error::Said(e.to_string())),
            }
        };
        let [stdout, stderr] = texts.map(Option::unwrap_or_default);
        if status.success() {
            Ok(stdout)
        } else {
            Err(classify(&stderr, denied_here))
        }
    }
}

fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn read_all(
    pipe: Option<impl Read + Send + 'static>,
    ix: usize,
    tx: std::sync::mpsc::Sender<(usize, Vec<u8>)>,
) {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(pipe) = pipe {
            let _ = pipe.take(MAX_OUTPUT).read_to_end(&mut bytes);
        }
        let _ = tx.send((ix, bytes));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(text: &str) -> Error {
        classify(text, || Denied::Unknown)
    }

    #[test]
    fn the_clis_refusals_are_told_apart() {
        // Docker 29.10.2's words, seen.
        assert_eq!(
            told("permission denied while trying to connect to the docker API at unix:///var/run/docker.sock\n"),
            Error::Denied(Denied::Unknown)
        );
        // Docker 24's.
        assert!(matches!(
            told("permission denied while trying to connect to the Docker daemon socket at unix:///var/run/docker.sock: Get \"http://%2Fvar%2Frun%2Fdocker.sock/v1.24/containers/json\": dial unix /var/run/docker.sock: connect: permission denied"),
            Error::Denied(_)
        ));
        for down in [
            "failed to connect to the docker API at unix:///tmp/nosock; check if the path is correct and if the daemon is running: dial unix /tmp/nosock: connect: no such file or directory",
            "Cannot connect to the Docker daemon at tcp://127.0.0.1:1. Is the docker daemon running?",
            "error during connect: This error may indicate that the docker daemon is not running.: Get \"http://%2F%2F.%2Fpipe%2Fdocker_engine/v1.24/version\": open //./pipe/docker_engine: The system cannot find the file specified.",
        ] {
            assert!(matches!(told(down), Error::Down(_)), "{down}");
        }
        // The daemon's own refusals stay its words, whatever is in them.
        let said =
            "Error response from daemon: error while mounting /x: permission denied (docker.sock)";
        assert_eq!(told(said), Error::Said(said.into()));
        assert_eq!(
            told("\nError response from daemon: No such container: x\nRun 'docker start --help'\n"),
            Error::Said("Error response from daemon: No such container: x".into())
        );
        assert!(told("").text().contains("no words"));
    }

    #[test]
    fn a_new_member_of_the_group_is_told_to_log_in_again() {
        let file = "root:x:0:\nwheel:x:1:ann\ndocker:x:131:bob,ann\nusers:x:100:\n";
        assert_eq!(
            denied_by_groups(file, "ann", &[100, 1]),
            Denied::LoginNeeded
        );
        assert_eq!(denied_by_groups(file, "eve", &[100]), Denied::NotAMember);
        assert_eq!(denied_by_groups(file, "ann", &[100, 131]), Denied::Unknown);
        assert_eq!(
            denied_by_groups("users:x:100:\n", "ann", &[100]),
            Denied::Unknown
        );
        assert_eq!(
            status_groups("Name:\tx\nGid:\t100\t100\t100\t100\nGroups:\t1 26 131 \n"),
            [100, 100, 100, 100, 1, 26, 131]
        );
        let (title, text) = Error::Denied(Denied::LoginNeeded).words();
        assert!(title.contains("Log in again") && text.contains("Log out"));
    }

    #[test]
    fn a_missing_program_is_said_with_the_setting() {
        let docker = Docker::new(Some("/nowhere/docker"));
        let error = docker.run(&["ps"], READ_LIMIT).unwrap_err();
        assert_eq!(error, Error::Missing("/nowhere/docker".into()));
        assert!(error.words().1.contains("docker.executable.path"));
        assert_eq!(Docker::new(Some("  ")), Docker::default());
    }

    /// A stand-in for the CLI: a shell script. A child writes it: open for
    /// writing here, it could be inherited by a program another test starts
    /// meanwhile, and running it would fail with "Text file busy".
    #[cfg(unix)]
    pub(crate) fn stand_in(dir: &Path, script: &str) -> Docker {
        let path = dir.join("docker");
        let wrote = std::process::Command::new("/bin/sh")
            .args([
                "-c",
                "printf '%s\\n' '#!/bin/sh' \"$1\" >\"$0\" && chmod 755 \"$0\"",
            ])
            .arg(&path)
            .arg(script)
            .status()
            .unwrap();
        assert!(wrote.success());
        Docker { program: path }
    }

    #[cfg(unix)]
    #[test]
    fn a_call_that_hangs_ends_at_its_limit() {
        let dir = tempfile::tempdir().unwrap();
        // The child holds the pipes after the client is killed.
        let docker = stand_in(dir.path(), "sleep 20 & sleep 20");
        let started = Instant::now();
        let limit = Duration::from_millis(300);
        assert_eq!(docker.run(&["ps"], limit), Err(Error::TimedOut(limit)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[cfg(unix)]
    #[test]
    fn a_call_gives_its_output_or_its_error() {
        let dir = tempfile::tempdir().unwrap();
        let docker = stand_in(
            dir.path(),
            "if [ \"$1\" = ok ]; then echo out; echo warn >&2; else echo 'Is the docker daemon running?' >&2; exit 1; fi",
        );
        assert_eq!(docker.run(&["ok"], READ_LIMIT), Ok("out\n".into()));
        assert!(matches!(
            docker.run(&["no"], READ_LIMIT),
            Err(Error::Down(_))
        ));
    }
}
