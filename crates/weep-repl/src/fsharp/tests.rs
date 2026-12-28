//! F# Interactive's console: the reading of F# text by hand, and the
//! session against the real `dotnet fsi`. The live tests skip with a
//! message without `dotnet` on `PATH` or a scratch `DOTNET_CLI_HOME` (the
//! SDK writes its first-run files there); run them as
//! `HOME=<s> DOTNET_CLI_HOME=<s> TMPDIR=/tmp/<short> <test binary> fsharp::`.

use super::*;
use crate::frame::{Event, MARK};
use crate::session::Session;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

#[test]
fn needs_more_by_hand() {
    let runs = [
        "1 + 1",
        "let x = 3",
        "printfn \"hi\"",
        "let f x = x + 1",
        "let s = \"a;; b\"",
        "let f x =\n    x + 1\n",
        "let f x =\n    x + 1;;",
        "type R = { A: int }",
        "[1; 2;\n 3]\n",
        "let c = '('",
        "let t = typeof<'T>",
        "x ;;",
        "",
        "(*) 2 3",
    ];
    for entry in runs {
        assert!(!needs_more(entry), "{entry:?} runs");
    }
    let more = [
        "let f x =",
        "let f x =\n    x + 1",
        "match x with",
        "if a then",
        "[1; 2;",
        "foo (1,",
        "let s = \"\"\"one",
        "let s = \"one",
        "let s = @\"c:\\",
        "(* a comment",
        "(* (* nested *) still",
        "xs |>",
        "xs\n|> List.map f",
        "fun x ->",
        "type Shape =\n    | Circle of float",
        "let r = { A = 1;",
    ];
    for entry in more {
        assert!(needs_more(entry), "{entry:?} needs more");
    }
}

#[test]
fn the_next_line_is_indented_after_a_head() {
    assert_eq!(next_indent("let f x ="), "    ");
    assert_eq!(next_indent("    match x with"), "        ");
    assert_eq!(next_indent("let f x =\n    x + 1"), "    ");
    assert_eq!(next_indent("let x = 1"), "");
    assert_eq!(next_indent("let s = \"=\""), "");
    assert_eq!(next_indent("xs |> List.map (fun x ->"), "");
    assert_eq!(next_indent("  // a comment ="), "  ");
}

#[test]
fn send_line_takes_the_line_and_what_hangs_under_it() {
    let text = "module M\n\n[<Literal>]\nlet Max = 3\n\nlet square x =\n    // the square\n    x * x\n\nlet total =\n    [1; 2;\n     3]\n    |> List.sum\nprintfn \"%d\" total\n(* a\n   comment *)\n";
    let lines: Vec<&str> = text.split('\n').collect();
    let at = |line: usize| statement_at(text, line).map(|r| lines[r].join("\n"));
    assert_eq!(at(0).as_deref(), Some("module M"));
    assert_eq!(at(1), None);
    // The attribute above goes with its binding, from either line.
    assert_eq!(at(3).as_deref(), Some("[<Literal>]\nlet Max = 3"));
    assert_eq!(
        at(5).as_deref(),
        Some("let square x =\n    // the square\n    x * x")
    );
    // A line inside a body: that line alone.
    assert_eq!(at(7).as_deref(), Some("    x * x"));
    assert_eq!(
        at(9).as_deref(),
        Some("let total =\n    [1; 2;\n     3]\n    |> List.sum")
    );
    // A line inside brackets: from the line that opened them.
    assert_eq!(at(11).as_deref(), Some("    [1; 2;\n     3]"));
    assert_eq!(at(13).as_deref(), Some("printfn \"%d\" total"));
    assert_eq!(at(14), None, "a comment alone");
}

#[test]
fn an_entry_is_ended_and_followed_by_the_sentinel() {
    let wire = entry("let x = 3\n");
    assert!(
        wire.starts_with("let x = 3\n;;\nlet _ = eprintf "),
        "{wire}"
    );
    assert!(wire.ends_with(";;\n"));
    // Its own `;;` is not doubled.
    assert!(entry("1;;").starts_with("1;;\nlet _ ="));
    // The sentinel prints the frame's mark: F#'s `\000\027` is NUL, ESC.
    let spelled = "\\000\\027WEEP:";
    assert!(wire.contains(spelled));
    assert_eq!(MARK, b"\x00\x1bWEEP:");
}

