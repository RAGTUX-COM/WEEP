//! Delve's configurations (the Go pack, rung 4, `docs/go.md`): what
//! `dlv dap` takes to debug a package, a package's tests, a built program,
//! a running process and a headless Delve, as [`Start`]s, and how WEEP
//! starts and ends `dlv dap` itself. Every option name and answer here was
//! tried against the real adapter (`tests/go.rs`, Delve 1.26.3 on Go
//! 1.26.10, Linux).
//!
//! **How it is spoken to.** `dlv dap` speaks the protocol on a socket it
//! listens on, serves one client and ends with that client's session; it
//! prints `DAP server listening at: <address>` on its stdout when ready.
//! WEEP starts it as it starts a server adapter (`server.rs`: in a
//! process group of its own, a watchdog that kills the group when WEEP is
//! gone, its stderr read a line at a time), but with one connection and no
//! child sessions (`tree.rs` keeps it as an adapter on its pipes): on Unix
//! on a socket in a fresh folder only the user can enter
//! (`--listen=unix:<folder>/dap`, Delve's own form), which no other user
//! of the machine can reach and no port collision can touch; elsewhere on
//! `--listen=127.0.0.1:0`, a port the system picks and Delve announces (a
//! port WEEP picked itself could be taken between the pick and the bind;
//! the system's cannot). Delve's `--only-same-user` (on by default) also
//! refuses a TCP client of another user. A slow start (Delve itself, not
//! the build: the build runs inside `launch`) is waited for up to the
//! server's announcement timeout, then said.
//!
//! **What it leaves.** Delve builds a `debug` or `test` launch with `go
//! build -gcflags all=-N -l` into `__debug_bin<random>` in its working
//! folder (the workspace) unless told where: WEEP names `<the session's
//! folder>/__debug_bin` ([`place_output`]), the folder that holds the
//! socket, removed with the session whatever way it ends (Delve removes the
//! program itself on a clean end; a killed Delve could not).
//!
//! **The environment.** A debug session keeps the user's own Go
//! environment (`GOPROXY`, `GOFLAGS`: the build is the user's act, as a
//! run's is) with `GOTOOLCHAIN=local` (no toolchain downloaded by a
//! `go.mod` naming a newer Go: said instead), set on Delve's process and in
//! the launch's `env`, which Delve sets in its own process before it
//! builds, so `go build` and the program both have it. The row's own
//! variables come last and win.

use crate::{AdapterCommand, Configuration, Start};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// Delve's `type` in a launch configuration (VS Code Go's, which `dlv dap`
/// ignores).
pub const GO: &str = "go";

/// The folder of WEEP's adapters folder `go install` puts `dlv` in on the
/// user's click (`GOBIN`).
pub const OWN_FOLDER: &str = "dlv";

/// What `go install` installs: Delve's command at its latest release.
pub const PACKAGE: &str = "github.com/go-delve/delve/cmd/dlv@latest";

/// The program WEEP names in place of Delve's `__debug_bin<random>`, in
/// the session's own folder.
pub const OUTPUT: &str = "__debug_bin";

/// Delve's exception filters (its `initialize` answer): a panic nothing
/// recovered, and the runtime's fatal throws (a deadlock, a concurrent map
/// write). Both on by default, Delve's word.
pub const UNRECOVERED_PANIC: &str = "unrecovered-panic";
pub const FATAL_THROW: &str = "runtime-fatal-throw";

/// The most goroutines Delve's `threads` answer lists (its `maxGoroutines`,
/// 1024, fixed in Delve: no launch option changes it). A program with more
/// is said in the console by Delve ("Too many goroutines, only loaded
/// 1024"), the stopped one always among those listed.
pub const MAX_GOROUTINES: usize = 1024;

/// How a launch makes its program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `debug`: Delve builds the package (a folder, or a `.go` file) and runs it.
    Debug(PathBuf),
    /// `test`: Delve builds the package's tests (`go test -c`) and runs them
    /// with `-test.run <pattern>` when a pattern is given.
    Test {
        package: PathBuf,
        run: Option<String>,
    },
    /// `exec`: a program already built (with `-gcflags all=-N -l` for a
    /// view of every variable; an optimised one debugs too, with less).
    Exec(PathBuf),
}

/// A Go program to launch under Delve.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    /// The session's name (the configuration's).
    pub name: String,
    pub mode: Mode,
    /// The program's arguments (a test's after `-test.run`).
    pub args: Vec<String>,
    /// `go build`'s flags (`-tags=x`, `-race`); Delve adds its own
    /// `-gcflags all=-N -l` and `-o`.
    pub build_flags: Vec<String>,
    /// Where the program runs, and where Delve builds from.
    pub cwd: PathBuf,
    /// The row's variables, over the user's own and `GOTOOLCHAIN=local`.
    pub env: Vec<(String, String)>,
    pub stop_on_entry: bool,
    /// Delve's `hideSystemGoroutines`: the runtime's own goroutines left
    /// out of the threads list. Off by default, Delve's.
    pub hide_system_goroutines: bool,
}

impl Launch {
    pub fn new(name: &str, mode: Mode, cwd: &Path) -> Launch {
        Launch {
            name: name.to_string(),
            mode,
            args: Vec::new(),
            build_flags: Vec::new(),
            cwd: cwd.to_path_buf(),
            env: Vec::new(),
            stop_on_entry: false,
            hide_system_goroutines: false,
        }
    }
}

/// A local path as the debuggee's (Delve's `substitutePath`: `from` is the
/// path here, `to` where the program was built).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Substitute {
    pub from: String,
    pub to: String,
}

/// The variables every debug session of Go gets before the row's: no
/// toolchain switch. The user's `GOPROXY` and `GOFLAGS` are left as they
/// are (`docs/go.md`, "The network").
pub fn environment() -> Vec<(String, String)> {
    weep_toolchain::go::user_environment()
}

