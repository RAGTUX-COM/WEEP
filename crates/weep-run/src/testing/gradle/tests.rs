//! The Gradle runner through the seam: its commands' arguments, its reader
//! on runs captured from Gradle 8.14.4 on OpenJDK 21.0.13 with WEEP's init
//! script (`fixtures/`, the project's folder written `@DIR@`): JUnit 5.11.4,
//! JUnit 4.13.2, TestNG 7.10.2, Kotlin 2.1.21's `kotlin.test`, and two
//! projects of one build; and runs of the real Gradle.
//!
//! The real runs need the frameworks' jars, which Gradle fetches: they
//! run only where `WEEP_TEST_GRADLE_USER_HOME` names a Gradle user home
//! that holds them already (primed once by a run of each fixture project
//! with the network), and then run `--offline`, with every JVM's home in
//! a temporary folder; without it, or without `gradle` and `java` on
//! `PATH`, they skip with a message.

use super::*;
use crate::testing::{NodeId, Rerun, State};
use std::io::BufRead;

const JUNIT5: &str = include_str!("fixtures/junit5.txt");
const JUNIT4: &str = include_str!("fixtures/junit4.txt");
const TESTNG: &str = include_str!("fixtures/testng.txt");
const KOTLIN: &str = include_str!("fixtures/kotlin.txt");
const MULTI: &str = include_str!("fixtures/multi.txt");

/// The JUnit 5 fixture's test class.
pub(crate) const CALC_TEST: &str = r#"package demo;

import static org.junit.jupiter.api.Assertions.assertEquals;

import org.junit.jupiter.api.Disabled;
import org.junit.jupiter.api.DisplayName;
import org.junit.jupiter.api.Nested;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.params.ParameterizedTest;
import org.junit.jupiter.params.provider.ValueSource;

class CalcTest {
    @Test
    void doubles() {
        System.out.println("doubling 2");
        assertEquals(4, Calc.twice(2));
    }

    @Test
    void halves() {
        assertEquals(3, Calc.half(4), "half of four");
    }

    @Test
    @DisplayName("strings differ")
    void strings() {
        assertEquals("hello world", "hello there");
    }

    @Test
    @Disabled("not yet")
    void later() {}

    @ParameterizedTest
    @ValueSource(ints = {1, 2, 3})
    void positive(int x) {
        assertEquals(x, Calc.half(Calc.twice(x)) + (x == 2 ? 1 : 0));
    }

    @Nested
    class Negative {
        @Test
        void halvesDown() {
            assertEquals(-2, Calc.half(-4));
        }
    }

    @Test
    void throwsOne() {
        throw new IllegalStateException("boom");
    }
}
"#;

/// The fixtures' class under test.
pub(crate) const CALC: &str = r#"package demo;

public class Calc {
    public static int twice(int x) {
        return x * 2;
    }

    public static int half(int x) {
        if (x < 0) {
            return -(-x / 2);
        }
        return x / 2;
    }
}
"#;

pub(crate) const JUNIT5_BUILD: &str = r#"plugins { id 'java' }
repositories { mavenCentral() }
dependencies {
    testImplementation platform('org.junit:junit-bom:5.11.4')
    testImplementation 'org.junit.jupiter:junit-jupiter'
    testImplementation 'org.junit.jupiter:junit-jupiter-params'
    testRuntimeOnly 'org.junit.platform:junit-platform-launcher'
}
test { useJUnitPlatform() }
"#;

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// The JUnit 5 project: its build and sources.
pub(crate) fn junit5_project(dir: &Path) {
    write(
        dir,
        &[
            ("settings.gradle", "rootProject.name = 'g5'\n"),
            ("build.gradle", JUNIT5_BUILD),
            ("src/main/java/demo/Calc.java", CALC),
            ("src/test/java/demo/CalcTest.java", CALC_TEST),
        ],
    );
}

fn command(args: &[&str], cwd: &Path) -> Command {
    Command {
        program: "gradle".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env: Vec::new(),
        display: String::new(),
    }
}

