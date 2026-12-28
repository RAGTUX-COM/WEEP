//! The Surefire runner through the seam: its commands' arguments, its
//! reader on a run captured from Maven 3.9.12 with Surefire 3.2.5 and JUnit
//! 5.11.4 on OpenJDK 21.0.13 (`fixtures/junit5.txt`, the project's folder
//! written `@DIR@`, and the two reports it wrote, `outer.xml` and
//! `nested.xml`); and runs of the real Maven.
//!
//! The real runs need Surefire's and JUnit's jars, which Maven fetches:
//! they run only where `WEEP_TEST_MAVEN_REPO` names a local repository
//! that holds them already (primed once by a run of the fixture project
//! with the network), and then run offline (`-o`) with that repository
//! and every JVM's home in a temporary folder; without it, or without
//! `mvn` and `java` on `PATH`, they skip with a message.

use super::*;
use crate::testing::gradle::tests::{rows, run, test_node, CALC, CALC_TEST};
use crate::testing::{Rerun, State, Suite as SuiteInfo};

const JUNIT5: &str = include_str!("fixtures/junit5.txt");
const OUTER: &str = include_str!("fixtures/outer.xml");
const NESTED: &str = include_str!("fixtures/nested.xml");

const POM: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>org.example</groupId>
  <artifactId>m5</artifactId>
  <version>1.0</version>
  <properties>
    <maven.compiler.release>21</maven.compiler.release>
    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>
  </properties>
  <dependencies>
    <dependency>
      <groupId>org.junit.jupiter</groupId>
      <artifactId>junit-jupiter</artifactId>
      <version>5.11.4</version>
      <scope>test</scope>
    </dependency>
  </dependencies>
</project>
"#;

fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

pub(crate) fn project(dir: &Path) {
    write(
        dir,
        &[
            ("pom.xml", POM),
            ("src/main/java/demo/Calc.java", CALC),
            ("src/test/java/demo/CalcTest.java", CALC_TEST),
        ],
    );
}

fn command(args: &[&str], cwd: &Path) -> Command {
    Command {
        program: "mvn".into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        cwd: cwd.to_path_buf(),
        env: Vec::new(),
        display: String::new(),
    }
}

#[test]
fn the_runner_is_found_by_the_tables_name_and_takes_mavens_test_runs() {
    assert_eq!(
        crate::testing::runner(ID).map(|r| r.id.to_string()),
        Some(ID.to_string())
    );
    let w = Path::new("/w");
    for yes in [
        &["test"][..],
        &["-pl", "app", "-am", "verify"],
        &["clean", "test", "-Dtest=demo.A#m"],
        &["surefire:test"],
        &["test", "-DskipTests=false"],
    ] {
        assert!(is_test(&command(yes, w)), "{yes:?}");
    }
    assert!(is_test(&Command {
        program: "/w/mvnw".into(),
        ..command(&["test"], w)
    }));
    for not in [
        &["package"][..],
        &["install"],
        &["test", "-DskipTests"],
        &["verify", "-Dmaven.test.skip=true"],
        &["-v"],
        &["compile"],
        // A profile's name is no phase.
        &["-P", "test", "compile"],
    ] {
        assert!(!is_test(&command(not, w)), "{not:?}");
    }
}

#[test]
fn the_plan_lets_a_module_without_the_named_tests_pass() {
    let w = Path::new("/w");
    let plan = SurefirePlan::new(&command(&["test"], w));
    assert_eq!(plan.command().args, ["test"]);
    let plan = SurefirePlan::new(&command(&["test", "-Dtest=demo.A#m"], w));
    assert_eq!(
        plan.command().args,
        [
            "test",
            "-Dtest=demo.A#m",
            "-Dsurefire.failIfNoSpecifiedTests=false"
        ]
    );
    assert_eq!(
        plan.command().display,
        "mvn test '-Dtest=demo.A#m' -Dsurefire.failIfNoSpecifiedTests=false"
    );
    let own = ["test", "-Dtest=x", "-Dsurefire.failIfNoSpecifiedTests=true"];
    assert_eq!(SurefirePlan::new(&command(&own, w)).command().args, own);
}

