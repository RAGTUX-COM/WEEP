//! What ends a `docker run`. Its client passes a signal on to the
//! container's first process, which the kernel shields from one it has no
//! handler for (`sleep`, most shells): ending the client leaves the
//! container running, and on Windows the client is killed outright. So the
//! container is asked for by its id, which `--cidfile` has the client
//! write, and stopped with `docker stop`.
//!
//! `docker compose up` stops its services at the signal WEEP sends a run
//! on Unix. On Windows its client is killed too, so there `docker compose
//! stop` is called, whose end ends the `up`.

use crate::cli::{Docker, ACT_LIMIT};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A started `docker run`: where its container's id is written. The file
/// goes with the value.
#[derive(Debug)]
pub struct Container {
    docker: Docker,
    file: PathBuf,
    /// Made by [`Container::prepare`], not the row's own.
    own: bool,
    stopping: AtomicBool,
}

/// How long a stop waits for an id that is not written yet (the image is
/// still being pulled: the client is ended instead).
const ID_WAIT: Duration = Duration::from_secs(3);

impl Container {
    /// Puts `--cidfile` into `args`, a `docker run …` line's arguments,
    /// for one start: a new file each time, which Docker insists on.
    /// `None` for any other line. A row's own `--cidfile` (relative to
    /// `cwd`) is used as it is.
    pub fn prepare(
        program: &str,
        args: &mut Vec<String>,
        cwd: &Path,
        folder: &Path,
    ) -> Option<Arc<Container>> {
        if args.first().map(String::as_str) != Some("run") {
            return None;
        }
        let docker = Docker {
            program: PathBuf::from(program),
        };
        let named = args.iter().enumerate().find_map(|(ix, word)| {
            if word == "--cidfile" {
                args.get(ix + 1).cloned()
            } else {
                word.strip_prefix("--cidfile=").map(str::to_string)
            }
        });
        let (file, own) = match named {
            Some(file) => (cwd.join(file), false),
            None => {
                static NEXT: AtomicU64 = AtomicU64::new(0);
                std::fs::create_dir_all(folder).ok()?;
                let file = folder.join(format!(
                    "run-{}-{}.cid",
                    std::process::id(),
                    NEXT.fetch_add(1, Ordering::Relaxed)
                ));
                // One an ended WEEP of the same process id left.
                let _ = std::fs::remove_file(&file);
                args.splice(
                    1..1,
                    ["--cidfile".to_string(), file.to_string_lossy().into_owned()],
                );
                (file, true)
            }
        };
        Some(Arc::new(Container {
            docker,
            file,
            own,
            stopping: AtomicBool::new(false),
        }))
    }

