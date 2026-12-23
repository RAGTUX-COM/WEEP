//! pytest and unittest against the real ones: a scratch project in a
//! temporary folder (a scratch home and cache; nothing of the user's is
//! read or written), run through the seam alone as the Tests tool runs it,
//! with the `python` on `PATH` and its pytest. Skipped with a message
//! without them (`nix-shell -p 'python3.withPackages(ps: [ps.pytest])'`
//! has both). Then the plain functions, each on its own.

use super::fallback::{self, result_line, sides, split_node_id, split_top, unquoted};
use super::*;
use crate::testing::event::{Outcome, Stream, Suite, TestEvent};
use crate::testing::{runner, NodeId, Rerun, SourceTitle, State};
use crate::{Event, Run};
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// The scratch projects, made once a test process: `Err` says why the
/// tests are skipped.
struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    cache: PathBuf,
    env: BTreeMap<String, String>,
}

fn fixture() -> Option<&'static Fixture> {
    static FIXTURE: OnceLock<Result<Fixture, String>> = OnceLock::new();
    match FIXTURE.get_or_init(make_fixture) {
        Ok(fixture) => Some(fixture),
        Err(why) => {
            eprintln!("skipped: {why}");
            None
        }
    }
}

/// `pt`: a project that configures pytest (`pyproject.toml`), its tests
/// in `tests/test_math.py`, a program with a main guard in `app/main.py`.
/// `ut`: a project of unittest's (`setup.py`), its tests in
/// `pkg/test_unit.py`.
const FILES: [(&str, &str); 9] = [
    (
        "pt/pyproject.toml",
        "[project]\nname = \"pt\"\n\n[tool.pytest.ini_options]\n",
    ),
    (
        "pt/tests/test_math.py",
        r#"import os

import pytest


def add(a, b):
    return a + b


def test_adds():
    print("adding")
    assert add(1, 1) == 2


def test_compares():
    assert add(1, 2) == 4


def test_errors():
    if not os.path.exists("mended"):
        raise ValueError("boom")


@pytest.mark.skip(reason="not today")
def test_skipped():
    pass


@pytest.mark.parametrize("n", [1, 2])
def test_rows(n):
    assert n > 0


class TestGroup:
    def test_words(self):
        assert "abc" == "abd"

    class TestNested:
        def test_deep(self):
            assert True
"#,
    ),
    (
        "pt/app/main.py",
        "import sys\n\n\ndef main():\n    print(\"hello from main\", sys.argv[1:])\n\n\nif __name__ == \"__main__\":\n    main()\n",
    ),
    ("ut/setup.py", ""),
    ("ut/pkg/__init__.py", ""),
    (
        "ut/pkg/test_unit.py",
        r#"import os
import unittest


class TestUnit(unittest.TestCase):
    def test_passes(self):
        print("unit out")
        self.assertEqual(1, 1)

    def test_fails(self):
        self.assertEqual(1, 2)

    @unittest.skip("later")
    def test_skip(self):
        pass

    def test_errors(self):
        if not os.path.exists("mended"):
            raise KeyError("k")

    def test_sub(self):
        for i in range(3):
            with self.subTest(i=i):
                self.assertLess(i, 2)


def test_loose():
    pass
"#,
    ),
    ("pt/tests/__init__.py", ""),
    ("bad/test_bad.py", "def test_x(:\n"),
    ("pt/app/__init__.py", ""),
];

fn works(program: &str, args: &[&str]) -> bool {
    std::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn make_fixture() -> Result<Fixture, String> {
    if !works("python", &["--version"]) {
        return Err("python is not on PATH".into());
    }
    if !works("python", &["-c", "import pytest"]) {
        return Err("the python on PATH has no pytest".into());
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    // macOS's temporary folder is a link; Python prints real paths, on
    // Windows without the `\\?\` the canonical form has.
    let base = dir.path().canonicalize().map_err(|e| e.to_string())?;
    let base = match base.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => base,
    };
    let root = base.join("ws");
    let home = base.join("home");
    let env: BTreeMap<String, String> = [
        ("HOME", home.clone()),
        ("USERPROFILE", home.clone()),
        ("XDG_CACHE_HOME", home.join("cache")),
        ("XDG_CONFIG_HOME", home.join("config")),
        ("XDG_DATA_HOME", home.join("data")),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string_lossy().into_owned()))
    .chain([
        ("NO_COLOR".to_string(), "1".to_string()),
        ("PYTHONDONTWRITEBYTECODE".to_string(), "1".to_string()),
    ])
    .collect();
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    for (path, text) in FILES {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(path, text).map_err(|e| e.to_string())?;
    }
    Ok(Fixture {
        cache: base.join("weep-cache"),
        _dir: dir,
        root,
        env,
    })
}

