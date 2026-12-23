//! The Go toolchain as WEEP's fifth toolchain kind (the Go pack's rung 2,
//! `docs/go.md` "Rung 2: run"). A toolchain is a **GOROOT**: a folder with
//! `bin/go` and its `VERSION` (or `pkg/tool`).
//!
//! - **Found** from files alone, no process: the `go` on `PATH` (its GOROOT
//!   the folder above its `bin`, links followed: nixpkgs' `go` is a link
//!   into `share/go/bin`, a distribution's `/usr/bin/go` one into
//!   `/usr/lib/go-1.N/bin`), `GOROOT` when set, the usual folders
//!   (`/usr/local/go`, `/usr/lib/go`, `/usr/lib/golang`, Homebrew's
//!   `libexec`, Windows' `Program Files\Go`), `~/sdk/go*` (where `go
//!   install golang.org/dl/goX && goX download` puts versions), the module
//!   cache's `golang.org/toolchain@v0.0.1-goX.os-arch` (where a
//!   `GOTOOLCHAIN` switch put them), and Fleet's **`go.roots`**
//!   ("Additional go roots", [`Kind::list_key`]), each read by
//!   [`from_folder`], which takes a root or its `go`. Its version and
//!   platform from the root's files: `VERSION`'s first line and the one
//!   `pkg/tool/<os>_<arch>` folder, so the item reads as `go version` does
//!   ("go1.26.10 linux/amd64") before anything runs.
//! - **The pin** ([`pinned`]): the `go` and `toolchain` lines of the
//!   `go.work` in effect (the workspace's folder or one above it), else of
//!   the nearest `go.mod`. The detected toolchain is the `go` on `PATH`
//!   where it meets both; else the one installed at the `toolchain` line's
//!   version, else the oldest that meets both; else `PATH`'s, and what the
//!   workspace asks for is [`Discovery::missing`], said with its install
//!   line ([`install`]) and never fetched: every Go process WEEP starts
//!   runs under `GOTOOLCHAIN=local` ([`super::environment`], and each
//!   toolchain's own variables here), which reads no pin and switches to
//!   no other Go. So the kind follows the pin ([`Kind::follows_pin`]).
//! - **Probed** ([`probe`], off the UI thread): `<root>/bin/go version` in
//!   the workspace under [`super::environment`], with a timeout: Fleet's
//!   item is that line's words without "go version ". `go env` is not run:
//!   what WEEP needs of Go's settings ([`setting`]) is read from the files
//!   `go env` reads (the process's variables, the user's `go/env` file
//!   that `go env -w` writes, `$GOROOT/go.env`).
//! - **Chosen**: its `bin` first on `PATH`, `GOROOT` set to it and
//!   `GOTOOLCHAIN=local` for every process under the workspace
//!   ([`crate::resolve`]); `go` and `gofmt` are its programs.

use crate::{Discovery, Kind, Toolchain};
use std::cmp::Ordering;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// The kind's id: the `kind` of a `toolchains` entry, the language rows'
/// `toolchain`.
pub const ID: &str = "go";

pub const KIND: Kind = Kind {
    id: ID,
    name: "Go",
    // A Go file alone (rule 4: a `go.mod` alone brings nothing, decision 2).
    extensions: &["go"],
    discover,
    from_folder,
    probe,
    // `go` names no toolchain on its command line (`GOTOOLCHAIN` is a
    // variable, which WEEP sets).
    opt_out: |_, _| false,
    programs: &["go"],
    install,
    // "Select Go SDK...", "Add Go SDK..." (WEEP's words, an estimate:
    // Fleet's Go selector was not seen; GoLand calls a GOROOT an SDK).
    noun: "SDK",
    list_key: Some("go.roots"),
    // A bare `go` under `GOTOOLCHAIN=local` reads no pin.
    follows_pin: true,
    // The Python pack's keys (the joined tree): Go has none of them.
    program_keys: &[],
    terminal_key: None,
    run_paths_key: None,
};

/// How long `go version` may take (an estimate, as Python's).
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// The line that installs a Go version the workspace asks for: the Go
/// team's own download wrappers (`golang.org/dl`), which WEEP never runs.
/// `version` as [`Discovery::missing`] holds it (`go1.27.1`; a language
/// version `go1.27` is its first release, `go1.27.0`, from Go 1.21 on).
pub fn install(version: &str) -> String {
    let release = match GoVersion::parse(version) {
        Some(v) if v.stage == Stage::Language && (v.major, v.minor) >= (1, 21) => {
            format!("go{}.{}.0", v.major, v.minor)
        }
        _ => format!("go{}", version.trim_start_matches("go")),
    };
    format!("go install golang.org/dl/{release}@latest && {release} download")
}

