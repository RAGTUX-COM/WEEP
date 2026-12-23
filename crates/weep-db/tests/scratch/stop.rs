//! A scratch PostgreSQL's end, shared by the tests that start one.

use std::process::Child;

/// Asks for an immediate shutdown (SIGQUIT) before the kill. Killed at once
/// PostgreSQL leaves its System V shared memory segment behind, and macOS has
/// room for 32 in all: after some thirty servers none starts on the machine,
/// the user's own included, until a restart.
pub fn stop(server: &mut Child) {
    #[cfg(unix)]
    {
        use std::time::{Duration, Instant};
        let asked = std::process::Command::new("kill")
            .arg("-QUIT")
            .arg(server.id().to_string())
            .status()
            .is_ok_and(|s| s.success());
        let since = Instant::now();
        while asked && since.elapsed() < Duration::from_secs(10) {
            match server.try_wait() {
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                _ => return,
            }
        }
    }
    let _ = server.kill();
    let _ = server.wait();
}