/// One test at a time in a project: `mended` changes what its tests do.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// One run as the Tests tool does it: the console's lines and the exit
/// code.
fn run(plan: &dyn Plan, tree: &mut TestTree, rerun: Rerun) -> (Vec<String>, Option<i32>) {
    let mut reader = plan.reader();
    let mut process = Run::spawn(plan.command(), || {}).unwrap();
    let mut console = Vec::new();
    let mut code = None;
    let started = Instant::now();
    tree.begin_run(rerun);
    while !process.exited() {
        assert!(started.elapsed() < Duration::from_secs(120), "{console:#?}");
        for event in process.poll() {
            let events = match event {
                Event::Line(line) => reader.feed(Stream::Stdout, &line),
                Event::Stderr(line) => reader.feed(Stream::Stderr, &line),
                Event::Exited(exit) => {
                    code = exit;
                    reader.finish()
                }
            };
            for event in events {
                match event {
                    TestEvent::Text { line, .. } => console.push(line),
                    event => {
                        tree.apply(&event);
                    }
                }
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    tree.finish_run(true);
    (console, code)
}

/// Every row as `/path state`, sorted.
fn rows(tree: &TestTree) -> Vec<String> {
    fn walk(tree: &TestTree, id: NodeId, above: &str, out: &mut Vec<String>) {
        for child in tree.children(id) {
            let node = tree.node(*child);
            let path = format!("{above}/{}", node.name);
            out.push(format!("{path} {:?}", node.state));
            walk(tree, *child, &path, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, tree.root(), "", &mut out);
    out.sort();
    out
}

fn by_name(tree: &TestTree, name: &str) -> NodeId {
    let name = name.replace(" > ", SEPARATOR);
    tree.tests()
        .into_iter()
        .find(|id| tree.node(*id).test.as_ref().unwrap().full_name == name)
        .unwrap_or_else(|| panic!("no test {name}: {:#?}", rows(tree)))
}

fn row(fixture: &Fixture, json: serde_json::Value) -> RunConfig {
    let mut row: RunConfig = serde_json::from_value(json).unwrap();
    row.environment = fixture.env.clone();
    row
}

fn plan_for(fixture: &Fixture, config: &RunConfig, cache: Option<&Path>) -> Box<dyn Plan> {
    let source = config.command(&fixture.root, None).unwrap();
    let claims: Vec<String> = crate::testing::runners()
        .iter()
        .filter(|r| !r.own_rows_only && (r.is_test)(&source))
        .map(|r| r.id.to_string())
        .collect();
    assert_eq!(claims, [ID], "{source:?}");
    let runner = runner(ID).unwrap();
    let prepared = (runner.setup)(cache, None, &source);
    (runner.plan)(&(runner.prepare)(&source, None), &prepared).unwrap()
}

fn pytest_row(fixture: &Fixture) -> RunConfig {
    row(
        fixture,
        serde_json::json!({"type": "python-tests", "name": "math", "testFramework": "pytest",
            "targetType": "path", "targets": ["tests/test_math.py"], "workingDir": "pt"}),
    )
}

fn unittest_row(fixture: &Fixture) -> RunConfig {
    row(
        fixture,
        serde_json::json!({"type": "python-tests", "name": "unit", "testFramework": "unittest",
            "targetType": "module", "targets": "pkg.test_unit", "workingDir": "ut"}),
    )
}

/// The line (from 1) of the first line of `file` holding `text`.
fn line_of(file: &str, text: &str) -> u32 {
    let source = FILES.iter().find(|(p, _)| *p == file).unwrap().1;
    source
        .lines()
        .position(|l| l.contains(text))
        .unwrap_or_else(|| panic!("no {text}")) as u32
        + 1
}

#[test]
fn pytest_runs_a_file_and_its_failed_tests_run_again() {
    let Some(fixture) = fixture() else { return };
    let _alone = alone();
    let dir = fixture.root.join("pt");
    let _ = std::fs::remove_file(dir.join("mended"));
    let plan = plan_for(fixture, &pytest_row(fixture), Some(&fixture.cache));
    // WEEP's plugin, its folder first on the run's PYTHONPATH.
    let reporters = fixture.cache.join("test-reporters");
    assert_eq!(
        plan.command().args,
        ["-m", "pytest", "-p", "weep_pytest", "tests/test_math.py"]
    );
    let path = plan
        .command()
        .env
        .iter()
        .find(|(k, _)| k == "PYTHONPATH")
        .unwrap();
    assert!(path.1.starts_with(reporters.to_str().unwrap()), "{path:?}");
    for (name, _) in REPORTERS {
        assert!(reporters.join(name).is_file());
    }
    assert_eq!(plan.command().cwd, dir);
    let mut tree = TestTree::new(plan.dialect());
    let (console, code) = run(plan.as_ref(), &mut tree, Rerun::All);
    assert!(!tree.unreadable(), "{console:#?}");
    assert_eq!(code, Some(1), "{console:#?}");
    let file = "tests/test_math.py";
    let mut want = vec![
        format!("/{file} Failed"),
        format!("/{file}/test_adds Passed"),
        format!("/{file}/test_compares Failed"),
        format!("/{file}/test_errors Failed"),
        format!("/{file}/test_skipped Ignored"),
        format!("/{file}/test_rows[1] Passed"),
        format!("/{file}/test_rows[2] Passed"),
        format!("/{file}/TestGroup Failed"),
        format!("/{file}/TestGroup/test_words Failed"),
        format!("/{file}/TestGroup/TestNested Passed"),
        format!("/{file}/TestGroup/TestNested/test_deep Passed"),
    ];
    want.sort();
    assert_eq!(rows(&tree), want, "{console:#?}");
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (4, 3, 1));
    // `assert add(1, 2) == 4`: pytest takes the right as expected.
    let compares = by_name(&tree, "test_compares");
    let failure = tree.failure(compares).unwrap();
    let comparison = failure.comparison.clone().expect("a comparison");
    assert_eq!(
        (comparison.left.as_str(), comparison.right.as_str()),
        ("4", "3")
    );
    assert!(failure.message.starts_with("assert 3 == 4"), "{failure:?}");
    let (path, line, _) = tree.jump(compares).unwrap();
    assert_eq!(
        (path, line),
        (
            dir.join(file),
            line_of("pt/tests/test_math.py", "add(1, 2) == 4")
        )
    );
    // Strings are their text on both sides.
    let words = by_name(&tree, "TestGroup > test_words");
    let comparison = tree.failure(words).unwrap().comparison.unwrap();
    assert_eq!(
        (tree.dialect().texts)(&comparison),
        ("abd".to_string(), "abc".to_string())
    );
    assert_eq!(tree.dialect().sides, ("expected".into(), "actual".into()));
    // What the test raised is its output and its message.
    let errors = by_name(&tree, "test_errors");
    assert_eq!(tree.failure(errors).unwrap().message, "ValueError: boom");
    assert!(tree
        .node(errors)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("raise ValueError"));
    // What a test printed is its own; a skipped test says why.
    let adds = by_name(&tree, "test_adds");
    assert!(tree
        .node(adds)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("adding"));
    assert!(
        !console.iter().any(|l| l.contains("adding")),
        "{console:#?}"
    );
    let skipped = by_name(&tree, "test_skipped");
    assert_eq!(
        tree.node(skipped).test.as_ref().unwrap().message.as_deref(),
        Some("not today")
    );
    // Every test's place, passed ones too; no record reaches the console.
    let (path, line, _) = tree.jump(adds).unwrap();
    assert_eq!(
        (path, line),
        (
            dir.join(file),
            line_of("pt/tests/test_math.py", "def test_adds")
        )
    );
    assert!(tree.node(adds).duration.is_some());
    assert!(!console.iter().any(|l| l.contains("##weep-test:")));
    // pytest's own report is still the console's.
    assert!(console
        .iter()
        .any(|l| l.contains("short test summary") || l.contains("FAILURES")));

    // The failed tests alone by their node ids, one mended meanwhile.
    std::fs::write(dir.join("mended"), "").unwrap();
    let failed = tree.failed();
    assert_eq!(failed.len(), 3);
    let again = plan.rerun_failed(&failed).unwrap();
    let mut ids: Vec<&str> = again.source().args[2..]
        .iter()
        .map(String::as_str)
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        [
            "tests/test_math.py::TestGroup::test_words",
            "tests/test_math.py::test_compares",
            "tests/test_math.py::test_errors",
        ]
    );
    let (console, _) = run(again.as_ref(), &mut tree, Rerun::Failed);
    assert_eq!(tree.node(errors).state, State::Passed, "{console:#?}");
    assert_eq!(tree.node(compares).state, State::Failed);
    assert_eq!(tree.node(adds).state, State::Passed);
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (5, 2, 1));

    // One test to debug: a `python` row running pytest's module on it,
    // which runs as a command.
    let runner = runner(ID).unwrap();
    let debug = (runner.debug_one)(plan.source(), &tree.test_id(errors).unwrap()).unwrap();
    assert_eq!(debug.kind, "python");
    assert_eq!(debug.name, "test_errors");
    assert_eq!(debug.rest["module"], "pytest");
    let command = debug.command(&fixture.root, None).unwrap();
    assert_eq!(
        command.args,
        ["-m", "pytest", "tests/test_math.py::test_errors"]
    );
    assert_eq!(command.cwd, dir);
    let output = std::process::Command::new(&command.program)
        .args(&command.args)
        .current_dir(&command.cwd)
        .envs(command.env.iter().cloned())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    std::fs::remove_file(dir.join("mended")).unwrap();
}

#[test]
fn unittest_runs_a_module_and_its_failed_tests_run_again() {
    let Some(fixture) = fixture() else { return };
    let _alone = alone();
    let dir = fixture.root.join("ut");
    let _ = std::fs::remove_file(dir.join("mended"));
    let plan = plan_for(fixture, &unittest_row(fixture), Some(&fixture.cache));
    // WEEP's runner in unittest's place, with unittest's arguments.
    assert_eq!(
        plan.command().args,
        ["-m", "weep_unittest", "pkg.test_unit"]
    );
    assert_eq!(plan.source().args, ["-m", "unittest", "pkg.test_unit"]);
    let mut tree = TestTree::new(plan.dialect());
    let (console, code) = run(plan.as_ref(), &mut tree, Rerun::All);
    assert!(!tree.unreadable(), "{console:#?}");
    assert_eq!(code, Some(1));
    let file = "pkg/test_unit.py";
    let mut want = vec![
        format!("/{file} Failed"),
        format!("/{file}/TestUnit Failed"),
        format!("/{file}/TestUnit/test_errors Failed"),
        format!("/{file}/TestUnit/test_fails Failed"),
        format!("/{file}/TestUnit/test_passes Passed"),
        format!("/{file}/TestUnit/test_skip Ignored"),
        format!("/{file}/TestUnit/test_sub Failed"),
    ];
    want.sort();
    assert_eq!(rows(&tree), want, "{console:#?}");
    // `assertEqual(1, 2)`: the first is expected.
    let fails = by_name(&tree, "TestUnit > test_fails");
    let failure = tree.failure(fails).unwrap();
    let comparison = failure.comparison.clone().unwrap();
    assert_eq!(
        (comparison.left.as_str(), comparison.right.as_str()),
        ("1", "2")
    );
    assert_eq!(failure.message, "AssertionError: 1 != 2");
    let (path, line, _) = tree.jump(fails).unwrap();
    assert_eq!(
        (path, line),
        (
            dir.join(file),
            line_of("ut/pkg/test_unit.py", "assertEqual(1, 2)")
        )
    );
    // A failed subtest fails its test, with what failed.
    let sub = by_name(&tree, "TestUnit > test_sub");
    assert!(tree.failure(sub).unwrap().message.contains("(i=2)"));
    let passes = by_name(&tree, "TestUnit > test_passes");
    assert!(tree
        .node(passes)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("unit out"));
    let skip = by_name(&tree, "TestUnit > test_skip");
    assert_eq!(
        tree.node(skip).test.as_ref().unwrap().message.as_deref(),
        Some("later")
    );
    // unittest's own report is still the console's.
    assert!(
        console.iter().any(|l| l.starts_with("Ran 5 tests")),
        "{console:#?}"
    );

    std::fs::write(dir.join("mended"), "").unwrap();
    let failed = tree.failed();
    assert_eq!(failed.len(), 3);
    let again = plan.rerun_failed(&failed).unwrap();
    assert_eq!(
        again.source().args,
        [
            "-m",
            "unittest",
            "pkg.test_unit",
            "-k",
            "*test_unit.TestUnit.test_errors",
            "-k",
            "*test_unit.TestUnit.test_fails",
            "-k",
            "*test_unit.TestUnit.test_sub",
        ]
    );
    let errors = by_name(&tree, "TestUnit > test_errors");
    let (console, _) = run(again.as_ref(), &mut tree, Rerun::Failed);
    assert_eq!(tree.node(errors).state, State::Passed, "{console:#?}");
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (2, 2, 1));

    let runner = runner(ID).unwrap();
    let debug = (runner.debug_one)(plan.source(), &tree.test_id(errors).unwrap()).unwrap();
    let command = debug.command(&fixture.root, None).unwrap();
    assert_eq!(
        command.args,
        ["-m", "unittest", "pkg.test_unit.TestUnit.test_errors"]
    );
    let status = std::process::Command::new(&command.program)
        .args(&command.args)
        .current_dir(&command.cwd)
        .envs(command.env.iter().cloned())
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());
    std::fs::remove_file(dir.join("mended")).unwrap();
}

