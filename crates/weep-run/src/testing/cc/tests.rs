//! The two runners through the seam: the plans' shapes as plain functions
//! (a launcher call's arguments rewritten, its markers), and runs against
//! the real tools. Those build fixture projects with CMake and run
//! GoogleTest 1.17, Catch2 3.14 and CTest (CMake 4.1) when `cmake` and
//! the frameworks are there, and skip with a message otherwise:
//!
//! ```text
//! cargo test -p weep-run --no-run
//! nix-shell -p cmake ninja gcc gtest catch2_3 --run 'HOME=<scratch> <test binary> cc::'
//! ```
//!
//! The launcher is WEEP's own program and is not at hand here, so the
//! tests do what it does after its build: they print [`BUILT`] to the
//! reader and start the built binary (or `ctest`) with the call's own
//! arguments.

use super::*;
use crate::testing::{runner, NodeId, NodeKind, Rerun, State, TestTree};
use crate::{Event, Run};
use std::time::{Duration, Instant};
use weep_cmake::api::write_query;

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

/// A launcher command for `call`, as `weep_run::cmake` resolves a row.
fn launcher(call: &Call, cwd: &Path) -> Command {
    Command {
        program: "/opt/weep/weep".into(),
        args: call.to_args(),
        cwd: cwd.to_path_buf(),
        env: Vec::new(),
        display: call.display(),
    }
}

fn scratch_setup(dir: &Path) -> Prepared {
    Prepared::new(Setup {
        scratch: dir.to_path_buf(),
    })
}

#[test]
fn the_runners_are_found_by_the_language_tables_names() {
    assert_eq!(
        runner("test-binary").map(|r| r.id.clone()),
        Some("test-binary".into())
    );
    assert_eq!(runner("ctest").map(|r| r.id.clone()), Some("ctest".into()));
}

#[test]
fn which_commands_each_runner_takes() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::write(root.join("CMakeLists.txt"), "project(x)\n").unwrap();
    std::fs::write(
        root.join("ca.cpp"),
        "#include <catch2/catch_test_macros.hpp>\nTEST_CASE(\"a\") {}\n",
    )
    .unwrap();
    std::fs::write(root.join("main.cpp"), "#include <cstdio>\nint main() {}\n").unwrap();
    let build = root.join("build");
    let base = Call::new(Action::Run, root.to_path_buf(), build.clone());
    let binary = |call: &Call| (TEST_BINARY.is_test)(&launcher(call, root));
    let ctest = |call: &Call| (CTEST.is_test)(&launcher(call, root));
    // GoogleTest's flags tell it; nothing configured yet.
    let gtest = Call {
        target: Some("unit".into()),
        args: strings(&["--gtest_filter=Math.*"]),
        ..base.clone()
    };
    assert_eq!(
        binary_test(&launcher(&gtest, root)),
        Some((Some(gtest.clone()), Framework::GoogleTest))
    );
    // Catch2's by what the file includes, the folder not configured.
    let catch = Call {
        file: Some("ca.cpp".into()),
        args: strings(&["a"]),
        ..base.clone()
    };
    assert_eq!(
        binary_test(&launcher(&catch, root)).map(|(_, f)| f),
        Some(Framework::Catch2)
    );
    assert_eq!(
        framework_of_args(&strings(&["--order", "decl"])),
        Some(Framework::Catch2)
    );
    // A program of neither, a listing, a build, a target unknown without a
    // reply: no test run.
    for call in [
        Call {
            file: Some("main.cpp".into()),
            ..base.clone()
        },
        Call {
            args: strings(&["--gtest_list_tests"]),
            ..gtest.clone()
        },
        Call {
            action: Action::Build,
            ..gtest.clone()
        },
        Call {
            target: Some("unit".into()),
            ..base.clone()
        },
        Call::new(Action::Ctest, root.into(), build.clone()),
    ] {
        assert!(!binary(&call), "{call:?}");
    }
    // A binary started directly is GoogleTest's by its flags.
    let direct = Command {
        program: "./unit".into(),
        args: strings(&["--gtest_filter=A.b"]),
        cwd: root.into(),
        env: Vec::new(),
        display: "./unit --gtest_filter=A.b".into(),
    };
    assert_eq!(binary_test(&direct), Some((None, Framework::GoogleTest)));
    assert!(!(TEST_BINARY.is_test)(&Command {
        args: Vec::new(),
        ..direct.clone()
    }));
    // CTest's.
    let run = Call {
        args: strings(&["-R", "^unit$"]),
        ..Call::new(Action::Ctest, root.into(), build.clone())
    };
    assert!(ctest(&run));
    assert!(!ctest(&Call {
        args: strings(&["--show-only=json-v1"]),
        ..run.clone()
    }));
    assert!(!ctest(&gtest));
    assert!(!(CTEST.is_test)(&direct));
}

