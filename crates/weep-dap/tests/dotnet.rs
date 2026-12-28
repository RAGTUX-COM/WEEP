//! The client against the real netcoredbg (the C# and F# pack's rung 4,
//! `docs/csharp.md`): C# and F# programs written into a temporary folder,
//! restored offline and built with the real SDK, then launched, attached
//! to by process id, and a test host attached to as `VSTEST_HOST_DEBUG`
//! makes it wait; their stops, frames, variables, evaluations, exception
//! filters, and the hit counts and log points the client keeps for an
//! adapter that has neither (`emulate.rs`).
//!
//! Each test skips itself, saying why, without `netcoredbg` and `dotnet`
//! on `PATH` or a scratch `DOTNET_CLI_HOME` (`nix-shell -p netcoredbg
//! dotnet-sdk_10`); the test host's also without `WEEP_TEST_NUGET_PACKAGES`
//! naming a folder primed with xUnit's packages (rung 3's, `weep-run`'s
//! `testing::dotnet` tests say how). Nothing reaches the network: every
//! restore has an empty `nuget.config` of its own. Run them under a short
//! `TMPDIR` (.NET's sockets live there).

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};
use weep_dap::dotnet::{self, Launch};
use weep_dap::{
    AdapterCommand, Client, EvalContext, Event, OutputCategory, RequestId, Response,
    SourceBreakpoint, Start, Variable,
};

const TIMEOUT: Duration = Duration::from_secs(120);

/// 0-based lines of `PROGRAM`: `Square`'s `var square = n * n`, the loop's
/// `total += Square(i)` and `Console.WriteLine`, the caught `throw` and
/// the one nothing catches.
const SQUARE_LINE: usize = 6;
const PRINT_LINE: usize = 16;
const CAUGHT_LINE: usize = 19;
const THROW_LINE: usize = 20;

const PROGRAM: &str = r#"using System;
namespace Demo;
class Program
{
    static int Square(int n)
    {
        var square = n * n;
        return square;
    }
    static void Main(string[] args)
    {
        var who = Environment.GetEnvironmentVariable("WHO") ?? "nobody";
        int total = 0;
        for (int i = 0; i < 5; i++)
        {
            total += Square(i);
            Console.WriteLine($"i = {i}");
        }
        Console.WriteLine($"Hello from App, {who}: [{string.Join(", ", args)}] {total}");
        try { throw new InvalidOperationException("caught one"); } catch (Exception e) { Console.WriteLine(e.Message); }
        if (args.Length > 0 && args[0] == "throw") throw new ArgumentException("not caught");
    }
}
"#;

/// 0-based line of `FS_PROGRAM`'s `square`'s body.
const FS_SQUARE_LINE: usize = 2;

const FS_PROGRAM: &str = r#"module Demo.Main

let square x = x * x

[<EntryPoint>]
let main argv =
    let numbers = [ 1; 2; 3 ]
    let total = numbers |> List.map square |> List.sum
    printfn "total = %d" total
    0
"#;

/// 0-based line of `LOOP`'s `return n + 1`.
const TICK_LINE: usize = 7;

/// Writes its pid and ticks until it is killed.
const LOOP: &str = r#"using System;
using System.IO;
using System.Threading;
namespace Demo;
class Program
{
    static int Tick(int n)
    {
        return n + 1;
    }
    static void Main(string[] args)
    {
        File.WriteAllText(args[0], Environment.ProcessId.ToString());
        var n = 0;
        while (true) { n = Tick(n); Thread.Sleep(50); }
    }
}
"#;

/// 0-based line of `TESTS`' `var b = a + 1`.
const TEST_LINE: usize = 8;

const TESTS: &str = r#"using Xunit;
namespace Demo.X;
public class MathTests
{
    [Fact]
    public void Adds()
    {
        var a = 1;
        var b = a + 1;
        Assert.Equal(2, b);
    }
}
"#;

const EXE: &str = r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0</TargetFramework><Nullable>disable</Nullable></PropertyGroup></Project>"#;