/// A captured run read into a tree, the project's folder `dir`.
fn read(text: &str, dir: &Path) -> (TestTree, GradlePlan) {
    let plan = GradlePlan::new(&command(&["test"], dir), None);
    let mut tree = TestTree::new(plan.dialect());
    let mut reader = plan.reader();
    tree.begin_run(Rerun::All);
    // The folder as the script's JSON writes it (Windows' `\` escaped).
    let dir = serde_json::to_string(&dir.display().to_string()).unwrap();
    let dir = &dir[1..dir.len() - 1];
    for line in text.replace("@DIR@", dir).lines() {
        for event in reader.feed(Stream::Stdout, line) {
            tree.apply(&event);
        }
    }
    for event in reader.finish() {
        tree.apply(&event);
    }
    tree.finish_run(true);
    (tree, plan)
}

/// The tree's rows, indented by depth, with their states.
pub(crate) fn rows(tree: &TestTree) -> Vec<String> {
    fn walk(tree: &TestTree, id: NodeId, depth: usize, out: &mut Vec<String>) {
        for child in tree.children(id) {
            let node = tree.node(*child);
            out.push(format!(
                "{}{} {:?}",
                "  ".repeat(depth),
                node.name,
                node.state
            ));
            walk(tree, *child, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    walk(tree, tree.root(), 0, &mut out);
    out
}

/// The test node whose full name is `full`.
pub(crate) fn test_node(tree: &TestTree, full: &str) -> NodeId {
    fn walk(tree: &TestTree, id: NodeId, full: &str) -> Option<NodeId> {
        for child in tree.children(id) {
            let node = tree.node(*child);
            if node.test.as_ref().is_some_and(|t| t.full_name == full) {
                return Some(*child);
            }
            if let Some(found) = walk(tree, *child, full) {
                return Some(found);
            }
        }
        None
    }
    walk(tree, tree.root(), full).unwrap_or_else(|| panic!("no test {full}"))
}

#[test]
fn the_runner_is_found_by_the_tables_name_and_takes_gradle_test_tasks() {
    assert_eq!(
        crate::testing::runner(ID).map(|r| r.id.to_string()),
        Some(ID.to_string())
    );
    let w = Path::new("/w");
    assert!(is_test(&command(&["test"], w)));
    assert!(is_test(&command(
        &["clean", ":app:test", "--tests", "demo.A"],
        w
    )));
    assert!(is_test(&command(&["integrationTest"], w)));
    assert!(is_test(&Command {
        program: "/w/gradlew".into(),
        ..command(&["test"], w)
    }));
    assert!(is_test(&Command {
        program: "C:\\w\\gradlew.bat".into(),
        ..command(&["test"], w)
    }));
    for not in [
        &["build"][..],
        &["cleanTest"],
        &["compileTestJava"],
        &["jacocoTestReport"],
        &["test", "--dry-run"],
        &["tasks", "--all"],
        &["help", "--task", "test"],
        // A task option's value is no task.
        &["run", "-x", "test"],
    ] {
        assert!(!is_test(&command(not, w)), "{not:?}");
    }
    assert!(!is_test(&Command {
        program: "mvn".into(),
        ..command(&["test"], w)
    }));
    let parts = parts(&[
        "-p".into(),
        "sub".into(),
        "test".into(),
        "--tests".into(),
        "a.B".into(),
    ]);
    assert_eq!(parts.tasks, ["test"]);
    assert_eq!(parts.options, [vec!["-p", "sub"], vec!["--tests", "a.B"]]);
}

#[test]
fn the_plan_runs_the_command_with_weeps_script_plain_and_continuing() {
    let w = Path::new("/w");
    let script = Path::new("/cache/test-reports/weep-gradle-tests.gradle");
    let plan = GradlePlan::new(&command(&["test", "--offline"], w), Some(script));
    assert_eq!(
        plan.command().args,
        [
            "test",
            "--offline",
            "--init-script",
            "/cache/test-reports/weep-gradle-tests.gradle",
            "--console=plain",
            "--continue"
        ]
    );
    assert_eq!(plan.source().args, ["test", "--offline"]);
    assert!(plan
        .command()
        .display
        .starts_with("gradle test --offline --init-script"));
    // The user's own console and `--continue` are kept.
    assert_eq!(
        run_args(
            &["test".into(), "--console=rich".into(), "--continue".into()],
            None
        ),
        ["test", "--console=rich", "--continue"]
    );
}

#[test]
fn the_init_script_is_written_into_weeps_cache_once_whole() {
    let dir = tempfile::tempdir().unwrap();
    let prepared = (GRADLE_TEST.setup)(Some(dir.path()), None, &command(&["test"], dir.path()));
    let setup = prepared.get::<Setup>().unwrap();
    let script = setup.script.clone().unwrap();
    assert_eq!(
        script,
        dir.path().join("test-reports/weep-gradle-tests.gradle")
    );
    assert_eq!(std::fs::read_to_string(&script).unwrap(), INIT_SCRIPT);
    // Written again only when it differs.
    std::fs::write(&script, "old").unwrap();
    assert_eq!(
        write_script(&dir.path().join("test-reports")),
        Some(script.clone())
    );
    assert_eq!(std::fs::read_to_string(&script).unwrap(), INIT_SCRIPT);
    let plan = (GRADLE_TEST.plan)(&command(&["test"], dir.path()), &prepared).unwrap();
    assert!(plan.command().args.contains(&script.display().to_string()));
    assert!((GRADLE_TEST.plan)(&command(&["build"], dir.path()), &prepared).is_none());
    // Nothing but the folder it was given.
    let names: Vec<_> = std::fs::read_dir(dir.path().join("test-reports"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["weep-gradle-tests.gradle"]);
}

#[test]
fn a_junit5_run_is_its_classes_nested_classes_and_invocations_with_display_names() {
    let dir = tempfile::tempdir().unwrap();
    junit5_project(dir.path());
    let (tree, _) = read(JUNIT5, dir.path());
    assert_eq!(
        rows(&tree),
        [
            // The test task's row (the tool leaves a lone one out), the
            // class, groups before tests.
            ":test Failed",
            "  CalcTest Failed",
            "    Negative Passed",
            "      halvesDown() Passed",
            "    positive(int) Failed",
            "      [1] 1 Passed",
            "      [2] 2 Failed",
            "      [3] 3 Passed",
            "    doubles() Passed",
            "    halves() Failed",
            "    later() Ignored",
            "    strings differ Failed",
            "    throwsOne() Failed",
        ]
    );
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (4, 4, 1));

    // A failure's two sides, its words and its place in the test's file.
    let file = dir.path().join("src/test/java/demo/CalcTest.java");
    let halves = tree
        .failure(test_node(&tree, "demo.CalcTest#halves()"))
        .unwrap();
    let c = halves.comparison.clone().unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
    assert_eq!(c.message.as_deref(), Some("half of four"));
    let at = halves.location.unwrap();
    assert_eq!((Path::new(&at.path), at.line), (file.as_path(), 21));
    // Its pane's text: the trace.
    let pane = &tree
        .node(test_node(&tree, "demo.CalcTest#halves()"))
        .test
        .as_ref()
        .unwrap()
        .output;
    assert!(
        pane.starts_with("org.opentest4j.AssertionFailedError: half of four"),
        "{pane}"
    );
    assert!(pane.contains("at demo.CalcTest.halves(CalcTest.java:21)"));
    let boom = tree
        .failure(test_node(&tree, "demo.CalcTest#throwsOne()"))
        .unwrap();
    assert_eq!(boom.message, "java.lang.IllegalStateException: boom");
    assert!(boom.comparison.is_none());
    assert_eq!(boom.location.unwrap().line, 50);
    let strings = tree
        .failure(test_node(&tree, "demo.CalcTest#strings()"))
        .unwrap();
    assert_eq!(strings.comparison.unwrap().right, "hello there");

    // Each test's place, its output, its time.
    let doubles = tree.node(test_node(&tree, "demo.CalcTest#doubles()"));
    let data = doubles.test.as_ref().unwrap();
    assert_eq!(data.output, "doubling 2\n");
    let at = data.location.as_ref().unwrap();
    assert_eq!((at.line, at.column), (14, 10));
    let down = tree.node(test_node(&tree, "demo.CalcTest$Negative#halvesDown()"));
    assert_eq!(
        down.test.as_ref().unwrap().location.as_ref().unwrap().line,
        43
    );
    assert!(doubles.duration.is_some());
    assert_eq!(
        tree.node(test_node(&tree, "demo.CalcTest#later()")).state,
        State::Ignored
    );
}

#[test]
fn rerun_failed_names_each_test_by_class_and_method_in_its_task() {
    let dir = tempfile::tempdir().unwrap();
    junit5_project(dir.path());
    let (tree, plan) = read(JUNIT5, dir.path());
    let failed = tree.failed();
    assert_eq!(failed.len(), 4);
    let again = plan.rerun_failed(&failed).unwrap();
    assert_eq!(
        again.source().args,
        [
            ":test",
            "--tests",
            "demo.CalcTest.positive",
            "--tests",
            "demo.CalcTest.halves",
            "--tests",
            "demo.CalcTest.strings",
            "--tests",
            "demo.CalcTest.throwsOne"
        ]
    );
    assert!(again
        .command()
        .args
        .ends_with(&["--console=plain".into(), "--continue".into()]));
    // The rerun's rows keep their display names.
    assert_eq!(
        (again.dialect().path)("demo.CalcTest#strings()").leaf,
        "strings differ"
    );
    // The source's own options stay, its filters and tasks give way.
    let source: Vec<String> = ["clean", "test", "--offline", "--tests", "demo.Old", "-Pa=b"]
        .map(String::from)
        .to_vec();
    let one = TestId {
        suite: Suite {
            above: vec![":app:test".into()],
            ..Suite::named("demo.A")
        },
        name: "demo.A$B#m()".into(),
    };
    let class = TestId {
        suite: Suite::named("demo.C"),
        name: format!("demo.C#{CLASS_FAILED}"),
    };
    assert_eq!(
        rerun_args(&source, &[one, class]).unwrap(),
        [
            ":app:test",
            "test",
            "--offline",
            "-Pa=b",
            "--tests",
            "demo.A$B.m",
            "--tests",
            "demo.C"
        ]
    );
    assert!(rerun_args(&source, &[]).is_none());
    assert!(GRADLE_TEST.reruns_failed && plan.reruns_failed());
    assert!(plan.list().is_none());
}

/// Rung 4 through the seam (the join): one test as a `gradle` row the
/// debugger starts, the run's line narrowed as a rerun is; a wrapper
/// started through `sh` is not one of its words.
#[test]
fn debug_one_is_a_gradle_row_of_the_one_test() {
    let origin = Command {
        program: "sh".into(),
        args: ["/w/gradlew", "test", "--offline"]
            .map(String::from)
            .to_vec(),
        cwd: "/w/app".into(),
        env: vec![("K".into(), "V".into())],
        display: String::new(),
    };
    assert!(is_test(&origin));
    let test = TestId {
        suite: Suite {
            above: vec![":app:test".into()],
            ..Suite::named("demo.A")
        },
        name: "demo.A$B#m()".into(),
    };
    let row = (GRADLE_TEST.debug_one)(&origin, &test).unwrap();
    assert_eq!((row.kind.as_str(), row.name.as_str()), ("gradle", "B.m"));
    assert_eq!(row.rest["tasks"], serde_json::json!([":app:test"]));
    assert_eq!(row.args, ["--offline", "--tests", "demo.A$B.m"]);
    assert_eq!(row.working_dir.as_deref(), Some("/w/app"));
    assert_eq!(row.environment.get("K").map(String::as_str), Some("V"));
    // A rerun keeps the shell before the wrapper.
    let plan = (GRADLE_TEST.plan)(&origin, &Prepared::nothing()).unwrap();
    let again = plan.rerun_failed(&[test]).unwrap();
    assert_eq!(again.command().program, "sh");
    assert_eq!(again.command().args[..2], ["/w/gradlew", ":app:test"]);
}

#[test]
fn junit4_testng_and_kotlin_runs_read_alike() {
    let dir = tempfile::tempdir().unwrap();
    let (tree, _) = read(JUNIT4, dir.path());
    assert_eq!(
        rows(&tree),
        [
            ":test Failed",
            "  CalcTest Failed",
            "    Many Failed",
            "      roundTrip[0] Passed",
            "      roundTrip[1] Failed",
            "    doubles Passed",
            "    halves Failed",
            "    later Ignored",
            "    strings Failed",
        ]
    );
    // JUnit 4's ComparisonFailure gives its sides; a plain assertion's
    // message does.
    let strings = tree
        .failure(test_node(&tree, "demo.CalcTest#strings"))
        .unwrap();
    assert_eq!(strings.comparison.unwrap().left, "hello world");
    let halves = tree
        .failure(test_node(&tree, "demo.CalcTest#halves"))
        .unwrap();
    let c = halves.comparison.unwrap();
    assert_eq!(
        (c.left.as_str(), c.message.as_deref()),
        ("3", Some("half of four"))
    );

    let (tree, _) = read(TESTNG, dir.path());
    assert_eq!(
        rows(&tree),
        [
            ":test Failed",
            "  CalcTest Failed",
            "    doubles Passed",
            "    halves Failed",
            "    roundTrip[0](1) Passed",
            "    roundTrip[1](2) Passed",
        ]
    );
    let c = tree
        .failure(test_node(&tree, "demo.CalcTest#halves"))
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));

    // Kotlin: a name in backticks; its class in a file of another name.
    write(
        dir.path(),
        &[(
            "src/test/kotlin/demo/CalcTests.kt",
            "package demo\n\nimport kotlin.test.Test\nimport kotlin.test.assertEquals\n\nclass CalcTest {\n    @Test\n    fun `doubles two`() {\n        assertEquals(4, twice(2))\n    }\n\n    @Test\n    fun halves() {\n        assertEquals(3, twice(2) / 2)\n    }\n}\n",
        )],
    );
    let (tree, _) = read(KOTLIN, dir.path());
    assert_eq!(
        rows(&tree),
        [
            ":test Failed",
            "  CalcTest Failed",
            "    doubles two() Passed",
            "    halves() Failed"
        ]
    );
    let node = tree.node(test_node(&tree, "demo.CalcTest#doubles two()"));
    assert_eq!(
        node.test.as_ref().unwrap().location.as_ref().unwrap().line,
        8
    );
    let at = tree
        .failure(test_node(&tree, "demo.CalcTest#halves()"))
        .unwrap()
        .location
        .unwrap();
    assert!(at.path.ends_with("CalcTests.kt") && at.line == 14, "{at:?}");
}

#[test]
fn two_projects_tests_are_suites_under_their_tasks() {
    let dir = tempfile::tempdir().unwrap();
    let (tree, plan) = read(MULTI, dir.path());
    assert_eq!(
        rows(&tree),
        [
            ":app:test Failed",
            "  AppTest Failed",
            "    greets() Passed",
            "    greetsWrong() Failed",
            ":lib:test Passed",
            "  WordsTest Passed",
            "    shouts() Passed",
        ]
    );
    let again = plan.rerun_failed(&tree.failed()).unwrap();
    assert_eq!(
        again.source().args,
        [":app:test", "--tests", "demo.app.AppTest.greetsWrong"]
    );
}

#[test]
fn a_build_that_fails_before_its_tests_says_so_and_a_run_without_the_script_reads_the_xml() {
    let dir = tempfile::tempdir().unwrap();
    let failed = "> Task :compileTestJava FAILED\n\
        /w/src/test/java/demo/A.java:3: error: ';' expected\n\
        FAILURE: Build failed with an exception.\n\
        BUILD FAILED in 1s\n";
    let plan = GradlePlan::new(&command(&["test"], dir.path()), None);
    let mut reader = plan.reader();
    let mut events = Vec::new();
    for line in failed.lines() {
        events.extend(reader.feed(Stream::Stdout, line));
    }
    events.extend(reader.finish());
    assert!(events.contains(&TestEvent::BuildFinished { success: false }));
    assert!(events.iter().any(
        |e| matches!(e, TestEvent::Text { line, .. } if line.contains("error: ';' expected"))
    ));

    // Gradle's own XML, written during the run, when no line of the
    // script came (a build that could not take it).
    let mut reader = plan.reader();
    write(
        dir.path(),
        &[(
            "app/build/test-results/test/TEST-demo.A.xml",
            r#"<testsuite name="demo.A"><testcase name="ok()" classname="demo.A" time="0.1"/><testcase name="bad()" classname="demo.A" time="0.2"><failure message="expected: &lt;1&gt; but was: &lt;2&gt;" type="org.opentest4j.AssertionFailedError">stack</failure></testcase></testsuite>"#,
        )],
    );
    let mut tree = TestTree::new(plan.dialect());
    tree.begin_run(Rerun::All);
    for event in reader.feed(Stream::Stdout, "BUILD FAILED in 2s") {
        tree.apply(&event);
    }
    for event in reader.finish() {
        tree.apply(&event);
    }
    tree.finish_run(true);
    assert_eq!(
        rows(&tree),
        [
            ":app:test Failed",
            "  A Failed",
            "    bad() Failed",
            "    ok() Passed"
        ]
    );
    let c = tree
        .failure(test_node(&tree, "demo.A#bad()"))
        .unwrap()
        .comparison
        .unwrap();
    assert_eq!(c.right, "2");
}

#[test]
fn the_gutter_takes_a_test_set_of_a_gradle_project_and_names_each_test() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        &[
            ("settings.gradle", "include 'app'\n"),
            ("app/build.gradle", "plugins { id 'java' }\n"),
            ("app/src/test/java/demo/ATest.java", ""),
            ("app/src/main/java/demo/A.java", ""),
            ("app/src/integrationTest/java/demo/ITest.java", ""),
            ("m/pom.xml", "<project/>"),
            ("m/src/test/java/demo/MTest.java", ""),
        ],
    );
    let file = |p: &str| root.join(p);
    let claim = |p: &Path| {
        claims_source(&SourceFile {
            path: p,
            root,
            imports: &[],
        })
    };
    assert_eq!(
        claim(&file("app/src/test/java/demo/ATest.java")),
        Some(root.join("app"))
    );
    assert_eq!(claim(&file("app/src/main/java/demo/A.java")), None);
    assert_eq!(claim(&file("m/src/test/java/demo/MTest.java")), None);
    // Gradle's and Maven's files side by side: Gradle's.
    write(root, &[("app/pom.xml", "<project/>")]);
    assert_eq!(
        claim(&file("app/src/test/java/demo/ATest.java")),
        Some(root.join("app"))
    );

    let title = |t: &str| crate::testing::SourceTitle::exact(t);
    let tests = [
        SourceTest {
            group: true,
            titles: vec![title("demo.ATest")],
        },
        SourceTest {
            group: false,
            titles: vec![title("demo.ATest"), title("Inner"), title("works")],
        },
    ];
    let path = file("app/src/integrationTest/java/demo/ITest.java");
    let source = SourceFile {
        path: &path,
        root,
        imports: &[],
    };
    let made = from_source(&source, &root.join("app"), &tests);
    let rows: Vec<RunConfig> = made.into_iter().map(Option::unwrap).collect();
    assert_eq!(rows[0].name, "ATest");
    // Fleet's `gradle` rows (the join): the task in `tasks`, its filter
    // in `args`, the program the type's own choice.
    assert_eq!(rows[0].kind, "gradle");
    assert_eq!(rows[0].program, None);
    assert_eq!(
        rows[0].rest["tasks"],
        serde_json::json!(["integrationTest"])
    );
    assert_eq!(rows[0].args, ["--tests", "demo.ATest"]);
    assert_eq!(rows[1].name, "Inner.works");
    assert_eq!(rows[1].args, ["--tests", "demo.ATest$Inner.works"]);
    assert_eq!(
        rows[1].working_dir.as_deref(),
        Some(root.join("app").to_str().unwrap())
    );
    let own = rows[1].command(root, None).unwrap();
    assert!(is_test(&own));
    assert_eq!(
        own.args,
        ["integrationTest", "--tests", "demo.ATest$Inner.works"]
    );
}

