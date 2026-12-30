//! Where the debug adapter is on this machine, and what it needs to show
//! Rust well. lldb-dap (LLVM's adapter, `lldb-vscode` before LLVM 18)
//! debugs C, C++ and Rust through LLDB; Rust's own value formatters ship
//! with the toolchain (`rust-lldb` loads them) and are loaded here through
//! the launch's `initCommands`.

use crate::AdapterCommand;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The name WEEP gives LLDB's adapter, whatever its program is called
/// (`lldb-vscode` before LLVM 18): the language table's `adapter` for the
/// languages LLDB debugs (`weep_lang`, Rust's row).
pub const LLDB_DAP: &str = "lldb-dap";

/// The adapter for a program of no language the table knows (a `command`
/// row of run.json, a process attached to): LLDB's, which debugs whatever
/// has native debug information.
pub const NATIVE: &str = LLDB_DAP;

/// vscode-js-debug (web pack): Node and the Chromium browsers, the
/// language table's `adapter` for the web languages. A server adapter
/// (`server.rs`) with a session per process (`tree.rs`).
pub const JS_DEBUG: &str = "js-debug";

/// debugpy (Python pack): the language table's `adapter` for Python. An
/// adapter on its pipes, run by the workspace's interpreter, whose child
/// processes are sessions reached at the address it names (`python.rs`,
/// `tree.rs`).
pub const DEBUGPY: &str = "debugpy";

/// netcoredbg (the C# and F# pack): the language table's `adapter` for C#
/// and F#. An adapter on its pipes (`dotnet.rs`).
pub const NETCOREDBG: &str = "netcoredbg";

/// Delve (the Go pack): the language table's `adapter` for Go. `dlv dap`
/// listens on a socket and serves one session; WEEP starts it for each
/// session and speaks to it there (`go.rs`, `tree.rs`).
pub const DLV: &str = "dlv";

/// java-debug (the Java and Kotlin pack): the language table's `adapter`
/// for Java. No program of its own: a plugin JDT LS loads at its start
/// (the server row's `bundles`), whose command opens a DAP server and
/// gives its port (`jvm.rs`). Found is its jar.
pub const JAVA_DEBUG: &str = "java-debug";

/// The adapter the language table names (`weep_lang::Language::adapter`),
/// where it is on this machine. `None` when it is not installed, or the
/// name is none WEEP knows.
pub fn find(name: &str) -> Option<AdapterCommand> {
    find_in(name, None)
}

/// [`find`], with WEEP's own adapters folder (`adapters/` in its config
/// folder) looked in after `PATH`: where an adapter installed on the
/// user's click is (`install.rs`).
pub fn find_in(name: &str, own: Option<&Path>) -> Option<AdapterCommand> {
    let dir = std::env::current_dir().unwrap_or_default();
    find_at(name, own, &dir)
}

/// [`find_in`] for a debuggee in `dir` (the workspace's root): an adapter
/// that runs on the workspace's own toolchain is found with it. debugpy's
/// is the workspace's interpreter, which must have debugpy
/// (`python::adapter`); the others are the machine's, wherever `dir` is.
pub fn find_at(name: &str, own: Option<&Path>, dir: &Path) -> Option<AdapterCommand> {
    match name {
        LLDB_DAP => AdapterCommand::find_lldb(),
        JS_DEBUG => find_js_debug(own),
        DEBUGPY => crate::python::adapter(dir, own).ok(),
        NETCOREDBG => crate::dotnet::find(own),
        DLV => crate::go::adapter(own),
        JAVA_DEBUG => crate::jvm::adapter(own),
        _ => None,
    }
}

/// The file of a language server's plugin named `name` (a server row's
/// `weep_lang::Bundles`), where it is on this machine: java-debug's jar,
/// the user's own or the one installed into WEEP's folder `own`. `None`:
/// not here, or no plugin WEEP knows.
pub fn bundle_file(name: &str, own: Option<&Path>) -> Option<PathBuf> {
    match name {
        JAVA_DEBUG => crate::jvm::find_jar(own),
        _ => None,
    }
}