/// A file pytest cannot collect is a failed row of its own, and its rerun
/// is the whole run again.
#[test]
fn a_file_that_cannot_be_collected_is_a_failed_row() {
    let Some(fixture) = fixture() else { return };
    let config = row(
        fixture,
        serde_json::json!({"type": "python-tests", "name": "bad", "targets": ["test_bad.py"],
            "workingDir": "bad"}),
    );
    let plan = plan_for(fixture, &config, Some(&fixture.cache));
    let mut tree = TestTree::new(plan.dialect());
    let (console, code) = run(plan.as_ref(), &mut tree, Rerun::All);
    assert_ne!(code, Some(0));
    assert_eq!(
        rows(&tree),
        [
            "/test_bad.py Failed".to_string(),
            format!("/test_bad.py/{FILE_ROW} Failed")
        ],
        "{console:#?}"
    );
    let row = by_name(&tree, FILE_ROW);
    assert_eq!(
        tree.failure(row).unwrap().message,
        "SyntaxError: invalid syntax"
    );
    let again = plan.rerun_failed(&tree.failed()).unwrap();
    assert_eq!(again.source(), plan.source());
}

/// Without a cache folder no reporter is written: the framework's own
/// text is read.
#[test]
fn the_frameworks_own_text_is_read_without_a_reporter() {
    let Some(fixture) = fixture() else { return };
    let _alone = alone();
    let plan = plan_for(fixture, &pytest_row(fixture), None);
    assert_eq!(
        plan.command().args,
        ["-m", "pytest", "-v", "-rA", "tests/test_math.py"]
    );
    assert!(!plan.command().env.iter().any(|(k, _)| k == "PYTHONPATH"));
    let mut tree = TestTree::new(plan.dialect());
    let (console, _) = run(plan.as_ref(), &mut tree, Rerun::All);
    let counts = tree.counts();
    assert_eq!(
        (counts.passed, counts.failed, counts.ignored),
        (4, 3, 1),
        "{console:#?} {:#?}",
        rows(&tree)
    );
    let compares = by_name(&tree, "test_compares");
    let failure = tree.failure(compares).unwrap();
    assert_eq!(failure.message, "assert 3 == 4\n +  where 3 = add(1, 2)");
    let comparison = failure.comparison.unwrap();
    assert_eq!(
        (comparison.left.as_str(), comparison.right.as_str()),
        ("4", "3")
    );
    let (_, line, _) = tree.jump(compares).unwrap();
    assert_eq!(line, line_of("pt/tests/test_math.py", "add(1, 2) == 4"));
    let words = by_name(&tree, "TestGroup > test_words");
    let comparison = tree.failure(words).unwrap().comparison.unwrap();
    assert_eq!(
        (tree.dialect().texts)(&comparison),
        ("abd".to_string(), "abc".to_string())
    );
    let adds = by_name(&tree, "test_adds");
    assert!(tree
        .node(adds)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("adding"));
    assert!(plan.fallback(&tree).is_none());
    // Its failed tests rerun in the same form.
    let again = plan.rerun_failed(&tree.failed()).unwrap();
    assert!(again.command().args.contains(&"-rA".to_string()));

    let plan = plan_for(fixture, &unittest_row(fixture), None);
    assert_eq!(
        plan.command().args,
        ["-m", "unittest", "pkg.test_unit", "-v"]
    );
    let mut tree = TestTree::new(plan.dialect());
    let (console, _) = run(plan.as_ref(), &mut tree, Rerun::All);
    let counts = tree.counts();
    assert_eq!(
        (counts.passed, counts.failed, counts.ignored),
        (1, 3, 1),
        "{console:#?} {:#?}",
        rows(&tree)
    );
    let fails = by_name(&tree, "TestUnit > test_fails");
    let failure = tree.failure(fails).unwrap();
    assert_eq!(failure.message, "AssertionError: 1 != 2");
    let comparison = failure.comparison.unwrap();
    assert_eq!(
        (comparison.left.as_str(), comparison.right.as_str()),
        ("1", "2")
    );
    let (path, line, _) = tree.jump(fails).unwrap();
    assert_eq!(
        (path, line),
        (
            fixture.root.join("ut/pkg/test_unit.py"),
            line_of("ut/pkg/test_unit.py", "assertEqual(1, 2)")
        )
    );
}