#[test]
fn mavens_lines_name_the_module_the_class_and_its_end() {
    assert_eq!(
        execution("--- surefire:3.2.5:test (default-test) @ m5 ---"),
        Some(("surefire-reports", "m5".into()))
    );
    assert_eq!(
        execution("--- maven-failsafe-plugin:3.2.5:integration-test (default) @ app ---"),
        Some(("failsafe-reports", "app".into()))
    );
    assert_eq!(
        execution("--- compiler:3.13.0:compile (default-compile) @ m5 ---"),
        None
    );
    assert_eq!(
        counted_class("Tests run: 9, Failures: 3, Errors: 1, Skipped: 1, Time elapsed: 0.002 s <<< FAILURE! -- in demo.CalcTest$Negative"),
        Some("demo.CalcTest$Negative")
    );
    assert_eq!(
        counted_class(
            "Tests run: 1, Failures: 0, Errors: 0, Skipped: 0, Time elapsed: 0.1 s - in demo.A"
        ),
        Some("demo.A")
    );
    assert_eq!(
        counted_class("Tests run: 9, Failures: 3, Errors: 1, Skipped: 1"),
        None
    );
    assert_eq!(
        bare("\u{1b}[1;34m[INFO]\u{1b}[m Running demo.A"),
        "Running demo.A"
    );
    assert_eq!(bare("[INFO] Running demo.A"), "Running demo.A");
    assert_eq!(
        artifact_id("<project><parent><artifactId>top</artifactId></parent><artifactId>app</artifactId></project>"),
        Some("app".into())
    );
}

/// The captured run read into a tree, its reports written into `dir` as
/// Surefire wrote them: the nested class's file as its count line comes,
/// the outer class's at its own.
fn read(dir: &Path) -> (TestTree, SurefirePlan) {
    let plan = SurefirePlan::new(&command(&["test"], dir));
    let mut tree = TestTree::new(plan.dialect());
    let mut reader = plan.reader();
    tree.begin_run(Rerun::All);
    let reports = dir.join("target/surefire-reports");
    let text = JUNIT5.replace("@DIR@", &dir.display().to_string());
    for line in text.lines() {
        if line.contains("-- in demo.CalcTest$Negative") {
            write(&reports, &[("TEST-demo.CalcTest$Negative.xml", NESTED)]);
        }
        if line.contains("-- in demo.CalcTest") && !line.contains('$') {
            write(&reports, &[("TEST-demo.CalcTest.xml", OUTER)]);
        }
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

#[test]
fn a_run_is_read_from_the_reports_each_case_by_its_own_class() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path());
    let (tree, plan) = read(dir.path());
    assert_eq!(
        rows(&tree),
        [
            // The module's row (the tool leaves a lone one out).
            "m5 Failed",
            "  CalcTest Failed",
            "    Negative Passed",
            "      halvesDown Passed",
            "    positive(int) Failed",
            "      [1] Passed",
            "      [2] Failed",
            "      [3] Passed",
            "    doubles Passed",
            "    halves Failed",
            "    later Ignored",
            "    strings Failed",
            "    throwsOne Failed",
        ]
    );
    let file = dir.path().join("src/test/java/demo/CalcTest.java");
    let halves = tree
        .failure(test_node(&tree, "demo.CalcTest#halves"))
        .unwrap();
    let c = halves.comparison.clone().unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
    let at = halves.location.unwrap();
    assert_eq!((Path::new(&at.path), at.line), (file.as_path(), 21));
    let pane = &tree
        .node(test_node(&tree, "demo.CalcTest#halves"))
        .test
        .as_ref()
        .unwrap()
        .output;
    assert!(
        pane.contains("at demo.CalcTest.halves(CalcTest.java:21)"),
        "{pane}"
    );
    let later = tree.node(test_node(&tree, "demo.CalcTest#later"));
    assert_eq!(later.state, State::Ignored);
    assert_eq!(
        later.test.as_ref().unwrap().message.as_deref(),
        Some("not yet")
    );
    let doubles = tree.node(test_node(&tree, "demo.CalcTest#doubles"));
    let data = doubles.test.as_ref().unwrap();
    assert_eq!(data.output, "doubling 2\n");
    assert_eq!(data.location.as_ref().unwrap().line, 14);

    // Rerun failed: Surefire's selector of each class's methods.
    let again = plan.rerun_failed(&tree.failed()).unwrap();
    assert_eq!(
        again.source().args,
        [
            "test",
            "-Dtest=demo.CalcTest#positive+halves+strings+throwsOne"
        ]
    );
    assert!(again
        .command()
        .args
        .contains(&"-Dsurefire.failIfNoSpecifiedTests=false".to_string()));
}