// ---- versions ---------------------------------------------------------------------

/// Where a version stands in its minor release's life: a language version
/// (`1.21`, what a `go` line names) before its candidates (`1.21rc1`) and
/// its releases (`1.21.0`), as the `go` command orders them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Language,
    Beta,
    Candidate,
    Release,
}

/// A Go version: `1.26.10`, `go1.26.10`, `1.21`, `1.21rc1`, `go1.22beta2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoVersion {
    pub major: u64,
    pub minor: u64,
    pub stage: Stage,
    /// The patch of a release, the number of a beta or candidate.
    pub n: u64,
}

impl GoVersion {
    pub fn parse(text: &str) -> Option<GoVersion> {
        let text = text.trim();
        let text = text.strip_prefix("go").unwrap_or(text);
        // `go1.26.10 linux/amd64`, `go1.26.10-X:nodwarf5`.
        let text = text.split([' ', '-', '+']).next()?;
        let (major, rest) = text.split_once('.').unwrap_or((text, "0"));
        let major = major.parse().ok()?;
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let minor = rest[..digits].parse().ok()?;
        let tail = &rest[digits..];
        let (stage, n) = if tail.is_empty() {
            (Stage::Language, 0)
        } else if let Some(patch) = tail.strip_prefix('.') {
            (Stage::Release, patch.parse().ok()?)
        } else if let Some(n) = tail.strip_prefix("rc") {
            (Stage::Candidate, n.parse().ok()?)
        } else {
            (Stage::Beta, tail.strip_prefix("beta")?.parse().ok()?)
        };
        Some(GoVersion {
            major,
            minor,
            stage,
            n,
        })
    }

    fn key(&self) -> (u64, u64, Stage, u64) {
        (self.major, self.minor, self.stage, self.n)
    }
}

impl PartialOrd for GoVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for GoVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(&other.key())
    }
}

impl std::fmt::Display for GoVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "go{}.{}", self.major, self.minor)?;
        match self.stage {
            Stage::Language => Ok(()),
            Stage::Beta => write!(f, "beta{}", self.n),
            Stage::Candidate => write!(f, "rc{}", self.n),
            Stage::Release => write!(f, ".{}", self.n),
        }
    }
}

// ---- discovery --------------------------------------------------------------------

/// What discovery reads of the process's environment, given for tests.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub path: Option<OsString>,
    /// `GOROOT`, when set.
    pub goroot: Option<PathBuf>,
    pub home: Option<PathBuf>,
    /// The module cache (`GOMODCACHE`, else the first `GOPATH`'s
    /// `pkg/mod`, else `~/go/pkg/mod`).
    pub modcache: Option<PathBuf>,
    /// The platform's usual install folders.
    pub folders: Vec<PathBuf>,
}

impl Env {
    pub fn from_process() -> Env {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        Env {
            path: std::env::var_os("PATH"),
            goroot: var("GOROOT"),
            home: crate::home(),
            modcache: module_cache(),
            folders: usual_folders(&var),
        }
    }
}

/// Where the platform's installers put Go: the official archive's
/// `/usr/local/go` (and its macOS package's), the distributions'
/// (`/usr/lib/go`, Fedora's `/usr/lib/golang`), Homebrew's, Windows' MSI.
fn usual_folders(var: &dyn Fn(&str) -> Option<PathBuf>) -> Vec<PathBuf> {
    if cfg!(windows) {
        ["ProgramFiles", "ProgramW6432"]
            .iter()
            .filter_map(|v| var(v).map(|p| p.join("Go")))
            .collect()
    } else {
        let mut out: Vec<PathBuf> = ["/usr/local/go", "/usr/lib/go", "/usr/lib/golang"]
            .iter()
            .map(PathBuf::from)
            .collect();
        if cfg!(target_os = "macos") {
            out.push("/opt/homebrew/opt/go/libexec".into());
            out.push("/usr/local/opt/go/libexec".into());
        }
        out
    }
}

