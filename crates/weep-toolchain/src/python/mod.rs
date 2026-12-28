//! The Python kind (the Python pack, `docs/python.md`): the interpreter is
//! a choice per workspace, among the project's own environments, the
//! interpreters version managers keep and those on `PATH`.
//!
//! **Found from files** ([`discover`]; no process starts, nothing is read
//! outside the workspace, these folders and `PATH`'s):
//! - the workspace's virtual environments: `.venv`, `venv`, `env` and
//!   `.env` at its root, each only when it is one (a `pyvenv.cfg`, or a
//!   conda prefix's `conda-meta`), uv's `UV_PROJECT_ENVIRONMENT` (relative
//!   to the root), and the same names one folder down (`backend/.venv`:
//!   a repository of several projects), hidden folders skipped;
//! - the environment WEEP itself was started in: `VIRTUAL_ENV`,
//!   `CONDA_PREFIX`;
//! - uv's managed interpreters (`UV_PYTHON_INSTALL_DIR`, else
//!   `$XDG_DATA_HOME/uv/python` or `~/.local/share/uv/python`, on Windows
//!   `%APPDATA%\uv\data\python`), pyenv's versions (`$PYENV_ROOT/versions`,
//!   else `~/.pyenv`, pyenv-win's `~/.pyenv/pyenv-win`; never its
//!   `shims`), asdf's and mise's `installs/python`;
//! - conda's environments: `~/.conda/environments.txt`, the `envs` of
//!   `~/miniconda3`, `~/anaconda3`, `~/miniforge3`, `~/mambaforge`,
//!   `~/micromamba` and of the install `CONDA_EXE` lies in, each install's
//!   own base;
//! - the interpreters on `PATH`: `python3`, `python` and `python3.N` in each
//!   folder, one entry per real file (links followed), a version manager's
//!   shim (any `shims` folder: pyenv, asdf, mise) and the Windows Store's
//!   `WindowsApps` stub (which opens the Store) passed over.
//!
//! A version is read from `pyvenv.cfg` (`version`, or uv's and
//! virtualenv's `version_info`), a conda prefix's `conda-meta/python-*.json`,
//! or the folder's name (pyenv, uv, asdf, mise); else it is unknown until
//! the probe.
//!
//! **Detected** (what WEEP applies where the user chose none: a bare
//! `python` reads neither a `.venv` nor a `.python-version`, so the kind
//! [`Kind::follows_pin`]), in this order, [`Discovery::reason`] saying
//! which: the workspace's environment (`UV_PROJECT_ENVIRONMENT`, `.venv`,
//! `venv`, `env`, `.env`, then the one environment one folder down when
//! there is exactly one: two are two projects', neither the workspace's,
//! and none where the root is a project of its own
//! ([`managers::is_project`]): that environment is another project's;
//! the environment wins as it does for `uv run` and the IDEs); then the
//! `.python-version` from the workspace's folder up (pyenv's and uv's: the
//! first line that is no comment, a version whole or in part, which is
//! CPython's unless it says otherwise, `cpython@3.12`, `pypy3.10`, uv's
//! folder name, specifiers, a pyenv version's or environment's name, a
//! path from the file's folder, or `system`; a free-threaded `t` is read
//! past); then the workspace's `pyproject.toml`'s `requires-python`
//! ([`spec`]); then the first interpreter on `PATH` that is not known to
//! be Python 2 (pyenv's global version when pyenv's shims come first).
//! A pin's version is matched by the interpreter on `PATH` first, else by
//! the highest base interpreter that matches (an environment that is not
//! the workspace's is no candidate: its packages are another project's);
//! `requires-python` leaves the interpreter on `PATH` in place unless its
//! version is known and outside the range. A pin nothing satisfies is
//! [`Discovery::missing`] with uv's and pyenv's install line (a version is
//! called missing only once the interpreter on `PATH` has said its own):
//! WEEP installs nothing.
//!
//! **Probed** ([`probe`], which starts processes): `python -I -c ...` of
//! each interpreter whose version is unknown, with a timeout, never a shim:
//! the version, `sys.prefix`, `sys.base_prefix` and the implementation; an
//! interpreter that turns out to be an environment's gets the
//! environment's variables. Then the pins are matched again.
//!
//! **What a choice changes** (for every process WEEP starts: the servers,
//! the runs, the tests, the debug adapter): an environment (venv or conda)
//! has its `bin` (`Scripts` on Windows; conda's `Library\bin` too) first on
//! `PATH`, `VIRTUAL_ENV` or `CONDA_PREFIX` set, and every program of that
//! folder for its bare name, so a project's own `ruff` or
//! `basedpyright-langserver` is the one that runs. An interpreter of a
//! version manager (pyenv, uv, asdf, mise) has its own `bin` first on
//! `PATH` too: the folder holds that interpreter's programs alone, as
//! pyenv's shims would run them. An interpreter on `PATH` or named by its
//! file changes no `PATH` (its folder is often `/usr/bin`): `python`,
//! `python3` and its own name are it, `pip` the one beside it. In every
//! case `python` and `python3` both name the interpreter (many systems
//! have only `python3`, and WEEP's run rows name `python`). `PYTHONHOME` is
//! never set.
//!
//! [`runtime`] and [`interpreter`] are what the debugger and the test
//! runner start from: the interpreter and the environment for a folder.

pub mod managers;
pub mod spec;

use crate::{tilde, tools_in, Discovery, Kind, Toolchain};
use spec::{Specifiers, Version};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;

pub const KIND: Kind = Kind {
    id: "python",
    name: "Python",
    extensions: &["py", "pyi", "pyw"],
    discover,
    from_folder,
    probe,
    // Python has no command-line form that names its own interpreter the
    // way `cargo +nightly` does; `uv run --python` and `py -3.12` start
    // programs the choice does not map anyway.
    opt_out: |_, _| false,
    programs: &["python", "python3"],
    install,
    // Fleet's word for Node.js's ("Select Node.js Interpreter..."); its
    // Python selector's words were not seen (an estimate).
    noun: "Interpreter",
    list_key: Some("python.interpreters"),
    follows_pin: true,
    // Fleet's keys for the tools whose environments discovery asks for
    // (`docs/python.md`): conda's install is found from its program too.
    program_keys: &[
        ("poetry.executable", "poetry"),
        ("pipenv.executable", "pipenv"),
        ("conda.executable", "conda"),
    ],
    terminal_key: Some("python.terminal.activateVirtualEnv"),
    run_paths_key: Some("python.extraPaths"),
};

/// The folder names of a project's environment, in the order they win.
pub const ENV_FOLDERS: [&str; 4] = [".venv", "venv", "env", ".env"];

/// What installs what a workspace pins: uv's and pyenv's lines for a
/// version, uv's alone for a range, a new environment for a path (WEEP
/// runs none of them).
fn install(spec: &str) -> String {
    let spec = spec.trim();
    if is_pathlike(spec) {
        let folder = Path::new(spec);
        let folder = match folder.parent() {
            Some(bin) if is_program_name(folder) => bin.parent().unwrap_or(bin),
            _ => folder,
        };
        return format!("python3 -m venv {}", folder.display());
    }
    if spec.starts_with(['<', '>', '=', '!', '~']) {
        return format!("uv python install '{spec}'");
    }
    format!("uv python install {spec} (or: pyenv install {spec})")
}

/// What discovery reads of the process's environment.
#[derive(Clone, Debug, Default)]
pub struct Env {
    pub path: Option<OsString>,
    /// The environment WEEP was started in.
    pub virtual_env: Option<PathBuf>,
    pub conda_prefix: Option<PathBuf>,
    /// uv's `UV_PROJECT_ENVIRONMENT`, as written (relative to the root).
    pub uv_project_environment: Option<PathBuf>,
    /// uv's managed interpreters' folder.
    pub uv_python: Option<PathBuf>,
    pub pyenv: Option<PathBuf>,
    pub asdf: Option<PathBuf>,
    pub mise: Option<PathBuf>,
    /// conda's installs (each a base environment with `envs` below it).
    pub conda_installs: Vec<PathBuf>,
    /// conda's list of environments (`~/.conda/environments.txt`).
    pub conda_environments: Option<PathBuf>,
    /// Poetry's `POETRY_VIRTUALENVS_PATH`.
    pub poetry_virtualenvs: Option<PathBuf>,
    /// Poetry's user `config.toml`.
    pub poetry_config: Option<PathBuf>,
    /// Poetry's cache folder (`POETRY_CACHE_DIR`, else the platform's).
    pub poetry_cache: Option<PathBuf>,
    /// pipenv's folder of environments (`WORKON_HOME`, else
    /// `virtualenvs` in the data folder).
    pub workon_home: Option<PathBuf>,
    /// pipenv's `PIPENV_CUSTOM_VENV_NAME`.
    pub pipenv_venv_name: Option<String>,
    /// Variables set for the project tools asked ([`managers::asked`]):
    /// none but in tests, which point their folders into a scratch one.
    pub tool_vars: Vec<(String, String)>,
    /// Folders holding Windows installs, one folder each named `Python*`
    /// (python.org's `Python312`, the Python install manager's
    /// `pythoncore-3.14-64`) with `python.exe` in it; none elsewhere.
    pub installs: Vec<PathBuf>,
    /// macOS' python.org framework's `Versions`, a folder a version.
    pub frameworks: Vec<PathBuf>,
    /// Homebrew's `opt` folders, where a `python@3.N` is a link to its keg.
    pub homebrew: Vec<PathBuf>,
}