// ---- the real Gradle ------------------------------------------------------------------

/// Gradle's variables for a real run: the primed user home
/// (`WEEP_TEST_GRADLE_USER_HOME`), every JVM's home in `scratch`; `None`
/// (said) without it, `gradle` or `java`.
pub(crate) fn real_gradle(scratch: &Path) -> Option<Vec<(String, String)>> {
    let path = std::env::var_os("PATH");
    for tool in ["gradle", "java"] {
        if weep_toolchain::find_on(tool, path.as_deref()).is_none() {
            eprintln!("skipped: no {tool} on PATH");
            return None;
        }
    }
    let Some(home) = std::env::var_os("WEEP_TEST_GRADLE_USER_HOME") else {
        eprintln!(
            "skipped: WEEP_TEST_GRADLE_USER_HOME names no Gradle user home primed with JUnit 5.11.4 and JaCoCo"
        );
        return None;
    };
    let user = scratch.join("home");
    std::fs::create_dir_all(&user).ok()?;
    Some(vec![
        (
            "GRADLE_USER_HOME".into(),
            home.to_string_lossy().into_owned(),
        ),
        ("HOME".into(), user.display().to_string()),
        (
            "JAVA_TOOL_OPTIONS".into(),
            format!("-Duser.home={}", user.display()),
        ),
    ])
}

