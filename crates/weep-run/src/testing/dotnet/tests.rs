//! The .NET runner through the seam: its plans' arguments, its reader on
//! console lines and TRX files captured from real runs of WEEP's own test
//! projects (`fixtures/`, paths shortened to `/w`, stack traces to their
//! first frame), and runs against the real SDK with xUnit, NUnit and
//! MSTest in C# and F#.
//!
//! The real runs need the frameworks' packages, which come from
//! nuget.org; the tests never reach the network, so they take them from a
//! folder primed once (a NuGet global packages folder holding
//! Microsoft.NET.Test.Sdk, xunit, xunit.runner.visualstudio, xunit.v3,
//! NUnit, NUnit3TestAdapter, MSTest.TestAdapter and MSTest.TestFramework)
//! named by `WEEP_TEST_NUGET_PACKAGES`, and skip with a message without
//! it:
//!
//! ```text
//! cargo test -p weep-run --no-run
//! nix-shell -p dotnet-sdk_10 --run 'HOME=<s> DOTNET_CLI_HOME=<s> \
//!   WEEP_TEST_NUGET_PACKAGES=<primed> TMPDIR=/tmp/<short> <test binary> testing::dotnet::'
//! ```

use super::*;
use crate::testing::{NodeId, Rerun, State};
use crate::{Event, Run};
use serde_json::json;
use std::time::Instant;

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