/// [`environment`] with the row's variables over it.
fn launch_environment(row: &[(String, String)]) -> Map<String, Value> {
    let mut env: Vec<(String, String)> = environment();
    for (k, v) in row {
        env.retain(|(own, _)| own != k);
        env.push((k.clone(), v.clone()));
    }
    env.into_iter().map(|(k, v)| (k, json!(v))).collect()
}

fn common(request: &str, name: &str) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("type".into(), json!(GO));
    m.insert("request".into(), json!(request));
    m.insert("name".into(), json!(name));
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

/// `launch` of a package, its tests or a built program. The program's
/// output comes as the protocol's `output` events (Delve's `outputMode`
/// `remote`; by default it would go to Delve's own stdout, which nobody
/// shows).
pub fn launch(launch: &Launch) -> Start {
    let mut m = common("launch", &launch.name);
    let mut args = Vec::new();
    let program = match &launch.mode {
        Mode::Debug(package) => {
            m.insert("mode".into(), json!("debug"));
            package
        }
        Mode::Test { package, run } => {
            m.insert("mode".into(), json!("test"));
            if let Some(run) = run.as_ref().filter(|r| !r.is_empty()) {
                args.push("-test.run".to_string());
                args.push(run.clone());
            }
            package
        }
        Mode::Exec(program) => {
            m.insert("mode".into(), json!("exec"));
            program
        }
    };
    args.extend(launch.args.iter().cloned());
    m.insert("program".into(), json!(program));
    m.insert("args".into(), json!(args));
    m.insert("cwd".into(), json!(launch.cwd));
    if !matches!(launch.mode, Mode::Exec(_)) {
        // An array: each flag a word as `go build` gets it, no shell's
        // quoting between (Delve takes a string too, split its own way).
        m.insert("buildFlags".into(), json!(launch.build_flags));
    }
    m.insert("env".into(), Value::Object(launch_environment(&launch.env)));
    m.insert("outputMode".into(), json!("remote"));
    m.insert("stopOnEntry".into(), json!(launch.stop_on_entry));
    if launch.hide_system_goroutines {
        m.insert("hideSystemGoroutines".into(), json!(true));
    }
    configured(false, m, &launch.cwd)
}

/// `attach` to a running Go process by its id (Delve's `local` mode).
/// Delve traces it with ptrace on Linux: under Yama's `ptrace_scope` 1
/// (most distributions' default) only a process's parent may, so a process
/// WEEP did not start can be attached only when it allowed it
/// (`prctl(PR_SET_PTRACER)`) or `ptrace_scope` is 0; Delve says why when
/// it cannot. A stop detaches and leaves the process running.
pub fn attach_local(name: &str, pid: u32, cwd: &Path) -> Start {
    let mut m = common("attach", name);
    m.insert("mode".into(), json!("local"));
    m.insert("processId".into(), json!(pid));
    configured(true, m, cwd)
}

/// `attach` to a headless Delve the user started (`dlv debug --headless
/// --listen=host:port --accept-multiclient`, `dlv attach --headless`, or
/// `dlv dap --listen`): no Delve process of WEEP's, the session is a TCP
/// connection to `host:port` (Delve's `remote` mode). `substitute` maps
/// the paths here to the paths the program was built at.
pub fn attach_remote(
    name: &str,
    host: &str,
    port: u16,
    substitute: &[Substitute],
    cwd: &Path,
) -> Start {
    let mut m = common("attach", name);
    m.insert("mode".into(), json!("remote"));
    m.insert("host".into(), json!(host));
    m.insert("port".into(), json!(port));
    if !substitute.is_empty() {
        let list: Vec<Value> = substitute
            .iter()
            .map(|s| json!({"from": s.from, "to": as_compiled(&s.to)}))
            .collect();
        m.insert("substitutePath".into(), json!(list));
    }
    configured(true, m, cwd)
}

/// A debuggee's path as Go's compiler recorded it: a Windows path (one
/// with a drive) with `/` between its parts (`C:/w/app`), the form Delve
/// matches a `substitutePath`'s `to` against (by prefix, a drive's letter
/// in either case, its separators as written: `C:\w\app` matched nothing,
/// Delve 1.28.0 on Windows, seen). Any other path as it is.
fn as_compiled(path: &str) -> String {
    let b = path.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\';
    if drive {
        path.replace('\\', "/")
    } else {
        path.to_string()
    }
}

/// The adapter of an attach to a headless Delve ([`attach_remote`]): no
/// program of WEEP's, the link at the Delve's address is all
/// (`adapters::link_only`), so a remote attach needs no `dlv` here.
pub fn link_only(start: &Start) -> Option<AdapterCommand> {
    remote_address(start)?;
    Some(AdapterCommand {
        name: crate::adapters::DLV.into(),
        program: std::path::PathBuf::new(),
        args: Vec::new(),
        server: false,
    })
}

/// Where the first session's link is when it is no Delve of WEEP's: an
/// attach to a headless Delve ([`attach_remote`]).
pub(crate) fn remote_address(start: &Start) -> Option<(String, u16)> {
    match start {
        Start::Configured(c) if c.attach && c.arguments.get("mode") == Some(&json!("remote")) => {
            let host = c
                .arguments
                .get("host")
                .and_then(Value::as_str)
                .unwrap_or("127.0.0.1")
                .to_string();
            let port = u16::try_from(c.arguments.get("port")?.as_u64()?).ok()?;
            Some((host, port))
        }
        _ => None,
    }
}

