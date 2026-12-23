//! debugpy's configurations (Python pack, rung 4): what `launch` and
//! `attach` take for a Python file, a module, a test run, a process and a
//! debuggee listening for its client, as [`Start`]s. The option names are
//! debugpy's (its adapter's `clients.py` and launcher's `handlers.py`);
//! each was tried against the real adapter (`tests/python.rs`, debugpy
//! 1.8.20 on Python 3.13).
//!
//! The adapter is `<interpreter> -m debugpy.adapter` on its pipes, as
//! lldb-dap is, not a server as js-debug is. Its children need no server
//! of WEEP's making: whatever its first link, debugpy's adapter listens on
//! 127.0.0.1 for more clients, and a child process (`subProcess`: a
//! `subprocess` or `multiprocessing` child, whose debugpy connects back to
//! the adapter) is announced with the protocol's `startDebugging` (its
//! custom `debugpyAttach` event only to a client without that
//! capability), whose configuration is an `attach` naming that listener in
//! `connect` with the child's `subProcessId`. The session tree opens a TCP
//! connection there for it (`tree.rs`). And the cleanup is debugpy's own:
//! its launcher starts the debuggee in a process group of its own and kills
//! that group when the adapter's link closes, which a stdio adapter's does
//! when WEEP closes its pipes, however WEEP ends; a server's process group
//! killed whole would take the launcher with it before it could.
//!
//! The interpreter is the workspace's ([`interpreter`]): the debuggee's
//! packages are its, and so must debugpy be. WEEP installs nothing: a
//! missing debugpy is said with the line that installs it into that
//! environment ([`missing`]).

use crate::{AdapterCommand, Configuration, Start};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// debugpy's `type`.
pub const PYTHON: &str = "python";

/// The folder of WEEP's adapters folder a debugpy put there by hand
/// (`pip install --target <adapters>/debugpy debugpy`) is looked for in.
pub const OWN_FOLDER: &str = "debugpy";

/// How long the probe that asks an interpreter to import debugpy may take
/// (estimate: a cold start of Python with a large `site-packages`).
const PROBE_TIMEOUT: Duration = Duration::from_secs(10);

/// What a launch runs: a file (`program`) or a module (`module`, as
/// `python -m`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    File(PathBuf),
    Module(String),
}

/// A Python program to launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The session's name (the configuration's).
    pub name: String,
    pub target: Target,
    /// The program's arguments.
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The row's environment, over the toolchain's (the chosen
    /// environment's `VIRTUAL_ENV` and `PATH`, added here).
    pub env: Vec<(String, String)>,
    /// The interpreter (`python`); `None`: the workspace's for
    /// [`Launch::cwd`] ([`interpreter`]).
    pub python: Option<PathBuf>,
    pub stop_on_entry: bool,
    /// debugpy's `justMyCode`: stepping and exception stops keep to the
    /// user's code, the standard library and installed packages left out.
    /// The app gives it `weep.debugger.skipDependenciesInStepping` (off by
    /// default, as for Rust and JavaScript), the step filter every
    /// debugger of WEEP's shares.
    pub just_my_code: bool,
    /// `console: integratedTerminal`: debugpy asks the client to start its
    /// launcher in a terminal (`runInTerminal`, [`crate::Event::RunInTerminal`],
    /// answered as lldb-dap's is). Off: `internalConsole`, the program's
    /// output arriving as the protocol's `output` events.
    pub run_in_terminal: bool,
}

impl Launch {
    /// A launch of `target` in `cwd` with debugpy's and WEEP's defaults.
    pub fn new(name: &str, target: Target, cwd: &Path) -> Launch {
        Launch {
            name: name.to_string(),
            target,
            args: Vec::new(),
            cwd: cwd.to_path_buf(),
            env: Vec::new(),
            python: None,
            stop_on_entry: false,
            just_my_code: true,
            run_in_terminal: false,
        }
    }
}