fn dotnet_test(args: &[&str], cwd: &Path) -> Command {
    let mut args = strings(args);
    args.insert(0, "test".into());
    Command {
        program: "dotnet".into(),
        display: format!("dotnet {}", args.join(" ")),
        args,
        cwd: cwd.to_path_buf(),
        env: Vec::new(),
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn the_runner_is_found_by_the_tables_name_and_takes_dotnet_test() {
    assert_eq!(
        crate::testing::runner(ID).map(|r| r.id.to_string()),
        Some(ID.to_string())
    );
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    assert!(is_test(&dotnet_test(&["A.csproj", "--no-restore"], root)));
    assert!(is_test(&Command {
        program: "/usr/share/dotnet/dotnet".into(),
        ..dotnet_test(&[], root)
    }));
    // A listing, the help, another command: not followed.
    assert!(!is_test(&dotnet_test(&["--list-tests"], root)));
    assert!(!is_test(&dotnet_test(&["-h"], root)));
    assert!(!is_test(&Command {
        args: strings(&["build"]),
        ..dotnet_test(&[], root)
    }));
    // Arguments after `--` are run settings, not ours.
    assert!(is_test(&dotnet_test(
        &["--", "RunConfiguration.X=--help"],
        root
    )));

    // Microsoft.Testing.Platform's: by global.json, or by the project.
    write(
        &root.join("v3/V3.csproj"),
        r#"<Project Sdk="Microsoft.NET.Sdk"><ItemGroup><PackageReference Include="xunit.v3" Version="4.0.4" /></ItemGroup></Project>"#,
    );
    write(
        &root.join("x/X.csproj"),
        r#"<Project Sdk="Microsoft.NET.Sdk"><ItemGroup><PackageReference Include="xunit" Version="2.9.3" /></ItemGroup></Project>"#,
    );
    assert!(!is_test(&dotnet_test(&["v3/V3.csproj"], root)));
    assert!(is_test(&dotnet_test(&["x/X.csproj"], root)));
    assert_eq!(
        target(&dotnet_test(&["--filter", "A", "x/X.csproj"], root)),
        root.join("x/X.csproj")
    );
    write(
        &root.join("global.json"),
        r#"{"test": {"runner": "Microsoft.Testing.Platform"}}"#,
    );
    assert!(!is_test(&dotnet_test(&["x/X.csproj"], root)));
}

#[test]
fn a_runs_arguments_add_the_loggers_and_keep_the_users() {
    let results = Path::new("/c/test-reports/weep-dotnet-1-0");
    assert_eq!(
        run_args(
            &strings(&[
                "test",
                "A.csproj",
                "--no-restore",
                "--logger",
                "console;verbosity=minimal",
                "--logger",
                "html",
                "--results-directory",
                "/mine",
            ]),
            results
        ),
        strings(&[
            "test",
            "A.csproj",
            "--no-restore",
            "--logger",
            "html",
            "--logger",
            "console;verbosity=normal",
            "--logger",
            "trx;LogFilePrefix=weep",
            "--results-directory",
            "/c/test-reports/weep-dotnet-1-0",
            "--",
            NUNIT_FULL_NAMES,
        ])
    );
    // Run settings after `--` stay there, ours with them.
    assert_eq!(
        run_args(
            &strings(&["test", "--", "MSTest.Parallelize.Workers=1"]),
            results
        )[7..],
        strings(&["--", "MSTest.Parallelize.Workers=1", NUNIT_FULL_NAMES])
    );
}

#[test]
fn a_test_is_debugged_as_a_row_of_its_project_narrowed_to_its_method() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("T.csproj");
    std::fs::write(&project, "<Project />").unwrap();
    let origin = Command {
        program: "dotnet".into(),
        args: strings(&[
            "test",
            &project.display().to_string(),
            "--no-restore",
            "--framework",
            "net10.0",
            "--filter",
            "FullyQualifiedName~Demo.X.",
        ]),
        cwd: dir.path().to_path_buf(),
        env: vec![("WHO".into(), "run".into())],
        display: String::new(),
    };
    let test = TestId {
        suite: Default::default(),
        name: "Demo.X.MathTests.Even(a: 2, b: 3)".into(),
    };
    let row = (DOTNET_TEST.debug_one)(&origin, &test).unwrap();
    assert_eq!(row.kind, crate::dotnet::TEST);
    assert_eq!(row.name, "Even");
    assert_eq!(row.environment.get("WHO").map(String::as_str), Some("run"));
    let command = row.command(dir.path(), None).unwrap();
    assert_eq!(
        command.args,
        strings(&[
            "test",
            &project.display().to_string(),
            "--no-restore",
            "--framework",
            "net10.0",
            "--filter",
            "FullyQualifiedName=Demo.X.MathTests.Even",
        ])
    );
    assert_eq!(command.cwd, dir.path());
    // Not a test run: nothing to debug.
    let other = Command {
        args: strings(&["build"]),
        ..origin
    };
    assert!((DOTNET_TEST.debug_one)(&other, &test).is_none());
}

#[test]
fn reruns_filter_by_the_full_name() {
    assert_eq!(
        qualified_name("Demo.X.MathTests.Even(a: 2, b: 3)"),
        "Demo.X.MathTests.Even"
    );
    assert_eq!(
        qualified_name("Demo.M.MathTests.Even (2,3)"),
        "Demo.M.MathTests.Even"
    );
    assert_eq!(
        filter_of(&[
            "Demo.X.MathTests.Even(a: 2, b: 3)",
            "Demo.X.MathTests.Even(a: 3, b: 4)",
            "Demo.X.MathTests+Inner.Nested",
            "Demo.XFs.Tests.adds two",
        ]),
        "FullyQualifiedName=Demo.X.MathTests.Even|FullyQualifiedName=Demo.X.MathTests+Inner.Nested|FullyQualifiedName=Demo.XFs.Tests.adds two"
    );
    assert_eq!(
        filtered(
            &strings(&["test", "--filter", "Category=Slow", "--", "X=1"]),
            "FullyQualifiedName=A.B"
        ),
        strings(&["test", "--filter", "FullyQualifiedName=A.B", "--", "X=1"])
    );
    assert_eq!(crate::dotnet::filter_value("A.B(1,2)"), r"A.B\(1,2\)");
}

#[test]
fn a_tests_name_reads_as_namespace_class_method_and_row() {
    let parts = |name: &str| {
        let p = path(name);
        let mut all = p.groups.clone();
        all.push(p.leaf);
        all
    };
    assert_eq!(
        parts("Demo.X.MathTests.Adds"),
        ["Demo.X", "MathTests", "Adds"]
    );
    assert_eq!(
        parts("Demo.X.MathTests+Inner.Nested"),
        ["Demo.X", "MathTests", "Inner", "Nested"]
    );
    assert_eq!(
        parts("Demo.X.MathTests.Even(a: 1.5, b: 2)"),
        ["Demo.X", "MathTests", "Even", "Even(a: 1.5, b: 2)"]
    );
    assert_eq!(
        parts("Demo.M.MathTests.Even (2,3)"),
        ["Demo.M", "MathTests", "Even", "Even (2,3)"]
    );
    assert_eq!(parts("Tests.adds two"), ["Tests", "adds two"]);
    assert_eq!(parts("plain"), ["plain"]);
    // Live names the TRX file names the same way; the others wait for it.
    assert!(is_full_name("Demo.X.MathTests.Even(a: 1, b: 2)"));
    assert!(is_full_name("Demo.XFs.Tests.adds two"));
    assert!(!is_full_name("Even (1,2)"));
    assert!(!is_full_name("Adds 1.5"));
    assert_eq!(short_framework(".NETCoreApp,Version=v10.0"), "net10.0");
    assert_eq!(short_framework(".NETFramework,Version=v4.8"), "net48");
}

#[test]
fn the_frameworks_failures_give_their_sides_and_places() {
    let xunit = failures::failure(
        "Assert.Equal() Failure: Strings differ\n           ↓ (pos 0)\nExpected: \"expected text\"\nActual:   \"actual text\"\n           ↑ (pos 0)",
        Some("   at Demo.X.MathTests.Fails() in /w/XCs/Tests.cs:line 9\n   at System.Reflection.X()"),
    )
    .unwrap();
    let c = xunit.comparison.clone().unwrap();
    assert_eq!(
        (c.left.as_str(), c.right.as_str()),
        ("\"expected text\"", "\"actual text\"")
    );
    assert_eq!(
        failures::texts(&c),
        ("expected text".to_string(), "actual text".to_string())
    );
    assert_eq!(
        c.message.as_deref(),
        Some("Assert.Equal() Failure: Strings differ\n↓ (pos 0)")
    );
    let at = xunit.location.unwrap();
    assert_eq!((at.path.as_str(), at.line), ("/w/XCs/Tests.cs", 9));

    let nunit =
        failures::comparison("  Assert.That(b, Is.EqualTo(4))\n  Expected: 4\n  But was:  3\n")
            .unwrap();
    assert_eq!((nunit.left.as_str(), nunit.right.as_str()), ("4", "3"));
    let mstest = failures::comparison(
        "Assertion failed. Expected values to be equal.\n\nexpected: 4\nactual:   3\n\nAssert.AreEqual(4, b)",
    )
    .unwrap();
    assert_eq!((mstest.left.as_str(), mstest.right.as_str()), ("4", "3"));
    let old = failures::comparison("Assert.AreEqual failed. Expected:<4>. Actual:<3>. ").unwrap();
    assert_eq!((old.left.as_str(), old.right.as_str()), ("4", "3"));
    assert_eq!(
        failures::comparison("System.InvalidOperationException : boom"),
        None
    );
    // The console's block, where no result said it.
    let f = failures::from_output(
        "",
        Some("Error Message:\n inner says no\nStack Trace:\n   at A.B() in C:\\w\\T.cs:line 18"),
    )
    .unwrap();
    assert_eq!(f.message, "inner says no");
    assert_eq!(f.location.unwrap().path, "C:\\w\\T.cs");
}

#[test]
fn trx_files_name_every_test_by_its_class() {
    let read = |text: &str| -> Vec<(String, Option<Outcome>)> {
        trx::read(text)
            .into_iter()
            .map(|r| (r.name, r.outcome))
            .collect()
    };
    let mut nunit = read(include_str!("fixtures/nunit.trx"));
    nunit.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        nunit,
        [
            ("Demo.N.MathTests.Adds".to_string(), Some(Outcome::Passed)),
            ("Demo.N.MathTests.Even(1,2)".into(), Some(Outcome::Passed)),
            ("Demo.N.MathTests.Even(2,3)".into(), Some(Outcome::Failed)),
            ("Demo.N.MathTests.Fails".into(), Some(Outcome::Failed)),
            ("Demo.N.MathTests.Skipped".into(), Some(Outcome::Ignored)),
            ("Demo.N.MathTests.Throws".into(), Some(Outcome::Failed)),
        ]
    );
    let mstest = trx::read(include_str!("fixtures/mstest.trx"));
    let even = mstest
        .iter()
        .find(|r| r.name == "Demo.M.MathTests.Even (2,3)")
        .unwrap();
    assert_eq!(
        (even.class.as_str(), even.method.as_str()),
        ("Demo.M.MathTests", "Even")
    );
    assert_eq!(even.assembly, "/w/MCs/bin/Debug/net10.0/MCs.dll");
    let adds = mstest.iter().find(|r| r.name.ends_with(".Adds")).unwrap();
    assert_eq!(adds.stdout.as_deref(), Some("hello from adds"));
    assert!(adds.duration.unwrap() > Duration::from_millis(9));
    let fs = read(include_str!("fixtures/xunit-fsharp.trx"));
    assert!(fs.contains(&(
        "Demo.XFs.Tests+Holder.in a class".into(),
        Some(Outcome::Passed)
    )));
    assert!(fs.contains(&("Demo.XFs.Tests.even(n: 1)".into(), Some(Outcome::Failed))));
}

