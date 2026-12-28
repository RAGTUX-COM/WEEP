//! The environments a project tool keeps for a project outside its folder
//! (`docs/python.md`, "Environments and paths"): Poetry's and pipenv's
//! (named by a hash of the project's folder, in a folder of the tool's
//! own), PDM's (the interpreter its `.pdm-python` names), Hatch's (asked
//! of Hatch), and the environment of the uv workspace a project is a
//! member of (`uv run`'s, at the workspace's root, above WEEP's).
//!
//! Each only for a project that has the tool's marker file: Poetry's
//! `poetry.lock` or `[tool.poetry]`, pipenv's `Pipfile`, PDM's
//! `.pdm-python`, Hatch's `hatch.toml` or `[tool.hatch]`, uv's
//! `[tool.uv.workspace]` above. The projects are the workspace's root and
//! the folders one down, as for the in-project environments.
//!
//! **From files** ([`from_files`], no process): Poetry's
//! `<name>-<hash>-py<X.Y>` folders under its `virtualenvs` folder
//! (`POETRY_VIRTUALENVS_PATH`, `virtualenvs.path` of the project's
//! `poetry.toml` or the user's `config.toml`, else `<cache>/virtualenvs`),
//! the one its `envs.toml` names first; pipenv's `<name>-<hash>` under
//! `WORKON_HOME` (else `virtualenvs` in the XDG data folder), or what a
//! `.venv` file in the project names; PDM's `.pdm-python`. Only the hash is
//! matched, so the tools' rules for the name part (their normalisations,
//! which change between releases) do not matter.
//!
//! **From the tools** ([`asked`], which starts them; the probe's part):
//! `poetry env info -p`, `pipenv --venv`, `hatch env find default`, each
//! in the project's folder with a timeout, without the environment WEEP
//! itself runs in (`VIRTUAL_ENV`, `CONDA_PREFIX`: both tools answer with
//! that one when set). None of the three makes an environment. The
//! program is the one the user's settings name (`poetry.executable`,
//! `pipenv.executable`; Hatch has no key), else the first on `PATH` that
//! is no shim.

use super::{environment, toml_string, Env};
use crate::Toolchain;
use base64::Engine;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::Stdio;

/// A project tool whose environments are found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Poetry,
    Pipenv,
    Pdm,
    Hatch,
    /// A uv workspace's environment, at its root above the project.
    UvWorkspace,
}

impl Tool {
    /// The tag of its environments' rows.
    pub fn tag(self) -> &'static str {
        match self {
            Tool::Poetry => "Poetry",
            Tool::Pipenv => "pipenv",
            Tool::Pdm => "PDM",
            Tool::Hatch => "Hatch",
            Tool::UvWorkspace => "uv",
        }
    }

    /// The source a toolchain it found says.
    fn source(self) -> &'static str {
        match self {
            Tool::UvWorkspace => "uv workspace",
            other => other.tag(),
        }
    }
}

/// `[table]` (or a table below it, `[tool.poetry.dependencies]`) in a
/// TOML file's text.
fn has_table(text: &str, table: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim();
        let Some(name) = l.strip_prefix('[') else {
            return false;
        };
        let name = name.trim_start_matches('[').split(']').next().unwrap_or("");
        let name = name.trim();
        name == table || name.starts_with(&format!("{table}."))
    })
}

/// The tools whose marker the project folder `dir` has.
pub fn markers(dir: &Path) -> Vec<Tool> {
    let pyproject = std::fs::read_to_string(dir.join("pyproject.toml")).unwrap_or_default();
    let mut tools = Vec::new();
    if dir.join("poetry.lock").is_file() || has_table(&pyproject, "tool.poetry") {
        tools.push(Tool::Poetry);
    }
    if dir.join("Pipfile").is_file() {
        tools.push(Tool::Pipenv);
    }
    if dir.join(".pdm-python").is_file() {
        tools.push(Tool::Pdm);
    }
    if dir.join("hatch.toml").is_file() || has_table(&pyproject, "tool.hatch") {
        tools.push(Tool::Hatch);
    }
    tools
}

/// Whether `dir` is a Python project of its own: a tool's marker
/// ([`markers`]), a `pyproject.toml` with a `[project]` table, a
/// `setup.py`, a `setup.cfg`, a `requirements.txt` or a lock file
/// (`uv.lock`, `pdm.lock`). A `pyproject.toml` that only configures tools
/// (`[tool.ruff]` at a repository's root) makes none. Detection asks it of
/// the workspace's root: a root that is a project is not given the
/// environment of another project one folder down.
pub fn is_project(dir: &Path) -> bool {
    if !markers(dir).is_empty() {
        return true;
    }
    if [
        "setup.py",
        "setup.cfg",
        "requirements.txt",
        "uv.lock",
        "pdm.lock",
    ]
    .iter()
    .any(|name| dir.join(name).is_file())
    {
        return true;
    }
    let pyproject = std::fs::read_to_string(dir.join("pyproject.toml")).unwrap_or_default();
    has_table(&pyproject, "project")
}