/// The options every start of WEEP's shares: the type, the name, and what
/// the debugger keeps to.
fn common(request: &str, name: &str, just_my_code: bool) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("type".into(), json!(PYTHON));
    m.insert("request".into(), json!(request));
    m.insert("name".into(), json!(name));
    m.insert("justMyCode".into(), json!(just_my_code));
    // A function's return value shown among the locals after a step out
    // of it, as PyCharm shows it.
    m.insert("showReturnValue".into(), json!(true));
    // Child processes debugged too (`tree.rs`).
    m.insert("subProcess".into(), json!(true));
    m
}

fn configured(attach: bool, arguments: Map<String, Value>, cwd: &Path) -> Start {
    Start::Configured(Configuration {
        attach,
        arguments: Value::Object(arguments),
        cwd: cwd.to_path_buf(),
        before: Vec::new(),
        address: None,
    })
}

/// The debuggee's environment: the toolchain's for `cwd` (the chosen
/// environment's variables and `PATH`), the row's over it, and
/// `PYTHONUNBUFFERED` unless the row says, so that what the program prints
/// arrives as it prints it, not when a pipe's buffer fills (PyCharm's
/// default for its runs too).
pub fn environment(cwd: &Path, row: &[(String, String)]) -> Vec<(String, String)> {
    let resolved = weep_toolchain::resolve(Path::new("python"), &[] as &[&str], cwd);
    let mut env: Vec<(String, String)> = resolved
        .env
        .into_iter()
        .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
        .collect();
    for (k, v) in row {
        env.retain(|(ok, _)| ok != k);
        env.push((k.clone(), v.clone()));
    }
    if !env.iter().any(|(k, _)| k == "PYTHONUNBUFFERED") {
        env.push(("PYTHONUNBUFFERED".into(), "1".into()));
    }
    env
}

/// `launch` of a file or a module. Its output arrives as `output` events
/// (`internalConsole`), unless it runs in a terminal; child processes are
/// debugged too.
pub fn launch(launch: &Launch) -> Start {
    let mut m = common("launch", &launch.name, launch.just_my_code);
    match &launch.target {
        Target::File(path) => m.insert("program".into(), json!(path)),
        Target::Module(module) => m.insert("module".into(), json!(module)),
    };
    m.insert("args".into(), json!(launch.args));
    m.insert("cwd".into(), json!(launch.cwd));
    let env: Map<String, Value> = environment(&launch.cwd, &launch.env)
        .into_iter()
        .map(|(k, v)| (k, json!(v)))
        .collect();
    m.insert("env".into(), Value::Object(env));
    let python = launch.python.clone().or_else(|| interpreter(&launch.cwd));
    if let Some(python) = python {
        m.insert("python".into(), json!([python]));
    }
    m.insert("stopOnEntry".into(), json!(launch.stop_on_entry));
    if launch.run_in_terminal {
        m.insert("console".into(), json!("integratedTerminal"));
    } else {
        // debugpy's launcher reads the pipes of such a debuggee, its
        // children's prints among them. No `redirectOutput`: it says no
        // more here, but debugpy hands it on to each child's session,
        // which then sends what the child prints a second time.
        m.insert("console".into(), json!("internalConsole"));
    }
    configured(false, m, &launch.cwd)
}

/// The test frameworks a Python test row names (Fleet's `testFramework`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestFramework {
    Pytest,
    Unittest,
}

impl TestFramework {
    /// Fleet's `testFramework` value.
    pub fn parse(name: &str) -> Option<TestFramework> {
        match name {
            "pytest" => Some(TestFramework::Pytest),
            "unittest" => Some(TestFramework::Unittest),
            _ => None,
        }
    }

    /// The module a run of it starts (`python -m <module>`).
    pub fn module(self) -> &'static str {
        match self {
            TestFramework::Pytest => "pytest",
            TestFramework::Unittest => "unittest",
        }
    }
}