    fn id(&self) -> Option<String> {
        let id = std::fs::read_to_string(&self.file).ok()?;
        let id = id.trim();
        let whole = id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit());
        whole.then(|| id.to_string())
    }

    /// Stops the container on a thread of its own, or `false` when there
    /// is none yet: the client is ended then, and a container it was just
    /// making is still looked for. A second stop while one runs does
    /// nothing more.
    pub fn stop(self: &Arc<Self>) -> bool {
        if self.stopping.swap(true, Ordering::SeqCst) {
            return true;
        }
        let this = self.clone();
        match self.id() {
            Some(id) => {
                // Started before this returns: WEEP may be quitting, and
                // the process goes on without it.
                let child = this
                    .docker
                    .command(&["stop", &id])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .spawn();
                match child {
                    Ok(mut child) => {
                        std::thread::spawn(move || {
                            let done = child.wait();
                            // A stop that failed may be asked for again.
                            if !done.is_ok_and(|s| s.success()) {
                                this.stopping.store(false, Ordering::SeqCst);
                            }
                        });
                        true
                    }
                    Err(_) => {
                        self.stopping.store(false, Ordering::SeqCst);
                        false
                    }
                }
            }
            None => {
                std::thread::spawn(move || {
                    let until = Instant::now() + ID_WAIT;
                    while Instant::now() < until {
                        if let Some(id) = this.id() {
                            let _ = this.docker.run(&["stop", &id], ACT_LIMIT);
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                });
                false
            }
        }
    }
}

impl Drop for Container {
    fn drop(&mut self) {
        if self.own {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}

/// `docker compose up`'s flags that take the next word as their value.
const UP_VALUES: &[&str] = &[
    "--attach",
    "--exit-code-from",
    "--no-attach",
    "--pull",
    "--scale",
    "--timeout",
    "-t",
    "--wait-timeout",
];

/// The line that stops what a `docker compose … up …` line started: the
/// same files, the same services. `None` for any other line.
fn compose_stop(args: &[String]) -> Option<Vec<String>> {
    if args.first().map(String::as_str) != Some("compose") {
        return None;
    }
    let mut ix = 1;
    // Only `-f <file>` stands before `up` in a row's line.
    while args.get(ix).is_some_and(|w| w == "-f") {
        ix += 2;
    }
    if args.get(ix).map(String::as_str) != Some("up") {
        return None;
    }
    let mut out = args[..ix].to_vec();
    out.push("stop".into());
    let mut words = args[ix + 1..].iter();
    while let Some(word) = words.next() {
        if !word.starts_with('-') {
            out.push(word.clone());
        } else if UP_VALUES.contains(&word.as_str()) {
            words.next();
        }
    }
    Some(out)
}

/// What ends one started Docker row: `true` when it saw to it, `false`
/// when the client is to be ended.
pub type Stopper = Box<dyn Fn() -> bool + Send + Sync>;

/// Readies a Docker row's line for one start (its `args` may change) and
/// gives what stops it, `None` where ending the client is enough. `folder`
/// is WEEP's own, for the files that hold a container's id.
pub fn guard(program: &str, args: &mut Vec<String>, cwd: &Path, folder: &Path) -> Option<Stopper> {
    if let Some(container) = Container::prepare(program, args, cwd, folder) {
        return Some(Box::new(move || container.stop()));
    }
    let stop = compose_stop(args).filter(|_| cfg!(windows))?;
    let docker = Docker {
        program: PathBuf::from(program),
    };
    let cwd = cwd.to_path_buf();
    let asked = AtomicBool::new(false);
    Some(Box::new(move || {
        // A second stop ends the client.
        if asked.swap(true, Ordering::SeqCst) {
            return false;
        }
        docker
            .command(&stop)
            .current_dir(&cwd)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .is_ok()
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn a_compose_up_is_stopped_by_its_files_and_services() {
        let stop = |line: &str| compose_stop(&words(line)).map(|w| w.join(" "));
        assert_eq!(
            stop("compose -f up -f b.yaml up --build --timeout 5 --scale web=2 web db").as_deref(),
            Some("compose -f up -f b.yaml stop web db")
        );
        assert_eq!(stop("compose up -d").as_deref(), Some("compose stop"));
        assert_eq!(stop("compose -f a down"), None);
        assert_eq!(stop("build ."), None);
    }

    #[test]
    fn a_run_gets_a_file_for_its_id_and_loses_it() {
        let dir = tempfile::tempdir().unwrap();
        let (cwd, folder) = (dir.path(), dir.path().join("cid"));
        let mut args = words("run -p 1:1 img");
        let first = Container::prepare("docker", &mut args, cwd, &folder).unwrap();
        assert_eq!(args[..2], ["run", "--cidfile"]);
        assert_eq!(args[3..], ["-p", "1:1", "img"]);
        let mut again = words("run img");
        let second = Container::prepare("docker", &mut again, cwd, &folder).unwrap();
        assert_ne!(first.file, second.file);
        assert_eq!(first.id(), None);
        std::fs::write(&first.file, "a".repeat(64)).unwrap();
        assert_eq!(first.id(), Some("a".repeat(64)));
        let file = first.file.clone();
        drop(first);
        assert!(!file.exists());
        // The row's own file is read and kept.
        for line in ["run --cidfile my.id img", "run --cidfile=my.id img"] {
            let mut args = words(line);
            std::fs::write(cwd.join("my.id"), "b".repeat(64)).unwrap();
            let own = Container::prepare("docker", &mut args, cwd, &folder).unwrap();
            assert_eq!(args, words(line));
            assert_eq!(own.id(), Some("b".repeat(64)));
            drop(own);
            assert!(cwd.join("my.id").exists());
        }
        let mut other = words("build .");
        assert!(Container::prepare("docker", &mut other, cwd, &folder).is_none());
        assert_eq!(other, words("build ."));
    }
}