/// The project folders: the root, then the folders one down (hidden ones,
/// environments and build folders passed over), in name order.
pub fn project_dirs(root: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![root.to_path_buf()];
    let Ok(entries) = std::fs::read_dir(root) else {
        return dirs;
    };
    let mut below: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.')
                && !super::ENV_FOLDERS.contains(&name.as_ref())
                && !matches!(
                    name.as_ref(),
                    "node_modules" | "__pycache__" | "target" | "site-packages"
                )
        })
        .map(|e| e.path())
        .filter(|d| !super::is_venv(d) && !super::is_conda(d))
        .collect();
    below.sort();
    dirs.extend(below);
    dirs
}

/// The first eight characters of the URL-safe base64 of a SHA-256: Poetry
/// hashes the project's folder whole, pipenv the first six bytes of its
/// `Pipfile`'s path's.
fn hash8(text: &str, bytes: usize) -> String {
    let digest = Sha256::digest(text.as_bytes());
    let encoded = base64::engine::general_purpose::URL_SAFE.encode(&digest[..bytes]);
    encoded.chars().take(8).collect()
}

/// A path as text both as given and with its links resolved: the tools
/// hash one or the other (Poetry the resolved folder, pipenv its
/// `Pipfile`'s path as found).
fn spellings(path: &Path) -> Vec<String> {
    let mut out = vec![path.display().to_string()];
    if let Ok(real) = std::fs::canonicalize(path) {
        let real = real.display().to_string();
        if !out.contains(&real) {
            out.push(real);
        }
    }
    if cfg!(windows) {
        // Python's paths never carry the verbatim `\\?\` that Windows'
        // canonical form has, and Poetry hashes `os.path.normcase`'s, which
        // is lower case there.
        for text in out.clone() {
            let plain = windows_plain(&text);
            for spelling in [plain.clone(), plain.to_lowercase()] {
                if !out.contains(&spelling) {
                    out.push(spelling);
                }
            }
        }
    }
    out
}

/// A Windows path's text without its verbatim prefix: `\\?\C:\x` is
/// `C:\x`, `\\?\UNC\server\share` is `\\server\share`.
fn windows_plain(text: &str) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else {
        text.strip_prefix(r"\\?\").unwrap_or(text).to_string()
    }
}

/// The environment folders in `dir` whose names end in `-<hash>` or hold
/// `-<hash>-py` (Poetry's `name-hash-py3.12`), for any of `hashes`.
fn named_by_hash(dir: &Path, hashes: &[String], poetry: bool) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            hashes.iter().any(|h| {
                if poetry {
                    name.contains(&format!("-{h}-py"))
                } else {
                    name.ends_with(&format!("-{h}"))
                }
            })
        })
        .map(|e| e.path())
        .collect();
    out.sort();
    out
}

/// Poetry's `virtualenvs` folder for the project at `dir`.
fn poetry_venvs(dir: &Path, env: &Env) -> Option<PathBuf> {
    if let Some(set) = &env.poetry_virtualenvs {
        return Some(set.clone());
    }
    // The project's `poetry.toml`, then the user's `config.toml`.
    let configs = [Some(dir.join("poetry.toml")), env.poetry_config.clone()];
    let mut cache = env.poetry_cache.clone();
    for config in configs.into_iter().flatten() {
        let Ok(text) = std::fs::read_to_string(&config) else {
            continue;
        };
        if let Some(path) = toml_string(&text, "virtualenvs", "path") {
            return Some(expand_home(&path));
        }
        if let Some(c) = toml_top_string(&text, "cache-dir") {
            cache = Some(expand_home(&c));
        }
    }
    cache.map(|c| c.join("virtualenvs"))
}

fn expand_home(text: &str) -> PathBuf {
    match text.strip_prefix("~/") {
        Some(rest) => crate::home()
            .map(|h| h.join(rest))
            .unwrap_or_else(|| PathBuf::from(text)),
        None => PathBuf::from(text),
    }
}

/// A string key before any table of a TOML file's text.
fn toml_top_string(text: &str, key: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            return None;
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
        return inner.find(quote).map(|end| inner[..end].to_string());
    }
    None
}