/// The program's file name.
fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// `path` with links followed (`canonicalize`), on Windows in the form
/// Windows writes it: `canonicalize` there gives the verbatim
/// `\\?\C:\Program Files\Go`, which the list would show, `~` would not
/// shorten and `GOROOT` and `PATH` would carry. A path the plain form
/// cannot hold (past `MAX_PATH`, or not Unicode) stays verbatim.
fn real_path(path: &Path) -> std::io::Result<PathBuf> {
    let real = std::fs::canonicalize(path)?;
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let disk = matches!(
            real.components().next(),
            Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::VerbatimDisk(_))
        );
        if let Some(plain) = real.to_str().and_then(|t| t.strip_prefix(r"\\?\")) {
            if disk && plain.len() < 260 {
                return Ok(PathBuf::from(plain));
            }
        }
    }
    Ok(real)
}

/// The GOROOT of a `go` program: the folder above its `bin`, links
/// followed, where that folder is a GOROOT.
pub fn root_of(go: &Path) -> Option<PathBuf> {
    let real = real_path(go).ok()?;
    let bin = real.parent()?;
    if bin.file_name()? != "bin" {
        return None;
    }
    let root = bin.parent()?;
    is_root(root).then(|| root.to_path_buf())
}

/// Whether `dir` is a GOROOT: its `bin/go` and its `VERSION` or `pkg/tool`.
fn is_root(dir: &Path) -> bool {
    dir.join("bin").join(exe("go")).is_file()
        && (dir.join("VERSION").is_file() || dir.join("pkg").join("tool").is_dir())
}

/// The version a GOROOT's files say, as `go version` says it after "go
/// version ": `VERSION`'s first line and the platform of its one
/// `pkg/tool/<os>_<arch>` folder (`go1.26.10 linux/amd64`).
pub fn version_in(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("VERSION")).ok()?;
    let version = text.lines().next()?.trim();
    if !version.starts_with("go") {
        return None;
    }
    let platforms: Vec<String> = std::fs::read_dir(root.join("pkg").join("tool"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter_map(|n| n.split_once('_').map(|(os, arch)| format!("{os}/{arch}")))
        .collect();
    Some(match platforms.as_slice() {
        [one] => format!("{version} {one}"),
        _ => version.to_string(),
    })
}

/// The GOROOT at `root`, when it is one.
fn installation(root: &Path) -> Option<Toolchain> {
    if !is_root(root) {
        return None;
    }
    let root = real_path(root).unwrap_or_else(|_| root.to_path_buf());
    let bin = root.join("bin");
    let version = version_in(&root);
    let word = version
        .as_deref()
        .and_then(|v| v.split(' ').next())
        .unwrap_or("go");
    let tools = ["go", "gofmt"]
        .iter()
        .map(|name| (name.to_string(), bin.join(exe(name))))
        .filter(|(_, path)| path.is_file())
        .collect();
    Some(Toolchain {
        kind: ID,
        key: root.display().to_string(),
        name: format!("{word} ({})", crate::tilde(&root)),
        short: KIND.name.into(),
        version,
        source: String::new(),
        home: Some(root.clone()),
        tools,
        path: vec![bin],
        env: vec![
            ("GOROOT".into(), root.display().to_string()),
            ("GOTOOLCHAIN".into(), "local".into()),
        ],
        tag: None,
        project: None,
    })
}

/// A GOROOT named by its folder or by its `go` (a `go.roots` entry, a
/// `toolchains` entry's path).
pub fn from_folder(path: &Path) -> Option<Toolchain> {
    if path.is_file() {
        return installation(&root_of(path)?);
    }
    installation(path)
}

pub fn discover(root: &Path) -> Discovery {
    discover_in(root, &Env::from_process())
}

/// The folders in `dir` whose names start with `prefix`, by name.
fn folders_named(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    out
}

/// [`discover`] against a given environment.
pub fn discover_in(root: &Path, env: &Env) -> Discovery {
    let mut out = Discovery::default();
    let mut candidates: Vec<(PathBuf, String)> = Vec::new();
    let on_path = crate::find_on("go", env.path.as_deref()).and_then(|go| root_of(&go));
    if let Some(dir) = &on_path {
        candidates.push((dir.clone(), "PATH".into()));
    }
    if let Some(dir) = &env.goroot {
        candidates.push((dir.clone(), "GOROOT".into()));
    }
    for dir in &env.folders {
        candidates.push((dir.clone(), crate::tilde(dir)));
    }
    if let Some(home) = &env.home {
        for dir in folders_named(&home.join("sdk"), "go") {
            candidates.push((dir, "~/sdk".into()));
        }
    }
    if let Some(cache) = &env.modcache {
        let toolchains = cache.join("golang.org");
        for dir in folders_named(&toolchains, "toolchain@") {
            candidates.push((dir, "module cache".into()));
        }
    }
    for (dir, source) in candidates {
        let Some(mut t) = installation(&dir) else {
            continue;
        };
        if out.find(&t.key).is_some() {
            continue;
        }
        t.source = source;
        out.toolchains.push(t);
    }
    detect(&mut out, root);
    out
}

/// The version of a toolchain found: its files', else its probe's.
fn version_of(t: &Toolchain) -> Option<GoVersion> {
    t.version.as_deref().and_then(GoVersion::parse)
}

/// Sets `detected`, `reason` and `missing` by the workspace's pin.
fn detect(out: &mut Discovery, root: &Path) {
    out.detected = None;
    out.reason = None;
    out.missing = None;
    let path_key = out
        .toolchains
        .iter()
        .find(|t| t.source == "PATH")
        .or(out.toolchains.first())
        .map(|t| (t.key.clone(), t.source == "PATH"));
    let Some(pin) = pinned(root) else {
        if let Some((key, from_path)) = path_key {
            out.detected = Some(key);
            out.reason = Some(if from_path { "PATH" } else { "found" }.into());
        }
        return;
    };
    let needed = pin.needed();
    let meets = |t: &Toolchain, need: Option<GoVersion>| match (version_of(t), need) {
        (_, None) => true,
        (Some(v), Some(need)) => v >= need,
        (None, Some(_)) => false,
    };
    let path = out.toolchains.iter().find(|t| t.source == "PATH");
    let exact = pin
        .toolchain
        .and_then(|want| out.toolchains.iter().find(|t| version_of(t) == Some(want)));
    let oldest = out
        .toolchains
        .iter()
        .filter(|t| meets(t, needed))
        .min_by_key(|t| version_of(t));
    let chosen = path.filter(|t| meets(t, needed)).or(exact).or(oldest);
    match chosen {
        Some(t) => {
            out.detected = Some(t.key.clone());
            out.reason = Some(pin.file.clone());
        }
        None => {
            // Nothing meets it: PATH's runs, and says what it lacks.
            if let Some((key, from_path)) = path_key {
                out.detected = Some(key);
                out.reason = Some(if from_path { "PATH" } else { "found" }.into());
            }
            // Unknown versions (a root without its `VERSION`) wait for the
            // probe before anything is called missing.
            let known = out.toolchains.iter().all(|t| version_of(t).is_some());
            if known {
                out.missing = needed.map(|v| v.to_string());
                out.reason = Some(pin.file.clone());
            }
        }
    }
}

/// What a workspace's module files ask of Go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// The `go` line: the oldest Go that may build the module (a hard
    /// minimum since Go 1.21).
    pub go: Option<GoVersion>,
    /// The `toolchain` line: the Go the module would be built with under
    /// `GOTOOLCHAIN=auto`.
    pub toolchain: Option<GoVersion>,
    /// The file that says it (`go.work`, `go.mod`).
    pub file: String,
}

