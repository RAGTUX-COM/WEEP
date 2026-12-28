//! WEEP's toolchains (M10), free of gpui: Fleet's `toolchains` setting and
//! `select-toolchain` action, for every language that supplies a kind.
//!
//! - [`Kind`]: what a language supplies, as data and three functions: its
//!   id (the `kind` of a `toolchains` entry), its name, the file extensions
//!   that make it present in a workspace, how its toolchains are found
//!   ([`Kind::discover`], file reads only), how one is asked for its version
//!   ([`Kind::probe`], which runs it) and when a command line picks its own
//!   toolchain ([`Kind::opt_out`]). [`kinds`] is the table: Rust's row
//!   ([`rust`]), Node.js's ([`node`], the web pack), Python's
//!   ([`python`], the Python pack), the .NET SDK's ([`dotnet::sdk`],
//!   the C# and F# pack), Go's ([`go::toolchain`], the Go pack) and the
//!   JDK's ([`jdk`], the Java and Kotlin pack). The language table's rows
//!   name them.
//! - [`Toolchain`]: one found, as the list shows it (name, version, where
//!   it was found) and as a process gets it (its programs by name, the
//!   folders put first on `PATH`, the variables set).
//! - [`Discovery`]: a kind's toolchains for a workspace, with the one its
//!   own rules pick when nothing is chosen ([`Discovery::detected`]).
//! - The **resolver**: the toolchains chosen per workspace root
//!   ([`activate`]) and [`command`]/[`resolve`], through which every process
//!   of a language's tools starts (the language server, the runs, the
//!   tests, the build tool's jobs, the debugger's build, the version
//!   probes). A process started in a folder under a root gets that root's
//!   choice: a bare program name that a chosen toolchain has becomes that
//!   toolchain's program, and the toolchain's variables and `PATH` go with
//!   it. With nothing chosen the resolver changes nothing, so a workspace
//!   whose user never chose runs what it ran before.
//! - [`dotnet`]: the environment of every .NET process WEEP starts
//!   ([`environment_of`] and [`environment_of_at`] by name), and the .NET
//!   SDK's kind.
//! - [`go`]: the environment of every Go process WEEP starts (the Go pack),
//!   and the Go toolchain's kind.
//! - [`jvm`]: the environment of every JVM WEEP starts for a language
//!   server (the Java and Kotlin pack): no host name resolves.
//! - [`jdk`]: the JDK's kind, and what the JDK chosen for a workspace
//!   gives a Java language server: its settings ([`settings_of`]) and a
//!   JVM it runs on ([`environment_of_at`]).
//! - On Windows, [`job`]: a process and all it starts as one Job Object,
//!   killed together (a debug server's tree, a formatter's leftovers).

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub mod dotnet;
pub mod go;
pub mod jdk;
#[cfg(windows)]
pub mod job;
pub mod jvm;
pub mod node;
pub mod python;
pub mod rust;

