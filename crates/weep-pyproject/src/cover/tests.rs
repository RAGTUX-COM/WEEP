use super::*;
use serde_json::json;
use std::sync::OnceLock;
use weep_cargo::command::Unwatched;

fn command(args: &[&str]) -> weep_run::Command {
    weep_run::Command {
        program: "python".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        cwd: PathBuf::from("/w"),
        env: vec![("COVERAGE_FILE".into(), "/elsewhere".into())],
        display: "python ...".into(),
    }
}

#[test]
fn only_python_tests_rows_are_covered() {
    let row = json!({"type": "python-tests", "name": "t", "targets": ["tests"]});
    assert_eq!((COVERER.args)(&row), Some(vec![row.to_string()]));
    assert_eq!(
        (COVERER.args)(&json!({"type": "python", "file": "a.py"})),
        None
    );
    assert_eq!((COVERER.args)(&json!({"type": "cargo"})), None);
}

#[test]
fn the_plans_put_the_coverage_flags_where_each_framework_takes_them() {
    let out = Path::new("/tmp/x");
    // Joined as the platform joins them (`\\` on Windows).
    let lcov = out.join("coverage.lcov").display().to_string();
    let pytest = plan(
        &command(&["-X", "utf8", "-m", "pytest", "tests", "-k", "a"]),
        out,
    )
    .unwrap();
    assert_eq!(pytest.through, "pytest --cov");
    assert_eq!(pytest.module, ("pytest_cov", "pytest-cov"));
    assert_eq!(pytest.steps.len(), 1);
    assert_eq!(
        pytest.steps[0].args,
        [
            "-X",
            "utf8",
            "-m",
            "pytest",
            "--cov=.",
            "--cov-branch",
            format!("--cov-report=lcov:{lcov}").as_str(),
            "tests",
            "-k",
            "a"
        ]
    );
    // The data file in the scratch folder, whatever the row said.
    let data: Vec<&(String, String)> = pytest.steps[0]
        .env
        .iter()
        .filter(|(k, _)| k == "COVERAGE_FILE")
        .collect();
    assert_eq!(data.len(), 1);
    assert_eq!(data[0].1, out.join(".coverage").display().to_string());

    let unittest = plan(
        &command(&["-u", "-m", "unittest", "discover", "-s", "."]),
        out,
    )
    .unwrap();
    assert_eq!(unittest.module, ("coverage", "coverage"));
    assert_eq!(
        unittest.steps[0].args,
        [
            "-u",
            "-m",
            "coverage",
            "run",
            "--branch",
            "--source=.",
            "-m",
            "unittest",
            "discover",
            "-s",
            "."
        ]
    );
    assert_eq!(
        unittest.steps[1].args,
        ["-u", "-m", "coverage", "lcov", "-q", "-o", lcov.as_str()]
    );
    let joined = plan(&command(&["-munittest", "t.T"]), out).unwrap();
    assert_eq!(
        joined.steps[0].args,
        [
            "-m",
            "coverage",
            "run",
            "--branch",
            "--source=.",
            "-m",
            "unittest",
            "t.T"
        ]
    );
    assert!(plan(&command(&["main.py"]), out).is_err());
    // A project whose coverage settings name a source keeps them.
    let dir = tempfile::tempdir().unwrap();
    assert!(!configures_source(dir.path()));
    std::fs::write(
        dir.path().join("pyproject.toml"),
        "[tool.coverage.report]\nsource = 1\n[tool.coverage.run]\nbranch = true\n",
    )
    .unwrap();
    assert!(!configures_source(dir.path()));
    std::fs::write(
        dir.path().join("setup.cfg"),
        "[coverage:run]\nsource_pkgs = calc\n",
    )
    .unwrap();
    assert!(configures_source(dir.path()));
    let mut own = command(&["-m", "pytest"]);
    own.cwd = dir.path().to_path_buf();
    assert_eq!(plan(&own, out).unwrap().steps[0].args[2], "--cov");
    assert!(missing("pytest-cov").contains("pip install pytest-cov"));
}

