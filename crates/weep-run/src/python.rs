//! Fleet's Python rows of `.fleet/run.json` (the Python pack, rung 2),
//! with Fleet 1.48's field names (its `documentation.yaml`):
//!
//! - `python`: `file` ("Path to a Python file or a directory containing a
//!   `__main__.py` file. Can be absolute or relative."), `module`
//!   ("Optional module name. When 'module' is specified, the run
//!   configuration will search `sys.path` for the named module and execute
//!   its contents as the `__main__` module instead of `file`.") and
//!   `arguments` ("Optional list of command line arguments passed to a
//!   Python script.").
//! - `python-tests`: `targets` ("Python module names, test classes, or test
//!   functions. Alternatively, paths can be supplied when setting
//!   'targetType' to `path`."), `targetType` (`module` or `path`),
//!   `testFramework` (`unittest` or `pytest`) and `arguments` ("Optional
//!   arguments to be passed to the test as-is.").
//!
//! Both share Fleet's common fields (`workingDir`, `environment`,
//! `environmentFile`, `dependsOn`), which `RunConfig::command` lays on.
//!
//! The program is the bare `python`: every process this crate starts goes
//! through the toolchain resolver (`weep_toolchain::resolve`), which makes
//! it the interpreter chosen for the workspace (its virtual environment's
//! `python`, that environment's folder first on `PATH`, `VIRTUAL_ENV` set).
//! Without a chosen one it is the `python` on `PATH`. Kept bare so that the
//! run tab's command line reads `python ...`.
//!
//! Fleet's data gives the names and these sentences, not every value's
//! form, so these are estimates (each said where it is decided):
//! `arguments` and `targets` are read as an array of strings or as one
//! string split as a shell splits it, as the web rows' lists are; a
//! relative `file` is the working directory's, as `python <file>` takes it
//! there; a `python-tests` row without `testFramework` runs pytest; one
//! without `targetType` takes its targets as paths when one of them looks
//! like a path, else as module names.

use crate::config::{Command, RunConfig};
use std::path::{Path, PathBuf};

/// The interpreter a row starts: the bare name the toolchain resolves.
pub const PROGRAM: &str = "python";

/// Whether rows of this run.json type are made into commands here.
pub fn is_row(kind: &str) -> bool {
    kind == "python" || kind == "python-tests"
}

/// The two test frameworks Fleet's `testFramework` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framework {
    Pytest,
    Unittest,
}

impl Framework {
    /// `testFramework`'s value, which is also the module `python -m` runs.
    pub fn name(self) -> &'static str {
        match self {
            Framework::Pytest => "pytest",
            Framework::Unittest => "unittest",
        }
    }

    pub fn from_name(name: &str) -> Option<Framework> {
        match name.trim().to_ascii_lowercase().as_str() {
            "pytest" | "py.test" => Some(Framework::Pytest),
            "unittest" => Some(Framework::Unittest),
            _ => None,
        }
    }
}

/// Fleet's `targetType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetType {
    /// Module names, test classes or test functions, dotted.
    Module,
    /// Files or folders (pytest's node ids too: `a/test_x.py::TestA::t`).
    Path,
}

impl TargetType {
    pub fn name(self) -> &'static str {
        match self {
            TargetType::Module => "module",
            TargetType::Path => "path",
        }
    }

    pub fn from_name(name: &str) -> Option<TargetType> {
        match name.trim().to_ascii_lowercase().as_str() {
            "module" => Some(TargetType::Module),
            "path" => Some(TargetType::Path),
            _ => None,
        }
    }
}

/// What a row of one of these types runs, in the folder [`row_dir`] gives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub program: String,
    pub args: Vec<String>,
}

fn text(row: &RunConfig, key: &str, x: &dyn Fn(&str) -> String) -> Option<String> {
    row.rest
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(|s| x(s.trim()))
        .filter(|s| !s.is_empty())
}

fn under(dir: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    }
}