/// The minor version Poetry's `envs.toml` names for one of the project's
/// environment names (`[name-hash] minor = "3.12"`).
fn poetry_active_minor(venvs: &Path, hashes: &[String]) -> Option<String> {
    let text = std::fs::read_to_string(venvs.join("envs.toml")).ok()?;
    let mut table: Option<String> = None;
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[') {
            table = Some(name.trim_end_matches(']').trim_matches('"').to_string());
            continue;
        }
        let ours = table
            .as_deref()
            .is_some_and(|t| hashes.iter().any(|h| t.ends_with(&format!("-{h}"))));
        if !ours {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            if k.trim() == "minor" {
                return Some(v.trim().trim_matches(['"', '\'']).to_string());
            }
        }
    }
    None
}

/// Poetry's environments of the project at `dir`, the active one first.
fn poetry(dir: &Path, env: &Env) -> Vec<PathBuf> {
    let Some(venvs) = poetry_venvs(dir, env) else {
        return Vec::new();
    };
    let hashes: Vec<String> = spellings(dir).iter().map(|p| hash8(p, 32)).collect();
    let mut found = named_by_hash(&venvs, &hashes, true);
    if let Some(minor) = poetry_active_minor(&venvs, &hashes) {
        let suffix = format!("-py{minor}");
        if let Some(ix) = found
            .iter()
            .position(|p| p.to_string_lossy().ends_with(&suffix))
        {
            let active = found.remove(ix);
            found.insert(0, active);
        }
    }
    found
}

/// pipenv's environment of the project at `dir`: what a `.venv` file
/// names (a path, or a name under `WORKON_HOME`), else the folder named
/// by the hash of its `Pipfile`'s path.
fn pipenv(dir: &Path, env: &Env) -> Vec<PathBuf> {
    let dot_venv = dir.join(".venv");
    if dot_venv.is_file() {
        let named = std::fs::read_to_string(&dot_venv).unwrap_or_default();
        let named = named.trim();
        if !named.is_empty() {
            let path = expand_home(named);
            let path = if path.is_absolute() {
                path
            } else if named.contains(['/', '\\']) {
                dir.join(path)
            } else {
                match &env.workon_home {
                    Some(home) => home.join(named),
                    None => return Vec::new(),
                }
            };
            return vec![path];
        }
    }
    let Some(home) = &env.workon_home else {
        return Vec::new();
    };
    if let Some(name) = &env.pipenv_venv_name {
        return vec![home.join(name)];
    }
    let hashes: Vec<String> = spellings(&dir.join("Pipfile"))
        .iter()
        .map(|p| hash8(p, 6))
        .collect();
    named_by_hash(home, &hashes, false)
}

/// PDM's interpreter for the project at `dir` (`.pdm-python`), whose
/// environment it is when it is one.
fn pdm(dir: &Path) -> Vec<PathBuf> {
    let Ok(text) = std::fs::read_to_string(dir.join(".pdm-python")) else {
        return Vec::new();
    };
    let python = PathBuf::from(text.trim());
    if !python.is_absolute() {
        return Vec::new();
    }
    // `<env>/bin/python`, `<env>\Scripts\python.exe`.
    python
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .into_iter()
        .collect()
}

/// A path glob's match, a component at a time: `*` and `?` within a
/// component (uv's workspace `members`).
fn glob_matches(pattern: &str, path: &Path) -> bool {
    fn part(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (Some(b'*'), _) => part(&p[1..], s) || (!s.is_empty() && part(p, &s[1..])),
            (Some(b'?'), Some(_)) => part(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a == b => part(&p[1..], &s[1..]),
            _ => false,
        }
    }
    let parts: Vec<&str> = pattern
        .trim_end_matches('/')
        .split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != ".")
        .collect();
    let names: Vec<String> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts.len() == names.len()
        && parts
            .iter()
            .zip(&names)
            .all(|(p, n)| part(p.as_bytes(), n.as_bytes()))
}