#[test]
fn the_selector_groups_methods_by_class_and_takes_a_whole_class() {
    let names = [
        "demo.A#m1()",
        "demo.A#p(int)[2]",
        "demo.A#p(int)[3]",
        "demo.A$B#n",
        "demo.C#(class failed)",
        "demo.C#x",
    ];
    assert_eq!(test_selector(&names), "demo.A#m1+p,demo.A$B#n,demo.C");
    let failed = [TestId {
        suite: SuiteInfo::named("demo.A"),
        name: "demo.A#m".into(),
    }];
    let source: Vec<String> = ["test", "-Dtest=Old", "-D", "test=Older", "-D", "x=y", "-o"]
        .map(String::from)
        .to_vec();
    assert_eq!(
        rerun_args(&source, &failed).unwrap(),
        ["test", "-D", "x=y", "-o", "-Dtest=demo.A#m"]
    );
}

/// Rung 4 through the seam (the join): one test as a `maven` row the
/// debugger starts with `-Dmaven.surefire.debug`.
#[test]
fn debug_one_is_a_maven_row_of_the_one_test() {
    let origin = Command {
        program: "mvn".into(),
        args: ["test", "-pl", "app", "-am", "-o"]
            .map(String::from)
            .to_vec(),
        cwd: "/w".into(),
        env: Vec::new(),
        display: String::new(),
    };
    let test = TestId {
        suite: SuiteInfo::named("demo.A"),
        name: "demo.A#m".into(),
    };
    let row = (SUREFIRE.debug_one)(&origin, &test).unwrap();
    assert_eq!((row.kind.as_str(), row.name.as_str()), ("maven", "A.m"));
    assert_eq!(row.rest["tasks"], serde_json::json!(["test"]));
    assert_eq!(row.args, ["-pl", "app", "-am", "-o", "-Dtest=demo.A#m"]);
    assert!(is_test(
        &row.command(std::path::Path::new("/w"), None).unwrap()
    ));
}

#[test]
fn a_build_that_fails_before_the_tests_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let plan = SurefirePlan::new(&command(&["test"], dir.path()));
    let mut reader = plan.reader();
    let mut events = Vec::new();
    for line in [
        "[INFO] --- compiler:3.13.0:testCompile (default-testCompile) @ m5 ---",
        "[ERROR] COMPILATION ERROR : ",
        "[ERROR] /w/src/test/java/demo/A.java:[3,1] ';' expected",
        "[INFO] BUILD FAILURE",
    ] {
        events.extend(reader.feed(Stream::Stdout, line));
    }
    events.extend(reader.finish());
    assert!(events.contains(&TestEvent::BuildFinished { success: false }));
}

