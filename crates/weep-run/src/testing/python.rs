//! The Python pack's test runner (rung 3): pytest and unittest behind the
//! seam ([`mod@super::runner`]) as one [`Runner`], `python-tests`, the name the
//! language table gives Fleet's `python-tests` type.
//!
//! - **The commands.** A run of `python -m pytest`, `pytest`, `py.test` or
//!   `python -m unittest` ([`invocation`]), whatever row made it: Fleet's
//!   `python-tests` and `python` rows (`crate::python`), a `command` row
//!   that starts one. A run that waits for input (`--pdb`), never ends
//!   (`--looponfail`) or runs no tests (`--collect-only`, `--help`) goes to
//!   a run tab.
//! - **WEEP's reporters** (`python/*.py`), WEEP's own, compiled in and
//!   written into the `test-reporters` folder of WEEP's cache at the first
//!   run, beside the web pack's ([`install_reporters`]): a pytest plugin
//!   (`weep_pytest`, passed as `-p weep_pytest`) and a unittest runner
//!   (`weep_unittest`, started as `python -m weep_unittest` in place of
//!   `python -m unittest`, with unittest's own arguments and loader), with
//!   what both share (`weep_protocol`). The folder goes first on the run's
//!   `PYTHONPATH`, before the user's own ([`crate::python::add_python_path`]),
//!   so nothing is written into the user's project. Both speak the web
//!   pack's protocol (`##weep-test:` and a line of JSON on standard
//!   output), and its reader is this runner's too
//!   ([`super::web::protocol::ProtocolReader`]): one reader for six
//!   runners. pytest's cache (`.pytest_cache`) is left on, as the user's
//!   own run would have it: `-p no:cacheprovider` would take `--lf` from a
//!   row that asks for it.
//! - **The fallback** ([`fallback`]), when no reporter could be written or
//!   it said nothing (an old pytest, Python started with `-I` or `-E`,
//!   which ignore `PYTHONPATH`): the same run with the framework's own
//!   verbose text, pytest's `-v -rA` and unittest's `-v`.
//! - **The gutter** ([`Runner::claims_source`], [`Runner::from_source`]):
//!   the tests a Python file's syntax tree shows (`weep-syntax`'s
//!   `testcalls`) and its main guard as in-memory rows: pytest's node ids,
//!   unittest's dotted names.
//!
//! Coverage is not here: it goes through a build tool's
//! (`weep_cargo::build::BuildTool::coverage`), and Python has none.

pub mod fallback;

use super::failure::Comparison;
use super::runner::{
    Dialect, Func, Plan, Prepared, Reader, Runner, SourceFile, SourceTest, TestId, TestPath,
};
use super::tree::TestTree;
use super::web::protocol::{ProtocolReader, FILE_ROW};
use super::web::SEPARATOR;
use crate::config::{Command, RunConfig};
use crate::python::{add_python_path, python_row, tests_row, Framework, TargetType};
use std::borrow::Cow;
use std::path::{Path, PathBuf};

/// The runner's name in the language table.
pub const ID: &str = "python-tests";

/// The reporters, by file name: compiled in, written out by
/// [`install_reporters`].
pub const REPORTERS: [(&str, &str); 3] = [
    ("weep_protocol.py", include_str!("python/weep_protocol.py")),
    ("weep_pytest.py", include_str!("python/weep_pytest.py")),
    ("weep_unittest.py", include_str!("python/weep_unittest.py")),
];

/// The plugin's module, for pytest's `-p`.
pub const PYTEST_PLUGIN: &str = "weep_pytest";
/// The runner's module, for `python -m`.
pub const UNITTEST_RUNNER: &str = "weep_unittest";

/// Writes the reporters into `cache`'s `test-reporters` folder and gives
/// that folder (`super::web::install_files`: a file already right is left
/// alone).
pub fn install_reporters(cache: &Path) -> Result<PathBuf, String> {
    super::web::install_files(cache, &REPORTERS)
}

/// What the machine offers this runner's runs ([`Runner::setup`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Setup {
    /// The folder the reporters were written to; `None` when they could
    /// not be: the runs then read the framework's own text.
    pub reporters: Option<PathBuf>,
}