#[test]
fn a_plan_asks_the_launcher_for_markers_and_rewrites_the_programs_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let scratch = dir.path().join("reports");
    std::fs::create_dir_all(&scratch).unwrap();
    let prepared = scratch_setup(&scratch);
    let call = Call {
        target: Some("unit".into()),
        config: Some("Debug".into()),
        args: strings(&["--gtest_filter=Math.*", "--gtest_color=yes"]),
        ..Call::new(Action::Run, "/w".into(), "/w/build".into())
    };
    let source = launcher(&call, Path::new("/w"));
    let plan = (TEST_BINARY.plan)(&source, &prepared).unwrap();
    assert_eq!(plan.source(), &source);
    assert_eq!(plan.command().program, source.program);
    let run = Call::parse(&plan.command().args).unwrap();
    assert!(run.markers);
    assert_eq!(
        (run.target.as_deref(), run.config.as_deref()),
        (Some("unit"), Some("Debug"))
    );
    assert_eq!(run.args[0], "--gtest_filter=Math.*");
    let report = run.args[1].strip_prefix("--gtest_output=json:").unwrap();
    assert!(Path::new(report).starts_with(&scratch), "{report}");
    assert_eq!(run.args[2], "--gtest_color=no");
    // Each run of it writes its own report.
    let again = Call::parse(&plan.boxed().command().args).unwrap();
    assert_ne!(again.args[1], run.args[1]);
    // The rerun of the failed tests: their names as the filter, the
    // configuration's own command naming it.
    let failed = |names: &[&str]| -> Vec<TestId> {
        names
            .iter()
            .map(|n| TestId {
                suite: Suite::named("unit"),
                name: n.to_string(),
            })
            .collect()
    };
    let rerun = plan
        .rerun_failed(&failed(&["Math.Subs", "Nums/P.Even/1"]))
        .unwrap();
    let source_call = Call::parse(&rerun.source().args).unwrap();
    assert!(!source_call.markers);
    assert_eq!(
        source_call.args,
        [
            "--gtest_color=yes",
            "--gtest_filter=Math.Subs:Nums/P.Even/1"
        ]
    );
    assert!(Call::parse(&rerun.command().args).unwrap().markers);
    assert!(plan.rerun_failed(&[]).is_none());
    // Catch2's: the reporter and the spec.
    let catch = Call {
        file: Some("/w/ca.cpp".into()),
        args: strings(&["sections", "-c", "two", "--order", "decl"]),
        ..Call::new(Action::Run, "/w".into(), "/w/build".into())
    };
    let source = launcher(&catch, Path::new("/w"));
    let plan = (TEST_BINARY.plan)(&source, &prepared).unwrap();
    let run = Call::parse(&plan.command().args).unwrap();
    assert_eq!(
        run.args,
        [
            "-c",
            "two",
            "--order",
            "decl",
            "--reporter",
            "xml",
            "--durations",
            "yes",
            "sections"
        ]
    );
    let rerun = plan.rerun_failed(&failed(&["a, b", "c"])).unwrap();
    assert_eq!(
        Call::parse(&rerun.source().args).unwrap().args,
        ["--order", "decl", r"a\, b,c"]
    );
    // CTest's: the JUnit file and an anchored regular expression.
    let ctest = Call {
        args: strings(&["-j", "8"]),
        ..Call::new(Action::Ctest, "/w".into(), "/w/build".into())
    };
    let source = launcher(&ctest, Path::new("/w"));
    let plan = (CTEST.plan)(&source, &prepared).unwrap();
    let run = Call::parse(&plan.command().args).unwrap();
    assert!(run.markers);
    assert_eq!(&run.args[..3], ["-j", "8", "--output-junit"]);
    assert!(Path::new(&run.args[3]).starts_with(&scratch));
    let rerun = plan.rerun_failed(&failed(&["d.Math.Subs", "gt"])).unwrap();
    assert_eq!(
        Call::parse(&rerun.source().args).unwrap().args,
        ["-j", "8", "-R", r"^(d\.Math\.Subs|gt)$"]
    );
    // The listing asks ctest through the launcher, which builds nothing.
    let list = plan.list().unwrap();
    let asked = Call::parse(&list.command().args).unwrap();
    assert_eq!(asked.action, Action::CtestList);
    assert_eq!(
        asked.args,
        ["--show-only=json-v1", "--test-dir", "/w/build"]
    );
    // A binary started directly: its own arguments, no markers.
    let direct = Command {
        program: "/w/build/unit".into(),
        args: strings(&["--gtest_filter=A.*"]),
        cwd: "/w".into(),
        env: Vec::new(),
        display: "/w/build/unit --gtest_filter=A.*".into(),
    };
    let plan = (TEST_BINARY.plan)(&direct, &prepared).unwrap();
    assert_eq!(plan.command().program, "/w/build/unit");
    assert_eq!(plan.command().args[0], "--gtest_filter=A.*");
    assert!(plan.command().args[1].starts_with("--gtest_output=json:"));
}

#[test]
fn the_build_ends_at_the_launchers_marker() {
    let inner = || -> Box<dyn Reader> {
        Box::new(gtest::GtestReader::new(Suite::named("unit"), None, false))
    };
    let mut reader = Built::new(inner(), Build::Markers);
    assert_eq!(
        reader.feed(Stream::Stdout, "[1/2] Building CXX object"),
        vec![TestEvent::Text {
            stream: Stream::Stdout,
            line: "[1/2] Building CXX object".into()
        }]
    );
    // `[ RUN      ]` from the build is no test.
    assert!(matches!(
        reader.feed(Stream::Stdout, "[ RUN      ] A.b").as_slice(),
        [TestEvent::Text { .. }]
    ));
    assert_eq!(
        reader.feed(Stream::Stdout, BUILT),
        vec![TestEvent::BuildFinished { success: true }]
    );
    assert!(reader
        .feed(Stream::Stdout, "[ RUN      ] A.b")
        .contains(&TestEvent::Started {
            suite: 0,
            name: "A.b".into()
        }));
    // A build that failed never says it.
    let mut failed = Built::new(inner(), Build::Markers);
    failed.feed(Stream::Stderr, "error: expected ';'");
    assert_eq!(
        failed.finish(),
        vec![TestEvent::BuildFinished { success: false }]
    );
    // A binary started directly was built before.
    let mut direct = Built::new(inner(), Build::Done);
    assert_eq!(
        direct.feed(Stream::Stdout, "Running main()")[0],
        TestEvent::BuildFinished { success: true }
    );
}