/// The adapter, or why the test skips.
fn adapter() -> Option<AdapterCommand> {
    if std::env::var_os("DOTNET_CLI_HOME").is_none() {
        eprintln!("skipped: set a scratch DOTNET_CLI_HOME and HOME to run against the SDK");
        return None;
    }
    if weep_dap::find_on_path("dotnet").is_none() {
        eprintln!("skipped: no dotnet on PATH (nix-shell -p dotnet-sdk_10)");
        return None;
    }
    let found = dotnet::find(None);
    if found.is_none() {
        eprintln!("skipped: {} (nix-shell -p netcoredbg)", dotnet::missing());
    }
    found
}

/// A folder (canonical) with an empty `nuget.config`: no restore reaches
/// a feed.
fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = resolved(dir.path());
    std::fs::write(
        root.join("nuget.config"),
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration><packageSources><clear /></packageSources></configuration>\n",
    )
    .unwrap();
    (dir, root)
}

/// `dotnet <args>` in `dir` under WEEP's .NET environment and `env`,
/// which must succeed.
fn dotnet_ok(dir: &Path, args: &[&str], env: &[(&str, &Path)]) {
    let mut cmd = std::process::Command::new("dotnet");
    cmd.args(args)
        .current_dir(dir)
        .envs(env.iter().copied())
        .stdin(std::process::Stdio::null());
    for (k, v) in weep_toolchain::dotnet::environment_at(dir) {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "dotnet {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A project `name` of `files` under `root`, restored offline and built;
/// its assembly.
fn project(root: &Path, name: &str, ext: &str, text: &str, files: &[(&str, &str)]) -> PathBuf {
    project_with(root, name, ext, text, files, &[])
}

/// [`project`] with more variables for the restore and the build.
fn project_with(
    root: &Path,
    name: &str,
    ext: &str,
    text: &str,
    files: &[(&str, &str)],
    env: &[(&str, &Path)],
) -> PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{name}.{ext}")), text).unwrap();
    for (file, source) in files {
        std::fs::write(dir.join(file), source).unwrap();
    }
    dotnet_ok(&dir, &["restore", "--disable-build-servers"], env);
    dotnet_ok(
        &dir,
        &[
            "build",
            "--no-restore",
            "--disable-build-servers",
            "-nologo",
            "-v:q",
        ],
        env,
    );
    dir.join("bin")
        .join("Debug")
        .join("net10.0")
        .join(format!("{name}.dll"))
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
    seen: Vec<Event>,
    queue: std::collections::VecDeque<Event>,
}

impl Session {
    fn start(
        adapter: &AdapterCommand,
        start: Start,
        breakpoints: Vec<(PathBuf, Vec<SourceBreakpoint>)>,
        filters: &[&str],
    ) -> Session {
        let (tx, rx) = channel();
        let mut client = Client::start(adapter, start, breakpoints, move || {
            let _ = tx.send(());
        })
        .expect("netcoredbg starts");
        let filters: Vec<String> = filters.iter().map(|f| f.to_string()).collect();
        client.set_exception_breakpoints(&filters);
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

    /// The next stop (or the end): its reason and thread.
    fn stopped(&mut self) -> Option<(String, i64, Option<String>)> {
        self.next("a stop or the end", |e| match e {
            Event::Stopped {
                reason,
                thread_id,
                description,
                ..
            } => Some(Some((
                reason.clone(),
                thread_id.expect("a stop names its thread"),
                description.clone(),
            ))),
            Event::Terminated => Some(None),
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

    fn exited(&mut self) -> i64 {
        self.next("the exit", |e| match e {
            Event::Exited(code) => Some(*code),
            _ => None,
        })
    }

    fn frames(&mut self, thread: i64) -> Vec<weep_dap::StackFrame> {
        let id = self.client.stack_trace(thread);
        match self.answer(id) {
            Ok(Response::StackTrace { frames, .. }) => frames,
            other => panic!("stackTrace: {other:?}"),
        }
    }

    fn evaluate(&mut self, expression: &str, frame: i64) -> Result<String, String> {
        let id = self
            .client
            .evaluate(expression, Some(frame), EvalContext::Watch);
        match self.answer(id) {
            Ok(Response::Evaluate { result, .. }) => Ok(result),
            Ok(other) => panic!("evaluate {expression}: {other:?}"),
            Err(e) => Err(e),
        }
    }

    fn locals(&mut self, frame: i64) -> Vec<Variable> {
        let id = self.client.scopes(frame);
        let scopes = match self.answer(id) {
            Ok(Response::Scopes { scopes, .. }) => scopes,
            other => panic!("scopes: {other:?}"),
        };
        let id = self
            .client
            .variables(scopes.first().expect("a scope").variables_reference);
        match self.answer(id) {
            Ok(Response::Variables { variables, .. }) => variables,
            other => panic!("variables: {other:?}"),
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
}

fn value<'a>(variables: &'a [Variable], name: &str) -> &'a str {
    &variables
        .iter()
        .find(|v| v.name == name)
        .unwrap_or_else(|| panic!("no {name} among {variables:?}"))
        .value
}

/// The C# program built, and a launch of it with arguments and a variable.
fn app(root: &Path, args: &[&str]) -> (PathBuf, Launch) {
    let dll = project(root, "App", "csproj", EXE, &[("Program.cs", PROGRAM)]);
    let cwd = root.join("App");
    let mut launch = Launch::new("App", &dll, &cwd);
    launch.args = args.iter().map(|a| a.to_string()).collect();
    launch.env = vec![("WHO".into(), "debugger".into())];
    (cwd.join("Program.cs"), launch)
}

#[test]
fn a_csharp_program_stops_with_its_frames_variables_and_values() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = folder();
    let (source, launch) = app(&root, &["one", "two"]);
    let conditional = SourceBreakpoint {
        condition: Some("n == 3".into()),
        ..at(SQUARE_LINE)
    };
    let mut s = Session::start(
        &adapter,
        dotnet::launch(&launch),
        vec![(source.clone(), vec![conditional])],
        &[],
    );
    // netcoredbg's filters, as it reports them.
    let filters = s.next("the filters", |e| match e {
        Event::ExceptionFilters(f) => Some(f.clone()),
        _ => None,
    });
    // In either order: netcoredbg 3.1.3's Windows build says `all` first.
    let mut ids: Vec<&str> = filters.iter().map(|f| f.filter.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["all", "user-unhandled"]);
    let (reason, thread, _) = s.stopped().expect("the breakpoint");
    assert_eq!(reason, "breakpoint");
    let frames = s.frames(thread);
    assert_eq!(frames[0].name, "Demo.Program.Square()");
    assert_eq!(frames[0].path.as_deref(), Some(source.as_path()));
    assert_eq!(frames[0].line, SQUARE_LINE);
    assert_eq!(frames[1].name, "Demo.Program.Main()");
    let locals = s.locals(frames[0].id);
    assert_eq!(value(&locals, "n"), "3");
    assert_eq!(s.evaluate("n * 2", frames[0].id), Ok("6".into()));
    // In `Main`'s frame: the arguments, the variable, the sum so far.
    let main = s.locals(frames[1].id);
    assert_eq!(value(&main, "who"), "\"debugger\"");
    assert_eq!(value(&main, "total"), "5");
    assert_eq!(s.evaluate("total * 2", frames[1].id), Ok("10".into()));
    // netcoredbg 3.1.3 takes no member of an array (seen).
    assert!(s.evaluate("args.Length", frames[1].id).is_err());
    // An interpolated string is said to be beyond netcoredbg.
    let e = s.evaluate("$\"n{n}\"", frames[0].id).unwrap_err();
    assert!(
        e.starts_with("netcoredbg cannot evaluate interpolated strings"),
        "{e}"
    );
    let step = s.client.step_over(thread);
    assert_eq!(s.answer(step), Ok(Response::Ack));
    let (reason, thread, _) = s.stopped().expect("the step");
    assert_eq!(reason, "step");
    let frames = s.frames(thread);
    assert_eq!(frames[0].line, SQUARE_LINE + 1);
    assert_eq!(s.evaluate("square", frames[0].id), Ok("9".into()));
    s.resume(thread);
    assert_eq!(s.exited(), 0);
    let out = s.output(OutputCategory::Stdout);
    assert!(
        out.contains("Hello from App, debugger: [one, two] 30"),
        "{out}"
    );
}

#[test]
fn hit_counts_and_log_points_are_kept_by_the_client() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = folder();
    let (source, launch) = app(&root, &[]);
    let fourth = SourceBreakpoint {
        hit_condition: Some("== 4".into()),
        ..at(SQUARE_LINE)
    };
    let log = SourceBreakpoint {
        log_message: Some("i = {i}, total {total}, {nope}".into()),
        ..at(PRINT_LINE)
    };
    let mut s = Session::start(
        &adapter,
        dotnet::launch(&launch),
        vec![(source, vec![fourth, log])],
        &[],
    );
    // One stop: the fourth call's.
    let (reason, thread, _) = s.stopped().expect("the fourth hit");
    assert_eq!(reason, "breakpoint");
    let frames = s.frames(thread);
    assert_eq!(frames[0].line, SQUARE_LINE);
    assert_eq!(value(&s.locals(frames[0].id), "n"), "3");
    s.resume(thread);
    assert!(s.stopped().is_none(), "no other stop");
    let console = s.output(OutputCategory::Console);
    let logged: Vec<&str> = console.lines().filter(|l| l.starts_with("i = ")).collect();
    assert_eq!(logged.len(), 5, "{console}");
    assert!(logged[0].starts_with("i = 0, total 0, <"), "{console}");
    assert!(logged[4].starts_with("i = 4, total 30, <"), "{console}");
    // The program printed its own lines between them, unstopped.
    assert!(s.output(OutputCategory::Stdout).contains("i = 4"));
}

#[test]
fn exception_filters_stop_where_netcoredbg_says() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = folder();
    let (_source, launch) = app(&root, &["throw"]);
    // `all`: every exception thrown, then the unhandled one.
    let mut s = Session::start(&adapter, dotnet::launch(&launch), Vec::new(), &["all"]);
    let mut stops = Vec::new();
    while let Some((reason, thread, description)) = s.stopped() {
        let line = s.frames(thread)[0].line;
        let id = s.client.exception_info(thread);
        let info = match s.answer(id) {
            Ok(Response::ExceptionInfo(info)) => info,
            other => panic!("exceptionInfo: {other:?}"),
        };
        stops.push((
            reason,
            line,
            info.break_mode,
            description.unwrap_or_default(),
        ));
        s.resume(thread);
    }
    let shown: Vec<(&str, usize, &str)> = stops
        .iter()
        .map(|(r, l, m, _)| (r.as_str(), *l, m.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("exception", CAUGHT_LINE, "always"),
            ("exception", THROW_LINE, "always"),
            ("exception", THROW_LINE, "unhandled")
        ],
        "{stops:?}"
    );
    assert!(
        stops[0].3.contains("System.InvalidOperationException"),
        "{stops:?}"
    );
    // No filter: the exception nothing handles stops all the same.
    let mut s = Session::start(&adapter, dotnet::launch(&launch), Vec::new(), &[]);
    let (reason, thread, description) = s.stopped().expect("the unhandled exception");
    assert_eq!(reason, "exception");
    assert!(description
        .unwrap()
        .contains("An unhandled exception of type 'System.ArgumentException'"));
    s.resume(thread);
    assert!(s.stopped().is_none());
}

#[test]
fn an_fsharp_program_stops_and_evaluates_what_csharp_shares() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = folder();
    let fsproj = r#"<Project Sdk="Microsoft.NET.Sdk"><PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0</TargetFramework></PropertyGroup><ItemGroup><Compile Include="Program.fs" /></ItemGroup></Project>"#;
    let dll = project(
        &root,
        "FsApp",
        "fsproj",
        fsproj,
        &[("Program.fs", FS_PROGRAM)],
    );
    let source = root.join("FsApp").join("Program.fs");
    let launch = Launch::new("FsApp", &dll, &root.join("FsApp"));
    let mut s = Session::start(
        &adapter,
        dotnet::launch(&launch),
        vec![(source.clone(), vec![at(FS_SQUARE_LINE)])],
        &[],
    );
    let (reason, thread, _) = s.stopped().expect("the breakpoint");
    assert_eq!(reason, "breakpoint");
    let frames = s.frames(thread);
    assert_eq!(frames[0].name, "Demo.Main.square()");
    assert_eq!(frames[0].path.as_deref(), Some(source.as_path()));
    assert_eq!(value(&s.locals(frames[0].id), "x"), "1");
    assert_eq!(s.evaluate("x * 2", frames[0].id), Ok("2".into()));
    let e = s.evaluate("x |> string", frames[0].id).unwrap_err();
    assert!(
        e.starts_with("netcoredbg evaluates C# expressions, not F#"),
        "{e}"
    );
    // Out of the breakpoint's way, to the end.
    let id = s.client.set_breakpoints(&source, &[]);
    assert!(matches!(s.answer(id), Ok(Response::SetBreakpoints { .. })));
    s.resume(thread);
    assert_eq!(s.exited(), 0);
    assert!(s.output(OutputCategory::Stdout).contains("total = 14"));
}

/// A child process killed when dropped.
struct Reaped(std::process::Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn a_running_program_is_attached_to_by_its_process_id() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = folder();
    let dll = project(&root, "Loop", "csproj", EXE, &[("Program.cs", LOOP)]);
    let source = root.join("Loop").join("Program.cs");
    let pid_file = root.join("loop.pid");
    // Its apphost (named as the project), as a user's program runs.
    let apphost = dll.with_extension("");
    let mut cmd = std::process::Command::new(&apphost);
    cmd.arg(&pid_file)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null());
    for (k, v) in weep_toolchain::dotnet::environment_at(&root) {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let _child = Reaped(cmd.spawn().unwrap());
    let deadline = Instant::now() + TIMEOUT;
    let pid: u32 = loop {
        if let Some(pid) = std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            break pid;
        }
        assert!(Instant::now() < deadline, "the program never wrote its pid");
        std::thread::sleep(Duration::from_millis(50));
    };
    // Known as .NET's though named as its project (on Linux by its maps,
    // on Windows by its `coreclr.dll`, on macOS by the files beside it).
    if cfg!(any(target_os = "linux", target_os = "macos", windows)) {
        assert!(dotnet::is_dotnet("Loop", pid));
    }
    let start = weep_dap::attach_to(weep_dap::NETCOREDBG, "Loop", pid, &root)
        .expect("netcoredbg attaches to a .NET process");
    assert!(start.is_attach());
    let mut s = Session::start(
        &adapter,
        start,
        vec![(source.clone(), vec![at(TICK_LINE)])],
        &[],
    );
    let (reason, thread, _) = s.stopped().expect("the breakpoint");
    assert_eq!(reason, "breakpoint");
    let frames = s.frames(thread);
    assert_eq!(frames[0].name, "Demo.Program.Tick()");
    assert_eq!(frames[0].line, TICK_LINE);
    s.client.stop();
    s.next("the end", |e| matches!(e, Event::Terminated).then_some(()));
}

