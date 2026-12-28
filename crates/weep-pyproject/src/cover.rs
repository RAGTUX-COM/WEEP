//! Coverage of a Python project (`docs/python.md`, rung 3's Coverage):
//! the [`Coverer`] of the `pyproject` build tool, so the common Coverage
//! tool reaches a Python project as it reaches cargo's and the web
//! runners'.
//!
//! - pytest runs under pytest-cov: `python -m pytest --cov
//!   --cov-branch --cov-report=lcov:<out> ...`.
//! - unittest runs under coverage.py: `python -m coverage run --branch -m
//!   unittest ...`, then `python -m coverage lcov -o <out>`.
//!
//! Both under the workspace's interpreter (the toolchain resolver) and
//! with Fleet's `python.extraPaths` on `PYTHONPATH` as a run has them, with
//! coverage.py's data file in a scratch folder (`COVERAGE_FILE`), so
//! nothing is written into the project; the project's own coverage
//! settings (`[tool.coverage]`, `.coveragerc`) apply. The lcov report goes
//! through the reader WEEP has ([`coverage::parse_lcov`]).
//!
//! A missing pytest-cov or coverage.py is found before anything runs (its
//! module looked for by the interpreter) and said with the line that
//! installs it into that environment. Nothing is installed.

use serde_json::Value;
use std::path::{Path, PathBuf};
use weep_cargo::build::{Coverage, Coverer};
use weep_cargo::command::{Output, Processes, Show};
use weep_cargo::{coverage, project};
use weep_run::python::{Framework, TargetType};
use weep_run::RunConfig;

/// The coverer of `python-tests` rows.
pub const COVERER: Coverer = Coverer {
    args: row_args,
    all: ("the project's tests", &[]),
    run: cover,
};

/// A `python-tests` row passed on whole, as one argument of JSON.
fn row_args(row: &Value) -> Option<Vec<String>> {
    let config: RunConfig = serde_json::from_value(row.clone()).ok()?;
    (config.kind == "python-tests").then(|| vec![row.to_string()])
}