/// The folder a row runs in: its `workingDir` (against the workspace's
/// `root` when relative), else the root.
pub fn row_dir(row: &RunConfig, root: &Path, x: &dyn Fn(&str) -> String) -> PathBuf {
    match row.working_dir.as_deref().filter(|d| !d.is_empty()) {
        Some(dir) => under(root, &x(dir)),
        None => root.to_path_buf(),
    }
}

/// The command of a `python` or `python-tests` row in workspace `root`;
/// `x` lays Fleet's variables into a string. The error says what is
/// missing or wrong.
pub fn row_line(row: &RunConfig, root: &Path, x: &dyn Fn(&str) -> String) -> Result<Line, String> {
    let dir = row_dir(row, root, x);
    match row.kind.as_str() {
        "python" => python_line(row, &dir, x),
        "python-tests" => tests_line(row, &dir, x),
        other => Err(format!(
            "WEEP cannot run '{other}' configurations ('{}')",
            row.name
        )),
    }
}

/// `python <file | -m module> <arguments>`. `module` wins over `file`, as
/// Fleet's sentence says. A folder runs as Python runs one: its
/// `__main__.py`, with the folder first on `sys.path` (`python dir`); a
/// folder without one is said here rather than by Python ("can't find
/// '__main__' module").
fn python_line(row: &RunConfig, dir: &Path, x: &dyn Fn(&str) -> String) -> Result<Line, String> {
    let arguments = crate::node::words(row, "arguments", x);
    let mut args = Vec::new();
    if let Some(module) = text(row, "module", x) {
        args.push("-m".to_string());
        args.push(module);
    } else if let Some(file) = text(row, "file", x) {
        let path = under(dir, &file);
        if path.is_dir() && !path.join("__main__.py").is_file() {
            return Err(format!(
                "'{}': {} is a folder without a __main__.py, which Python could run",
                row.name,
                path.display()
            ));
        }
        args.push(file);
    } else {
        return Err(format!(
            "'{}' names neither a file nor a module to run",
            row.name
        ));
    }
    args.extend(arguments);
    Ok(Line {
        program: PROGRAM.to_string(),
        args,
    })
}

/// Whether a target is written as a path: a folder separator, a `.py`
/// file, a pytest node id's `::`, or `.` alone.
pub fn looks_like_path(target: &str) -> bool {
    target.contains('/')
        || target.contains('\\')
        || target.contains("::")
        || target.ends_with(".py")
        || target == "."
}

/// A dotted target (`pkg.tests.test_x.TestA.test_m`) as pytest's node id
/// (`pkg/tests/test_x.py::TestA::test_m`), by the longest leading part that
/// is a module file in `dir` (or, whole, a package folder there); `None`
/// when no part of it is (an installed package's, which only `--pyargs`
/// finds).
pub fn module_to_node_id(target: &str, dir: &Path) -> Option<String> {
    let parts: Vec<&str> = target.split('.').collect();
    if parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    for k in (1..=parts.len()).rev() {
        let folder = parts[..k].join("/");
        let file = format!("{folder}.py");
        if dir.join(&file).is_file() {
            let mut id = file;
            for part in &parts[k..] {
                id.push_str("::");
                id.push_str(part);
            }
            return Some(id);
        }
        if k == parts.len() && dir.join(&folder).join("__init__.py").is_file() {
            return Some(folder);
        }
    }
    None
}

/// A path target as unittest's dotted name: a `.py` file's path (and a
/// node id's `::` parts after it) relative to the folder unittest runs in,
/// `a/b/test_x.py::TestA::test_m` -> `a.b.test_x.TestA.test_m`; `None` for
/// anything else (a folder, an absolute path).
pub fn path_to_module(target: &str) -> Option<String> {
    let mut pieces = target.split("::");
    let file = pieces.next()?.replace('\\', "/");
    let file = file.strip_prefix("./").unwrap_or(&file);
    // A rooted `/abs/t.py` is no module either: on Windows it is not
    // absolute (no drive) but names no file under the run's folder.
    if Path::new(file).is_absolute() || file.starts_with('/') || file.starts_with("..") {
        return None;
    }
    let module = file.strip_suffix(".py")?;
    let mut name = module.split('/').collect::<Vec<_>>().join(".");
    for piece in pieces {
        name.push('.');
        name.push_str(piece);
    }
    Some(name)
}