/// The joined tree (2026-12-22): the common close path says `disconnect`
/// with `terminateDebuggee` false for an attach before it kills
/// netcoredbg's process group, so a program attached to by its id (no
/// member of that group) runs on after the window closes, stopped at a
/// breakpoint as it was.
#[test]
fn closing_an_attached_session_leaves_the_program_running() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = folder();
    let dll = project(&root, "Loop", "csproj", EXE, &[("Program.cs", LOOP)]);
    let source = root.join("Loop").join("Program.cs");
    let pid_file = root.join("loop.pid");
    let apphost = dll.with_extension("");
    let mut cmd = std::process::Command::new(&apphost);
    cmd.arg(&pid_file)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null());
    for (k, v) in weep_toolchain::dotnet::environment_at(&root) {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let mut child = Reaped(cmd.spawn().unwrap());
    let deadline = Instant::now() + TIMEOUT;
    let pid: u32 = loop {
        if let Some(pid) = std::fs::read_to_string(&pid_file)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            break pid;
        }
        assert!(Instant::now() < deadline, "the program never wrote its pid");
        std::thread::sleep(Duration::from_millis(50));
    };
    let start = weep_dap::attach_to(weep_dap::NETCOREDBG, "Loop", pid, &root)
        .expect("netcoredbg attaches to a .NET process");
    let mut s = Session::start(&adapter, start, vec![(source, vec![at(TICK_LINE)])], &[]);
    let (reason, _, _) = s.stopped().expect("the breakpoint");
    assert_eq!(reason, "breakpoint");
    // The window closes: no stop, the client killed.
    s.client.kill();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(
        child.0.try_wait().unwrap().is_none(),
        "the attached program died after the close"
    );
}