/// Names the session's own folder as where a `debug` or `test` launch's
/// program is built, unless the configuration names an `output` itself.
pub(crate) fn place_output(start: &mut Start, folder: &Path) {
    let Start::Configured(c) = start else {
        return;
    };
    let builds = matches!(
        c.arguments.get("mode").and_then(Value::as_str),
        Some("debug" | "test")
    );
    if c.attach || !builds || c.arguments.get("output").is_some() {
        return;
    }
    let name = if cfg!(windows) {
        format!("{OUTPUT}.exe")
    } else {
        OUTPUT.to_string()
    };
    c.arguments["output"] = json!(folder.join(name));
}

// ---- starting Delve --------------------------------------------------------------

/// Starts `dlv dap` for one session and waits for it to say where it
/// listens: on Unix a socket in a fresh folder only the user can enter, the
/// folder also taking the program Delve builds ([`place_output`]); else (or
/// where no such folder can be made) a port the system picks on 127.0.0.1,
/// with a folder of its own made in the temporary folder for the program.
/// The folder goes with the process.
pub(crate) fn start_dlv(
    adapter: &AdapterCommand,
    cwd: Option<&Path>,
    stderr: std::sync::mpsc::Sender<String>,
    wake: crate::transport::Wake,
) -> Result<crate::server::Server, String> {
    use crate::server::{Listen, Server};
    let socket = crate::server::socket_folder();
    let (listen, args, folder) = match socket {
        Some(folder) => {
            let path = folder.join("dap");
            let arg = format!("--listen=unix:{}", path.display());
            (Listen::Socket(path), vec![arg.into()], Some(folder))
        }
        None => (
            Listen::Tcp,
            vec!["--listen=127.0.0.1:0".into()],
            program_folder(),
        ),
    };
    Server::start_listening(
        adapter,
        cwd,
        stderr,
        wake,
        &listen,
        args,
        folder,
        &environment(),
    )
}

/// A fresh folder for the program Delve builds where the session has no
/// socket's folder (Windows): under the temporary folder, made by a
/// `create` that fails on one already there.
fn program_folder() -> Option<PathBuf> {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    (0..8).find_map(|_| {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder =
            std::env::temp_dir().join(format!("weep-dlv-{}-{n}-{nanos:x}", std::process::id()));
        std::fs::create_dir(&folder).ok().map(|()| folder)
    })
}

// ---- finding Delve ---------------------------------------------------------------

/// The folders where `go install` puts programs, in Go's order: `$GOBIN`,
/// each `$GOPATH` entry's `bin`, `~/go/bin` (Go's default `GOPATH`). Read
/// from the environment alone, nothing run (a `GOBIN` set with `go env -w`
/// lives in Go's own configuration file and is not read), as the gopls
/// row's `program_folders` are.
pub fn program_folders() -> Vec<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    folders_of(|name| std::env::var_os(name), home.map(PathBuf::from))
}

fn folders_of(
    var: impl Fn(&str) -> Option<std::ffi::OsString>,
    home: Option<PathBuf>,
) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    let mut add = |p: PathBuf| {
        if !p.as_os_str().is_empty() && !out.contains(&p) {
            out.push(p);
        }
    };
    if let Some(bin) = var("GOBIN").filter(|v| !v.is_empty()) {
        add(PathBuf::from(bin));
    }
    if let Some(path) = var("GOPATH").filter(|v| !v.is_empty()) {
        for entry in std::env::split_paths(&path) {
            if !entry.as_os_str().is_empty() {
                add(entry.join("bin"));
            }
        }
    }
    if let Some(home) = home {
        add(home.join("go").join("bin"));
    }
    out
}

fn program_name() -> &'static str {
    if cfg!(windows) {
        "dlv.exe"
    } else {
        "dlv"
    }
}

/// Where `dlv` is: on `PATH`, then where `go install` puts programs
/// ([`program_folders`]), then in WEEP's own folder (`own`, its adapters
/// folder: `<own>/dlv/dlv`, where the install link puts it). The user's
/// own Delve comes first.
pub fn find(own: Option<&Path>) -> Option<PathBuf> {
    crate::find_on_path("dlv")
        .or_else(|| {
            program_folders()
                .into_iter()
                .map(|f| f.join(program_name()))
                .find(|p| p.is_file())
        })
        .or_else(|| {
            let p = own?.join(OWN_FOLDER).join(program_name());
            p.is_file().then_some(p)
        })
}

/// Delve's adapter: `dlv dap`, its address added as it starts.
pub fn adapter(own: Option<&Path>) -> Option<AdapterCommand> {
    Some(AdapterCommand {
        name: crate::adapters::DLV.into(),
        program: find(own)?,
        args: vec!["dap".into()],
        server: false,
    })
}

/// The line that installs Delve, shown where it is missing.
pub fn install_line() -> String {
    format!("go install {PACKAGE}")
}

/// What to say where [`find`] found nothing (estimate: the words).
pub fn missing() -> String {
    format!(
        "Debugging Go needs Delve (dlv): none on PATH, in GOBIN, GOPATH/bin or ~/go/bin. \
         Install it with: {}",
        install_line()
    )
}

/// The `go install` that puts Delve into WEEP's folder on the user's
/// click: an adapter's install through its language's own installer, the
/// one shape `install.rs` keeps for every such adapter.
pub type Install = crate::install::PackageInstall;

/// The install of Delve into `<own>/dlv` with the Go SDK chosen for the
/// workspace at `root` (its `go`, its `bin` first on `PATH`, its
/// `GOROOT`), else the `go` on `PATH`; `None` with neither.
pub fn install_command(own: &Path, root: &Path) -> Option<Install> {
    let resolved = weep_toolchain::resolve(Path::new(GO), &[] as &[&str], root);
    let go = if resolved.program.is_absolute() {
        resolved.program
    } else {
        crate::find_on_path(GO)?
    };
    let folder = own.join(OWN_FOLDER);
    let mut env: Vec<(String, Option<String>)> = resolved
        .env
        .iter()
        .filter_map(|(k, v)| Some((k.to_str()?.to_string(), Some(v.to_str()?.to_string()))))
        .collect();
    for (k, v) in weep_toolchain::go::install_environment(&folder) {
        env.retain(|(own, _)| *own != k);
        env.push((k, v));
    }
    Some(Install {
        adapter: crate::adapters::DLV,
        program: go,
        args: vec!["install".into(), PACKAGE.into()],
        env,
        folder,
    })
}