/// The rows of a tree as `path state`, sorted.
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
    tree.tests()
        .into_iter()
        .find(|id| tree.node(*id).test.as_ref().unwrap().full_name == name)
        .unwrap_or_else(|| panic!("no test {name}: {:#?}", rows(tree)))
}

/// A captured run fed to the reader: the console's lines, its TRX file
/// written where its `Results File:` line says.
fn replay(console: &str, trx: &str, trx_name: &str) -> (TestTree, Vec<String>, usize) {
    let dir = tempfile::tempdir().unwrap();
    let results = dir.path().join("results");
    std::fs::create_dir_all(&results).unwrap();
    let file = results.join(trx_name);
    std::fs::write(&file, trx).unwrap();
    let mut reader = DotnetReader::new(results.clone(), "/w".into(), "/w/X.csproj".into());
    let mut tree = TestTree::new(DIALECT);
    tree.begin_run(Rerun::All);
    let mut text = Vec::new();
    let mut live = 0;
    let mut finished_before_file = true;
    for line in console.lines() {
        let line = match line.strip_prefix("Results File: ") {
            Some(_) => {
                finished_before_file = false;
                format!("Results File: {}", file.display())
            }
            None => line.to_string(),
        };
        for event in reader.feed(Stream::Stdout, &line) {
            if matches!(event, TestEvent::Finished { .. }) && finished_before_file {
                live += 1;
            }
            if let TestEvent::Text { line, .. } = &event {
                text.push(line.clone());
            }
            tree.apply(&event);
        }
    }
    for event in reader.finish() {
        tree.apply(&event);
    }
    tree.finish_run(true);
    assert!(!results.exists(), "the results folder is removed");
    (tree, text, live)
}