#[test]
fn gtest_names_read_as_suite_and_test() {
    let path = |name: &str| {
        let p = (BINARY_DIALECT.path)(name);
        (p.groups, p.leaf)
    };
    assert_eq!(path("Math.Adds"), (strings(&["Math"]), "Adds".to_string()));
    assert_eq!(
        path("Nums/P.Even/1"),
        (strings(&["Nums/P"]), "Even/1".to_string())
    );
    assert_eq!(path("Ty/0.Zero"), (strings(&["Ty/0"]), "Zero".to_string()));
    assert_eq!(
        path("adds two. numbers"),
        (Vec::new(), "adds two. numbers".to_string())
    );
    assert_eq!((CTEST_DIALECT.path)("d.Math.Adds").leaf, "d.Math.Adds");
    assert_eq!(BINARY_DIALECT.sides, ("expected".into(), "actual".into()));
}

#[test]
fn a_source_files_tests_become_rows_of_its_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("proj/tests")).unwrap();
    std::fs::write(root.join("proj/CMakeLists.txt"), "project(p)\n").unwrap();
    let path = root.join("proj/tests/unit.cpp");
    std::fs::write(&path, "").unwrap();
    let gtest_imports = strings(&["gtest/gtest.h", "vector"]);
    let file = SourceFile {
        path: &path,
        root,
        imports: &gtest_imports,
    };
    assert_eq!((TEST_BINARY.claims_source)(&file), Some(root.join("proj")));
    assert_eq!((CTEST.claims_source)(&file), None);
    let none: Vec<String> = strings(&["vector"]);
    assert_eq!(
        (TEST_BINARY.claims_source)(&SourceFile {
            imports: &none,
            ..file
        }),
        None
    );
    // Outside a CMake project: nothing.
    let loose = root.join("loose.cpp");
    assert_eq!(
        (TEST_BINARY.claims_source)(&SourceFile {
            path: &loose,
            ..file
        }),
        None
    );
    let title = |text: &str, pattern: Option<&str>| super::super::SourceTitle {
        text: text.into(),
        pattern: pattern.map(str::to_string),
    };
    let tests = [
        SourceTest {
            group: false,
            titles: vec![title("Math.Adds", None)],
        },
        SourceTest {
            group: false,
            titles: vec![title("P.Even", Some(r".*/P\.Even/.*"))],
        },
        SourceTest {
            group: true,
            titles: vec![title("Fix", None)],
        },
    ];
    let project = root.join("proj");
    let rows = (TEST_BINARY.from_source)(&file, &project, &tests);
    let shapes: Vec<(String, String, Vec<String>)> = rows
        .iter()
        .map(|r| {
            let r = r.as_ref().unwrap();
            (r.name.clone(), r.kind.clone(), r.args.clone())
        })
        .collect();
    assert_eq!(
        shapes,
        vec![
            (
                "Math.Adds".into(),
                "weep.cmake".into(),
                strings(&["--gtest_filter=Math.Adds"])
            ),
            (
                "P.Even".into(),
                "weep.cmake".into(),
                strings(&["--gtest_filter=*/P.Even/*"])
            ),
            (
                "Fix".into(),
                "weep.cmake".into(),
                strings(&["--gtest_filter=Fix.*:*/Fix.*:Fix/*:*/Fix/*"])
            ),
        ]
    );
    let first = rows[0].as_ref().unwrap();
    assert_eq!(first.rest["file"], path.to_string_lossy().as_ref());
    assert_eq!(first.rest["project"], project.to_string_lossy().as_ref());
    // Catch2's: the case's name escaped, a section by `-c`.
    let catch_imports = strings(&["catch2/catch_test_macros.hpp"]);
    let file = SourceFile {
        imports: &catch_imports,
        ..file
    };
    let tests = [
        SourceTest {
            group: true,
            titles: vec![
                title("sections, [x]", None),
                title("two", None),
                title("deep", None),
            ],
        },
        SourceTest {
            group: false,
            titles: vec![title("tmpl", Some(r"tmpl \- .*"))],
        },
    ];
    let rows = (TEST_BINARY.from_source)(&file, &project, &tests);
    let row = rows[0].as_ref().unwrap();
    assert_eq!(row.name, "sections, [x] > two > deep");
    assert_eq!(
        row.args,
        strings(&[r"sections\, \[x\]", "-c", "two", "-c", "deep"])
    );
    assert_eq!(rows[1].as_ref().unwrap().args, ["tmpl - *"]);
}