/// A folder no other run has, under the system's temporary one.
fn scratch() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    std::env::temp_dir().join(format!(
        "weep-pycoverage-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// The last lines a run printed that say something.
fn last_words(output: &Output) -> String {
    let text = format!("{}\n{}", output.stdout, output.stderr);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .collect();
    let from = lines.len().saturating_sub(12);
    lines[from..].join("\n")
}

/// The row of every test of the project at `root`: pytest where the
/// project configures it or the interpreter has it, else unittest's
/// discovery from the root.
pub fn whole_project(root: &Path) -> RunConfig {
    let pytest = weep_run::testing::python::configures_pytest(root) || has_module(root, "pytest");
    let (framework, targets) = match pytest {
        true => (Framework::Pytest, Vec::new()),
        false => (Framework::Unittest, vec![".".to_string()]),
    };
    weep_run::python::tests_row(
        "the project's tests",
        framework,
        TargetType::Path,
        &targets,
        root,
    )
}

/// Whether the workspace's interpreter for `dir` imports `module` (looked
/// for, not imported).
pub fn has_module(dir: &Path, module: &str) -> bool {
    let code = format!(
        "import importlib.util, sys; sys.exit(0 if importlib.util.find_spec({module:?}) else 3)"
    );
    let mut process =
        weep_toolchain::command(weep_run::python::PROGRAM, &["-I", "-c", code.as_str()], dir);
    process
        .current_dir(dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    no_window(&mut process);
    process.status().is_ok_and(|s| s.success())
}

fn no_window(_process: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW
        _process.creation_flags(0x0800_0000);
    }
}

/// What is missing, with the line that installs it into the
/// environment: `package` (the distribution) for `module`.
pub fn missing(package: &str) -> String {
    format!(
        "{package} is not installed in the workspace's interpreter: python -m pip install \
         {package} (or: uv add --dev {package})"
    )
}

/// The uv project a run in `dir` belongs to, when that project has no
/// environment at all and the run goes under an interpreter that is no
/// environment either: the nearest folder from `dir` up with a `uv.lock`
/// or a `[tool.uv]` table (a uv workspace's root for its members), whose
/// `.venv` (or `environment`, uv's `UV_PROJECT_ENVIRONMENT`, from that
/// folder) is none, while `python` (the interpreter the run resolves to)
/// lies in no virtual environment or conda prefix. `uv run` would make the
/// environment there (and may download); WEEP makes none unasked, so the
/// run's words say it ([`no_uv_environment`]). A user who chose another
/// environment for the workspace runs in it and is told nothing.
pub fn uv_project_without_environment(
    dir: &Path,
    python: Option<&Path>,
    environment: Option<&std::ffi::OsStr>,
) -> Option<PathBuf> {
    let uses_uv = |folder: &Path| {
        folder.join("uv.lock").is_file()
            || std::fs::read_to_string(folder.join("pyproject.toml")).is_ok_and(|text| {
                text.lines().any(|l| {
                    let l = l.trim();
                    l.starts_with("[tool.uv]") || l.starts_with("[tool.uv.")
                })
            })
    };
    let root = dir.ancestors().find(|folder| uses_uv(folder))?;
    let is_environment =
        |prefix: &Path| prefix.join("pyvenv.cfg").is_file() || prefix.join("conda-meta").is_dir();
    let own = match environment {
        Some(named) if !named.is_empty() => root.join(named),
        _ => root.join(".venv"),
    };
    if is_environment(&own) {
        return None;
    }
    // `<prefix>/bin/python`, Windows' `<prefix>\Scripts\python.exe`, a
    // conda prefix's `<prefix>\python.exe`.
    let in_environment =
        python.is_some_and(|python| python.ancestors().skip(1).take(2).any(is_environment));
    (!in_environment).then(|| root.to_path_buf())
}

/// What a coverage run says of a uv project without an environment, with
/// the line that makes one (estimate, WEEP's own words).
pub fn no_uv_environment(root: &Path) -> String {
    format!(
        "the uv project {} has no environment yet: `uv sync` there makes it (WEEP makes none \
         unasked)",
        root.display()
    )
}

/// [`missing`] for such a project: the package goes into the environment
/// `uv sync` makes, not into the interpreter the run fell back to.
fn missing_without_environment(package: &str, root: &Path, python: Option<&Path>) -> String {
    let under = match python {
        Some(python) => format!("the interpreter the tests ran under ({})", python.display()),
        None => "the interpreter the tests ran under".to_string(),
    };
    format!(
        "{package} is not installed in {under}, and {}; then: uv add --dev {package}",
        no_uv_environment(root)
    )
}

/// Runs the row `args` holds (else every test of the project at `root`)
/// under coverage. Blocking.
fn cover(
    root: &Path,
    _output: Option<&Path>,
    args: &[String],
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let config = match args.first() {
        Some(row) => serde_json::from_str::<RunConfig>(row).map_err(|e| e.to_string())?,
        None => whole_project(root),
    };
    let mut source = config.command(root, None)?;
    // Fleet's `python.extraPaths` on `PYTHONPATH`, as a run of the row
    // gets them (the app hands them in, `weep_toolchain::set_run_paths`).
    weep_run::python::add_python_path(
        &mut source,
        &weep_toolchain::run_paths(weep_toolchain::python::KIND.id, root),
    );
    let out = scratch();
    std::fs::create_dir_all(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let result = run(&source, &out, processes);
    let _ = std::fs::remove_dir_all(&out);
    result
}

/// The lines of a coverage run of `source` (a `python -m pytest|unittest`
/// command) writing into `out`: the steps to run, the report's path and
/// what it is called. `Err` where `source` runs neither.
pub fn plan(source: &weep_run::Command, out: &Path) -> Result<Plan, String> {
    let invocation = weep_run::testing::python::invocation(source)
        .filter(|i| i.module_at.is_some())
        .ok_or_else(|| format!("'{}' runs neither pytest nor unittest", source.display))?;
    let lcov = out.join("coverage.lcov");
    let data = out.join(".coverage");
    // What is measured: what the project's coverage settings name, else
    // the folder the tests run in (with no source at all coverage.py
    // measures every module that is not its interpreter's standard
    // library as it reckons it, which a Nix or a relocated Python's is
    // not).
    let configured = configures_source(&source.cwd);
    let before = &source.args[..invocation.args_at];
    let after = &source.args[invocation.args_at..];
    let step = |args: Vec<String>| {
        let mut command = source.clone();
        command.args = args;
        command.env.retain(|(k, _)| k != "COVERAGE_FILE");
        command
            .env
            .push(("COVERAGE_FILE".into(), data.to_string_lossy().into_owned()));
        command
    };
    Ok(match invocation.framework {
        Framework::Pytest => {
            let mut args = before.to_vec();
            args.extend([
                match configured {
                    true => "--cov".to_string(),
                    false => "--cov=.".to_string(),
                },
                "--cov-branch".to_string(),
                format!("--cov-report=lcov:{}", lcov.display()),
            ]);
            args.extend(after.iter().cloned());
            Plan {
                steps: vec![step(args)],
                lcov,
                through: "pytest --cov".into(),
                module: ("pytest_cov", "pytest-cov"),
            }
        }
        Framework::Unittest => {
            // `python [options] -m unittest ...` as `python [options] -m
            // coverage run --branch -m unittest ...`.
            let module_at = invocation.module_at.unwrap_or(0);
            // Before `-m` (`-m unittest`), or before `-munittest` whole.
            let joined = source.args[module_at].starts_with("-m");
            let options = &source.args[..if joined {
                module_at
            } else {
                module_at.saturating_sub(1)
            }];
            let mut run = options.to_vec();
            run.extend(["-m", "coverage", "run", "--branch"].map(String::from));
            if !configured {
                run.push("--source=.".into());
            }
            run.extend(["-m", "unittest"].map(String::from));
            run.extend(after.iter().cloned());
            let mut report = options.to_vec();
            report.extend(["-m", "coverage", "lcov", "-q", "-o"].map(String::from));
            report.push(lcov.to_string_lossy().into_owned());
            Plan {
                steps: vec![step(run), step(report)],
                lcov,
                through: "coverage run -m unittest".into(),
                module: ("coverage", "coverage"),
            }
        }
    })
}

/// Whether coverage.py's settings in `dir` name what to measure: a
/// `source` or `source_pkgs` line in `.coveragerc`, or in `pyproject.toml`,
/// `setup.cfg` or `tox.ini` (coverage.py reads its sections there).
pub fn configures_source(dir: &Path) -> bool {
    [".coveragerc", "pyproject.toml", "setup.cfg", "tox.ini"]
        .iter()
        .filter_map(|f| std::fs::read_to_string(dir.join(f)).ok())
        .any(|text| {
            let mut ours = false;
            text.lines().map(str::trim).any(|line| {
                if line.starts_with('[') {
                    // `[run]`, `[coverage:run]`, `[tool.coverage.run]`.
                    ours = line == "[run]"
                        || line.ends_with("coverage:run]")
                        || line == "[tool.coverage.run]";
                    return false;
                }
                ours && ["source", "source_pkgs"].iter().any(|k| {
                    line.strip_prefix(k)
                        .is_some_and(|rest| rest.trim_start().starts_with('='))
                })
            })
        })
}

/// A coverage run's steps.
#[derive(Clone, Debug)]
pub struct Plan {
    /// The test run under coverage, then (unittest) the report's writing.
    pub steps: Vec<weep_run::Command>,
    pub lcov: PathBuf,
    pub through: String,
    /// The module that must be there, and its distribution's name.
    pub module: (&'static str, &'static str),
}

fn run(
    source: &weep_run::Command,
    out: &Path,
    processes: &dyn Processes,
) -> Result<Coverage, String> {
    let plan = plan(source, out)?;
    let (module, package) = plan.module;
    // A uv project with no environment at all: `uv run` would make one;
    // WEEP runs the detected interpreter and says so.
    let python = weep_toolchain::python::interpreter(&source.cwd);
    let bare_uv = uv_project_without_environment(
        &source.cwd,
        python.as_deref(),
        std::env::var_os("UV_PROJECT_ENVIRONMENT").as_deref(),
    );
    if !has_module(&source.cwd, module) {
        return Err(match &bare_uv {
            Some(root) => missing_without_environment(package, root, python.as_deref()),
            None => missing(package),
        });
    }
    let mut said = String::new();
    let mut failed = false;
    for (ix, step) in plan.steps.iter().enumerate() {
        let output = processes.run(&step.into(), Show::All)?;
        let words = last_words(&output);
        if ix == 0 {
            failed = !output.success;
            said = words;
        } else if !output.success {
            // The report was not written: its own words.
            return Err(match words.is_empty() {
                true => format!("{} wrote no coverage report", plan.through),
                false => words,
            });
        }
    }
    let Ok(text) = std::fs::read_to_string(&plan.lcov) else {
        return Err(match said.is_empty() {
            true => format!("{} wrote no coverage report", plan.through),
            false => said,
        });
    };
    let mut report = coverage::parse_lcov(&text);
    // coverage.py writes paths against the folder it ran in.
    for file in &mut report.files {
        if file.path.is_relative() {
            file.path = source.cwd.join(&file.path);
        }
    }
    Ok(Coverage {
        files: project::file_hits(&report),
        through: match &bare_uv {
            Some(_) => format!(
                "{}, not in a uv environment (none yet: uv sync)",
                plan.through
            ),
            None => plan.through,
        },
        tests_failed: failed.then_some(said),
    })
}

#[cfg(test)]
mod tests;