/// A kind of toolchain, supplied by a language.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    /// The `kind` of a `toolchains` entry.
    pub id: &'static str,
    /// The language's name, for titles and tooltips.
    pub name: &'static str,
    /// A file with one of these extensions makes the kind present in a
    /// workspace (rule 4 of admission: nothing shows before).
    pub extensions: &'static [&'static str],
    /// The toolchains on this machine for the workspace at the given root,
    /// from files alone (no process starts).
    pub discover: fn(&Path) -> Discovery,
    /// A toolchain named by its folder (a `toolchains` entry whose key is a
    /// path), when the folder holds one.
    pub from_folder: fn(&Path) -> Option<Toolchain>,
    /// Fills in what only running the toolchains tells (their versions;
    /// the version manager's own answer to which one is detected). Starts
    /// processes: call it off the UI thread, and only once the user wants
    /// the answer or the language's tools run anyway.
    pub probe: fn(&Path, &mut Discovery),
    /// Whether a command line names its own toolchain, which the choice
    /// then leaves alone (`cargo +nightly ...`): the program's file name
    /// and its first argument.
    pub opt_out: fn(&str, Option<&str>) -> bool,
    /// The programs whose path the selector shows for a toolchain, the
    /// first it has (M12).
    pub programs: &'static [&'static str],
    /// The line that installs a toolchain the workspace names and the
    /// machine lacks (WEEP installs none; M12).
    pub install: fn(&str) -> String,
    /// What the language calls one of its toolchains, in the status item's
    /// tooltip and the selector's add row ("Select Rust Toolchain...",
    /// Fleet's "Select Node.js Interpreter...").
    pub noun: &'static str,
    /// Fleet's settings key that lists further toolchains of the kind by
    /// their paths (`nodejs.interpreters`), where Fleet has one: each
    /// entry is read with [`Kind::from_folder`], and the selector's "Edit
    /// in settings.json" opens the user's file at it, as Fleet's does.
    pub list_key: Option<&'static str>,
    /// A bare program of the kind does not read the workspace's pin by
    /// itself (`node` knows nothing of an `.nvmrc`; `cargo` through rustup
    /// reads `rust-toolchain.toml`), so the detected toolchain is applied
    /// where the user chose none. False also where a bare program reads no
    /// pin but WEEP is to change nothing unchosen: the JDK's (the owner's
    /// decision of 2026-12-22, as the .NET SDK's), whose detected JDK is
    /// shown and applied only once chosen.
    pub follows_pin: bool,
    /// Fleet's keys naming a program the kind's discovery asks, with the
    /// program's name (`poetry.executable`, `poetry`): read from the
    /// user's own settings alone (a cloned repository names no program
    /// WEEP runs) and handed in with [`set_programs`]; without one the
    /// program is looked for on `PATH`.
    pub program_keys: &'static [(&'static str, &'static str)],
    /// Fleet's key that puts the workspace's toolchain into a new terminal
    /// (`python.terminal.activateVirtualEnv`), on unless the settings turn
    /// it off: a toolchain that sets variables of its own (an environment)
    /// gives a new shell those variables and its folders first on `PATH`
    /// ([`terminal_env`]).
    pub terminal_key: Option<&'static str>,
    /// Fleet's key listing folders the kind's runs import from
    /// (`python.extraPaths`, put on `PYTHONPATH`): the app hands them in
    /// per workspace ([`set_run_paths`]) for the runs a library starts by
    /// itself (Coverage).
    pub run_paths_key: Option<&'static str>,
}

/// Every kind WEEP knows (M11 moves this table into the language table).
pub fn kinds() -> &'static [Kind] {
    static KINDS: [Kind; 6] = [
        rust::KIND,
        node::KIND,
        python::KIND,
        dotnet::KIND,
        go::KIND,
        jdk::KIND,
    ];
    &KINDS
}

/// The environment a family of tools needs on every process WEEP starts of
/// it, by the name a language server's row (`weep_lang::Server::environment`),
/// a formatter's row and an install manager give: each variable set, or
/// taken away with `None`; nothing for a name of no such family. `dotnet`
/// is the .NET SDK's ([`dotnet::environment`]), `go` Go's
/// ([`go::environment`]: no toolchain or module downloaded), `jvm` a
/// JVM's kept off the network ([`jvm::environment`]) and `jvm.online` the
/// same let onto it ([`jvm::online_environment`]); `node.confined` keeps a
/// Node.js server's reads to its workspace ([`node::confined`]), so to
/// nothing here, where none is named; `path.only` keeps a server from
/// starting a program of the workspace's by its bare name ([`path_only`]).
pub fn environment_of(name: &str) -> Vec<(String, Option<String>)> {
    match name {
        "dotnet" => dotnet::environment(),
        "go" => go::environment(),
        "jvm" => jvm::environment(),
        "jvm.online" => jvm::online_environment(),
        "node.confined" => node::confined::environment(&[]),
        "path.only" => path_only(),
        _ => Vec::new(),
    }
}

/// Windows looks for a program named without a folder in the working
/// folder first, which for a language server is the workspace: a cloned
/// repository's `shellcheck.exe` would run in place of the user's. This
/// variable takes the folder out of the search, for Windows' own and for
/// Node.js' (libuv's); it means nothing on another system.
fn path_only() -> Vec<(String, Option<String>)> {
    let name = "NoDefaultCurrentDirectoryInExePath";
    vec![(name.to_string(), Some("1".to_string()))]
}

/// [`environment_of`] for a process started in `dir`: the toolchain
/// chosen for the workspace holding it is kept (the .NET SDK's install as
/// `DOTNET_ROOT`, [`dotnet::environment_at`]); a JVM's language server
/// runs on a JDK it can run on where the chosen one, or with none chosen
/// the environment's, is too old for it or missing
/// ([`jdk::server::environment`]).
pub fn environment_of_at(name: &str, dir: &Path) -> Vec<(String, Option<String>)> {
    match name {
        "dotnet" => dotnet::environment_at(dir),
        "go" => go::environment(),
        "jvm" | "jvm.online" => {
            let mut env = environment_of(name);
            env.extend(jdk::server::environment(dir));
            env
        }
        "node.confined" => node::confined::environment(&[dir.to_path_buf()]),
        "path.only" => path_only(),
        _ => Vec::new(),
    }
}