#[test]
fn a_test_host_waiting_for_its_debugger_is_attached_to() {
    let Some(adapter) = adapter() else { return };
    let Some(packages) = std::env::var_os("WEEP_TEST_NUGET_PACKAGES").map(PathBuf::from) else {
        eprintln!(
            "skipped: WEEP_TEST_NUGET_PACKAGES names no folder of test packages (weep-run's \
             testing::dotnet tests say how to prime one)"
        );
        return;
    };
    let version = |package: &str| -> Option<String> {
        let mut versions: Vec<String> = std::fs::read_dir(packages.join(package))
            .ok()?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        versions.sort_by_key(|v| {
            v.split(['.', '-'])
                .map(|p| p.parse::<u64>().unwrap_or(0))
                .collect::<Vec<_>>()
        });
        versions.pop()
    };
    let (Some(sdk), Some(xunit), Some(runner)) = (
        version("microsoft.net.test.sdk"),
        version("xunit"),
        version("xunit.runner.visualstudio"),
    ) else {
        eprintln!("skipped: {} lacks xUnit's packages", packages.display());
        return;
    };
    let (_dir, root) = folder();
    let csproj = format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework><IsPackable>false</IsPackable></PropertyGroup><ItemGroup><PackageReference Include=\"Microsoft.NET.Test.Sdk\" Version=\"{sdk}\" /><PackageReference Include=\"xunit\" Version=\"{xunit}\" /><PackageReference Include=\"xunit.runner.visualstudio\" Version=\"{runner}\" /></ItemGroup></Project>"
    );
    // The primed folder as the packages folder, as rung 3's tests do.
    let nuget = [("NUGET_PACKAGES", packages.as_path())];
    project_with(
        &root,
        "XTests",
        "csproj",
        &csproj,
        &[("Tests.cs", TESTS)],
        &nuget,
    );
    let source = root.join("XTests").join("Tests.cs");
    let mut cmd = std::process::Command::new("dotnet");
    cmd.args([
        "test",
        "--no-restore",
        "--disable-build-servers",
        "--filter",
        "FullyQualifiedName=Demo.X.MathTests.Adds",
        "--logger",
        "console;verbosity=normal",
    ])
    .current_dir(root.join("XTests"))
    .env("NUGET_PACKAGES", &packages)
    .env(dotnet::HOST_DEBUG, "1")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::piped());
    for (k, v) in weep_toolchain::dotnet::environment_at(&root) {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let mut child = Reaped(cmd.spawn().unwrap());
    let (tx, lines) = channel::<String>();
    let out = child.0.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let mut seen = Vec::new();
    let pid = loop {
        let line = lines
            .recv_timeout(TIMEOUT)
            .unwrap_or_else(|_| panic!("the host never named itself: {seen:#?}"));
        if let Some(pid) = dotnet::host_pid(&line) {
            break pid;
        }
        seen.push(line);
    };
    let start = dotnet::attach_pid("Adds", pid, &root, false);
    let mut s = Session::start(
        &adapter,
        start,
        vec![(source.clone(), vec![at(TEST_LINE)])],
        &[],
    );
    let (reason, thread, _) = s.stopped().expect("the test's breakpoint");
    assert_eq!(reason, "breakpoint");
    let frames = s.frames(thread);
    assert_eq!(frames[0].name, "Demo.X.MathTests.Adds()");
    assert_eq!(frames[0].line, TEST_LINE);
    assert_eq!(value(&s.locals(frames[0].id), "a"), "1");
    s.resume(thread);
    assert!(s.stopped().is_none());
    // The run goes on to its result.
    let deadline = Instant::now() + TIMEOUT;
    let mut rest = Vec::new();
    while Instant::now() < deadline {
        match lines.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => rest.push(line),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
    }
    assert!(
        rest.iter()
            .any(|l| l.contains("Passed Demo.X.MathTests.Adds")),
        "{rest:#?}"
    );
    assert_eq!(child.0.wait().unwrap().code(), Some(0));
}