#[test]
fn a_runs_end_is_read_from_its_errors() {
    assert_eq!(status(""), Status::Ok);
    assert_eq!(
        status("stdin(1,1): warning FS0020: The result of this expression has type 'int'"),
        Status::Ok
    );
    assert_eq!(
        status("stdin(1,9): error FS0039: The value or constructor 'y' is not defined."),
        Status::Error
    );
    assert_eq!(
        status("System.Exception: boom\n   at <StartupCode$FSI_0003>\nStopped due to error\n"),
        Status::Error
    );
    assert_eq!(status("- Interrupt\n"), Status::Interrupted);
}

#[test]
fn a_sent_line_names_its_file() {
    assert_eq!(
        located("printfn \"a\"", Path::new("/w/Lib \"x\".fs"), 6),
        "# 7 @\"/w/Lib \"\"x\"\".fs\"\nprintfn \"a\""
    );
}

// ---- the session, on the real F# Interactive -----------------------------------------

/// `dotnet` on `PATH` and a scratch `DOTNET_CLI_HOME`, else the test says
/// so and skips.
fn dotnet() -> Option<PathBuf> {
    if std::env::var_os("DOTNET_CLI_HOME").is_none() {
        eprintln!("skipped: no DOTNET_CLI_HOME (give the SDK a scratch home)");
        return None;
    }
    let found = weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref());
    if found.is_none() {
        eprintln!("skipped: no dotnet on PATH");
    }
    found
}

struct Probe {
    session: Session,
    woke: Receiver<()>,
    seen: Vec<Event>,
}

impl Probe {
    fn start(dotnet: &Path, root: &Path) -> Probe {
        let (tx, woke) = channel();
        let mut s = spec(root, Vec::new());
        s.program = dotnet.to_path_buf();
        let session = Session::start(&s, move || {
            let _ = tx.send(());
        })
        .expect("F# Interactive starts");
        let mut p = Probe {
            session,
            woke,
            seen: Vec::new(),
        };
        p.until(|e| matches!(e, Event::Ready(_)));
        p
    }

    /// Events until one matches, all kept; panics after 60 s.
    fn until(&mut self, done: impl Fn(&Event) -> bool) -> Vec<Event> {
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut got = Vec::new();
        loop {
            for e in self.session.poll() {
                let stop = done(&e);
                got.push(e.clone());
                self.seen.push(e);
                if stop {
                    return got;
                }
            }
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "timed out; saw {:?}", self.seen);
            let _ = self.woke.recv_timeout(left.min(Duration::from_millis(200)));
        }
    }

    fn run(&mut self, source: &str) -> (String, String, Status) {
        self.session.execute(source).unwrap();
        let events = self.until(|e| matches!(e, Event::Done(_) | Event::Exited(_)));
        split(&events)
    }
}

fn split(events: &[Event]) -> (String, String, Status) {
    let (mut out, mut err, mut status) = (String::new(), String::new(), Status::Ok);
    for e in events {
        match e {
            Event::Output { text, error: false } => out.push_str(text),
            Event::Output { text, error: true } => err.push_str(text),
            Event::Done(s) => status = *s,
            _ => {}
        }
    }
    (out, err, status)
}

#[test]
fn fsi_runs_entries_in_one_session() {
    let Some(dotnet) = dotnet() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&dotnet, root.path());
    let ready = p.seen.iter().find_map(|e| match e {
        Event::Ready(v) => Some(v.clone()),
        _ => None,
    });
    let ready = ready.unwrap();
    assert!(ready.starts_with("F# Interactive "), "{ready}");
    assert!(ready.contains("(.NET "), "{ready}");

    let (out, err, status) = p.run("let x = 1 + 2");
    assert_eq!(
        (out.as_str(), err.as_str(), status),
        ("val x: int = 3\n", "", Status::Ok)
    );
    // Several lines, a function, then its use: the bindings shown, no prompt.
    let (out, _, status) = p.run("let square n =\n    n * n\n\nprintfn \"sq %d\" (square x)");
    assert_eq!(status, Status::Ok);
    assert_eq!(out, "sq 9\nval square: n: int -> int\nval it: unit = ()\n");
    // A line that prints the prompt's text stays whole.
    let (out, _, _) = p.run("printfn \"> not a prompt\"");
    assert!(out.starts_with("> not a prompt\n"), "{out:?}");
    // A compiler error: the error stream, the session lives on.
    let (out, err, status) = p.run("let y = z + 1");
    assert_eq!(status, Status::Error);
    assert!(err.contains("error FS0039"), "{err}");
    assert!(!err.starts_with('\n'), "{err:?}");
    assert_eq!(out, "");
    // An exception.
    let (_, err, status) = p.run("(failwith \"boom\" : int)");
    assert_eq!(status, Status::Error);
    assert!(err.contains("System.Exception: boom"), "{err}");
    assert!(err.contains("Stopped due to error"), "{err}");
    // A line sent from a file names its file and line.
    let file = root.path().join("Lib.fs");
    let (_, err, status) = p.run(&located("let w = nope", &file, 41));
    assert_eq!(status, Status::Error);
    assert!(err.contains("Lib.fs(42,9): error FS0039"), "{err}");
    // Still the same session.
    let (out, _, _) = p.run("x + square 2");
    assert_eq!(out, "val it: int = 7\n");
}