#[test]
fn xunits_run_reads_live_and_then_from_its_file() {
    let (tree, text, live) = replay(
        include_str!("fixtures/xunit.console"),
        include_str!("fixtures/xunit.trx"),
        "weep_net10.0_1.trx",
    );
    // Every result line named its test in full: all came as they ended.
    assert_eq!(live, 7);
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (2, 4, 1));
    assert_eq!(tree.build_ok(), Some(true));
    assert!(rows(&tree).contains(&"/XCs/Demo.X/MathTests/Even/Even(a: 2, b: 3) Failed".to_string()));
    assert!(rows(&tree).contains(&"/XCs/Demo.X/MathTests/Inner/Nested Failed".to_string()));
    let fails = by_name(&tree, "Demo.X.MathTests.Fails");
    let failure = tree.failure(fails).unwrap();
    let sides = failure.comparison.unwrap();
    assert_eq!(
        failures::texts(&sides),
        ("expected text".into(), "actual text".into())
    );
    assert_eq!(failure.location.unwrap().line, 9);
    // The output pane shows the message and the stack.
    let output = &tree.node(fails).test.as_ref().unwrap().output;
    assert!(
        output.starts_with("Assert.Equal() Failure: Strings differ\n"),
        "{output}"
    );
    assert!(output.contains("in /w/XCs/Tests.cs:line 9"), "{output}");
    let skipped = by_name(&tree, "Demo.X.MathTests.Skipped");
    assert_eq!(
        tree.node(skipped).test.as_ref().unwrap().message.as_deref(),
        Some("not today")
    );
    // The result lines are the tree's; the rest is the console's.
    assert!(text.iter().all(|l| !l.starts_with("  Passed ")));
    assert!(text.iter().any(|l| l.contains("Total tests: 7")));
}

#[test]
fn mstests_short_names_wait_for_its_file() {
    let (tree, text, live) = replay(
        include_str!("fixtures/mstest.console"),
        include_str!("fixtures/mstest.trx"),
        "weep_net10.0_1.trx",
    );
    assert_eq!(live, 0);
    assert!(text.iter().any(|l| l == "  Passed Adds [9 ms]"));
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (2, 3, 1));
    let adds = by_name(&tree, "Demo.M.MathTests.Adds");
    assert_eq!(
        tree.node(adds).test.as_ref().unwrap().output,
        "hello from adds\n"
    );
    let even = by_name(&tree, "Demo.M.MathTests.Even (2,3)");
    let sides = tree.failure(even).unwrap().comparison.unwrap();
    assert_eq!((sides.left.as_str(), sides.right.as_str()), ("4", "3"));
    let throws = tree
        .failure(by_name(&tree, "Demo.M.MathTests.Throws"))
        .unwrap();
    assert!(throws
        .message
        .starts_with("Test method Demo.M.MathTests.Throws threw exception:\nSystem"));
    assert_eq!(throws.location.unwrap().line, 18);
}

#[test]
fn a_run_with_no_test_assembly_failed_to_build_and_a_restore_is_said() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("X/X.csproj");
    write(&project, "<Project />");
    let mut reader = DotnetReader::new(dir.path().join("r"), dir.path().into(), project.clone());
    assert!(reader.feed(Stream::Stdout, "Build started").len() == 1);
    let events = reader.finish();
    assert!(events.contains(&TestEvent::BuildFinished { success: false }));
    let said = events.iter().any(|e| {
        matches!(e, TestEvent::Text { line, .. }
            if line.contains("is not restored") && line.contains("dotnet restore"))
    });
    assert!(said, "{events:?}");
    // The platform's refusal, said in WEEP's words.
    let mut reader = DotnetReader::new(dir.path().join("r"), dir.path().into(), project);
    let events = reader.feed(Stream::Stdout, "/n/Microsoft.Testing.Platform.MSBuild.targets(395,5): error : Testing with VSTest target is no longer supported by Microsoft.Testing.Platform on .NET 10 SDK and later. [/w/V3/V3.csproj]");
    assert!(matches!(&events[1], TestEvent::Text { line, .. }
        if line.starts_with("WEEP: /w/V3/V3.csproj runs its tests on Microsoft.Testing.Platform")));
}