/// A test run under the debugger: the framework's module launched with
/// the row's `arguments`, then the `targets` (each a test's id as the
/// framework takes it: pytest's `tests/test_a.py::test_b`, unittest's
/// `tests.test_a.Case.test_b`). `launch`'s other fields are kept, its
/// target replaced.
pub fn test_launch(
    framework: TestFramework,
    targets: &[String],
    arguments: &[String],
    base: &Launch,
) -> Start {
    let mut args = arguments.to_vec();
    args.extend(targets.iter().cloned());
    launch(&Launch {
        target: Target::Module(framework.module().to_string()),
        args,
        ..base.clone()
    })
}

/// `attach` to a running Python process by its id: debugpy injects itself
/// through gdb (lldb on macOS), which must be on `PATH` and allowed to
/// trace the process (on Linux, Yama's `ptrace_scope` 1 lets only a
/// parent trace, so a process the user did not start under WEEP must
/// allow it, or `ptrace_scope` be 0). The injected debugpy is the
/// adapter's, whose interpreter should be the process's Python version.
/// debugpy reports no child processes of a process attached this way.
/// On macOS debugpy 1.8.23 fails at it by itself (its lldb script holds
/// the thread pydevd waits for; `tests/python.rs`' `can_inject`): the
/// adapter answers "Timed out waiting for debug server to connect." after
/// a minute. [`attach_connect`] works there.
pub fn attach_pid(name: &str, pid: u32, cwd: &Path, just_my_code: bool) -> Start {
    let mut m = common("attach", name, just_my_code);
    m.insert("processId".into(), json!(pid));
    configured(true, m, cwd)
}

/// `attach` to a debuggee listening for its client (`python -m debugpy
/// --listen [host:]port ...`, or `debugpy.listen()` in the program): no
/// adapter process of WEEP's, the client's link is a TCP connection to
/// `host:port`, where the adapter the debuggee started listens (VS Code's
/// `connect`). Its children connect there too.
pub fn attach_connect(name: &str, host: &str, port: u16, cwd: &Path, just_my_code: bool) -> Start {
    let mut m = common("attach", name, just_my_code);
    m.insert("connect".into(), json!({"host": host, "port": port}));
    configured(true, m, cwd)
}

/// One of debugpy's `pathMappings`: a folder of this machine's and where
/// the debuggee has the same files (another machine's, a container's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathMapping {
    pub local_root: PathBuf,
    pub remote_root: String,
}

/// `start` (an attach or a launch) with debugpy's `pathMappings`: a
/// breakpoint in a file under a `localRoot` is set in the debuggee under
/// its `remoteRoot`, and a frame there is shown at the local file. None
/// given, the start is as it was.
pub fn with_path_mappings(start: Start, mappings: &[PathMapping]) -> Start {
    match start {
        Start::Configured(mut c) if !mappings.is_empty() => {
            let list: Vec<Value> = mappings
                .iter()
                .map(|m| {
                    json!({
                        "localRoot": m.local_root.display().to_string(),
                        "remoteRoot": m.remote_root,
                    })
                })
                .collect();
            c.arguments["pathMappings"] = Value::Array(list);
            Start::Configured(c)
        }
        other => other,
    }
}

/// The adapter of a start that needs no adapter process of WEEP's: an
/// attach by `connect` speaks to the adapter the debuggee started
/// ([`attach_connect`]), so it is debugged without a debugpy here.
pub fn link_only(start: &Start) -> Option<AdapterCommand> {
    connect_address(start)?;
    Some(AdapterCommand {
        name: crate::adapters::DEBUGPY.into(),
        program: PathBuf::new(),
        args: Vec::new(),
        server: false,
    })
}