/// The strings of a TOML array `key = [...]` in `[table]`, read line by
/// line (an array over several lines too).
fn toml_strings(text: &str, table: &str, key: &str) -> Vec<String> {
    let mut in_table = false;
    let mut collecting = false;
    let mut buffer = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !collecting && trimmed.starts_with('[') && !trimmed.starts_with("[\"") {
            let name = trimmed
                .trim_start_matches('[')
                .split(']')
                .next()
                .unwrap_or("");
            in_table = name.trim() == table;
            continue;
        }
        if !in_table {
            continue;
        }
        if !collecting {
            let Some((k, value)) = trimmed.split_once('=') else {
                continue;
            };
            if k.trim().trim_matches(['"', '\'']) != key {
                continue;
            }
            collecting = true;
            buffer.push_str(value);
        } else {
            buffer.push_str(trimmed);
        }
        if buffer.contains(']') {
            break;
        }
    }
    let inner = buffer.split(']').next().unwrap_or("");
    let inner = inner.trim().trim_start_matches('[');
    inner
        .split(',')
        .map(|s| s.trim().trim_matches(['"', '\'']).to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// The uv workspace above `root` that has `root` as a member (`[tool.uv.
/// workspace] members` less `exclude`), and its environment's folder
/// (`UV_PROJECT_ENVIRONMENT` from there, else `.venv`): where `uv run`
/// in the project would run. Only for a root that is a project
/// (`pyproject.toml`).
fn uv_workspace(root: &Path, env: &Env) -> Option<PathBuf> {
    if !root.join("pyproject.toml").is_file() {
        return None;
    }
    for above in root.ancestors().skip(1) {
        let Ok(text) = std::fs::read_to_string(above.join("pyproject.toml")) else {
            continue;
        };
        if !has_table(&text, "tool.uv.workspace") {
            continue;
        }
        let rel = root.strip_prefix(above).ok()?;
        let members = toml_strings(&text, "tool.uv.workspace", "members");
        let exclude = toml_strings(&text, "tool.uv.workspace", "exclude");
        let member = members.iter().any(|m| glob_matches(m, rel))
            && !exclude.iter().any(|m| glob_matches(m, rel));
        if !member {
            return None;
        }
        return Some(match &env.uv_project_environment {
            Some(dir) => above.join(dir),
            None => above.join(".venv"),
        });
    }
    None
}

/// The tool's environment at `prefix` as a toolchain of the project at
/// `dir`, when it is one.
fn toolchain(tool: Tool, prefix: &Path, dir: &Path) -> Option<Toolchain> {
    let mut t = environment(prefix)?;
    t.source = tool.source().to_string();
    t.tag = Some(tool.tag().to_string());
    t.project = Some(dir.to_path_buf());
    Some(t)
}

/// The environments the project tools keep for the projects of the
/// workspace at `root`, from files alone: a project's in the order its
/// tool would take them.
pub fn from_files(root: &Path, env: &Env) -> Vec<Toolchain> {
    let mut out = Vec::new();
    if let Some(prefix) = uv_workspace(root, env) {
        out.extend(toolchain(Tool::UvWorkspace, &prefix, root));
    }
    for dir in project_dirs(root) {
        for tool in markers(&dir) {
            let prefixes = match tool {
                Tool::Poetry => poetry(&dir, env),
                Tool::Pipenv => pipenv(&dir, env),
                Tool::Pdm => pdm(&dir),
                Tool::Hatch | Tool::UvWorkspace => Vec::new(),
            };
            for prefix in prefixes {
                // An in-project `.venv` is the workspace's already.
                if prefix.starts_with(&dir)
                    && super::ENV_FOLDERS.iter().any(|f| prefix == dir.join(f))
                {
                    continue;
                }
                out.extend(toolchain(tool, &prefix, &dir));
            }
        }
    }
    out
}

/// How long a tool may take to answer (an estimate: Poetry starts in about
/// a second, pipenv in less).
const ASK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// The program and arguments that ask `tool` for the project's
/// environment, and the program's name.
fn question(tool: Tool) -> Option<(&'static str, &'static [&'static str])> {
    match tool {
        Tool::Poetry => Some(("poetry", &["env", "info", "--path"])),
        Tool::Pipenv => Some(("pipenv", &["--venv"])),
        Tool::Hatch => Some(("hatch", &["env", "find", "default"])),
        Tool::Pdm | Tool::UvWorkspace => None,
    }
}

/// Runs `program args` in `dir` with stdin closed, without the
/// environment WEEP runs in; its standard output when it succeeded
/// within the timeout.
fn ask(program: &Path, args: &[&str], dir: &Path, vars: &[(String, String)]) -> Option<String> {
    use std::io::Read;
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .current_dir(dir)
        .env_remove("VIRTUAL_ENV")
        .env_remove("CONDA_PREFIX")
        .env_remove("PIPENV_ACTIVE")
        .env("PIPENV_VERBOSITY", "-1")
        .env("PIPENV_NOSPIN", "1")
        .env("NO_COLOR", "1")
        .envs(vars.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::no_window(&mut command);
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = (&mut stdout).take(64 * 1024).read_to_string(&mut text);
        text
    });
    let deadline = std::time::Instant::now() + ASK_TIMEOUT;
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
    status.success().then_some(text)
}

/// The last line of a tool's answer that is an environment's folder.
fn answered_folder(text: &str) -> Option<PathBuf> {
    text.lines()
        .rev()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(PathBuf::from)
        .find(|p| p.is_absolute() && p.is_dir())
}

/// What the tools say of the projects of the workspace at `root` (the
/// probe's part: starts them). Only for a project with the tool's marker,
/// and only a tool that is there.
pub fn asked(root: &Path, env: &Env) -> Vec<Toolchain> {
    let mut out = Vec::new();
    for dir in project_dirs(root) {
        for tool in markers(&dir) {
            let Some((name, args)) = question(tool) else {
                continue;
            };
            let Some(program) = crate::program(name, env.path.as_deref()) else {
                continue;
            };
            let Some(prefix) =
                ask(&program, args, &dir, &env.tool_vars).and_then(|t| answered_folder(&t))
            else {
                continue;
            };
            out.extend(toolchain(tool, &prefix, &dir));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hashes_are_the_tools() {
        // Computed with Python's `hashlib` and `base64.urlsafe_b64encode`,
        // and seen as the folders Poetry 2.4.1 and pipenv 2026.5.1 made.
        assert_eq!(
            hash8(
                "/tmp/claude-1000/s/495860136772/scratchpad/py-env/proj-poetry",
                32
            ),
            "vbMP3iau"
        );
        assert_eq!(
            hash8(
                "/tmp/claude-1000/s/495860136772/scratchpad/py-env/proj-pipenv/Pipfile",
                6
            ),
            "7-3Q5t6R"
        );
    }

    #[test]
    fn a_windows_path_is_spelled_as_python_spells_it() {
        assert_eq!(windows_plain(r"\\?\C:\Users\a\proj"), r"C:\Users\a\proj");
        assert_eq!(windows_plain(r"\\?\UNC\srv\share\p"), r"\\srv\share\p");
        assert_eq!(windows_plain(r"C:\p"), r"C:\p");
        if cfg!(windows) {
            // Poetry hashes `os.path.normcase(os.path.realpath(cwd))`.
            let dir = tempfile::tempdir().unwrap();
            let real = std::fs::canonicalize(dir.path()).unwrap();
            let all = spellings(&real);
            let plain = windows_plain(&real.display().to_string());
            assert!(all.contains(&plain), "{all:?}");
            assert!(all.contains(&plain.to_lowercase()), "{all:?}");
        }
    }

    #[test]
    fn a_marker_brings_its_tool() {
        let dir = tempfile::tempdir().unwrap();
        let d = dir.path();
        assert!(markers(d).is_empty());
        std::fs::write(d.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        assert!(markers(d).is_empty(), "a pyproject.toml alone is no tool's");
        std::fs::write(
            d.join("pyproject.toml"),
            "[tool.poetry.dependencies]\npython = \"^3.10\"\n[tool.hatch.envs.default]\n",
        )
        .unwrap();
        assert_eq!(markers(d), vec![Tool::Poetry, Tool::Hatch]);
        std::fs::write(d.join("Pipfile"), "").unwrap();
        std::fs::write(d.join("pyproject.toml"), "").unwrap();
        std::fs::write(d.join("poetry.lock"), "").unwrap();
        assert_eq!(markers(d), vec![Tool::Poetry, Tool::Pipenv]);
    }

    #[test]
    fn a_member_glob() {
        assert!(glob_matches("packages/*", Path::new("packages/a")));
        assert!(glob_matches("./packages/*/", Path::new("packages/a")));
        assert!(!glob_matches("packages/*", Path::new("packages/a/b")));
        assert!(glob_matches("lib-?", Path::new("lib-x")));
        assert!(!glob_matches("lib-?", Path::new("lib-xy")));
        assert_eq!(
            toml_strings(
                "[tool.uv.workspace]\nmembers = [\n  \"packages/*\",\n  'apps/web',\n]\n",
                "tool.uv.workspace",
                "members"
            ),
            ["packages/*", "apps/web"]
        );
        assert_eq!(
            toml_strings(
                "[tool.uv.workspace]\nmembers = [\"a\"]\nexclude = [\"b\"]\n",
                "tool.uv.workspace",
                "exclude"
            ),
            ["b"]
        );
    }

    #[test]
    fn an_answer_is_its_last_folder_line() {
        let dir = tempfile::tempdir().unwrap();
        let text = format!("Warning: something\n{}\n\n", dir.path().display());
        assert_eq!(answered_folder(&text), Some(dir.path().to_path_buf()));
        assert_eq!(answered_folder("No virtualenv has been created\n"), None);
    }
}