#[test]
fn the_gutters_tests_are_rows_of_their_test_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        &root.join("T/T.csproj"),
        r#"<Project Sdk="Microsoft.NET.Sdk"><ItemGroup><PackageReference Include="NUnit" Version="5.0.0" /></ItemGroup></Project>"#,
    );
    write(&root.join("T/MathTests.cs"), "");
    write(
        &root.join("App/App.csproj"),
        "<Project><PropertyGroup><OutputType>Exe</OutputType></PropertyGroup></Project>",
    );
    write(&root.join("App/P.cs"), "");
    let file = root.join("T/MathTests.cs");
    let source = SourceFile {
        path: &file,
        root,
        imports: &[],
    };
    assert_eq!(claims_source(&source), Some(root.join("T")));
    let other = root.join("App/P.cs");
    assert_eq!(
        claims_source(&SourceFile {
            path: &other,
            ..source
        }),
        None
    );
    let title = |t: &str| crate::testing::SourceTitle::exact(t);
    let tests = [
        SourceTest {
            group: true,
            titles: vec![title("Demo.MathTests")],
        },
        SourceTest {
            group: false,
            titles: vec![title("Demo.MathTests"), title("Adds")],
        },
        SourceTest {
            group: false,
            titles: vec![title("Demo.MathTests"), title("Inner"), title("Nested")],
        },
    ];
    let configs = (DOTNET_TEST.from_source)(&source, &root.join("T"), &tests);
    let fields: Vec<(String, Option<String>, Option<String>)> = configs
        .iter()
        .map(|c| {
            let c = c.as_ref().unwrap();
            assert_eq!(c.kind, crate::dotnet::TEST);
            assert_eq!(c.rest["path"], "T/T.csproj");
            let get = |k: &str| c.rest.get(k).and_then(|v| v.as_str()).map(str::to_string);
            (c.name.clone(), get("namespace"), get("testId"))
        })
        .collect();
    assert_eq!(
        fields,
        [
            ("Demo.MathTests".into(), Some("Demo.MathTests".into()), None),
            ("Adds".into(), None, Some("Demo.MathTests.Adds".into())),
            (
                "Nested".into(),
                None,
                Some("Demo.MathTests+Inner.Nested".into())
            ),
        ]
    );
    // Each row's command filters to its tests.
    let command = configs[2].as_ref().unwrap().command(root, None).unwrap();
    assert!(command.args.ends_with(&strings(&[
        "--no-restore",
        "--filter",
        "FullyQualifiedName=Demo.MathTests+Inner.Nested"
    ])));
    assert!(is_test(&command));
    let command = configs[0].as_ref().unwrap().command(root, None).unwrap();
    assert_eq!(
        command.args.last().unwrap(),
        "FullyQualifiedName~Demo.MathTests.|FullyQualifiedName~Demo.MathTests+"
    );
}

// ---- against the real SDK and frameworks ----------------------------------------------

/// No package source: a restore finds what it needs in the primed folder
/// and nothing on the network.
const NUGET_CONFIG: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n  <packageSources>\n    <clear />\n  </packageSources>\n</configuration>\n";

/// The packages the real runs need, by their folder names in a NuGet
/// global packages folder.
const PACKAGES: [&str; 8] = [
    "microsoft.net.test.sdk",
    "xunit",
    "xunit.runner.visualstudio",
    "xunit.v3",
    "nunit",
    "nunit3testadapter",
    "mstest.testadapter",
    "mstest.testframework",
];

/// The primed packages folder, when the run is set up for the real SDK.
fn primed() -> Option<PathBuf> {
    let dotnet = weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref());
    if dotnet.is_none() {
        eprintln!("skipped: no dotnet on PATH (nix-shell -p dotnet-sdk_10)");
        return None;
    }
    if std::env::var_os("DOTNET_CLI_HOME").is_none() {
        eprintln!("skipped: set a scratch DOTNET_CLI_HOME and HOME to run against the SDK");
        return None;
    }
    let Some(folder) = std::env::var_os("WEEP_TEST_NUGET_PACKAGES").map(PathBuf::from) else {
        eprintln!(
            "skipped: WEEP_TEST_NUGET_PACKAGES names no folder of test packages. To prime one \
             (once, from nuget.org): restore a project referencing Microsoft.NET.Test.Sdk, xunit 2, \
             xunit.runner.visualstudio, xunit.v3, NUnit, NUnit3TestAdapter, MSTest.TestAdapter and \
             MSTest.TestFramework with NUGET_PACKAGES=<folder>, then set WEEP_TEST_NUGET_PACKAGES=<folder>"
        );
        return None;
    };
    let missing: Vec<&str> = PACKAGES
        .iter()
        .copied()
        .filter(|p| !folder.join(p).is_dir())
        .collect();
    if !missing.is_empty() {
        eprintln!("skipped: {} lacks {}", folder.display(), missing.join(", "));
        return None;
    }
    Some(folder)
}

/// The highest version of a package in the folder.
fn version(folder: &Path, package: &str) -> String {
    let key =
        |v: &str| -> Vec<u64> { v.split(['.', '-']).filter_map(|p| p.parse().ok()).collect() };
    std::fs::read_dir(folder.join(package))
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .max_by_key(|v| key(v))
        .unwrap()
}