/// The package manager's line that installs debugpy into WEEP's own
/// folder (`<own>/debugpy`, where [`adapter`] looks), for the
/// interpreter of `dir`: uv where it is on `PATH` (`uv pip install
/// --no-python-downloads --python <interpreter> --target <folder>
/// debugpy`: the wheel for that interpreter, no Python downloaded), else
/// that interpreter's own pip (`<interpreter> -m pip install
/// --disable-pip-version-check --no-input --target <folder> debugpy`).
/// What is fetched: debugpy's newest release on the package index the
/// user's uv or pip is set to (PyPI by default), one wheel, with no
/// dependency (debugpy has none). `None` without an interpreter, or with
/// neither uv nor pip.
pub fn install_command(dir: &Path, own: &Path) -> Option<crate::install::PackageInstall> {
    let python = interpreter(dir)?;
    let folder = own.join(OWN_FOLDER);
    let target = folder.display().to_string();
    let (program, args): (PathBuf, Vec<String>) = if let Some(uv) = crate::find_on_path("uv") {
        let python = python.display().to_string();
        let args = [
            "pip",
            "install",
            "--no-python-downloads",
            "--python",
            &python,
            "--target",
            &target,
            "debugpy",
        ];
        (uv, args.iter().map(|a| a.to_string()).collect())
    } else if site_packages(&python)
        .iter()
        .any(|d| d.join("pip").join("__init__.py").is_file())
    {
        let args = [
            "-m",
            "pip",
            "install",
            "--disable-pip-version-check",
            "--no-input",
            "--target",
            &target,
            "debugpy",
        ];
        (python.clone(), args.iter().map(|a| a.to_string()).collect())
    } else {
        return None;
    };
    Some(crate::install::PackageInstall {
        adapter: crate::adapters::DEBUGPY,
        program,
        args,
        env: Vec::new(),
        folder,
    })
}

/// Whether debugpy is in WEEP's own folder `own` ([`install_command`]'s).
pub fn installed_in(own: &Path) -> bool {
    own_adapter(own).is_some()
}

/// Whether a process's program is a Python interpreter, by its name
/// (`python`, `python3`, `python3.13`, `pythonw`, with or without a folder
/// and `.exe`; nixpkgs' wrapped `.python3.13-wrapped` too).
pub fn is_python(process: &str) -> bool {
    let file = process
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(process)
        .to_ascii_lowercase();
    let stem = file.strip_suffix(".exe").unwrap_or(&file);
    let stem = stem.strip_prefix('.').unwrap_or(stem);
    let stem = stem.strip_suffix("-wrapped").unwrap_or(stem);
    let Some(rest) = stem
        .strip_prefix("pythonw")
        .or_else(|| stem.strip_prefix("python"))
    else {
        return false;
    };
    // `3`, `3.13`, `3.13t` (the free-threaded build), or nothing.
    let rest = rest.strip_suffix('t').unwrap_or(rest);
    rest.is_empty()
        || rest
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
}

/// The host and port a configuration's `connect` names.
fn connect_of(configuration: &Value) -> Option<(String, u16)> {
    let connect = configuration.get("connect")?;
    let host = connect
        .get("host")
        .and_then(Value::as_str)
        .unwrap_or("127.0.0.1")
        .to_string();
    let port = u16::try_from(connect.get("port")?.as_u64()?).ok()?;
    Some((host, port))
}

/// Where the session tree connects for a child session debugpy announced
/// (`startDebugging`'s configuration names its adapter's listener).
pub(crate) fn child_address(configuration: &Value) -> Option<(String, u16)> {
    connect_of(configuration)
}

/// Where the first session's link is when it is no process of WEEP's: an
/// attach by `connect` ([`attach_connect`]).
pub(crate) fn connect_address(start: &Start) -> Option<(String, u16)> {
    match start {
        Start::Configured(c) if c.attach => {
            // A child's own attach (`subProcessId`) is the tree's, never a
            // first session's.
            if c.arguments.get("subProcessId").is_some() {
                return None;
            }
            connect_of(&c.arguments)
        }
        _ => None,
    }
}

// ---- the interpreter and its debugpy ---------------------------------------------------

/// The chosen Python toolchain's interpreter for processes in `dir`
/// (`weep_toolchain::python`: the chosen or detected one, else the first
/// interpreter on `PATH` that is no shim).
fn toolchain_interpreter(dir: &Path) -> Option<PathBuf> {
    weep_toolchain::python::interpreter(dir)
}