impl Env {
    pub fn from_process() -> Env {
        let var = |name: &str| {
            std::env::var_os(name)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let home = crate::home();
        let under_home = |name: &str| home.as_ref().map(|h| h.join(name));
        let data = var("XDG_DATA_HOME").or_else(|| under_home(".local/share"));
        let uv_python = var("UV_PYTHON_INSTALL_DIR").or_else(|| {
            if cfg!(windows) {
                var("APPDATA").map(|a| uv_windows_python(&a.join("uv")))
            } else {
                data.as_ref().map(|d| d.join("uv").join("python"))
            }
        });
        let pyenv = var("PYENV_ROOT").or_else(|| {
            under_home(if cfg!(windows) {
                ".pyenv/pyenv-win"
            } else {
                ".pyenv"
            })
        });
        let mut conda_installs: Vec<PathBuf> = [
            "miniconda3",
            "anaconda3",
            "miniforge3",
            "mambaforge",
            "micromamba",
        ]
        .iter()
        .filter_map(|n| under_home(n))
        .collect();
        conda_installs.extend(var("MAMBA_ROOT_PREFIX"));
        // `CONDA_EXE` is `<install>/bin/conda` (`Scripts\conda.exe`,
        // `condabin/conda`); Fleet's `conda.executable` names it too, and
        // comes first.
        let conda_set = crate::program_setting("conda").and_then(|p| {
            if p.components().count() == 1 {
                crate::find_on(&p.to_string_lossy(), std::env::var_os("PATH").as_deref())
            } else {
                Some(p)
            }
        });
        for exe in [var("CONDA_EXE"), conda_set].into_iter().flatten() {
            // A link to the program (`~/bin/conda`) is followed when its
            // own folder is no install.
            let up = |e: &Path| Some(e.parent()?.parent()?.to_path_buf());
            let install = up(&exe)
                .filter(|i| is_conda(i))
                .or_else(|| std::fs::canonicalize(&exe).ok().and_then(|r| up(&r)))
                .or_else(|| up(&exe));
            if let Some(install) = install {
                conda_installs.retain(|i| *i != install);
                conda_installs.insert(0, install);
            }
        }
        let cache = var("XDG_CACHE_HOME").or_else(|| under_home(".cache"));
        let config = var("XDG_CONFIG_HOME").or_else(|| under_home(".config"));
        let local_app_data = var("LOCALAPPDATA");
        let poetry_cache = var("POETRY_CACHE_DIR").or_else(|| {
            if cfg!(windows) {
                local_app_data
                    .as_ref()
                    .map(|l| l.join("pypoetry").join("Cache"))
            } else if cfg!(target_os = "macos") {
                under_home("Library/Caches/pypoetry")
            } else {
                cache.as_ref().map(|c| c.join("pypoetry"))
            }
        });
        let poetry_config = var("POETRY_CONFIG_DIR")
            .or_else(|| {
                if cfg!(windows) {
                    var("APPDATA").map(|a| a.join("pypoetry"))
                } else if cfg!(target_os = "macos") {
                    under_home("Library/Application Support/pypoetry")
                } else {
                    config.as_ref().map(|c| c.join("pypoetry"))
                }
            })
            .map(|d| d.join("config.toml"));
        let workon_home = var("WORKON_HOME").or_else(|| {
            if cfg!(windows) {
                under_home(".virtualenvs")
            } else {
                data.as_ref().map(|d| d.join("virtualenvs"))
            }
        });
        Env {
            path: std::env::var_os("PATH"),
            virtual_env: var("VIRTUAL_ENV"),
            conda_prefix: var("CONDA_PREFIX"),
            uv_project_environment: var("UV_PROJECT_ENVIRONMENT"),
            uv_python,
            pyenv,
            asdf: var("ASDF_DATA_DIR").or_else(|| under_home(".asdf")),
            mise: var("MISE_DATA_DIR").or_else(|| data.as_ref().map(|d| d.join("mise"))),
            conda_installs,
            conda_environments: under_home(".conda/environments.txt"),
            poetry_virtualenvs: var("POETRY_VIRTUALENVS_PATH"),
            poetry_config,
            poetry_cache,
            workon_home,
            pipenv_venv_name: std::env::var("PIPENV_CUSTOM_VENV_NAME")
                .ok()
                .filter(|v| !v.is_empty()),
            tool_vars: Vec::new(),
            installs: if cfg!(windows) {
                // python.org's installer: `%LOCALAPPDATA%\Programs\Python`
                // for the user, `%ProgramFiles%` for all users; the Python
                // install manager: `%LOCALAPPDATA%\Python`.
                [
                    local_app_data
                        .as_ref()
                        .map(|l| l.join("Programs").join("Python")),
                    var("ProgramFiles"),
                    var("ProgramFiles(x86)"),
                    local_app_data.as_ref().map(|l| l.join("Python")),
                ]
                .into_iter()
                .flatten()
                .collect()
            } else {
                Vec::new()
            },
            // An app opened from the Finder has neither on its `PATH`.
            frameworks: if cfg!(target_os = "macos") {
                vec!["/Library/Frameworks/Python.framework/Versions".into()]
            } else {
                Vec::new()
            },
            homebrew: if cfg!(target_os = "macos") {
                vec!["/opt/homebrew/opt".into(), "/usr/local/opt".into()]
            } else {
                Vec::new()
            },
        }
    }
}

/// uv's managed interpreters' folder on Windows under `%APPDATA%\uv`:
/// `data\python` when uv's older data folder `data` is there (uv keeps
/// using it), else `python` (what `uv python dir` prints since uv moved
/// off it).
fn uv_windows_python(uv: &Path) -> PathBuf {
    let legacy = uv.join("data");
    if legacy.is_dir() {
        legacy.join("python")
    } else {
        uv.join("python")
    }
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// Whether a file name is an interpreter's: `python`, `python3`,
/// `python3.12`, `python3.13t` (with `.exe` on Windows).
fn is_python_name(name: &str) -> bool {
    let name = name.strip_suffix(".exe").unwrap_or(name);
    let Some(rest) = name.strip_prefix("python") else {
        return false;
    };
    let rest = rest.strip_suffix('t').unwrap_or(rest);
    match rest.split_once('.') {
        None => rest.is_empty() || rest.bytes().all(|b| b.is_ascii_digit()),
        Some((major, minor)) => {
            !major.is_empty()
                && !minor.is_empty()
                && major.bytes().all(|b| b.is_ascii_digit())
                && minor.bytes().all(|b| b.is_ascii_digit())
        }
    }
}

/// A program's name without the platform's `.exe` (`python3.12`: not
/// `file_stem`, which would take `.12` for an extension).
fn program_name(path: &Path) -> Option<&str> {
    let name = path.file_name()?.to_str()?;
    Some(name.strip_suffix(".exe").unwrap_or(name))
}

fn is_program_name(path: &Path) -> bool {
    path.file_name()
        .and_then(OsStr::to_str)
        .is_some_and(is_python_name)
}

/// Whether text names a path rather than a version or a name.
fn is_pathlike(text: &str) -> bool {
    text.contains(['/', '\\']) || text.starts_with(['.', '~']) || Path::new(text).is_absolute()
}

/// A folder that is a virtual environment (`pyvenv.cfg`).
fn is_venv(dir: &Path) -> bool {
    dir.join("pyvenv.cfg").is_file()
}

/// A folder that is a conda prefix (`conda-meta`).
fn is_conda(dir: &Path) -> bool {
    dir.join("conda-meta").is_dir()
}

/// The interpreter of a prefix: `bin/python3` or `bin/python` (an
/// installation's `bin/python3.N` when it has only that), on Windows
/// `Scripts\python.exe` (a venv) or `python.exe` (an installation, a conda
/// prefix).
fn interpreter_in(prefix: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        return [
            prefix.join("Scripts").join("python.exe"),
            prefix.join("python.exe"),
            prefix.join("bin").join("python.exe"),
        ]
        .into_iter()
        .find(|p| p.is_file());
    }
    let bin = prefix.join("bin");
    if let Some(found) = [bin.join("python3"), bin.join("python")]
        .into_iter()
        .find(|p| p.is_file())
    {
        return Some(found);
    }
    let mut versioned: Vec<PathBuf> = std::fs::read_dir(&bin)
        .ok()?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| is_program_name(p) && p.is_file())
        .collect();
    versioned.sort();
    versioned.into_iter().next()
}

