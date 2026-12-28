//! netcoredbg's configurations (the C# and F# pack's rung 4,
//! `docs/csharp.md`, decision 3): what `launch` and `attach` take for a
//! built .NET program, a test host waiting for its debugger and a running
//! process, as [`Start`]s. netcoredbg 3.1.3 (MIT, Samsung's) is the one open
//! .NET adapter; it speaks DAP on its pipes with `--interpreter=vscode`,
//! as lldb-dap does, so nothing here is a server. The option names are
//! its own (the `coreclr` type of VS Code's form); each was tried against
//! the real adapter (`tests/dotnet.rs`, netcoredbg 3.1.3 with the .NET SDK
//! 10.0.404).
//!
//! What it does (checked): conditional and function breakpoints, the
//! exception filters `all` (every exception thrown) and `user-unhandled`
//! (an exception user code does not handle), with an exception that
//! nothing handles stopping whatever the filters; exception info, set
//! variable and expression, terminate. What it lacks: hit counts and log
//! points (the client keeps them, `emulate.rs`), data breakpoints, set next
//! statement, smart step into, restart frame, modules and loaded sources as
//! requests, disassembly and memory; interpolated strings in an evaluation
//! (`$"..."`: "not implemented"); F# expressions (it evaluates C#'s syntax,
//! which a simple F# expression shares). Its `stopped` events name no
//! `hitBreakpointIds`.
//!
//! A program is launched as `dotnet <assembly> <args>`: the host the
//! workspace's toolchain chooses (`weep_toolchain::dotnet`), the assembly
//! its project's build left (`weep_run::dotnet`'s debug build). A test is
//! debugged the way the test platform has for it: `dotnet test` with
//! `VSTEST_HOST_DEBUG=1`, whose test host prints its process id and waits
//! for a debugger ([`host_pid`]), then an attach to that process.
//!
//! WEEP downloads nothing unasked: netcoredbg is found on `PATH`, else in
//! WEEP's adapters folder where the user's click put its pinned release
//! (`install.rs`), else said with both ([`missing`]).

use crate::{AdapterCommand, Configuration, Start};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// netcoredbg's `type`.
pub const CORECLR: &str = "coreclr";

/// The argument that makes netcoredbg speak DAP on its pipes.
pub const INTERPRETER: &str = "--interpreter=vscode";

/// A built .NET program to launch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The session's name (the configuration's).
    pub name: String,
    /// The assembly the build made (`bin/Debug/<tfm>/<name>.dll`).
    pub assembly: PathBuf,
    /// The program's arguments.
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// The row's environment, over WEEP's .NET environment.
    pub env: Vec<(String, String)>,
    pub stop_at_entry: bool,
    /// netcoredbg's `justMyCode`: stepping and exception stops keep to the
    /// user's code. The app gives it `weep.debugger.skipDependenciesInStepping`
    /// (off by default), as for Python, Rust and JavaScript.
    pub just_my_code: bool,
}

impl Launch {
    pub fn new(name: &str, assembly: &Path, cwd: &Path) -> Launch {
        Launch {
            name: name.to_string(),
            assembly: assembly.to_path_buf(),
            args: Vec::new(),
            cwd: cwd.to_path_buf(),
            env: Vec::new(),
            stop_at_entry: false,
            just_my_code: false,
        }
    }
}

fn common(request: &str, name: &str, just_my_code: bool) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("type".into(), json!(CORECLR));
    m.insert("request".into(), json!(request));
    m.insert("name".into(), json!(name));
    m.insert("justMyCode".into(), json!(just_my_code));
    // Stepping over properties and operators as VS Code's C# debugger does.
    m.insert("enableStepFiltering".into(), json!(true));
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

/// The debuggee's environment: WEEP's .NET environment for `cwd` (no
/// telemetry, no first-run work, Hot Reload's hooks taken away, the chosen
/// install as `DOTNET_ROOT`), the row's over it. A variable WEEP takes
/// away is set empty, which the runtime reads as unset.
pub fn environment(cwd: &Path, row: &[(String, String)]) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = weep_toolchain::environment_of_at("dotnet", cwd)
        .into_iter()
        .map(|(name, value)| (name, value.unwrap_or_default()))
        .collect();
    for (k, v) in row {
        env.retain(|(ok, _)| ok != k);
        env.push((k.clone(), v.clone()));
    }
    env
}

/// The `dotnet` host a program in `dir` runs under: the install the
/// workspace's toolchain chose, first on the `PATH` it hands its processes,
/// else the `dotnet` on WEEP's `PATH`, else the bare name for netcoredbg
/// to look up.
pub fn host(dir: &Path) -> PathBuf {
    let resolved = weep_toolchain::resolve(Path::new("dotnet"), &[] as &[&str], dir);
    if resolved.program.is_absolute() {
        return resolved.program;
    }
    let path = resolved
        .env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.clone())
        .or_else(|| std::env::var_os("PATH"));
    weep_toolchain::find_on("dotnet", path.as_deref()).unwrap_or_else(|| PathBuf::from("dotnet"))
}