/// A test project's file referencing `packages`.
fn project(folder: &Path, compile: Option<&str>, packages: &[&str], more: &str) -> String {
    let refs: String = packages
        .iter()
        .map(|p| {
            format!(
                "<PackageReference Include=\"{p}\" Version=\"{}\" />",
                version(folder, &p.to_ascii_lowercase())
            )
        })
        .collect();
    let compile = compile
        .map(|f| format!("<Compile Include=\"{f}\" />"))
        .unwrap_or_default();
    format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework><IsPackable>false</IsPackable><NoWarn>$(NoWarn);xUnit2020;MSTEST0025;MSTEST0032;MSTEST0044;NUnit2007</NoWarn>{more}</PropertyGroup><ItemGroup>{compile}{refs}</ItemGroup></Project>"
    )
}

/// The environment of the fixtures' runs: the primed folder as the
/// packages folder.
fn env(folder: &Path) -> Vec<(String, String)> {
    vec![("NUGET_PACKAGES".into(), folder.display().to_string())]
}

fn restore(root: &Path, what: &str, folder: &Path) {
    let out = std::process::Command::new("dotnet")
        .args(["restore", what, "--disable-build-servers"])
        .current_dir(root)
        .envs(crate::dotnet::environment(root))
        .envs(env(folder))
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "the offline restore of {what} failed: {}",
        String::from_utf8_lossy(&out.stdout)
    );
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
        assert!(started.elapsed() < Duration::from_secs(300), "{console:#?}");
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
        std::thread::sleep(Duration::from_millis(5));
    }
    tree.finish_run(true);
    (console, code)
}

/// A `dotnet-test-experimental` row's plan, the runner having claimed its
/// command.
fn plan_of(row: serde_json::Value, root: &Path, folder: &Path, cache: &Path) -> Box<dyn Plan> {
    let mut row: RunConfig = serde_json::from_value(row).unwrap();
    row.environment = env(folder).into_iter().collect();
    // The SDK's compiler server stays after a build otherwise.
    row.args.push("--disable-build-servers".into());
    let source = row.command(root, None).unwrap();
    let claims: Vec<String> = crate::testing::runners()
        .iter()
        .filter(|r| (r.is_test)(&source))
        .map(|r| r.id.to_string())
        .collect();
    assert_eq!(claims, [ID], "{source:?}");
    let prepared = (DOTNET_TEST.setup)(Some(cache), None, &source);
    (DOTNET_TEST.plan)(&source, &prepared).unwrap()
}

/// Each framework's fixture: the same five tests under one name, in C#
/// or F#: `Adds` passes and prints, `Fails` compares two strings, `Skipped`
/// is skipped, `Even` is a theory of two rows that pass.
struct Fixture {
    dir: &'static str,
    ext: &'static str,
    packages: &'static [&'static str],
    source: &'static str,
}

const FIXTURES: [Fixture; 6] = [
    Fixture {
        dir: "XunitCs",
        ext: "csproj",
        packages: &[
            "Microsoft.NET.Test.Sdk",
            "xunit",
            "xunit.runner.visualstudio",
        ],
        source: r#"using Xunit;
namespace Demo.T;
public class MathTests
{
    [Fact] public void Adds() { System.Console.WriteLine("hello"); Assert.Equal(2, 1 + 1); }
    [Fact] public void Fails() { Assert.Equal("expected text", "actual text"); }
    [Fact(Skip = "not today")] public void Skipped() { }
    [Theory, InlineData(2), InlineData(4)] public void Even(int n) { Assert.Equal(0, n % 2); }
}
"#,
    },
    Fixture {
        dir: "NunitCs",
        ext: "csproj",
        packages: &["Microsoft.NET.Test.Sdk", "NUnit", "NUnit3TestAdapter"],
        source: r#"using NUnit.Framework;
namespace Demo.T;
public class MathTests
{
    [Test] public void Adds() { System.Console.WriteLine("hello"); Assert.That(1 + 1, Is.EqualTo(2)); }
    [Test] public void Fails() { Assert.That("actual text", Is.EqualTo("expected text")); }
    [Test, Ignore("not today")] public void Skipped() { }
    [TestCase(2)] [TestCase(4)] public void Even(int n) { Assert.That(n % 2, Is.EqualTo(0)); }
}
"#,
    },
    Fixture {
        dir: "MstestCs",
        ext: "csproj",
        packages: &[
            "Microsoft.NET.Test.Sdk",
            "MSTest.TestAdapter",
            "MSTest.TestFramework",
        ],
        source: r#"using Microsoft.VisualStudio.TestTools.UnitTesting;
namespace Demo.T;
[TestClass]
public class MathTests
{
    [TestMethod] public void Adds() { System.Console.WriteLine("hello"); Assert.AreEqual(2, 1 + 1); }
    [TestMethod] public void Fails() { Assert.AreEqual("expected text", "actual text"); }
    [TestMethod, Ignore("not today")] public void Skipped() { }
    [TestMethod, DataRow(2), DataRow(4)] public void Even(int n) { Assert.AreEqual(0, n % 2); }
}
"#,
    },
    Fixture {
        dir: "XunitFs",
        ext: "fsproj",
        packages: &[
            "Microsoft.NET.Test.Sdk",
            "xunit",
            "xunit.runner.visualstudio",
        ],
        source: r#"module Demo.T.MathTests

open Xunit

[<Fact>]
let Adds () = printfn "hello"; Assert.Equal(2, 1 + 1)
[<Fact>]
let Fails () = Assert.Equal("expected text", "actual text")
[<Fact(Skip = "not today")>]
let Skipped () = ()
[<Theory; InlineData(2); InlineData(4)>]
let Even (n: int) = Assert.Equal(0, n % 2)
"#,
    },
    Fixture {
        dir: "NunitFs",
        ext: "fsproj",
        packages: &["Microsoft.NET.Test.Sdk", "NUnit", "NUnit3TestAdapter"],
        source: r#"namespace Demo.T

open NUnit.Framework

type MathTests() =
    [<Test>]
    member _.Adds() = printfn "hello"; Assert.That(1 + 1, Is.EqualTo(2))
    [<Test>]
    member _.Fails() = Assert.That("actual text", Is.EqualTo("expected text"))
    [<Test; Ignore("not today")>]
    member _.Skipped() = ()
    [<TestCase(2); TestCase(4)>]
    member _.Even(n: int) = Assert.That(n % 2, Is.EqualTo(0))
"#,
    },
    Fixture {
        dir: "MstestFs",
        ext: "fsproj",
        packages: &[
            "Microsoft.NET.Test.Sdk",
            "MSTest.TestAdapter",
            "MSTest.TestFramework",
        ],
        source: r#"namespace Demo.T

open Microsoft.VisualStudio.TestTools.UnitTesting

[<TestClass>]
type MathTests() =
    [<TestMethod>]
    member _.Adds() = printfn "hello"; Assert.AreEqual(2, 1 + 1)
    [<TestMethod>]
    member _.Fails() = Assert.AreEqual("expected text", "actual text")
    [<TestMethod; Ignore("not today")>]
    member _.Skipped() = ()
    [<TestMethod; DataRow(2); DataRow(4)>]
    member _.Even(n: int) = Assert.AreEqual(0, n % 2)
"#,
    },
];