/// How the adapter `name` attaches to the running process `pid`, whose
/// program is called `process` ("node", "/usr/bin/node"), when the process
/// is one of its own: js-debug's for a Node process. `None`: not this
/// adapter's (the adapter for native programs attaches to anything).
pub fn attach_to(name: &str, process: &str, pid: u32, cwd: &Path) -> Option<crate::Start> {
    match name {
        JS_DEBUG if crate::js::is_node(process) => Some(crate::js::node_attach_pid(
            process,
            pid,
            cwd,
            &[crate::js::NODE_INTERNALS.to_string()],
        )),
        DEBUGPY if crate::python::is_python(process) => {
            Some(crate::python::attach_pid(process, pid, cwd, true))
        }
        NETCOREDBG if crate::dotnet::is_dotnet(process, pid) => {
            Some(crate::dotnet::attach_pid(process, pid, cwd, false))
        }
        // A Go program has no name of its own: its executable says.
        DLV if crate::go::is_go_process(pid) => Some(crate::go::attach_local(process, pid, cwd)),
        _ => None,
    }
}

/// What the attach dialog's group header calls an adapter: the debugger
/// a chosen process is attached with. LLDB's is batch 13's "LLDB"; the
/// others are their own projects' names (estimates).
pub fn title(name: &str) -> &'static str {
    match name {
        JS_DEBUG => "js-debug",
        DEBUGPY => "debugpy",
        NETCOREDBG => "netcoredbg",
        DLV => "Delve",
        JAVA_DEBUG => "java-debug",
        _ => "LLDB",
    }
}

/// Whether the adapter `adapter` has formatters of its own for the programs
/// of the toolchain kind `toolchain` (`weep_toolchain::kind`'s id), as a
/// language's row names the two: LLDB has the Rust toolchain's
/// ([`rust_init_commands`]), which a launch asks for with
/// `LaunchRequest::rust_formatters`.
pub fn has_formatters(adapter: &str, toolchain: &str) -> bool {
    adapter == LLDB_DAP && toolchain == weep_toolchain::rust::KIND.id
}

/// Whether `name` is an adapter WEEP knows how to look for.
pub fn known(name: &str) -> bool {
    name == LLDB_DAP
        || name == JS_DEBUG
        || name == DEBUGPY
        || name == NETCOREDBG
        || name == DLV
        || name == JAVA_DEBUG
}

/// Whether a program the adapter launches outlives it when it is killed:
/// netcoredbg's debuggee does (seen: left stopped at its breakpoint), so
/// netcoredbg starts in a process group of its own, which its kill (and
/// WEEP's end, through a watchdog) takes whole (`client.rs`); on Windows
/// a Job Object, which the kernel also closes when WEEP ends. lldb-dap's
/// debuggee goes with it; debugpy's launcher kills its own.
pub(crate) fn leaves_its_debuggee(adapter: &AdapterCommand) -> bool {
    adapter.name == NETCOREDBG
}

/// Whether WEEP starts the adapter listening on a socket for one session
/// and speaks to it there (`dlv dap`, `go.rs`), though it is no server
/// with sessions of its own to give.
pub(crate) fn listens(adapter: &AdapterCommand) -> bool {
    adapter.name == DLV
}

/// Whether the adapter tells the debuggee's exit code (`exited`) when it
/// ends by itself. lldb-dap, debugpy and netcoredbg do. js-debug 1.117
/// sends none (its sessions end with `terminated` alone), nor does
/// java-debug 0.53.1, whose code has the event and never sends it; Delve
/// only since 1.27.2, before which its console's "Process N has exited with
/// status S" followed its `terminated`: a code is not waited for there.
pub(crate) fn gives_exit_code(adapter: &AdapterCommand) -> bool {
    !adapter.server && !listens(adapter) && adapter.name != JAVA_DEBUG
}

/// Whether the adapter's child sessions are reached at an address its
/// `startDebugging` names (debugpy's listener for more clients), though
/// it is no server of WEEP's starting: the session tree keeps such an
/// adapter's sessions as it keeps a server's (`tree.rs`).
pub(crate) fn connects_children(adapter: &AdapterCommand) -> bool {
    adapter.name == DEBUGPY
}