/// Stop on a debugged test run (2026-12-24, `debugger.rs`' `stop_ends`):
/// the session ends the `dotnet test` it started beside itself as
/// `weep_run::Run::kill` does (SIGTERM, then SIGCONT, to its group) and
/// then says `disconnect` to netcoredbg, which only detaches from the
/// test host it was attached to. The host, stopped at a breakpoint, must
/// go with its run, and nothing of the run may stay.
#[cfg(target_os = "linux")]
#[test]
fn stopping_a_debugged_test_run_ends_the_run_and_its_host() {
    use std::os::unix::process::CommandExt;
    let Some(adapter) = adapter() else { return };
    let Some(packages) = std::env::var_os("WEEP_TEST_NUGET_PACKAGES").map(PathBuf::from) else {
        eprintln!("skipped: WEEP_TEST_NUGET_PACKAGES names no folder of test packages");
        return;
    };
    let version = |package: &str| -> Option<String> {
        let mut versions: Vec<String> = std::fs::read_dir(packages.join(package))
            .ok()?
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        versions.sort_by_key(|v| {
            v.split(['.', '-'])
                .map(|p| p.parse::<u64>().unwrap_or(0))
                .collect::<Vec<_>>()
        });
        versions.pop()
    };
    let (Some(sdk), Some(xunit), Some(runner)) = (
        version("microsoft.net.test.sdk"),
        version("xunit"),
        version("xunit.runner.visualstudio"),
    ) else {
        eprintln!("skipped: {} lacks xUnit's packages", packages.display());
        return;
    };
    let (_dir, root) = folder();
    let csproj = format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework><IsPackable>false</IsPackable></PropertyGroup><ItemGroup><PackageReference Include=\"Microsoft.NET.Test.Sdk\" Version=\"{sdk}\" /><PackageReference Include=\"xunit\" Version=\"{xunit}\" /><PackageReference Include=\"xunit.runner.visualstudio\" Version=\"{runner}\" /></ItemGroup></Project>"
    );
    let nuget = [("NUGET_PACKAGES", packages.as_path())];
    project_with(
        &root,
        "XTests",
        "csproj",
        &csproj,
        &[("Tests.cs", TESTS)],
        &nuget,
    );
    let source = root.join("XTests").join("Tests.cs");
    // The line WEEP's row makes: no `--disable-build-servers`.
    let mut cmd = std::process::Command::new("dotnet");
    cmd.args([
        "test",
        "--no-restore",
        "--filter",
        "FullyQualifiedName=Demo.X.MathTests.Adds",
        "--logger",
        "console;verbosity=normal",
    ])
    .current_dir(root.join("XTests"))
    .env("NUGET_PACKAGES", &packages)
    .env(dotnet::HOST_DEBUG, "1")
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::piped())
    // A group of its own, as a run of WEEP's is a session of its own.
    .process_group(0);
    for (k, v) in weep_toolchain::dotnet::environment_at(&root) {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    let mut child = Reaped(cmd.spawn().unwrap());
    let group = child.0.id();
    let (tx, lines) = channel::<String>();
    let out = child.0.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            let _ = tx.send(line);
        }
    });
    let mut seen = Vec::new();
    let pid = loop {
        let line = lines
            .recv_timeout(TIMEOUT)
            .unwrap_or_else(|_| panic!("the host never named itself: {seen:#?}"));
        if let Some(pid) = dotnet::host_pid(&line) {
            break pid;
        }
        seen.push(line);
    };
    let start = dotnet::attach_pid("Adds", pid, &root, false);
    let mut s = Session::start(&adapter, start, vec![(source, vec![at(TEST_LINE)])], &[]);
    let (reason, _, _) = s.stopped().expect("the test's breakpoint");
    assert_eq!(reason, "breakpoint");
    assert!(!gone(pid));
    // Stop: the run's group first, then the adapter's detach.
    let status = |args: &[&str]| {
        std::process::Command::new("kill")
            .args(args)
            .status()
            .unwrap()
    };
    status(&["-TERM", "--", &format!("-{group}")]);
    status(&["-CONT", "--", &format!("-{group}")]);
    s.client.stop();
    s.next("the end", |e| matches!(e, Event::Terminated).then_some(()));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !gone(pid) || child.0.try_wait().unwrap().is_none() {
        assert!(
            Instant::now() < deadline,
            "after Stop: the test host gone: {}, `dotnet test` ended: {}",
            gone(pid),
            child.0.try_wait().unwrap().is_some()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    // Nothing of the run's group is left (a build node, the compiler's
    // server, the collector).
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let left = group_members(group);
        if left.is_empty() {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "left running after Stop: {left:#?}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The live processes of a process group, each as its command line.
#[cfg(target_os = "linux")]
fn group_members(group: u32) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir("/proc").unwrap().flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        // After the name's `)`: the state, the parent, the group.
        let Some(rest) = stat.rsplit(')').next() else {
            continue;
        };
        let mut fields = rest.split_whitespace();
        let state = fields.next().unwrap_or("");
        let pgrp = fields.nth(1).and_then(|g| g.parse::<u32>().ok());
        if state != "Z" && pgrp == Some(group) {
            let line = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
            found.push(format!(
                "{pid}: {}",
                String::from_utf8_lossy(&line).replace('\0', " ")
            ));
        }
    }
    found
}

/// Whether a process is gone (or a zombie no one reaped yet).
#[cfg(target_os = "linux")]
fn gone(pid: u32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Err(_) => true,
        Ok(stat) => stat
            .rsplit(')')
            .next()
            .is_some_and(|rest| rest.trim_start().starts_with('Z')),
    }
}