/// Windows: no signal reaches a process without a console of ours, so
/// Interrupt says so and does nothing; the session runs on, and a kill
/// (what Restart does) ends it and the `dotnet exec fsi.dll` it started.
#[cfg(windows)]
#[test]
fn ctrl_c_is_refused_in_words_and_a_kill_still_ends_all() {
    let Some(dotnet) = dotnet() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&dotnet, root.path());
    p.session
        .execute("while true do System.Threading.Thread.Sleep 100")
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let said = p.session.interrupt().unwrap_err();
    assert!(said.contains("restart"), "{said}");
    let started = Instant::now();
    p.session.kill();
    let events = p.until(|e| matches!(e, Event::Exited(_)));
    assert!(matches!(events.last(), Some(Event::Exited(_))));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[cfg(unix)]
#[test]
fn ctrl_c_interrupts_the_running_entry() {
    let Some(dotnet) = dotnet() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&dotnet, root.path());
    // A loop in managed code stops at once; a blocking call (a sleep, a
    // read) is let finish first, and the rest of the entry is not run
    // (seen: F# Interactive aborts its evaluation in managed code).
    p.session
        .execute("let mutable n = 0L\nwhile n >= 0L do n <- n + 1L\nprintfn \"slept\"")
        .unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    let started = Instant::now();
    p.session.interrupt().unwrap();
    let events = p.until(|e| matches!(e, Event::Done(_)));
    assert!(started.elapsed() < Duration::from_secs(10));
    let (out, err, status) = split(&events);
    assert_eq!(status, Status::Interrupted, "{err}");
    assert!(!out.contains("slept"), "{out}");
    let (out, _, status) = p.run("printfn \"after\"");
    assert_eq!(status, Status::Ok);
    assert!(out.starts_with("after\n"), "{out:?}");
}

#[test]
fn exit_ends_the_process_with_its_code() {
    let Some(dotnet) = dotnet() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&dotnet, root.path());
    p.session.execute("exit 3").unwrap();
    let events = p.until(|e| matches!(e, Event::Exited(_)));
    assert_eq!(events.last(), Some(&Event::Exited(Some(3))));
}

#[test]
fn a_kill_ends_a_busy_session_and_input_is_refused() {
    let Some(dotnet) = dotnet() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&dotnet, root.path());
    assert!(
        p.session.answer("a line").is_err(),
        "F# Interactive is never asked"
    );
    // 2026-12-24: nor asked what completes a text (no driver inside it).
    assert!(!p.session.completes() && p.session.complete("Sys").is_err());
    p.session
        .execute("while true do System.Threading.Thread.Sleep 100")
        .unwrap();
    std::thread::sleep(Duration::from_millis(500));
    p.session.kill();
    let events = p.until(|e| matches!(e, Event::Exited(_)));
    assert!(matches!(events.last(), Some(Event::Exited(_))));
    // `dotnet fsi` runs F# Interactive as a child of its own: it goes too.
    #[cfg(unix)]
    {
        let group = -(p.session.pid() as libc::pid_t);
        let deadline = Instant::now() + Duration::from_secs(10);
        // SAFETY: signal 0 only asks whether the group has a process.
        while unsafe { libc::kill(group, 0) } == 0 {
            assert!(Instant::now() < deadline, "left running");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