/// The interpreter for processes in `dir`: the workspace's chosen one,
/// else `python3`, then `python` on `PATH`. `None` when there is none.
pub fn interpreter(dir: &Path) -> Option<PathBuf> {
    // A version manager's shim or the Windows Store's stub (which says
    // Python is not installed, or opens the Store) is never run.
    let real = |p: &PathBuf| !weep_toolchain::python::is_shim(p);
    toolchain_interpreter(dir)
        .or_else(|| crate::find_on_path("python3").filter(real))
        .or_else(|| crate::find_on_path("python").filter(real))
}

/// The folders an interpreter imports installed packages from, as far as
/// its files say: `weep_toolchain::python::site_packages`, which the
/// manifest help (`weep-pyproject`) reads too.
pub use weep_toolchain::python::site_packages;

/// Whether `interpreter` can import debugpy: its package found among the
/// interpreter's [`site_packages`] without running anything, else (a
/// `PYTHONPATH`, a user site, a layout not read above) the interpreter
/// asked to import it, in its own folder (never the workspace, whose
/// files would be imported first) and within [`PROBE_TIMEOUT`].
/// An interpreter found to have debugpy is not asked again in this
/// process; one without is, the next time (the user may have installed it
/// meanwhile).
pub fn has_debugpy(interpreter: &Path) -> bool {
    static FOUND: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());
    let found = || FOUND.lock().unwrap_or_else(|e| e.into_inner());
    if found().iter().any(|p| p == interpreter) {
        return true;
    }
    let has = site_packages(interpreter)
        .iter()
        .any(|dir| dir.join("debugpy").join("__init__.py").is_file())
        || imports_debugpy(interpreter);
    if has {
        found().push(interpreter.to_path_buf());
    }
    has
}