/// Whether a process is gone (Windows: no longer running).
#[cfg(windows)]
fn gone(pid: u32) -> bool {
    !weep_toolchain::job::alive(pid)
}

#[cfg(any(target_os = "linux", windows))]
#[test]
fn a_killed_session_takes_the_program_it_launched_with_it() {
    let Some(adapter) = adapter() else { return };
    let (_dir, root) = folder();
    let dll = project(&root, "Loop", "csproj", EXE, &[("Program.cs", LOOP)]);
    let source = root.join("Loop").join("Program.cs");
    let pid_file = root.join("loop.pid");
    let mut launch = Launch::new("Loop", &dll, &root);
    launch.args = vec![pid_file.display().to_string()];
    let mut s = Session::start(
        &adapter,
        dotnet::launch(&launch),
        vec![(source, vec![at(TICK_LINE)])],
        &[],
    );
    s.stopped().expect("the breakpoint");
    let pid: u32 = std::fs::read_to_string(&pid_file)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(!gone(pid));
    // Killed as WEEP kills a session it drops (a closed window, its end).
    s.client.kill();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !gone(pid) {
        assert!(Instant::now() < deadline, "the program outlived netcoredbg");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A folder as the .NET tools name it: links resolved (macOS's temporary
/// folder sits behind one), without the `\\?\` Windows resolves to, which
/// MSBuild takes for a relative path (`MSB4019` on `\\%3f\C:\…`).
fn resolved(dir: &Path) -> PathBuf {
    let path = std::fs::canonicalize(dir).unwrap();
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => path,
    }
}