/// Runs a plan's command and reads it into `tree`, standard output and
/// error both; its exit success.
pub(crate) fn run(
    plan: &dyn Plan,
    env: &[(String, String)],
    tree: &mut TestTree,
    rerun: Rerun,
) -> bool {
    let command = plan.command();
    // Through the resolver, as a run starts it: on Windows a bare `gradle`
    // or `mvn` is named as its `gradle.bat` or `mvn.cmd` on `PATH`.
    let mut child = weep_toolchain::command(&command.program, &command.args, &command.cwd)
        .current_dir(&command.cwd)
        .envs(command.env.iter().cloned())
        .envs(env.iter().cloned())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = child.stderr.take().unwrap();
    let errors = std::thread::spawn(move || {
        std::io::BufReader::new(stderr)
            .lines()
            .map_while(Result::ok)
            .collect::<Vec<_>>()
    });
    let stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut reader = plan.reader();
    tree.begin_run(rerun);
    for line in stdout.lines() {
        for event in reader.feed(Stream::Stdout, &line.unwrap()) {
            tree.apply(&event);
        }
    }
    for line in errors.join().unwrap() {
        for event in reader.feed(Stream::Stderr, &line) {
            tree.apply(&event);
        }
    }
    let status = child.wait().unwrap();
    for event in reader.finish() {
        tree.apply(&event);
    }
    tree.finish_run(true);
    status.success()
}

