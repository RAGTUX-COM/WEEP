use super::*;
use crate::frame::{Event, Status};
use crate::session::Session;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// A real `python3` on `PATH`, else the test says so and skips.
fn python() -> Option<PathBuf> {
    // A shim (pyenv's) or the Windows Store's stub is no interpreter.
    let path = std::env::var_os("PATH");
    let found = std::env::split_paths(path.as_deref().unwrap_or_default())
        .flat_map(|dir| {
            ["python3", "python"]
                .map(|n| weep_toolchain::find_on(n, Some(dir.as_os_str())))
                .into_iter()
                .flatten()
        })
        .find(|p| !weep_toolchain::python::is_shim(p));
    if found.is_none() {
        eprintln!("skipped: no python3 on PATH");
    }
    found
}

// ---- the framing, against the interpreter's own rule --------------------------------

/// Entries as typed, line by line: `codeop.compile_command` says whether
/// each needs more (`None`), is whole, or is an error; the console must
/// agree but where it keeps reading on purpose (listed apart below).
const ENTRIES: &[&str] = &[
    "1 + 1",
    "x = 3",
    "print('a')",
    "",
    "   ",
    "# a comment",
    "if x:",
    "if x:\n    y = 1",
    "if x:\n    y = 1\n",
    "if x: y = 1",
    "for i in range(3):\n    print(i)\n",
    "def f(a,",
    "def f(a,\n      b):",
    "def f(a,\n      b):\n    return a + b\n",
    "foo(1,",
    "foo(1,\n    2)",
    "[1, 2,\n 3]",
    "{'a':",
    "{'a':\n 1}",
    "s = '''one",
    "s = '''one\ntwo'''",
    "s = \"\"\"a \\\"\"\" b",
    "x = 1 + \\",
    "x = 1 + \\\n    2",
    "@decorator",
    "@decorator\ndef g():\n    pass\n",
    "class A:\n    def m(self):\n        return 1\n",
    "try:\n    1/0\nexcept ZeroDivisionError:\n    pass\n",
    "with open('f') as f:",
    "while True:\n    break\n",
    "x = (1,  # comment (\n 2)",
    "s = 'it''s'",
    "s = '#not a comment' + (",
    "lambda: 1",
    "d[1:]",
    "x: int = 3",
    ")",
    "foo(]",
    "match x:\n    case 1:\n        pass\n",
    "async def h():\n    await x\n",
    "f'{x}'",
    "f'{x:>10}' + (",
    "'abc\\\ndef'",
];

/// Where the console goes on reading and the interpreter would stop: a
/// block whose next line is not indented. The interpreter calls it an
/// error; the console runs the whole entry as a module, where it is valid
/// (estimate: kinder than the interpreter, as a pasted block is).
const KEEPS_READING: &[&str] = &[
    "if x:\n    y = 1\nz = 2",
    "@decorator\ndef g(): pass\nz = 1",
];