/// The real tools: a scratch project and a Python with pytest,
/// pytest-cov and coverage, else skipped with why.
/// `nix-shell -p 'python3.withPackages(ps: [ps.pytest ps.pytest-cov ps.coverage])'`
struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

fn fixture() -> Option<&'static Fixture> {
    static FIXTURE: OnceLock<Result<Fixture, String>> = OnceLock::new();
    match FIXTURE.get_or_init(make_fixture) {
        Ok(f) => Some(f),
        Err(why) => {
            eprintln!("skipped: {why}");
            None
        }
    }
}

fn make_fixture() -> Result<Fixture, String> {
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let root = dir.path().canonicalize().map_err(|e| e.to_string())?;
    for module in ["pytest", "pytest_cov", "coverage"] {
        if !has_module(&root, module) {
            return Err(format!("the python on PATH has no {module}"));
        }
    }
    let sign = "def sign(n):\n    if n < 0:\n        return -1\n    return 1\n\n\ndef unused():\n    return 0\n";
    let files = [
        ("pt/calc.py", sign),
        (
            "pt/test_calc.py",
            "from calc import sign\n\n\ndef test_positive():\n    assert sign(2) == 1\n",
        ),
        ("pt/pyproject.toml", "[tool.pytest.ini_options]\n"),
        ("ut/calc.py", sign),
        (
            "ut/test_calc.py",
            "import unittest\nfrom calc import sign\n\n\nclass T(unittest.TestCase):\n    def test_positive(self):\n        self.assertEqual(sign(2), 1)\n",
        ),
        (
            "fail/test_f.py",
            "def test_f():\n    assert 1 == 2\n",
        ),
        // A test importing a module only an extra path holds.
        ("extra/vendor/helper.py", "def two():\n    return 2\n"),
        (
            "extra/tests/test_helper.py",
            "from helper import two\n\n\ndef test_two():\n    assert two() == 2\n",
        ),
    ];
    for (file, text) in files {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())?;
    }
    Ok(Fixture { _dir: dir, root })
}

fn lines(coverage: &Coverage, file: &Path) -> Vec<(usize, u64, bool)> {
    coverage
        .files
        .iter()
        .find(|f| f.path == file)
        .map(|f| {
            f.lines
                .iter()
                .map(|l| (l.line, l.hits, l.partial))
                .collect()
        })
        .unwrap_or_default()
}

fn check_sign(coverage: &Coverage, file: &Path) {
    let lines = lines(coverage, file);
    let of = |line: usize| lines.iter().find(|(l, ..)| *l == line).copied();
    // `return 1` ran, `return -1` and the unused function did not; the
    // `if` went one way only.
    assert!(of(3).is_some_and(|(_, hits, _)| hits > 0), "{lines:?}");
    assert_eq!(of(2).map(|l| l.1), Some(0), "{lines:?}");
    assert_eq!(of(7).map(|l| l.1), Some(0), "{lines:?}");
    assert!(of(1).is_some_and(|(_, _, partial)| partial), "{lines:?}");
}

#[test]
fn pytest_covers_under_pytest_cov() {
    let Some(f) = fixture() else { return };
    let root = f.root.join("pt");
    // The whole project: pytest, which the project configures.
    let coverage = (COVERER.run)(&root, None, &[], &Unwatched).unwrap();
    assert_eq!(coverage.through, "pytest --cov");
    assert_eq!(coverage.tests_failed, None);
    check_sign(&coverage, &root.join("calc.py"));
    // Only the project's own files (not the interpreter's library).
    assert!(coverage.files.iter().all(|f| f.path.starts_with(&root)));
    // Nothing left in the project.
    assert!(!root.join(".coverage").exists() && !root.join("coverage.lcov").exists());
}