/// Runs [`install_command`] to its end (it blocks: off the main thread).
/// It fetches Delve's module and its requirements from the module proxy
/// the user's environment names: the one fetch, on the click. The
/// installed program, or the `go` command's words.
pub fn install(own: &Path, root: &Path) -> Result<PathBuf, String> {
    let install = install_command(own, root)
        .ok_or("Installing Delve needs a Go SDK: none chosen and no go on PATH".to_string())?;
    std::fs::create_dir_all(&install.folder)
        .map_err(|e| format!("cannot make {}: {e}", install.folder.display()))?;
    let mut cmd = std::process::Command::new(&install.program);
    cmd.args(&install.args)
        .current_dir(&install.folder)
        .stdin(std::process::Stdio::null());
    for (k, v) in &install.env {
        match v {
            Some(v) => cmd.env(k, v),
            None => cmd.env_remove(k),
        };
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(crate::client::CREATE_NO_WINDOW);
    }
    let out = cmd
        .output()
        .map_err(|e| format!("cannot run {}: {e}", install.program.display()))?;
    let program = install.folder.join(program_name());
    if out.status.success() && program.is_file() {
        return Ok(program);
    }
    let words = String::from_utf8_lossy(&out.stderr).trim().to_string();
    Err(if words.is_empty() {
        format!("{} failed ({})", install_line(), out.status)
    } else {
        words
    })
}

// ---- Go processes ----------------------------------------------------------------

/// Whether the running process `pid` is a Go program, by its executable:
/// a Go linker's ELF file has a `.go.buildinfo` section (every Go program
/// since Go 1.13), its PE file the build info's magic at the head of its
/// first writable data section ([`pe_has_build_info`]), its Mach-O file a
/// `__go_buildinfo` section ([`macho_has_section`]). Read from
/// `/proc/<pid>/exe` on Linux and from the file Windows
/// (`QueryFullProcessImageNameW`) or macOS (`proc_pidpath`) names for the
/// process, nothing run; on other systems nothing is read and no process
/// is taken as Go's.
pub fn is_go_process(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        let exe = PathBuf::from(format!("/proc/{pid}/exe"));
        std::fs::File::open(exe)
            .ok()
            .is_some_and(|mut f| elf_has_section(&mut f, ".go.buildinfo").unwrap_or(false))
    }
    #[cfg(windows)]
    {
        process_image(pid)
            .and_then(|exe| std::fs::File::open(exe).ok())
            .is_some_and(|mut f| pe_has_build_info(&mut f).unwrap_or(false))
    }
    #[cfg(target_os = "macos")]
    {
        process_image(pid)
            .and_then(|exe| std::fs::File::open(exe).ok())
            .is_some_and(|mut f| macho_has_section(&mut f, "__go_buildinfo").unwrap_or(false))
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = pid;
        false
    }
}

/// The executable of the process `pid`, as macOS names it (a process of
/// another user, or one gone, may give `None`).
#[cfg(target_os = "macos")]
pub(crate) fn process_image(pid: u32) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: the buffer outlives the call, its size is passed in, and the
    // length written is checked before it is read.
    let len = unsafe {
        libc::proc_pidpath(
            i32::try_from(pid).ok()?,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
        )
    };
    let len = usize::try_from(len).ok().filter(|n| *n > 0)?;
    buf.truncate(len);
    Some(PathBuf::from(std::ffi::OsString::from_vec(buf)))
}

/// Whether the Mach-O file `f` has a section named `name` in any segment:
/// a 64-bit little-endian file (every Mac's, Intel and Apple silicon), or
/// a universal one with any such slice. Its load commands read, nothing
/// else.
pub fn macho_has_section(
    f: &mut (impl std::io::Read + std::io::Seek),
    name: &str,
) -> std::io::Result<bool> {
    use std::io::SeekFrom;
    const FAT: u32 = 0xcafe_babe;
    const FAT_64: u32 = 0xcafe_babf;
    let mut head = [0u8; 8];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut head)?;
    // The universal header and its table are big-endian.
    let be32 = |b: &[u8], at: usize| u32::from_be_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let magic = be32(&head, 0);
    if magic != FAT && magic != FAT_64 {
        return macho_slice_has_section(f, 0, name);
    }
    let slices = be32(&head, 4) as usize;
    // Java's class files share the magic; their version reads as a count
    // far past any universal file's.
    if slices > 16 {
        return Ok(false);
    }
    let entry = if magic == FAT_64 { 32 } else { 20 };
    let mut table = vec![0u8; slices * entry];
    f.read_exact(&mut table)?;
    for slice in table.chunks_exact(entry) {
        let at = if magic == FAT_64 {
            (u64::from(be32(slice, 8)) << 32) | u64::from(be32(slice, 12))
        } else {
            u64::from(be32(slice, 8))
        };
        if macho_slice_has_section(f, at, name)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// [`macho_has_section`] for the one Mach-O image that starts at `base`.
fn macho_slice_has_section(
    f: &mut (impl std::io::Read + std::io::Seek),
    base: u64,
    name: &str,
) -> std::io::Result<bool> {
    use std::io::SeekFrom;
    const MAGIC_64: u32 = 0xfeed_facf;
    const SEGMENT_64: u32 = 0x19;
    const SEGMENT_SIZE: usize = 72;
    const SECTION_SIZE: usize = 80;
    let le32 = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let mut head = [0u8; 32];
    f.seek(SeekFrom::Start(base))?;
    f.read_exact(&mut head)?;
    let size = le32(&head, 20) as usize;
    if le32(&head, 0) != MAGIC_64 || size > 16 << 20 {
        return Ok(false);
    }
    let mut commands = vec![0u8; size];
    f.read_exact(&mut commands)?;
    let mut rest = &commands[..];
    for _ in 0..le32(&head, 16) {
        if rest.len() < 8 {
            return Ok(false);
        }
        let len = le32(rest, 4) as usize;
        if len < 8 || len > rest.len() {
            return Ok(false);
        }
        let (command, after) = rest.split_at(len);
        if le32(command, 0) == SEGMENT_64 && len >= SEGMENT_SIZE {
            // A section's name: 16 bytes, padded with zeros.
            let sections = command[SEGMENT_SIZE..].as_chunks::<SECTION_SIZE>().0;
            let found = sections.iter().any(|s| {
                let end = s[..16].iter().position(|b| *b == 0).unwrap_or(16);
                &s[..end] == name.as_bytes()
            });
            if found {
                return Ok(true);
            }
        }
        rest = after;
    }
    Ok(false)
}

/// The executable of the process `pid`, as Windows names it (a process of
/// another user, or one gone, gives `None`).
#[cfg(windows)]
fn process_image(pid: u32) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    // SAFETY: the handle is checked, used only here and closed; the buffer
    // outlives the call and its length is passed in and read back.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 32 * 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        (ok != 0).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..len as usize])))
    }
}