#[test]
fn the_framing_agrees_with_the_interpreters_rule() {
    let Some(python) = python() else { return };
    let script = r#"
import codeop, json, sys, warnings
warnings.simplefilter("ignore")
out = []
for entry in json.load(sys.stdin):
    try:
        r = codeop.compile_command(entry, "<console>", "single")
        out.append("more" if r is None else "whole")
    except (SyntaxError, ValueError, OverflowError):
        out.append("error")
print(json.dumps(out))
"#;
    let entries: Vec<String> = ENTRIES.iter().map(|e| e.to_string()).collect();
    let json = format!(
        "[{}]",
        entries
            .iter()
            .map(|e| format!("{e:?}"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let output = run_python(&python, &["-I", "-c", script], &json);
    let verdicts: Vec<String> = output
        .trim()
        .trim_matches(['[', ']'])
        .split(',')
        .map(|s| s.trim().trim_matches('"').to_string())
        .collect();
    assert_eq!(verdicts.len(), ENTRIES.len(), "{output}");
    let mut wrong = Vec::new();
    for (entry, verdict) in ENTRIES.iter().zip(&verdicts) {
        let ours = needs_more(entry);
        let theirs = verdict == "more";
        if ours != theirs {
            wrong.push(format!("{entry:?}: console {ours}, codeop {verdict}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The two kept apart: the interpreter refuses, the console reads on.
    for entry in KEEPS_READING {
        assert!(needs_more(entry), "{entry:?}");
    }
}

fn run_python(python: &Path, args: &[&str], stdin: &str) -> String {
    use std::io::Write;
    let mut child = std::process::Command::new(python)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("python starts");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn needs_more_by_hand() {
    assert!(!needs_more("1 + 1"));
    assert!(needs_more("def f():"));
    assert!(needs_more("def f():\n    return 1"));
    assert!(!needs_more("def f():\n    return 1\n"));
    assert!(!needs_more("def f():\n    return 1\n   "));
    assert!(needs_more("x = [\n"));
    assert!(needs_more("s = '''\n"));
    assert!(!needs_more("s = '''x'''"));
    assert!(!needs_more("x = 1  # ends in a colon:"));
    assert!(!needs_more("s = 'a:'"));
}

#[test]
fn the_next_line_is_indented_after_a_head() {
    assert_eq!(next_indent("if x:"), "    ");
    assert_eq!(next_indent("if x:\n    y = 1"), "    ");
    assert_eq!(next_indent("def f():\n    for i in x:"), "        ");
    assert_eq!(next_indent("x = foo(1,"), "");
    assert_eq!(
        next_indent("def f():\n    x = foo(1,\n            2,"),
        "    "
    );
    assert_eq!(next_indent("def f(a,\n      b):"), "    ");
    assert_eq!(next_indent(""), "");
}

// ---- sending from a file --------------------------------------------------------------

const FILE: &str = r#"import os

def add(a, b):
    # sum
    total = (a +
             b)

    return total

@decorator
@other(1)
class A:
    x = 1

if x:
    pass
elif y:
    pass
else:
    pass
print(add(1, 2))
s = '''a
b'''
"#;

#[test]
fn the_statement_at_a_line() {
    let at = |line| statement_at(FILE, line);
    assert_eq!(at(0), Some(0..1));
    assert_eq!(at(1), None, "a blank line");
    // A definition from its head: the body, a blank line inside it.
    assert_eq!(at(2), Some(2..8));
    // A line of the body: its own statement, brackets and all.
    assert_eq!(at(4), Some(4..6));
    assert_eq!(at(5), Some(4..6));
    assert_eq!(at(3), None, "a comment");
    // A decorator: down to its class; the class from its head: its
    // decorators too.
    assert_eq!(at(9), Some(9..13));
    assert_eq!(at(11), Some(9..13));
    // `if` with its `elif` and `else`.
    assert_eq!(at(14), Some(14..20));
    assert_eq!(at(20), Some(20..21));
    assert_eq!(at(22), Some(21..23));
    assert_eq!(at(99), None);
}

#[test]
fn a_selection_loses_its_common_indent() {
    assert_eq!(
        dedent("    x = 1\n\n    if x:\n        y = 2"),
        "x = 1\n\nif x:\n    y = 2"
    );
    assert_eq!(dedent("x = 1\n  y"), "x = 1\n  y");
    assert_eq!(dedent("\tx\n\ty"), "x\ny");
}

// ---- the session, on the real interpreter -------------------------------------------

struct Probe {
    session: Session,
    woke: Receiver<()>,
    seen: Vec<Event>,
}

impl Probe {
    fn start(python: &Path, root: &Path, env: Vec<(String, String)>) -> Probe {
        let (tx, woke) = channel();
        let mut s = spec(root, env);
        s.program = python.to_path_buf();
        let session = Session::start(&s, move || {
            let _ = tx.send(());
        })
        .expect("the console starts");
        let mut p = Probe {
            session,
            woke,
            seen: Vec::new(),
        };
        p.until(|e| matches!(e, Event::Ready(_)));
        p
    }

    /// Events until one matches, all kept; panics after 20 s.
    fn until(&mut self, done: impl Fn(&Event) -> bool) -> Vec<Event> {
        let deadline = Instant::now() + Duration::from_secs(20);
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

    /// Runs `source` and gives its output, its error output and its end.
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
fn a_console_runs_entries_in_one_namespace() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    assert!(
        matches!(&p.seen[0], Event::Ready(v) if v.starts_with("Python 3")),
        "{:?}",
        p.seen
    );
    assert_eq!(p.run("1 + 1"), ("2\n".into(), String::new(), Status::Ok));
    assert_eq!(p.run("x = 40"), (String::new(), String::new(), Status::Ok));
    assert_eq!(p.run("x + 2").0, "42\n");
    assert_eq!(p.run("_ * 2").0, "84\n", "`_` is the last value");
    // A block, as the console frames it, then a call.
    let def = "def add(a, b):\n    return a + b\n";
    assert!(!needs_more(def));
    assert_eq!(p.run(def).2, Status::Ok);
    assert_eq!(p.run("add(2, 3)").0, "5\n");
    // A selection of several statements: the last expression's value shown.
    assert_eq!(p.run("a = 1\nb = 2\na + b").0, "3\n");
    assert_eq!(p.run("print('x')\nNone").0, "x\n");
    // `__name__` is `__main__`, nothing of the driver's is in sight, and
    // the arguments are the interactive interpreter's.
    assert_eq!(
        p.run("print(__name__, '_weep_console' in globals(), sys.argv if 'sys' in dir() else 'no sys')")
            .0,
        "__main__ False no sys\n"
    );
    // The working folder is the workspace's root, which imports resolve
    // from.
    std::fs::write(root.path().join("helper.py"), "VALUE = 7\n").unwrap();
    // Resolved on both sides: a temporary folder's path may hold a link, or
    // on Windows a short name (`RUNNER~1`), which the canonical form has not.
    let cwd = p.run("import os; os.path.realpath(os.getcwd())").0;
    // Python's folder on Windows is without the `\\?\` of the canonical
    // form.
    let real = root.path().canonicalize().unwrap().display().to_string();
    let real = real.strip_prefix(r"\\?\").unwrap_or(&real).to_string();
    let want = format!("{real:?}\n").replace('"', "'");
    assert_eq!(cwd, want);
    assert_eq!(p.run("import helper; helper.VALUE").0, "7\n");
    // Unicode both ways.
    assert_eq!(
        p.run("print('caf\u{e9} \u{1f972}')").0,
        "caf\u{e9} \u{1f972}\n"
    );
    // Bytes written to the descriptor itself, and by a child process.
    let (out, _, _) = p.run("import os; n = os.write(1, b'raw\\n')");
    assert_eq!(out, "raw\n");
    let (out, _, _) =
        p.run("import subprocess, sys; r = subprocess.run([sys.executable, '-c', 'print(5)'])");
    // A child writes its own line ends (Windows' `\r\n`; the transcript
    // drops the `\r`).
    assert_eq!(out.replace("\r\n", "\n"), "5\n");
}

#[test]
fn errors_go_to_the_error_stream_and_the_console_lives_on() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    let (out, err, status) = p.run("1 / 0");
    assert_eq!((out.as_str(), status), ("", Status::Error));
    assert!(err.contains("ZeroDivisionError"), "{err}");
    assert!(
        !err.contains("weep_console") && !err.contains("<string>"),
        "the driver's frames are not shown: {err}"
    );
    let (_, err, status) = p.run("def broken(:\n    pass\n");
    assert_eq!(status, Status::Error);
    assert!(err.contains("SyntaxError"), "{err}");
    // The statements before an error ran; the value after it is not shown.
    let (out, _, status) = p.run("y = 5\nraise ValueError('no')\ny");
    assert_eq!((out.as_str(), status), ("", Status::Error));
    assert_eq!(p.run("y").0, "5\n");
}

#[test]
fn input_asks_the_console_for_a_line() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    p.session
        .execute("name = input('Name? ')\nline = sys_line = __import__('sys').stdin.readline()")
        .unwrap();
    let got = p.until(|e| matches!(e, Event::Input(_)));
    assert_eq!(got.last(), Some(&Event::Input("Name? ".into())));
    p.session.answer("Ada").unwrap();
    let got = p.until(|e| matches!(e, Event::Input(_)));
    assert_eq!(got.last(), Some(&Event::Input(String::new())));
    p.session.answer("second").unwrap();
    p.until(|e| matches!(e, Event::Done(_)));
    assert_eq!(p.run("name, line").0, "('Ada', 'second\\n')\n");
}

/// On Unix through the process group's SIGINT; on Windows through the
/// driver's Ctrl+C event on its own console.
#[test]
fn ctrl_c_interrupts_the_running_code_and_what_it_started() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    // Idle: a stray Ctrl+C reaches nothing.
    p.session.interrupt().unwrap();
    assert_eq!(p.run("2 + 2").0, "4\n");
    p.session
        .execute("import time\nprint('start')\nwhile True:\n    time.sleep(0.05)\n")
        .unwrap();
    p.until(|e| matches!(e, Event::Output { text, .. } if text.contains("start")));
    p.session.interrupt().unwrap();
    let events = p.until(|e| matches!(e, Event::Done(_)));
    let (_, err, status) = split(&events);
    assert_eq!(status, Status::Interrupted);
    assert!(err.contains("KeyboardInterrupt"), "{err}");
    // A child process in the same group ends too.
    p.session
        .execute(
            "import subprocess, sys\nprint('go')\n\
             subprocess.run([sys.executable, '-c', 'import time; time.sleep(30)'])",
        )
        .unwrap();
    p.until(|e| matches!(e, Event::Output { text, .. } if text.contains("go")));
    std::thread::sleep(Duration::from_millis(300));
    let t = Instant::now();
    p.session.interrupt().unwrap();
    let events = p.until(|e| matches!(e, Event::Done(_)));
    assert_eq!(split(&events).2, Status::Interrupted);
    assert!(t.elapsed() < Duration::from_secs(10));
    assert_eq!(p.run("'alive'").0, "'alive'\n");
}

/// A WEEP started with Ctrl+C off, which Windows hands on to every process
/// below it, starts a console that Ctrl+C reaches all the same.
#[cfg(windows)]
#[test]
fn ctrl_c_reaches_a_console_whatever_weep_inherited() {
    extern "system" {
        fn SetConsoleCtrlHandler(handler: *const std::ffi::c_void, add: i32) -> i32;
    }
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    // SAFETY: no handler is given; the process' own flag is set, then put
    // back to its default once the console has it.
    unsafe { SetConsoleCtrlHandler(std::ptr::null(), 1) };
    let mut p = Probe::start(&python, root.path(), Vec::new());
    unsafe { SetConsoleCtrlHandler(std::ptr::null(), 0) };
    p.session
        .execute("import time\nprint('start')\nwhile True:\n    time.sleep(0.05)\n")
        .unwrap();
    p.until(|e| matches!(e, Event::Output { text, .. } if text.contains("start")));
    p.session.interrupt().unwrap();
    let events = p.until(|e| matches!(e, Event::Done(_)));
    assert_eq!(split(&events).2, Status::Interrupted);
}

#[test]
fn exit_ends_the_process_with_its_code() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    p.session.execute("exit(3)").unwrap();
    let events = p.until(|e| matches!(e, Event::Exited(_)));
    assert_eq!(events.last(), Some(&Event::Exited(Some(3))));
    assert!(p.session.execute("1").is_err() || p.session.poll().is_empty());
}

#[test]
fn a_kill_ends_a_busy_console() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    p.session.execute("while True: pass").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    p.session.kill();
    let events = p.until(|e| matches!(e, Event::Exited(_)));
    assert!(matches!(events.last(), Some(Event::Exited(c)) if *c != Some(0)));
}

/// A kill (a restart, the tab closed) ends what the code started too: the
/// job on Windows.
#[cfg(windows)]
#[test]
fn a_kill_ends_what_the_code_started() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    let (out, _, _) = p.run(
        "import subprocess, sys\n\
         c = subprocess.Popen([sys.executable, '-c', 'import time; time.sleep(60)'])\nc.pid",
    );
    let pid: u32 = out.trim().parse().expect("a pid");
    assert!(weep_toolchain::job::alive(pid));
    p.session.kill();
    p.until(|e| matches!(e, Event::Exited(_)));
    let deadline = Instant::now() + Duration::from_secs(5);
    while weep_toolchain::job::alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!weep_toolchain::job::alive(pid), "the child is gone");
}

#[test]
fn the_environment_given_reaches_the_interpreter() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let extra = tempfile::tempdir().unwrap();
    std::fs::write(extra.path().join("far_away.py"), "WHERE = 'extra'\n").unwrap();
    let env = vec![("PYTHONPATH".into(), extra.path().display().to_string())];
    let mut p = Probe::start(&python, root.path(), env);
    assert_eq!(p.run("import far_away; far_away.WHERE").0, "'extra'\n");
    // A large entry arrives whole.
    let big = format!("s = '{}'\nlen(s)", "x".repeat(300_000));
    assert_eq!(p.run(&big).0, "300000\n");
}

#[test]
fn a_missing_interpreter_is_said() {
    let root = tempfile::tempdir().unwrap();
    let mut s = spec(root.path(), Vec::new());
    s.program = root.path().join("no-such-python");
    let err = Session::start(&s, || {}).err().expect("refused");
    assert!(err.contains("could not start"), "{err}");
}

/// 2026-12-24: completion from the live namespace, through the driver:
/// a name defined by an entry, a module's attributes, an object's
/// methods, a keyword and a builtin without rlcompleter's `(` and space,
/// private names only once asked for; asked while the code waits for a
/// line too; and the console runs on after it.
#[test]
fn the_driver_completes_from_the_live_namespace() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    let ask = |p: &mut Probe, text: &str| -> (String, Vec<String>) {
        p.session.complete(text).unwrap();
        let got = p.until(|e| matches!(e, Event::Completions { .. }));
        match got.last() {
            Some(Event::Completions { word, items }) => (word.clone(), items.clone()),
            other => panic!("{other:?}"),
        }
    };
    // Nothing of that name yet.
    assert_eq!(ask(&mut p, "x = weep_va"), ("weep_va".into(), Vec::new()));
    p.run("import os\nweep_value = 41\nweep_vault = {}\nclass Thing:\n    def greet(self): pass\n    _hidden = 1\nthing = Thing()");
    assert_eq!(
        ask(&mut p, "x = weep_va"),
        (
            "weep_va".into(),
            vec!["weep_value".into(), "weep_vault".into()]
        )
    );
    let (word, items) = ask(&mut p, "print(os.pa");
    assert_eq!(word, "os.pa");
    assert!(
        items.contains(&"os.path".to_string()) && items.contains(&"os.pardir".to_string()),
        "{items:?}"
    );
    assert!(items.iter().all(|i| i.starts_with("os.pa")), "{items:?}");
    // An object's own: the method without its bracket, no private name.
    let (_, items) = ask(&mut p, "thing.");
    assert!(items.contains(&"thing.greet".to_string()), "{items:?}");
    assert!(!items.iter().any(|i| i.contains("._")), "{items:?}");
    let (_, items) = ask(&mut p, "thing._h");
    assert_eq!(items, ["thing._hidden"]);
    // A builtin and a keyword, the names alone.
    let (_, items) = ask(&mut p, "prin");
    assert_eq!(items, ["print"]);
    let (_, items) = ask(&mut p, "    retu");
    assert_eq!(items, ["return"]);
    // No word, a number, a name nothing has: nothing, and no error.
    for text in ["x = ", "12", "no_such_name.at", "(1).real."] {
        let (_, items) = ask(&mut p, text);
        assert!(items.is_empty(), "{text}: {items:?}");
    }
    // An attribute whose lookup raises says nothing and breaks nothing.
    p.run("class Bad:\n    def __dir__(self): raise RuntimeError('no')\nbad = Bad()");
    let (_, _) = ask(&mut p, "bad.x");
    // While the code waits for a line.
    p.session.execute("answer = input('? ')").unwrap();
    p.until(|e| matches!(e, Event::Input(_)));
    let (_, items) = ask(&mut p, "weep_val");
    assert_eq!(items, ["weep_value"]);
    p.session.answer("yes").unwrap();
    p.until(|e| matches!(e, Event::Done(_)));
    let (out, err, status) = p.run("answer, weep_value + 1");
    assert_eq!(
        (out.as_str(), err.as_str(), status),
        ("('yes', 42)\n", "", Status::Ok)
    );
}

/// Completion runs none of the user's code but a `__dir__`: a property, a
/// descriptor of theirs and `__getattr__` are not evaluated, and what they
/// would give is not completed.
#[test]
fn completion_evaluates_no_property() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    p.run(
        "import functools, time\nran = []\nclass Slow:\n    __slots__ = ('slot', '__dict__')\n    \
         @property\n    def value(self): ran.append('value'); time.sleep(600)\n    \
         @functools.cached_property\n    def kept(self): ran.append('kept'); time.sleep(600)\n    \
         def __getattr__(self, name): ran.append(name); raise AttributeError(name)\n    \
         @classmethod\n    def make(cls): pass\nslow = Slow()\nslow.slot = 'text'\nslow.plain = [1]",
    );
    let ask = |p: &mut Probe, text: &str| -> Vec<String> {
        p.session.complete(text).unwrap();
        match p.until(|e| matches!(e, Event::Completions { .. })).pop() {
            Some(Event::Completions { items, .. }) => items,
            other => panic!("{other:?}"),
        }
    };
    // Their names are there; their values' are not.
    assert_eq!(ask(&mut p, "slow.va"), ["slow.value"]);
    assert_eq!(ask(&mut p, "slow.ke"), ["slow.kept"]);
    for text in ["slow.value.", "slow.kept.x", "slow.nothing.x"] {
        assert!(ask(&mut p, text).is_empty(), "{text}");
    }
    // An attribute, a slot, a method and a classmethod are read.
    assert_eq!(ask(&mut p, "slow.plain.app"), ["slow.plain.append"]);
    assert_eq!(ask(&mut p, "slow.slot.upp"), ["slow.slot.upper"]);
    assert_eq!(ask(&mut p, "Slow.make.__nam"), ["Slow.make.__name__"]);
    assert_eq!(p.run("ran").0, "[]\n");
}

