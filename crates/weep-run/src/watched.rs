//! A job of several processes that a run tab shows and stops (a coverage
//! run): the job's own code runs them one after another on a thread of its
//! own through [`Worker`], the `weep_cargo::command::Processes` it is
//! handed, and reads what each printed; the tab holds the [`Watched`] end,
//! which says which command started and gives the lines as they come. Each
//! process is a [`Run`], so stopping ends the one running with everything
//! it started, and no other starts after that: the job's code gets an
//! error for it.

use crate::config::Command;
use crate::process::{Event, Process, Run};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use weep_cargo::command::{CargoCommand, Output, Processes, Show};

/// What the job's code is told when the user stopped it.
pub const STOPPED: &str = "stopped";

/// What a watched job does, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum WatchedEvent {
    /// It starts this command; the lines after it are its own.
    Started(Command),
    Line(String),
    Stderr(String),
}

type Wake = Arc<dyn Fn() + Send + Sync>;

#[derive(Default)]
struct State {
    stopped: bool,
    /// The process running now.
    running: Option<Arc<Process>>,
}

type Shared = Arc<Mutex<State>>;

fn lock(shared: &Shared) -> MutexGuard<'_, State> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

/// The end that watches: poll it for what the job does, stop it. Dropping
/// it stops the job.
pub struct Watched {
    shared: Shared,
    rx: Receiver<WatchedEvent>,
}

/// The end the job's code runs its processes with.
pub struct Worker {
    shared: Shared,
    tx: Sender<WatchedEvent>,
    wake: Wake,
}

/// The two ends of a job; `wake` runs on a worker thread whenever there is
/// something to [`Watched::poll`].
pub fn watched(wake: impl Fn() + Send + Sync + 'static) -> (Watched, Worker) {
    let shared = Shared::default();
    let (tx, rx) = channel();
    let worker = Worker {
        shared: shared.clone(),
        tx,
        wake: Arc::new(wake),
    };
    (Watched { shared, rx }, worker)
}

impl Watched {
    /// Everything the job did since the last poll.
    pub fn poll(&self) -> Vec<WatchedEvent> {
        self.rx.try_iter().collect()
    }

    /// Ends the process running with everything it started (as
    /// [`Run::kill`] does) and lets no other start.
    pub fn stop(&self) {
        let running = {
            let mut state = lock(&self.shared);
            state.stopped = true;
            state.running.clone()
        };
        if let Some(process) = running {
            process.stop();
        }
    }

