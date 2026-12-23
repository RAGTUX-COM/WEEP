//! The client against the real debugpy (Python pack, rung 4): Python
//! files written into a temporary folder, launched (a file, a module, a
//! pytest test), attached to (by `connect`, by process id) and driven,
//! their child processes through the sessions debugpy announces. Each test
//! skips itself (saying why) without an interpreter that has debugpy
//! (`nix-shell -p 'python3.withPackages(ps: [ps.debugpy ps.pytest])'`);
//! the attach by process id also needs gdb (lldb on macOS) on `PATH`.
//!
//! Nothing here touches the network or the home folder: the debuggees get
//! a scratch `HOME`. Every test ends what it started, a failure's
//! unwinding included: the client's drop ends debugpy's adapter, whose
//! launcher then kills the debuggee's process group; what a test starts
//! itself is a [`Reaped`].

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use weep_dap::python::{self, Launch, Target, TestFramework};
use weep_dap::{
    AdapterCommand, Client, EvalContext, Event, OutputCategory, RequestId, Response,
    SourceBreakpoint, Start, Variable,
};

const TIMEOUT: Duration = Duration::from_secs(60);

/// 0-based lines of `MAIN`: `add`'s `total = a + b`, its `return`, and
/// `main`'s call of it.
const ADD_LINE: usize = 10;
const RETURN_LINE: usize = 11;
const CALL_LINE: usize = 18;

const MAIN: &str = r#"import sys


class Point:
    def __init__(self, x, y):
        self.x = x
        self.y = y


def add(a, b):
    total = a + b
    return total


def main():
    data = {"a": 1, "b": [2, 3]}
    items = [10, 20, 30]
    point = Point(3, 4)
    result = add(point.x, point.y)
    print("result", result)
    return result


if __name__ == "__main__":
    sys.exit(main())
"#;

/// 0-based line of `TOOL`'s `name = ...`.
const TOOL_LINE: usize = 2;

const TOOL: &str = r#"import sys

name = __name__ + " " + __spec__.name
print("module", name)
"#;

/// 0-based line of the test's `assert`.
const ASSERT_LINE: usize = 6;

const TEST: &str = r#"def double(n):
    return n * 2


def test_double():
    value = double(21)
    assert value == 42
"#;

/// 0-based line of `LOOP`'s `total += i`.
const LOOP_LINE: usize = 2;

const LOOP: &str = r#"total = 0
for i in range(5):
    total += i
print("total", total)
"#;

/// Starts `child.py` and waits for it.
const PARENT: &str = r#"import subprocess
import sys

print("parent start", flush=True)
done = subprocess.run([sys.executable, "child.py"])
print("child exit", done.returncode)
"#;

/// 0-based line of `CHILD`'s `square = n * n`.
const CHILD_LINE: usize = 1;

const CHILD: &str = r#"def work(n):
    square = n * n
    return square


print("in child", work(6))
"#;

/// 0-based line of `POOL`'s `square = n * n`.
const WORKER_LINE: usize = 4;

/// A `multiprocessing` worker, started the way every platform can.
const POOL: &str = r#"import multiprocessing


def work(n):
    square = n * n
    print("in worker", square, flush=True)


if __name__ == "__main__":
    worker = multiprocessing.get_context("spawn").Process(target=work, args=(5,))
    worker.start()
    worker.join()
    print("worker exit", worker.exitcode)
"#;

/// 0-based line of `THROWS`'s `raise`.
const RAISE_LINE: usize = 1;

const THROWS: &str = r#"def boom(n):
    raise ValueError("boom %d" % n)


try:
    boom(1)
except ValueError as e:
    print("caught", e)
boom(2)
"#;

/// 0-based line of `GREET`'s `text = ...`.
const GREET_LINE: usize = 1;

const GREET: &str = r#"def greet(name):
    text = "hello " + name
    return text


print(greet("weep"))
"#;

/// 0-based line of `TICK`'s `return n + 1`.
const TICK_LINE: usize = 13;

/// Lets any process of the user trace it (Yama's `ptrace_scope` 1 lets
/// only a parent), writes its pid, and ticks until it is killed.
const TICK: &str = r#"import ctypes
import os
import sys
import time

try:
    # PR_SET_PTRACER, PR_SET_PTRACER_ANY
    ctypes.CDLL(None).prctl(0x59616D61, ctypes.c_ulong(-1), 0, 0, 0)
except Exception:
    pass
open(sys.argv[1], "w").write(str(os.getpid()))
def tick(n):
    n = n
    return n + 1


n = 0
while True:
    n = tick(n)
    time.sleep(0.05)
"#;

/// Writes its pid and its child's, and runs until it is ended.
const FOREVER: &str = r#"import os
import subprocess
import sys
import time

if len(sys.argv) > 1:
    open(sys.argv[1], "w").write(str(os.getpid()))
    while True:
        time.sleep(0.05)
child = subprocess.Popen([sys.executable, __file__, "child.pid"])
open("parent.pid", "w").write(str(os.getpid()))
while True:
    time.sleep(0.05)
"#;

/// A scratch folder (canonical) holding `files`, and a scratch home in it.
fn fixture(files: &[(&str, &str)]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    // Without the `\\?\` Windows' canonical form has: a workspace is
    // opened by its plain path, and Python spells its files so.
    let root = match root.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => root,
    };
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::fs::create_dir_all(root.join(".home")).unwrap();
    (dir, root)
}

/// debugpy's adapter on the interpreter of `root`, or why the test skips.
fn adapter(root: &Path) -> Option<AdapterCommand> {
    match python::adapter(root, None) {
        Ok(adapter) => Some(adapter),
        Err(why) => {
            eprintln!("skipped: {why} (nix-shell -p 'python3.withPackages(ps: [ps.debugpy])')");
            None
        }
    }
}

