//! The client against the real Delve (the Go pack, rung 4): a Go module
//! written into a temporary folder, launched (a package, its tests, a
//! built program), attached to (by process id, and through a headless
//! Delve with its paths substituted) and driven. Each test skips itself
//! (saying why) without `dlv` and `go` on `PATH` (`nix-shell -p delve`; Go
//! 1.26 here). Run it with a scratch `HOME` and `XDG_CONFIG_HOME`: Delve
//! writes its `dlv/config.yml` under the latter as it starts, and Go's
//! telemetry its local counters.
//!
//! Nothing here touches the network: the module requires nothing, and the
//! builds run with `GOPROXY=off`, `GOFLAGS` empty and their caches under
//! cargo's scratch folder for tests (`CARGO_TARGET_TMPDIR`), shared by the
//! tests so the standard library is built with Delve's flags once. Every
//! test ends what it started: the client's drop kills `dlv dap` with its
//! process group; what a test starts itself is a [`Reaped`].

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use weep_dap::go::{self, Launch, Mode, Substitute};
use weep_dap::{
    AdapterCommand, Client, EvalContext, Event, FunctionBreakpoint, OutputCategory, RequestId,
    Response, SourceBreakpoint, Start, Variable,
};

/// A build with Delve's flags of the standard library takes a while the
/// first time (estimate: under a minute on a cold cache).
const TIMEOUT: Duration = Duration::from_secs(180);

const MAIN: &str = r#"package main

import (
	"fmt"
	"os"
	"strings"
	"sync"
	"time"
)

type Point struct {
	X, Y int
}

func square(n int) int {
	return n * n // MARK:square
}

func sum(xs []int) int {
	total := 0
	for _, x := range xs {
		total += x // MARK:loop
	}
	return total
}

func tick(n int) int {
	return n + 1 // MARK:tick
}

func work(id int, out chan<- int) {
	for i := 0; ; i++ {
		v := id*1000 + i // MARK:work
		out <- v
	}
}

func main() {
	exe, _ := os.Executable()
	fmt.Println("exe", exe)
	switch os.Getenv("WEEP_MODE") {
	case "tick":
		allowTracing()
		os.WriteFile(os.Args[1], []byte(fmt.Sprint(os.Getpid())), 0o644)
		n := 0
		for {
			n = tick(n)
			time.Sleep(20 * time.Millisecond)
		}
	case "two":
		out := make(chan int)
		go work(1, out)
		go work(2, out)
		for v := range out {
			_ = v
		}
	}
	n := 3
	fmt.Sscan(os.Getenv("WEEP_GOROUTINES"), &n)
	big := make([]int, 1000)
	for i := range big {
		big[i] = i
	}
	m := map[string]int{}
	for i := 0; i < 300; i++ {
		m[fmt.Sprintf("k%03d", i)] = i
	}
	long := strings.Repeat("abcdefghij", 200)
	p := Point{X: 1, Y: 2}
	var wg sync.WaitGroup
	block := make(chan struct{})
	for i := 0; i < n; i++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			<-block
		}()
	}
	fmt.Println("started", n, len(long), p, len(m))
	total := sum(big) // MARK:sum
	fmt.Println("total", total, square(3)) // MARK:print
	close(block)
	wg.Wait()
	if os.Getenv("WEEP_PANIC") != "" {
		var xs []int
		_ = xs[5]
	}
	fmt.Println("done", os.Args[1:])
}
"#;

/// Yama's `ptrace_scope` 1 lets only a parent trace: the attach test's
/// program lets any process of the user (`PR_SET_PTRACER_ANY`).
const PRCTL_LINUX: &str = r#"package main

import "syscall"

func allowTracing() {
	syscall.RawSyscall(syscall.SYS_PRCTL, 0x59616d61, ^uintptr(0), 0)
}
"#;

const PRCTL_OTHER: &str = r#"//go:build !linux

package main

func allowTracing() {}
"#;

const TEST: &str = r#"package main

import "testing"

func TestSquare(t *testing.T) {
	got := square(4) // MARK:test
	if got != 16 {
		t.Fatalf("got %d", got)
	}
}

func TestOther(t *testing.T) {
	t.Log("other ran")
}
"#;