fn setup(cache: Option<&Path>) -> Setup {
    Setup {
        reporters: cache.and_then(|dir| install_reporters(dir).ok()),
    }
}

/// A program's own name: no folder, no `.exe`, lower case.
fn program_name(program: &str) -> String {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = name.strip_suffix(".exe").unwrap_or(name);
    name.to_ascii_lowercase()
}

/// Whether `program` is a Python interpreter: `python`, `python3`,
/// `python3.13`, `pythonw`, PyPy's, the Windows launcher `py`.
pub fn is_python(program: &str) -> bool {
    let name = program_name(program);
    let versioned = |rest: &str| {
        rest.chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == 'w')
    };
    name == "py"
        || name
            .strip_prefix("python")
            .or_else(|| name.strip_prefix("pypy"))
            .is_some_and(versioned)
}

/// How a command starts a test framework.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Invocation {
    pub framework: Framework,
    /// The argument that names the framework's module (`pytest` after
    /// `-m`, or `-mpytest` whole); `None` where the program is pytest's
    /// own.
    pub module_at: Option<usize>,
    /// The first of the framework's own arguments.
    pub args_at: usize,
}

/// Python's options that take the next argument as their value.
const PYTHON_VALUES: [&str; 3] = ["-W", "-X", "--check-hash-based-pycs"];

/// The framework `command` starts, and where, read from its program and
/// its arguments: `python [options] -m pytest|unittest ...`, `pytest ...`,
/// `py.test ...`.
pub fn invocation(command: &Command) -> Option<Invocation> {
    let name = program_name(&command.program);
    if name == "pytest" || name == "py.test" {
        return Some(Invocation {
            framework: Framework::Pytest,
            module_at: None,
            args_at: 0,
        });
    }
    if !is_python(&command.program) {
        return None;
    }
    let args = &command.args;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let (module, module_at, args_at) = if arg == "-m" {
            (args.get(i + 1)?.as_str(), i + 1, i + 2)
        } else if let Some(module) = arg.strip_prefix("-m").filter(|_| !arg.starts_with("--")) {
            (module, i, i + 1)
        } else if PYTHON_VALUES.contains(&arg) {
            i += 2;
            continue;
        } else if arg.starts_with('-') && arg != "-" && !arg.starts_with("-c") {
            i += 1;
            continue;
        } else {
            // A script, a command (`-c`) or the standard input.
            return None;
        };
        let framework = match module {
            "pytest" | "py.test" => Framework::Pytest,
            "unittest" => Framework::Unittest,
            _ => return None,
        };
        return Some(Invocation {
            framework,
            module_at: Some(module_at),
            args_at,
        });
    }
    None
}

/// Arguments that make a run something the Tests tool does not follow:
/// one that runs no tests, waits for input or never ends.
fn not_followed(framework: Framework) -> &'static [&'static str] {
    match framework {
        Framework::Pytest => &[
            "--collect-only",
            "--co",
            "-h",
            "--help",
            "--version",
            "-V",
            "--fixtures",
            "--funcargs",
            "--fixtures-per-test",
            "--markers",
            "--setup-plan",
            "--pdb",
            "--trace",
            "-f",
            "--looponfail",
        ],
        Framework::Unittest => &["-h", "--help"],
    }
}

/// [`Runner::is_test`]: a run of pytest or unittest the tool follows.
pub fn is_test(command: &Command) -> bool {
    let Some(at) = invocation(command) else {
        return false;
    };
    let stays = not_followed(at.framework);
    !command.args[at.args_at.min(command.args.len())..]
        .iter()
        .any(|a| stays.contains(&a.as_str()))
}