/// Go's build info magic (`debug/buildinfo`'s `buildInfoMagic`), 16-byte
/// aligned, the 32-byte header it starts.
const BUILD_INFO_MAGIC: &[u8] = b"\xff Go buildinf:";

/// Whether the PE file `f` is a Go program: Go's linker puts its build
/// info near the start of the first section that is initialised, readable
/// and writable data, as `debug/buildinfo` finds it (`peExe.DataStart`,
/// `searchMagic`: the magic at a 16-byte boundary of the section, a whole
/// header after it). Every Go program since Go 1.13 has it.
pub fn pe_has_build_info(f: &mut (impl std::io::Read + std::io::Seek)) -> std::io::Result<bool> {
    use std::io::SeekFrom;
    const DATA: u32 = 0x0000_0040 | 0x4000_0000 | 0x8000_0000;
    const ALIGN_32BYTES: u32 = 0x0060_0000;
    const HEADER: usize = 32;
    // At most this much of the section is read (Go's own is at its head).
    const MOST: u64 = 16 << 20;
    let u16_at = |b: &[u8], at: usize| u16::from_le_bytes([b[at], b[at + 1]]) as u64;
    let u32_at = |b: &[u8], at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
    let mut dos = [0u8; 64];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut dos)?;
    if &dos[..2] != b"MZ" {
        return Ok(false);
    }
    let pe_at = u32_at(&dos, 0x3c) as u64;
    let mut coff = [0u8; 24];
    f.seek(SeekFrom::Start(pe_at))?;
    f.read_exact(&mut coff)?;
    if &coff[..4] != b"PE\0\0" {
        return Ok(false);
    }
    let sections = u16_at(&coff, 6);
    let optional = u16_at(&coff, 20);
    if sections == 0 || sections > 96 {
        return Ok(false);
    }
    let mut table = vec![0u8; sections as usize * 40];
    f.seek(SeekFrom::Start(pe_at + 24 + optional))?;
    f.read_exact(&mut table)?;
    let data = table.as_chunks::<40>().0.iter().find(|h| {
        let h: &[u8] = &h[..];
        let (virtual_size, address, raw_size) = (u32_at(h, 8), u32_at(h, 12), u32_at(h, 16));
        address != 0 && raw_size != 0 && virtual_size != 0 && u32_at(h, 36) & !ALIGN_32BYTES == DATA
    });
    let Some(h) = data else {
        return Ok(false);
    };
    let size = u32_at(h, 8).min(u32_at(h, 16)) as u64;
    let size = size.min(MOST) as usize;
    let mut bytes = vec![0u8; size];
    f.seek(SeekFrom::Start(u32_at(h, 20) as u64))?;
    let mut got = 0;
    while got < size {
        match f.read(&mut bytes[got..])? {
            0 => break,
            n => got += n,
        }
    }
    bytes.truncate(got);
    // The section starts at an aligned address (its alignment is at least
    // 16), so a boundary of the address is one of the section.
    Ok((0..bytes.len())
        .step_by(16)
        .any(|at| bytes[at..].starts_with(BUILD_INFO_MAGIC) && bytes.len() - at >= HEADER))
}