/// What the toolchain of `kind` chosen for `dir` gives a language server
/// of the kind started there, by the kind's id (a server row's
/// `toolchain`): values at JSON pointers into the server's own section,
/// each laid where the settings hold none. The JDK's: the chosen JDK as
/// the server's runtime and Gradle's ([`jdk::server::settings`]; with none
/// chosen, nothing but where the server had to leave the environment's
/// JDK). Nothing for the other kinds.
pub fn settings_of(kind: &str, dir: &Path) -> Vec<(String, serde_json::Value)> {
    match kind {
        jdk::ID => jdk::server::settings(dir),
        _ => Vec::new(),
    }
}

/// The kind with this id.
pub fn kind(id: &str) -> Option<&'static Kind> {
    kinds().iter().find(|k| k.id == id)
}

impl Kind {
    /// Whether a workspace file at `path` (relative or not) is this kind's.
    pub fn owns(&self, path: &str) -> bool {
        Path::new(path)
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|e| self.extensions.iter().any(|x| x.eq_ignore_ascii_case(e)))
    }

    /// [`Kind::discover`], with the toolchain a chosen key names by its
    /// folder added when discovery did not find it.
    pub fn discover_with(&self, root: &Path, chosen: Option<&str>) -> Discovery {
        let mut found = (self.discover)(root);
        if let Some(key) = chosen {
            let path = Path::new(key);
            if found.find(key).is_none() && path.is_absolute() {
                if let Some(t) = (self.from_folder)(path) {
                    found.toolchains.push(t);
                }
            }
        }
        found
    }
}

/// A toolchain found on this machine.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toolchain {
    /// Its kind's id.
    pub kind: &'static str,
    /// What a `toolchains` entry names it by: stable across runs (a version
    /// manager's name for it, `PATH`, or its folder).
    pub key: String,
    /// The list's text.
    pub name: String,
    /// The short form the status bar shows before the version.
    pub short: String,
    /// Its version, once known (from a file, or from [`Kind::probe`]).
    pub version: Option<String>,
    /// Where it was found ("rustup", "PATH", a file's name).
    pub source: String,
    /// Its folder, when it has one of its own.
    pub home: Option<PathBuf>,
    /// Its programs by name (without the platform's executable suffix).
    pub tools: Vec<(String, PathBuf)>,
    /// Folders put first on `PATH` for its processes.
    pub path: Vec<PathBuf>,
    /// Variables set for its processes.
    pub env: Vec<(String, String)>,
    /// What tells it apart from the others of its kind in the selector's
    /// row, where its version and path do not (the Python kind's `venv`,
    /// `Poetry`, `conda: base`, `pyenv 3.12.4`); none for a kind whose
    /// rows differ by their versions.
    pub tag: Option<String>,
    /// The project folder whose toolchain it is, where the toolchain lies
    /// outside it (Poetry's and pipenv's environments, kept in a folder of
    /// the tool's own): detection takes it for that project's.
    pub project: Option<PathBuf>,
}

impl Toolchain {
    /// The program it has under `name` (`cargo`, `cargo.exe`).
    pub fn tool(&self, name: &str) -> Option<&Path> {
        let name = strip_exe(name);
        self.tools
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, p)| p.as_path())
    }

    /// The status bar's words: the short name and the version.
    pub fn label(&self) -> String {
        match &self.version {
            Some(v) if !self.short.contains(v.as_str()) => format!("{} {v}", self.short),
            _ => self.short.clone(),
        }
    }
}

fn strip_exe(name: &str) -> &str {
    name.strip_suffix(".exe").unwrap_or(name)
}

/// A kind's toolchains for one workspace.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Discovery {
    pub toolchains: Vec<Toolchain>,
    /// The key of the one the kind's own rules pick when nothing is chosen
    /// (what a bare `cargo` in the workspace runs).
    pub detected: Option<String>,
    /// Why that one ("rustup default", "rust-toolchain.toml", "PATH").
    pub reason: Option<String>,
    /// What the workspace asks for and this machine lacks (a pinned
    /// channel nobody installed); WEEP installs nothing.
    pub missing: Option<String>,
}

impl Discovery {
    pub fn find(&self, key: &str) -> Option<&Toolchain> {
        self.toolchains.iter().find(|t| t.key == key)
    }

    /// The toolchain in use: the chosen one when it is here, else the
    /// detected one, else the first.
    pub fn effective(&self, chosen: Option<&str>) -> Option<&Toolchain> {
        chosen
            .and_then(|k| self.find(k))
            .or_else(|| self.detected.as_deref().and_then(|k| self.find(k)))
            .or_else(|| self.toolchains.first())
    }