/// pytest's options that take the next argument as their value (written
/// apart, `-k expr`), for telling a target from an option's value.
const PYTEST_VALUES: &[&str] = &[
    "-k",
    "-m",
    "-c",
    "-p",
    "-o",
    "-W",
    "-r",
    "-n",
    "--rootdir",
    "--confcutdir",
    "--basetemp",
    "--tb",
    "--maxfail",
    "--durations",
    "--durations-min",
    "--ignore",
    "--ignore-glob",
    "--deselect",
    "--log-level",
    "--log-file",
    "--log-file-level",
    "--log-format",
    "--log-date-format",
    "--log-cli-level",
    "--log-cli-format",
    "--log-cli-date-format",
    "--junitxml",
    "--junit-xml",
    "--junit-prefix",
    "--cov",
    "--cov-report",
    "--cov-config",
    "--cov-fail-under",
    "--cov-context",
    "--import-mode",
    "--capture",
    "--override-ini",
    "--config-file",
    "--color",
    "--code-highlight",
    "--doctest-glob",
    "--doctest-report",
    "--report-log",
    "--dist",
    "--numprocesses",
    "--maxprocesses",
    "--timeout",
    "--reruns",
    "--reruns-delay",
    "--verbosity",
    "--assert",
    "--show-capture",
    "--strict-markers-file",
    "--rsyncdir",
    "--tx",
];

/// pytest's arguments without its targets (the arguments that are no
/// option and no option's value).
pub fn without_targets(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut value = false;
    for arg in args {
        if std::mem::take(&mut value) {
            out.push(arg.clone());
            continue;
        }
        if arg.starts_with('-') {
            value = PYTEST_VALUES.contains(&arg.as_str());
            out.push(arg.clone());
        }
    }
    out
}

/// unittest's arguments without its `-k` patterns.
fn without_patterns(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut skip = false;
    for arg in args {
        if std::mem::take(&mut skip) {
            continue;
        }
        if arg == "-k" {
            skip = true;
        } else if !arg.starts_with("-k") {
            out.push(arg.clone());
        }
    }
    out
}

/// The file of a suite of this runner's: its name against its folder.
fn suite_file(test: &TestId, cwd: &Path) -> PathBuf {
    let path = Path::new(&test.suite.name);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        test.suite.dir.as_deref().unwrap_or(cwd).join(path)
    }
}

/// A path as an argument run in `cwd` takes it: relative with `/` below
/// `cwd`, else whole.
fn shown_from(path: &Path, cwd: &Path) -> String {
    match path.strip_prefix(cwd) {
        Ok(rel) if !rel.as_os_str().is_empty() => rel.to_string_lossy().replace('\\', "/"),
        _ => path.to_string_lossy().into_owned(),
    }
}

/// A test's pytest node id, run in `cwd`; `None` for a file's own row (a
/// file that could not be collected).
pub fn node_id(test: &TestId, cwd: &Path) -> Option<String> {
    if test.name.starts_with(FILE_ROW) {
        return None;
    }
    let file = shown_from(&suite_file(test, cwd), cwd);
    let parts: Vec<&str> = test.name.split(SEPARATOR).collect();
    Some(format!("{file}::{}", parts.join("::")))
}

/// A test's unittest name, `pkg.tests.test_x.TestA.test_m`, run in `cwd`:
/// its file's path below `cwd` as a module; a suite named by its module
/// (its file unknown) as it is.
pub fn unittest_name(test: &TestId, cwd: &Path) -> Option<String> {
    if test.name.starts_with(FILE_ROW) {
        return None;
    }
    let module = if test.suite.name.ends_with(".py") {
        let rel = shown_from(&suite_file(test, cwd), cwd);
        crate::python::path_to_module(&rel)?
    } else {
        test.suite.name.clone()
    };
    let parts: Vec<&str> = test.name.split(SEPARATOR).collect();
    Some(format!("{module}.{}", parts.join(".")))
}

/// unittest's `-k` pattern for one test: `*<module>.<Class>.<test>`, its
/// module by the file's own name, so that it holds however the run named
/// the module (`discover -s tests` names it `test_x`, a run from the
/// project's folder `tests.test_x`). A pattern with `*` is matched whole
/// against `module.Class.test` (`fnmatchcase`), not as a part.
pub fn unittest_pattern(test: &TestId) -> Option<String> {
    if test.name.starts_with(FILE_ROW) {
        return None;
    }
    let module = match test.suite.name.strip_suffix(".py") {
        Some(path) => path.rsplit(['/', '\\']).next().unwrap_or(path),
        None => test.suite.name.as_str(),
    };
    let parts: Vec<&str> = test.name.split(SEPARATOR).collect();
    Some(format!("*{module}.{}", parts.join(".")))
}