/// `key = value` of a `pyvenv.cfg`.
fn cfg_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (k, v) = line.split_once('=')?;
        (k.trim().eq_ignore_ascii_case(key)).then(|| v.trim().to_string())
    })
}

/// A venv's version: `version` (the standard library's `venv`) or
/// `version_info` (uv, virtualenv: `3.12.4` or `3.12.4.final.0`).
fn venv_version(prefix: &Path) -> Option<String> {
    let text = std::fs::read_to_string(prefix.join("pyvenv.cfg")).ok()?;
    let raw = cfg_value(&text, "version").or_else(|| cfg_value(&text, "version_info"))?;
    let raw = raw.split(".final").next().unwrap_or(&raw);
    Version::parse(raw).map(|v| v.to_string())
}

/// A venv's implementation when `pyvenv.cfg` says it (uv and virtualenv
/// do), lower case.
fn venv_implementation(prefix: &Path) -> Option<String> {
    let text = std::fs::read_to_string(prefix.join("pyvenv.cfg")).ok()?;
    cfg_value(&text, "implementation").map(|i| i.to_ascii_lowercase())
}

/// Whether uv made the venv (its `pyvenv.cfg` has a `uv` line).
fn made_by_uv(prefix: &Path) -> bool {
    std::fs::read_to_string(prefix.join("pyvenv.cfg"))
        .ok()
        .is_some_and(|text| cfg_value(&text, "uv").is_some())
}

/// A conda prefix's Python version: `conda-meta/python-3.12.4-<build>.json`.
fn conda_version(prefix: &Path) -> Option<String> {
    let entries = std::fs::read_dir(prefix.join("conda-meta")).ok()?;
    entries.filter_map(Result::ok).find_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let rest = name.strip_prefix("python-")?.strip_suffix(".json")?;
        let version = rest.split('-').next()?;
        version
            .bytes()
            .next()
            .filter(u8::is_ascii_digit)
            .and_then(|_| Version::parse(version))
            .map(|v| v.to_string())
    })
}

/// How an interpreter's folder is laid out, which says what a choice of it
/// changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layout {
    /// A virtual environment: `VIRTUAL_ENV`, its folder first on `PATH`.
    Venv,
    /// A conda prefix: `CONDA_PREFIX`, its folders first on `PATH`.
    Conda,
    /// An installation of its own (pyenv's, uv's): its `bin` first.
    Own,
    /// An interpreter in a folder it shares (`/usr/bin`): no `PATH`.
    Shared,
}

/// Whether a prefix is one that many programs share (`/usr`), whose `bin`
/// is not put first on `PATH`.
fn shared_prefix(prefix: &Path) -> bool {
    let shared = [
        "/",
        "/usr",
        "/usr/local",
        "/opt/homebrew",
        "/opt/local",
        "/run/current-system/sw",
    ];
    shared.iter().any(|s| prefix == Path::new(s))
        || prefix
            .file_name()
            .is_some_and(|n| n == ".nix-profile" || n == "profile")
}

/// The toolchain of the interpreter `python` in `prefix`, laid out as
/// `layout`. The key is the prefix (the interpreter for `Shared`); the
/// caller names it otherwise where a manager has a name for it.
fn toolchain_at(prefix: &Path, layout: Layout, python: PathBuf) -> Toolchain {
    let program_dir = python.parent().unwrap_or(prefix).to_path_buf();
    let path: Vec<PathBuf> = match layout {
        Layout::Venv => vec![program_dir.clone()],
        Layout::Conda if cfg!(windows) => [
            prefix.to_path_buf(),
            prefix.join("Library").join("bin"),
            prefix.join("Scripts"),
        ]
        .into_iter()
        .filter(|d| d.is_dir())
        .collect(),
        Layout::Conda => vec![prefix.join("bin")],
        Layout::Own if cfg!(windows) => [program_dir.clone(), prefix.join("Scripts")]
            .into_iter()
            .filter(|d| d.is_dir())
            .collect(),
        Layout::Own => vec![program_dir.clone()],
        Layout::Shared => Vec::new(),
    };
    let mut tools: Vec<(String, PathBuf)> = Vec::new();
    for dir in &path {
        for (name, p) in tools_in(dir) {
            if !tools.iter().any(|(n, _)| *n == name) {
                tools.push((name, p));
            }
        }
    }
    if layout == Layout::Shared {
        // `pip` beside the interpreter, and its versioned names.
        let own = program_name(&python).unwrap_or("python").to_string();
        let suffix = own.strip_prefix("python").unwrap_or("").to_string();
        for name in [
            "pip".to_string(),
            "pip3".to_string(),
            format!("pip{suffix}"),
        ] {
            let p = program_dir.join(exe(&name));
            if p.is_file() && !tools.iter().any(|(n, _)| *n == name) {
                tools.push((name, p));
            }
        }
    }
    // `python`, `python3` and its own name are the interpreter, whatever
    // else the folder holds under those names.
    let mut names = vec!["python".to_string(), "python3".to_string()];
    if let Some(own) = program_name(&python) {
        if !names.iter().any(|n| n == own) {
            names.push(own.to_string());
        }
    }
    for name in names {
        tools.retain(|(n, _)| *n != name);
        tools.push((name, python.clone()));
    }
    tools.sort();
    let env = match layout {
        Layout::Venv => vec![("VIRTUAL_ENV".into(), prefix.display().to_string())],
        Layout::Conda => vec![("CONDA_PREFIX".into(), prefix.display().to_string())],
        _ => Vec::new(),
    };
    let version = match layout {
        Layout::Venv => venv_version(prefix),
        Layout::Conda => conda_version(prefix),
        _ => None,
    };
    let (key, home) = match layout {
        Layout::Shared => (python.display().to_string(), None),
        _ => (prefix.display().to_string(), Some(prefix.to_path_buf())),
    };
    let short = match layout {
        Layout::Shared => python
            .file_name()
            .and_then(OsStr::to_str)
            .map(|n| n.strip_suffix(".exe").unwrap_or(n).to_string()),
        _ => prefix
            .file_name()
            .and_then(OsStr::to_str)
            .map(str::to_string),
    }
    .unwrap_or_else(|| key.clone());
    let mut t = Toolchain {
        kind: KIND.id,
        name: tilde(if layout == Layout::Shared {
            &python
        } else {
            prefix
        }),
        short,
        key,
        version,
        source: "folder".into(),
        home,
        tools,
        path,
        env,
        tag: match layout {
            Layout::Venv if made_by_uv(prefix) => Some("uv".into()),
            Layout::Venv => Some("venv".into()),
            Layout::Conda => Some("conda".into()),
            Layout::Own => None,
            Layout::Shared => Some("system".into()),
        },
        project: None,
    };
    if layout == Layout::Venv {
        if let Some(implementation) = venv_implementation(prefix).filter(|i| i != "cpython") {
            mark_implementation(&mut t, &implementation);
        }
    }
    t
}

/// The environment in `prefix` (a venv or a conda prefix), when it is one
/// with an interpreter.
fn environment(prefix: &Path) -> Option<Toolchain> {
    let layout = if is_venv(prefix) {
        Layout::Venv
    } else if is_conda(prefix) {
        Layout::Conda
    } else {
        return None;
    };
    let python = interpreter_in(prefix)?;
    Some(toolchain_at(prefix, layout, python))
}

