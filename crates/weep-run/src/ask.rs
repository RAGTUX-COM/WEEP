//! A short question asked of a program: its output whole, within a time
//! limit, given up when whoever asked no longer wants it. For a worker
//! thread; a [`Run`], so the program and what it started end together.

use crate::config::Command;
use crate::process::{Event, Run};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// What a program that ended by itself said.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Answer {
    pub stdout: String,
    pub stderr: String,
    /// `None` when a signal ended it.
    pub code: Option<i32>,
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoAnswer {
    /// It did not start: why.
    Start(String),
    /// It had not ended after the limit, and was stopped.
    Late(Duration),
    /// Given up by the one who asked.
    GivenUp,
}

impl NoAnswer {
    /// The words for `program`'s silence.
    pub fn words(&self, program: &str) -> String {
        match self {
            NoAnswer::Start(why) => format!("{program} could not start: {why}"),
            NoAnswer::Late(limit) => format!(
                "{program} did not answer within {} seconds and was stopped",
                limit.as_secs_f32().ceil()
            ),
            NoAnswer::GivenUp => format!("{program} was not waited for"),
        }
    }
}

/// How often a wait looks whether it was given up.
const LOOK: Duration = Duration::from_millis(50);

/// Runs `command` and waits for its end: at most `limit`, and only while
/// `given_up` is not set. Blocking.
pub fn ask(command: &Command, limit: Duration, given_up: &AtomicBool) -> Result<Answer, NoAnswer> {
    let (tx, rx) = mpsc::channel::<()>();
    let started = Instant::now();
    let mut run = Run::spawn(command, move || {
        let _ = tx.send(());
    })
    .map_err(NoAnswer::Start)?;
    let mut answer = Answer::default();
    loop {
        for event in run.poll() {
            match event {
                Event::Line(line) => {
                    answer.stdout.push_str(&line);
                    answer.stdout.push('\n');
                }
                Event::Stderr(line) => {
                    answer.stderr.push_str(&line);
                    answer.stderr.push('\n');
                }
                Event::Exited(code) => {
                    answer.code = code;
                    return Ok(answer);
                }
            }
        }
        if given_up.load(Ordering::Relaxed) {
            run.kill();
            return Err(NoAnswer::GivenUp);
        }
        let Some(left) = limit.checked_sub(started.elapsed()) else {
            run.kill();
            return Err(NoAnswer::Late(limit));
        };
        if rx.recv_timeout(left.min(LOOK)) == Err(mpsc::RecvTimeoutError::Disconnected) {
            // The threads that wake are gone with their last word sent.
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        Command {
            program: "sh".into(),
            args: vec!["-c".into(), script.into()],
            cwd: std::env::temp_dir(),
            env: Vec::new(),
            display: "sh".into(),
        }
    }

    #[test]
    fn a_program_answers_or_is_given_up() {
        let asked = AtomicBool::new(false);
        let long = Duration::from_secs(20);
        let answer = ask(&sh("echo a; echo b >&2; exit 3"), long, &asked).unwrap();
        assert_eq!((answer.stdout.as_str(), answer.code), ("a\n", Some(3)));
        assert_eq!(answer.stderr, "b\n");

        // One that never ends, with a child that holds its pipes.
        let limit = Duration::from_millis(200);
        let started = Instant::now();
        let late = ask(&sh("sleep 30 & sleep 30"), limit, &asked).unwrap_err();
        assert_eq!(late, NoAnswer::Late(limit));
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(
            late.words("ctest"),
            "ctest did not answer within 1 seconds and was stopped"
        );

        asked.store(true, Ordering::Relaxed);
        assert_eq!(ask(&sh("sleep 30"), long, &asked), Err(NoAnswer::GivenUp));
        let none = Command {
            program: "weep-no-such-program".into(),
            ..sh("")
        };
        asked.store(false, Ordering::Relaxed);
        assert!(matches!(ask(&none, long, &asked), Err(NoAnswer::Start(_))));
    }
}