/// A reporter folder without WEEP's modules (as when Python ignores
/// `PYTHONPATH`): the run says nothing in the protocol, and the plan's
/// fallback runs it again in the framework's own text.
#[test]
fn a_reporter_that_cannot_load_falls_back_to_the_frameworks_own_text() {
    let Some(fixture) = fixture() else { return };
    let _alone = alone();
    let empty = fixture.root.join("no-reporters");
    std::fs::create_dir_all(&empty).unwrap();
    let setup = Setup {
        reporters: Some(empty),
    };
    for (config, failed) in [(pytest_row(fixture), 3), (unittest_row(fixture), 3)] {
        let source = config.command(&fixture.root, None).unwrap();
        let plan = PythonPlan::new(&source, &setup, Form::Reporter).unwrap();
        assert_eq!(plan.form, Form::Reporter);
        let mut tree = TestTree::new(plan.dialect());
        run(&plan, &mut tree, Rerun::All);
        assert!(tree.unreadable());
        assert_eq!(tree.counts().total(), 0);
        let (other, note) = plan.fallback(&tree).unwrap();
        assert!(note.contains("own report"));
        let (console, _) = run(other.as_ref(), &mut tree, Rerun::All);
        assert!(!tree.unreadable());
        assert_eq!(tree.counts().failed, failed, "{console:#?}");
    }
}