#[test]
fn the_real_gradle_runs_the_tests_live_and_the_failed_ones_again() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(env) = real_gradle(scratch.path()) else {
        return;
    };
    let project = scratch.path().join("g5");
    junit5_project(&project);
    let cache = scratch.path().join("cache");
    let own = command(&["test", "--offline", "--no-daemon"], &project);
    let prepared = (GRADLE_TEST.setup)(Some(&cache), None, &own);
    let plan = (GRADLE_TEST.plan)(&own, &prepared).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    assert!(!run(plan.as_ref(), &env, &mut tree, Rerun::All));
    assert_eq!(rows(&tree).len(), 13, "{:#?}", rows(&tree));
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (4, 4, 1));
    assert_eq!(
        tree.node(test_node(&tree, "demo.CalcTest#positive(int)[2]"))
            .name,
        "[2] 2"
    );

    // The failed tests alone: Gradle's filters take them.
    let again = plan.rerun_failed(&tree.failed()).unwrap();
    assert!(!run(again.as_ref(), &env, &mut tree, Rerun::Failed));
    let counts = tree.counts();
    assert_eq!(counts.failed, 4, "{:#?}", rows(&tree));

    // One test by the gutter's row.
    let source = SourceFile {
        path: &project.join("src/test/java/demo/CalcTest.java"),
        root: scratch.path(),
        imports: &[],
    };
    let dir = claims_source(&source).unwrap();
    let title = crate::testing::SourceTitle::exact;
    let rows_made = from_source(
        &source,
        &dir,
        &[SourceTest {
            group: false,
            titles: vec![
                title("demo.CalcTest"),
                title("Negative"),
                title("halvesDown"),
            ],
        }],
    );
    let mut one = rows_made[0]
        .clone()
        .unwrap()
        .command(scratch.path(), None)
        .unwrap();
    one.args.extend(["--offline".into(), "--no-daemon".into()]);
    let plan = (GRADLE_TEST.plan)(&one, &prepared).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    assert!(run(plan.as_ref(), &env, &mut tree, Rerun::All));
    assert_eq!(
        rows(&tree),
        [
            ":test Passed",
            "  CalcTest Passed",
            "    Negative Passed",
            "      halvesDown() Passed"
        ]
    );
    // Nothing of WEEP's in the project.
    assert!(!project.join("weep-gradle-tests.gradle").exists());
}