/// A toolchain named by its path (a `toolchains` entry, an entry of
/// `python.interpreters`, "Add Python Interpreter..."): an environment's
/// folder or its `bin`, an interpreter's file (an environment's own, or a
/// base interpreter's, which then changes no `PATH`), or an installation's
/// prefix (its `bin` first on `PATH` unless it is a shared one, `/usr`).
pub fn from_folder(path: &Path) -> Option<Toolchain> {
    if path.is_file() {
        let dir = path.parent()?;
        let up = dir.parent();
        for prefix in up.into_iter().chain([dir]) {
            if is_venv(prefix) || is_conda(prefix) {
                let layout = if is_venv(prefix) {
                    Layout::Venv
                } else {
                    Layout::Conda
                };
                return Some(toolchain_at(prefix, layout, path.to_path_buf()));
            }
        }
        return Some(toolchain_at(dir, Layout::Shared, path.to_path_buf()));
    }
    if !path.is_dir() {
        return None;
    }
    let named_bin = path
        .file_name()
        .is_some_and(|n| n == "bin" || n == "Scripts");
    let dir = match path.parent() {
        Some(parent) if named_bin && interpreter_in(parent).is_some() => parent,
        _ => path,
    };
    if let Some(t) = environment(dir) {
        return Some(t);
    }
    let python = interpreter_in(dir)?;
    if shared_prefix(dir) {
        return Some(toolchain_at(dir, Layout::Shared, python));
    }
    let mut t = toolchain_at(dir, Layout::Own, python);
    t.version = version_in_name(&t.short);
    Some(t)
}

/// The Python version in a folder's name: pyenv's `3.12.4` and
/// `pypy3.10-7.3.17` (3.10), uv's `cpython-3.12.4-linux-x86_64-gnu`;
/// `miniconda3-latest`, `Python312` and GraalPy's own version are none.
fn version_in_name(name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    let word = lower.bytes().take_while(u8::is_ascii_alphabetic).count();
    if lower[..word].starts_with("graalpy") {
        return None;
    }
    let rest = &lower[word..];
    let rest = rest.strip_prefix('-').unwrap_or(rest);
    let part = rest.split('-').next().unwrap_or(rest);
    let part = part.split('+').next().unwrap_or(part);
    let part = part.strip_suffix('t').unwrap_or(part);
    let v = Version::parse(part)?;
    (v.release.len() >= 2).then(|| v.to_string())
}

/// Says a non-CPython implementation in the toolchain's short name, which
/// is where the pins look for it.
fn mark_implementation(t: &mut Toolchain, implementation: &str) {
    if !t.short.to_ascii_lowercase().contains(implementation) {
        t.short = format!("{implementation} {}", t.short);
    }
}

/// The implementation a toolchain is, as far as its names say: PyPy or
/// GraalPy by name, else CPython.
fn implementation_of(t: &Toolchain) -> &'static str {
    let text = format!("{} {}", t.key, t.short).to_ascii_lowercase();
    if text.contains("pypy") {
        "pypy"
    } else if text.contains("graalpy") {
        "graalpy"
    } else {
        "cpython"
    }
}

/// Whether the toolchain is an environment (its packages a project's).
fn is_env(t: &Toolchain) -> bool {
    t.env
        .iter()
        .any(|(k, _)| k == "VIRTUAL_ENV" || k == "CONDA_PREFIX")
}

/// The interpreters a version manager keeps in `versions`: a folder each,
/// named by its version (uv: `cpython-3.12.4-<platform>`). Links are left
/// out (mise's `3.12 -> 3.12.4`) except where `links` (pyenv-virtualenv's
/// environments are links by their names).
fn managed(manager: &str, versions: &Path, links: bool) -> Vec<Toolchain> {
    let Ok(entries) = std::fs::read_dir(versions) else {
        return Vec::new();
    };
    let mut entries: Vec<(String, PathBuf, bool)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let link = e.file_type().ok()?.is_symlink();
            (!name.starts_with('.') && (links || !link)).then(|| (name, e.path(), link))
        })
        .collect();
    // Real folders first, so a link to one is the duplicate.
    entries.sort_by(|a, b| (a.2, &a.0).cmp(&(b.2, &b.0)));
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut found: Vec<Toolchain> = Vec::new();
    for (name, dir, _) in entries {
        let real = std::fs::canonicalize(&dir).unwrap_or_else(|_| dir.clone());
        if seen.contains(&real) {
            continue;
        }
        let t = match environment(&dir) {
            Some(t) => Some(t),
            None => interpreter_in(&dir).map(|python| {
                let mut t = toolchain_at(&dir, Layout::Own, python);
                t.version = version_in_name(&name);
                t
            }),
        };
        let Some(mut t) = t else { continue };
        seen.push(real);
        t.key = format!("{manager}:{name}");
        t.short = format!("{manager} {name}");
        t.source = manager.to_string();
        // uv's folder names say the platform too: its own word for them.
        t.tag = Some(match manager {
            "uv" => "uv managed".to_string(),
            _ => format!("{manager} {name}"),
        });
        found.push(t);
    }
    let version = |t: &Toolchain| t.version.as_deref().and_then(Version::parse);
    found.sort_by(|a, b| version(a).cmp(&version(b)).then_with(|| a.key.cmp(&b.key)));
    found
}

/// The Windows installs in `folder` ([`Env::installs`]): each folder named
/// `Python*` (any case) with its own `python.exe`, an installation of its
/// own (its folder and `Scripts` first on `PATH`), named
/// `python.org:<folder>`. Its version waits for the probe (`Python312`
/// says no patch release, the install manager's `pythoncore-3.14-64` none
/// either).
fn installs_in(folder: &Path) -> Vec<Toolchain> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
        .filter(|(name, _)| name.to_ascii_lowercase().starts_with("python"))
        .collect();
    dirs.sort();
    let mut out = Vec::new();
    for (name, dir) in dirs {
        let python = dir.join("python.exe");
        if !python.is_file() || is_venv(&dir) || is_conda(&dir) {
            continue;
        }
        let mut t = toolchain_at(&dir, Layout::Own, python);
        t.key = format!("python.org:{name}");
        t.short = name;
        t.source = "python.org".into();
        t.tag = Some("python.org".into());
        out.push(t);
    }
    out
}

/// The folders of `dir` that `minor` names a Python of (`3.N`), oldest
/// first: the minor, the folder's name, its path.
fn minors_in(dir: &Path, minor: impl Fn(&str) -> Option<u32>) -> Vec<(u32, String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<(u32, String, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            Some((minor(&name)?, name, e.path()))
        })
        .collect();
    found.sort();
    found
}

/// python.org's installs on macOS ([`Env::frameworks`]): `Versions/3.13`
/// (`Current` is a link to one), its `bin` first on `PATH`. The version
/// waits for the probe, which says the patch release.
fn frameworks_in(versions: &Path) -> Vec<Toolchain> {
    minors_in(versions, |name| name.strip_prefix("3.")?.parse().ok())
        .into_iter()
        .filter_map(|(_, name, dir)| {
            let mut t = toolchain_at(&dir, Layout::Own, interpreter_in(&dir)?);
            t.key = format!("python.org:{name}");
            t.short = format!("Python {name}");
            t.source = "python.org".into();
            t.tag = Some("python.org".into());
            Some(t)
        })
        .collect()
}

/// Homebrew's Pythons ([`Env::homebrew`]): `opt/python@3.13`, whose `bin`
/// may hold only versioned names; `libexec/bin` has the bare ones
/// (`python`, `python3`, `pip`) and goes before it on `PATH`.
fn brewed(opt: &Path) -> Vec<Toolchain> {
    minors_in(opt, |name| name.strip_prefix("python@3.")?.parse().ok())
        .into_iter()
        .filter_map(|(_, name, dir)| {
            let mut t = toolchain_at(&dir, Layout::Own, interpreter_in(&dir)?);
            let bare = dir.join("libexec").join("bin");
            if bare.is_dir() {
                for (name, program) in tools_in(&bare) {
                    if !t.tools.iter().any(|(n, _)| *n == name) {
                        t.tools.push((name, program));
                    }
                }
                t.tools.sort();
                t.path.insert(0, bare);
            }
            t.key = format!("homebrew:{name}");
            t.short = name;
            t.source = "Homebrew".into();
            t.tag = Some("Homebrew".into());
            Some(t)
        })
        .collect()
}