/// The 0-based line of `MAIN`'s (or `TEST`'s) `// MARK:<name>`.
fn line(source: &str, name: &str) -> usize {
    let mark = format!("// MARK:{name}");
    source
        .lines()
        .position(|l| l.contains(&mark))
        .unwrap_or_else(|| panic!("no {mark}"))
}

/// Where the tests' Go keeps its caches: cargo's scratch folder for tests.
fn caches() -> PathBuf {
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("go-debug")
}

/// A module in a fresh folder (canonical), and the environment its builds
/// and programs run with: nothing of the real home, nothing fetched.
fn module() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = plain(dir.path().canonicalize().unwrap());
    write_module(&root);
    (dir, root)
}

/// A canonical path in the form a user's folder has: on Windows
/// `canonicalize` gives the verbatim `\\?\C:\…`, which the `go` command
/// does not take as a module's folder ("outside main module").
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|p| p.strip_prefix(r"\\?\")) {
        Some(rest) if cfg!(windows) && rest.as_bytes().get(1) == Some(&b':') => rest.into(),
        _ => path,
    }
}

/// A program's file name: `.exe` on Windows, which `go build -o` writes
/// as named.
fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

fn write_module(root: &Path) {
    for (name, text) in [
        ("go.mod", "module example.com/weepdbg\n\ngo 1.21\n"),
        ("cmd/app/main.go", MAIN),
        ("cmd/app/prctl_linux.go", PRCTL_LINUX),
        ("cmd/app/prctl_other.go", PRCTL_OTHER),
        ("cmd/app/main_test.go", TEST),
    ] {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

fn scratch_env(extra: &[(&str, &str)]) -> Vec<(String, String)> {
    let c = caches();
    let mut env: Vec<(String, String)> = [
        ("GOCACHE", c.join("cache")),
        ("GOMODCACHE", c.join("mod")),
        ("GOPATH", c.join("path")),
        ("XDG_CONFIG_HOME", c.join("config")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.display().to_string()))
    .collect();
    for (k, v) in [("GOPROXY", "off"), ("GOFLAGS", ""), ("GOENV", "off")]
        .iter()
        .chain(extra)
    {
        env.push((k.to_string(), v.to_string()));
    }
    env
}

/// Delve, or why the test skips.
fn adapter() -> Option<AdapterCommand> {
    if weep_dap::find_on_path("go").is_none() {
        eprintln!("skipped: no go on PATH");
        return None;
    }
    match go::adapter(None) {
        Some(adapter) => Some(adapter),
        None => {
            eprintln!("skipped: {} (nix-shell -p delve)", go::missing());
            None
        }
    }
}

fn package(root: &Path, extra: &[(&str, &str)]) -> Launch {
    let mut l = Launch::new("test", Mode::Debug(root.join("cmd/app")), root);
    l.env = scratch_env(extra);
    l
}

fn at(line: usize) -> SourceBreakpoint {
    SourceBreakpoint {
        line,
        ..SourceBreakpoint::default()
    }
}

/// A process the test started, killed when the test ends however it ends.
struct Reaped(std::process::Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Session {
    client: Client,
    rx: Receiver<()>,
    seen: Vec<Event>,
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
        .expect("dlv dap starts");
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

    fn next<T>(&mut self, what: &str, mut pick: impl FnMut(&Event) -> Option<T>) -> T {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            while let Some(event) = self.queue.pop_front() {
                if let Some(found) = pick(&event) {
                    return found;
                }
            }
            if Instant::now() > deadline {
                let tail: Vec<&Event> = self.seen.iter().rev().take(16).collect();
                panic!("timed out waiting for {what}; the last events, newest first: {tail:#?}");
            }
            self.pump(Duration::from_millis(50));
        }
    }

    /// The next stop: its reason, thread, description and breakpoints hit.
    fn stopped(&mut self) -> (String, i64, Option<String>, Vec<i64>) {
        self.next("a stop", |e| match e {
            Event::Stopped {
                reason,
                thread_id,
                description,
                hit_breakpoint_ids,
                ..
            } => Some((
                reason.clone(),
                thread_id.expect("a stop names its goroutine"),
                description.clone(),
                hit_breakpoint_ids.clone(),
            )),
            _ => None,
        })
    }

    fn answer(&mut self, id: RequestId) -> Result<Response, String> {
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

    fn frames(&mut self, thread: i64) -> Vec<weep_dap::StackFrame> {
        let id = self.client.stack_trace(thread);
        match self.answer(id) {
            Ok(Response::StackTrace { frames, .. }) => frames,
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

    fn locals(&mut self, frame: i64) -> Vec<Variable> {
        let id = self.client.scopes(frame);
        let scopes = match self.answer(id) {
            Ok(Response::Scopes { scopes, .. }) => scopes,
            other => panic!("scopes: {other:?}"),
        };
        let local = scopes.first().expect("a scope");
        assert_eq!(local.name, "Locals");
        self.variables(local.variables_reference)
    }

    fn threads(&mut self) -> Vec<weep_dap::Thread> {
        let id = self.client.threads();
        match self.answer(id) {
            Ok(Response::Threads(threads)) => threads,
            other => panic!("threads: {other:?}"),
        }
    }

    fn resume(&mut self, thread: i64) {
        let id = self.client.resume(thread);
        assert_eq!(self.answer(id), Ok(Response::Ack));
    }

    fn output(&self, category: OutputCategory) -> String {
        self.seen
            .iter()
            .filter_map(|e| match e {
                Event::Output { category: c, text } if *c == category => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Waits until the output of `category` holds `text`.
    fn wait_output(&mut self, category: OutputCategory, text: &str) {
        let deadline = Instant::now() + TIMEOUT;
        while !self.output(category).contains(text) {
            assert!(
                Instant::now() < deadline,
                "no {text:?} in {category:?}: {}",
                self.output(category)
            );
            self.pump(Duration::from_millis(50));
        }
    }

    /// The program's path, as it printed it (`exe <path>`).
    fn program(&mut self) -> PathBuf {
        self.wait_output(OutputCategory::Stdout, "exe ");
        // Delve's "Building ./cmd/app" before it ends in no newline.
        let out = self.output(OutputCategory::Stdout);
        let at = out.find("exe /").or_else(|| out.find("exe ")).unwrap() + 4;
        PathBuf::from(out[at..].lines().next().unwrap().trim())
    }
}

fn named<'a>(variables: &'a [Variable], name: &str) -> &'a Variable {
    variables
        .iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no {name} among {variables:#?}"))
}

/// No `__debug_bin` anywhere in the module.
fn no_debug_program(root: &Path) {
    for entry in walk(root) {
        let name = entry.file_name().unwrap().to_string_lossy().to_string();
        assert!(!name.starts_with("__debug_bin"), "{}", entry.display());
    }
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            out.extend(walk(&path));
        }
        out.push(path);
    }
    out
}

/// A package with ten thousand goroutines, stopped at a breakpoint: the
/// goroutines are the threads (Delve lists 1024 of them and says so),
/// frames with the runtime's dimmed, locals with a big slice and a big map
/// in ranges and their elements paged in, a long string cut where Delve
/// cuts it, an expression and a call evaluated, a Delve command run. The
/// program is built in the session's own folder, gone with it.
#[test]
fn a_package_stops_with_goroutines_frames_and_a_paged_slice() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let main = root.join("cmd/app/main.go");
    let l = package(&root, &[("WEEP_GOROUTINES", "10000")]);
    let mut s = Session::start(
        &adapter,
        go::launch(&l),
        vec![(main.clone(), vec![at(line(MAIN, "sum"))])],
    );
    let filters = s.next("the exception filters", |e| match e {
        Event::ExceptionFilters(f) => Some(f.clone()),
        _ => None,
    });
    let ids: Vec<&str> = filters.iter().map(|f| f.filter.as_str()).collect();
    assert_eq!(ids, [go::UNRECOVERED_PANIC, go::FATAL_THROW]);
    assert!(filters.iter().all(|f| f.default));
    let (reason, thread, _, hit) = s.stopped();
    assert_eq!(reason, "breakpoint");
    assert_eq!(hit.len(), 1);
    let program = s.program();
    assert!(!program.starts_with(&root), "{}", program.display());
    assert_eq!(program.file_name().unwrap(), exe(go::OUTPUT).as_str());
    let folder = program.parent().unwrap().to_path_buf();
    assert!(folder.is_dir());

    let started = Instant::now();
    let threads = s.threads();
    eprintln!("threads: {} in {:?}", threads.len(), started.elapsed());
    assert_eq!(threads.len(), go::MAX_GOROUTINES);
    let current = threads
        .iter()
        .find(|t| t.id == thread)
        .expect("the stopped goroutine");
    assert!(current.name.contains("main.main"), "{}", current.name);
    s.wait_output(
        OutputCategory::Console,
        "Too many goroutines, only loaded 1024",
    );

    let frames = s.frames(thread);
    assert_eq!(frames[0].name, "main.main");
    assert_eq!(frames[0].path.as_deref(), Some(main.as_path()));
    assert_eq!(frames[0].line, line(MAIN, "sum"));
    let runtime = frames
        .iter()
        .find(|f| f.name == "runtime.main")
        .unwrap_or_else(|| panic!("{frames:#?}"));
    assert!(runtime.is_subtle());

    let locals = s.locals(frames[0].id);
    assert_eq!(named(&locals, "n").value, "10000");
    let big = named(&locals, "big").clone();
    assert!(
        big.value.starts_with("[]int len: 1000, cap: 1000, [0,1,2"),
        "{}",
        big.value
    );
    let ranges = s.variables(big.variables_reference);
    let names: Vec<&str> = ranges.iter().map(|v| v.name.as_str()).collect();
    assert_eq!(names.len(), 10);
    assert_eq!(names[0], "[0…99]");
    assert_eq!(names[9], "[900…999]");
    let last = s.variables(ranges[9].variables_reference);
    assert_eq!(last.len(), 100);
    assert_eq!(
        (last[0].name.as_str(), last[0].value.as_str()),
        ("[900]", "900")
    );
    assert_eq!(last[99].value, "999");
    // A map: its length first, then its 300 pairs in ranges.
    let m = named(&locals, "m").clone();
    let children = s.variables(m.variables_reference);
    assert_eq!(
        (children[0].name.as_str(), children[0].value.as_str()),
        ("len()", "300")
    );
    assert_eq!(children.len(), 4);
    let pairs = s.variables(children[3].variables_reference);
    assert_eq!(pairs.len(), 100);
    assert!(
        pairs.iter().all(|v| v.name.starts_with("\"k")),
        "{pairs:#?}"
    );
    // A small struct as it is.
    let p = named(&locals, "p").clone();
    let fields = s.variables(p.variables_reference);
    assert_eq!(named(&fields, "X").value, "1");
    // A long string: cut at 512 in the variables and watches, whole (to
    // 4096) when evaluated alone.
    let long = named(&locals, "long").value.clone();
    assert!(long.ends_with("...+1488 more\""), "{long}");
    let watched = s.evaluate("long", frames[0].id, EvalContext::Watch);
    assert!(watched.ends_with("...+1488 more\""), "{watched}");
    let whole = s.evaluate("long", frames[0].id, EvalContext::Repl);
    assert_eq!(whole.len(), 2002);
    assert_eq!(
        s.evaluate("p.X + 40", frames[0].id, EvalContext::Repl),
        "41"
    );
    assert_eq!(
        s.evaluate("call square(7)", frames[0].id, EvalContext::Repl),
        "49"
    );
    // A slice evaluated in the console pages as a variable does.
    let id = s
        .client
        .evaluate("big", Some(frames[0].id), EvalContext::Repl);
    let reference = match s.answer(id) {
        Ok(Response::Evaluate {
            variables_reference,
            ..
        }) => variables_reference,
        other => panic!("{other:?}"),
    };
    assert_eq!(s.variables(reference).len(), 10);
    let id = s.client.command("dlv help", Some(frames[0].id));
    match s.answer(id) {
        Ok(Response::Evaluate { result, .. }) => {
            assert!(
                result.contains("The following commands are available"),
                "{result}"
            )
        }
        other => panic!("{other:?}"),
    }

    s.client.stop();
    s.terminated();
    // The session's folder went with it, and nothing was left in the module.
    let deadline = Instant::now() + Duration::from_secs(10);
    while folder.exists() && Instant::now() < deadline {
        s.pump(Duration::from_millis(50));
    }
    assert!(!folder.exists(), "{}", folder.display());
    no_debug_program(&root);
}

/// Delve's own conditions, hit counts and log points, a function
/// breakpoint, a step out, and a program's end by itself (its exit code in
/// Delve's console, and since 1.27 in an `exited` too).
#[test]
fn conditions_hit_counts_log_points_and_function_breakpoints() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let main = root.join("cmd/app/main.go");
    let mut l = package(&root, &[]);
    l.args = vec!["a b".into(), "c".into()];
    l.build_flags = vec!["-tags=weep".into()];
    let rows = vec![
        SourceBreakpoint {
            line: line(MAIN, "loop"),
            hit_condition: Some("== 3".into()),
            ..Default::default()
        },
        SourceBreakpoint {
            line: line(MAIN, "print"),
            log_message: Some("total is {total}".into()),
            ..Default::default()
        },
    ];
    let mut s = Session::start(&adapter, go::launch(&l), vec![(main.clone(), rows)]);
    let (reason, thread, _, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let frame = s.frames(thread)[0].id;
    // The third time: `x` was 0, 1, then 2.
    assert_eq!(s.evaluate("x", frame, EvalContext::Watch), "2");
    assert!(!s.client.gives_exit_code());
    let id = s.client.set_breakpoints(
        &main,
        &[
            SourceBreakpoint {
                line: line(MAIN, "loop"),
                condition: Some("x == 500".into()),
                ..Default::default()
            },
            SourceBreakpoint {
                line: line(MAIN, "print"),
                log_message: Some("total is {total}".into()),
                ..Default::default()
            },
        ],
    );
    assert!(matches!(s.answer(id), Ok(Response::SetBreakpoints { .. })));
    s.resume(thread);
    let (_, thread, _, _) = s.stopped();
    let frame = s.frames(thread)[0].id;
    assert_eq!(s.evaluate("x", frame, EvalContext::Watch), "500");
    let id = s.client.set_breakpoints(
        &main,
        &[SourceBreakpoint {
            line: line(MAIN, "print"),
            log_message: Some("total is {total}".into()),
            ..Default::default()
        }],
    );
    s.answer(id).unwrap();
    let id = s.client.set_function_breakpoints(&[FunctionBreakpoint {
        name: "main.square".into(),
        condition: None,
    }]);
    match s.answer(id) {
        Ok(Response::SetFunctionBreakpoints(b)) => assert!(b[0].verified, "{b:?}"),
        other => panic!("{other:?}"),
    }
    s.resume(thread);
    let (reason, thread, _, _) = s.stopped();
    assert_eq!(reason, "function breakpoint");
    assert_eq!(s.frames(thread)[0].name, "main.square");
    // Delve's log point: its own line in the program's output.
    s.wait_output(OutputCategory::Stdout, "]: total is 499500");
    // Out of `square`, back in `main` on the line that called it.
    let id = s.client.step_out(thread);
    s.answer(id).unwrap();
    let (reason, thread, _, _) = s.stopped();
    assert_eq!(reason, "step");
    let top = &s.frames(thread)[0];
    assert_eq!(
        (top.name.as_str(), top.line),
        ("main.main", line(MAIN, "print"))
    );
    s.resume(thread);
    s.terminated();
    s.wait_output(OutputCategory::Stdout, "done [a b c]");
    s.wait_output(OutputCategory::Console, "has exited with status 0");
    // Delve 1.27 and later also say it as `exited`; 1.26 never did.
    let codes: Vec<i64> = s
        .seen
        .iter()
        .filter_map(|e| match e {
            Event::Exited(code) => Some(*code),
            _ => None,
        })
        .collect();
    assert!(codes.is_empty() || codes == [0], "{codes:?}");
    no_debug_program(&root);
}

/// A panic nothing recovers stops as Delve's exception, its message said,
/// the runtime's frames above the user's.
#[test]
fn a_panic_stops_as_an_exception() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let l = package(&root, &[("WEEP_PANIC", "1")]);
    let mut s = Session::start(&adapter, go::launch(&l), Vec::new());
    let id = s.client.set_exception_breakpoints(&[
        go::UNRECOVERED_PANIC.to_string(),
        go::FATAL_THROW.to_string(),
    ]);
    s.answer(id).unwrap();
    let (reason, thread, description, _) = s.stopped();
    assert_eq!(reason, "exception");
    assert_eq!(description.as_deref(), Some("panic"));
    let id = s.client.exception_info(thread);
    match s.answer(id) {
        Ok(Response::ExceptionInfo(info)) => {
            assert_eq!(info.exception_id, "panic");
            assert!(info
                .description
                .is_some_and(|d| d.contains("index out of range [5] with length 0")));
        }
        other => panic!("{other:?}"),
    }
    let frames = s.frames(thread);
    let gopanic = frames
        .iter()
        .position(|f| f.name == "runtime.gopanic")
        .unwrap();
    let main = frames.iter().position(|f| f.name == "main.main").unwrap();
    assert!(gopanic < main && frames[gopanic].is_subtle() && !frames[main].is_subtle());
    s.client.stop();
    s.terminated();
}

/// A package's tests under Delve (`go test -c`), one of them by its
/// pattern.
#[test]
fn a_packages_tests_run_by_their_pattern() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let test = root.join("cmd/app/main_test.go");
    let mut l = package(&root, &[]);
    l.mode = Mode::Test {
        package: root.join("cmd/app"),
        run: Some("^TestSquare$".into()),
    };
    l.args = vec!["-test.v".into()];
    let mut s = Session::start(
        &adapter,
        go::launch(&l),
        vec![(test.clone(), vec![at(line(TEST, "test"))])],
    );
    let (reason, thread, _, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    let frames = s.frames(thread);
    assert_eq!(frames[0].path.as_deref(), Some(test.as_path()));
    assert!(frames.iter().any(|f| f.name == "testing.tRunner"));
    s.resume(thread);
    s.terminated();
    s.wait_output(OutputCategory::Stdout, "--- PASS: TestSquare");
    assert!(!s.output(OutputCategory::Stdout).contains("TestOther"));
    no_debug_program(&root);
}

/// `go build` with Delve's flags, done by the test.
fn build(root: &Path, out: &Path) {
    let mut cmd = std::process::Command::new("go");
    cmd.args(["build", "-gcflags", "all=-N -l", "-o"])
        .arg(out)
        .arg("./cmd/app")
        .current_dir(root)
        .envs(scratch_env(&[]))
        .env("GOTOOLCHAIN", "local");
    let done = cmd.output().unwrap();
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
}

/// A built program under `exec`.
#[test]
fn a_built_program_runs_under_exec() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let program = root.join(exe("bin/app"));
    build(&root, &program);
    let mut l = package(&root, &[]);
    l.mode = Mode::Exec(program.clone());
    let main = root.join("cmd/app/main.go");
    let mut s = Session::start(
        &adapter,
        go::launch(&l),
        vec![(main, vec![at(line(MAIN, "square"))])],
    );
    let (_, thread, _, _) = s.stopped();
    assert_eq!(s.frames(thread)[0].name, "main.square");
    assert_eq!(s.program(), program);
    s.client.stop();
    s.terminated();
    // Not Delve's to remove.
    assert!(program.is_file());
}

/// Runs the built program in its ticking mode; its pid once it wrote it.
fn ticking(root: &Path, program: &Path) -> (Reaped, u32) {
    let pid_file = root.join("tick.pid");
    let child = std::process::Command::new(program)
        .arg(&pid_file)
        .env("WEEP_MODE", "tick")
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let reaped = Reaped(child);
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(pid) = std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return (reaped, pid);
        }
        assert!(Instant::now() < deadline, "the program wrote no pid");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Every form a Go program takes on macOS is known while it runs: as `go
/// build` links it, stripped, through cgo and Apple's linker, and in a
/// universal file; a program that is not Go's is not.
#[cfg(target_os = "macos")]
#[test]
fn a_running_go_program_is_known_in_every_form() {
    if weep_dap::find_on_path("go").is_none() {
        eprintln!("skipped: no go on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let sources = [
        ("go.mod", "module example.com/forms\n\ngo 1.21\n"),
        (
            "plain/main.go",
            "package main\n\nimport \"time\"\n\nfunc main() { time.Sleep(time.Minute) }\n",
        ),
        (
            "cgo/main.go",
            "package main\n\n// #include <unistd.h>\nimport \"C\"\n\nfunc main() { C.sleep(60) }\n",
        ),
    ];
    for (name, text) in sources {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let run = |program: &str, args: &[&str], env: &[(&str, &str)]| {
        let out = std::process::Command::new(program)
            .args(args)
            .current_dir(root)
            .envs(scratch_env(env))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{program} {args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run("go", &["build", "-o", "linked", "./plain"], &[]);
    run(
        "go",
        &["build", "-ldflags=-s -w", "-o", "stripped", "./plain"],
        &[],
    );
    let cgo = [("CGO_ENABLED", "1"), ("CC", "/usr/bin/cc")];
    let external = "-ldflags=-linkmode=external";
    run("go", &["build", external, "-o", "cgoed", "./cgo"], &cgo);
    let other = if cfg!(target_arch = "aarch64") {
        "amd64"
    } else {
        "arm64"
    };
    let foreign = [("GOARCH", other), ("CGO_ENABLED", "0")];
    run("go", &["build", "-o", "foreign", "./plain"], &foreign);
    let join = ["-create", "foreign", "linked", "-output", "universal"];
    run("/usr/bin/lipo", &join, &[]);
    let known = |program: &Path, args: &[&str]| {
        let mut command = std::process::Command::new(program);
        let child = Reaped(command.args(args).spawn().unwrap());
        go::is_go_process(child.0.id())
    };
    for form in ["linked", "stripped", "cgoed", "universal"] {
        assert!(known(&root.join(form), &[]), "{form}");
    }
    assert!(!known(Path::new("/bin/sleep"), &["60"]));
}

/// A running Go program attached to by its process id (known as Go's by
/// its executable), stopped, then left running when the session ends.
#[test]
fn a_go_process_is_attached_by_its_id_and_left_running() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let program = root.join(exe("bin/app"));
    build(&root, &program);
    let (mut child, pid) = ticking(&root, &program);
    assert!(go::is_go_process(pid));
    let start = weep_dap::attach_to(weep_dap::DLV, "app", pid, &root).expect("a Go process");
    let main = root.join("cmd/app/main.go");
    let mut s = Session::start(&adapter, start, vec![(main, vec![at(line(MAIN, "tick"))])]);
    let (reason, thread, _, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    assert_eq!(s.frames(thread)[0].name, "main.tick");
    s.client.stop();
    s.terminated();
    std::thread::sleep(Duration::from_millis(300));
    assert!(
        child.0.try_wait().unwrap().is_none(),
        "the program ended with the session"
    );
}

/// The common close path (the window closes, the session is dropped): an
/// attached Go program stopped at a breakpoint is detached by the
/// session's `disconnect` before Delve is killed, and ticks on through
/// its breakpoint's place; killed without it, it dies at its next trap
/// (seen before the fix).
#[test]
fn closing_an_attached_session_leaves_the_program_running() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let program = root.join(exe("bin/app"));
    build(&root, &program);
    let (mut child, pid) = ticking(&root, &program);
    let start = weep_dap::attach_to(weep_dap::DLV, "app", pid, &root).expect("a Go process");
    let main = root.join("cmd/app/main.go");
    let mut s = Session::start(&adapter, start, vec![(main, vec![at(line(MAIN, "tick"))])]);
    let (reason, thread, _, _) = s.stopped();
    assert_eq!(reason, "breakpoint");
    assert_eq!(s.frames(thread)[0].name, "main.tick");
    // The window closes: no stop, the client killed.
    s.client.kill();
    std::thread::sleep(Duration::from_millis(1000));
    assert!(
        child.0.try_wait().unwrap().is_none(),
        "the attached program died after the close"
    );
}

/// A headless Delve the user started (`dlv exec --headless`), reached at
/// its address, with the program's paths (built in another folder, since
/// moved) mapped to the sources here.
#[test]
fn a_headless_delve_is_attached_to_with_its_paths_substituted() {
    let Some(adapter) = adapter() else { return };
    let dir = tempfile::tempdir().unwrap();
    let base = plain(dir.path().canonicalize().unwrap());
    let built = base.join("built");
    write_module(&built);
    let program = base.join(exe("app"));
    build(&built, &program);
    let here = base.join("here");
    std::fs::rename(&built, &here).unwrap();
    let mut cmd = std::process::Command::new(&adapter.program);
    cmd.args([
        "exec",
        "--headless",
        "--listen=127.0.0.1:0",
        "--accept-multiclient",
    ])
    .arg(&program)
    .args(["--", "x"])
    .current_dir(&base)
    .envs(scratch_env(&[]))
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut headless = Group(cmd.spawn().unwrap());
    let out = headless.0.stdout.take().unwrap();
    // The first line names the port; the rest (the program's output) is
    // read to the end, so the program never writes into a closed pipe.
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        for line in std::io::BufRead::lines(std::io::BufReader::new(out)).map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    // `API server listening at: 127.0.0.1:40123`
    let announced = rx.recv_timeout(Duration::from_secs(30)).unwrap();
    let port: u16 = announced
        .rsplit(':')
        .next()
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    let maps = [Substitute {
        from: here.display().to_string(),
        to: built.display().to_string(),
    }];
    let start = go::attach_remote("remote", "127.0.0.1", port, &maps, &here);
    // The joined tree: the attach needs no `dlv` of WEEP's. The adapter
    // the app takes for it is the link alone, no program to start.
    let link = weep_dap::link_only_adapter(weep_dap::DLV, &start).expect("a link-only start");
    assert_eq!(link.name, adapter.name);
    assert!(link.program.as_os_str().is_empty());
    let local = weep_dap::attach_to(weep_dap::DLV, "app", std::process::id(), &here);
    assert!(local.is_none_or(|l| weep_dap::link_only_adapter(weep_dap::DLV, &l).is_none()));
    let main = here.join("cmd/app/main.go");
    let mut s = Session::start(
        &link,
        start,
        vec![(main.clone(), vec![at(line(MAIN, "sum"))])],
    );
    // A headless `exec` waits for its client to continue it.
    let stop = s.next("a stop or the run", |e| match e {
        Event::Stopped { thread_id, .. } => Some(*thread_id),
        _ => None,
    });
    let thread = match stop {
        Some(t) if s.frames(t)[0].name != "main.main" => {
            s.resume(t);
            s.stopped().1
        }
        Some(t) => t,
        None => s.stopped().1,
    };
    let top = s.frames(thread)[0].clone();
    assert_eq!(top.name, "main.main");
    assert_eq!(top.path.as_deref(), Some(main.as_path()));
    s.client.stop();
    s.terminated();
}

/// A process the test started in a group of its own, killed with the
/// group when the test ends.
struct Group(std::process::Child);

impl Drop for Group {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Ok(pgid) = i32::try_from(self.0.id()) {
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A step that a breakpoint in another goroutine interrupts lands there,
/// and Delve says so in the console.
#[test]
fn a_step_that_lands_in_another_goroutine_is_said() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    let main = root.join("cmd/app/main.go");
    let l = package(&root, &[("WEEP_MODE", "two")]);
    let mut s = Session::start(
        &adapter,
        go::launch(&l),
        vec![(main, vec![at(line(MAIN, "work"))])],
    );
    let (_, mut first, _, _) = s.stopped();
    let mut moved = None;
    let mut stops = Vec::new();
    for attempt in 1..=120 {
        // On macOS Delve now and then leaves the other worker's new thread
        // held through every step (seen with 1.27.2 and 1.28.0: still at the
        // head of `work` after 40); a plain resume, to whichever worker's
        // breakpoint is next, lets it go.
        if attempt % 10 == 0 {
            s.resume(first);
            first = s.stopped().1;
        }
        let id = s.client.step_over(first);
        let _ = s.answer(id);
        let (reason, thread, _, _) = s.stopped();
        stops.push((reason, thread, s.frames(thread)[0].line));
        if thread != first {
            moved = Some(thread);
            break;
        }
    }
    let other = moved.unwrap_or_else(|| panic!("no step landed in the other goroutine: {stops:?}"));
    assert_ne!(other, first);
    s.wait_output(OutputCategory::Console, "Step interrupted by a breakpoint");
    s.client.stop();
    s.terminated();
}

/// A package that does not build: the compiler's line in the console,
/// the launch refused with Delve's words.
#[test]
fn a_build_error_is_said() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = module();
    std::fs::write(
        root.join("cmd/app/bad.go"),
        "package main\n\nfunc bad() { x := 1 }\n",
    )
    .unwrap();
    let l = package(&root, &[]);
    let mut s = Session::start(&adapter, go::launch(&l), Vec::new());
    s.terminated();
    let said: String = s
        .seen
        .iter()
        .filter_map(|e| match e {
            Event::Error(text) => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(said.contains("Build error"), "{said}");
    s.wait_output(OutputCategory::Stderr, "declared and not used: x");
    no_debug_program(&root);
}