/// How a plan's run reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// Through WEEP's plugin or runner.
    Reporter,
    /// The framework's own verbose text.
    Own,
}

/// A run of pytest or unittest.
#[derive(Clone, Debug, PartialEq)]
pub struct PythonPlan {
    pub framework: Framework,
    pub form: Form,
    command: Command,
    source: Command,
    setup: Setup,
}

/// `command`'s line for the console, from its program and arguments.
fn redisplay(command: &mut Command) {
    command.display = std::iter::once(command.program.as_str())
        .chain(command.args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
}

impl PythonPlan {
    /// The plan for `source`, a command [`is_test`] takes; with WEEP's
    /// reporter where `setup` has it and `form` asks for it.
    pub fn new(source: &Command, setup: &Setup, form: Form) -> Option<PythonPlan> {
        if !is_test(source) {
            return None;
        }
        let at = invocation(source)?;
        let form = match (&setup.reporters, form) {
            (Some(_), Form::Reporter) => Form::Reporter,
            _ => Form::Own,
        };
        let mut command = source.clone();
        let reporters = setup.reporters.clone().filter(|_| form == Form::Reporter);
        match (at.framework, reporters) {
            (Framework::Pytest, Some(dir)) => {
                let plugin = ["-p".to_string(), PYTEST_PLUGIN.to_string()];
                command.args.splice(at.args_at..at.args_at, plugin);
                add_python_path(&mut command, &[dir]);
            }
            (Framework::Unittest, Some(dir)) => {
                let module_at = at.module_at?;
                command.args[module_at] = if command.args[module_at] == "unittest" {
                    UNITTEST_RUNNER.to_string()
                } else {
                    format!("-m{UNITTEST_RUNNER}")
                };
                add_python_path(&mut command, &[dir]);
            }
            (Framework::Pytest, None) => {
                // Each test's result on its own line, and every test's
                // output in the sections at the end.
                let own = ["-v".to_string(), "-rA".to_string()];
                command.args.splice(at.args_at..at.args_at, own);
            }
            // At the end: unittest reads `discover` only right after its
            // module name, and takes options after the names.
            (Framework::Unittest, None) => command.args.push("-v".into()),
        }
        Some(PythonPlan {
            framework: at.framework,
            form,
            command,
            source: source.clone(),
            setup: setup.clone(),
        })
    }

    /// The source run again on `failed` alone.
    fn narrowed(&self, failed: &[TestId]) -> Option<Command> {
        let at = invocation(&self.source)?;
        let mut source = self.source.clone();
        let cwd = source.cwd.clone();
        let (head, own) = source.args.split_at(at.args_at);
        let mut args = head.to_vec();
        match at.framework {
            Framework::Pytest => {
                args.extend(without_targets(own));
                let mut ids: Vec<String> = Vec::new();
                for test in failed {
                    let id = node_id(test, &cwd)?;
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                args.extend(ids);
            }
            Framework::Unittest => {
                args.extend(without_patterns(own));
                for test in failed {
                    args.push("-k".into());
                    args.push(unittest_pattern(test)?);
                }
            }
        }
        source.args = args;
        redisplay(&mut source);
        Some(source)
    }
}

impl Plan for PythonPlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        let root = self.command.cwd.clone();
        match (self.form, self.framework) {
            (Form::Reporter, _) => Box::new(ProtocolReader::new(root)),
            (Form::Own, Framework::Pytest) => Box::new(fallback::PytestReader::new(root)),
            (Form::Own, Framework::Unittest) => Box::new(fallback::UnittestReader::new(root)),
        }
    }

    fn dialect(&self) -> Dialect {
        DIALECT
    }

    fn reruns_failed(&self) -> bool {
        true
    }

    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>> {
        if failed.is_empty() {
            return None;
        }
        // A file that failed as a whole has no test to name: all again.
        let Some(source) = self.narrowed(failed) else {
            return Some(self.boxed());
        };
        Some(Box::new(PythonPlan::new(&source, &self.setup, self.form)?))
    }

    fn fallback(&self, tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        if !tree.unreadable() || self.form == Form::Own {
            return None;
        }
        let plan = PythonPlan::new(&self.source, &self.setup, Form::Own)?;
        Some((
            Box::new(plan),
            "WEEP's test reporter said nothing; running again with the runner's own report."
                .to_string(),
        ))
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        // The reporters name every collected test with its place before
        // the first one runs; pytest's `--collect-only -q` gives no places.
        None
    }

    fn boxed(&self) -> Box<dyn Plan> {
        Box::new(self.clone())
    }
}