impl Pin {
    /// The version a toolchain must reach: the newer of the two lines.
    pub fn needed(&self) -> Option<GoVersion> {
        self.go.max(self.toolchain)
    }
}

/// The `go` and `toolchain` lines of a `go.mod`'s or `go.work`'s text.
pub fn lines_of(text: &str) -> (Option<GoVersion>, Option<GoVersion>) {
    let mut go = None;
    let mut toolchain = None;
    for line in text.lines() {
        let line = line.split("//").next().unwrap_or("").trim();
        let mut words = line.split_whitespace();
        match (words.next(), words.next()) {
            (Some("go"), Some(v)) => go = GoVersion::parse(v),
            // `toolchain default` names none.
            (Some("toolchain"), Some(v)) if v.starts_with("go") => toolchain = GoVersion::parse(v),
            _ => {}
        }
    }
    (go, toolchain)
}

/// The pin of the workspace at `root`: the `go.work` the `go` command
/// would use there (the folder's or one above it), else the nearest
/// `go.mod` from the folder up; `None` where neither names a version.
pub fn pinned(root: &Path) -> Option<Pin> {
    let file = root
        .ancestors()
        .map(|d| d.join("go.work"))
        .find(|p| p.is_file())
        .or_else(|| {
            root.ancestors()
                .map(|d| d.join("go.mod"))
                .find(|p| p.is_file())
        })?;
    let text = std::fs::read_to_string(&file).ok()?;
    let (go, toolchain) = lines_of(&text);
    if go.is_none() && toolchain.is_none() {
        return None;
    }
    Some(Pin {
        go,
        toolchain,
        file: file.file_name()?.to_string_lossy().into_owned(),
    })
}