/// `launch` of a built program: `dotnet <assembly> <args>` under the
/// debugger, its output arriving as `output` events.
pub fn launch(launch: &Launch) -> Start {
    let mut m = common("launch", &launch.name, launch.just_my_code);
    m.insert("program".into(), json!(host(&launch.cwd)));
    let mut args = vec![launch.assembly.display().to_string()];
    args.extend(launch.args.iter().cloned());
    m.insert("args".into(), json!(args));
    m.insert("cwd".into(), json!(launch.cwd));
    let env: Map<String, Value> = environment(&launch.cwd, &launch.env)
        .into_iter()
        .map(|(k, v)| (k, json!(v)))
        .collect();
    m.insert("env".into(), Value::Object(env));
    m.insert("stopAtEntry".into(), json!(launch.stop_at_entry));
    configured(false, m, &launch.cwd)
}

/// `attach` to a running .NET process by its id (a program, a test host
/// waiting for its debugger). No `ptrace` is involved: the debugger
/// reaches the runtime through the pipes the runtime makes in its
/// temporary folder, so the process must have been started with the
/// `TMPDIR` netcoredbg has ([`adapter_environment`]): any process WEEP
/// started, and one started outside WEEP with the same `TMPDIR`.
pub fn attach_pid(name: &str, pid: u32, cwd: &Path, just_my_code: bool) -> Start {
    let mut m = common("attach", name, just_my_code);
    m.insert("processId".into(), json!(pid));
    configured(true, m, cwd)
}

/// The variable that makes VSTest's test host wait for a debugger: it
/// prints its process id ([`host_pid`]) and goes on once one attached.
pub const HOST_DEBUG: &str = "VSTEST_HOST_DEBUG";

/// The test host's process id, from the line it prints when
/// [`HOST_DEBUG`] is set: "Process Id: 4242, Name: dotnet" (VSTest 18.13,
/// seen; the line before it says "Host debugging is enabled").
pub fn host_pid(line: &str) -> Option<u32> {
    let rest = line.trim_start().strip_prefix("Process Id:")?;
    let digits: String = rest
        .trim_start()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|pid| *pid != 0)
}

/// Whether a running process is a .NET program: the `dotnet` host by its
/// name, or any program with the runtime loaded (on Linux `libcoreclr.so`
/// in the process's maps, on Windows `coreclr.dll` among its modules), an
/// apphost named as its project among them. On macOS an apphost is known by
/// its files ([`is_apphost`]): asking for every region mapped by every
/// process the attach dialog lists would be slow. One published as a single
/// file has none beside it and is not known there.
pub fn is_dotnet(process: &str, pid: u32) -> bool {
    let file = process
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(process)
        .to_ascii_lowercase();
    if file == "dotnet" || file == "dotnet.exe" {
        return true;
    }
    if cfg!(target_os = "linux") {
        if let Ok(maps) = std::fs::read_to_string(format!("/proc/{pid}/maps")) {
            return maps_hold_runtime(&maps);
        }
    }
    // Windows: a program's apphost (`Loop.exe`) has the runtime's
    // `coreclr.dll` loaded.
    #[cfg(windows)]
    if weep_toolchain::job::has_module(pid, "coreclr.dll") {
        return true;
    }
    #[cfg(target_os = "macos")]
    let apphost = crate::go::process_image(pid).is_some_and(|exe| is_apphost(&exe));
    #[cfg(not(target_os = "macos"))]
    let apphost = false;
    apphost
}

/// Whether the program `exe` is a .NET project's apphost: its assembly and
/// the `runtimeconfig.json` its host reads lie beside it under its name.
#[cfg(target_os = "macos")]
fn is_apphost(exe: &Path) -> bool {
    let beside = |suffix: &str| {
        let mut path = exe.as_os_str().to_owned();
        path.push(suffix);
        Path::new(&path).is_file()
    };
    beside(".runtimeconfig.json") && beside(".dll")
}

/// Whether a `/proc/<pid>/maps` text has the .NET runtime mapped.
fn maps_hold_runtime(maps: &str) -> bool {
    maps.lines()
        .any(|l| l.trim_end().ends_with("/libcoreclr.so"))
}