/// The gutter's rows: a test, a class, a nested class's test and a
/// parametrized test of pytest's; a test and a class of unittest's; the
/// main guard's `python` row; each run as the tool runs it.
#[test]
fn the_gutters_rows_run_their_tests_and_the_main_guard() {
    let Some(fixture) = fixture() else { return };
    let _alone = alone();
    let title = |texts: &[&str]| -> Vec<SourceTitle> {
        texts.iter().map(|t| SourceTitle::exact(t)).collect()
    };
    let test = |group: bool, texts: &[&str]| SourceTest {
        group,
        titles: title(texts),
    };
    let runner = runner(ID).unwrap();

    let path = fixture.root.join("pt/tests/test_math.py");
    let imports = vec!["os".to_string(), "pytest".to_string()];
    let source = SourceFile {
        path: &path,
        root: &fixture.root,
        imports: &imports,
    };
    let dir = (runner.claims_source)(&source).unwrap();
    assert_eq!(dir, fixture.root.join("pt"));
    let tests = [
        test(false, &["test_adds"]),
        test(true, &["TestGroup"]),
        test(false, &["TestGroup", "TestNested", "test_deep"]),
        test(false, &["test_rows"]),
    ];
    let made = (runner.from_source)(&source, &dir, &tests);
    let want: [&[&str]; 4] = [
        &["test_adds"],
        &[
            "TestGroup > TestNested > test_deep",
            "TestGroup > test_words",
        ],
        &["TestGroup > TestNested > test_deep"],
        &["test_rows[1]", "test_rows[2]"],
    ];
    for (config, want) in made.into_iter().zip(want) {
        let mut config = config.unwrap();
        assert_eq!(config.kind, "python-tests");
        assert_eq!(config.rest["targetType"], "path");
        config.environment = fixture.env.clone();
        let plan = plan_for(fixture, &config, Some(&fixture.cache));
        let mut tree = TestTree::new(plan.dialect());
        let (console, _) = run(plan.as_ref(), &mut tree, Rerun::All);
        let mut ran: Vec<String> = tree
            .tests()
            .into_iter()
            .map(|id| tree.node(id).test.as_ref().unwrap().full_name.clone())
            .collect();
        ran.sort();
        let want: Vec<String> = want.iter().map(|n| n.replace(" > ", SEPARATOR)).collect();
        assert_eq!(ran, want, "{:?} {console:#?}", plan.command().args);
    }

    let path = fixture.root.join("ut/pkg/test_unit.py");
    let imports = vec!["os".to_string(), "unittest".to_string()];
    let source = SourceFile {
        path: &path,
        root: &fixture.root,
        imports: &imports,
    };
    let dir = (runner.claims_source)(&source).unwrap();
    assert_eq!(dir, fixture.root.join("ut"));
    let tests = [
        test(false, &["TestUnit", "test_passes"]),
        test(true, &["TestUnit"]),
        test(false, &["test_loose"]),
    ];
    let made = (runner.from_source)(&source, &dir, &tests);
    // A function outside a class is no test of unittest's.
    assert!(made[2].is_none());
    let mut one = made[0].clone().unwrap();
    assert_eq!(
        one.rest["targets"],
        serde_json::json!(["pkg.test_unit.TestUnit.test_passes"])
    );
    one.environment = fixture.env.clone();
    let plan = plan_for(fixture, &one, Some(&fixture.cache));
    let mut tree = TestTree::new(plan.dialect());
    let (console, code) = run(plan.as_ref(), &mut tree, Rerun::All);
    assert_eq!(code, Some(0), "{console:#?}");
    assert_eq!(tree.counts().passed, 1);
    let mut class = made[1].clone().unwrap();
    class.environment = fixture.env.clone();
    let plan = plan_for(fixture, &class, Some(&fixture.cache));
    let mut tree = TestTree::new(plan.dialect());
    run(plan.as_ref(), &mut tree, Rerun::All);
    assert_eq!(tree.counts().total(), 5);

    // The main guard: the file run by Python in its project's folder.
    let path = fixture.root.join("pt/app/main.py");
    let imports = vec!["sys".to_string()];
    let source = SourceFile {
        path: &path,
        root: &fixture.root,
        imports: &imports,
    };
    let dir = (runner.claims_source)(&source).unwrap();
    let made = (runner.from_source)(&source, &dir, &[test(false, &[MAIN_GUARD])]);
    let mut main = made[0].clone().unwrap();
    assert_eq!(main.kind, "python");
    assert_eq!(main.name, "main.py");
    main.environment = fixture.env.clone();
    let command = main.command(&fixture.root, None).unwrap();
    assert_eq!(command.args, ["app/main.py"]);
    assert!(!is_test(&command));
    let mut process = Run::spawn(&command, || {}).unwrap();
    let mut said = Vec::new();
    let started = Instant::now();
    while !process.exited() {
        assert!(started.elapsed() < Duration::from_secs(60));
        for event in process.poll() {
            if let Event::Line(line) = event {
                said.push(line);
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(said, ["hello from main []"]);
}

// ---- the plain functions ------------------------------------------------

fn command(program: &str, args: &[&str]) -> Command {
    Command {
        program: program.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        cwd: PathBuf::from("/w"),
        env: Vec::new(),
        display: String::new(),
    }
}

#[test]
fn the_runner_takes_pytest_and_unittest_runs_however_started() {
    let of = |program: &str, args: &[&str]| invocation(&command(program, args));
    let at = |framework, module_at, args_at| {
        Some(Invocation {
            framework,
            module_at,
            args_at,
        })
    };
    use Framework::{Pytest, Unittest};
    assert_eq!(of("python", &["-m", "pytest", "x"]), at(Pytest, Some(1), 2));
    assert_eq!(of("python3", &["-u", "-mpytest"]), at(Pytest, Some(1), 2));
    assert_eq!(
        of(
            "/v/.venv/bin/python3.13",
            &["-X", "dev", "-W", "error", "-m", "unittest"]
        ),
        at(Unittest, Some(5), 6)
    );
    assert_eq!(
        of("C:\\Python\\python.exe", &["-m", "py.test"]),
        at(Pytest, Some(1), 2)
    );
    assert_eq!(of("py", &["-3", "-m", "pytest"]), at(Pytest, Some(2), 3));
    assert_eq!(of("pytest", &["-x"]), at(Pytest, None, 0));
    assert_eq!(of("/usr/bin/py.test", &[]), at(Pytest, None, 0));
    for (program, args) in [
        ("python", &["main.py", "-m", "pytest"][..]),
        ("python", &["-c", "import pytest"]),
        ("python", &["-m", "http.server"]),
        ("python", &["-m"]),
        ("python", &[]),
        ("node", &["-m", "pytest"]),
        ("pythonista", &["-m", "pytest"]),
    ] {
        assert_eq!(of(program, args), None, "{program} {args:?}");
    }
    let test = |program: &str, args: &[&str]| is_test(&command(program, args));
    assert!(test("python", &["-m", "pytest", "tests"]));
    assert!(test("python", &["-m", "unittest", "discover"]));
    assert!(!test("python", &["-m", "pytest", "--collect-only"]));
    assert!(!test("pytest", &["--pdb"]));
    assert!(!test("python", &["-m", "unittest", "-h"]));
    // A `command` row starting pytest is a test run, Python's own `-h`
    // before `-m` too.
    let row: RunConfig = serde_json::from_value(serde_json::json!(
        {"type": "command", "name": "c", "program": "python", "args": ["-B", "-m", "pytest"]}
    ))
    .unwrap();
    assert!(is_test(&row.command(Path::new("/w"), None).unwrap()));
    // No other runner takes them. A runner that takes only its own rows
    // (a pack's, which another test may have registered meanwhile) is
    // never asked about another's command, here as in the app
    // (`weep::pack::runner_claiming`).
    let claims: Vec<String> = crate::testing::runners()
        .iter()
        .filter(|r| !r.own_rows_only && (r.is_test)(&command("python", &["-m", "pytest"])))
        .map(|r| r.id.to_string())
        .collect();
    assert_eq!(claims, [ID]);
    assert!(runner(ID).is_some());
}

#[test]
fn plans_pass_weeps_reporter_or_ask_for_the_frameworks_own_text() {
    let dir = tempfile::tempdir().unwrap();
    let reporters = install_reporters(dir.path()).unwrap();
    let setup = Setup {
        reporters: Some(reporters.clone()),
    };
    let none = Setup::default();
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut source = command("python", &["-m", "pytest", "-k", "x", "tests"]);
    source.env = vec![("PYTHONPATH".into(), "/mine".into())];
    let plan = PythonPlan::new(&source, &setup, Form::Reporter).unwrap();
    assert_eq!(
        plan.command().args,
        ["-m", "pytest", "-p", "weep_pytest", "-k", "x", "tests"]
    );
    assert_eq!(
        plan.command().env,
        [(
            "PYTHONPATH".to_string(),
            format!("{}{sep}/mine", reporters.display())
        )]
    );
    // The console names the row's own command.
    assert_eq!(plan.source(), &source);
    let plan = PythonPlan::new(&command("pytest", &["tests"]), &setup, Form::Reporter).unwrap();
    assert_eq!(plan.command().args, ["-p", "weep_pytest", "tests"]);
    let plan = PythonPlan::new(&source, &none, Form::Reporter).unwrap();
    assert_eq!(plan.form, Form::Own);
    assert_eq!(
        plan.command().args,
        ["-m", "pytest", "-v", "-rA", "-k", "x", "tests"]
    );
    let unit = command("python", &["-m", "unittest", "discover", "-s", "t"]);
    let plan = PythonPlan::new(&unit, &setup, Form::Reporter).unwrap();
    assert_eq!(
        plan.command().args,
        ["-m", "weep_unittest", "discover", "-s", "t"]
    );
    let plan =
        PythonPlan::new(&command("python", &["-munittest"]), &setup, Form::Reporter).unwrap();
    assert_eq!(plan.command().args, ["-mweep_unittest"]);
    let plan = PythonPlan::new(&unit, &none, Form::Reporter).unwrap();
    assert_eq!(
        plan.command().args,
        ["-m", "unittest", "discover", "-s", "t", "-v"]
    );
    assert!(PythonPlan::new(&command("python", &["main.py"]), &setup, Form::Reporter).is_none());
}

fn test_id(suite: &str, dir: Option<&str>, name: &[&str]) -> TestId {
    TestId {
        suite: Suite {
            dir: dir.map(PathBuf::from),
            ..Suite::named(suite)
        },
        name: name.join(SEPARATOR),
    }
}

#[test]
fn failed_tests_are_named_as_each_framework_takes_them() {
    let cwd = Path::new("/w/p");
    let t = test_id("tests/test_x.py", Some("/w/p"), &["TestA", "test_m[1-a]"]);
    assert_eq!(
        node_id(&t, cwd).as_deref(),
        Some("tests/test_x.py::TestA::test_m[1-a]")
    );
    assert_eq!(
        unittest_name(&t, cwd).as_deref(),
        Some("tests.test_x.TestA.test_m[1-a]")
    );
    assert_eq!(
        unittest_pattern(&t).as_deref(),
        Some("*test_x.TestA.test_m[1-a]")
    );
    let outside = test_id("/elsewhere/t.py", Some("/w/p"), &["test_a"]);
    assert_eq!(
        node_id(&outside, cwd).as_deref(),
        Some("/elsewhere/t.py::test_a")
    );
    assert_eq!(unittest_name(&outside, cwd), None);
    let module = test_id("pkg.mod", None, &["T", "test_a"]);
    assert_eq!(
        unittest_name(&module, cwd).as_deref(),
        Some("pkg.mod.T.test_a")
    );
    assert_eq!(
        unittest_pattern(&module).as_deref(),
        Some("*pkg.mod.T.test_a")
    );
    let file_row = test_id("tests/test_x.py", None, &[FILE_ROW]);
    assert_eq!(node_id(&file_row, cwd), None);

    // pytest's targets give way to the node ids; options and their values
    // stay.
    let setup = Setup::default();
    let source = command(
        "python",
        &[
            "-m",
            "pytest",
            "tests",
            "-k",
            "a or b",
            "--tb=short",
            "-p",
            "xdist",
            "other.py",
            "-x",
        ],
    );
    let plan = PythonPlan::new(&source, &setup, Form::Reporter).unwrap();
    let failed = [
        test_id("tests/test_x.py", Some("/w"), &["test_a"]),
        test_id("tests/test_x.py", Some("/w"), &["test_a"]),
    ];
    let again = plan.rerun_failed(&failed).unwrap();
    assert_eq!(
        again.source().args,
        [
            "-m",
            "pytest",
            "-k",
            "a or b",
            "--tb=short",
            "-p",
            "xdist",
            "-x",
            "tests/test_x.py::test_a"
        ]
    );
    assert_eq!(
        again.source().display,
        "python -m pytest -k a or b --tb=short -p xdist -x tests/test_x.py::test_a"
    );
    // A file that failed as a whole: everything again.
    let again = plan
        .rerun_failed(&[test_id("tests/test_x.py", None, &[FILE_ROW])])
        .unwrap();
    assert_eq!(again.source(), &source);
    assert!(plan.rerun_failed(&[]).is_none());
    // unittest's patterns take the place of the run's own.
    let source = command(
        "python",
        &[
            "-m", "unittest", "discover", "-k", "old", "-kolder", "-s", "t",
        ],
    );
    let plan = PythonPlan::new(&source, &setup, Form::Reporter).unwrap();
    let again = plan
        .rerun_failed(&[test_id("t/test_y.py", None, &["T", "test_b"])])
        .unwrap();
    assert_eq!(
        again.source().args,
        [
            "-m",
            "unittest",
            "discover",
            "-s",
            "t",
            "-k",
            "*test_y.T.test_b"
        ]
    );
    assert_eq!(
        without_targets(&[
            "a".into(),
            "-m".into(),
            "slow".into(),
            "--lf".into(),
            "b".into()
        ]),
        ["-m", "slow", "--lf"]
    );
}

#[test]
fn node_ids_split_outside_a_parametrized_ids_brackets() {
    let (file, parts) = split_node_id("tests/test_x.py::TestA::test_m[a::b-1]");
    assert_eq!(file, "tests/test_x.py");
    assert_eq!(parts, ["TestA", "test_m[a::b-1]"]);
    assert_eq!(split_node_id("x.py").1, Vec::<String>::new());
    assert_eq!(
        result_line("tests/test_x.py::TestA::test_m[a b] PASSED          [ 50%]"),
        Some((
            "tests/test_x.py::TestA::test_m[a b]".to_string(),
            Outcome::Passed,
            None
        ))
    );
    assert_eq!(
        result_line("t.py::test_s SKIPPED (not today)          [ 60%]"),
        Some((
            "t.py::test_s".to_string(),
            Outcome::Ignored,
            Some("not today".to_string())
        ))
    );
    assert_eq!(
        result_line("t.py::test_x XFAIL (flaky)"),
        Some((
            "t.py::test_x".to_string(),
            Outcome::Ignored,
            Some("expected to fail: flaky".to_string())
        ))
    );
    assert_eq!(
        result_line("t.py::test_e ERROR").map(|r| r.1),
        Some(Outcome::Failed)
    );
    // The short summary's lines, a test's own words, a bare line.
    assert_eq!(result_line("PASSED t.py::test_a"), None);
    assert_eq!(result_line("it PASSED"), None);
    assert_eq!(result_line("t.py::test_a "), None);
}

#[test]
fn a_failures_place_message_and_sides_are_read_from_the_text() {
    let pytest = "    def test_compares():\n>       assert add(1, 2) == 4\nE       assert 3 == 4\nE        +  where 3 = add(1, 2)\n\ntests/test_math.py:14: AssertionError\n";
    let f = fallback::failure(pytest, None).unwrap();
    assert_eq!(f.message, "assert 3 == 4\n +  where 3 = add(1, 2)");
    assert_eq!(
        f.location.map(|l| (l.path, l.line)),
        Some(("tests/test_math.py".to_string(), 14))
    );
    let c = f.comparison.unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("4", "3"));
    // A helper's place comes after the test's own.
    let deeper =
        "tests/test_a.py:5: in test_a\n    helper()\nlib/h.py:2: in helper\nE   ValueError: x\n";
    let f = fallback::failure(deeper, None).unwrap();
    assert_eq!(f.location.unwrap().line, 5);
    let unit = "FAIL: test_fails (pkg.T.test_fails)\nTraceback (most recent call last):\n  File \"/w/pkg/t.py\", line 10, in test_fails\n    self.assertEqual('a\\nb', 'a\\nc')\n    ~~~~~~~~~~~~~~~~^^^^^^\nAssertionError: 'a\\nb' != 'a\\nc'\n  a\n- b\n+ c\n\nStdout:\nprinted\n";
    let f = fallback::failure(unit, None).unwrap();
    assert_eq!(
        f.location.map(|l| (l.path, l.line)),
        Some(("/w/pkg/t.py".to_string(), 10))
    );
    assert!(
        f.message
            .starts_with("AssertionError: 'a\\nb' != 'a\\nc'\n"),
        "{}",
        f.message
    );
    assert!(!f.message.contains("printed"));
    let c = f.comparison.unwrap();
    assert_eq!(
        (DIALECT.texts)(&c),
        ("a\nb".to_string(), "a\nc".to_string())
    );
    assert_eq!(fallback::failure("", None), None);
    assert_eq!(fallback::failure("", Some("why")).unwrap().message, "why");

    // The sides, by each framework's own words.
    let s = |m: &str| sides(m);
    let pair = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    assert_eq!(s("assert 3 == 4"), pair("4", "3"));
    assert_eq!(
        s("AssertionError: assert {'a': 1, 'b': [1, 2]} == {'a': 1}"),
        pair("{'a': 1}", "{'a': 1, 'b': [1, 2]}")
    );
    assert_eq!(s("assert 'x == y' == 'z'"), pair("'z'", "'x == y'"));
    assert_eq!(s("AssertionError: 1 != 2"), pair("1", "2"));
    assert_eq!(s("AssertionError: 1 != 2 : the sum"), pair("1", "2"));
    assert_eq!(
        s("AssertionError: Lists differ: [1, 2] != [1, 3]"),
        pair("[1, 2]", "[1, 3]")
    );
    assert_eq!(s("assert [1, 2, ...] == [1, 3]"), None);
    assert_eq!(s("assert x > 1"), None);
    assert_eq!(s("ValueError: boom"), None);
    assert_eq!(split_top("a == b == c", " == "), None);
    assert_eq!(
        split_top("f(a == b) == c", " == "),
        Some(("f(a == b)", "c"))
    );
    assert_eq!(
        unquoted("'it\\'s\\t\\x41\\u00e9'").as_deref(),
        Some("it's\tA\u{e9}")
    );
    assert_eq!(unquoted("\"a\"").as_deref(), Some("a"));
    assert_eq!(unquoted("3"), None);
    assert_eq!(unquoted("'a' + 'b'"), None);
    assert_eq!(unquoted("'"), None);
}

fn feed_all(reader: &mut dyn Reader, stream: Stream, text: &str) -> Vec<TestEvent> {
    let mut out = Vec::new();
    for line in text.lines() {
        out.extend(reader.feed(stream, line));
    }
    out.extend(reader.finish());
    out
}

fn results(events: &[TestEvent]) -> Vec<(String, Outcome)> {
    events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Finished { name, outcome, .. } => Some((name.clone(), *outcome)),
            _ => None,
        })
        .collect()
}

