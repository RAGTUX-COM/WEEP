//! `docker events` as a wake: one process while the Docker tool is
//! visible, killed when its [`Watch`] is dropped.

use crate::cli::Docker;
use std::io::{BufRead, BufReader};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// Something a list shows changed.
    Changed,
    /// The events ended without a drop: the daemon went, or never was.
    Ended,
}

pub struct Watch {
    child: Arc<Mutex<Child>>,
    dropped: Arc<AtomicBool>,
}

impl Watch {
    /// Starts it; `on` runs on a thread of its own at each signal. Asks
    /// for the four kinds the lists show.
    pub fn start(
        docker: &Docker,
        on: impl Fn(Signal) + Send + 'static,
    ) -> Result<Watch, crate::cli::Error> {
        let args = [
            "events",
            "--filter",
            "type=container",
            "--filter",
            "type=image",
            "--filter",
            "type=volume",
            "--filter",
            "type=network",
            "--format",
            "{{json .}}",
        ];
        let mut child = docker
            .command(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| docker.not_started(&e))?;
        let out = child.stdout.take();
        let child = Arc::new(Mutex::new(child));
        let dropped = Arc::new(AtomicBool::new(false));
        let (ended, gone) = (child.clone(), dropped.clone());
        std::thread::spawn(move || {
            if let Some(out) = out {
                for line in BufReader::new(out).split(b'\n') {
                    let Ok(line) = line else { break };
                    if matters(&String::from_utf8_lossy(&line)) {
                        on(Signal::Changed);
                    }
                }
            }
            // Dropped: killed and reaped there.
            if !gone.load(Ordering::SeqCst) {
                let mut child = ended.lock().unwrap_or_else(|e| e.into_inner());
                let _ = child.kill();
                let _ = child.wait();
                drop(child);
                on(Signal::Ended);
            }
        });
        Ok(Watch { child, dropped })
    }

    pub fn pid(&self) -> u32 {
        self.child.lock().unwrap_or_else(|e| e.into_inner()).id()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Whether an event's line is of something the lists show: a health
/// check's `exec_start` every few seconds is not.
fn matters(line: &str) -> bool {
    let Ok(event) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
        return false;
    };
    let action = event
        .get("Action")
        .or_else(|| event.get("status"))
        .and_then(|a| a.as_str())
        .unwrap_or_default();
    let word = action.split(':').next().unwrap_or_default();
    !matches!(
        word,
        "exec_create"
            | "exec_start"
            | "exec_die"
            | "exec_detach"
            | "attach"
            | "detach"
            | "top"
            | "resize"
            | "copy"
            | "export"
            | "archive-path"
            | "extract-to-dir"
            | "push"
            | "save"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_a_list_shows_counts() {
        assert!(matters(
            r#"{"Type":"container","Action":"start","Actor":{"ID":"1"}}"#
        ));
        assert!(matters(
            r#"{"Type":"container","Action":"health_status: healthy"}"#
        ));
        assert!(!matters(
            r#"{"Type":"container","Action":"exec_start: /bin/sh -c true"}"#
        ));
        assert!(!matters("not json"));
    }

    #[cfg(unix)]
    #[test]
    fn the_process_ends_with_the_watch() {
        use std::os::unix::fs::PermissionsExt;
        use std::sync::mpsc::channel;
        use std::time::Duration;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("docker");
        let stand_in = |script: &str| {
            std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            Docker {
                program: program.clone(),
            }
        };
        let docker = stand_in("echo '{\"Action\":\"start\"}'; exec sleep 60");
        let (tx, rx) = channel();
        let watch = Watch::start(&docker, move |s| {
            let _ = tx.send(s);
        })
        .unwrap();
        let wait = Duration::from_secs(10);
        assert_eq!(rx.recv_timeout(wait), Ok(Signal::Changed));
        drop(watch);
        // The sender goes with the thread, no `Ended` said.
        assert!(rx.recv_timeout(wait).is_err());

        let docker = stand_in("exit 1");
        let (tx, rx) = channel();
        let _watch = Watch::start(&docker, move |s| {
            let _ = tx.send(s);
        })
        .unwrap();
        assert_eq!(rx.recv_timeout(wait), Ok(Signal::Ended));
    }
}