/// Where a child session of `adapter` is reached, from the configuration
/// its `startDebugging` carries.
pub(crate) fn child_address(
    adapter: &AdapterCommand,
    configuration: &serde_json::Value,
) -> Option<(String, u16)> {
    match adapter.name.as_str() {
        DEBUGPY => crate::python::child_address(configuration),
        _ => None,
    }
}

/// Where the first session of `adapter` is reached when the start is no
/// process of WEEP's: debugpy's attach by `connect` speaks to the adapter
/// the debuggee started.
pub(crate) fn first_address(
    adapter: &AdapterCommand,
    start: &crate::Start,
) -> Option<(String, u16)> {
    // An adapter that already listens where its start says (one inside a
    // language server), whichever it is.
    if let crate::Start::Configured(crate::Configuration {
        address: Some(address),
        ..
    }) = start
    {
        return Some(address.clone());
    }
    match adapter.name.as_str() {
        DEBUGPY => crate::python::connect_address(start),
        DLV => crate::go::remote_address(start),
        _ => None,
    }
}

/// The adapter `name` for a start that needs no adapter process of
/// WEEP's (debugpy's attach by `connect`, Delve's `remote` attach): the
/// link is all.
pub fn link_only(name: &str, start: &crate::Start) -> Option<AdapterCommand> {
    match name {
        DEBUGPY => crate::python::link_only(start),
        // The joined tree: an attach to a headless Delve the user started
        // speaks to that Delve, so no `dlv` is needed here.
        DLV => crate::go::link_only(start),
        _ => None,
    }
}

/// js-debug: `js-debug` on `PATH` (nixpkgs' `vscode-js-debug`: a wrapper
/// that runs the DAP server on its own node), else the release unpacked
/// into WEEP's own folder, run by `node`. The release is found by its
/// entry file alone: the `node` that runs it is the debuggee folder's
/// (the workspace's Node.js toolchain, `server.rs`), which a lookup made
/// here, outside any workspace, cannot see; the bare name stands where
/// this folder knows no node, and a start without one says so.
fn find_js_debug(own: Option<&Path>) -> Option<AdapterCommand> {
    if let Some(program) = find_on_path("js-debug") {
        return Some(AdapterCommand {
            name: JS_DEBUG.into(),
            program,
            args: Vec::new(),
            server: true,
        });
    }
    let entry = crate::install::JS_DEBUG_RELEASE.installed(own?)?;
    let node = crate::js::node(own?).unwrap_or_else(|| PathBuf::from("node"));
    Some(AdapterCommand {
        name: JS_DEBUG.into(),
        program: node,
        args: vec![entry.display().to_string()],
        server: true,
    })
}

/// What to say where [`find`] found nothing: what was looked for and what
/// brings it (WEEP downloads no adapter).
pub fn missing(name: &str) -> String {
    let dir = std::env::current_dir().unwrap_or_default();
    missing_at(name, &dir)
}

/// [`missing`] for a debuggee in `dir`, as [`find_at`] looked.
pub fn missing_at(name: &str, dir: &Path) -> String {
    match name {
        DEBUGPY => crate::python::missing(dir),
        NETCOREDBG => crate::dotnet::missing(),
        DLV => crate::go::missing(),
        JAVA_DEBUG => crate::jvm::missing(),
        LLDB_DAP => {
            let how = if cfg!(target_os = "macos") {
                "It comes with Xcode or its command line tools (xcode-select --install)"
            } else if cfg!(windows) {
                "It comes with LLVM for Windows (winget install LLVM.LLVM)"
            } else {
                "It comes with LLDB (the lldb package of most distributions)"
            };
            format!("Debugging needs lldb-dap (or lldb-vscode) on PATH. {how}.")
        }
        // estimate: the words.
        JS_DEBUG => {
            let r = &crate::install::JS_DEBUG_RELEASE;
            let node = if crate::js::node(Path::new(".")).is_none() {
                " It runs on Node.js: no node was found on PATH either."
            } else {
                ""
            };
            format!(
                "Debugging JavaScript needs vscode-js-debug: js-debug on PATH, or its DAP \
                 server {} in WEEP's adapters folder ({}).{node}",
                r.version, r.url
            )
        }
        other => format!("Debugging needs {other} on PATH."),
    }
}