const PYTEST_TEXT: &str =
    "============================= test session starts ==============================
platform linux -- Python 3.13.18, pytest-9.0.3, pluggy-1.6.0
rootdir: /w/p
configfile: pyproject.toml
collecting ... collected 5 items

tests/test_x.py::test_adds PASSED                                        [ 20%]
tests/test_x.py::test_compares FAILED                                    [ 40%]
tests/test_x.py::TestA::test_sub \x1b[32mPASSED\x1b[0m                   [ 60%]
tests/test_x.py::test_s SKIPPED (not today)                              [ 80%]
tests/test_x.py::test_e ERROR                                            [100%]

==================================== ERRORS ====================================
_________________________ ERROR at setup of test_e _________________________
    @pytest.fixture
E       RuntimeError: no fixture
tests/test_x.py:3: RuntimeError
________________________ ERROR collecting tests/test_bad.py ________________________
E   SyntaxError: invalid syntax
=================================== FAILURES ===================================
________________________________ test_compares _________________________________

    def test_compares():
>       assert 3 == 4
E       assert 3 == 4

tests/test_x.py:9: AssertionError
__________________________ TestA.test_sub (i=2) ___________________________
E   AssertionError: 2 not less than 2
tests/test_x.py:20: AssertionError
==================================== PASSES ====================================
__________________________________ test_adds ___________________________________
----------------------------- Captured stdout call -----------------------------
adding
=========================== short test summary info ============================
PASSED tests/test_x.py::test_adds
FAILED tests/test_x.py::test_compares - assert 3 == 4
==================== 1 failed, 2 passed, 1 skipped, 1 error in 0.03s ====================
";

#[test]
fn pytests_own_text_is_read_test_by_test() {
    let mut reader = fallback::PytestReader::new(PathBuf::from("/w/p/sub"));
    let events = feed_all(&mut reader, Stream::Stdout, PYTEST_TEXT);
    let sep = SEPARATOR;
    assert_eq!(
        results(&events),
        [
            ("test_adds".to_string(), Outcome::Passed),
            ("test_compares".to_string(), Outcome::Failed),
            (format!("TestA{sep}test_sub"), Outcome::Passed),
            ("test_s".to_string(), Outcome::Ignored),
            ("test_e".to_string(), Outcome::Failed),
            (FILE_ROW.to_string(), Outcome::Failed),
            // Its subtest failed: so did it.
            (format!("TestA{sep}test_sub"), Outcome::Failed),
        ]
    );
    // Node ids are the rootdir's; a suite's name is the run's folder's.
    let suites: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Suite { info, .. } => Some(info.name.clone()),
            _ => None,
        })
        .collect();
    let rootdir = Path::new("/w/p");
    let suite = |file: &str| rootdir.join(file).display().to_string();
    assert_eq!(
        suites,
        [suite("tests/test_x.py"), suite("tests/test_bad.py")]
    );
    let output = |name: &str| -> String {
        events
            .iter()
            .filter_map(|e| match e {
                TestEvent::Output { name: n, text, .. } if n == name => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    assert!(output("test_adds").contains("adding"));
    assert!(output("test_compares").contains("tests/test_x.py:9: AssertionError"));
    assert!(output("test_e").contains("no fixture"));
    assert!(output(FILE_ROW).contains("SyntaxError"));
    assert!(events.iter().any(|e| matches!(
        e,
        TestEvent::Finished { message: Some(m), .. } if m == "not today"
    )));
    // The result lines are not the console's; everything else is.
    let console: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Text { line, .. } => Some(line.as_str()),
            _ => None,
        })
        .collect();
    assert!(!console.iter().any(|l| l.contains("PASSED   ")));
    assert!(console.contains(&"rootdir: /w/p"));
}

const UNITTEST_TEXT: &str = "test_error (pkg.test_u.TestU.test_error) ... ERROR
test_fails (pkg.test_u.TestU.test_fails) ... FAIL
test_skip (pkg.test_u.TestU.test_skip) ... skipped 'later'
test_sub (pkg.test_u.TestU.test_sub) ...
  test_sub (pkg.test_u.TestU.test_sub) (i=2) ... FAIL
setUpClass (pkg.test_u.TestBroken) ... ERROR
test_documented (pkg.test_u.TestDoc.test_documented)
Says what it does. ... ok
test_missing (unittest.loader._FailedTest.test_missing) ... ERROR
test_old (other.TestO) ... expected failure

======================================================================
ERROR: test_error (pkg.test_u.TestU.test_error)
----------------------------------------------------------------------
Traceback (most recent call last):
  File \"/w/pkg/test_u.py\", line 20, in test_error
    raise KeyError(\"k\")
KeyError: 'k'

======================================================================
FAIL: test_sub (pkg.test_u.TestU.test_sub) (i=2)
----------------------------------------------------------------------
Traceback (most recent call last):
  File \"/w/pkg/test_u.py\", line 25, in test_sub
    self.assertLess(i, 2)
AssertionError: 2 not less than 2

----------------------------------------------------------------------
Ran 8 tests in 0.002s

FAILED (failures=2, errors=3, skipped=1)
";

#[test]
fn unittests_own_text_is_read_test_by_test() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("pkg")).unwrap();
    std::fs::write(dir.path().join("pkg/test_u.py"), "").unwrap();
    let mut reader = fallback::UnittestReader::new(dir.path().to_path_buf());
    let events = feed_all(&mut reader, Stream::Stderr, UNITTEST_TEXT);
    let sep = SEPARATOR;
    assert_eq!(
        results(&events),
        [
            (format!("TestU{sep}test_error"), Outcome::Failed),
            (format!("TestU{sep}test_fails"), Outcome::Failed),
            (format!("TestU{sep}test_skip"), Outcome::Ignored),
            (format!("TestU{sep}test_sub"), Outcome::Failed),
            (format!("{FILE_ROW} setUpClass"), Outcome::Failed),
            (format!("TestDoc{sep}test_documented"), Outcome::Passed),
            (FILE_ROW.to_string(), Outcome::Failed),
            (format!("TestO{sep}test_old"), Outcome::Ignored),
        ]
    );
    let suites: Vec<String> = events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Suite { info, .. } => Some(info.name.clone()),
            _ => None,
        })
        .collect();
    // A file below the run's folder, else the module's name.
    assert_eq!(suites, ["pkg/test_u.py", "test_missing", "other"]);
    let sub_output: String = events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Output { name, text, .. } if name.ends_with("test_sub") => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect();
    assert!(sub_output.starts_with("FAIL: test_sub"));
    let f = fallback::failure(&sub_output, None).unwrap();
    assert_eq!(f.message, "AssertionError: 2 not less than 2");
    assert!(events.iter().any(|e| matches!(
        e,
        TestEvent::Finished { message: Some(m), .. } if m == "later"
    )));
    let console: Vec<&str> = events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Text { line, .. } => Some(line.as_str()),
            _ => None,
        })
        .collect();
    assert!(console.contains(&"Ran 8 tests in 0.002s"));
}