#[test]
fn the_gutter_takes_a_test_set_of_a_maven_module_from_its_reactors_top() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        &[
            ("pom.xml", "<project><artifactId>top</artifactId><modules><module>app</module></modules></project>"),
            ("app/pom.xml", "<project><artifactId>app</artifactId></project>"),
            ("app/src/test/java/demo/ATest.java", ""),
            ("g/build.gradle", ""),
            ("g/src/test/java/demo/GTest.java", ""),
        ],
    );
    let claim = |p: &str| {
        claims_source(&SourceFile {
            path: &root.join(p),
            root,
            imports: &[],
        })
    };
    assert_eq!(
        claim("app/src/test/java/demo/ATest.java"),
        Some(root.join("app"))
    );
    assert_eq!(claim("g/src/test/java/demo/GTest.java"), None);
    let title = crate::testing::SourceTitle::exact;
    let path = root.join("app/src/test/java/demo/ATest.java");
    let made = from_source(
        &SourceFile {
            path: &path,
            root,
            imports: &[],
        },
        &root.join("app"),
        &[SourceTest {
            group: false,
            titles: vec![title("demo.ATest"), title("works")],
        }],
    );
    let row = made[0].clone().unwrap();
    assert_eq!(row.name, "ATest.works");
    // Fleet's `maven` row (the join): the phase in `tasks`.
    assert_eq!((row.kind.as_str(), row.program.as_deref()), ("maven", None));
    assert_eq!(row.rest["tasks"], serde_json::json!(["test"]));
    assert_eq!(
        row.args,
        [
            "-pl",
            "app",
            "-am",
            "-Dtest=demo.ATest#works",
            "-Dsurefire.failIfNoSpecifiedTests=false"
        ]
    );
    assert_eq!(row.working_dir.as_deref(), Some(root.to_str().unwrap()));
    assert!(is_test(&row.command(root, None).unwrap()));
}

// ---- the real Maven -------------------------------------------------------------------

/// A real Maven's variables and the arguments that keep it offline.
type RealMaven = (Vec<(String, String)>, Vec<String>);

/// Maven's variables for a real run: every JVM's home in `scratch`; the
/// primed repository (`WEEP_TEST_MAVEN_REPO`) as the arguments' `-o
/// -Dmaven.repo.local=`; `None` (said) without it, `mvn` or `java`.
pub(crate) fn real_maven(scratch: &Path) -> Option<RealMaven> {
    let path = std::env::var_os("PATH");
    for tool in ["mvn", "java"] {
        if weep_toolchain::find_on(tool, path.as_deref()).is_none() {
            eprintln!("skipped: no {tool} on PATH");
            return None;
        }
    }
    let Some(repo) = std::env::var_os("WEEP_TEST_MAVEN_REPO") else {
        eprintln!(
            "skipped: WEEP_TEST_MAVEN_REPO names no Maven repository primed with Surefire, JUnit 5.11.4 and JaCoCo 0.8.14"
        );
        return None;
    };
    let user = scratch.join("home");
    std::fs::create_dir_all(&user).ok()?;
    let home = format!("-Duser.home={}", user.display());
    Some((
        vec![
            ("HOME".into(), user.display().to_string()),
            ("JAVA_TOOL_OPTIONS".into(), home.clone()),
            ("MAVEN_OPTS".into(), home),
        ],
        vec![
            "-o".into(),
            format!("-Dmaven.repo.local={}", repo.to_string_lossy()),
        ],
    ))
}