/// An evaluation's failure as WEEP says it: netcoredbg compiles every
/// expression as C# (an F# one fails with C#'s errors, `error CS1525:
/// Invalid expression term '>'` for `x |> string`, seen), and has no
/// interpolated strings (`$"..."`: "InterpolatedStringText not
/// implemented!", seen). `frame` is the stopped frame's source file.
/// The adapter's own words follow WEEP's (estimate: the words).
pub fn evaluation_error(message: &str, frame: Option<&Path>) -> String {
    let message = message.trim_end();
    let fsharp = frame
        .and_then(|f| f.extension())
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e, "fs" | "fsi" | "fsx" | "fsscript"));
    if fsharp && message.contains("error CS") {
        return format!(
            "netcoredbg evaluates C# expressions, not F#: write it as C# (x * 2, \
             list.Length, s.ToUpper()). {message}"
        );
    }
    if message.contains("InterpolatedString") && message.contains("not implemented") {
        return format!("netcoredbg cannot evaluate interpolated strings ($\"...\"). {message}");
    }
    message.to_string()
}

/// netcoredbg's warning, on its standard error and with no line end, for
/// every optimized assembly a process loads under Just My Code: "You are
/// debugging a Release build of System.Private.CoreLib.dll. Using Just My
/// Code with Release builds using compiler optimizations results in a
/// degraded debugging experience (e.g. breakpoints will not be hit)." A
/// test host loads a dozen of the test platform's (seen, and seen with
/// `justMyCode` false on an attach): run together on one line, they hid
/// the test's own output. The client drops them; the user's own Release
/// build is the one case they would tell of, and its breakpoints say it.
pub fn is_release_warning(text: &str) -> bool {
    text.trim_start()
        .starts_with("You are debugging a Release build of ")
        && text.contains("Using Just My Code with Release builds")
}

// ---- the adapter ---------------------------------------------------------------------

/// The environment netcoredbg starts with: WEEP's .NET environment for a
/// process in `dir` (the workspace's chosen install as `DOTNET_ROOT`; a
/// short `TMPDIR` where the inherited one is too long for .NET's sockets,
/// the same one the debuggees get, so the runtime's debugger pipes meet).
pub(crate) fn adapter_environment(cmd: &mut std::process::Command, dir: Option<&Path>) {
    let env = match dir {
        Some(dir) => weep_toolchain::dotnet::environment_at(dir),
        None => weep_toolchain::dotnet::environment(),
    };
    for (name, value) in env {
        match value {
            Some(value) => cmd.env(name, value),
            None => cmd.env_remove(name),
        };
    }
}

/// netcoredbg: `netcoredbg` on `PATH` (nixpkgs' and the distributions'),
/// else the pinned release in WEEP's adapters folder `own`. `None`: not
/// on this machine.
pub fn find(own: Option<&Path>) -> Option<AdapterCommand> {
    let program = crate::find_on_path("netcoredbg").or_else(|| {
        let own = own?;
        crate::install::netcoredbg_release()?.installed(own)
    })?;
    Some(AdapterCommand {
        name: crate::adapters::NETCOREDBG.into(),
        program,
        args: vec![INTERPRETER.to_string()],
        server: false,
    })
}