    pub fn stopped(&self) -> bool {
        lock(&self.shared).stopped
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Worker {
    fn send(&self, event: WatchedEvent) {
        // Nobody watches any more: the job was stopped with that.
        let _ = self.tx.send(event);
    }
}

impl Processes for Worker {
    fn run(&self, command: &CargoCommand, show: Show) -> Result<Output, String> {
        if lock(&self.shared).stopped {
            return Err(STOPPED.into());
        }
        let command = Command::from(command);
        self.send(WatchedEvent::Started(command.clone()));
        (self.wake)();
        let (woken, wakes) = channel::<()>();
        let mut run = Run::spawn(&command, move || {
            let _ = woken.send(());
        })
        .map_err(|e| format!("Cannot run {}: {e}", command.program))?;
        {
            let mut state = lock(&self.shared);
            // Stopped while it was being started.
            if state.stopped {
                drop(state);
                run.kill();
                return Err(STOPPED.into());
            }
            state.running = Some(run.process());
        }
        let mut out = Output {
            success: false,
            code: None,
            stdout: String::new(),
            stderr: String::new(),
        };
        while !run.exited() && wakes.recv().is_ok() {
            let mut shown = false;
            for event in run.poll() {
                let (line, stderr) = match event {
                    Event::Line(line) => (line, false),
                    Event::Stderr(line) => (line, true),
                    Event::Exited(code) => {
                        out.code = code;
                        out.success = code == Some(0);
                        continue;
                    }
                };
                let text = if stderr {
                    &mut out.stderr
                } else {
                    &mut out.stdout
                };
                text.push_str(&line);
                text.push('\n');
                if show.shows(&line, stderr) {
                    shown = true;
                    self.send(match stderr {
                        true => WatchedEvent::Stderr(line),
                        false => WatchedEvent::Line(line),
                    });
                }
            }
            if shown {
                (self.wake)();
            }
        }
        let mut state = lock(&self.shared);
        state.running = None;
        match state.stopped {
            true => Err(STOPPED.into()),
            false => Ok(out),
        }
    }
}

impl From<&CargoCommand> for Command {
    fn from(command: &CargoCommand) -> Command {
        Command {
            program: command.program.to_string_lossy().into_owned(),
            args: command.args.clone(),
            cwd: command.cwd.clone(),
            env: command.env.clone(),
            display: command.display(),
        }
    }
}

impl From<&Command> for CargoCommand {
    fn from(command: &Command) -> CargoCommand {
        CargoCommand {
            program: (&command.program).into(),
            args: command.args.clone(),
            cwd: command.cwd.clone(),
            env: command.env.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    #[cfg(unix)]
    use std::time::{Duration, Instant};

    fn shell(text: &str) -> CargoCommand {
        (&Command::shell(text, Path::new("."))).into()
    }

    fn lines(events: Vec<WatchedEvent>) -> Vec<String> {
        events
            .into_iter()
            .map(|e| match e {
                WatchedEvent::Started(c) => format!("$ {}", c.args.last().unwrap()),
                WatchedEvent::Line(l) => l,
                WatchedEvent::Stderr(l) => format!("! {l}"),
            })
            .collect()
    }

    /// Two processes: each command said, its lines after it, data kept from
    /// the user and given to the job whole.
    #[test]
    fn the_steps_and_their_lines_come_in_order() {
        let (watched, worker) = watched(|| {});
        let first = worker.run(&shell("echo one"), Show::All).unwrap();
        assert!(first.success);
        assert_eq!(first.stdout, "one\n");
        let data = worker.run(&shell("echo data"), Show::Errors).unwrap();
        assert_eq!(data.stdout, "data\n");
        let failed = worker.run(&shell("exit 3"), Show::All).unwrap();
        assert_eq!((failed.success, failed.code), (false, Some(3)));
        assert_eq!(
            lines(watched.poll()),
            ["$ echo one", "one", "$ echo data", "$ exit 3"]
        );
    }

    #[test]
    fn a_command_that_cannot_start_says_so() {
        let (_watched, worker) = watched(|| {});
        let mut missing = shell("");
        missing.program = "no-such-program-weep".into();
        let error = worker.run(&missing, Show::All).unwrap_err();
        assert!(
            error.starts_with("Cannot run no-such-program-weep: "),
            "{error}"
        );
    }

    /// A line arrives while its process still runs, and a stop then ends
    /// the process with what it started; no other starts.
    #[cfg(unix)]
    #[test]
    fn a_stop_ends_the_running_step_whole_and_starts_no_other() {
        let dir = tempfile::tempdir().unwrap();
        let after = dir.path().join("after");
        let (woken, wakes) = channel();
        let woken = Mutex::new(woken);
        let (watched, worker) = watched(move || {
            let _ = woken.lock().unwrap().send(());
        });
        let next = after.clone();
        let job = std::thread::spawn(move || {
            // The child sleeps in the group; the shell says its pid.
            let one = worker.run(&shell("sleep 300 & echo $!; wait"), Show::All);
            let two = worker.run(&shell(&format!("touch {}", next.display())), Show::All);
            (one, two)
        });
        let mut said = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(20);
        while said.len() < 2 {
            assert!(Instant::now() < deadline, "the line comes as it runs");
            let _ = wakes.recv_timeout(Duration::from_millis(100));
            said.extend(lines(watched.poll()));
        }
        assert!(!job.is_finished());
        let child: libc::pid_t = said[1].parse().unwrap();
        let alive = || unsafe { libc::kill(child, 0) } == 0;
        assert!(alive());
        watched.stop();
        assert!(watched.stopped());
        let (one, two) = job.join().unwrap();
        assert_eq!(one, Err(STOPPED.to_string()));
        assert_eq!(two, Err(STOPPED.to_string()));
        assert!(!after.exists());
        // Orphaned, it is reaped by the system.
        while alive() {
            assert!(Instant::now() < deadline, "the sleep ends too");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The tab is closed: what watched is gone, and the job ends.
    #[cfg(unix)]
    #[test]
    fn letting_go_of_a_job_stops_it() {
        let (watched, worker) = watched(|| {});
        let job = std::thread::spawn(move || worker.run(&shell("sleep 300"), Show::All));
        std::thread::sleep(Duration::from_millis(200));
        let dropped = Instant::now();
        drop(watched);
        assert_eq!(job.join().unwrap(), Err(STOPPED.to_string()));
        assert!(dropped.elapsed() < Duration::from_secs(20));
    }
}