    /// Whether `key` is chosen but not on this machine.
    pub fn chosen_missing(&self, chosen: Option<&str>) -> bool {
        chosen.is_some_and(|k| self.find(k).is_none())
    }
}

// ---- programs named by the settings -----------------------------------------------

/// The programs the user's settings name for the kinds' discovery
/// ([`Kind::program_keys`]), by program name.
static PROGRAMS: Mutex<Vec<(String, PathBuf)>> = Mutex::new(Vec::new());

/// Sets the programs the user's settings name (each kind's
/// [`Kind::program_keys`], read by the app), replacing those set before.
/// Whether anything changed.
pub fn set_programs(programs: Vec<(String, PathBuf)>) -> bool {
    let mut all = PROGRAMS.lock().unwrap_or_else(|e| e.into_inner());
    let changed = *all != programs;
    *all = programs;
    changed
}

/// The program the settings name for `name` (`poetry`), if they do.
pub fn program_setting(name: &str) -> Option<PathBuf> {
    let all = PROGRAMS.lock().unwrap_or_else(|e| e.into_inner());
    all.iter().find(|(n, _)| n == name).map(|(_, p)| p.clone())
}

/// The program a kind's discovery asks: the one the settings name when it
/// is there, else the first `name` on `path` that is no version
/// manager's shim.
pub fn program(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    if let Some(set) = program_setting(name) {
        let set = match set.to_str().and_then(|s| s.strip_prefix("~/")) {
            Some(rest) => home().map(|h| h.join(rest)).unwrap_or(set),
            None => set,
        };
        return if set.components().count() == 1 {
            find_on(&set.to_string_lossy(), path)
        } else {
            set.is_file().then_some(set)
        };
    }
    find_on(name, path).filter(|p| !python::is_shim(p))
}

// ---- folders the runs import from --------------------------------------------------

/// The folders of each workspace root's runs, by kind
/// ([`Kind::run_paths_key`]).
static RUN_PATHS: Mutex<Vec<(PathBuf, String, Vec<PathBuf>)>> = Mutex::new(Vec::new());

/// Sets the folders the runs of `kind` under `root` import from (absolute;
/// none takes them away).
pub fn set_run_paths(root: &Path, kind: &str, dirs: Vec<PathBuf>) {
    let mut all = RUN_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|(r, k, _)| !(r == root && k == kind));
    if !dirs.is_empty() {
        all.push((root.to_path_buf(), kind.to_string(), dirs));
    }
}

/// The folders the runs of `kind` in `dir` import from: those of the
/// deepest root holding it.
pub fn run_paths(kind: &str, dir: &Path) -> Vec<PathBuf> {
    let dir = absolute(dir);
    let all = RUN_PATHS.lock().unwrap_or_else(|e| e.into_inner());
    all.iter()
        .filter(|(root, k, _)| k == kind && dir.starts_with(root))
        .max_by_key(|(root, _, _)| root.components().count())
        .map(|(_, _, dirs)| dirs.clone())
        .unwrap_or_default()
}

// ---- the terminal ------------------------------------------------------------------

/// What a new terminal in `dir` gets of the toolchains applied there, for
/// the kinds whose [`Kind::terminal_key`] `on` says is on: each such
/// toolchain that sets variables of its own (an environment) sets them,
/// and its folders go first on `PATH` (`inherited_path` after them). The
/// plain form of an environment's activation, for any shell: no script is
/// sourced and nothing is typed into the shell.
pub fn terminal_env(
    toolchains: &[Toolchain],
    on: impl Fn(&str) -> bool,
    inherited_path: Option<OsString>,
) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = Vec::new();
    let mut front: Vec<PathBuf> = Vec::new();
    for t in toolchains {
        let Some(key) = kind(t.kind).and_then(|k| k.terminal_key) else {
            continue;
        };
        if t.env.is_empty() || !on(key) {
            continue;
        }
        for (k, v) in &t.env {
            env.retain(|(o, _)| o != k);
            env.push((k.clone(), v.clone()));
        }
        front.extend(t.path.iter().cloned());
    }
    if !front.is_empty() {
        let rest = inherited_path
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default();
        let mut dirs = front;
        for d in rest {
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        if let Some(joined) = std::env::join_paths(dirs)
            .ok()
            .and_then(|p| p.into_string().ok())
        {
            env.push(("PATH".into(), joined));
        }
    }
    env
}

/// Whether a toolchain is still on disk: the first of its kind's programs
/// it has, else its folder (a link whose target went counts as gone).
pub fn still_there(t: &Toolchain) -> bool {
    let program = kind(t.kind)
        .and_then(|k| k.programs.iter().find_map(|p| t.tool(p)))
        .map(Path::to_path_buf);
    match (program, &t.home) {
        (Some(p), _) => p.exists(),
        (None, Some(home)) => home.exists(),
        (None, None) => true,
    }
}