/// Ctrl+C ends a completion that hangs in the user's code, with no names,
/// and the namespace stays; idle it reaches nothing, as before.
#[cfg(unix)]
#[test]
fn an_interrupt_ends_a_completion() {
    let Some(python) = python() else { return };
    let root = tempfile::tempdir().unwrap();
    let mut p = Probe::start(&python, root.path(), Vec::new());
    p.run(
        "import time\nkept = 41\nclass Hung:\n    def __dir__(self):\n        \
         print('in'); time.sleep(600)\nhung = Hung()",
    );
    p.session.complete("hung.x").unwrap();
    p.until(|e| matches!(e, Event::Output { text, .. } if text.contains("in")));
    p.session.interrupt().unwrap();
    let events = p.until(|e| matches!(e, Event::Completions { .. }));
    assert!(
        matches!(events.last(), Some(Event::Completions { word, items })
            if word == "hung.x" && items.is_empty()),
        "{events:?}"
    );
    p.session.interrupt().unwrap();
    assert_eq!(p.run("kept + 1").0, "42\n");
}

/// One pass over the file, not one a line: a file of comments, one whole
/// bracket and a long run of decorators, which each line read again
/// before.
#[test]
fn the_next_statement_of_a_big_file_is_found_in_one_pass() {
    let n = 40_000;
    let comments = format!("x = 1\n{}y = 2\n", "# a line of a comment\n".repeat(n));
    let bracket = format!("x = [\n{}]\ny = 2\n", "    1,\n".repeat(n));
    let decorated = format!("{}def f(): pass\ny = 2\n", "@d\n".repeat(n));
    let started = Instant::now();
    let next = |text: &str| crate::next_statement(text, 1, statement_starts);
    assert_eq!(next(&comments), Some(n + 1));
    assert_eq!(next(&bracket), Some(n + 2));
    assert_eq!(next(&decorated), Some(n + 1));
    let took = started.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
}

/// 2026-12-24: where the caret goes after a statement was sent.
#[test]
fn the_next_statement_after_one_sent() {
    let text = "import os\n\n# a comment\ndef f(a,\n      b):\n    return a\n\n\nx = f(1,\n      2)\ny = 3\n";
    let next = |from: usize| crate::next_statement(text, from, statement_starts);
    // After `import os` (line 0): past the blank line and the comment.
    assert_eq!(statement_at(text, 0), Some(0..1));
    assert_eq!(next(1), Some(3));
    // After the definition (3..6): the call over two lines.
    assert_eq!(statement_at(text, 3), Some(3..6));
    assert_eq!(next(6), Some(8));
    assert_eq!(statement_at(text, 8), Some(8..10));
    assert_eq!(next(10), Some(10));
    // After the last: nowhere.
    assert_eq!(next(11), None);
    // A line inside a statement that started before `from` is not its start.
    assert_eq!(next(9), Some(10));
}