#[test]
fn the_real_frameworks_run_rerun_and_run_one_test() {
    let Some(folder) = primed() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = resolved(dir.path());
    let root = root.as_path();
    let cache = root.join(".cache");
    write(&root.join("nuget.config"), NUGET_CONFIG);
    for f in &FIXTURES {
        let file = if f.ext == "fsproj" {
            "Tests.fs"
        } else {
            "Tests.cs"
        };
        let compile = (f.ext == "fsproj").then_some(file);
        write(
            &root.join(f.dir).join(format!("{}.{}", f.dir, f.ext)),
            &project(&folder, compile, f.packages, ""),
        );
        write(&root.join(f.dir).join(file), f.source);
        restore(root, f.dir, &folder);
    }
    for f in &FIXTURES {
        let path = format!("{}/{}.{}", f.dir, f.dir, f.ext);
        let source_file = root.join(f.dir).join(if f.ext == "fsproj" {
            "Tests.fs"
        } else {
            "Tests.cs"
        });
        let fails_line = f
            .source
            .lines()
            .position(|l| l.contains("\"expected text\""))
            .unwrap() as u32
            + 1;
        // The whole project.
        let plan = plan_of(
            json!({"type": "dotnet-test-experimental", "name": f.dir, "path": path}),
            root,
            &folder,
            &cache,
        );
        assert!(plan.command().args.contains(&"--no-restore".to_string()));
        let mut tree = TestTree::new(plan.dialect());
        let (console, code) = run(plan.as_ref(), &mut tree, Rerun::All);
        let counts = tree.counts();
        assert_eq!(
            (counts.passed, counts.failed, counts.ignored),
            (3, 1, 1),
            "{}: {:#?}\n{console:#?}",
            f.dir,
            rows(&tree)
        );
        assert_eq!(code, Some(1));
        let fails = by_name(&tree, "Demo.T.MathTests.Fails");
        let failure = tree.failure(fails).unwrap();
        let sides = failure
            .comparison
            .clone()
            .unwrap_or_else(|| panic!("{}: {failure:?}", f.dir));
        assert_eq!(
            failures::texts(&sides),
            ("expected text".into(), "actual text".into()),
            "{}",
            f.dir
        );
        let at = failure.location.unwrap();
        assert_eq!(
            (Path::new(&at.path), at.line),
            (source_file.as_path(), fails_line),
            "{}",
            f.dir
        );
        let adds = by_name(&tree, "Demo.T.MathTests.Adds");
        assert_eq!(tree.node(adds).state, State::Passed);
        if f.dir.starts_with("Xunit") {
            // xUnit v2 keeps no Console output of a test.
        } else {
            assert_eq!(
                tree.node(adds).test.as_ref().unwrap().output.trim(),
                "hello",
                "{}",
                f.dir
            );
        }
        let skipped = by_name(&tree, "Demo.T.MathTests.Skipped");
        assert_eq!(tree.node(skipped).state, State::Ignored, "{}", f.dir);
        let even: Vec<String> = tree
            .tests()
            .into_iter()
            .map(|id| tree.node(id).test.as_ref().unwrap().full_name.clone())
            .filter(|n| n.contains(".Even"))
            .collect();
        assert_eq!(even.len(), 2, "{}: {even:?}", f.dir);
        // The results folder of the run is gone.
        let left: Vec<_> = std::fs::read_dir(cache.join("test-reports"))
            .unwrap()
            .collect();
        assert!(left.is_empty(), "{left:?}");

        // Rerun failed: only `Fails`.
        let again = plan.rerun_failed(&tree.failed()).unwrap();
        assert!(again
            .command()
            .args
            .contains(&"FullyQualifiedName=Demo.T.MathTests.Fails".to_string()));
        let mut rerun = TestTree::new(again.dialect());
        run(again.as_ref(), &mut rerun, Rerun::Failed);
        let counts = rerun.counts();
        assert_eq!(
            (counts.passed, counts.failed, counts.ignored),
            (0, 1, 0),
            "{}: {:#?}",
            f.dir,
            rows(&rerun)
        );

        // One test by its row's `testId`, as the gutter makes it.
        let one = plan_of(
            json!({"type": "dotnet-test-experimental", "name": "Adds", "path": path, "testId": "Demo.T.MathTests.Adds"}),
            root,
            &folder,
            &cache,
        );
        let mut tree = TestTree::new(one.dialect());
        let (_, code) = run(one.as_ref(), &mut tree, Rerun::Partial);
        assert_eq!(code, Some(0));
        assert_eq!(tree.counts().passed, 1, "{}: {:#?}", f.dir, rows(&tree));
        assert_eq!(tree.tests().len(), 1);
    }
}