/// What to say where [`find`] found nothing: where it is looked for, and
/// what brings it; on a system WEEP has no release pinned for, that it is
/// the user's to put on `PATH` (estimate: the words).
pub fn missing() -> String {
    missing_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub(crate) fn missing_for(os: &str, arch: &str) -> String {
    match crate::install::netcoredbg_release_for(os, arch) {
        Some(r) => format!(
            "Debugging C# and F# needs netcoredbg, Samsung's open .NET debugger: netcoredbg on \
             PATH, or its release {} in WEEP's adapters folder ({}).",
            r.version, r.url
        ),
        None => format!(
            "Debugging C# and F# needs netcoredbg, Samsung's open .NET debugger, which has no \
             release for {os} on {arch}: netcoredbg built from its sources and put on PATH."
        ),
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
    fn a_launch_runs_the_assembly_under_the_dotnet_host() {
        let mut l = Launch::new("App", Path::new("/w/App/bin/App.dll"), Path::new("/w/App"));
        l.args = vec!["one".into(), "two".into()];
        l.env = vec![("WHO".into(), "me".into())];
        let start = launch(&l);
        assert_eq!(start.cwd(), Some(Path::new("/w/App")));
        let (attach, a) = arguments(start);
        assert!(!attach);
        assert_eq!(a["type"], json!("coreclr"));
        assert_eq!(a["request"], json!("launch"));
        let program = a["program"].as_str().unwrap();
        assert!(
            Path::new(program)
                .file_stem()
                .is_some_and(|f| f == "dotnet"),
            "{program}"
        );
        assert_eq!(a["args"], json!(["/w/App/bin/App.dll", "one", "two"]));
        assert_eq!(a["cwd"], json!("/w/App"));
        assert_eq!(a["env"]["WHO"], json!("me"));
        // WEEP's .NET environment under the row's.
        assert_eq!(a["env"]["DOTNET_CLI_TELEMETRY_OPTOUT"], json!("1"));
        assert_eq!(a["justMyCode"], json!(false));
        assert_eq!(a["stopAtEntry"], json!(false));
    }

    #[test]
    fn an_attach_names_the_process() {
        let (attach, a) = arguments(attach_pid("tests", 4242, Path::new("/w"), true));
        assert!(attach);
        assert_eq!(a["request"], json!("attach"));
        assert_eq!(a["processId"], json!(4242));
        assert_eq!(a["justMyCode"], json!(true));
    }

    #[test]
    fn the_test_hosts_line_names_its_process() {
        assert_eq!(host_pid("Process Id: 3063673, Name: dotnet"), Some(3063673));
        assert_eq!(host_pid("  Process Id: 12, Name: testhost"), Some(12));
        assert_eq!(
            host_pid("Host debugging is enabled. Please attach debugger to testhost process to continue."),
            None
        );
        assert_eq!(host_pid("Process Id: , Name: x"), None);
        assert_eq!(host_pid("Passed Process Id: 3"), None);
    }

    #[test]
    fn a_dotnet_process_is_known_by_its_host_or_its_runtime() {
        assert!(is_dotnet("dotnet", 1));
        assert!(is_dotnet("/usr/share/dotnet/dotnet", 1));
        assert!(is_dotnet("C:\\Program Files\\dotnet\\dotnet.exe", 1));
        assert!(!is_dotnet("dotnet-script-but-not", u32::MAX));
        let maps = "7f00-7f01 r-xp 00000000 00:1f 123 /usr/share/dotnet/shared/Microsoft.NETCore.App/10.0.1/libcoreclr.so\n";
        assert!(maps_hold_runtime(maps));
        assert!(!maps_hold_runtime(
            "7f00-7f01 r-xp 0 0 0 /usr/lib/libc.so.6\n"
        ));
        // WEEP's own process has no runtime.
        assert!(!is_dotnet("weep", std::process::id()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_apphost_is_known_by_the_files_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        // A project's name may hold dots.
        let exe = dir.path().join("My.App");
        std::fs::write(&exe, "").unwrap();
        assert!(!is_apphost(&exe));
        std::fs::write(dir.path().join("My.App.dll"), "").unwrap();
        assert!(!is_apphost(&exe));
        std::fs::write(dir.path().join("My.App.runtimeconfig.json"), "{}").unwrap();
        assert!(is_apphost(&exe));
    }

    #[test]
    fn what_netcoredbg_cannot_evaluate_is_said() {
        let fs = Path::new("/w/Program.fs");
        let cs = Path::new("/w/Program.cs");
        let csharp = "error CS1525: Invalid expression term '>'\n";
        let said = evaluation_error(csharp, Some(fs));
        assert!(
            said.starts_with("netcoredbg evaluates C# expressions, not F#"),
            "{said}"
        );
        assert!(said.ends_with("term '>'"), "{said}");
        assert!(!said.contains("  "), "{said}");
        assert_eq!(evaluation_error(csharp, Some(cs)), csharp.trim_end());
        assert_eq!(evaluation_error(csharp, None), csharp.trim_end());
        let interpolated =
            "NetCoreDbg.Evaluation+SyntaxKindNotImplementedException: InterpolatedStringText not implemented!";
        assert!(evaluation_error(interpolated, Some(cs))
            .starts_with("netcoredbg cannot evaluate interpolated strings"));
        assert_eq!(
            evaluation_error("x is not defined", Some(fs)),
            "x is not defined"
        );
    }

    #[test]
    fn the_release_builds_warnings_are_known() {
        assert!(is_release_warning("You are debugging a Release build of testhost.dll. Using Just My Code with Release builds using compiler optimizations results in a degraded debugging experience (e.g. breakpoints will not be hit)."));
        assert!(!is_release_warning("You are debugging a Release build"));
        assert!(!is_release_warning(
            "Unhandled exception. System.ArgumentException"
        ));
    }

    #[test]
    fn a_missing_netcoredbg_is_said_with_what_brings_it() {
        let linux = missing_for("linux", "x86_64");
        assert!(linux.contains("netcoredbg on PATH"), "{linux}");
        assert!(linux.contains("3.1.3-1062"), "{linux}");
        assert!(linux.contains("netcoredbg-linux-amd64.tar.gz"), "{linux}");
        let mac = missing_for("macos", "aarch64");
        assert!(mac.contains("netcoredbg on PATH"), "{mac}");
        assert!(mac.contains("3.2.0-1092/netcoredbg-osx-arm64.zip"), "{mac}");
        let arm = missing_for("windows", "aarch64");
        assert!(arm.contains("no release for windows on aarch64"), "{arm}");
    }
}