/// The arguments of a `python-tests` row: `-m pytest` or `-m unittest`,
/// the targets in the framework's form, then `arguments` as they are.
///
/// - pytest with paths takes them as written (files, folders, node ids);
///   with module names, each is turned into the node id of the module file
///   it names in the row's folder ([`module_to_node_id`]), and the rest are
///   passed with `--pyargs`, which takes module names only (not a class or
///   a function in one).
/// - unittest with module names takes them as written; with paths, a file
///   becomes its dotted name ([`path_to_module`]; Python's own `python -m
///   unittest tests/test_x.py` does the same for a file alone), and a lone
///   folder becomes `discover -s <folder> -t .`, unittest's discovery in it.
fn tests_line(row: &RunConfig, dir: &Path, x: &dyn Fn(&str) -> String) -> Result<Line, String> {
    let framework = match text(row, "testFramework", x) {
        Some(name) => Framework::from_name(&name).ok_or_else(|| {
            format!(
                "'{}': '{name}' is no test framework WEEP runs (pytest, unittest)",
                row.name
            )
        })?,
        // Fleet's default is not known. pytest runs unittest's test cases
        // too, and where it is not installed Python says so in words; a
        // pytest-style file run by unittest would pass silently with none.
        None => Framework::Pytest,
    };
    let targets = crate::node::words(row, "targets", x);
    let target_type = match text(row, "targetType", x) {
        Some(name) => TargetType::from_name(&name)
            .ok_or_else(|| format!("'{}': '{name}' is no targetType (module, path)", row.name))?,
        None if targets.iter().any(|t| looks_like_path(t)) => TargetType::Path,
        None => TargetType::Module,
    };
    let mut args = vec!["-m".to_string(), framework.name().to_string()];
    match (framework, target_type) {
        (Framework::Pytest, TargetType::Path) => args.extend(targets),
        (Framework::Pytest, TargetType::Module) => {
            let mut ids = Vec::new();
            let mut dotted = Vec::new();
            for target in targets {
                match module_to_node_id(&target, dir) {
                    Some(id) => ids.push(id),
                    None => dotted.push(target),
                }
            }
            if !dotted.is_empty() {
                args.push("--pyargs".into());
            }
            args.extend(ids);
            args.extend(dotted);
        }
        (Framework::Unittest, TargetType::Module) => args.extend(targets),
        (Framework::Unittest, TargetType::Path) => match targets.as_slice() {
            [one] if !one.ends_with(".py") && !one.contains("::") && under(dir, one).is_dir() => {
                args.extend(["discover".into(), "-s".into(), one.clone()]);
                args.extend(["-t".into(), ".".into()]);
            }
            _ => {
                for target in &targets {
                    let name = path_to_module(target).ok_or_else(|| {
                        format!(
                            "'{}': unittest cannot take '{target}' (a .py file below {}, or one \
                             folder alone)",
                            row.name,
                            dir.display()
                        )
                    })?;
                    args.push(name);
                }
            }
        },
    }
    args.extend(crate::node::words(row, "arguments", x));
    Ok(Line {
        program: PROGRAM.to_string(),
        args,
    })
}

/// The name of the variable Python adds folders to `sys.path` from.
pub const PYTHONPATH: &str = "PYTHONPATH";

/// `command`'s `PYTHONPATH` with `dirs` before what it had: its own value
/// (the row's `environment`), else the one WEEP inherited. Fleet's
/// `python.extraPaths` ("Paths will also be added to the PYTHONPATH
/// environment variable for run configurations") is the app's to pass
/// here; the test runner's own folder goes the same way.
pub fn add_python_path(command: &mut Command, dirs: &[PathBuf]) {
    if dirs.is_empty() {
        return;
    }
    let own = command
        .env
        .iter()
        .rev()
        .find(|(k, _)| k == PYTHONPATH)
        .map(|(_, v)| std::ffi::OsString::from(v));
    let had = own.or_else(|| std::env::var_os(PYTHONPATH));
    let value = python_path(dirs, had.as_deref());
    command.env.retain(|(k, _)| k != PYTHONPATH);
    command.env.push((PYTHONPATH.to_string(), value));
}