impl AdapterCommand {
    /// The adapter is LLDB's: its `repl` runs LLDB commands behind the
    /// command escape, it evaluates Rust paths through LLDB's evaluator
    /// and takes the Rust panic breakpoint as an LLDB regex breakpoint.
    pub fn is_lldb(&self) -> bool {
        self.name == LLDB_DAP
    }

    /// lldb-dap: on `PATH`, then `xcrun -f lldb-dap` on macOS, then the
    /// versioned LLVM installs on Linux (`lldb-dap-NN` on `PATH`,
    /// `/usr/lib/llvm-NN/bin/lldb-dap`), then `lldb-vscode` (its old name)
    /// the same ways. `None` when none is installed.
    pub fn find_lldb() -> Option<AdapterCommand> {
        let program = lldb_candidates().into_iter().find(|p| p.is_file())?;
        Some(AdapterCommand {
            name: LLDB_DAP.into(),
            program,
            args: Vec::new(),
            server: false,
        })
    }
}

fn lldb_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in ["lldb-dap", "lldb-vscode"] {
        out.extend(find_on_path(name));
        if cfg!(target_os = "macos") {
            out.extend(xcrun_find(name));
        }
        if cfg!(target_os = "linux") {
            out.extend(versioned_on_path(name));
            out.extend(versioned_llvm(name));
        }
    }
    out
}

/// `xcrun -f <name>`: Xcode's (or the command line tools') copy.
fn xcrun_find(name: &str) -> Option<PathBuf> {
    let out = std::process::Command::new("xcrun")
        .args(["-f", name])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    path.is_file().then_some(path)
}

/// `<name>-NN` anywhere on `PATH` (Debian's and Ubuntu's packages), newest
/// version first.
fn versioned_on_path(name: &str) -> Vec<PathBuf> {
    let Some(path) = std::env::var_os("PATH") else {
        return Vec::new();
    };
    let mut found: Vec<(u32, PathBuf)> = Vec::new();
    for dir in std::env::split_paths(&path) {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let file = entry.file_name();
            let file = file.to_string_lossy();
            if let Some(v) = version_suffix(&file, name) {
                found.push((v, entry.path()));
            }
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// `/usr/lib/llvm-NN/bin/<name>`, newest version first.
fn versioned_llvm(name: &str) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir("/usr/lib") else {
        return Vec::new();
    };
    let mut found: Vec<(u32, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let file = e.file_name();
            let v = version_suffix(&file.to_string_lossy(), "llvm")?;
            Some((v, e.path().join("bin").join(name)))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// `NN` out of `<name>-NN`.
fn version_suffix(file: &str, name: &str) -> Option<u32> {
    file.strip_prefix(name)?.strip_prefix('-')?.parse().ok()
}

/// The first `name` (with the platform's executable suffix) on `PATH`.
pub fn find_on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let file = if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    };
    std::env::split_paths(&path)
        .map(|dir| dir.join(&file))
        .find(|candidate| candidate.is_file())
}

/// The LLDB commands that teach LLDB Rust's types (what `rust-lldb` does):
/// the toolchain's `lldb_lookup.py` (with `lldb_commands` on toolchains
/// that still ship it) and, when the `rust-src` component is installed, a
/// source map from the `/rustc/<commit>` paths in std's debug info to it.
/// Empty without a `rustc` on `PATH` (rustup's or a distribution's: nixpkgs'
/// sysroot in the nix store has the files and LLDB's Python loads them),
/// or for a toolchain without the files. For WEEP's own folder: see
/// [`rust_init_commands_in`].
pub fn rust_init_commands() -> Vec<String> {
    let dir = std::env::current_dir().unwrap_or_default();
    rust_init_commands_in(&dir)
}

/// [`rust_init_commands`] for a debuggee started in `dir`: the `rustc` of
/// the toolchain chosen for the folder (M10, `weep-toolchain`), else the
/// one on `PATH`. Computed once per toolchain and process.
pub fn rust_init_commands_in(dir: &Path) -> Vec<String> {
    static COMMANDS: Mutex<Option<HashMap<Vec<String>, Vec<String>>>> = Mutex::new(None);
    let key = weep_toolchain::resolve(Path::new("rustc"), &[] as &[&str], dir).applied;
    if let Some(found) = COMMANDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|m| m.get(&key))
    {
        return found.clone();
    }
    let commands = match rustc_line(dir, &["--print", "sysroot"]).map(PathBuf::from) {
        Some(sysroot) => {
            let commit = rustc_commit(dir);
            rust_init_commands_for(&sysroot, commit.as_deref())
        }
        None => Vec::new(),
    };
    COMMANDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get_or_insert_with(HashMap::new)
        .insert(key, commands.clone());
    commands
}

