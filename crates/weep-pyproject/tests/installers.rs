//! The lines the tree's rows run for Poetry, PDM and Hatch, against the
//! real tools (2026-12-22): the project read, a row's `run.json` row taken
//! as the app takes it, its program run in its folder. Each test skips
//! (saying why) without its tool on `PATH`
//! (`nix-shell -p poetry pdm hatch`). The fixtures have no dependency to
//! fetch, the installs are Poetry's and PDM's `--dry-run` and Hatch's
//! environments `skip-install`, and every run gets a scratch home and
//! caches: nothing reaches the network or the user's folders.

use serde_json::Value;
use std::path::{Path, PathBuf};
use weep_cargo::build::Project;
use weep_pyproject::project::PyProject;

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn on_path(name: &str) -> Option<PathBuf> {
    // With Windows' `.exe`.
    weep_toolchain::find_on(name, std::env::var_os("PATH").as_deref())
}

/// A scratch project folder, real (macOS' temporary folder is a link) and
/// without the `\\?\` of Windows' canonical form, which a workspace's
/// folder never has.
fn project_dir(dir: &tempfile::TempDir) -> PathBuf {
    let root = dir.path().canonicalize().unwrap();
    match root.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => root,
    }
}

/// Runs a launch's `command` row (`program`, `args`, `workingDir`) with
/// `more` arguments after its own, in a scratch home; its output and
/// whether it succeeded.
fn run(row: &Value, more: &[&str], home: &Path) -> (bool, String) {
    assert_eq!(row["type"], "command", "{row}");
    let program = row["program"].as_str().unwrap();
    let args: Vec<&str> = row["args"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .chain(more.iter().copied())
        .collect();
    let out = std::process::Command::new(program)
        .args(&args)
        .current_dir(row["workingDir"].as_str().unwrap())
        .env("HOME", home)
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("POETRY_VIRTUALENVS_IN_PROJECT", "true")
        .env("PDM_CHECK_UPDATE", "false")
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    (out.status.success(), text)
}

#[test]
fn poetrys_install_line_is_poetrys() {
    if on_path("poetry").is_none() {
        eprintln!("skipped: no poetry on PATH (nix-shell -p poetry)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = project_dir(&dir);
    write(
        &root,
        "pyproject.toml",
        r#"[tool.poetry]
name = "pcalc"
version = "0.2.0"
description = ""
authors = []
packages = [{ include = "pcalc", from = "src" }]

[tool.poetry.dependencies]
python = ">=3.9"

[tool.poetry.extras]
pretty = []

[tool.poetry.group.dev.dependencies]

[tool.poetry.group.docs]
optional = true

[tool.poetry.group.docs.dependencies]

[build-system]
requires = ["poetry-core"]
build-backend = "poetry.core.masonry.api"
"#,
    );
    write(&root, "src/pcalc/__init__.py", "");
    let home = root.join(".home");
    let project = PyProject::read(&root).unwrap();
    let mut choices = Value::Null;
    project.toggle(&mut choices, "group:.\tdocs").unwrap();
    project.toggle(&mut choices, "group:.\tdev").unwrap();
    project.toggle(&mut choices, "extra:.\tpretty").unwrap();
    let launch = project.launch(&choices, "install:.", "run").unwrap();
    assert_eq!(
        launch.row["args"],
        serde_json::json!(["install", "--with=docs", "--without=dev", "-E", "pretty"])
    );
    let (ok, out) = run(&launch.row, &["--dry-run"], &home);
    assert!(ok, "{out}");
    // Poetry checks the groups' names: the line names Poetry's own.
    let mut wrong = launch.row.clone();
    wrong["args"] = serde_json::json!(["install", "--with=nope"]);
    let (ok, out) = run(&wrong, &["--dry-run"], &home);
    assert!(!ok && out.contains("nope"), "{out}");
}

#[test]
fn pdms_install_and_scripts_are_pdms() {
    if on_path("pdm").is_none() {
        eprintln!("skipped: no pdm on PATH (nix-shell -p pdm)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = project_dir(&dir);
    write(
        &root,
        "pyproject.toml",
        r#"[project]
name = "dcalc"
version = "1.0"
requires-python = ">=3.9"
dependencies = []

[project.optional-dependencies]
cli = []

[tool.pdm.dev-dependencies]
test = []
lint = []

[tool.pdm.scripts]
start = 'python -c "print(42)"'
"#,
    );
    write(&root, "src/dcalc/__init__.py", "");
    let home = root.join(".home");
    let project = PyProject::read(&root).unwrap();
    let mut choices = Value::Null;
    project.toggle(&mut choices, "group:.\tlint").unwrap();
    project.toggle(&mut choices, "extra:.\tcli").unwrap();
    let launch = project.launch(&choices, "install:.", "run").unwrap();
    assert_eq!(
        launch.row["args"],
        serde_json::json!(["install", "-G", "cli", "--without=lint"])
    );
    let (ok, out) = run(&launch.row, &["--dry-run"], &home);
    assert!(ok, "{out}");
    let start = project.launch(&choices, "task:.\tstart", "run").unwrap();
    let (ok, out) = run(&start.row, &[], &home);
    assert!(ok && out.contains("42"), "{out}");
}

#[test]
fn hatchs_environments_and_scripts_are_hatchs() {
    if on_path("hatch").is_none() {
        eprintln!("skipped: no hatch on PATH (nix-shell -p hatch)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = project_dir(&dir);
    write(
        &root,
        "pyproject.toml",
        r#"[project]
name = "hcalc"
version = "2.0"

[tool.hatch.envs.default]
skip-install = true
scripts = { hello = 'python -c "print(7)"' }

[tool.hatch.envs.lint]
skip-install = true
[tool.hatch.envs.lint.scripts]
check = 'python -c "print(8)"'
"#,
    );
    let home = root.join(".home");
    let project = PyProject::read(&root).unwrap();
    for node in ["install:.", "env:.\tlint"] {
        let launch = project.launch(&Value::Null, node, "run").unwrap();
        let (ok, out) = run(&launch.row, &[], &home);
        assert!(ok && out.contains("Creating environment"), "{node}: {out}");
    }
    for (node, said) in [
        ("hatch:.\tdefault:hello", "7"),
        ("hatch:.\tlint:check", "8"),
    ] {
        let launch = project.launch(&Value::Null, node, "run").unwrap();
        let (ok, out) = run(&launch.row, &[], &home);
        assert!(ok && out.contains(said), "{node}: {out}");
    }
}

/// 2026-12-24: a Hatch matrix's environments, by the names Hatch gives
/// them: the tree's against `hatch env show --json` (Hatch's own internal
/// `hatch-*` environments aside), `python` first whatever its place, a
/// `pypy` value, two matrices of one environment, `matrix-name-format`, a
/// matrix of `default`. One of them created and its script run by its row.
#[test]
fn a_hatch_matrix_is_its_environments_by_hatchs_names() {
    if on_path("hatch").is_none() {
        eprintln!("skipped: no hatch on PATH (nix-shell -p hatch)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = project_dir(&dir);
    write(
        &root,
        "pyproject.toml",
        r#"[project]
name = "hmatrix"
version = "1.0"

[tool.hatch.envs.default]
skip-install = true

[[tool.hatch.envs.default.matrix]]
python = ["3.12", "3.13"]

[tool.hatch.envs.test]
skip-install = true
[tool.hatch.envs.test.scripts]
say = 'python -c "print(9)"'

[[tool.hatch.envs.test.matrix]]
django = ["4.2", "5.0"]
python = ["3.12", "3.13", "pypy3.10"]

[[tool.hatch.envs.test.matrix]]
python = ["3.13"]
zeta = ["z"]
alpha = ["foo", "bar"]

[tool.hatch.envs.fmt]
skip-install = true
matrix-name-format = "{variable}_{value}"
[[tool.hatch.envs.fmt.matrix]]
version = ["1", "2"]
py = ["313"]

[tool.hatch.envs.plain]
skip-install = true
"#,
    );
    let home = root.join(".home");
    let out = std::process::Command::new("hatch")
        .args(["env", "show", "--json"])
        .current_dir(&root)
        .env("HOME", &home)
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .env("NO_COLOR", "1")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let shown: serde_json::Map<String, Value> = serde_json::from_slice(&out.stdout).unwrap();
    let hatchs: Vec<&str> = shown
        .keys()
        .map(String::as_str)
        .filter(|name| !name.starts_with("hatch-"))
        .collect();
    let project = PyProject::read(&root).unwrap();
    let tree = project.tree(&Value::Null);
    let ours: Vec<String> = tree[0]
        .children
        .iter()
        .filter_map(|n| n.id.strip_prefix("env:.\t").map(str::to_string))
        .collect();
    assert_eq!(ours, hatchs);
    assert!(ours.contains(&"test.py3.13-z-bar".to_string()), "{ours:?}");
    // The interpreter WEEP's test runs under is some Python 3: the
    // environment of the matrix that asks for it is found among Hatch's by
    // asking Hatch, and made and run through the tree's rows.
    let version = std::process::Command::new("python3")
        .args(["-c", "import sys; print('%d.%d' % sys.version_info[:2])"])
        .output()
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let env = format!("test.py{version}-4.2");
    if !ours.contains(&env) {
        eprintln!("the rows were not run: python3 is {version:?}, not of the matrix");
        return;
    }
    let launch = project
        .launch(&Value::Null, &format!("env:.\t{env}"), "run")
        .unwrap();
    let (ok, out) = run(&launch.row, &[], &home);
    assert!(ok && out.contains("Creating environment"), "{out}");
    let launch = project
        .launch(&Value::Null, &format!("hatch:.\t{env}:say"), "run")
        .unwrap();
    let (ok, out) = run(&launch.row, &[], &home);
    assert!(ok && out.contains('9'), "{out}");
}