#[test]
fn unittest_covers_under_coverage_run() {
    let Some(f) = fixture() else { return };
    let row = json!({
        "type": "python-tests", "name": "ut", "testFramework": "unittest",
        "targets": ["test_calc"], "workingDir": f.root.join("ut").to_string_lossy(),
    });
    let args = (COVERER.args)(&row).unwrap();
    let coverage = (COVERER.run)(&f.root, None, &args, &Unwatched).unwrap();
    assert_eq!(coverage.through, "coverage run -m unittest");
    assert_eq!(coverage.tests_failed, None);
    check_sign(&coverage, &f.root.join("ut/calc.py"));
    assert!(!f.root.join("ut/.coverage").exists());
}

#[test]
fn failed_tests_still_cover() {
    let Some(f) = fixture() else { return };
    let row = json!({
        "type": "python-tests", "name": "f", "testFramework": "pytest",
        "targets": ["test_f.py"], "workingDir": f.root.join("fail").to_string_lossy(),
    });
    let args = (COVERER.args)(&row).unwrap();
    let coverage = (COVERER.run)(&f.root, None, &args, &Unwatched).unwrap();
    let said = coverage.tests_failed.clone().unwrap();
    assert!(said.contains("failed"), "{said}");
    assert!(!lines(&coverage, &f.root.join("fail/test_f.py")).is_empty());
}

/// Fleet's `python.extraPaths`, handed in for the workspace, are on the
/// coverage run's `PYTHONPATH` as on a run's: without them the test
/// cannot import its module.
#[test]
fn extra_paths_reach_a_coverage_run() {
    let Some(f) = fixture() else { return };
    let root = f.root.join("extra");
    let row = json!({
        "type": "python-tests", "name": "x", "testFramework": "pytest",
        "targets": ["tests/test_helper.py"], "workingDir": root.to_string_lossy(),
    });
    let args = (COVERER.args)(&row).unwrap();
    // pytest stops at the collection: no report, its words.
    let without = (COVERER.run)(&root, None, &args, &Unwatched).unwrap_err();
    assert!(without.contains("No module named 'helper'"), "{without}");
    weep_toolchain::set_run_paths(&root, "python", vec![root.join("vendor")]);
    let with = (COVERER.run)(&root, None, &args, &Unwatched);
    weep_toolchain::set_run_paths(&root, "python", Vec::new());
    let with = with.unwrap();
    assert_eq!(with.tests_failed, None);
}

/// A Python without pytest-cov or coverage (a bare venv of the system's
/// Python): each said with its install line, nothing installed.
#[test]
fn a_missing_coverage_module_is_said_with_its_install_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    // `python3`, else Windows' `python`, that is an interpreter (no
    // version manager's shim, not the Windows Store's stub).
    let python = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .flat_map(|dir| {
                ["python3", "python"]
                    .map(|n| weep_toolchain::find_on(n, Some(dir.as_os_str())))
                    .into_iter()
                    .flatten()
            })
            .find(|p| !weep_toolchain::python::is_shim(p))
    });
    let made = python.map(|python| {
        std::process::Command::new(python)
            .args(["-m", "venv", "--without-pip"])
            .arg(root.join("env"))
            .status()
    });
    if !made.is_some_and(|m| m.is_ok_and(|s| s.success())) {
        eprintln!("skipped: no python3 to make a bare venv with");
        return;
    }
    let toolchain =
        weep_toolchain::python::from_folder(&root.join("env")).expect("the venv is an environment");
    weep_toolchain::activate(&root, weep_toolchain::python::KIND.id, Some(toolchain));
    std::fs::write(root.join("test_a.py"), "def test_a():\n    pass\n").unwrap();
    let row = |framework: &str| {
        json!({
            "type": "python-tests", "name": "a", "testFramework": framework,
            "targets": ["test_a.py"], "workingDir": root.to_string_lossy(),
        })
    };
    let pytest = (COVERER.run)(
        &root,
        None,
        &(COVERER.args)(&row("pytest")).unwrap(),
        &Unwatched,
    );
    let unittest = (COVERER.run)(
        &root,
        None,
        &(COVERER.args)(&row("unittest")).unwrap(),
        &Unwatched,
    );
    weep_toolchain::deactivate(&root);
    let pytest = pytest.unwrap_err();
    assert!(pytest.contains("pytest-cov is not installed"), "{pytest}");
    assert!(pytest.contains("pip install pytest-cov"), "{pytest}");
    let unittest = unittest.unwrap_err();
    assert!(unittest.contains("coverage is not installed"), "{unittest}");
    // Nothing was installed into it (`Lib\site-packages` on Windows,
    // `lib/python3.x/site-packages` elsewhere).
    let site = if cfg!(windows) {
        root.join("env").join("Lib").join("site-packages")
    } else {
        std::fs::read_dir(root.join("env/lib"))
            .unwrap()
            .flatten()
            .map(|e| e.path().join("site-packages"))
            .next()
            .unwrap()
    };
    let names: Vec<String> = std::fs::read_dir(site)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(!names.iter().any(|n| n.contains("cov")), "{names:?}");
}