/// conda's environments: each install's base and `envs`, and those
/// `environments.txt` lists. Named `conda:<name>` (`conda:base`); a name
/// two of them share, and an environment made by its path, by its folder.
fn conda_envs(env: &Env) -> Vec<Toolchain> {
    let mut prefixes: Vec<(String, PathBuf)> = Vec::new();
    for install in &env.conda_installs {
        if is_conda(install) {
            prefixes.push(("base".into(), install.clone()));
        }
        if let Ok(entries) = std::fs::read_dir(install.join("envs")) {
            let mut envs: Vec<(String, PathBuf)> = entries
                .filter_map(Result::ok)
                .filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
                .collect();
            envs.sort();
            prefixes.extend(envs);
        }
    }
    if let Some(list) = &env.conda_environments {
        if let Ok(text) = std::fs::read_to_string(list) {
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                let prefix = PathBuf::from(line);
                let name = if prefix.join("envs").is_dir() {
                    "base".to_string()
                } else if prefix
                    .parent()
                    .and_then(Path::file_name)
                    .is_some_and(|n| n == "envs")
                {
                    prefix
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                prefixes.push((name, prefix));
            }
        }
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut out: Vec<Toolchain> = Vec::new();
    for (name, prefix) in prefixes {
        if !is_conda(&prefix) {
            continue;
        }
        let real = std::fs::canonicalize(&prefix).unwrap_or_else(|_| prefix.clone());
        if seen.contains(&real) {
            continue;
        }
        let Some(python) = interpreter_in(&prefix) else {
            continue;
        };
        seen.push(real);
        let mut t = toolchain_at(&prefix, Layout::Conda, python);
        let key = format!("conda:{name}");
        if !name.is_empty() && !out.iter().any(|o| o.key == key) {
            t.key = key;
            t.short = format!("conda {name}");
            t.tag = Some(format!("conda: {name}"));
        }
        t.source = "conda".into();
        out.push(t);
    }
    out
}

/// Whether `program` is a version manager's shim (pyenv's, asdf's, mise's,
/// any `shims` folder), the Windows Store's stub or Apple's: a shim picks an
/// interpreter by the folder it runs in and may install one, the Store's stub
/// opens the Store, Apple's asks on the screen to install the developer
/// tools ([`apple_stub`]), so none is listed nor run.
pub fn is_shim(program: &Path) -> bool {
    let real = std::fs::canonicalize(program).unwrap_or_else(|_| program.to_path_buf());
    let in_named = |p: &Path, name: &str| {
        p.parent()
            .and_then(Path::file_name)
            .and_then(OsStr::to_str)
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
    };
    [program, real.as_path()].iter().any(|p| {
        in_named(p, "shims")
            || in_named(p, "WindowsApps")
            || (cfg!(target_os = "macos") && apple_stub(p, &developer_folders()))
    })
}

/// Where macOS looks for the developer tools: the folder `DEVELOPER_DIR`
/// names, the one `xcode-select` chose, Xcode's and the command line tools'.
fn developer_folders() -> Vec<PathBuf> {
    std::env::var_os("DEVELOPER_DIR")
        .map(PathBuf::from)
        .into_iter()
        .chain(
            [
                "/var/db/xcode_select_link",
                "/Applications/Xcode.app/Contents/Developer",
                "/Library/Developer/CommandLineTools",
            ]
            .map(PathBuf::from),
        )
        .collect()
}

/// Whether `program` is macOS' `/usr/bin/python3` with no Python behind it:
/// it runs the developer tools' `python3`, and with none in any of
/// `folders` puts up a dialog that offers to install them.
fn apple_stub(program: &Path, folders: &[PathBuf]) -> bool {
    program == Path::new("/usr/bin/python3")
        && !folders.iter().any(|f| f.join("usr/bin/python3").is_file())
}

/// The names looked for in each folder of `PATH`, in order: what a bare
/// `python3` runs, a bare `python`, then the versioned names.
fn path_names() -> Vec<String> {
    let mut names = vec![exe("python3"), exe("python")];
    names.extend((6..=20).rev().map(|minor| exe(&format!("python3.{minor}"))));
    names
}

/// One interpreter on `PATH`, in `PATH`'s order.
#[derive(Clone, Debug)]
enum OnPath {
    /// A version manager's shim; pyenv's when its root is given.
    Shim(Option<PathBuf>),
    Program(PathBuf),
}

fn walk_path(env: &Env) -> Vec<OnPath> {
    let Some(path) = env.path.as_deref() else {
        return Vec::new();
    };
    let names = path_names();
    let mut out = Vec::new();
    for dir in std::env::split_paths(path) {
        // pyenv-win's shims are batch files (`python.bat`), which a bare
        // `python` runs first from their folder.
        let shims: &[&str] = if cfg!(windows) && is_shim(&dir.join("python.bat")) {
            &["python.bat", "python3.bat"]
        } else {
            &[]
        };
        for name in names
            .iter()
            .map(String::as_str)
            .chain(shims.iter().copied())
        {
            let p = dir.join(name);
            if !p.is_file() {
                continue;
            }
            if is_shim(&p) {
                let pyenv = env
                    .pyenv
                    .as_ref()
                    .filter(|root| dir.starts_with(root.join("shims")))
                    .cloned();
                out.push(OnPath::Shim(pyenv));
            } else {
                out.push(OnPath::Program(p));
            }
        }
    }
    out
}

/// The key of the found toolchain a program on `PATH` is: an
/// environment's or an installation's whose folder it is in, or one whose
/// interpreter is the same real file (a base interpreter only: an
/// environment's `python` is a link to its base's).
fn same_as(found: &[Toolchain], program: &Path) -> Option<String> {
    let dir = program.parent()?;
    if let Some(t) = found.iter().find(|t| t.path.iter().any(|p| p == dir)) {
        return Some(t.key.clone());
    }
    let real = std::fs::canonicalize(program).ok()?;
    found
        .iter()
        .filter(|t| !is_env(t))
        .find(|t| {
            t.tool("python")
                .and_then(|p| std::fs::canonicalize(p).ok())
                .is_some_and(|r| r == real)
        })
        .map(|t| t.key.clone())
}

/// pyenv's global version (`$PYENV_ROOT/version`), unless it is `system`.
fn pyenv_global(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("version")).ok()?;
    first_line(&text).filter(|v| v != "system")
}

/// The first line of a version file that is no comment.
fn first_line(text: &str) -> Option<String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .find(|l| !l.is_empty())
        .map(str::to_string)
}

/// The keys of the interpreters a bare `python3` could run, in `PATH`'s
/// order (a pyenv shim stands for pyenv's global version).
fn path_keys(found: &Discovery, env: &Env) -> Vec<(String, &'static str)> {
    let mut keys: Vec<(String, &'static str)> = Vec::new();
    for item in walk_path(env) {
        let key = match item {
            OnPath::Shim(Some(root)) => pyenv_global(&root)
                .map(|v| format!("pyenv:{v}"))
                .filter(|k| found.find(k).is_some())
                .map(|k| (k, "pyenv global")),
            OnPath::Shim(None) => None,
            OnPath::Program(p) => same_as(&found.toolchains, &p).map(|k| (k, "PATH")),
        };
        if let Some(key) = key {
            if !keys.iter().any(|(k, _)| *k == key.0) {
                keys.push(key);
            }
        }
    }
    keys
}

pub fn discover(root: &Path) -> Discovery {
    discover_in(root, &Env::from_process())
}

/// The workspace's own environments: at the root first, in
/// [`ENV_FOLDERS`]' order after `UV_PROJECT_ENVIRONMENT`, then one folder
/// down.
fn workspace_envs(root: &Path, env: &Env) -> Vec<Toolchain> {
    let mut out: Vec<Toolchain> = Vec::new();
    let add = |prefix: PathBuf, source: &str, out: &mut Vec<Toolchain>| {
        if out
            .iter()
            .any(|t| t.home.as_deref() == Some(prefix.as_path()))
        {
            return;
        }
        if let Some(mut t) = environment(&prefix) {
            t.source = source.to_string();
            if let Ok(rel) = prefix.strip_prefix(root) {
                t.short = rel.display().to_string();
            }
            // A project tool's own in-project environment (Poetry's
            // `virtualenvs.in-project`, `PIPENV_VENV_IN_PROJECT`, PDM's
            // default) says the tool.
            if let Some(tool) = prefix
                .parent()
                .and_then(|project| managers::markers(project).into_iter().next())
            {
                if t.tag.as_deref() != Some("uv") {
                    t.tag = Some(tool.tag().to_string());
                }
            }
            out.push(t);
        }
    };
    if let Some(dir) = &env.uv_project_environment {
        add(root.join(dir), "UV_PROJECT_ENVIRONMENT", &mut out);
    }
    for name in ENV_FOLDERS {
        add(root.join(name), "workspace", &mut out);
    }
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    let mut subfolders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.')
                && !ENV_FOLDERS.contains(&name.as_ref())
                && name != "node_modules"
                && name != "__pycache__"
                && name != "target"
        })
        .map(|e| e.path())
        .collect();
    subfolders.sort();
    for dir in subfolders {
        if is_venv(&dir) || is_conda(&dir) {
            continue;
        }
        for name in ENV_FOLDERS {
            add(dir.join(name), "workspace", &mut out);
        }
    }
    out
}