#[test]
fn one_test_is_debugged_as_a_row_of_its_runs_kind() {
    let call = Call {
        file: Some("/w/t/unit.cpp".into()),
        preset: Some("dev".into()),
        args: strings(&["--gtest_filter=Math.*", "--gtest_repeat=2"]),
        ..Call::new(Action::Run, "/w".into(), "/w/build".into())
    };
    let mut origin = launcher(&call, Path::new("/w"));
    origin.env = vec![("A".into(), "1".into())];
    let test = TestId {
        suite: Suite::named("unit"),
        name: "Math.Subs".into(),
    };
    let row = (TEST_BINARY.debug_one)(&origin, &test).unwrap();
    assert_eq!(
        (row.name.as_str(), row.kind.as_str()),
        ("Math.Subs", "weep.cmake")
    );
    assert_eq!(row.args, ["--gtest_repeat=2", "--gtest_filter=Math.Subs"]);
    assert_eq!(row.rest["file"], "/w/t/unit.cpp");
    assert_eq!(row.rest["project"], "/w");
    assert_eq!(row.rest["preset"], "dev");
    assert!(!row.rest.contains_key("target"));
    assert_eq!(row.working_dir.as_deref(), Some("/w"));
    assert_eq!(row.environment.get("A").map(String::as_str), Some("1"));
    let direct = Command {
        program: "/w/build/unit".into(),
        args: strings(&["--gtest_filter=*"]),
        cwd: "/w/build".into(),
        env: Vec::new(),
        display: String::new(),
    };
    let row = (TEST_BINARY.debug_one)(&direct, &test).unwrap();
    assert_eq!(row.kind, "command");
    assert_eq!(row.program.as_deref(), Some("/w/build/unit"));
    assert_eq!(row.args, ["--gtest_filter=Math.Subs"]);
    // CTest's: the listed test's own command.
    let listed = [ctest::Listed {
        name: "passes".into(),
        command: strings(&["/w/build/unit", "--gtest_filter=Math.Adds"]),
        working_dir: Some("/w".into()),
        environment: vec![("B".into(), "2".into())],
        disabled: false,
        own: None,
        location: None,
    }];
    let row = ctest_row(&listed, "passes", Path::new("/w/build"), &origin).unwrap();
    assert_eq!(row.kind, "command");
    assert_eq!(row.program.as_deref(), Some("/w/build/unit"));
    assert_eq!(row.args, ["--gtest_filter=Math.Adds"]);
    assert_eq!(row.working_dir.as_deref(), Some("/w"));
    assert_eq!(row.environment.len(), 2);
    assert!(ctest_row(&listed, "other", Path::new("/w/build"), &origin).is_none());
}

#[test]
fn includes_are_read_from_a_files_lines() {
    assert_eq!(
        includes(
            "#include <gtest/gtest.h>\n  #  include \"catch.hpp\"\n#define X\n#include MACRO\n"
        ),
        ["gtest/gtest.h", "catch.hpp"]
    );
    assert_eq!(
        framework_of_imports(&strings(&["catch2/catch_all.hpp"])),
        Some(Framework::Catch2)
    );
    assert_eq!(
        framework_of_imports(&strings(&["third_party\\catch.hpp"])),
        Some(Framework::Catch2)
    );
    assert_eq!(
        framework_of_imports(&strings(&["catch2/catch.hpp", "gmock/gmock.h"])),
        Some(Framework::GoogleTest)
    );
    assert_eq!(framework_of_imports(&strings(&["vector"])), None);
}

// The real tools.