// ---- the resolver ----------------------------------------------------------------

/// The chosen toolchains of each workspace root.
static ACTIVE: Mutex<Vec<(PathBuf, Vec<Toolchain>)>> = Mutex::new(Vec::new());

fn active_lock() -> MutexGuard<'static, Vec<(PathBuf, Vec<Toolchain>)>> {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Makes `toolchain` the one of its kind for every process started under
/// `root`; `None` takes the kind's choice away (the processes then run
/// what they would without WEEP).
pub fn activate(root: &Path, kind: &str, toolchain: Option<Toolchain>) {
    let mut all = active_lock();
    let ix = match all.iter().position(|(r, _)| r == root) {
        Some(ix) => ix,
        None => {
            all.push((root.to_path_buf(), Vec::new()));
            all.len() - 1
        }
    };
    let list = &mut all[ix].1;
    list.retain(|t| t.kind != kind);
    list.extend(toolchain);
    if list.is_empty() {
        all.remove(ix);
    }
}

/// Forgets every choice for `root` (its window closed).
pub fn deactivate(root: &Path) {
    active_lock().retain(|(r, _)| r != root);
}

/// The toolchains chosen for processes in `dir`: those of the deepest
/// activated root holding it.
pub fn active(dir: &Path) -> Vec<Toolchain> {
    let dir = absolute(dir);
    let all = active_lock();
    all.iter()
        .filter(|(root, _)| dir.starts_with(root))
        .max_by_key(|(root, _)| root.components().count())
        .map(|(_, list)| list.clone())
        .unwrap_or_default()
}

/// The chosen toolchain of `kind` for processes in `dir`.
pub fn active_of(kind: &str, dir: &Path) -> Option<Toolchain> {
    active(dir).into_iter().find(|t| t.kind == kind)
}

fn absolute(dir: &Path) -> PathBuf {
    if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|c| c.join(dir))
            .unwrap_or_else(|_| dir.to_path_buf())
    }
}

/// What a process becomes under the choice: its program and the
/// variables set for it (over the inherited environment).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Resolved {
    pub program: PathBuf,
    pub env: Vec<(OsString, OsString)>,
    /// The toolchains that applied, by key.
    pub applied: Vec<String>,
}

impl Resolved {
    /// The program a spawn names. Windows starts a bare name only as an
    /// `.exe`, and npm, pnpm, yarn and Maven are `.cmd` files, Gradle a
    /// `.bat` file: one found on the
    /// `PATH` the process gets (`own_path` when the caller sets one, else
    /// the one set here, else WEEP's own) is named whole. The standard
    /// library then quotes the arguments for `cmd`, and refuses those it
    /// cannot. Elsewhere the program as it is.
    pub fn spawned(&self, own_path: Option<&OsStr>) -> PathBuf {
        if !cfg!(windows) {
            return self.program.clone();
        }
        let path = own_path
            .map(OsString::from)
            .or_else(|| {
                let mut set = self.env.iter().rev();
                set.find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
                    .map(|(_, v)| v.clone())
            })
            .or_else(|| std::env::var_os("PATH"));
        script_on(&self.program, path.as_deref()).unwrap_or_else(|| self.program.clone())
    }
}

/// The `.cmd` or `.bat` file a bare `program` without a suffix means on
/// `path`, when no `.exe` of that name comes before it (Windows; nowhere
/// else is one found). Gradle's launcher is `gradle.bat`, Maven's
/// `mvn.cmd`.
pub fn script_on(program: &Path, path: Option<&OsStr>) -> Option<PathBuf> {
    if program.components().count() != 1 || program.extension().is_some() {
        return None;
    }
    let found = find_on(program.to_str()?, path)?;
    found
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("bat"))
        .then_some(found)
}

/// `program` with `args`, started in `dir`, under the choice for `dir`.
pub fn resolve<S: AsRef<OsStr>>(program: &Path, args: &[S], dir: &Path) -> Resolved {
    resolve_with(program, args, &active(dir), std::env::var_os("PATH"))
}