#[test]
fn the_project_and_its_framework_are_read_from_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let write = |path: &str, text: &str| {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    write("a/pyproject.toml", "[project]\nname = \"a\"\n");
    write("b/setup.cfg", "[metadata]\n\n[tool:pytest]\naddopts = -q\n");
    write("c/tox.ini", "[tox]\n[pytest]\n");
    write("d/pytest.ini", "");
    write("e/pyproject.toml", "[tool.pytest.ini_options]\n");
    write("f/setup.py", "");
    write("f/tests/conftest.py", "");
    write("g/pyproject.toml", "  [tool.pytest]\n");
    assert_eq!(
        project_dir(&root.join("a/x/y/test_t.py"), root),
        root.join("a")
    );
    assert_eq!(project_dir(&root.join("lone/test_t.py"), root), root);
    // Nothing above the workspace's root is read.
    assert_eq!(
        project_dir(&root.join("a/test_t.py"), &root.join("a/x")),
        root.join("a")
    );
    assert!(!configures_pytest(&root.join("a")));
    for configured in ["b", "c", "d", "e", "g"] {
        assert!(configures_pytest(&root.join(configured)), "{configured}");
    }
    let of = |path: &str, imports: &[&str]| {
        let imports: Vec<String> = imports.iter().map(|i| i.to_string()).collect();
        let path = root.join(path);
        let file = SourceFile {
            path: &path,
            root,
            imports: &imports,
        };
        let dir = project_dir(&path, root);
        framework_of(&file, &dir)
    };
    use Framework::{Pytest, Unittest};
    assert_eq!(of("a/test_t.py", &["unittest"]), Unittest);
    assert_eq!(of("a/test_t.py", &["unittest.case"]), Unittest);
    assert_eq!(of("a/test_t.py", &["unittest.mock"]), Pytest);
    assert_eq!(of("a/test_t.py", &["unittest", "pytest"]), Pytest);
    assert_eq!(of("a/test_t.py", &[]), Pytest);
    assert_eq!(of("d/test_t.py", &["unittest"]), Pytest);
    // A `conftest.py` between the file and its project.
    assert_eq!(of("f/tests/test_t.py", &["unittest"]), Pytest);
    assert_eq!(of("f/other/test_t.py", &["unittest"]), Unittest);

    let claims = |path: &str| {
        let path = root.join(path);
        let file = SourceFile {
            path: &path,
            root,
            imports: &[],
        };
        claims_source(&file)
    };
    assert_eq!(claims("a/x/test_t.py"), Some(root.join("a")));
    assert_eq!(claims("a/x/test_t.PY"), Some(root.join("a")));
    assert_eq!(claims("a/x/test_t.pyi"), None);
    assert_eq!(claims("a/x/test.js"), None);
}