/// Adds `t` unless a toolchain of the same key or folder is there.
fn push_new(t: Toolchain, found: &mut Vec<Toolchain>) {
    let real = |t: &Toolchain| {
        t.home
            .as_ref()
            .map(|h| std::fs::canonicalize(h).unwrap_or_else(|_| h.clone()))
    };
    let this = real(&t);
    let dup = found
        .iter()
        .any(|o| o.key == t.key || (this.is_some() && real(o) == this));
    if !dup {
        found.push(t);
    }
}

/// [`discover`] against a given environment.
pub fn discover_in(root: &Path, env: &Env) -> Discovery {
    let mut found: Vec<Toolchain> = workspace_envs(root, env);
    let push = |t: Toolchain, found: &mut Vec<Toolchain>| {
        push_new(t, found);
    };
    // The environments project tools keep elsewhere (Poetry's, pipenv's,
    // PDM's, a uv workspace's), from files.
    for t in managers::from_files(root, env) {
        push(t, &mut found);
    }
    for (var, prefix) in [
        ("VIRTUAL_ENV", &env.virtual_env),
        ("CONDA_PREFIX", &env.conda_prefix),
    ] {
        if let Some(mut t) = prefix.as_deref().and_then(environment) {
            t.source = var.to_string();
            push(t, &mut found);
        }
    }
    let managers: [(&str, Option<PathBuf>, bool); 4] = [
        ("uv", env.uv_python.clone(), false),
        (
            "pyenv",
            env.pyenv.as_ref().map(|r| r.join("versions")),
            true,
        ),
        (
            "asdf",
            env.asdf.as_ref().map(|r| r.join("installs").join("python")),
            false,
        ),
        (
            "mise",
            env.mise.as_ref().map(|r| r.join("installs").join("python")),
            false,
        ),
    ];
    for (manager, dir, links) in managers {
        if let Some(dir) = dir {
            for mut t in managed(manager, &dir, links) {
                if manager == "uv" {
                    // uv's names start with the implementation.
                    let name = t.key.trim_start_matches("uv:").to_string();
                    if let Some(v) = version_in_name(&name) {
                        let implementation = name.split('-').next().unwrap_or("cpython");
                        t.short = if implementation == "cpython" {
                            format!("uv {v}")
                        } else {
                            format!("uv {implementation} {v}")
                        };
                    }
                }
                push(t, &mut found);
            }
        }
    }
    for folder in &env.installs {
        for t in installs_in(folder) {
            push(t, &mut found);
        }
    }
    for t in env.frameworks.iter().flat_map(|f| frameworks_in(f)) {
        push(t, &mut found);
    }
    for t in env.homebrew.iter().flat_map(|f| brewed(f)) {
        push(t, &mut found);
    }
    for t in conda_envs(env) {
        push(t, &mut found);
    }
    // The interpreters on PATH that no folder above holds.
    let mut reals: Vec<PathBuf> = Vec::new();
    for item in walk_path(env) {
        let OnPath::Program(program) = item else {
            continue;
        };
        if same_as(&found, &program).is_some() {
            continue;
        }
        let real = std::fs::canonicalize(&program).unwrap_or_else(|_| program.clone());
        if reals.contains(&real) {
            continue;
        }
        reals.push(real);
        // An environment whose `bin` is on PATH without its variable.
        let prefix = program.parent().and_then(Path::parent);
        if let Some(mut t) = prefix.filter(|p| is_venv(p)).and_then(environment) {
            t.source = "PATH".into();
            push(t, &mut found);
            continue;
        }
        let dir = program.parent().unwrap_or(Path::new("."));
        let mut t = toolchain_at(dir, Layout::Shared, program.clone());
        t.source = "PATH".into();
        push(t, &mut found);
    }
    let mut out = Discovery {
        toolchains: found,
        ..Discovery::default()
    };
    let keys = path_keys(&out, env);
    detect(&mut out, root, &keys);
    out
}

/// What a `.python-version` asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// `system`: the interpreter on `PATH`.
    System,
    /// A version, whole, in part or as specifiers, of an implementation
    /// (`cpython` unless the pin names another).
    Version {
        implementation: Option<String>,
        specs: Specifiers,
    },
    /// A path, relative to the file's folder.
    Path(PathBuf),
    /// Any other name: a pyenv version's or environment's.
    Name(String),
}

impl Request {
    /// Reads a pin as pyenv and uv write one: `3.12`, `3.12.4`, `3.13t`,
    /// `cpython@3.12`, `cpython-3.12.4-linux-x86_64-gnu`, `pypy3.10`,
    /// `python3.12`, `>=3.11`, a path, `system`, a name.
    pub fn parse(spec: &str, base: &Path) -> Request {
        let spec = spec.trim();
        if spec == "system" {
            return Request::System;
        }
        if is_pathlike(spec) {
            let path = match spec.strip_prefix('~') {
                Some(rest) => crate::home()
                    .map(|h| h.join(rest.trim_start_matches(['/', '\\'])))
                    .unwrap_or_else(|| PathBuf::from(spec)),
                None => PathBuf::from(spec),
            };
            let path = if path.is_absolute() {
                path
            } else {
                base.join(path)
            };
            // `./envs/x` read from `/w` is `/w/envs/x`.
            let path = path
                .components()
                .filter(|c| !matches!(c, std::path::Component::CurDir))
                .collect();
            return Request::Path(path);
        }
        let lower = spec.to_ascii_lowercase();
        let mut implementation = None;
        let mut rest = lower.as_str();
        for (word, name) in [
            ("cpython", "cpython"),
            ("graalpy", "graalpy"),
            ("python", "cpython"),
            ("pypy", "pypy"),
            ("cp", "cpython"),
            ("pp", "pypy"),
            ("py", "cpython"),
        ] {
            if let Some(after) = rest.strip_prefix(word) {
                implementation = Some(name.to_string());
                rest = after.strip_prefix(['@', '-']).unwrap_or(after);
                break;
            }
        }
        if implementation.is_some() && rest.is_empty() {
            return Request::Version {
                implementation,
                specs: Specifiers(Vec::new()),
            };
        }
        if rest.starts_with(['<', '>', '=', '!', '~']) {
            return match Specifiers::parse(rest) {
                Some(specs) => Request::Version {
                    implementation,
                    specs,
                },
                None => Request::Name(spec.to_string()),
            };
        }
        // uv's key: the version, then the platform after a dash.
        let version = rest.split('-').next().unwrap_or(rest);
        let version = version.split('+').next().unwrap_or(version);
        let version = version.strip_suffix('t').unwrap_or(version);
        // A version without an implementation is CPython's, as pyenv reads
        // `3.12`.
        let implementation = implementation.or_else(|| Some("cpython".to_string()));
        match Version::parse(version) {
            Some(v) => Request::Version {
                implementation,
                specs: Specifiers::prefix(&v),
            },
            None => Request::Name(spec.to_string()),
        }
    }
}

/// What a workspace pins.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// As written.
    pub spec: String,
    /// The file that says it.
    pub file: String,
    /// The folder the file is in (a relative path in it is from there).
    pub dir: PathBuf,
}

/// The `.python-version` from the workspace's folder up: its first line
/// that is no comment.
pub fn pinned(root: &Path) -> Option<Pin> {
    for dir in root.ancestors() {
        if let Ok(text) = std::fs::read_to_string(dir.join(".python-version")) {
            if let Some(spec) = first_line(&text) {
                return Some(Pin {
                    spec,
                    file: ".python-version".into(),
                    dir: dir.to_path_buf(),
                });
            }
        }
    }
    None
}

/// `[project] requires-python` of the workspace's own `pyproject.toml`, as
/// written.
pub fn requires_python(root: &Path) -> Option<String> {
    let text = std::fs::read_to_string(root.join("pyproject.toml")).ok()?;
    toml_string(&text, "project", "requires-python")
}