/// [`rust_init_commands`] for a given sysroot and rustc commit hash.
pub fn rust_init_commands_for(sysroot: &Path, commit: Option<&str>) -> Vec<String> {
    let etc = sysroot.join("lib/rustlib/etc");
    let lookup = etc.join("lldb_lookup.py");
    let mut out = Vec::new();
    if !lookup.is_file() {
        return out;
    }
    let providers = std::fs::read_to_string(etc.join("lldb_providers.py")).unwrap_or_default();
    // Rust's providers can be newer than LLDB's Python API. On LLDB 18
    // request a synthetic view on a fresh value so the original stays raw.
    if providers.contains(".GetSyntheticValue(") {
        out.push(
            "script def _weep_synthetic(v): s=v.GetNonSyntheticValue(); \
             s.SetPreferSyntheticValue(True); return s if s.IsSynthetic() else lldb.SBValue()"
                .into(),
        );
        out.push(
            "script if not hasattr(lldb.SBValue, 'GetSyntheticValue'): \
             lldb.SBValue.GetSyntheticValue = _weep_synthetic"
                .into(),
        );
    }
    // String and OsString need the pointee's load address, not the
    // integer representation of a potentially tagged pointer.
    if providers.contains(".GetValueAsAddress(") {
        out.push(
            "script if not hasattr(lldb.SBValue, 'GetValueAsAddress'): \
             lldb.SBValue.GetValueAsAddress = lambda v: v.Dereference().GetLoadAddress()"
                .into(),
        );
    }
    out.push(format!("command script import {}", quoted(&lookup)));
    let commands = etc.join("lldb_commands");
    if commands.is_file() {
        out.push(format!("command source -s true {}", quoted(&commands)));
    }
    let src = sysroot.join("lib/rustlib/src/rust");
    if let Some(commit) = commit.filter(|c| !c.is_empty()) {
        if src.is_dir() {
            out.push(format!(
                "settings append target.source-map /rustc/{commit} {}",
                quoted(&src)
            ));
        }
    }
    out
}

fn quoted(path: &Path) -> String {
    format!("\"{}\"", path.display().to_string().replace('"', "\\\""))
}

fn rustc_output(dir: &Path, args: &[&str]) -> Option<String> {
    // M10: the rustc of the toolchain chosen for `dir`.
    let mut cmd = weep_toolchain::command("rustc", args, dir);
    cmd.stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::client::CREATE_NO_WINDOW);
    }
    let out = cmd.output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn rustc_line(dir: &Path, args: &[&str]) -> Option<String> {
    let text = rustc_output(dir, args)?;
    let line = text.lines().next()?.trim().to_string();
    (!line.is_empty()).then_some(line)
}

/// `commit-hash:` out of `rustc -vV`.
fn rustc_commit(dir: &Path) -> Option<String> {
    let text = rustc_output(dir, &["-vV"])?;
    commit_hash(&text)
}