/// [`resolve`] against given toolchains and an inherited `PATH`.
pub fn resolve_with<S: AsRef<OsStr>>(
    program: &Path,
    args: &[S],
    toolchains: &[Toolchain],
    inherited_path: Option<OsString>,
) -> Resolved {
    let mut out = Resolved {
        program: program.to_path_buf(),
        ..Resolved::default()
    };
    if toolchains.is_empty() {
        return out;
    }
    let file = program
        .file_name()
        .and_then(OsStr::to_str)
        .map(strip_exe)
        .unwrap_or_default()
        .to_string();
    let first = args.first().and_then(|a| a.as_ref().to_str());
    let bare = program.components().count() == 1 && !program.is_absolute();
    let mut path_front: Vec<PathBuf> = Vec::new();
    for t in toolchains {
        let Some(kind) = kind(t.kind) else { continue };
        if (kind.opt_out)(&file, first) {
            continue;
        }
        if bare {
            if let Some(p) = t.tool(&file) {
                out.program = p.to_path_buf();
            }
        }
        for (k, v) in &t.env {
            out.env.retain(|(ok, _)| ok != OsStr::new(k));
            out.env.push((k.into(), v.into()));
        }
        path_front.extend(t.path.iter().cloned());
        out.applied.push(t.key.clone());
    }
    if !path_front.is_empty() {
        let rest = inherited_path
            .map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
            .unwrap_or_default();
        let mut dirs = path_front;
        for d in rest {
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
        if let Ok(joined) = std::env::join_paths(dirs) {
            out.env.push(("PATH".into(), joined));
        }
    }
    out
}

/// A `std::process::Command` for `program` with `args`, under the choice
/// for `dir` (the program replaced, the variables set). The caller sets
/// the directory, its own variables (which win), the pipes.
pub fn command<S: AsRef<OsStr>>(
    program: impl AsRef<Path>,
    args: &[S],
    dir: &Path,
) -> std::process::Command {
    let resolved = resolve(program.as_ref(), args, dir);
    let mut cmd = std::process::Command::new(resolved.spawned(None));
    cmd.args(args);
    for (k, v) in &resolved.env {
        cmd.env(k, v);
    }
    cmd
}

// ---- shared by the kinds ---------------------------------------------------------

/// On Windows, starts the process without a console window: WEEP's release
/// build has none to share, so a console program started from it (a probe)
/// would flash one up. Nothing elsewhere.
pub fn no_window(command: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = command;
}

/// The first `name` (with the platform's executable suffixes) on `path`.
/// On Windows a folder's `.exe`, then `.cmd`, then `.bat` (Gradle's `bin`
/// holds the shell script `gradle` beside `gradle.bat`, which is the one
/// Windows starts); the name as given only when it ends in one of them: a
/// file without one (pyenv-win's shell-script shims beside their `.bat`)
/// is no program Windows starts.
pub fn find_on(name: &str, path: Option<&OsStr>) -> Option<PathBuf> {
    let path = path?;
    let names: Vec<String> = if cfg!(windows) {
        let lower = name.to_ascii_lowercase();
        let mut names = vec![
            format!("{name}.exe"),
            format!("{name}.cmd"),
            format!("{name}.bat"),
        ];
        if [".exe", ".cmd", ".bat", ".com"]
            .iter()
            .any(|s| lower.ends_with(s))
        {
            names.push(name.into());
        }
        names
    } else {
        vec![name.into()]
    };
    std::env::split_paths(path).find_map(|dir| {
        names
            .iter()
            .map(|n| dir.join(n))
            .find(|candidate| candidate.is_file())
    })
}

/// The programs in a folder, by name without the executable suffix.
pub fn tools_in(bin: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(bin) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?;
            if cfg!(windows) && !name.ends_with(".exe") {
                return None;
            }
            Some((strip_exe(name).to_string(), p.clone()))
        })
        .collect();
    out.sort();
    out
}