/// Whether `program --version` runs.
fn have(program: &str) -> bool {
    std::process::Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// A CMake project built in a temporary folder, configured with WEEP's
/// file API query in place.
struct Project {
    dir: tempfile::TempDir,
    build: PathBuf,
}

impl Project {
    fn root(&self) -> &Path {
        self.dir.path()
    }
}

/// `files` built; `None` (said) without CMake or the frameworks.
fn project(what: &str, files: &[(&str, &str)]) -> Option<Project> {
    if !have("cmake") || !have("ctest") {
        eprintln!("skipped: {what} needs cmake and ctest on PATH (nix-shell -p cmake ninja gcc gtest catch2_3)");
        return None;
    }
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in files {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let build = dir.path().join("build");
    write_query(&build).unwrap();
    let mut configure = std::process::Command::new("cmake");
    configure
        .arg("-S")
        .arg(dir.path())
        .arg("-B")
        .arg(&build)
        .arg("-DCMAKE_BUILD_TYPE=Debug");
    if have("ninja") {
        configure.args(["-G", "Ninja"]);
    }
    let out = configure.output().unwrap();
    if !out.status.success() {
        let text = String::from_utf8_lossy(&out.stderr);
        let tail: Vec<&str> = text.lines().rev().take(6).collect();
        eprintln!(
            "skipped: {what}'s fixture did not configure (is the framework installed?): {tail:?}"
        );
        return None;
    }
    let out = std::process::Command::new("cmake")
        .arg("--build")
        .arg(&build)
        .arg("--parallel")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    Some(Project { dir, build })
}

/// What the launcher starts once its build is over: the call's
/// executable, or `ctest` in its build folder, with the call's arguments.
fn launched(command: &Command) -> Command {
    let call = Call::parse(&command.args).unwrap();
    let (program, args) = match call.action {
        Action::Run => {
            let exe = executable_of_call(&call).expect("the reply names the executable");
            (exe.to_string_lossy().into_owned(), call.args.clone())
        }
        // The launcher's own arguments: `-C Debug` among them, which a
        // multi-configuration folder (Visual Studio's) needs.
        Action::Ctest => ("ctest".to_string(), weep_cmake::launcher::ctest_args(&call)),
        other => panic!("{other:?}"),
    };
    Command {
        display: display_of(&program, &args),
        program,
        args,
        ..command.clone()
    }
}

/// One run as the Tests tool does it (`test_tool.rs`), the launcher's
/// part played here: its build's lines and [`BUILT`], then the program.
/// The console's lines.
fn run(plan: &dyn Plan, tree: &mut TestTree, rerun: Rerun) -> Vec<String> {
    let mut reader = plan.reader();
    let mut console = Vec::new();
    let take = |events: Vec<TestEvent>, tree: &mut TestTree, console: &mut Vec<String>| {
        for event in events {
            match event {
                TestEvent::Text { line, .. } => console.push(line),
                event => {
                    tree.apply(&event);
                }
            }
        }
    };
    tree.begin_run(rerun);
    let listing = Call::parse(&plan.command().args).filter(|c| c.action == Action::CtestList);
    if let Some(call) = listing {
        // The launcher's own listing.
        let text = weep_cmake::discovered::list(Path::new("ctest"), &call.args).unwrap();
        for line in text.lines() {
            let events = reader.feed(Stream::Stdout, line);
            take(events, tree, &mut console);
        }
        take(reader.finish(), tree, &mut console);
        tree.finish_run(true);
        return console;
    }
    let through = Call::parse(&plan.command().args).is_some();
    let command = if through {
        let call = Call::parse(&plan.command().args).unwrap();
        assert!(call.markers);
        for line in [
            "[1/2] Building CXX object unit.cpp.o",
            "[2/2] Linking CXX executable unit",
            BUILT,
        ] {
            let events = reader.feed(Stream::Stdout, line);
            take(events, tree, &mut console);
        }
        launched(plan.command())
    } else {
        plan.command().clone()
    };
    let mut process = Run::spawn(&command, || {}).unwrap();
    let started = Instant::now();
    while !process.exited() {
        assert!(started.elapsed() < Duration::from_secs(120), "{console:?}");
        for event in process.poll() {
            let events = match event {
                Event::Line(line) => reader.feed(Stream::Stdout, &line),
                Event::Stderr(line) => reader.feed(Stream::Stderr, &line),
                Event::Exited(_) => reader.finish(),
            };
            take(events, tree, &mut console);
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    tree.finish_run(true);
    console
}

fn by_name(tree: &TestTree, name: &str) -> NodeId {
    tree.tests()
        .into_iter()
        .find(|id| tree.node(*id).test.as_ref().unwrap().full_name == name)
        .unwrap_or_else(|| panic!("no test {name}: {:#?}", rows(tree)))
}

fn state(tree: &TestTree, name: &str) -> State {
    tree.node(by_name(tree, name)).state
}

fn rows(tree: &TestTree) -> Vec<String> {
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

const GTEST_LISTS: &str = r#"cmake_minimum_required(VERSION 3.16)
project(fx CXX)
set(CMAKE_CXX_STANDARD 17)
enable_testing()
find_package(GTest REQUIRED)
add_executable(gt gt.cpp)
target_link_libraries(gt GTest::gtest_main)
add_test(NAME gt COMMAND gt)
add_test(NAME passes COMMAND gt --gtest_filter=Math.Adds)
set_tests_properties(passes PROPERTIES WORKING_DIRECTORY ${CMAKE_CURRENT_SOURCE_DIR} ENVIRONMENT "WEEP_A=1")
add_test(NAME skipme COMMAND gt --gtest_filter=Math.Adds)
set_tests_properties(skipme PROPERTIES DISABLED TRUE)
include(GoogleTest)
gtest_discover_tests(gt TEST_PREFIX "d.")
"#;

const GTEST_SOURCE: &str = r#"#include <gtest/gtest.h>
#include <iostream>
int add(int a, int b) { return a + b; }
TEST(Math, Adds) { std::cout << "hello from adds" << std::endl; EXPECT_EQ(add(1, 1), 2); }
TEST(Math, Subs) {
  EXPECT_EQ(add(1, 1), 3);
}
TEST(Math, Truth) { bool b = false; EXPECT_TRUE(b) << "a note"; }
TEST(Math, Skips) { GTEST_SKIP() << "not today"; }
TEST(Math, DISABLED_Off) {}
class Fix : public ::testing::Test {};
TEST_F(Fix, Str) { EXPECT_STREQ("a", "b"); }
class P : public ::testing::TestWithParam<int> {};
TEST_P(P, Even) { EXPECT_EQ(GetParam() % 2, 0); }
INSTANTIATE_TEST_SUITE_P(Nums, P, ::testing::Values(2, 3));
template <typename T> class Ty : public ::testing::Test {};
using Types = ::testing::Types<int, long>;
TYPED_TEST_SUITE(Ty, Types);
TYPED_TEST(Ty, Zero) { EXPECT_EQ(TypeParam(0), 0); }
"#;

#[test]
fn googletest_runs_lists_and_reruns_through_the_launchers_call() {
    let Some(p) = project(
        "GoogleTest",
        &[("CMakeLists.txt", GTEST_LISTS), ("gt.cpp", GTEST_SOURCE)],
    ) else {
        return;
    };
    let reports = p.root().join("reports");
    std::fs::create_dir_all(&reports).unwrap();
    let prepared = scratch_setup(&reports);
    // The target's framework from the reply: no flag says it.
    let call = Call {
        target: Some("gt".into()),
        ..Call::new(Action::Run, p.root().into(), p.build.clone())
    };
    let source = launcher(&call, p.root());
    assert!((TEST_BINARY.is_test)(&source));
    // So does the source file, named instead of the target.
    let by_file = Call {
        target: None,
        file: Some("gt.cpp".into()),
        ..call.clone()
    };
    assert_eq!(
        binary_test(&launcher(&by_file, p.root())).map(|(_, f)| f),
        Some(Framework::GoogleTest)
    );
    let plan = (TEST_BINARY.plan)(&source, &prepared).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    let console = run(plan.as_ref(), &mut tree, Rerun::All);
    assert_eq!(tree.build_ok(), Some(true));
    assert!(
        console.iter().any(|l| l.contains("Building CXX")),
        "{console:?}"
    );
    let expect = [
        ("Math.Adds", State::Passed),
        ("Math.Subs", State::Failed),
        ("Math.Truth", State::Failed),
        ("Math.Skips", State::Ignored),
        ("Math.DISABLED_Off", State::Ignored),
        ("Fix.Str", State::Failed),
        ("Nums/P.Even/0", State::Passed),
        ("Nums/P.Even/1", State::Failed),
        ("Ty/0.Zero", State::Passed),
        ("Ty/1.Zero", State::Passed),
    ];
    for (name, want) in expect {
        assert_eq!(state(&tree, name), want, "{name}: {:#?}", rows(&tree));
    }
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (4, 4, 2));
    // The suite's row, the GoogleTest suite's, the test's.
    let shown = rows(&tree);
    assert!(shown.contains(&"gt Failed".to_string()), "{shown:#?}");
    assert!(shown.contains(&"  Math Failed".to_string()), "{shown:#?}");
    assert!(shown.contains(&"    Adds Passed".to_string()), "{shown:#?}");
    assert!(shown.contains(&"  Nums/P Failed".to_string()), "{shown:#?}");
    let adds = by_name(&tree, "Math.Adds");
    assert!(tree
        .node(adds)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("hello from adds"));
    assert_eq!(
        tree.node(tree.node(adds).parent.unwrap()).kind,
        NodeKind::Group
    );
    assert_eq!(
        tree.node(by_name(&tree, "Math.Skips"))
            .test
            .as_ref()
            .unwrap()
            .message
            .as_deref(),
        Some("not today")
    );
    // The failed assertion's place and values, as the Tests tool shows a
    // panic's.
    let subs = by_name(&tree, "Math.Subs");
    let failure = tree.failure(subs).unwrap();
    let at = failure.location.clone().unwrap();
    assert!(at.path.ends_with("gt.cpp") && at.line == 6, "{at:?}");
    let c = failure.comparison.unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
    let (file, line, _) = tree.jump(subs).unwrap();
    assert_eq!((file, line), (p.root().join("gt.cpp"), 6));
    let truth = tree.failure(by_name(&tree, "Math.Truth")).unwrap();
    let c = truth.comparison.unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("true", "false"));
    assert_eq!(c.message.as_deref(), Some("a note"));
    // Each test's own place, from the report.
    let (_, line, _) = tree.jump(adds).unwrap();
    assert_eq!(line, 4);
    // Nothing left in the scratch folder.
    assert_eq!(std::fs::read_dir(&reports).unwrap().count(), 0);

    // The listing runs the built binary itself.
    let list = plan.list().unwrap();
    assert_eq!(
        Path::new(&list.command().program).file_stem().unwrap(),
        "gt"
    );
    assert!(Call::parse(&list.command().args).is_none());
    let mut listed = TestTree::new(list.dialect());
    run(list.as_ref(), &mut listed, Rerun::Partial);
    assert_eq!(listed.tests().len(), 10, "{:#?}", rows(&listed));
    let (_, line, _) = listed.jump(by_name(&listed, "Nums/P.Even/1")).unwrap();
    assert_eq!(line, 14);

    // Rerun the failed: only they run again.
    let failed = tree.failed();
    assert_eq!(failed.len(), 4);
    let again = plan.rerun_failed(&failed).unwrap();
    let console = run(again.as_ref(), &mut tree, Rerun::Failed);
    assert!(
        console.iter().all(|l| !l.contains("Running 10 tests")),
        "{console:?}"
    );
    for (name, want) in expect {
        assert_eq!(state(&tree, name), want, "{name}");
    }
    assert_eq!(tree.counts().total(), 10);
    // The debug row's filter runs exactly that test.
    let row = (TEST_BINARY.debug_one)(&source, &tree.test_id(subs).unwrap()).unwrap();
    assert_eq!(row.args, ["--gtest_filter=Math.Subs"]);
    assert_eq!(row.rest["target"], "gt");
}

const CATCH2_LISTS: &str = r#"cmake_minimum_required(VERSION 3.16)
project(fx CXX)
set(CMAKE_CXX_STANDARD 17)
find_package(Catch2 3 REQUIRED)
add_executable(ca ca.cpp)
target_link_libraries(ca Catch2::Catch2WithMain)
"#;

const CATCH2_SOURCE: &str = r#"#include <catch2/catch_test_macros.hpp>
#include <catch2/catch_template_test_macros.hpp>
#include <iostream>
int add(int a, int b) { return a + b; }
TEST_CASE("adds", "[math]") { std::cout << "out of adds" << std::endl; REQUIRE(add(1, 1) == 2); }
TEST_CASE("subs, with comma [x]", "[math]") {
  int a = 1;
  CHECK(add(a, 1) == 3);
}
TEST_CASE("sections") {
  SECTION("one") { REQUIRE(1 == 1); }
  SECTION("two") {
    SECTION("deep") { REQUIRE(1 == 2); }
  }
}
SCENARIO("vectors") {
  GIVEN("a vector") {
    WHEN("pushed") { THEN("grows") { REQUIRE(true); } }
  }
}
TEST_CASE("skipped") { SKIP("not today"); }
TEST_CASE("hidden", "[.]") {}
TEMPLATE_TEST_CASE("tmpl", "[t]", int, float) { REQUIRE(TestType(0) == 0); }
TEST_CASE("throws") { throw std::runtime_error("boom"); }
"#;

#[test]
fn catch2_runs_lists_and_reruns_through_the_launchers_call() {
    let Some(p) = project(
        "Catch2",
        &[("CMakeLists.txt", CATCH2_LISTS), ("ca.cpp", CATCH2_SOURCE)],
    ) else {
        return;
    };
    let prepared = scratch_setup(p.root());
    let call = Call {
        file: Some(p.root().join("ca.cpp")),
        ..Call::new(Action::Run, p.root().into(), p.build.clone())
    };
    let source = launcher(&call, p.root());
    assert!((TEST_BINARY.is_test)(&source));
    let plan = (TEST_BINARY.plan)(&source, &prepared).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    run(plan.as_ref(), &mut tree, Rerun::All);
    assert_eq!(tree.build_ok(), Some(true));
    let expect = [
        ("adds", State::Passed),
        ("subs, with comma [x]", State::Failed),
        ("sections", State::Failed),
        ("sections › one", State::Passed),
        ("sections › two", State::Failed),
        ("sections › two › deep", State::Failed),
        ("Scenario: vectors", State::Passed),
        ("skipped", State::Ignored),
        ("tmpl - int", State::Passed),
        ("tmpl - float", State::Passed),
        ("throws", State::Failed),
    ];
    for (name, want) in expect {
        assert_eq!(state(&tree, name), want, "{name}: {:#?}", rows(&tree));
    }
    // Eight cases; six sections, each inside the one around it.
    let shown = rows(&tree);
    assert_eq!(tree.counts().total(), 14, "{shown:#?}");
    let at = shown
        .iter()
        .position(|r| r == "  sections Failed")
        .unwrap_or_else(|| panic!("{shown:#?}"));
    assert_eq!(
        shown[at + 1..at + 4],
        ["    one Passed", "    two Failed", "      deep Failed"]
    );
    let deep = by_name(&tree, "sections › two › deep");
    assert_eq!(tree.jump(deep).unwrap().1, 13);
    assert_eq!(tree.jump(by_name(&tree, "sections › one")).unwrap().1, 11);
    // Debugging it: its case and the way to it.
    let row = (TEST_BINARY.debug_one)(&source, &tree.test_id(deep).unwrap()).unwrap();
    assert_eq!(row.args, ["sections", "-c", "two", "-c", "deep"]);
    // The suite is the executable's.
    assert!(rows(&tree).contains(&"ca Failed".to_string()));
    let adds = by_name(&tree, "adds");
    assert!(tree
        .node(adds)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("out of adds"));
    let subs = by_name(&tree, "subs, with comma [x]");
    let failure = tree.failure(subs).unwrap();
    let at = failure.location.clone().unwrap();
    assert!(at.path.ends_with("ca.cpp") && at.line == 8, "{at:?}");
    let c = failure.comparison.unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
    assert_eq!(tree.jump(subs).unwrap().1, 8);
    let deep = tree.failure(by_name(&tree, "sections")).unwrap();
    assert_eq!(deep.location.unwrap().line, 13);
    let thrown = tree.failure(by_name(&tree, "throws")).unwrap();
    assert!(thrown.message.contains("boom"), "{thrown:?}");
    assert_eq!(
        tree.node(by_name(&tree, "skipped"))
            .test
            .as_ref()
            .unwrap()
            .message
            .as_deref(),
        Some("not today")
    );
    // A passed case's place, from the case's own element.
    assert_eq!(tree.jump(adds).unwrap().1, 5);

    // The listing, run on the binary itself.
    let list = plan.list().unwrap();
    let mut listed = TestTree::new(list.dialect());
    run(list.as_ref(), &mut listed, Rerun::Partial);
    assert_eq!(listed.tests().len(), 8, "{:#?}", rows(&listed));
    assert_eq!(listed.jump(by_name(&listed, "tmpl - float")).unwrap().1, 23);

    // Rerun the failed, a name with a comma and brackets among them.
    let failed = tree.failed();
    // With the two failed sections, whose case runs once.
    assert_eq!(failed.len(), 5);
    let again = plan.rerun_failed(&failed).unwrap();
    let mut seen = TestTree::new(again.dialect());
    run(again.boxed().as_ref(), &mut seen, Rerun::All);
    let mut names: Vec<String> = seen
        .tests()
        .into_iter()
        .map(|id| seen.node(id).test.as_ref().unwrap().full_name.clone())
        .filter(|name| catch2::case_of(name).1.is_empty())
        .collect();
    names.sort();
    assert_eq!(names, ["sections", "subs, with comma [x]", "throws"]);
    run(again.as_ref(), &mut tree, Rerun::Failed);
    for (name, want) in expect {
        assert_eq!(state(&tree, name), want, "{name}");
    }

    // A gutter row's arguments: one section of a case.
    let imports = strings(&["catch2/catch_test_macros.hpp"]);
    let path = p.root().join("ca.cpp");
    let file = SourceFile {
        path: &path,
        root: p.root(),
        imports: &imports,
    };
    assert_eq!(
        (TEST_BINARY.claims_source)(&file),
        Some(p.root().to_path_buf())
    );
    let titles = |t: &[&str]| SourceTest {
        group: false,
        titles: t
            .iter()
            .map(|t| super::super::SourceTitle::exact(t))
            .collect(),
    };
    let rows_made = (TEST_BINARY.from_source)(
        &file,
        p.root(),
        &[
            titles(&["sections", "one"]),
            titles(&["Scenario: vectors", "Given: a vector"]),
        ],
    );
    for (row, case) in rows_made.iter().zip(["sections", "Scenario: vectors"]) {
        let row = row.as_ref().unwrap();
        let one = Call {
            args: row.args.clone(),
            ..call.clone()
        };
        let plan = (TEST_BINARY.plan)(&launcher(&one, p.root()), &prepared).unwrap();
        let mut tree = TestTree::new(plan.dialect());
        run(plan.as_ref(), &mut tree, Rerun::All);
        let cases = tree.tests().into_iter().filter(|id| {
            let name = &tree.node(*id).test.as_ref().unwrap().full_name;
            catch2::case_of(name).1.is_empty()
        });
        assert_eq!(cases.count(), 1, "{:#?}", rows(&tree));
        // Section `one` passes where the case as a whole fails.
        assert_eq!(state(&tree, case), State::Passed, "{:#?}", rows(&tree));
    }
}

#[test]
fn ctest_runs_lists_reruns_and_debugs_one_test() {
    let Some(p) = project(
        "CTest",
        &[("CMakeLists.txt", GTEST_LISTS), ("gt.cpp", GTEST_SOURCE)],
    ) else {
        return;
    };
    let reports = p.root().join("reports");
    std::fs::create_dir_all(&reports).unwrap();
    let prepared = scratch_setup(&reports);
    let call = Call {
        args: strings(&["-j", "4"]),
        ..Call::new(Action::Ctest, p.root().into(), p.build.clone())
    };
    let source = launcher(&call, p.root());
    assert!((CTEST.is_test)(&source));
    let plan = (CTEST.plan)(&source, &prepared).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    run(plan.as_ref(), &mut tree, Rerun::All);
    assert_eq!(tree.build_ok(), Some(true));
    let expect = [
        ("d.Math.Adds", State::Passed),
        ("d.Math.Subs", State::Failed),
        ("d.Math.Skips", State::Ignored),
        // gtest_discover_tests names a parameterised test by its value.
        ("d.Nums/P.Even/3", State::Failed),
        ("d.Ty.Zero<long>", State::Passed),
        ("gt", State::Failed),
        ("passes", State::Passed),
        ("skipme", State::Ignored),
    ];
    for (name, want) in expect {
        assert_eq!(state(&tree, name), want, "{name}: {:#?}", rows(&tree));
    }
    // One suite, the project's folder.
    let suite = p.root().file_name().unwrap().to_string_lossy().into_owned();
    assert!(rows(&tree)[0].starts_with(&suite), "{:#?}", rows(&tree));
    // The output from the JUnit file, the failure read from it.
    let subs = by_name(&tree, "d.Math.Subs");
    assert!(tree
        .node(subs)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("[ RUN      ] Math.Subs"));
    let failure = tree.failure(subs).unwrap();
    assert_eq!(failure.location.unwrap().line, 6);
    assert_eq!(failure.comparison.unwrap().right, "2");
    assert_eq!(
        tree.node(by_name(&tree, "skipme"))
            .test
            .as_ref()
            .unwrap()
            .message
            .as_deref(),
        Some("Disabled")
    );
    assert_eq!(std::fs::read_dir(&reports).unwrap().count(), 0);

    // The listing: `ctest --show-only`, a test of the program's own at its
    // place, another at its `add_test`.
    let list = plan.list().unwrap();
    assert_eq!(
        Call::parse(&list.command().args).map(|c| c.action),
        Some(Action::CtestList)
    );
    let mut listed = TestTree::new(list.dialect());
    run(list.as_ref(), &mut listed, Rerun::Partial);
    assert_eq!(
        listed.tests().len(),
        tree.tests().len(),
        "{:#?}",
        rows(&listed)
    );
    let (file, line, _) = listed.jump(by_name(&listed, "gt")).unwrap();
    assert_eq!((file, line), (p.root().join("CMakeLists.txt"), 8));
    for (name, line) in [
        ("passes", 4),
        ("d.Math.Subs", 5),
        // By its value and by its type, not the program's own name.
        ("d.Nums/P.Even/3", 14),
        ("d.Ty.Zero<long>", 19),
    ] {
        let at = listed.jump(by_name(&listed, name)).unwrap();
        assert_eq!((at.0, at.1), (p.root().join("gt.cpp"), line), "{name}");
    }

    // Rerun the failed: an anchored regular expression of their names.
    let failed = tree.failed();
    let names: Vec<&str> = failed.iter().map(|t| t.name.as_str()).collect();
    assert!(names.contains(&"d.Nums/P.Even/3"), "{names:?}");
    let again = plan.rerun_failed(&failed).unwrap();
    let mut seen = TestTree::new(again.dialect());
    run(again.boxed().as_ref(), &mut seen, Rerun::All);
    assert_eq!(seen.tests().len(), failed.len(), "{:#?}", rows(&seen));
    run(again.as_ref(), &mut tree, Rerun::Failed);
    for (name, want) in expect {
        assert_eq!(state(&tree, name), want, "{name}");
    }

    // Debugging one test: its own command, folder and environment.
    let test = tree.test_id(by_name(&tree, "passes")).unwrap();
    assert!(
        (CTEST.debug_one)(&source, &test).is_none(),
        "drawing the button starts no ctest"
    );
    let asked = std::sync::atomic::AtomicBool::new(false);
    let ask = CTEST.debug_ask.unwrap();
    let row = ask(&source, &test, &asked).unwrap();
    assert_eq!(row.kind, "command");
    // `build/gt`, or `build\Debug\gt.exe` in a multi-configuration folder.
    let reply = Reply::read(&p.build).unwrap();
    let gt = reply.config(Some("Debug")).unwrap().target("gt").unwrap();
    assert_eq!(
        row.program.as_deref().map(Path::new),
        gt.executable(),
        "{:?}",
        row.program
    );
    assert_eq!(row.args, ["--gtest_filter=Math.Adds"]);
    assert_eq!(row.working_dir.as_deref().map(Path::new), Some(p.root()));
    assert_eq!(row.environment.get("WEEP_A").map(String::as_str), Some("1"));
    // A test the folder no longer has, and a question given up.
    let gone = TestId {
        name: "gone".into(),
        ..test.clone()
    };
    let e = ask(&source, &gone, &asked).unwrap_err();
    assert!(e.contains("no command for 'gone'"), "{e}");
    let late = ctest_debug_within(&source, &test, &asked, Duration::ZERO);
    assert!(
        late.is_ok() || late.unwrap_err().contains("did not answer"),
        "a limit is said"
    );
    asked.store(true, std::sync::atomic::Ordering::Relaxed);
    assert!(ask(&source, &test, &asked).is_err());
}