fn imports_debugpy(interpreter: &Path) -> bool {
    let mut cmd = std::process::Command::new(interpreter);
    cmd.args(["-c", "import debugpy"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(folder) = interpreter.parent().filter(|f| f.is_dir()) {
        cmd.current_dir(folder);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::client::CREATE_NO_WINDOW);
    }
    let Ok(mut child) = cmd.spawn() else {
        return false;
    };
    let deadline = Instant::now() + PROBE_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(20));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

/// debugpy put into WEEP's own folder by hand (`<own>/debugpy/debugpy`):
/// its adapter's folder, which runs by its path on any interpreter.
fn own_adapter(own: &Path) -> Option<PathBuf> {
    let adapter = own.join(OWN_FOLDER).join("debugpy").join("adapter");
    adapter.join("__main__.py").is_file().then_some(adapter)
}

/// debugpy's adapter for the workspace that holds `dir`: its interpreter
/// with its own debugpy, else debugpy in WEEP's folder (`own`) run by that
/// interpreter; or what to say ([`missing`]).
pub fn adapter(dir: &Path, own: Option<&Path>) -> Result<AdapterCommand, String> {
    let Some(python) = interpreter(dir) else {
        return Err(missing(dir));
    };
    let args = if has_debugpy(&python) {
        vec!["-m".to_string(), "debugpy.adapter".to_string()]
    } else if let Some(folder) = own.and_then(own_adapter) {
        vec![folder.display().to_string()]
    } else {
        return Err(missing(dir));
    };
    Ok(AdapterCommand {
        name: crate::adapters::DEBUGPY.into(),
        program: python,
        args,
        server: false,
    })
}

/// What to say when [`adapter`] found nothing: no interpreter, or one
/// without debugpy, with the lines that install it into that environment
/// (estimate: the words). WEEP installs nothing unasked.
pub fn missing(dir: &Path) -> String {
    match interpreter(dir) {
        None => "Debugging Python needs a Python interpreter: none is chosen for the workspace, \
                 and neither python3 nor python is on PATH."
            .to_string(),
        Some(python) => {
            let p = python.display();
            format!(
                "Debugging Python needs debugpy in the interpreter {p}, which has none. Install \
                 it into that environment: {p} -m pip install debugpy (or uv pip install \
                 --python {p} debugpy)."
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(start: Start) -> (bool, Value) {
        match start {
            Start::Configured(c) => (c.attach, c.arguments),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_file_launch_is_debugpys() {
        let mut l = Launch::new("main", Target::File("/w/main.py".into()), Path::new("/w"));
        l.args = vec!["-v".into()];
        l.env = vec![("A".into(), "1".into())];
        l.python = Some("/w/.venv/bin/python".into());
        let start = launch(&l);
        assert_eq!(start.cwd(), Some(Path::new("/w")));
        let (attach, a) = arguments(start);
        assert!(!attach);
        assert_eq!(a["type"], json!("python"));
        assert_eq!(a["request"], json!("launch"));
        assert_eq!(a["program"], json!("/w/main.py"));
        assert_eq!(a.get("module"), None);
        assert_eq!(a["args"], json!(["-v"]));
        assert_eq!(a["cwd"], json!("/w"));
        assert_eq!(a["python"], json!(["/w/.venv/bin/python"]));
        assert_eq!(a["env"]["A"], json!("1"));
        assert_eq!(a["env"]["PYTHONUNBUFFERED"], json!("1"));
        assert_eq!(a["console"], json!("internalConsole"));
        assert_eq!(a.get("redirectOutput"), None);
        assert_eq!(a["justMyCode"], json!(true));
        assert_eq!(a["subProcess"], json!(true));
        assert_eq!(a["showReturnValue"], json!(true));
        assert_eq!(a["stopOnEntry"], json!(false));
    }

    #[test]
    fn a_module_launch_names_the_module_and_a_terminal_takes_the_output() {
        let mut l = Launch::new("m", Target::Module("pkg.tool".into()), Path::new("/w"));
        l.run_in_terminal = true;
        l.just_my_code = false;
        l.env = vec![("PYTHONUNBUFFERED".into(), "0".into())];
        let (_, a) = arguments(launch(&l));
        assert_eq!(a["module"], json!("pkg.tool"));
        assert_eq!(a.get("program"), None);
        assert_eq!(a["console"], json!("integratedTerminal"));
        assert_eq!(a.get("redirectOutput"), None);
        assert_eq!(a["justMyCode"], json!(false));
        // The row's own word stands.
        assert_eq!(a["env"]["PYTHONUNBUFFERED"], json!("0"));
    }

    #[test]
    fn a_test_run_is_the_frameworks_module_with_its_targets() {
        let base = Launch::new("t", Target::File("/unused".into()), Path::new("/w"));
        let (_, a) = arguments(test_launch(
            TestFramework::Pytest,
            &["tests/test_a.py::test_b".into()],
            &["-x".into()],
            &base,
        ));
        assert_eq!(a["module"], json!("pytest"));
        assert_eq!(a.get("program"), None);
        assert_eq!(a["args"], json!(["-x", "tests/test_a.py::test_b"]));
        assert_eq!(
            TestFramework::parse("unittest"),
            Some(TestFramework::Unittest)
        );
        assert_eq!(TestFramework::Unittest.module(), "unittest");
        assert_eq!(TestFramework::parse("nose"), None);
    }

    #[test]
    fn attaching_names_a_process_or_an_address() {
        let (attach, a) = arguments(attach_pid("p", 4242, Path::new("/w"), true));
        assert!(attach);
        assert_eq!(a["request"], json!("attach"));
        assert_eq!(a["processId"], json!(4242));
        let start = attach_connect("c", "127.0.0.1", 5678, Path::new("/w"), true);
        assert_eq!(connect_address(&start), Some(("127.0.0.1".into(), 5678)));
        let (attach, a) = arguments(start);
        assert!(attach);
        assert_eq!(a["connect"], json!({"host": "127.0.0.1", "port": 5678}));
        // A process id is the adapter's to reach; a launch has no address.
        assert_eq!(
            connect_address(&attach_pid("p", 1, Path::new("/w"), true)),
            None
        );
        let l = Launch::new("m", Target::File("/w/a.py".into()), Path::new("/w"));
        assert_eq!(connect_address(&launch(&l)), None);
    }

    #[test]
    fn a_childs_configuration_names_the_adapters_listener() {
        let child = json!({"type": "python", "subProcessId": 77, "name": "Subprocess 77",
            "connect": {"host": "127.0.0.1", "port": 40123}});
        assert_eq!(child_address(&child), Some(("127.0.0.1".into(), 40123)));
        // ... and is never taken for a first session's attach.
        let start = Start::Configured(Configuration {
            attach: true,
            arguments: child,
            cwd: PathBuf::new(),
            before: Vec::new(),
            address: None,
        });
        assert_eq!(connect_address(&start), None);
        assert_eq!(child_address(&json!({"connect": {"port": 70000}})), None);
        assert_eq!(
            child_address(&json!({"connect": {"port": 1}})),
            Some(("127.0.0.1".into(), 1))
        );
    }

    #[test]
    fn python_processes_are_known_by_their_names() {
        for name in [
            "python",
            "python3",
            "python3.13",
            "python3.13t",
            "/usr/bin/python3.12",
            "pythonw.exe",
            "C:\\Python313\\python.exe",
            ".python3.13-wrapped",
        ] {
            assert!(is_python(name), "{name}");
        }
        for name in [
            "pythonista",
            "ipython",
            "python3.",
            "node",
            "py",
            "python3-config",
        ] {
            assert!(!is_python(name), "{name}");
        }
    }

    #[test]
    fn a_virtual_environment_keeps_to_its_own_packages_unless_it_says() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base");
        let venv = dir.path().join("venv");
        for prefix in [&base, &venv] {
            std::fs::create_dir_all(prefix.join("bin")).unwrap();
            std::fs::create_dir_all(prefix.join("lib/python3.13/site-packages")).unwrap();
        }
        std::fs::write(base.join("bin/python3"), "").unwrap();
        let python = venv.join("bin/python");
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("bin/python3"), &python).unwrap();
        #[cfg(not(unix))]
        std::fs::write(&python, "").unwrap();
        std::fs::write(
            venv.join("pyvenv.cfg"),
            "include-system-site-packages = false\n",
        )
        .unwrap();
        let own = venv.join("lib/python3.13/site-packages");
        assert_eq!(site_packages(&python), vec![own.clone()]);
        #[cfg(unix)]
        {
            std::fs::write(
                venv.join("pyvenv.cfg"),
                "include-system-site-packages = true\n",
            )
            .unwrap();
            let base_packages = base
                .canonicalize()
                .unwrap()
                .join("lib/python3.13/site-packages");
            assert_eq!(site_packages(&python), vec![own.clone(), base_packages]);
        }
        // debugpy found there by its file, no process run (the interpreter
        // is an empty file).
        std::fs::create_dir_all(own.join("debugpy")).unwrap();
        std::fs::write(own.join("debugpy/__init__.py"), "").unwrap();
        assert!(has_debugpy(&python));
    }

    #[test]
    fn missing_debugpy_names_the_interpreter_and_the_install_lines() {
        let words = missing(Path::new("."));
        match interpreter(Path::new(".")) {
            Some(python) => {
                assert!(words.contains(&format!("{} -m pip install debugpy", python.display())));
                assert!(words.contains("uv pip install --python"));
            }
            None => assert!(words.contains("needs a Python interpreter")),
        }
    }

    #[test]
    fn debugpy_in_weeps_folder_runs_by_its_path() {
        let own = tempfile::tempdir().unwrap();
        assert_eq!(own_adapter(own.path()), None);
        let adapter = own.path().join("debugpy/debugpy/adapter");
        std::fs::create_dir_all(&adapter).unwrap();
        std::fs::write(adapter.join("__main__.py"), "").unwrap();
        assert_eq!(own_adapter(own.path()), Some(adapter));
    }
}