/// The debugger's side of a Maven test (`docs/java.md`, 2026-12-24): with
/// `-Dmaven.surefire.debug=<options>` naming a port, the real Surefire's
/// forked JVM waits there and not on its default 5005 (held here by this
/// test, or by whoever has it: no dead end), says nothing of it on the
/// console, and runs the test once a debugger has attached and let it go
/// (JDWP's handshake and `Dispose`, no adapter). The options are
/// `weep_dap::jvm::forked_debug_options`' words.
#[test]
fn the_real_surefire_waits_for_its_debugger_on_the_port_it_is_given() {
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::time::{Duration, Instant};
    let scratch = tempfile::tempdir().unwrap();
    let Some((env, offline)) = real_maven(scratch.path()) else {
        return;
    };
    let dir = scratch.path().join("m5");
    project(&dir);
    let _default_held = TcpListener::bind(("127.0.0.1", 5005));
    let port = {
        let free = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        free.local_addr().unwrap().port()
    };
    let switch = format!(
        "-Dmaven.surefire.debug=-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=localhost:{port}"
    );
    let mut own = command(&["test", "-Dtest=demo.CalcTest#doubles", &switch], &dir);
    own.args.extend(offline);
    own.env = env;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let mut run = crate::Run::spawn(&own, move || {
        let _ = tx.send(());
    })
    .unwrap();
    let listens = || {
        matches!(
            TcpListener::bind(("127.0.0.1", port)),
            Err(e) if e.kind() == std::io::ErrorKind::AddrInUse
        )
    };
    let mut lines: Vec<String> = Vec::new();
    let (mut banner, mut attached, mut said_before, mut code) = (false, false, false, None);
    let deadline = Instant::now() + Duration::from_secs(600);
    while code.is_none() && Instant::now() < deadline {
        let _ = rx.recv_timeout(Duration::from_millis(100));
        for event in run.poll() {
            match event {
                crate::Event::Line(line) | crate::Event::Stderr(line) => {
                    banner |= line.contains("T E S T S");
                    said_before |= !attached && line.contains("Listening for transport");
                    lines.push(line);
                }
                crate::Event::Exited(c) => code = Some(c),
            }
        }
        if banner && !attached && listens() {
            let mut link = TcpStream::connect(("127.0.0.1", port)).unwrap();
            link.write_all(b"JDWP-Handshake").unwrap();
            let mut answer = [0u8; 14];
            link.read_exact(&mut answer).unwrap();
            assert_eq!(&answer, b"JDWP-Handshake");
            // VirtualMachine (1) Dispose (6): the threads resumed, the link let go.
            link.write_all(&[0, 0, 0, 11, 0, 0, 0, 1, 0, 1, 6]).unwrap();
            let mut reply = [0u8; 11];
            let _ = link.read_exact(&mut reply);
            attached = true;
        }
    }
    if code.is_none() {
        run.kill();
    }
    let text = lines.join("\n");
    assert!(attached, "nothing listened on {port}:\n{text}");
    assert!(!said_before, "Surefire passed the fork's line on:\n{text}");
    assert_eq!(code, Some(Some(0)), "{text}");
    assert!(text.contains("Tests run: 1, Failures: 0"), "{text}");
}

#[test]
fn the_real_maven_runs_the_tests_and_the_failed_ones_again() {
    let scratch = tempfile::tempdir().unwrap();
    let Some((env, offline)) = real_maven(scratch.path()) else {
        return;
    };
    let dir = scratch.path().join("m5");
    project(&dir);
    let mut own = command(&["test"], &dir);
    own.args.extend(offline.iter().cloned());
    let plan = (SUREFIRE.plan)(&own, &Prepared::nothing()).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    assert!(!run(plan.as_ref(), &env, &mut tree, Rerun::All));
    let counts = tree.counts();
    assert_eq!(
        (counts.passed, counts.failed, counts.ignored),
        (4, 4, 1),
        "{:#?}",
        rows(&tree)
    );
    let again = plan.rerun_failed(&tree.failed()).unwrap();
    assert!(!run(again.as_ref(), &env, &mut tree, Rerun::Failed));
    assert_eq!(tree.counts().failed, 4, "{:#?}", rows(&tree));
    // The nested class's test alone, by its binary name.
    let mut one = command(&["test", "-Dtest=demo.CalcTest$Negative#halvesDown"], &dir);
    one.args.extend(offline);
    let plan = (SUREFIRE.plan)(&one, &Prepared::nothing()).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    assert!(run(plan.as_ref(), &env, &mut tree, Rerun::All));
    assert_eq!(
        rows(&tree),
        [
            "m5 Passed",
            "  CalcTest Passed",
            "    Negative Passed",
            "      halvesDown Passed"
        ]
    );
}