/// Names split at the protocol's [`SEPARATOR`] (classes, then the test,
/// parametrized ids whole); failures as the reporters say them, or read
/// from the frameworks' own text ([`fallback::failure`]); `expected` on
/// the left as the IDEs' comparison has it, Python's string reprs shown as
/// their text.
pub const DIALECT: Dialect = Dialect {
    path: Func::Static(&|name: &str| TestPath::split(name, SEPARATOR)),
    failure: Func::Static(&fallback::failure),
    texts: Func::Static(&|c: &Comparison| match (
        fallback::unquoted(&c.left),
        fallback::unquoted(&c.right),
    ) {
        (Some(left), Some(right)) => (left, right),
        _ => (c.left.clone(), c.right.clone()),
    }),
    sides: (Cow::Borrowed("expected"), Cow::Borrowed("actual")),
    bench_unit: Cow::Borrowed("ms"),
};

/// The files that make a folder a Python project's.
pub const PROJECT_FILES: [&str; 6] = [
    "pyproject.toml",
    "pytest.ini",
    "setup.cfg",
    "tox.ini",
    "setup.py",
    "conftest.py",
];

/// The folders from `file`'s own up to `root` (the file's own folders
/// alone for a file outside the root).
fn folders<'a>(file: &'a Path, root: &'a Path) -> impl Iterator<Item = &'a Path> {
    let inside = file.starts_with(root);
    file.ancestors()
        .skip(1)
        .take_while(move |dir| !inside || dir.starts_with(root))
}

/// The folder of the project `file` is in: the nearest from the file's
/// own up to the workspace's `root` that holds one of [`PROJECT_FILES`],
/// else the root.
pub fn project_dir(file: &Path, root: &Path) -> PathBuf {
    folders(file, root)
        .find(|dir| PROJECT_FILES.iter().any(|f| dir.join(f).is_file()))
        .unwrap_or(root)
        .to_path_buf()
}

/// Whether a file's text has a line that is `header` (a section of an
/// INI or TOML file).
fn has_section(path: &Path, headers: &[&str]) -> bool {
    std::fs::read_to_string(path).is_ok_and(|text| {
        text.lines()
            .map(str::trim)
            .any(|line| headers.contains(&line))
    })
}

/// Whether the folder's own files configure pytest: `pytest.ini`,
/// `[tool.pytest.ini_options]` (or pytest 9's `[tool.pytest]`) in
/// `pyproject.toml`, `[tool:pytest]` in `setup.cfg`, `[pytest]` in
/// `tox.ini`, a `conftest.py`.
pub fn configures_pytest(dir: &Path) -> bool {
    dir.join("pytest.ini").is_file()
        || dir.join(".pytest.ini").is_file()
        || dir.join("conftest.py").is_file()
        || has_section(
            &dir.join("pyproject.toml"),
            &["[tool.pytest.ini_options]", "[tool.pytest]"],
        )
        || has_section(&dir.join("setup.cfg"), &["[tool:pytest]"])
        || has_section(&dir.join("tox.ini"), &["[pytest]"])
}

fn imports(file: &SourceFile, module: &str) -> bool {
    file.imports
        .iter()
        .any(|i| i == module || i.strip_prefix(module).is_some_and(|r| r.starts_with('.')))
}