// ---- the probe --------------------------------------------------------------------

/// Runs `go version` in `dir` with stdin closed, under WEEP's Go
/// environment: its words after "go version "; `None` past the timeout
/// (the process killed), on a failure or when it does not start.
pub fn version_of_program(go: &Path, dir: &Path) -> Option<String> {
    use std::io::Read;
    let mut command = std::process::Command::new(go);
    command
        .arg("version")
        .current_dir(if dir.is_dir() { dir } else { Path::new(".") })
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    for (name, value) in super::environment() {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    crate::no_window(&mut command);
    let mut child = command.spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = (&mut out).take(16 * 1024).read_to_string(&mut text);
        text
    });
    let deadline = std::time::Instant::now() + PROBE_TIMEOUT;
    let status = loop {
        if let Some(status) = child.try_wait().ok()? {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    let text = reader.join().ok()?;
    if !status.success() {
        return None;
    }
    text.lines()
        .find_map(|l| l.trim().strip_prefix("go version "))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// Asks each toolchain's `go` its version in the workspace's root (Fleet's
/// item is its words), then detects again with the versions known.
pub fn probe(root: &Path, found: &mut Discovery) {
    for t in &mut found.toolchains {
        let Some(go) = t.tool("go").map(Path::to_path_buf) else {
            continue;
        };
        if let Some(version) = version_of_program(&go, root) {
            t.version = Some(version);
        }
    }
    detect(found, root);
}

// ---- Go's settings, from its files ------------------------------------------------

/// The user's Go configuration file, which `go env -w` writes: `GOENV`
/// where set (`off`: none), else `go/env` in the user's configuration
/// folder (`$XDG_CONFIG_HOME`, else `~/.config`; `~/Library/Application
/// Support` on macOS; `%AppData%` on Windows).
pub fn user_env_file() -> Option<PathBuf> {
    match std::env::var_os("GOENV").filter(|v| !v.is_empty()) {
        Some(v) if v == "off" => return None,
        Some(v) => return Some(PathBuf::from(v)),
        None => {}
    }
    let config = if cfg!(windows) {
        std::env::var_os("AppData").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        crate::home().map(|h| h.join("Library").join("Application Support"))
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| crate::home().map(|h| h.join(".config")))
    }?;
    Some(config.join("go").join("env"))
}

/// A `KEY=value` line's value in a Go environment file's text.
pub fn value_in(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        (key.trim() == name).then(|| value.trim().to_string())
    })
}

/// One of Go's settings as `go env` would give it, from files alone: the
/// process's variable (empty counts as unset, as Go reads it), else the
/// user's file ([`user_env_file`]), else the GOROOT's `go.env` (the
/// `go` on `PATH`'s, or `goroot`), else `None` (the command's built-in
/// default). Nothing runs.
pub fn setting(name: &str, goroot: Option<&Path>) -> Option<String> {
    if let Some(v) = std::env::var(name).ok().filter(|v| !v.is_empty()) {
        return Some(v);
    }
    if let Some(v) = user_env_file()
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|t| value_in(&t, name))
        .filter(|v| !v.is_empty())
    {
        return Some(v);
    }
    let root = goroot.map(Path::to_path_buf).or_else(|| {
        crate::find_on("go", std::env::var_os("PATH").as_deref()).and_then(|go| root_of(&go))
    })?;
    std::fs::read_to_string(root.join("go.env"))
        .ok()
        .and_then(|t| value_in(&t, name))
        .filter(|v| !v.is_empty())
}

/// The module cache: `GOMODCACHE`, else the first `GOPATH` entry's
/// `pkg/mod`, else `~/go/pkg/mod` (each from [`setting`]'s files too).
pub fn module_cache() -> Option<PathBuf> {
    if let Some(cache) = setting("GOMODCACHE", None) {
        return Some(PathBuf::from(cache));
    }
    let gopath = setting("GOPATH", None)
        .and_then(|p| std::env::split_paths(&p).next())
        .or_else(|| crate::home().map(|h| h.join("go")))?;
    Some(gopath.join("pkg").join("mod"))
}

#[cfg(test)]
mod tests;