/// The debuggee's environment: nothing of the real home, no bytecode
/// written beside the fixture.
fn scratch_env(root: &Path) -> Vec<(String, String)> {
    let home = root.join(".home").display().to_string();
    [
        ("HOME", home.clone()),
        ("XDG_CACHE_HOME", format!("{home}/cache")),
        ("XDG_CONFIG_HOME", format!("{home}/config")),
        ("PYTHONDONTWRITEBYTECODE", "1".to_string()),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v))
    .collect()
}

fn launch(root: &Path, target: Target) -> Launch {
    let mut l = Launch::new("test", target, root);
    l.env = scratch_env(root);
    l
}

fn file(root: &Path, name: &str) -> Launch {
    launch(root, Target::File(root.join(name)))
}

fn at(line: usize) -> SourceBreakpoint {
    SourceBreakpoint {
        line,
        ..SourceBreakpoint::default()
    }
}

struct Session {
    client: Client,
    rx: Receiver<()>,
    /// Every event so far, for a failure's message and for looking back.
    seen: Vec<Event>,
    /// Events not yet handed out by `next`.
    queue: std::collections::VecDeque<Event>,
}

impl Session {
    fn start(
        adapter: &AdapterCommand,
        start: Start,
        breakpoints: Vec<(PathBuf, Vec<SourceBreakpoint>)>,
    ) -> Session {
        let (tx, rx) = channel();
        let client = Client::start(adapter, start, breakpoints, move || {
            let _ = tx.send(());
        })
        .expect("debugpy starts");
        Session {
            client,
            rx,
            seen: Vec::new(),
            queue: Default::default(),
        }
    }

    fn pump(&mut self, wait: Duration) {
        let _ = self.rx.recv_timeout(wait);
        let events = self.client.poll();
        self.seen.extend(events.iter().cloned());
        self.queue.extend(events);
    }

    /// The next event `pick` takes, skipping the others.
    fn next<T>(&mut self, what: &str, mut pick: impl FnMut(&Event) -> Option<T>) -> T {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            while let Some(event) = self.queue.pop_front() {
                if let Some(found) = pick(&event) {
                    return found;
                }
            }
            if Instant::now() > deadline {
                let tail: Vec<&Event> = self.seen.iter().rev().take(400).collect();
                panic!("timed out waiting for {what}; the last events, newest first: {tail:#?}");
            }
            self.pump(Duration::from_millis(50));
        }
    }

    /// The next stop: its reason, thread and the breakpoints hit.
    fn stopped(&mut self) -> (String, i64, Vec<i64>) {
        self.next("a stop", |e| match e {
            Event::Stopped {
                reason,
                thread_id,
                hit_breakpoint_ids,
                ..
            } => Some((
                reason.clone(),
                thread_id.expect("a stop names its thread"),
                hit_breakpoint_ids.clone(),
            )),
            _ => None,
        })
    }

    fn answer(&mut self, id: RequestId) -> Result<Response, String> {
        // It may have arrived while another event was waited for.
        if let Some(found) = self.seen.iter().find_map(|e| match e {
            Event::Response { id: got, result } if *got == id => Some(result.clone()),
            _ => None,
        }) {
            self.queue
                .retain(|e| !matches!(e, Event::Response { id: got, .. } if *got == id));
            return found;
        }
        self.next("an answer", |e| match e {
            Event::Response { id: got, result } if *got == id => Some(result.clone()),
            _ => None,
        })
    }

    fn terminated(&mut self) {
        self.next("the end", |e| matches!(e, Event::Terminated).then_some(()));
    }

    fn exited(&mut self) -> i64 {
        self.next("the exit", |e| match e {
            Event::Exited(code) => Some(*code),
            _ => None,
        })
    }

    /// The top frame of a stopped thread: its id, name, file and line.
    fn top_frame(&mut self, thread: i64) -> (i64, String, Option<PathBuf>, usize) {
        let id = self.client.stack_trace(thread);
        match self.answer(id) {
            Ok(Response::StackTrace { thread_id, frames }) => {
                assert_eq!(thread_id, thread);
                let top = frames.first().expect("a frame");
                (top.id, top.name.clone(), top.path.clone(), top.line)
            }
            other => panic!("stackTrace: {other:?}"),
        }
    }

    fn evaluate(&mut self, expression: &str, frame: i64, context: EvalContext) -> String {
        let id = self.client.evaluate(expression, Some(frame), context);
        match self.answer(id) {
            Ok(Response::Evaluate { result, .. }) => result,
            other => panic!("evaluate {expression}: {other:?}"),
        }
    }

    fn variables(&mut self, reference: i64) -> Vec<Variable> {
        let id = self.client.variables(reference);
        match self.answer(id) {
            Ok(Response::Variables { variables, .. }) => variables,
            other => panic!("variables: {other:?}"),
        }
    }

    /// The frame's local variables.
    fn locals(&mut self, frame: i64) -> Vec<Variable> {
        let id = self.client.scopes(frame);
        let scopes = match self.answer(id) {
            Ok(Response::Scopes { frame_id, scopes }) => {
                assert_eq!(frame_id, frame);
                scopes
            }
            other => panic!("scopes: {other:?}"),
        };
        let local = scopes.first().expect("a scope");
        assert_eq!(
            weep_dap::session_of(local.variables_reference),
            weep_dap::session_of(frame)
        );
        self.variables(local.variables_reference)
    }

    /// Steps with `step` and waits for the step's stop.
    fn step(&mut self, thread: i64, step: fn(&mut Client, i64) -> RequestId) -> (String, i64) {
        let id = step(&mut self.client, thread);
        assert_eq!(self.answer(id), Ok(Response::Ack));
        let (reason, thread, _) = self.stopped();
        (reason, thread)
    }

    fn resume(&mut self, thread: i64) {
        let id = self.client.resume(thread);
        assert_eq!(self.answer(id), Ok(Response::Ack));
    }

    /// The text of every output event so far, of the given category.
    fn output(&self, category: OutputCategory) -> String {
        self.seen
            .iter()
            .filter_map(|e| match e {
                Event::Output { category: c, text } if *c == category => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }
}

fn named<'a>(variables: &'a [Variable], name: &str) -> &'a Variable {
    variables
        .iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no {name} among {variables:#?}"))
}