/// Whether the ELF file `f` (32 or 64 bits, either byte order) has a
/// section named `name`: its section headers and their name table read,
/// nothing else.
pub fn elf_has_section(
    f: &mut (impl std::io::Read + std::io::Seek),
    name: &str,
) -> std::io::Result<bool> {
    use std::io::SeekFrom;
    let mut ident = [0u8; 64];
    f.seek(SeekFrom::Start(0))?;
    f.read_exact(&mut ident)?;
    if &ident[..4] != b"\x7fELF" {
        return Ok(false);
    }
    let wide = ident[4] == 2;
    let little = ident[5] == 1;
    let u16_at = |b: &[u8], at: usize| -> u64 {
        let v = [b[at], b[at + 1]];
        (if little {
            u16::from_le_bytes(v)
        } else {
            u16::from_be_bytes(v)
        }) as u64
    };
    let u32_at = |b: &[u8], at: usize| -> u64 {
        let v = [b[at], b[at + 1], b[at + 2], b[at + 3]];
        (if little {
            u32::from_le_bytes(v)
        } else {
            u32::from_be_bytes(v)
        }) as u64
    };
    let u64_at = |b: &[u8], at: usize| -> u64 {
        let mut v = [0u8; 8];
        v.copy_from_slice(&b[at..at + 8]);
        if little {
            u64::from_le_bytes(v)
        } else {
            u64::from_be_bytes(v)
        }
    };
    let (shoff, shentsize, shnum, shstrndx) = if wide {
        (
            u64_at(&ident, 0x28),
            u16_at(&ident, 0x3a),
            u16_at(&ident, 0x3c),
            u16_at(&ident, 0x3e),
        )
    } else {
        (
            u32_at(&ident, 0x20),
            u16_at(&ident, 0x2e),
            u16_at(&ident, 0x30),
            u16_at(&ident, 0x32),
        )
    };
    let least = if wide { 0x40 } else { 0x28 };
    if shoff == 0 || shnum == 0 || shentsize < least || shstrndx >= shnum || shnum > 0xff00 {
        return Ok(false);
    }
    let mut table = vec![0u8; (shentsize * shnum) as usize];
    f.seek(SeekFrom::Start(shoff))?;
    f.read_exact(&mut table)?;
    let header = |i: u64| &table[(i * shentsize) as usize..((i + 1) * shentsize) as usize];
    // A section's name offset, file offset and size.
    let place = |h: &[u8]| -> (u64, u64, u64) {
        if wide {
            (u32_at(h, 0), u64_at(h, 0x18), u64_at(h, 0x20))
        } else {
            (u32_at(h, 0), u32_at(h, 0x10), u32_at(h, 0x14))
        }
    };
    let (_, names_at, names_len) = place(header(shstrndx));
    if names_len > 1 << 20 {
        return Ok(false);
    }
    let mut names = vec![0u8; names_len as usize];
    f.seek(SeekFrom::Start(names_at))?;
    f.read_exact(&mut names)?;
    let wanted = name.as_bytes();
    Ok((0..shnum).any(|i| {
        let (at, _, _) = place(header(i));
        let at = at as usize;
        names.get(at..at + wanted.len()) == Some(wanted) && names.get(at + wanted.len()) == Some(&0)
    }))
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
    fn a_package_launch_is_delves_debug_mode() {
        let mut l = Launch::new("app", Mode::Debug("/w/cmd/app".into()), Path::new("/w"));
        l.args = vec!["-v".into()];
        l.build_flags = vec!["-tags=x".into(), "-race".into()];
        l.env = vec![("A".into(), "1".into())];
        let start = launch(&l);
        assert_eq!(start.cwd(), Some(Path::new("/w")));
        assert!(!start.is_attach());
        let (_, a) = arguments(start);
        assert_eq!(a["request"], json!("launch"));
        assert_eq!(a["mode"], json!("debug"));
        assert_eq!(a["program"], json!("/w/cmd/app"));
        assert_eq!(a["args"], json!(["-v"]));
        assert_eq!(a["buildFlags"], json!(["-tags=x", "-race"]));
        assert_eq!(a["env"]["A"], json!("1"));
        assert_eq!(a["env"]["GOTOOLCHAIN"], json!("local"));
        assert_eq!(a["outputMode"], json!("remote"));
        assert_eq!(a["stopOnEntry"], json!(false));
        assert!(a.get("output").is_none());
        assert!(a.get("hideSystemGoroutines").is_none());
    }

    #[test]
    fn a_test_launch_runs_its_pattern_and_the_rows_toolchain_wins() {
        let mut l = Launch::new(
            "t",
            Mode::Test {
                package: "/w/pkg".into(),
                run: Some("^TestA$".into()),
            },
            Path::new("/w/pkg"),
        );
        l.args = vec!["-test.v".into()];
        l.env = vec![("GOTOOLCHAIN".into(), "go1.26.0".into())];
        let (_, a) = arguments(launch(&l));
        assert_eq!(a["mode"], json!("test"));
        assert_eq!(a["args"], json!(["-test.run", "^TestA$", "-test.v"]));
        assert_eq!(a["env"]["GOTOOLCHAIN"], json!("go1.26.0"));
        let exec = Launch::new("e", Mode::Exec("/w/bin/app".into()), Path::new("/w"));
        let (_, a) = arguments(launch(&exec));
        assert_eq!(a["mode"], json!("exec"));
        assert!(a.get("buildFlags").is_none());
    }

    #[test]
    fn the_program_is_built_in_the_sessions_folder() {
        let l = Launch::new("app", Mode::Debug("/w".into()), Path::new("/w"));
        let mut start = launch(&l);
        place_output(&mut start, Path::new("/run/user/1/weep-dap-1"));
        let (_, a) = arguments(start);
        let name = if cfg!(windows) {
            "__debug_bin.exe"
        } else {
            "__debug_bin"
        };
        assert_eq!(
            a["output"],
            json!(Path::new("/run/user/1/weep-dap-1").join(name))
        );
        // A built program, an attach: nothing to place.
        let mut exec = launch(&Launch::new(
            "e",
            Mode::Exec("/w/a".into()),
            Path::new("/w"),
        ));
        place_output(&mut exec, Path::new("/f"));
        assert!(arguments(exec).1.get("output").is_none());
        let mut attach = attach_local("p", 7, Path::new("/w"));
        place_output(&mut attach, Path::new("/f"));
        assert!(arguments(attach).1.get("output").is_none());
    }

    #[test]
    fn attaching_names_a_process_or_a_headless_delve() {
        let start = attach_local("p", 4242, Path::new("/w"));
        assert!(start.is_attach());
        assert_eq!(remote_address(&start), None);
        let (_, a) = arguments(start);
        assert_eq!(a["mode"], json!("local"));
        assert_eq!(a["processId"], json!(4242));
        let maps = [Substitute {
            from: "/w".into(),
            to: "/build/src".into(),
        }];
        let start = attach_remote("r", "127.0.0.1", 2345, &maps, Path::new("/w"));
        assert_eq!(remote_address(&start), Some(("127.0.0.1".into(), 2345)));
        let (attach, a) = arguments(start);
        assert!(attach);
        assert_eq!(a["mode"], json!("remote"));
        assert_eq!(
            a["substitutePath"],
            json!([{"from": "/w", "to": "/build/src"}])
        );
        // A program built on Windows: its paths as Go recorded them, with
        // `/`; the local side as written.
        let maps = [Substitute {
            from: r"C:\Users\u\here".into(),
            to: r"C:\Users\u\built".into(),
        }];
        let (_, a) = arguments(attach_remote("r", "h", 1, &maps, Path::new("/w")));
        assert_eq!(
            a["substitutePath"],
            json!([{"from": r"C:\Users\u\here", "to": "C:/Users/u/built"}])
        );
        let plain = attach_remote("r", "box", 1, &[], Path::new("/w"));
        assert!(arguments(plain).1.get("substitutePath").is_none());
        let l = Launch::new("app", Mode::Debug("/w".into()), Path::new("/w"));
        assert_eq!(remote_address(&launch(&l)), None);
    }

    #[test]
    fn delve_is_looked_for_where_go_install_puts_it() {
        let var = |name: &str| match name {
            "GOBIN" => Some("/g/bin".into()),
            "GOPATH" => Some(std::env::join_paths(["/p1", "/p2"]).unwrap()),
            _ => None,
        };
        assert_eq!(
            folders_of(var, Some("/h".into())),
            vec![
                PathBuf::from("/g/bin"),
                PathBuf::from("/p1/bin"),
                PathBuf::from("/p2/bin"),
                PathBuf::from("/h/go/bin")
            ]
        );
        // `GOPATH` unset is `~/go`: its `bin` once.
        let var = |name: &str| (name == "GOPATH").then(|| "/h/go".into());
        assert_eq!(
            folders_of(var, Some("/h".into())),
            vec![PathBuf::from("/h/go/bin")]
        );
        assert!(folders_of(|_| None, None).is_empty());
        // In WEEP's folder, by the install's place.
        let own = tempfile::tempdir().unwrap();
        let program = own.path().join(OWN_FOLDER).join(program_name());
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, "").unwrap();
        let found = find(Some(own.path())).unwrap();
        // The user's own Delve, where there is one, comes first.
        if crate::find_on_path("dlv").is_none()
            && program_folders()
                .iter()
                .all(|f| !f.join(program_name()).is_file())
        {
            assert_eq!(found, program);
        }
        let adapter = adapter(Some(own.path())).unwrap();
        assert_eq!(adapter.args, vec!["dap".to_string()]);
        assert!(!adapter.server && !adapter.is_lldb());
    }

    #[test]
    fn a_missing_delve_is_said_with_its_install_line() {
        assert!(missing().ends_with("go install github.com/go-delve/delve/cmd/dlv@latest"));
        if let Some(install) = install_command(Path::new("/own"), Path::new("/w")) {
            assert_eq!(install.args, ["install", PACKAGE]);
            assert_eq!(install.folder, Path::new("/own").join("dlv"));
            assert!(install
                .env
                .contains(&("GOBIN".into(), Some(install.folder.display().to_string()))));
            assert!(install
                .env
                .contains(&("GOTOOLCHAIN".into(), Some("local".into()))));
        }
    }

    #[test]
    fn a_go_program_is_known_by_its_build_info() {
        use std::io::Cursor;
        // A minimal ELF64 file: the header, two sections (the null one and
        // the name table) and a third named `.go.buildinfo`.
        fn elf(name: &str) -> Vec<u8> {
            let names = format!("\0.shstrtab\0{name}\0");
            let mut f = vec![0u8; 0x40];
            f[..4].copy_from_slice(b"\x7fELF");
            f[4] = 2;
            f[5] = 1;
            let names_at = f.len() as u64;
            f.extend_from_slice(names.as_bytes());
            while !f.len().is_multiple_of(8) {
                f.push(0);
            }
            let shoff = f.len() as u64;
            let section = |name: u32, at: u64, size: u64| {
                let mut h = vec![0u8; 0x40];
                h[..4].copy_from_slice(&name.to_le_bytes());
                h[0x18..0x20].copy_from_slice(&at.to_le_bytes());
                h[0x20..0x28].copy_from_slice(&size.to_le_bytes());
                h
            };
            f.extend(section(0, 0, 0));
            f.extend(section(1, names_at, names.len() as u64));
            f.extend(section(11, 0, 0));
            f[0x28..0x30].copy_from_slice(&shoff.to_le_bytes());
            f[0x3a..0x3c].copy_from_slice(&0x40u16.to_le_bytes());
            f[0x3c..0x3e].copy_from_slice(&3u16.to_le_bytes());
            f[0x3e..0x40].copy_from_slice(&1u16.to_le_bytes());
            f
        }
        let go = elf(".go.buildinfo");
        assert!(elf_has_section(&mut Cursor::new(go), ".go.buildinfo").unwrap());
        let other = elf(".go.buildinfoX");
        assert!(!elf_has_section(&mut Cursor::new(other), ".go.buildinfo").unwrap());
        assert!(!elf_has_section(&mut Cursor::new(b"#!/bin/sh\n".repeat(10)), ".x").unwrap());
        // This process is Rust's, not Go's.
        assert!(!is_go_process(std::process::id()));
    }

    #[test]
    fn a_go_program_for_macos_is_known_by_its_section() {
        use std::io::Cursor;
        // A minimal 64-bit Mach-O file: its header, a load command that is
        // no segment, and a segment with two sections, `name` the second.
        fn macho(name: &str) -> Vec<u8> {
            let mut commands = Vec::new();
            commands.extend_from_slice(&0x1bu32.to_le_bytes());
            commands.extend_from_slice(&24u32.to_le_bytes());
            commands.extend_from_slice(&[0; 16]);
            let mut segment = vec![0u8; 72 + 2 * 80];
            segment[..4].copy_from_slice(&0x19u32.to_le_bytes());
            segment[4..8].copy_from_slice(&(72u32 + 2 * 80).to_le_bytes());
            segment[72..78].copy_from_slice(b"__data");
            segment[152..152 + name.len()].copy_from_slice(name.as_bytes());
            commands.extend(segment);
            let mut f = vec![0u8; 32];
            f[..4].copy_from_slice(&0xfeed_facfu32.to_le_bytes());
            f[16..20].copy_from_slice(&2u32.to_le_bytes());
            f[20..24].copy_from_slice(&(commands.len() as u32).to_le_bytes());
            f.extend(commands);
            f
        }
        let has = |f: Vec<u8>| macho_has_section(&mut Cursor::new(f), "__go_buildinfo").unwrap();
        assert!(has(macho("__go_buildinfo")));
        // The name fills all 16 bytes: another section.
        assert!(!has(macho("__go_buildinfoX")));
        assert!(!has(macho("__const")));
        assert!(!has(b"#!/bin/sh\n".repeat(10)));
        // A universal file: any slice will do.
        let universal = |slices: [Vec<u8>; 2]| {
            let mut f = vec![0u8; 0x100];
            f[..4].copy_from_slice(&0xcafe_babeu32.to_be_bytes());
            f[4..8].copy_from_slice(&2u32.to_be_bytes());
            for (i, slice) in slices.iter().enumerate() {
                let at = f.len() as u32;
                f[8 + i * 20 + 8..8 + i * 20 + 12].copy_from_slice(&at.to_be_bytes());
                f.extend(slice);
            }
            f
        };
        assert!(has(universal([macho("__const"), macho("__go_buildinfo")])));
        assert!(!has(universal([macho("__const"), macho("__data")])));
        // A Java class file has the universal file's magic.
        let mut class = vec![0u8; 64];
        class[..8].copy_from_slice(&[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 65]);
        assert!(!has(class));
    }

    #[test]
    fn a_go_program_for_windows_is_known_by_its_build_info() {
        use std::io::Cursor;
        // A minimal PE file: the DOS header, the PE signature and COFF
        // header, no optional header, a `.text` section and a data section
        // (initialised, readable, writable) whose head is `data`.
        fn pe(data: &[u8], characteristics: u32) -> Vec<u8> {
            let mut f = vec![0u8; 0x40];
            f[..2].copy_from_slice(b"MZ");
            f[0x3c..0x40].copy_from_slice(&0x40u32.to_le_bytes());
            f.extend_from_slice(b"PE\0\0");
            let mut coff = [0u8; 20];
            coff[2..4].copy_from_slice(&2u16.to_le_bytes());
            f.extend_from_slice(&coff);
            let raw_at = 0x200u32;
            let section = |name: &[u8], address: u32, raw: u32, chars: u32| {
                let mut h = [0u8; 40];
                h[..name.len()].copy_from_slice(name);
                h[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
                h[12..16].copy_from_slice(&address.to_le_bytes());
                h[16..20].copy_from_slice(&(data.len() as u32).to_le_bytes());
                h[20..24].copy_from_slice(&raw.to_le_bytes());
                h[36..40].copy_from_slice(&chars.to_le_bytes());
                h
            };
            f.extend(section(b".text", 0x1000, raw_at, 0x6000_0020));
            f.extend(section(b".data", 0x2000, raw_at, characteristics));
            f.resize(raw_at as usize, 0);
            f.extend_from_slice(data);
            f
        }
        let mut info = vec![0u8; 48];
        info[16..30].copy_from_slice(BUILD_INFO_MAGIC);
        let data = 0xC000_0040;
        assert!(pe_has_build_info(&mut Cursor::new(pe(&info, data))).unwrap());
        // Go's linker aligns the section to 32 bytes: still data.
        assert!(pe_has_build_info(&mut Cursor::new(pe(&info, data | 0x0060_0000))).unwrap());
        // Off a 16-byte boundary, or with no header after it: not Go's.
        let mut odd = vec![0u8; 48];
        odd[8..22].copy_from_slice(BUILD_INFO_MAGIC);
        assert!(!pe_has_build_info(&mut Cursor::new(pe(&odd, data))).unwrap());
        assert!(!pe_has_build_info(&mut Cursor::new(pe(&info[..40], data))).unwrap());
        // The magic in a section that is not writable data: not looked at.
        assert!(!pe_has_build_info(&mut Cursor::new(pe(&info, 0x4000_0040))).unwrap());
        assert!(!pe_has_build_info(&mut Cursor::new(b"#!/bin/sh\n".repeat(10))).unwrap());
    }

    /// This test's own executable is a PE file Rust's linker made: no Go
    /// build info in it, read through the process's own image name.
    #[cfg(windows)]
    #[test]
    fn a_windows_process_is_read_from_its_image() {
        let exe = process_image(std::process::id()).expect("this process's image");
        assert_eq!(
            exe.canonicalize().unwrap(),
            std::env::current_exe().unwrap().canonicalize().unwrap()
        );
        let mut f = std::fs::File::open(exe).unwrap();
        assert!(!pe_has_build_info(&mut f).unwrap());
        assert!(process_image(u32::MAX - 2).is_none());
    }
}