fn commit_hash(verbose_version: &str) -> Option<String> {
    verbose_version
        .lines()
        .find_map(|l| l.strip_prefix("commit-hash:"))
        .map(|h| h.trim().to_string())
        .filter(|h| !h.is_empty() && h != "unknown")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_adapter_is_found_by_the_tables_name() {
        // Whether LLDB's is installed is the machine's; the name's lookup is not.
        assert_eq!(
            find(LLDB_DAP).map(|a| a.name),
            AdapterCommand::find_lldb().map(|a| a.name)
        );
        assert!(find("no-such-adapter").is_none());
        // debugpy is the interpreter's, when it has it; else its words say
        // which interpreter lacks it.
        match find(DEBUGPY) {
            Some(adapter) => {
                assert_eq!(adapter.name, DEBUGPY);
                assert!(!adapter.server && !adapter.is_lldb());
            }
            None => assert!(missing(DEBUGPY).starts_with("Debugging Python needs ")),
        }
    }

    #[test]
    fn only_lldb_has_formatters_and_only_rusts() {
        assert!(has_formatters(LLDB_DAP, "rust"));
        assert!(!has_formatters(LLDB_DAP, "node"));
        assert!(!has_formatters(JS_DEBUG, "rust"));
        assert!(known(LLDB_DAP) && known(JS_DEBUG) && known(DEBUGPY) && !known("codelldb"));
        assert!(!has_formatters(DEBUGPY, "python"));
        assert!(missing(LLDB_DAP)
            .starts_with("Debugging needs lldb-dap (or lldb-vscode) on PATH. It comes with "));
        assert_eq!(NATIVE, LLDB_DAP);
    }

    #[test]
    fn lldb_is_known_by_its_name_not_its_program() {
        let adapter = |name: &str, program: &str| AdapterCommand {
            name: name.into(),
            program: PathBuf::from(program),
            args: Vec::new(),
            server: false,
        };
        assert!(adapter(LLDB_DAP, "/usr/bin/lldb-vscode-14").is_lldb());
        assert!(!adapter("codelldb", "/opt/codelldb/adapter").is_lldb());
        assert!(!adapter("debugpy", "/usr/bin/python3").is_lldb());
    }

    #[test]
    fn js_debug_is_a_server_found_on_path_or_in_weeps_folder() {
        // Whatever the machine has: found, it is a server; missing, the
        // words name the release.
        match find(JS_DEBUG) {
            Some(adapter) => {
                assert!(adapter.server && !adapter.is_lldb());
                assert_eq!(adapter.name, JS_DEBUG);
            }
            None => assert!(missing(JS_DEBUG).contains("js-debug-dap-v")),
        }
        assert!(!AdapterCommand::find_lldb().is_some_and(|a| a.server));
        // An installed release is run by node.
        let own = tempfile::tempdir().unwrap();
        let entry = crate::install::JS_DEBUG_RELEASE
            .folder(own.path())
            .join(crate::install::JS_DEBUG_RELEASE.entry);
        std::fs::create_dir_all(entry.parent().unwrap()).unwrap();
        std::fs::write(&entry, "").unwrap();
        // Found by its entry file, whether or not a node is on PATH (the
        // workspace's toolchain may be the only one).
        if find_on_path("js-debug").is_none() {
            let adapter = find_in(JS_DEBUG, Some(own.path())).unwrap();
            assert_eq!(adapter.args, vec![entry.display().to_string()]);
            assert_eq!(adapter.program.file_stem().unwrap(), "node");
        }
    }

    #[test]
    fn an_adapter_takes_the_processes_that_are_its_own() {
        let cwd = Path::new("/w");
        assert!(attach_to(JS_DEBUG, "node", 7, cwd).is_some_and(|s| s.is_attach()));
        assert!(attach_to(JS_DEBUG, "/usr/bin/node", 7, cwd).is_some());
        assert!(attach_to(JS_DEBUG, "node.exe", 7, cwd).is_some());
        assert!(attach_to(JS_DEBUG, "nodemon", 7, cwd).is_none());
        assert!(attach_to(JS_DEBUG, "cargo", 7, cwd).is_none());
        assert!(attach_to(LLDB_DAP, "node", 7, cwd).is_none());
        assert!(attach_to(DEBUGPY, "python3.13", 7, cwd).is_some_and(|s| s.is_attach()));
        assert!(attach_to(DEBUGPY, "node", 7, cwd).is_none());
        assert!(attach_to(JS_DEBUG, "python3", 7, cwd).is_none());
        // Not a Go program (this test's own process is Rust's).
        assert!(attach_to(DLV, "app", std::process::id(), cwd).is_none());
        assert!(known(DLV));
        assert!(missing(DLV).contains("go install github.com/go-delve/delve/cmd/dlv@latest"));
    }

    #[test]
    fn versions_are_read_off_the_name() {
        assert_eq!(version_suffix("lldb-dap-18", "lldb-dap"), Some(18));
        assert_eq!(version_suffix("llvm-17", "llvm"), Some(17));
        assert_eq!(version_suffix("lldb-dap", "lldb-dap"), None);
        assert_eq!(version_suffix("lldb-dapper", "lldb-dap"), None);
    }

    #[test]
    fn the_commit_hash_comes_from_rustc_vv() {
        let text = "rustc 1.98.1 (48a229cea 2026-09-01)\nbinary: rustc\ncommit-hash: 48a229ceaffe\nhost: aarch64-apple-darwin\n";
        assert_eq!(commit_hash(text).as_deref(), Some("48a229ceaffe"));
        assert_eq!(commit_hash("commit-hash: unknown\n"), None);
    }

    #[test]
    fn rust_formatters_load_from_the_sysroot() {
        let dir = tempfile::tempdir().unwrap();
        assert!(rust_init_commands_for(dir.path(), Some("abc")).is_empty());
        let etc = dir.path().join("lib/rustlib/etc");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(etc.join("lldb_lookup.py"), "").unwrap();
        let got = rust_init_commands_for(dir.path(), Some("abc"));
        assert_eq!(got.len(), 1);
        assert!(got[0].starts_with("command script import \""));
        assert!(got[0].ends_with("lldb_lookup.py\""));
        std::fs::write(etc.join("lldb_commands"), "").unwrap();
        std::fs::create_dir_all(dir.path().join("lib/rustlib/src/rust")).unwrap();
        let got = rust_init_commands_for(dir.path(), Some("abc"));
        assert_eq!(got.len(), 3);
        assert!(got[1].starts_with("command source -s true \""));
        assert!(got[2].starts_with("settings append target.source-map /rustc/abc \""));
    }

    #[test]
    fn old_lldb_fallbacks_follow_the_installed_rust_providers() {
        let dir = tempfile::tempdir().unwrap();
        let etc = dir.path().join("lib/rustlib/etc");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(etc.join("lldb_lookup.py"), "").unwrap();
        let providers = etc.join("lldb_providers.py");
        std::fs::write(&providers, "return child.GetNonSyntheticValue()").unwrap();
        let ordinary = rust_init_commands_for(dir.path(), None);
        std::fs::write(&providers, "return child.GetSyntheticValue()").unwrap();
        let guarded = rust_init_commands_for(dir.path(), None);
        assert_eq!(&guarded[2..], &ordinary);
        assert!(guarded[1].contains("if not hasattr(lldb.SBValue, 'GetSyntheticValue')"));
        std::fs::write(&providers, "return pointer.GetValueAsAddress()").unwrap();
        let address = rust_init_commands_for(dir.path(), None);
        assert_eq!(&address[1..], &ordinary);
        assert!(address[0].contains("if not hasattr(lldb.SBValue, 'GetValueAsAddress')"));
    }

    #[test]
    fn a_code_is_waited_for_only_where_the_adapter_sends_one() {
        let adapter = |name: &str, server| AdapterCommand {
            name: name.into(),
            program: "adapter".into(),
            args: Vec::new(),
            server,
        };
        for name in [LLDB_DAP, DEBUGPY, NETCOREDBG] {
            assert!(gives_exit_code(&adapter(name, false)), "{name}");
        }
        assert!(!gives_exit_code(&adapter(JS_DEBUG, true)));
        assert!(!gives_exit_code(&adapter(DLV, false)));
        // A Java program that ended well was shown as failed.
        assert!(!gives_exit_code(&adapter(JAVA_DEBUG, false)));
    }

    #[test]
    fn the_path_lookup_finds_a_program() {
        // The test runs under cargo, so cargo is there.
        assert!(find_on_path("cargo").is_some());
        assert!(find_on_path("weep-no-such-program").is_none());
    }
}