/// Whether a process is still there (a zombie is not).
fn alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
            Ok(stat) => !stat
                .rsplit_once(')')
                .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')),
            Err(_) => false,
        }
    }
    #[cfg(windows)]
    {
        weep_toolchain::job::alive(pid)
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
}

fn wait_gone(pids: &[u32], what: &str) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let left: Vec<u32> = pids.iter().copied().filter(|p| alive(*p)).collect();
        if left.is_empty() {
            return;
        }
        assert!(Instant::now() < deadline, "{what}: still running: {left:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The pid a debuggee wrote into `path`, once it did; `session`, when
/// there is one, is kept going meanwhile (its handshake is the client's
/// to answer before the debuggee runs).
fn pid_in(path: &Path, mut session: Option<&mut Session>) -> u32 {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Some(pid) = std::fs::read_to_string(path)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return pid;
        }
        assert!(Instant::now() < deadline, "no pid in {}", path.display());
        match session.as_deref_mut() {
            Some(s) => s.pump(Duration::from_millis(20)),
            None => std::thread::sleep(Duration::from_millis(20)),
        }
    }
}

/// A process the test started, killed and reaped when the test ends, a
/// panic's unwinding included.
struct Reaped(std::process::Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_file_stops_at_a_breakpoint_and_shows_its_frame_and_values() {
    let (_dir, root) = fixture(&[("main.py", MAIN)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    assert_eq!(adapter.name, weep_dap::DEBUGPY);
    assert!(!adapter.server);
    let source = root.join("main.py");
    let start = python::launch(&file(&root, "main.py"));
    let mut s = Session::start(&adapter, start, vec![(source.clone(), vec![at(CALL_LINE)])]);

    // The verdict on the breakpoints sent at the start, under the tree's id.
    let breakpoint = s.next("the first verdict", |e| match e {
        Event::Response {
            result: Ok(Response::SetBreakpoints { path, breakpoints }),
            ..
        } if *path == source => Some(breakpoints[0].id.expect("an id")),
        _ => None,
    });

    let (reason, thread, hit) = s.stopped();
    assert_eq!(reason, "breakpoint");
    // The first session is the process itself.
    assert_eq!(weep_dap::session_of(thread), 0);
    // debugpy names no breakpoint in its stops.
    assert!(hit.is_empty() || hit == vec![breakpoint], "{hit:?}");
    let (frame, name, path, line) = s.top_frame(thread);
    assert_eq!(name, "main");
    assert_eq!(path.as_deref(), Some(source.as_path()));
    assert_eq!(line, CALL_LINE);

    // A dict, a list and an object, each with its children.
    let locals = s.locals(frame);
    let data = named(&locals, "data").clone();
    assert!(data.value.contains("'a': 1"), "{data:?}");
    assert_eq!(data.type_name.as_deref(), Some("dict"));
    assert_ne!(data.variables_reference, 0);
    let entries = s.variables(data.variables_reference);
    assert_eq!(named(&entries, "'a'").value, "1");
    assert_eq!(named(&entries, "'b'").value, "[2, 3]");
    let items = named(&locals, "items").clone();
    assert_eq!(items.value, "[10, 20, 30]");
    let elements = s.variables(items.variables_reference);
    assert_eq!(named(&elements, "1").value, "20");
    let point = named(&locals, "point").clone();
    assert!(point.value.contains("Point object"), "{point:?}");
    let fields = s.variables(point.variables_reference);
    assert_eq!(named(&fields, "x").value, "3");
    assert_eq!(named(&fields, "y").value, "4");
    assert!(named(&fields, "x").evaluate_name.is_some());

    // Evaluated in the frame, in each context.
    assert_eq!(
        s.evaluate("point.x * point.y", frame, EvalContext::Watch),
        "12"
    );
    assert_eq!(s.evaluate("items[2]", frame, EvalContext::Hover), "30");
    assert_eq!(s.evaluate("len(data)", frame, EvalContext::Repl), "2");
    let id = s
        .client
        .evaluate("no_such_name", Some(frame), EvalContext::Watch);
    assert!(s.answer(id).is_err());

    // Into `add`, over its first line, out to the caller.
    let (reason, thread) = s.step(thread, Client::step_into);
    assert_eq!(reason, "step");
    let (frame, name, _, line) = s.top_frame(thread);
    assert_eq!((name.as_str(), line), ("add", ADD_LINE));
    assert_eq!(s.evaluate("a + b", frame, EvalContext::Watch), "7");
    let (_, thread) = s.step(thread, Client::step_over);
    let (frame, _, _, line) = s.top_frame(thread);
    assert_eq!(line, RETURN_LINE);
    assert_eq!(s.evaluate("total", frame, EvalContext::Watch), "7");
    let (_, thread) = s.step(thread, Client::step_out);
    let (frame, name, _, line) = s.top_frame(thread);
    assert_eq!(name, "main");
    assert!(line == CALL_LINE || line == CALL_LINE + 1, "{line}");
    // `showReturnValue`: what `add` returned, among the locals.
    let locals = s.locals(frame);
    assert!(
        locals
            .iter()
            .any(|v| v.name.contains("add") && v.value == "7"),
        "{locals:#?}"
    );

    // On to the end: the program's exit code, its output.
    s.resume(thread);
    assert_eq!(s.exited(), 7);
    s.terminated();
    assert!(s.client.gives_exit_code());
    assert!(s.output(OutputCategory::Stdout).contains("result 7"));
    let adapter_pid = s.client.adapter_pid();
    drop(s);
    wait_gone(&[adapter_pid], "the adapter after the end");
}

#[test]
fn a_module_runs_as_python_dash_m() {
    let (_dir, root) = fixture(&[("pkg/__init__.py", ""), ("pkg/tool.py", TOOL)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("pkg/tool.py");
    let start = python::launch(&launch(&root, Target::Module("pkg.tool".into())));
    let mut s = Session::start(&adapter, start, vec![(source.clone(), vec![at(TOOL_LINE)])]);
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let (frame, _, path, line) = s.top_frame(thread);
    assert_eq!((path.as_deref(), line), (Some(source.as_path()), TOOL_LINE));
    assert_eq!(
        s.evaluate("__name__", frame, EvalContext::Watch),
        "'__main__'"
    );
    s.resume(thread);
    assert_eq!(s.exited(), 0);
    s.terminated();
    let out = s.output(OutputCategory::Stdout);
    assert!(out.contains("module __main__ pkg.tool"), "{out}");
}

#[test]
fn a_pytest_test_stops_inside_the_test() {
    let (_dir, root) = fixture(&[("tests/test_calc.py", TEST)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("tests/test_calc.py");
    let start = python::test_launch(
        TestFramework::Pytest,
        &["tests/test_calc.py::test_double".into()],
        &["-q".into(), "-p".into(), "no:cacheprovider".into()],
        &launch(&root, Target::File(PathBuf::new())),
    );
    let mut s = Session::start(
        &adapter,
        start,
        vec![(source.clone(), vec![at(ASSERT_LINE)])],
    );
    let found = s.next("the first verdict or the end", |e| match e {
        Event::Stopped { .. } => Some(true),
        Event::Output { text, .. } if text.contains("No module named pytest") => Some(false),
        _ => None,
    });
    if !found {
        eprintln!("skipped: the interpreter has no pytest");
        return;
    }
    let (_, thread, _) = s.stopped_again();
    let (frame, name, path, line) = s.top_frame(thread);
    assert_eq!(name, "test_double");
    assert_eq!(
        (path.as_deref(), line),
        (Some(source.as_path()), ASSERT_LINE)
    );
    assert_eq!(s.evaluate("value", frame, EvalContext::Watch), "42");
    s.resume(thread);
    assert_eq!(s.exited(), 0);
    s.terminated();
    assert!(s.output(OutputCategory::Stdout).contains("1 passed"));
}

impl Session {
    /// The stop [`Session::next`] already looked at, from the record.
    fn stopped_again(&mut self) -> (String, i64, Vec<i64>) {
        self.seen
            .iter()
            .rev()
            .find_map(|e| match e {
                Event::Stopped {
                    reason,
                    thread_id,
                    hit_breakpoint_ids,
                    ..
                } => Some((
                    reason.clone(),
                    thread_id.expect("a thread"),
                    hit_breakpoint_ids.clone(),
                )),
                _ => None,
            })
            .expect("a stop")
    }
}

#[test]
fn a_condition_is_the_adapters() {
    let (_dir, root) = fixture(&[("loop.py", LOOP)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("loop.py");
    let rows = vec![SourceBreakpoint {
        line: LOOP_LINE,
        condition: Some("i == 3".into()),
        ..SourceBreakpoint::default()
    }];
    let start = python::launch(&file(&root, "loop.py"));
    let mut s = Session::start(&adapter, start, vec![(source, rows)]);
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let (frame, ..) = s.top_frame(thread);
    assert_eq!(s.evaluate("i", frame, EvalContext::Watch), "3");
    assert_eq!(s.evaluate("total", frame, EvalContext::Watch), "3");
    s.resume(thread);
    s.terminated();
    assert!(s.output(OutputCategory::Stdout).contains("total 10"));
}

/// The joined tree (2026-12-22): debugpy declares hit conditions and log
/// points, so the client's emulation (`emulate.rs`, netcoredbg's) leaves
/// them to it: the rows go as written and debugpy keeps them.
#[test]
fn hit_counts_and_log_points_are_the_adapters() {
    let (_dir, root) = fixture(&[("loop.py", LOOP)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("loop.py");
    let rows = vec![
        SourceBreakpoint {
            line: LOOP_LINE,
            hit_condition: Some("== 4".into()),
            ..SourceBreakpoint::default()
        },
        SourceBreakpoint {
            line: LOOP_LINE + 1,
            log_message: Some("logged total {total}".into()),
            ..SourceBreakpoint::default()
        },
    ];
    let start = python::launch(&file(&root, "loop.py"));
    let mut s = Session::start(&adapter, start, vec![(source, rows)]);
    let (reason, thread, _) = s.stopped();
    assert!(s.client.supports("supportsHitConditionalBreakpoints"));
    assert!(s.client.supports("supportsLogPoints"));
    assert_eq!(reason, "breakpoint");
    let (frame, ..) = s.top_frame(thread);
    assert_eq!(s.evaluate("i", frame, EvalContext::Watch), "3");
    s.resume(thread);
    s.terminated();
    let all: String = s
        .seen
        .iter()
        .filter_map(|e| match e {
            Event::Output { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(all.contains("logged total 10"), "{all}");
    assert!(all.contains("total 10"), "{all}");
}

#[test]
fn a_child_process_stops_in_a_session_of_its_own() {
    let (_dir, root) = fixture(&[("parent.py", PARENT), ("child.py", CHILD)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("child.py");
    let start = python::launch(&file(&root, "parent.py"));
    let mut s = Session::start(
        &adapter,
        start,
        vec![(source.clone(), vec![at(CHILD_LINE)])],
    );
    let (reason, thread, hit) = s.stopped();
    assert_eq!(reason, "breakpoint");
    assert!(weep_dap::session_of(thread) >= 1, "a child's: {thread}");
    assert_eq!(s.client.session_count(), 2);
    assert!(hit.len() <= 1, "{hit:?}");
    let (frame, name, path, line) = s.top_frame(thread);
    assert_eq!(name, "work");
    assert_eq!(
        (path.as_deref(), line),
        (Some(source.as_path()), CHILD_LINE)
    );
    assert_eq!(s.evaluate("n", frame, EvalContext::Watch), "6");
    let locals = s.locals(frame);
    assert_eq!(named(&locals, "n").value, "6");
    // Every session's threads in one answer: the parent's and the child's.
    let id = s.client.threads();
    let parent = match s.answer(id) {
        Ok(Response::Threads(threads)) => {
            assert!(threads.iter().any(|t| t.id == thread), "{threads:?}");
            let parent = threads.iter().find(|t| weep_dap::session_of(t.id) == 0);
            parent.unwrap_or_else(|| panic!("{threads:?}")).id
        }
        other => panic!("threads: {other:?}"),
    };
    // The first session is a process of its own: its thread's request
    // goes to it, not to the child last stopped (it runs: debugpy may
    // refuse a running thread's stack).
    let id = s.client.stack_trace(parent);
    match s.answer(id) {
        Ok(Response::StackTrace { thread_id, .. }) => assert_eq!(thread_id, parent),
        Err(_) => {}
        other => panic!("stackTrace: {other:?}"),
    }
    s.resume(thread);
    // The child's end is not the session's; the parent's is.
    assert_eq!(s.exited(), 0);
    s.terminated();
    let out = s.output(OutputCategory::Stdout);
    // Once: the parent's pipe, not the child's session beside it.
    assert!(out.contains("in child 36"), "{out}");
    assert_eq!(out.matches("in child").count(), 1, "{out}");
    assert!(out.contains("child exit 0"), "{out}");
}

#[test]
fn a_multiprocessing_worker_stops_in_a_session_of_its_own() {
    let (_dir, root) = fixture(&[("pool.py", POOL)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("pool.py");
    let start = python::launch(&file(&root, "pool.py"));
    let mut s = Session::start(
        &adapter,
        start,
        vec![(source.clone(), vec![at(WORKER_LINE)])],
    );
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    assert!(weep_dap::session_of(thread) >= 1, "a child's: {thread}");
    let (frame, name, path, line) = s.top_frame(thread);
    assert_eq!(name, "work");
    assert_eq!(
        (path.as_deref(), line),
        (Some(source.as_path()), WORKER_LINE)
    );
    assert_eq!(s.evaluate("n", frame, EvalContext::Watch), "5");
    s.resume(thread);
    assert_eq!(s.exited(), 0);
    s.terminated();
    let out = s.output(OutputCategory::Stdout);
    assert!(out.contains("in worker 25"), "{out}");
    assert_eq!(out.matches("in worker").count(), 1, "{out}");
    assert!(out.contains("worker exit 0"), "{out}");
}

#[test]
fn an_uncaught_exception_stops_with_its_information() {
    let (_dir, root) = fixture(&[("throws.py", THROWS)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("throws.py");
    let start = python::launch(&file(&root, "throws.py"));
    let mut s = Session::start(&adapter, start, Vec::new());
    // Queued into the configuration.
    let set = s
        .client
        .set_exception_breakpoints(&["uncaught".to_string()]);
    let filters = s.next("the filters", |e| match e {
        Event::ExceptionFilters(f) => Some(f.clone()),
        _ => None,
    });
    let ids: Vec<&str> = filters.iter().map(|f| f.filter.as_str()).collect();
    assert_eq!(
        ids,
        vec!["raised", "uncaught", "userUnhandled"],
        "{filters:?}"
    );
    assert!(filters.iter().all(|f| !f.label.is_empty()));
    let defaults: Vec<&str> = filters
        .iter()
        .filter(|f| f.default)
        .map(|f| f.filter.as_str())
        .collect();
    assert_eq!(defaults, vec!["uncaught"]);
    assert!(matches!(
        s.answer(set),
        Ok(Response::SetExceptionBreakpoints(_))
    ));

    // The caught one is passed; the uncaught one stops where it is raised.
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "exception");
    let (frame, _, path, line) = s.top_frame(thread);
    assert_eq!(
        (path.as_deref(), line),
        (Some(source.as_path()), RAISE_LINE)
    );
    assert_eq!(s.evaluate("n", frame, EvalContext::Watch), "2");
    let id = s.client.exception_info(thread);
    match s.answer(id) {
        Ok(Response::ExceptionInfo(info)) => {
            assert!(info.exception_id.contains("ValueError"), "{info:?}");
            assert!(
                info.description.as_deref().unwrap_or("").contains("boom 2"),
                "{info:?}"
            );
            assert_eq!(info.break_mode, "unhandled");
        }
        other => panic!("exceptionInfo: {other:?}"),
    }
    assert!(s.output(OutputCategory::Stdout).contains("caught boom 1"));
    s.resume(thread);
    assert_eq!(s.exited(), 1);
    s.terminated();
}

#[test]
fn a_program_in_a_terminal_is_started_by_the_client() {
    let (_dir, root) = fixture(&[("main.py", MAIN)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("main.py");
    let mut l = file(&root, "main.py");
    l.run_in_terminal = true;
    let start = python::launch(&l);
    let mut s = Session::start(&adapter, start, vec![(source.clone(), vec![at(ADD_LINE)])]);
    // debugpy's launcher, to be started where the user sees it.
    let request = s.next("runInTerminal", |e| match e {
        Event::RunInTerminal(r) => Some(r.clone()),
        _ => None,
    });
    assert_eq!(request.cwd, root);
    assert!(
        request.args.iter().any(|a| a.ends_with("main.py")),
        "{request:?}"
    );
    let mut cmd = std::process::Command::new(&request.args[0]);
    cmd.args(&request.args[1..])
        .current_dir(&request.cwd)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    for (k, v) in &request.env {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let terminal = Reaped(cmd.spawn().expect("the launcher starts"));
    s.client
        .answer_run_in_terminal(request.id, Ok(terminal.0.id()));
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let (frame, name, ..) = s.top_frame(thread);
    assert_eq!(name, "add");
    assert_eq!(s.evaluate("a * b", frame, EvalContext::Watch), "12");
    s.resume(thread);
    assert_eq!(s.exited(), 7);
    s.terminated();
}

/// A free port on 127.0.0.1 (taken and let go: another process may take
/// it meanwhile, which a test would show as a failure to listen).
fn free_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().port()
}

#[test]
fn a_debuggee_listening_for_its_client_is_attached_to_by_connect() {
    let (_dir, root) = fixture(&[("greet.py", GREET)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("greet.py");
    let port = free_port();
    let python = python::interpreter(&root).expect("an interpreter");
    let listening = std::process::Command::new(&python)
        .args(["-m", "debugpy", "--listen"])
        .arg(format!("127.0.0.1:{port}"))
        .args(["--wait-for-client", "greet.py"])
        .current_dir(&root)
        .envs(scratch_env(&root))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("python starts");
    let mut listening = Reaped(listening);
    let start = python::attach_connect("listening", "127.0.0.1", port, &root, true);
    assert!(start.is_attach());
    // The port opens once debugpy's adapter is up.
    let deadline = Instant::now() + TIMEOUT;
    let mut s = loop {
        let (tx, rx) = channel();
        match Client::start(
            &adapter,
            start.clone(),
            vec![(source.clone(), vec![at(GREET_LINE)])],
            move || {
                let _ = tx.send(());
            },
        ) {
            Ok(client) => {
                break Session {
                    client,
                    rx,
                    seen: Vec::new(),
                    queue: Default::default(),
                }
            }
            Err(e) => {
                assert!(Instant::now() < deadline, "{e}");
                assert!(e.contains("cannot connect"), "{e}");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    };
    // No adapter process of WEEP's.
    assert_eq!(s.client.adapter_pid(), 0);
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let (frame, name, path, line) = s.top_frame(thread);
    assert_eq!(name, "greet");
    assert_eq!(
        (path.as_deref(), line),
        (Some(source.as_path()), GREET_LINE)
    );
    assert_eq!(s.evaluate("name", frame, EvalContext::Watch), "'weep'");
    s.resume(thread);
    s.terminated();
    let status = wait_exit(&mut listening.0);
    assert_eq!(status, Some(0));
}

/// 2026-12-22: the attach of WEEP's own `weep.python-attach` row: a
/// debuggee started from another folder (as on another machine) listening,
/// attached to with no adapter process here (`link_only`), its files
/// mapped back to the workspace's (`pathMappings`): the breakpoint set in
/// the local copy stops the remote one and shows the local file.
#[test]
fn a_listening_debuggee_elsewhere_is_mapped_to_the_workspace() {
    let (_dir, root) = fixture(&[("local/greet.py", GREET), ("remote/greet.py", GREET)]);
    // The debuggee needs debugpy; the client needs none.
    if adapter(&root).is_none() {
        return;
    }
    let local = root.join("local");
    let remote = root.join("remote");
    let port = free_port();
    let python = python::interpreter(&root).expect("an interpreter");
    let listening = std::process::Command::new(&python)
        .args(["-m", "debugpy", "--listen"])
        .arg(format!("127.0.0.1:{port}"))
        .args(["--wait-for-client", "greet.py"])
        .current_dir(&remote)
        .envs(scratch_env(&root))
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("python starts");
    let mut listening = Reaped(listening);
    let start = python::with_path_mappings(
        python::attach_connect("mapped", "127.0.0.1", port, &root, true),
        &[python::PathMapping {
            local_root: local.clone(),
            remote_root: remote.display().to_string(),
        }],
    );
    let link = weep_dap::link_only_adapter(weep_dap::DEBUGPY, &start).expect("a link alone");
    assert!(link.program.as_os_str().is_empty());
    let source = local.join("greet.py");
    let deadline = Instant::now() + TIMEOUT;
    let mut s = loop {
        let (tx, rx) = channel();
        match Client::start(
            &link,
            start.clone(),
            vec![(source.clone(), vec![at(GREET_LINE)])],
            move || {
                let _ = tx.send(());
            },
        ) {
            Ok(client) => {
                break Session {
                    client,
                    rx,
                    seen: Vec::new(),
                    queue: Default::default(),
                }
            }
            Err(e) => {
                assert!(Instant::now() < deadline, "{e}");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    };
    assert_eq!(s.client.adapter_pid(), 0);
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let (frame, name, path, line) = s.top_frame(thread);
    assert_eq!(name, "greet");
    // The remote file shown as the local one.
    assert_eq!(
        (path.as_deref(), line),
        (Some(source.as_path()), GREET_LINE)
    );
    // The debuggee runs the remote copy.
    let cwd = s.evaluate("__import__('os').getcwd()", frame, EvalContext::Watch);
    assert!(cwd.ends_with("remote'"), "{cwd}");
    s.resume(thread);
    s.terminated();
    assert_eq!(wait_exit(&mut listening.0), Some(0));
}

/// debugpy installed into WEEP's own folder on the click, then debugging
/// a file under an interpreter that has none. It fetches debugpy from the
/// package index (PyPI), so it runs only with `WEEP_TEST_DEBUGPY_INSTALL=1`
/// and an interpreter without debugpy (`nix-shell -p python3 uv`);
/// otherwise it skips. uv's and pip's caches go to the scratch home.
#[test]
fn debugpy_installed_into_weeps_folder_debugs() {
    if std::env::var_os("WEEP_TEST_DEBUGPY_INSTALL").is_none() {
        eprintln!("skipped: set WEEP_TEST_DEBUGPY_INSTALL=1 to fetch debugpy from PyPI");
        return;
    }
    let (_dir, root) = fixture(&[("greet.py", GREET)]);
    let python = python::interpreter(&root).expect("an interpreter");
    if python::has_debugpy(&python) {
        eprintln!(
            "skipped: {} has debugpy (nix-shell -p python3 uv)",
            python.display()
        );
        return;
    }
    let own = root.join(".own");
    assert!(python::adapter(&root, Some(&own)).is_err());
    let install = weep_dap::install::package_install(weep_dap::DEBUGPY, &root, &own)
        .expect("uv or pip to install with");
    assert!(
        install.display().ends_with(" debugpy"),
        "{}",
        install.display()
    );
    assert_eq!(install.folder, own.join(python::OWN_FOLDER));
    // The scratch home's caches for the manager.
    let home = root.join(".home");
    std::env::set_var("UV_CACHE_DIR", home.join("uv-cache"));
    std::env::set_var("PIP_CACHE_DIR", home.join("pip-cache"));
    install.run().expect("debugpy installs");
    // Installed: never offered again (nothing is updated).
    assert!(weep_dap::install::package_install(weep_dap::DEBUGPY, &root, &own).is_none());
    let adapter = python::adapter(&root, Some(&own)).expect("debugpy in WEEP's folder");
    assert_eq!(adapter.program, python);
    let source = root.join("greet.py");
    let start = python::launch(&file(&root, "greet.py"));
    let mut s = Session::start(
        &adapter,
        start,
        vec![(source.clone(), vec![at(GREET_LINE)])],
    );
    let (reason, thread, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let (_, name, path, _) = s.top_frame(thread);
    assert_eq!(
        (name.as_str(), path.as_deref()),
        ("greet", Some(source.as_path()))
    );
    s.resume(thread);
    s.terminated();
}

/// Whether `python`'s debugpy can attach by process id here: it goes
/// through gdb, on macOS through lldb (Xcode's `/usr/bin/lldb`), on Windows by
/// itself.
///
/// On macOS debugpy 1.8.23 cannot, whatever the client: its
/// `lldb_prepare.py` runs `DoAttach` with the program's other threads held
/// (`run_others=False`), where pydevd waits for a thread it starts, and LLDB
/// gives up after 10 s (seen 2026-12-22 with CPython 3.12, 3.13 and 3.14).
/// With `run_others=True` in that file the program is attached to and
/// stops. A debugpy without that word is tried.
fn can_inject(python: &Path) -> bool {
    let debugger = match std::env::consts::OS {
        "windows" => return true,
        "macos" => "lldb",
        _ => "gdb",
    };
    if weep_dap::find_on_path(debugger).is_none() {
        eprintln!("skipped: debugpy attaches to a process through {debugger}, and none is on PATH");
        return false;
    }
    let script = "debugpy/_vendored/pydevd/pydevd_attach_to_process/linux_and_mac/lldb_prepare.py";
    let holds_threads = |folder: PathBuf| {
        std::fs::read_to_string(folder.join(script)).is_ok_and(|s| s.contains("run_others=False"))
    };
    if cfg!(target_os = "macos") && python::site_packages(python).into_iter().any(holds_threads) {
        eprintln!(
            "skipped: this debugpy cannot attach by process id on macOS (its lldb script holds the \
             thread it waits for)"
        );
        return false;
    }
    true
}

/// What debugpy prints where the system refuses it the process.
fn refused(said: &str) -> Option<String> {
    (said.contains("ptrace") || said.contains("Operation not permitted")).then(|| said.to_string())
}

/// The child's exit code, once it ended (within the timeout).
fn wait_exit(child: &mut std::process::Child) -> Option<i32> {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return status.code();
        }
        assert!(Instant::now() < deadline, "the process did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The joined tree (2026-12-22): the window closes on a session attached
/// by process id: the common close path's `disconnect` (no
/// `terminateDebuggee`) detaches debugpy, and the process runs on.
#[test]
fn closing_an_attached_session_leaves_the_process_running() {
    let (_dir, root) = fixture(&[("tick.py", TICK)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("tick.py");
    let python = python::interpreter(&root).expect("an interpreter");
    if !can_inject(&python) {
        return;
    }
    let ticking = std::process::Command::new(&python)
        .args(["tick.py", "tick.pid"])
        .current_dir(&root)
        .envs(scratch_env(&root))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("python starts");
    let mut ticking = Reaped(ticking);
    let pid = pid_in(&root.join("tick.pid"), None);
    let start = weep_dap::attach_to(weep_dap::DEBUGPY, "python3", pid, &root).expect("its own");
    let mut s = Session::start(&adapter, start, vec![(source.clone(), vec![at(TICK_LINE)])]);
    let found = s.next("a stop or a refusal", |e| match e {
        Event::Stopped { .. } => Some(Ok(())),
        Event::Error(text) | Event::Output { text, .. } => refused(text).map(Err),
        _ => None,
    });
    if let Err(why) = found {
        eprintln!("skipped: this machine does not let the debugger trace the process: {why}");
        return;
    }
    let (reason, _, _) = s.stopped_again();
    assert_eq!(reason, "breakpoint");
    s.client.kill();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(
        ticking.0.try_wait().unwrap().is_none(),
        "the attached process died after the close"
    );
    assert!(alive(pid));
}

#[test]
fn a_running_process_is_attached_to_by_its_id() {
    let (_dir, root) = fixture(&[("tick.py", TICK)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let source = root.join("tick.py");
    let python = python::interpreter(&root).expect("an interpreter");
    if !can_inject(&python) {
        return;
    }
    let ticking = std::process::Command::new(&python)
        .args(["tick.py", "tick.pid"])
        .current_dir(&root)
        .envs(scratch_env(&root))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("python starts");
    let _ticking = Reaped(ticking);
    let pid = pid_in(&root.join("tick.pid"), None);
    let start = weep_dap::attach_to(weep_dap::DEBUGPY, "python3", pid, &root).expect("its own");
    let mut s = Session::start(&adapter, start, vec![(source.clone(), vec![at(TICK_LINE)])]);
    let found = s.next("a stop or a refusal", |e| match e {
        Event::Stopped { .. } => Some(Ok(())),
        Event::Error(text) | Event::Output { text, .. } => refused(text).map(Err),
        _ => None,
    });
    if let Err(why) = found {
        eprintln!("skipped: this machine does not let the debugger trace the process: {why}");
        return;
    }
    let (reason, thread, _) = s.stopped_again();
    assert_eq!(reason, "breakpoint");
    let (frame, name, path, line) = s.top_frame(thread);
    assert_eq!(name, "tick");
    assert_eq!((path.as_deref(), line), (Some(source.as_path()), TICK_LINE));
    let n: i64 = s
        .evaluate("n", frame, EvalContext::Watch)
        .parse()
        .expect("a number");
    assert!(n >= 0);
    // A stop of an attach detaches and leaves the process running.
    s.client.stop();
    s.terminated();
    std::thread::sleep(Duration::from_millis(300));
    assert!(alive(pid), "the process goes on after the detach");
}

/// Windows names a file in any case: a workspace opened in another case
/// than the disk's (`c:\users\...`) still stops at its breakpoints, in the
/// launched file and in a child's; the frames give the file in the disk's
/// own case (the app's debugger takes it back to the workspace's spelling
/// through the canonical path, `debugger.rs`' `respell`).
#[cfg(windows)]
#[test]
fn a_workspace_in_another_case_stops_and_its_frames_are_in_the_disks_case() {
    let (_dir, real) = fixture(&[
        ("parent.py", PARENT),
        ("child.py", CHILD),
        ("main.py", MAIN),
    ]);
    let root = PathBuf::from(real.display().to_string().to_lowercase());
    assert_ne!(root, real);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    for (program, name, line) in [
        ("main.py", "main.py", CALL_LINE),
        ("parent.py", "child.py", CHILD_LINE),
    ] {
        let source = root.join(name);
        let start = python::launch(&file(&root, program));
        let mut s = Session::start(&adapter, start, vec![(source.clone(), vec![at(line)])]);
        let (reason, thread, _) = s.stopped();
        assert_eq!(reason, "breakpoint", "{program}");
        let (_, _, path, at_line) = s.top_frame(thread);
        assert_eq!(
            (path.as_deref(), at_line),
            (Some(real.join(name).as_path()), line),
            "{program}"
        );
        s.client.kill();
    }
}

#[test]
fn stopping_leaves_no_process_behind() {
    let (_dir, root) = fixture(&[("forever.py", FOREVER)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let start = python::launch(&file(&root, "forever.py"));
    let mut s = Session::start(&adapter, start, Vec::new());
    let parent = pid_in(&root.join("parent.pid"), Some(&mut s));
    let child = pid_in(&root.join("child.pid"), Some(&mut s));
    // The child's session.
    s.next("the child's session", |e| {
        matches!(e, Event::ThreadStarted(t) if weep_dap::session_of(*t) >= 1).then_some(())
    });
    let adapter_pid = s.client.adapter_pid();
    assert!(alive(parent) && alive(child) && alive(adapter_pid));
    s.client.stop();
    s.terminated();
    // The adapter ends once it answered the `disconnect` that follows.
    let deadline = Instant::now() + TIMEOUT;
    while !s.client.is_over() {
        assert!(Instant::now() < deadline, "the adapter did not end");
        s.pump(Duration::from_millis(50));
    }
    wait_gone(&[parent, child, adapter_pid], "after stop");
}

#[test]
fn dropping_the_client_ends_the_adapter_and_the_debuggees() {
    let (_dir, root) = fixture(&[("forever.py", FOREVER)]);
    let Some(adapter) = adapter(&root) else {
        return;
    };
    let start = python::launch(&file(&root, "forever.py"));
    let mut s = Session::start(&adapter, start, Vec::new());
    let parent = pid_in(&root.join("parent.pid"), Some(&mut s));
    let child = pid_in(&root.join("child.pid"), Some(&mut s));
    let adapter_pid = s.client.adapter_pid();
    drop(s);
    wait_gone(&[parent, child, adapter_pid], "after the drop");
}