/// The framework a file's tests are run by: pytest where its project
/// configures pytest (in the project's folder, or a `conftest.py` in a
/// folder between it and the file) or the file imports it; else unittest
/// where the file imports `unittest` (not `unittest.mock` alone, which
/// pytest's tests use as well); else pytest, which runs both kinds.
pub fn framework_of(file: &SourceFile, dir: &Path) -> Framework {
    let configured = configures_pytest(dir)
        || folders(file.path, dir).any(|folder| folder.join("conftest.py").is_file());
    let unittest = file.imports.iter().any(|i| {
        i == "unittest" || (i.starts_with("unittest.") && !i.starts_with("unittest.mock"))
    });
    if configured || imports(file, "pytest") {
        Framework::Pytest
    } else if unittest {
        Framework::Unittest
    } else {
        Framework::Pytest
    }
}

/// [`Runner::claims_source`]: every `.py` file, with its project's folder.
fn claims_source(file: &SourceFile) -> Option<PathBuf> {
    let python = file
        .path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("py"));
    python.then(|| project_dir(file.path, file.root))
}

/// The title the syntax tree gives a file's main guard
/// (`if __name__ == "__main__":`).
pub const MAIN_GUARD: &str = "__main__";

/// [`Runner::from_source`]: a `python` row for the main guard, a
/// `python-tests` row for each test or class (pytest's node id with
/// `targetType` `path`, unittest's dotted name with `module`), in the
/// project's folder. A test function outside a class is no unittest test:
/// it gets none.
fn from_source(file: &SourceFile, dir: &Path, tests: &[SourceTest]) -> Vec<Option<RunConfig>> {
    let framework = framework_of(file, dir);
    let shown = shown_from(file.path, dir);
    let file_name = file
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| shown.clone());
    tests
        .iter()
        .map(|test| {
            let titles: Vec<&str> = test.titles.iter().map(|t| t.text.as_str()).collect();
            if titles == [MAIN_GUARD] && !test.group {
                return Some(python_row(&file_name, Some(&shown), None, &[], dir));
            }
            let own = *titles.last()?;
            match framework {
                Framework::Pytest => {
                    let id = format!("{shown}::{}", titles.join("::"));
                    Some(tests_row(own, framework, TargetType::Path, &[id], dir))
                }
                Framework::Unittest => {
                    if titles.len() < 2 && !test.group {
                        return None;
                    }
                    let module = crate::python::path_to_module(&shown)?;
                    let name = format!("{module}.{}", titles.join("."));
                    Some(tests_row(own, framework, TargetType::Module, &[name], dir))
                }
            }
        })
        .collect()
}

/// [`Runner::debug_one`]: a `python` row that runs the framework's module
/// on the one test (`module` `pytest` with its node id, `unittest` with its
/// dotted name), in the run's folder with its variables. The app's
/// debugger launches it.
fn debug_one(origin: &Command, test: &TestId) -> Option<RunConfig> {
    let at = invocation(origin)?;
    let target = match at.framework {
        Framework::Pytest => node_id(test, &origin.cwd)?,
        Framework::Unittest => unittest_name(test, &origin.cwd)?,
    };
    let leaf = test.name.rsplit(SEPARATOR).next().unwrap_or(&test.name);
    let mut row = python_row(
        leaf,
        None,
        Some(at.framework.name()),
        &[target],
        &origin.cwd,
    );
    row.environment = origin.env.iter().cloned().collect();
    Some(row)
}

/// pytest and unittest, on `python-tests` rows and any command that runs
/// either.
pub const PYTHON_TESTS: Runner = Runner {
    id: Cow::Borrowed(ID),
    is_test,
    own_rows_only: false,
    variants: &[],
    prepare: |command, _| command.clone(),
    setup: |cache, _, _| Prepared::new(setup(cache)),
    reruns_failed: true,
    plan: Func::Static(&|command: &Command, prepared: &Prepared| {
        let none = Setup::default();
        let setup = prepared.get::<Setup>().unwrap_or(&none);
        Some(Box::new(PythonPlan::new(command, setup, Form::Reporter)?) as Box<dyn Plan>)
    }),
    debug_one,
    debug_ask: None,
    claims_source,
    from_source,
};

#[cfg(test)]
mod tests;