/// 2026-12-24: a uv project with no environment at all is told apart from
/// files, and said with the line that makes one.
#[test]
fn a_uv_project_without_an_environment_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("mono");
    let member = root.join("packages/core");
    std::fs::create_dir_all(&member).unwrap();
    let system = dir.path().join("usr/bin/python3");
    std::fs::create_dir_all(system.parent().unwrap()).unwrap();
    std::fs::write(&system, "").unwrap();
    let ask = |dir: &Path, python: &Path| uv_project_without_environment(dir, Some(python), None);
    // No uv: nothing to say.
    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"mono\"\n").unwrap();
    assert_eq!(ask(&root, &system), None);
    // uv's table, or its lock file; a member is its workspace's.
    std::fs::write(
        root.join("pyproject.toml"),
        "[project]\nname = \"mono\"\n\n[tool.uv.workspace]\nmembers = [\"packages/*\"]\n",
    )
    .unwrap();
    assert_eq!(ask(&root, &system), Some(root.clone()));
    assert_eq!(ask(&member, &system), Some(root.clone()));
    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"mono\"\n").unwrap();
    std::fs::write(root.join("uv.lock"), "version = 1\n").unwrap();
    assert_eq!(ask(&root, &system), Some(root.clone()));
    assert_eq!(
        uv_project_without_environment(&root, None, None),
        Some(root.clone())
    );
    // Another environment chosen for the workspace: the run is in it.
    let other = dir.path().join("envs/other");
    std::fs::create_dir_all(other.join("bin")).unwrap();
    std::fs::write(other.join("pyvenv.cfg"), "version = 3.13.1\n").unwrap();
    assert_eq!(ask(&root, &other.join("bin/python")), None);
    // uv's named environment, then its `.venv`: an environment is there.
    let named = root.join("env-x");
    std::fs::create_dir_all(&named).unwrap();
    std::fs::write(named.join("pyvenv.cfg"), "").unwrap();
    assert_eq!(
        uv_project_without_environment(&root, Some(&system), Some("env-x".as_ref())),
        None
    );
    assert_eq!(ask(&root, &system), Some(root.clone()));
    std::fs::create_dir_all(root.join(".venv")).unwrap();
    std::fs::write(root.join(".venv/pyvenv.cfg"), "").unwrap();
    assert_eq!(ask(&root, &system), None);
    // The words name the project and the line.
    let said = missing_without_environment("pytest-cov", &root, Some(&system));
    assert!(
        said.starts_with("pytest-cov is not installed in the interpreter the tests ran under (")
            && said.contains("makes it (WEEP makes none unasked)")
            && said.ends_with("then: uv add --dev pytest-cov"),
        "{said}"
    );
}