/// `dirs`, then the folders of `had`, as one `PYTHONPATH` value.
pub fn python_path(dirs: &[PathBuf], had: Option<&std::ffi::OsStr>) -> String {
    let mut all: Vec<PathBuf> = dirs.to_vec();
    if let Some(had) = had.filter(|h| !h.is_empty()) {
        all.extend(std::env::split_paths(had));
    }
    match std::env::join_paths(&all) {
        Ok(joined) => joined.to_string_lossy().into_owned(),
        // A folder with the separator in its name: joined as it is.
        Err(_) => {
            let separator = if cfg!(windows) { ";" } else { ":" };
            all.iter()
                .map(|d| d.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(separator)
        }
    }
}

/// A `python` row in memory: what a main guard's run icon starts, and the
/// row that debugs one test (`module` `pytest` or `unittest` with the test
/// as its argument).
pub fn python_row(
    name: &str,
    file: Option<&str>,
    module: Option<&str>,
    arguments: &[String],
    dir: &Path,
) -> RunConfig {
    let mut rest = serde_json::Map::new();
    if let Some(file) = file {
        rest.insert("file".into(), file.into());
    }
    if let Some(module) = module {
        rest.insert("module".into(), module.into());
    }
    if !arguments.is_empty() {
        rest.insert("arguments".into(), serde_json::json!(arguments));
    }
    generated("python", name, dir, rest)
}

/// A `python-tests` row in memory: what a test's run icon starts.
pub fn tests_row(
    name: &str,
    framework: Framework,
    target_type: TargetType,
    targets: &[String],
    dir: &Path,
) -> RunConfig {
    let mut rest = serde_json::Map::new();
    rest.insert("targets".into(), serde_json::json!(targets));
    rest.insert("targetType".into(), target_type.name().into());
    rest.insert("testFramework".into(), framework.name().into());
    generated("python-tests", name, dir, rest)
}

fn generated(
    kind: &str,
    name: &str,
    dir: &Path,
    rest: serde_json::Map<String, serde_json::Value>,
) -> RunConfig {
    RunConfig {
        name: name.to_string(),
        kind: kind.to_string(),
        program: None,
        args: Vec::new(),
        cargo_args: Vec::new(),
        working_dir: Some(dir.to_string_lossy().into_owned()),
        environment: Default::default(),
        environment_file: None,
        depends_on: Vec::new(),
        allow_parallel_run: false,
        rest,
        line: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(json: serde_json::Value) -> RunConfig {
        serde_json::from_value(json).unwrap()
    }

    fn command(json: serde_json::Value, root: &Path) -> Result<Command, String> {
        row(json).command_with_home(root, None, Some(Path::new("/home/u")))
    }

    #[test]
    fn a_python_row_runs_its_file_or_its_module_with_its_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(root.join("app/__main__.py"), "").unwrap();
        std::fs::create_dir_all(root.join("empty")).unwrap();
        let r = root.display().to_string();
        // A table: the row's fields, then the program's arguments.
        let cases: [(serde_json::Value, &[&str]); 6] = [
            (
                serde_json::json!({"file": "main.py", "arguments": ["a", "b c"]}),
                &["main.py", "a", "b c"],
            ),
            (
                serde_json::json!({"file": "$PROJECT_DIR$/main.py", "arguments": "x 'y z'"}),
                &[&format!("{r}/main.py"), "x", "y z"],
            ),
            // A module wins over a file.
            (
                serde_json::json!({"file": "main.py", "module": "http.server", "arguments": ["8000"]}),
                &["-m", "http.server", "8000"],
            ),
            (serde_json::json!({"module": "pkg"}), &["-m", "pkg"]),
            // A folder with a `__main__.py` runs as Python runs it.
            (serde_json::json!({"file": "app"}), &["app"]),
            (serde_json::json!({"file": "  main.py  "}), &["main.py"]),
        ];
        for (fields, want) in cases {
            let mut json = fields.clone();
            json["type"] = "python".into();
            json["name"] = "run".into();
            let c = command(json, root).unwrap();
            assert_eq!(c.program, "python");
            assert_eq!(c.args, want, "{fields}");
            assert_eq!(c.cwd, root);
        }
        let c = command(
            serde_json::json!({"type": "python", "name": "w", "file": "m.py", "workingDir": "app"}),
            root,
        )
        .unwrap();
        assert_eq!(c.cwd, root.join("app"));
        assert_eq!(c.display, "python m.py");
        // Errors in words.
        let error = command(serde_json::json!({"type": "python", "name": "none"}), root);
        assert_eq!(
            error.unwrap_err(),
            "'none' names neither a file nor a module to run"
        );
        let error = command(
            serde_json::json!({"type": "python", "name": "e", "file": "empty"}),
            root,
        )
        .unwrap_err();
        assert!(error.contains("folder without a __main__.py"), "{error}");
    }

    #[test]
    fn a_tests_row_runs_pytest_or_unittest_on_its_targets() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("pkg/tests")).unwrap();
        std::fs::write(root.join("pkg/__init__.py"), "").unwrap();
        std::fs::write(root.join("pkg/tests/test_x.py"), "").unwrap();
        let cases: [(serde_json::Value, &[&str]); 11] = [
            // No framework: pytest; no targets: pytest's own discovery.
            (serde_json::json!({}), &["-m", "pytest"]),
            (
                serde_json::json!({"testFramework": "pytest", "targetType": "path",
                    "targets": ["pkg/tests/test_x.py::TestA::test_m"], "arguments": ["-x"]}),
                &["-m", "pytest", "pkg/tests/test_x.py::TestA::test_m", "-x"],
            ),
            // Dotted names: a module file's become node ids, the rest go
            // to `--pyargs`.
            (
                serde_json::json!({"testFramework": "pytest", "targetType": "module",
                    "targets": ["pkg.tests.test_x.TestA.test_m", "pkg", "other.mod"]}),
                &[
                    "-m",
                    "pytest",
                    "--pyargs",
                    "pkg/tests/test_x.py::TestA::test_m",
                    "pkg",
                    "other.mod",
                ],
            ),
            (
                serde_json::json!({"testFramework": "pytest", "targetType": "module",
                    "targets": "pkg.tests.test_x"}),
                &["-m", "pytest", "pkg/tests/test_x.py"],
            ),
            // No targetType: paths when one looks like a path.
            (
                serde_json::json!({"targets": ["tests/"]}),
                &["-m", "pytest", "tests/"],
            ),
            (
                serde_json::json!({"targets": ["pkg.tests"]}),
                &["-m", "pytest", "--pyargs", "pkg.tests"],
            ),
            (
                serde_json::json!({"testFramework": "unittest", "targetType": "module",
                    "targets": ["pkg.tests.test_x.TestA"], "arguments": "-v"}),
                &["-m", "unittest", "pkg.tests.test_x.TestA", "-v"],
            ),
            (
                serde_json::json!({"testFramework": "unittest", "targetType": "path",
                    "targets": ["pkg/tests/test_x.py", "./a/b.py::T::t"]}),
                &["-m", "unittest", "pkg.tests.test_x", "a.b.T.t"],
            ),
            // A lone folder: unittest's discovery in it.
            (
                serde_json::json!({"testFramework": "unittest", "targetType": "path",
                    "targets": ["pkg/tests"]}),
                &["-m", "unittest", "discover", "-s", "pkg/tests", "-t", "."],
            ),
            (
                serde_json::json!({"testFramework": "Unittest"}),
                &["-m", "unittest"],
            ),
            (
                serde_json::json!({"testFramework": "py.test", "targets": ["$PROJECT_DIR$/t.py"]}),
                &["-m", "pytest", &format!("{}/t.py", root.display())],
            ),
        ];
        for (fields, want) in cases {
            let mut json = fields.clone();
            json["type"] = "python-tests".into();
            json["name"] = "tests".into();
            let c = command(json, root).unwrap();
            assert_eq!(c.program, "python");
            assert_eq!(c.args, want, "{fields}");
        }
        for (fields, said) in [
            (
                serde_json::json!({"testFramework": "nose"}),
                "'nose' is no test framework WEEP runs",
            ),
            (
                serde_json::json!({"targetType": "glob"}),
                "'glob' is no targetType",
            ),
            (
                serde_json::json!({"testFramework": "unittest", "targetType": "path",
                    "targets": ["pkg/tests", "pkg/tests/test_x.py"]}),
                "unittest cannot take 'pkg/tests'",
            ),
        ] {
            let mut json = fields.clone();
            json["type"] = "python-tests".into();
            json["name"] = "t".into();
            let error = command(json, root).unwrap_err();
            assert!(error.contains(said), "{error}");
        }
    }

    #[test]
    fn targets_change_form_between_dotted_names_and_paths() {
        assert!(looks_like_path("tests/test_x.py"));
        assert!(looks_like_path("test_x.py"));
        assert!(looks_like_path("a::b"));
        assert!(looks_like_path("."));
        assert!(!looks_like_path("pkg.tests.test_x"));
        assert_eq!(
            path_to_module("pkg/tests/test_x.py").as_deref(),
            Some("pkg.tests.test_x")
        );
        assert_eq!(
            path_to_module("pkg\\t.py::A::b[1]").as_deref(),
            Some("pkg.t.A.b[1]")
        );
        assert_eq!(path_to_module("pkg/tests"), None);
        assert_eq!(path_to_module("/abs/t.py"), None);
        assert_eq!(path_to_module("../t.py"), None);
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("a/b/c.py"), "").unwrap();
        std::fs::write(dir.path().join("a/__init__.py"), "").unwrap();
        let id = |t: &str| module_to_node_id(t, dir.path());
        assert_eq!(id("a.b.c").as_deref(), Some("a/b/c.py"));
        assert_eq!(id("a.b.c.T.m").as_deref(), Some("a/b/c.py::T::m"));
        assert_eq!(id("a").as_deref(), Some("a"));
        assert_eq!(id("a.x"), None);
        assert_eq!(id("a..b"), None);
    }

    #[test]
    fn extra_folders_go_before_the_pythonpath_a_command_had() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let mut c = Command {
            program: "python".into(),
            args: Vec::new(),
            cwd: PathBuf::from("/w"),
            env: vec![("PYTHONPATH".into(), format!("/own{sep}/more"))],
            display: String::new(),
        };
        add_python_path(&mut c, &[PathBuf::from("/x"), PathBuf::from("/y")]);
        assert_eq!(
            c.env,
            [(
                "PYTHONPATH".to_string(),
                format!("/x{sep}/y{sep}/own{sep}/more")
            )]
        );
        assert_eq!(python_path(&[PathBuf::from("/x")], None), "/x");
        assert_eq!(
            python_path(&[PathBuf::from("/x")], Some(std::ffi::OsStr::new(""))),
            "/x"
        );
        let before = c.clone();
        add_python_path(&mut c, &[]);
        assert_eq!(c, before);
    }

    #[test]
    fn rows_in_memory_resolve_as_written_ones() {
        let dir = Path::new("/w/proj");
        let main = python_row("main.py", Some("app/main.py"), None, &[], dir);
        let c = main.command(Path::new("/w"), None).unwrap();
        assert_eq!(
            (c.args.as_slice(), c.cwd.as_path()),
            (&["app/main.py".to_string()][..], dir)
        );
        let test = tests_row(
            "test_m",
            Framework::Unittest,
            TargetType::Module,
            &["pkg.test_x.TestA.test_m".into()],
            dir,
        );
        let c = test.command(Path::new("/w"), None).unwrap();
        assert_eq!(c.args, ["-m", "unittest", "pkg.test_x.TestA.test_m"]);
        let debug = python_row("t", None, Some("pytest"), &["a.py::t".into()], dir);
        let c = debug.command(Path::new("/w"), None).unwrap();
        assert_eq!(c.args, ["-m", "pytest", "a.py::t"]);
    }
}