/// A string `key` of a `[table]` in TOML text, read line by line (a basic
/// or literal string on the key's own line, which is how
/// `requires-python` is written).
fn toml_string(text: &str, table: &str, key: &str) -> Option<String> {
    let mut in_table = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            let name = line.trim_start_matches('[').split(']').next().unwrap_or("");
            in_table = name.trim() == table;
            continue;
        }
        if !in_table {
            continue;
        }
        let Some((k, value)) = line.split_once('=') else {
            continue;
        };
        if k.trim().trim_matches(['"', '\'']) != key {
            continue;
        }
        let value = value.trim();
        let quote = value.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let inner = &value[1..];
        return inner.find(quote).map(|end| inner[..end].trim().to_string());
    }
    None
}

fn version_of(t: &Toolchain) -> Option<Version> {
    t.version.as_deref().and_then(Version::parse)
}

/// The best interpreter for a version request: the one `PATH` runs when it
/// satisfies it, else the highest base interpreter that does (the first
/// found among equals).
fn best(
    toolchains: &[Toolchain],
    implementation: Option<&str>,
    specs: &Specifiers,
    on_path: Option<&str>,
) -> Option<String> {
    let fits = |t: &Toolchain| {
        implementation.is_none_or(|i| implementation_of(t) == i)
            && version_of(t).is_some_and(|v| specs.contains(&v))
    };
    if let Some(t) = on_path.and_then(|k| toolchains.iter().find(|t| t.key == k)) {
        if fits(t) {
            return Some(t.key.clone());
        }
    }
    let mut best: Option<(&Toolchain, Version)> = None;
    for t in toolchains.iter().filter(|t| !is_env(t) && fits(t)) {
        let v = version_of(t)?;
        if best.as_ref().is_none_or(|(_, b)| v > *b) {
            best = Some((t, v));
        }
    }
    best.map(|(t, _)| t.key.clone())
}

/// The reason a `requires-python` gives.
const REQUIRES: &str = "pyproject.toml requires-python";

/// Sets `detected`, `reason` and `missing` from the toolchains found.
/// `path_keys` are those a bare `python3` could run, in `PATH`'s order.
fn detect(out: &mut Discovery, root: &Path, path_keys: &[(String, &'static str)]) {
    out.detected = None;
    out.reason = None;
    out.missing = None;
    // The workspace's own environment: at the root, else the one below.
    let relative = |t: &Toolchain| {
        t.home
            .as_ref()
            .and_then(|h| h.strip_prefix(root).ok())
            .map(|r| r.components().count())
    };
    let own: Vec<&Toolchain> = out
        .toolchains
        .iter()
        .filter(|t| t.source == "workspace" || t.source == "UV_PROJECT_ENVIRONMENT")
        .collect();
    // The environments project tools keep elsewhere, by their project.
    let kept: Vec<&Toolchain> = out
        .toolchains
        .iter()
        .filter(|t| t.project.is_some())
        .collect();
    let at_root = own
        .iter()
        .find(|t| t.source == "UV_PROJECT_ENVIRONMENT" || relative(t) == Some(1))
        .or_else(|| kept.iter().find(|t| t.project.as_deref() == Some(root)));
    // One folder down: the one project there that has an environment
    // (two are two projects', neither the workspace's).
    let mut below: Vec<(PathBuf, &Toolchain)> = Vec::new();
    for t in own.iter().filter(|t| relative(t) == Some(2)) {
        if let Some(project) = t.home.as_ref().and_then(|h| h.parent()) {
            below.push((project.to_path_buf(), t));
        }
    }
    for t in &kept {
        if let Some(project) = t.project.as_ref().filter(|p| p.parent() == Some(root)) {
            below.push((project.clone(), t));
        }
    }
    // And only for a root that is no project of its own: a root with its
    // own `pyproject.toml` or `Pipfile` whose environment is not made yet
    // (or went) is not run in another project's, whose packages are that
    // project's (`managers::is_project`).
    let one_below = match below.first() {
        Some((project, t))
            if below.iter().all(|(p, _)| p == project) && !managers::is_project(root) =>
        {
            Some(*t)
        }
        _ => None,
    };
    if let Some(t) = at_root.copied().or(one_below) {
        out.detected = Some(t.key.clone());
        out.reason = Some(
            if t.source == "UV_PROJECT_ENVIRONMENT" || t.project.is_some() {
                t.source.clone()
            } else {
                t.short.clone()
            },
        );
        return;
    }
    // What PATH runs: the first that is not known to be Python 2.
    let on_path = path_keys
        .iter()
        .find(|(k, _)| {
            out.find(k)
                .and_then(version_of)
                .is_none_or(|v| v.release.first().copied() != Some(2))
        })
        .cloned();
    let path_key = on_path.as_ref().map(|(k, _)| k.as_str());
    // Whether the version of what PATH runs is known yet (before the
    // probe it may not be, and nothing is called missing).
    let path_known = path_key
        .and_then(|k| out.find(k))
        .is_none_or(|t| t.version.is_some());
    if let Some(pin) = pinned(root) {
        let request = Request::parse(&pin.spec, &pin.dir);
        let hit = match &request {
            Request::System => path_key.map(str::to_string),
            Request::Path(path) => {
                let known = out.toolchains.iter().find(|t| {
                    t.home.as_deref() == Some(path.as_path())
                        || t.key == path.display().to_string()
                        || t.tool("python") == Some(path.as_path())
                });
                match known {
                    Some(t) => Some(t.key.clone()),
                    None => from_folder(path).map(|mut t| {
                        t.source = pin.file.clone();
                        let key = t.key.clone();
                        out.toolchains.push(t);
                        key
                    }),
                }
            }
            Request::Name(name) => ["pyenv", "uv", "conda", "asdf", "mise"]
                .iter()
                .map(|m| format!("{m}:{name}"))
                .find(|k| out.find(k).is_some()),
            Request::Version {
                implementation,
                specs,
            } => {
                // A name a manager keeps it by wins (pyenv's
                // `pypy3.10-7.3.17`), then the version.
                ["pyenv", "uv", "asdf", "mise"]
                    .iter()
                    .map(|m| format!("{m}:{}", pin.spec))
                    .find(|k| out.find(k).is_some())
                    .or_else(|| best(&out.toolchains, implementation.as_deref(), specs, path_key))
            }
        };
        match hit {
            Some(key) => {
                out.detected = Some(key);
                out.reason = Some(pin.file);
                return;
            }
            // A version nothing has, once PATH's is known; a path or a
            // name nothing is.
            None if path_known || !matches!(request, Request::Version { .. }) => {
                out.missing = Some(pin.spec.clone());
                out.reason = Some(pin.file.clone());
            }
            None => {}
        }
    }
    let requires = if out.missing.is_none() {
        requires_python(root).and_then(|text| Some((Specifiers::parse(&text)?, text)))
    } else {
        None
    };
    if let Some((specs, text)) = &requires {
        // PATH's interpreter stays unless its version is known and does
        // not satisfy the range (as `engines.node` is read).
        let path_fits = path_key
            .and_then(|k| out.find(k))
            .map(|t| version_of(t).map(|v| specs.contains(&v)));
        if !matches!(path_fits, Some(None) | Some(Some(true))) {
            match best(&out.toolchains, None, specs, None) {
                Some(key) => {
                    out.detected = Some(key);
                    out.reason = Some(REQUIRES.into());
                    return;
                }
                None => {
                    out.missing = Some(text.clone());
                    out.reason = Some(REQUIRES.into());
                }
            }
        }
    }
    if let Some((key, why)) = on_path {
        out.detected = Some(key);
        if out.missing.is_none() {
            out.reason = Some(why.to_string());
        }
        return;
    }
    // Nothing on PATH: the highest base interpreter.
    let mut highest: Option<(&Toolchain, Option<Version>)> = None;
    for t in out.toolchains.iter().filter(|t| !is_env(t)) {
        let v = version_of(t);
        if highest.as_ref().is_none_or(|(_, b)| v > *b) {
            highest = Some((t, v));
        }
    }
    if let Some((t, _)) = highest {
        out.detected = Some(t.key.clone());
        out.reason.get_or_insert("highest installed".into());
    }
}

/// How long the probe may take (estimate): an interpreter starts in tens
/// of milliseconds; anything slower is not left to hold the probe.
const PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// The probe's one line: the version, `sys.prefix`, `sys.base_prefix` and
/// the implementation, a line each. `platform.python_version()` keeps a
/// pre-release's tag (`3.14.0a2`).
const PROBE: &str = "import sys, platform; print(platform.python_version(), sys.prefix, sys.base_prefix, sys.implementation.name, sep='\\n')";

/// What an interpreter says of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Probed {
    pub version: String,
    pub prefix: PathBuf,
    pub base_prefix: PathBuf,
    /// `cpython`, `pypy`, `graalpy`.
    pub implementation: String,
}

impl Probed {
    /// A virtual environment's interpreter.
    pub fn is_venv(&self) -> bool {
        self.prefix != self.base_prefix
    }
}

/// Runs `python -I -c <PROBE>` (isolated: no user site, no `PYTHON*`
/// variable, not the folder it runs in) with stdin closed; `None` past
/// the probe's timeout (5 s), the process killed, or for a shim, which is never
/// run.
pub fn probe_program(python: &Path, dir: &Path) -> Option<Probed> {
    use std::io::Read;
    if is_shim(python) {
        return None;
    }
    let mut command = std::process::Command::new(python);
    command
        .args(["-I", "-c", PROBE])
        .current_dir(if dir.is_dir() { dir } else { Path::new(".") })
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::no_window(&mut command);
    let mut child = command.spawn().ok()?;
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
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    if !status.success() {
        return None;
    }
    let mut text = String::new();
    child
        .stdout
        .take()?
        .take(16 * 1024)
        .read_to_string(&mut text)
        .ok()?;
    let mut lines = text.lines();
    let version = Version::parse(lines.next()?)?.to_string();
    Some(Probed {
        version,
        prefix: PathBuf::from(lines.next()?),
        base_prefix: PathBuf::from(lines.next()?),
        implementation: lines.next()?.trim().to_ascii_lowercase(),
    })
}

/// Asks each interpreter whose version is unknown, then matches the pins
/// again.
pub fn probe(root: &Path, found: &mut Discovery) {
    probe_in(root, found, &Env::from_process())
}

/// [`probe`] against a given environment.
pub fn probe_in(root: &Path, found: &mut Discovery, env: &Env) {
    for t in &mut found.toolchains {
        if t.version.is_some() {
            continue;
        }
        let Some(python) = t.tool("python").map(Path::to_path_buf) else {
            continue;
        };
        let Some(said) = probe_program(&python, root) else {
            continue;
        };
        t.version = Some(said.version.clone());
        // An interpreter named by its file that is an environment's after
        // all: the environment's variables and `PATH`.
        if said.is_venv() && !is_env(t) {
            if let Some(mut venv) = environment(&said.prefix) {
                venv.key = t.key.clone();
                venv.source = t.source.clone();
                venv.version = Some(said.version.clone());
                *t = venv;
            }
        }
        if said.implementation != "cpython" {
            mark_implementation(t, &said.implementation);
        }
    }
    // What the project tools say of their environments, where the files
    // did not tell (a `virtualenvs.path` set otherwise, Hatch's).
    for t in managers::asked(root, env) {
        let same = found.toolchains.iter_mut().find(|o| o.home == t.home);
        match same {
            // An in-project environment is the tool's.
            Some(o) if o.project.is_none() && o.tag.as_deref() != Some("uv") => o.tag = t.tag,
            Some(_) => {}
            None => {
                let mut t = t;
                if t.version.is_none() {
                    if let Some(python) = t.tool("python").map(Path::to_path_buf) {
                        t.version = probe_program(&python, root).map(|p| p.version);
                    }
                }
                push_new(t, &mut found.toolchains);
            }
        }
    }
    let keys = path_keys(found, env);
    detect(found, root, &keys);
}

/// The interpreter for processes started in a folder: what the debugger
/// (debugpy) and the test runner start `python` with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Runtime {
    /// The interpreter: the chosen (or detected) toolchain's, else the
    /// first `python3` or `python` on `PATH` that is no shim, else the bare
    /// name `python3`.
    pub python: PathBuf,
    /// The variables to set over the inherited environment (`PATH` with
    /// the environment's folder first, `VIRTUAL_ENV` or `CONDA_PREFIX`).
    pub env: Vec<(OsString, OsString)>,
    /// The key of the toolchain that applied, if one did.
    pub toolchain: Option<String>,
}