#[test]
fn the_real_sdk_says_a_project_not_restored_and_refuses_the_testing_platform() {
    let Some(folder) = primed() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = resolved(dir.path());
    let root = root.as_path();
    let cache = root.join(".cache");
    write(&root.join("nuget.config"), NUGET_CONFIG);
    let f = &FIXTURES[0];
    write(
        &root.join("Fresh/Fresh.csproj"),
        &project(&folder, None, f.packages, ""),
    );
    write(&root.join("Fresh/Tests.cs"), f.source);
    let plan = plan_of(
        json!({"type": "dotnet-test-experimental", "name": "Fresh", "path": "Fresh/Fresh.csproj"}),
        root,
        &folder,
        &cache,
    );
    let mut tree = TestTree::new(plan.dialect());
    let (console, _) = run(plan.as_ref(), &mut tree, Rerun::All);
    assert_eq!(tree.build_ok(), Some(false), "{console:#?}");
    assert!(
        console
            .iter()
            .any(|l| l.contains("Fresh.csproj is not restored") && l.contains("dotnet restore")),
        "{console:#?}"
    );
    assert!(!root.join("Fresh/obj/project.assets.json").exists());

    // xUnit v3 runs on Microsoft.Testing.Platform: no test run of the tool,
    // and its run's refusal said.
    write(
        &root.join("V3/V3.csproj"),
        &project(
            &folder,
            None,
            &[
                "Microsoft.NET.Test.Sdk",
                "xunit.v3",
                "xunit.runner.visualstudio",
            ],
            "<OutputType>Exe</OutputType>",
        ),
    );
    write(&root.join("V3/Tests.cs"), f.source);
    restore(root, "V3", &folder);
    let mut row: RunConfig = serde_json::from_value(
        json!({"type": "dotnet-test-experimental", "name": "V3", "path": "V3/V3.csproj"}),
    )
    .unwrap();
    row.environment = env(&folder).into_iter().collect();
    row.args.push("--disable-build-servers".into());
    let command = row.command(root, None).unwrap();
    assert!(!is_test(&command));
    let mut process = Run::spawn(&command, || {}).unwrap();
    let mut said = None;
    let started = Instant::now();
    while !process.exited() {
        assert!(started.elapsed() < Duration::from_secs(300));
        for event in process.poll() {
            if let Event::Line(line) | Event::Stderr(line) = event {
                said = said.or_else(|| crate::dotnet::testing_platform_words(&line));
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let said = said.expect("the platform refuses VSTest");
    assert!(
        said.contains("V3.csproj runs its tests on Microsoft.Testing.Platform"),
        "{said}"
    );
}

/// A folder as the .NET tools name it: links resolved (macOS's temporary
/// folder sits behind one), without the `\\?\` Windows resolves to, which
/// MSBuild takes for a relative path (`MSB4019` on `\\%3f\C:\…`).
fn resolved(dir: &std::path::Path) -> std::path::PathBuf {
    let path = std::fs::canonicalize(dir).unwrap();
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => std::path::PathBuf::from(plain),
        None => path,
    }
}