/// A path as Windows writes it to a program: `canonicalize` gives the
/// verbatim form (`\\?\C:\…`), which Node.js cannot start a script from
/// (its `realpath` reads `C:` as a folder) and cmd.exe cannot run in. A
/// drive's path loses the prefix; a UNC path and every path elsewhere stay
/// as they are.
pub fn drive_path(path: PathBuf) -> PathBuf {
    if !cfg!(windows) {
        return path;
    }
    let plain = path
        .to_str()
        .and_then(|s| s.strip_prefix(r"\\?\"))
        .filter(|rest| {
            let b = rest.as_bytes();
            b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\'
        });
    match plain {
        Some(rest) => PathBuf::from(rest),
        None => path,
    }
}

/// The user's home folder.
pub fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// `path` with the home folder written `~`, for the list.
pub fn tilde(path: &Path) -> String {
    if let Some(home) = home() {
        if let Ok(rest) = path.strip_prefix(&home) {
            return if rest.as_os_str().is_empty() {
                "~".into()
            } else {
                format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display())
            };
        }
    }
    path.display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(key: &str, bin: &str) -> Toolchain {
        Toolchain {
            kind: "rust",
            key: key.into(),
            name: key.into(),
            short: key.into(),
            tools: vec![
                ("cargo".into(), PathBuf::from(bin).join("cargo")),
                ("rustc".into(), PathBuf::from(bin).join("rustc")),
            ],
            path: vec![PathBuf::from(bin)],
            env: vec![("CARGO".into(), format!("{bin}/cargo"))],
            ..Toolchain::default()
        }
    }

    #[test]
    fn nothing_chosen_changes_nothing() {
        let r = resolve_with::<&str>(Path::new("cargo"), &["build"], &[], None);
        assert_eq!(r.program, PathBuf::from("cargo"));
        assert!(r.env.is_empty() && r.applied.is_empty());
    }

    #[test]
    fn a_bare_name_becomes_the_toolchains_program() {
        let t = chain("beta", "/tc/bin");
        let r = resolve_with(
            Path::new("cargo"),
            &["test"],
            std::slice::from_ref(&t),
            Some(OsString::from("/usr/bin")),
        );
        assert_eq!(r.program, PathBuf::from("/tc/bin/cargo"));
        assert!(r.env.contains(&("CARGO".into(), "/tc/bin/cargo".into())));
        let path = r.env.iter().find(|(k, _)| k == "PATH").unwrap();
        let dirs: Vec<PathBuf> = std::env::split_paths(&path.1).collect();
        assert_eq!(
            dirs,
            vec![PathBuf::from("/tc/bin"), PathBuf::from("/usr/bin")]
        );
        // A program it lacks keeps its name but gets the environment.
        let other = resolve_with::<&str>(Path::new("git"), &[], std::slice::from_ref(&t), None);
        assert_eq!(other.program, PathBuf::from("git"));
        assert_eq!(other.applied, vec!["beta".to_string()]);
        // A path is left as it is.
        let abs = resolve_with::<&str>(Path::new("/x/cargo"), &[], &[t], None);
        assert_eq!(abs.program, PathBuf::from("/x/cargo"));
    }

    /// Windows: a drive's verbatim path loses its `\\?\`; a UNC one and a
    /// plain one stay.
    #[cfg(windows)]
    #[test]
    fn a_verbatim_drive_path_is_written_plain() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(drive_path(p(r"\\?\C:\w\a.ts")), p(r"C:\w\a.ts"));
        assert_eq!(drive_path(p(r"C:\w")), p(r"C:\w"));
        assert_eq!(
            drive_path(p(r"\\?\UNC\server\share\a")),
            p(r"\\?\UNC\server\share\a")
        );
        assert_eq!(drive_path(p(r"\\?\C:")), p(r"\\?\C:"));
        let real = std::fs::canonicalize(std::env::temp_dir()).unwrap();
        assert!(!drive_path(real).to_string_lossy().starts_with(r"\\"));
    }

    /// Windows: a bare name that is a `.cmd` file on the `PATH` is named
    /// whole; an `.exe` before it, a path and a name with a suffix are left
    /// to the system. The caller's own `PATH` comes before the one set.
    #[cfg(windows)]
    #[test]
    fn a_bare_name_is_its_cmd_file() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, other) = (dir.path().join("bin"), dir.path().join("other"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(bin.join("weep-says.cmd"), "").unwrap();
        std::fs::write(other.join("weep-says.exe"), "").unwrap();
        let path = |dirs: &[&Path]| std::env::join_paths(dirs).unwrap();
        let found = |name: &str, dirs: &[&Path]| script_on(Path::new(name), Some(&path(dirs)));
        let script = bin.join("weep-says.cmd");
        assert_eq!(found("weep-says", &[&bin, &other]), Some(script.clone()));
        assert_eq!(found("weep-says", &[&other, &bin]), None);
        assert_eq!(found("weep-says.cmd", &[&bin]), None);
        assert_eq!(found("./weep-says", &[&bin]), None);
        assert_eq!(found("weep-none", &[&bin]), None);
        // A `.bat` file (Gradle's `gradle.bat`) is one too, and comes
        // before the shell script of the same name beside it.
        let gradle = dir.path().join("gradle");
        std::fs::create_dir_all(&gradle).unwrap();
        std::fs::write(gradle.join("gradle"), "#!/bin/sh\n").unwrap();
        std::fs::write(gradle.join("gradle.bat"), "").unwrap();
        assert_eq!(
            found("gradle", &[&gradle, &bin]),
            Some(gradle.join("gradle.bat"))
        );
        assert_eq!(
            find_on("gradle", Some(&path(&[&gradle]))),
            Some(gradle.join("gradle.bat"))
        );

        let resolved = Resolved {
            program: "weep-says".into(),
            env: vec![("Path".into(), path(&[&bin]))],
            ..Resolved::default()
        };
        assert_eq!(resolved.spawned(None), script);
        assert_eq!(
            resolved.spawned(Some(&path(&[&other]))),
            PathBuf::from("weep-says")
        );
    }

    #[test]
    fn a_command_line_with_its_own_toolchain_is_left_alone() {
        let t = chain("beta", "/tc/bin");
        let r = resolve_with(Path::new("cargo"), &["+nightly", "build"], &[t], None);
        assert_eq!(r.program, PathBuf::from("cargo"));
        assert!(r.env.is_empty());
    }

    #[test]
    fn the_deepest_root_holding_the_folder_applies() {
        let outer = std::env::temp_dir().join("weep-toolchain-registry-outer");
        let inner = outer.join("inner");
        activate(&outer, "rust", Some(chain("a", "/a/bin")));
        activate(&inner, "rust", Some(chain("b", "/b/bin")));
        assert_eq!(active(&inner.join("src"))[0].key, "b");
        assert_eq!(active(&outer.join("src"))[0].key, "a");
        assert!(active(Path::new("/elsewhere")).is_empty());
        activate(&inner, "rust", None);
        assert_eq!(active(&inner)[0].key, "a");
        deactivate(&outer);
        assert!(active(&inner).is_empty());
    }

    #[test]
    fn the_effective_toolchain() {
        let d = Discovery {
            toolchains: vec![chain("a", "/a"), chain("b", "/b")],
            detected: Some("b".into()),
            ..Discovery::default()
        };
        assert_eq!(d.effective(None).unwrap().key, "b");
        assert_eq!(d.effective(Some("a")).unwrap().key, "a");
        assert_eq!(d.effective(Some("gone")).unwrap().key, "b");
        assert!(d.chosen_missing(Some("gone")) && !d.chosen_missing(Some("a")));
    }

    /// A new terminal gets an environment's variables and its folder first
    /// on `PATH`, for a kind whose terminal key is on; a toolchain that
    /// sets no variables (an interpreter of its own) and a kind without the
    /// key give nothing.
    #[test]
    fn a_terminal_gets_an_environment() {
        let venv = Toolchain {
            kind: "python",
            key: "/w/.venv".into(),
            path: vec![PathBuf::from("/w/.venv/bin")],
            env: vec![("VIRTUAL_ENV".into(), "/w/.venv".into())],
            ..Toolchain::default()
        };
        let base = Toolchain {
            kind: "python",
            key: "pyenv:3.12.4".into(),
            path: vec![PathBuf::from("/p/3.12.4/bin")],
            ..Toolchain::default()
        };
        let rust = chain("beta", "/tc/bin");
        let inherited = || std::env::join_paths(["/usr/bin", "/w/.venv/bin"]).ok();
        let env = terminal_env(&[venv.clone(), rust.clone()], |_| true, inherited());
        assert_eq!(env[0], ("VIRTUAL_ENV".to_string(), "/w/.venv".to_string()));
        let path: Vec<PathBuf> = std::env::split_paths(&env[1].1).collect();
        assert_eq!(
            path,
            [PathBuf::from("/w/.venv/bin"), PathBuf::from("/usr/bin")]
        );
        assert_eq!(env.len(), 2, "the Rust toolchain's kind has no key");
        assert!(terminal_env(
            &[venv],
            |k| k != "python.terminal.activateVirtualEnv",
            inherited()
        )
        .is_empty());
        assert!(terminal_env(&[base], |_| true, inherited()).is_empty());
    }

    #[test]
    fn a_toolchain_whose_program_went_is_gone() {
        let dir = tempfile::tempdir().unwrap();
        let python = dir.path().join("python3");
        std::fs::write(&python, "").unwrap();
        let t = Toolchain {
            kind: "python",
            tools: vec![("python".into(), python.clone())],
            ..Toolchain::default()
        };
        assert!(still_there(&t));
        std::fs::remove_file(&python).unwrap();
        assert!(!still_there(&t));
        #[cfg(unix)]
        {
            // A link whose target went, as a venv's after its base did.
            let target = dir.path().join("base");
            std::fs::write(&target, "").unwrap();
            std::os::unix::fs::symlink(&target, &python).unwrap();
            assert!(still_there(&t));
            std::fs::remove_file(&target).unwrap();
            assert!(!still_there(&t));
        }
    }

    #[test]
    fn a_kind_owns_its_files() {
        let rust = kind("rust").unwrap();
        assert!(rust.owns("src/main.rs") && !rust.owns("Cargo.toml") && !rust.owns("rs"));
    }
}