/// The interpreter and the environment for processes started in `dir`,
/// under the toolchain applied to the workspace that holds it
/// ([`crate::activate`]).
pub fn runtime(dir: &Path) -> Runtime {
    runtime_with(&crate::active(dir), std::env::var_os("PATH"))
}

/// [`runtime`] against given toolchains and an inherited `PATH`.
pub fn runtime_with(toolchains: &[Toolchain], inherited_path: Option<OsString>) -> Runtime {
    let none: [&str; 0] = [];
    let resolved = crate::resolve_with(
        Path::new("python"),
        &none,
        toolchains,
        inherited_path.clone(),
    );
    let path = resolved
        .env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| v.clone())
        .or(inherited_path);
    let python = if resolved.program.components().count() > 1 {
        resolved.program
    } else {
        first_on_path(path.as_deref()).unwrap_or_else(|| PathBuf::from("python3"))
    };
    Runtime {
        python,
        env: resolved.env,
        toolchain: toolchains
            .iter()
            .find(|t| t.kind == KIND.id)
            .map(|t| t.key.clone()),
    }
}

impl Runtime {
    /// A command that runs the interpreter with `args`. The caller sets the
    /// directory, its own variables (which win) and the pipes.
    pub fn command<S: AsRef<OsStr>>(&self, args: &[S]) -> std::process::Command {
        let mut cmd = std::process::Command::new(&self.python);
        cmd.args(args);
        for (k, v) in &self.env {
            cmd.env(k, v);
        }
        cmd
    }
}

/// The first `python3` or `python` on `path` that is no shim.
fn first_on_path(path: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?).find_map(|dir| {
        [exe("python3"), exe("python")]
            .into_iter()
            .map(|name| dir.join(name))
            .find(|p| p.is_file() && !is_shim(p))
    })
}

/// The workspace's interpreter for `dir`: the applied toolchain's, else
/// the first on `PATH` that is no shim; `None` when there is none.
pub fn interpreter(dir: &Path) -> Option<PathBuf> {
    let python = runtime(dir).python;
    python.is_absolute().then_some(python)
}

/// The folders an interpreter imports installed packages from, as far as
/// its files say (no process run; the debugger looks for debugpy there,
/// the manifest help for the installed versions): `site-packages` (and Debian's
/// `dist-packages`) under its prefix (the folder above `bin` or
/// `Scripts`, or the one holding `python.exe`), and, for an interpreter
/// that is a link to another (a virtual environment's) the base's own when
/// the environment includes them (`pyvenv.cfg`'s
/// `include-system-site-packages`, or no `pyvenv.cfg`).
pub fn site_packages(interpreter: &Path) -> Vec<PathBuf> {
    let mut prefixes = Vec::new();
    let prefix = prefix_of(interpreter);
    let isolated = prefix
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p.join("pyvenv.cfg")).ok())
        .is_some_and(|cfg| !includes_system_packages(&cfg));
    prefixes.extend(prefix);
    if !isolated {
        if let Ok(real) = interpreter.canonicalize() {
            if let Some(base) = prefix_of(&real) {
                if !prefixes.contains(&base) {
                    prefixes.push(base);
                }
            }
        }
    }
    let mut out = Vec::new();
    for prefix in prefixes {
        // Windows' layout.
        out.push(prefix.join("Lib").join("site-packages"));
        let lib = prefix.join("lib");
        let Ok(entries) = std::fs::read_dir(&lib) else {
            continue;
        };
        let mut versions: Vec<PathBuf> = entries
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("python"))
            .map(|e| e.path())
            .collect();
        versions.sort();
        for dir in versions {
            out.push(dir.join("site-packages"));
            out.push(dir.join("dist-packages"));
        }
    }
    out.retain(|p| p.is_dir());
    out
}

/// The folder above the interpreter's own (`<prefix>/bin/python`,
/// `<prefix>\Scripts\python.exe`), or the one holding it where that is
/// the prefix (Windows' `<prefix>\python.exe`).
fn prefix_of(interpreter: &Path) -> Option<PathBuf> {
    let folder = interpreter.parent()?;
    let name = folder.file_name()?.to_string_lossy().to_ascii_lowercase();
    if name == "bin" || name == "scripts" {
        folder.parent().map(Path::to_path_buf)
    } else {
        Some(folder.to_path_buf())
    }
}

/// `include-system-site-packages = true` in a `pyvenv.cfg`.
fn includes_system_packages(cfg: &str) -> bool {
    cfg.lines().any(|line| {
        let Some((key, value)) = line.split_once('=') else {
            return false;
        };
        key.trim() == "include-system-site-packages" && value.trim().eq_ignore_ascii_case("true")
    })
}

#[cfg(test)]
mod tests;