#[test]
fn a_files_tests_become_rows_of_its_framework() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("p/pkg")).unwrap();
    std::fs::write(root.join("p/setup.py"), "").unwrap();
    let path = root.join("p/pkg/test_x.py");
    let project = root.join("p");
    let rows = |imports: &[&str], tests: &[SourceTest]| -> Vec<Option<serde_json::Value>> {
        let imports: Vec<String> = imports.iter().map(|i| i.to_string()).collect();
        let file = SourceFile {
            path: &path,
            root,
            imports: &imports,
        };
        from_source(&file, &project, tests)
            .into_iter()
            .map(|r| {
                r.map(|r| {
                    let mut v = serde_json::to_value(&r).unwrap();
                    v.as_object_mut().unwrap().remove("workingDir");
                    assert_eq!(r.working_dir.as_deref(), project.to_str());
                    v
                })
            })
            .collect()
    };
    let test = |group: bool, texts: &[&str]| SourceTest {
        group,
        titles: texts.iter().map(|t| SourceTitle::exact(t)).collect(),
    };
    let tests = [
        test(false, &["test_a"]),
        test(true, &["TestA"]),
        test(false, &["TestA", "Inner", "test_b"]),
        test(false, &[MAIN_GUARD]),
    ];
    let main = serde_json::json!({"name": "test_x.py", "type": "python", "file": "pkg/test_x.py"});
    assert_eq!(
        rows(&[], &tests),
        [
            Some(serde_json::json!({"name": "test_a", "type": "python-tests",
                "targets": ["pkg/test_x.py::test_a"], "targetType": "path", "testFramework": "pytest"})),
            Some(serde_json::json!({"name": "TestA", "type": "python-tests",
                "targets": ["pkg/test_x.py::TestA"], "targetType": "path", "testFramework": "pytest"})),
            Some(serde_json::json!({"name": "test_b", "type": "python-tests",
                "targets": ["pkg/test_x.py::TestA::Inner::test_b"], "targetType": "path",
                "testFramework": "pytest"})),
            Some(main.clone()),
        ]
    );
    assert_eq!(
        rows(&["unittest"], &tests),
        [
            None,
            Some(serde_json::json!({"name": "TestA", "type": "python-tests",
                "targets": ["pkg.test_x.TestA"], "targetType": "module", "testFramework": "unittest"})),
            Some(serde_json::json!({"name": "test_b", "type": "python-tests",
                "targets": ["pkg.test_x.TestA.Inner.test_b"], "targetType": "module",
                "testFramework": "unittest"})),
            Some(main),
        ]
    );
}

#[test]
fn the_reporters_are_written_once_and_whole() {
    let dir = tempfile::tempdir().unwrap();
    let folder = install_reporters(dir.path()).unwrap();
    assert_eq!(folder, dir.path().join("test-reporters"));
    for (name, text) in REPORTERS {
        assert_eq!(std::fs::read_to_string(folder.join(name)).unwrap(), text);
        // WEEP's own, and each says so.
        assert!(text.contains("WEEP's"), "{name}");
    }
    // Beside the web pack's, in the same folder.
    crate::testing::web::install_reporters(dir.path()).unwrap();
    install_reporters(dir.path()).unwrap();
    assert_eq!(
        std::fs::read_dir(&folder).unwrap().count(),
        REPORTERS.len() + crate::testing::web::REPORTERS.len()
    );
    let setup = (PYTHON_TESTS.setup)(Some(dir.path()), None, &command("python", &[]));
    assert_eq!(
        setup.get::<Setup>().unwrap().reporters.as_deref(),
        Some(folder.as_path())
    );
    let setup = (PYTHON_TESTS.setup)(None, None, &command("python", &[]));
    assert_eq!(setup.get::<Setup>().unwrap().reporters, None);
}
