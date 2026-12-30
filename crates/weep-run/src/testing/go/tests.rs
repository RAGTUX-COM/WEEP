//! The Go runner through the seam: its commands' arguments, its reader on
//! `go test -json` runs captured from Go 1.26.10 (`fixtures/`, the
//! module's folder written `/w/shapes`, GOROOT `/goroot`), testify's
//! block captured from testify v1.10.0, the coverage profile, and runs of
//! the real `go` where it is on `PATH` (each with every Go folder in a
//! temporary one, `GOPROXY=off`: nothing fetched).
//!
//! `WEEP_TEST_GOMODCACHE` naming a module cache that holds
//! `github.com/stretchr/testify@v1.10.0` (and its three requirements) runs
//! testify for real too; without it that test skips with a message.

use super::*;
use crate::testing::{NodeId, NodeKind, Rerun, State};
use crate::{Event, Run};

const SHAPES: &str = include_str!("fixtures/shapes.jsonl");
const CACHED: &str = include_str!("fixtures/cached.jsonl");
const BENCH: &str = include_str!("fixtures/bench.jsonl");
const TESTIFY: &str = include_str!("fixtures/testify.jsonl");

/// The test file the fixture's `geo` package ran.
const AREA_TEST: &str = r#"package geo

import (
	"fmt"
	"testing"
)

func TestArea(t *testing.T) {
	cases := []struct {
		name string
		w, h int
		want int
	}{
		{"square", 2, 2, 4},
		{"zero/edge", 0, 5, 0},
		{"wrong", 2, 3, 7},
	}
	for _, c := range cases {
		t.Run(c.name, func(t *testing.T) {
			if got := Area(c.w, c.h); got != c.want {
				t.Errorf("Area(%d, %d) = %d, want %d", c.w, c.h, got, c.want)
			}
		})
	}
}

func TestNested(t *testing.T) {
	t.Log("outer says hello")
	t.Run("level one", func(t *testing.T) {
		t.Run("level two", func(t *testing.T) {
			t.Log("deep")
		})
	})
}

func TestSkipped(t *testing.T) {
	t.Skip("not today")
}

func BenchmarkArea(b *testing.B) {
	for i := 0; i < b.N; i++ {
		Area(3, 4)
	}
}

func ExampleArea() {
	fmt.Println(Area(2, 3))
	// Output: 6
}

func FuzzArea(f *testing.F) {
	f.Add(1, 2)
	f.Fuzz(func(t *testing.T, w, h int) {
		if Area(w, h) < 0 {
			t.Fatal("negative")
		}
	})
}
"#;

const AREA: &str = "package geo\n\n// Area of a rectangle.\nfunc Area(w, h int) int {\n\tif w < 0 || h < 0 {\n\t\treturn 0\n\t}\n\treturn w * h\n}\n\nfunc Unused(x int) int {\n\tif x > 3 {\n\t\treturn x\n\t}\n\treturn -x\n}\n";

const PANICS: &str = "package panics\n\nimport \"testing\"\n\nfunc TestPanics(t *testing.T) {\n\tvar m map[string]int\n\tm[\"x\"] = 1\n}\n\nfunc TestPrints(t *testing.T) {\n\tprintln(\"to stderr\")\n}\n";

const BROKEN: &str = "package broken\n\nfunc B() int { return \"x\" }\n";
const BROKEN_TEST: &str =
    "package broken\n\nimport \"testing\"\n\nfunc TestB(t *testing.T) { _ = B() }\n";

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The fixture's module, written in a temporary folder.
fn shapes() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        &root.join("go.mod"),
        "module example.com/shapes\n\ngo 1.22\n",
    );
    write(&root.join("geo/area.go"), AREA);
    write(&root.join("geo/area_test.go"), AREA_TEST);
    write(&root.join("panics/p_test.go"), PANICS);
    write(&root.join("broken/b.go"), BROKEN);
    write(&root.join("broken/b_test.go"), BROKEN_TEST);
    dir
}

fn command(args: &[&str], cwd: &Path) -> Command {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    Command {
        program: "go".into(),
        display: format!("go {}", args.join(" ")),
        args,
        cwd: cwd.to_path_buf(),
        env: Vec::new(),
    }
}

/// A captured run read into a tree, its module at `root` (written as Go
/// writes a compiled file's path: with `/`, `C:/…` on Windows, which also
/// keeps the JSON's strings free of backslashes).
fn read(fixture: &str, root: &Path, from: &str) -> (TestTree, Vec<TestEvent>) {
    let mut tree = TestTree::new(DIALECT);
    let mut reader = GoReader::new(root.to_path_buf());
    let mut all = Vec::new();
    tree.begin_run(Rerun::All);
    let as_go = root.display().to_string().replace('\\', "/");
    for line in fixture.lines() {
        let line = line.replace(from, &as_go);
        for event in reader.feed(Stream::Stdout, &line) {
            tree.apply(&event);
            all.push(event);
        }
    }
    for event in reader.finish() {
        tree.apply(&event);
        all.push(event);
    }
    tree.finish_run(true);
    (tree, all)
}

fn by_name(tree: &TestTree, name: &str) -> NodeId {
    tree.tests()
        .into_iter()
        .find(|id| tree.node(*id).test.as_ref().unwrap().full_name == name)
        .unwrap_or_else(|| panic!("no test {name}: {:#?}", rows(tree)))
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

#[test]
fn the_runner_is_found_by_the_tables_name_and_takes_go_test() {
    assert_eq!(
        crate::testing::runner(ID).map(|r| r.id.to_string()),
        Some(ID.to_string())
    );
    let w = Path::new("/w");
    assert!(is_test(&command(&["test", "./..."], w)));
    assert!(is_test(&Command {
        program: "/usr/local/go/bin/go".into(),
        ..command(&["test", "-count=1", "./geo"], w)
    }));
    for not in [
        &["test", "-list", ".", "./..."][..],
        &["test", "-c", "./geo"],
        &["test", "-h"],
        &["test", "-fuzz=FuzzArea", "./geo"],
        &["test", "-fuzz", "FuzzArea", "./geo"],
        &["build", "./..."],
    ] {
        assert!(!is_test(&command(not, w)), "{not:?}");
    }
    // What follows `-args` is the test binary's.
    assert!(is_test(&command(&["test", ".", "-args", "-c"], w)));
    assert!(!is_test(&command(&["vet", "./..."], w)));
}

#[test]
fn a_plan_asks_for_json_and_reads_its_lines() {
    let w = Path::new("/w");
    let plan = GoPlan::new(&command(&["test", "-count=1", "./..."], w));
    assert_eq!(plan.command().args, ["test", "-json", "-count=1", "./..."]);
    assert_eq!(plan.command().display, "go test -json -count=1 ./...");
    assert_eq!(plan.source().args, ["test", "-count=1", "./..."]);
    let again = GoPlan::new(&command(&["test", "-json", "."], w));
    assert_eq!(again.command().args, ["test", "-json", "."]);
    // A `-json` the test binary gets is not go test's.
    let binary = GoPlan::new(&command(&["test", ".", "-args", "-json"], w));
    assert_eq!(
        binary.command().args,
        ["test", "-json", ".", "-args", "-json"]
    );
}

#[test]
fn arguments_split_into_flags_packages_and_the_binarys() {
    let args: Vec<String> = [
        "test", "-tags", "a b", "-count=1", "./geo", "-run", "X", "-v", "./x", "-args", "-p", "y",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    let p = parts(&args);
    assert_eq!(
        p.flags,
        [
            vec!["-tags".to_string(), "a b".into()],
            vec!["-count=1".into()],
            vec!["-run".into(), "X".into()],
            vec!["-v".into()],
        ]
    );
    assert_eq!(p.packages, ["./geo", "./x"]);
    assert_eq!(p.rest, ["-args", "-p", "y"]);
}

#[test]
fn names_split_into_the_tests_they_ran_inside() {
    let p = path("TestArea/zero/edge");
    assert_eq!(p.leaf, "TestArea/zero/edge");
    assert_eq!(
        p.within,
        [
            ("TestArea/zero".to_string(), "edge".to_string()),
            ("TestArea".to_string(), "zero/edge".to_string()),
        ]
    );
    assert!(path("TestArea").within.is_empty());
}

#[test]
fn a_run_becomes_packages_tests_and_subtests() {
    let dir = shapes();
    let root = dir.path();
    let (tree, events) = read(SHAPES, root, "/w/shapes");
    let shown = rows(&tree);
    // One module above its packages; each subtest under the test it ran
    // in, `zero/edge` (one t.Run name holding a `/`) under TestArea as it
    // is, as no `TestArea/zero` ran.
    let expected = [
        "example.com/shapes Failed",
        "  broken Failed",
        "    (build failed) Failed",
        "  geo Failed",
        "    ExampleArea Passed",
        "    FuzzArea Passed",
        "      seed#0 Passed",
        "    TestArea Failed",
        "      square Passed",
        "      wrong Failed",
        "      zero/edge Passed",
        "    TestNested Passed",
        "      level_one Passed",
        "        level_two Passed",
        "    TestSkipped Ignored",
        "  panics Failed",
        "    TestPanics Failed",
    ];
    assert_eq!(shown, expected, "{shown:#?}");
    let counts = tree.counts();
    assert_eq!(
        (counts.passed, counts.failed, counts.ignored, counts.total()),
        (8, 4, 1, 13)
    );
    assert_eq!(tree.node(by_name(&tree, "TestArea")).kind, NodeKind::Test);
    // The build did not fail as a whole: the others ran.
    assert_eq!(tree.build_ok(), Some(true));
    // The compiler's line is in the console.
    assert!(events
        .iter()
        .any(|e| matches!(e, TestEvent::Text { line, .. }
        if line.starts_with("broken/b.go:3:23: cannot use"))));

    // t.Errorf's place, against the package's folder.
    let wrong = by_name(&tree, "TestArea/wrong");
    let failure = tree.failure(wrong).unwrap();
    assert_eq!(failure.message, "Area(2, 3) = 6, want 7");
    let (file, line, _) = tree.jump(wrong).unwrap();
    assert_eq!((file, line), (root.join("geo/area_test.go"), 21));
    assert!(tree
        .node(wrong)
        .test
        .as_ref()
        .unwrap()
        .output
        .contains("area_test.go:21: Area(2, 3) = 6, want 7"));
    // A test's own place, from the package's files.
    let (file, line, _) = tree.jump(by_name(&tree, "TestNested")).unwrap();
    assert_eq!((file, line), (root.join("geo/area_test.go"), 27));
    let nested = tree
        .node(by_name(&tree, "TestNested"))
        .test
        .clone()
        .unwrap();
    assert_eq!(nested.output, "    area_test.go:28: outer says hello\n");
    // A panic: its message and its first frame in the code.
    let panics = by_name(&tree, "TestPanics");
    let failure = tree.failure(panics).unwrap();
    assert_eq!(
        failure.message,
        "panic: assignment to entry in nil map [recovered, repanicked]"
    );
    let (file, line, _) = tree.jump(panics).unwrap();
    assert_eq!((file, line), (root.join("panics/p_test.go"), 7));
    // The build's failure, its first place.
    let broken = by_name(&tree, BUILD_FAILED);
    let failure = tree.failure(broken).unwrap();
    assert!(failure.message.contains("cannot use \"x\""), "{failure:?}");
    let (file, line, column) = tree.jump(broken).unwrap();
    assert_eq!((file, line, column), (root.join("broken/b.go"), 3, 23));
    // A skip's reason.
    assert_eq!(
        failures::skip_reason(
            &tree
                .node(by_name(&tree, "TestSkipped"))
                .test
                .clone()
                .unwrap()
                .output
        ),
        Some("not today".into())
    );
}

#[test]
fn rerun_failed_runs_the_innermost_failed_tests_of_their_packages() {
    let dir = shapes();
    let root = dir.path();
    let (tree, _) = read(SHAPES, root, "/w/shapes");
    let plan = GoPlan::new(&command(
        &["test", "-count=1", "./...", "-run", "Old"],
        root,
    ));
    // A package that did not build makes the rerun take its packages whole.
    let all = plan.rerun_failed(&tree.failed()).unwrap();
    assert_eq!(
        all.source().args,
        [
            "test",
            "-count=1",
            "example.com/shapes/broken",
            "example.com/shapes/geo",
            "example.com/shapes/panics"
        ]
    );
    let failed: Vec<TestId> = tree
        .failed()
        .into_iter()
        .filter(|t| t.name != BUILD_FAILED)
        .collect();
    let some = plan.rerun_failed(&failed).unwrap();
    assert_eq!(
        some.source().args,
        [
            "test",
            "-count=1",
            "example.com/shapes/geo",
            "example.com/shapes/panics",
            "-run",
            "^TestArea$/^wrong$|^TestPanics$"
        ]
    );
    assert_eq!(some.command().args[1], "-json");
    assert!(plan.rerun_failed(&[]).is_none());
}

#[test]
fn a_cached_package_is_said_in_its_label() {
    let dir = shapes();
    let (tree, _) = read(CACHED, dir.path(), "/w/shapes");
    let shown = rows(&tree);
    assert_eq!(
        shown,
        [
            "example.com/shapes Passed",
            "  panics (cached) Passed",
            "    TestPrints Passed"
        ]
    );
    // Its output came back from the cache with it.
    let prints = tree
        .node(by_name(&tree, "TestPrints"))
        .test
        .clone()
        .unwrap();
    assert_eq!(prints.output, "to stderr\n");
    // The next run that is not cached drops the mark.
    let mut tree = tree;
    let mut reader = GoReader::new(dir.path().to_path_buf());
    tree.begin_run(Rerun::All);
    for line in CACHED.lines().filter(|l| !l.contains("(cached)")) {
        for event in reader.feed(Stream::Stdout, line) {
            tree.apply(&event);
        }
    }
    tree.finish_run(true);
    assert_eq!(rows(&tree)[1], "  panics Passed");
}

#[test]
fn a_benchmark_takes_its_ns_per_op() {
    let dir = shapes();
    let (tree, _) = read(BENCH, dir.path(), "/w/shapes");
    let bench = by_name(&tree, "BenchmarkArea");
    let node = tree.node(bench);
    assert_eq!(node.state, State::Passed);
    let result = node.test.as_ref().unwrap().bench.unwrap();
    assert!(result.median > 0.0, "{result:?}");
    assert_eq!(tree.dialect().bench_unit, "ns/op");
    assert_eq!(
        bench_line("BenchmarkArea-128     \t     100\t         2.010 ns/op"),
        Some(("BenchmarkArea".into(), 2.01, None))
    );
    let (_, ns, mbs) = bench_line("BenchmarkCopy/big-8 \t 10\t 50.0 ns/op\t 1048.58 MB/s").unwrap();
    assert_eq!(ns, 50.0);
    assert!((mbs.unwrap() - 1000.0).abs() < 0.01);
}

#[test]
fn testifys_block_gives_its_place_and_its_two_sides() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("go.mod"), "module example.com/tfy\n\ngo 1.22\n");
    write(&root.join("t_test.go"), "package tfy\n");
    let (tree, _) = read(TESTIFY, root, "/w/tfy");
    let eq = by_name(&tree, "TestEq");
    let failure = tree.failure(eq).unwrap();
    assert_eq!(
        failure.location.as_ref().map(|l| (l.path.clone(), l.line)),
        Some((root.join("t_test.go").display().to_string(), 10))
    );
    let comparison = failure.comparison.unwrap();
    assert_eq!(
        (comparison.left.as_str(), comparison.right.as_str()),
        ("7", "6")
    );
    assert_eq!(comparison.message.as_deref(), Some("Not equal: "));
    assert_eq!(tree.dialect().side_names(), ("want", "got"));
    // A string's sides as their text.
    let text = "    a_test.go:4: \n        \tError Trace:\t/w/a_test.go:4\n        \tError:      \tNot equal: \n        \t            \texpected: \"a\\nb\"\n        \t            \tactual  : \"a\\nc\"\n        \tTest:       \tTestS\n";
    let failure = failures::from_output(text, None).unwrap();
    let (left, right) = failures::texts(failure.comparison.as_ref().unwrap());
    assert_eq!((left.as_str(), right.as_str()), ("a\nb", "a\nc"));
}

#[test]
fn an_examples_output_is_two_sides() {
    let output = "got:\nsix\nlines\nwant:\nseven\nlines\n";
    let failure = failures::from_output(output, None).unwrap();
    let c = failure.comparison.unwrap();
    assert_eq!(
        (c.left.as_str(), c.right.as_str()),
        ("seven\nlines", "six\nlines")
    );
    // t.Errorf's message goes on over its deeper lines.
    let failure = failures::from_output(
        "    x_test.go:9: first\n        second\n    x_test.go:10: other\n",
        None,
    )
    .unwrap();
    assert_eq!(failure.message, "first\nsecond");
    assert_eq!(failure.location.unwrap().line, 9);
    assert!(failures::from_output("nothing here\n", None).is_none());
}

#[test]
fn a_run_go_refuses_says_the_build_failed() {
    let mut reader = GoReader::new(PathBuf::from("/nowhere"));
    let events = reader.feed(
        Stream::Stderr,
        "go: go.mod file not found in current directory or any parent directory",
    );
    assert!(matches!(
        &events[0],
        TestEvent::Text {
            stream: Stream::Stderr,
            ..
        }
    ));
    assert_eq!(
        reader.finish(),
        [TestEvent::BuildFinished { success: false }]
    );
}

/// A subtest that ran in one run and not the next goes; the test it was
/// in stays. A test that went takes the ones inside it.
#[test]
fn a_container_test_keeps_its_counts_through_reruns() {
    let dir = shapes();
    let root = dir.path();
    let (mut tree, _) = read(SHAPES, root, "/w/shapes");
    let before = tree.counts().total();
    // The same run without `TestArea/wrong` and without TestNested at all.
    let fewer: String = SHAPES
        .lines()
        .filter(|l| !l.contains("TestArea/wrong") && !l.contains("TestNested"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut reader = GoReader::new(root.to_path_buf());
    tree.begin_run(Rerun::All);
    for line in fewer.lines() {
        let line = line.replace("/w/shapes", &root.display().to_string());
        for event in reader.feed(Stream::Stdout, &line) {
            tree.apply(&event);
        }
    }
    tree.finish_run(true);
    assert_eq!(tree.counts().total(), before - 4);
    let area = by_name(&tree, "TestArea");
    let inside: Vec<String> = tree
        .children(area)
        .iter()
        .map(|c| tree.node(*c).name.clone())
        .collect();
    assert_eq!(inside, ["square", "zero/edge"]);
    assert!(!rows(&tree).iter().any(|r| r.contains("level")));
}

#[test]
fn literal_subtests_stand_at_their_own_run_lines() {
    assert_eq!(
        literal_subtests(AREA_TEST),
        [
            ("TestNested/level_one".to_string(), 29, 9),
            ("TestNested/level_one/level_two".to_string(), 30, 10),
        ]
    );
    // What the scan steps over, and where a subtest belongs.
    let text = r#"package p

func helper(t *testing.T) {
	t.Run("not in a test", func(t *testing.T) {})
}

func TestA(t *testing.T) {
	// t.Run("in a comment", nil)
	s := "t.Run(\"in a string\", {" + `}.Run("raw", (`
	_ = '{'
	/* t.Run("block",
	   nil) */
	t.Run("first", func(t *testing.T) {
		if s == "}" {
			t.Run(`raw name`, func(t *testing.T) {})
		}
		t.Run(name, func(t *testing.T) {
			t.Run("under a table's row", nil)
		})
	})
	t.Run("second", func(t *testing.T) {})
	t.Run("say \"hi\"", nil)
	t.Run("tab\there", nil)
	t.Run("first", nil)
	cmd.Run("ls")
}

func BenchmarkB(b *testing.B) {
	b.Run("size 8", func(b *testing.B) {})
}
"#;
    let found: Vec<(String, u32)> = literal_subtests(text)
        .into_iter()
        .map(|(name, line, _)| (name, line))
        .collect();
    let want = [
        ("TestA/first", 13),
        ("TestA/first/raw_name", 15),
        // Nothing for the literal inside the `Run` named at run time.
        ("TestA/second", 21),
        ("TestA/say_\"hi\"", 22),
        ("TestA/first", 24),
        ("BenchmarkB/size_8", 29),
    ];
    let want: Vec<(String, u32)> = want.iter().map(|(n, l)| (n.to_string(), *l)).collect();
    assert_eq!(found, want);
}

#[test]
fn patterns_anchor_and_quote_each_level() {
    use crate::go_test::{quote_meta, run_pattern, test_pattern};
    assert_eq!(test_pattern("TestArea"), "^TestArea$");
    assert_eq!(
        test_pattern("TestArea/zero/edge"),
        "^TestArea$/^zero$/^edge$"
    );
    assert_eq!(
        quote_meta("a.b(c)|[d]{e}^$*+?\\"),
        "a\\.b\\(c\\)\\|\\[d\\]\\{e\\}\\^\\$\\*\\+\\?\\\\"
    );
    assert_eq!(
        run_pattern(&["TestA/x+y", "TestB", "TestA/x+y"]),
        "^TestA$/^x\\+y$|^TestB$"
    );
}

#[test]
fn the_gutters_tests_become_rows_of_their_package() {
    let dir = shapes();
    let root = dir.path();
    let file = root.join("geo/area_test.go");
    let source = SourceFile {
        path: &file,
        root,
        imports: &[],
    };
    assert_eq!(claims_source(&source), Some(root.to_path_buf()));
    let plain = root.join("geo/area.go");
    assert_eq!(
        claims_source(&SourceFile {
            path: &plain,
            ..source
        }),
        None
    );
    let test = |titles: &[&str]| SourceTest {
        group: false,
        titles: titles
            .iter()
            .map(|t| crate::testing::SourceTitle::exact(t))
            .collect(),
    };
    let rows = from_source(
        &source,
        root,
        &[
            test(&["TestArea"]),
            test(&["TestNested", "level one", "level two"]),
            test(&["BenchmarkArea"]),
            test(&["FuzzArea"]),
        ],
    );
    let rows: Vec<RunConfig> = rows.into_iter().map(Option::unwrap).collect();
    assert_eq!(rows[0].kind, "go-test");
    assert_eq!(rows[0].name, "TestArea (geo)");
    assert_eq!(rows[0].rest["buildParams"], "./geo");
    assert_eq!(rows[0].rest["testRunPattern"], "^TestArea$");
    assert!(rows[0].working_dir.is_none());
    assert_eq!(
        rows[1].rest["testRunPattern"],
        "^TestNested$/^level_one$/^level_two$"
    );
    assert_eq!(rows[2].rest["testRunPattern"], "^$");
    assert_eq!(rows[2].rest["testRunParams"], "-bench=^BenchmarkArea$");
    assert_eq!(rows[3].rest["testRunPattern"], "^FuzzArea$");
    // What the row runs.
    let command = rows[2].command(root, None).unwrap();
    assert_eq!(
        command.args,
        ["test", "./geo", "-run", "^$", "-bench=^BenchmarkArea$"]
    );
    assert!(is_test(&command));
    assert!(command
        .env
        .contains(&("GOTOOLCHAIN".to_string(), "local".to_string())));
}

// ---- coverage ------------------------------------------------------------------------

const PROFILE: &str = "mode: atomic
example.com/shapes/geo/area.go:4.25,5.20 1 5
example.com/shapes/geo/area.go:5.20,7.3 1 0
example.com/shapes/geo/area.go:8.2,8.14 1 5
example.com/shapes/geo/area.go:11.24,12.11 1 0
example.com/shapes/geo/area.go:12.11,14.3 1 0
example.com/shapes/geo/area.go:15.2,15.11 1 0
example.com/shapes/notests/n.go:3.11,3.12 0 0
example.com/shapes/geo/area.go:4.25,5.20 1 2
golang.org/x/other/o.go:1.1,2.2 1 1
";

#[test]
fn a_profile_becomes_lines_with_hits() {
    let dir = shapes();
    let root = dir.path();
    let (mode, blocks) = cover::parse_profile(PROFILE);
    assert_eq!(mode.as_deref(), Some("atomic"));
    assert_eq!(blocks.len(), 9);
    assert_eq!(
        blocks[0],
        cover::Block {
            file: "example.com/shapes/geo/area.go".into(),
            start: (4, 25),
            end: (5, 20),
            statements: 1,
            count: 5
        }
    );
    let modules = crate::go_test::modules_of(root);
    let files = cover::file_hits(&blocks, &modules);
    // Only the module's own file; no statement is no code.
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, root.join("geo/area.go"));
    let line = |n: usize| files[0].lines.iter().find(|l| l.line == n - 1).copied();
    // The same block from two binaries: added up.
    assert_eq!(line(4).map(|l| (l.hits, l.partial)), Some((7, false)));
    // The `if`'s line ran, its body never: partial.
    assert_eq!(line(5).map(|l| (l.hits, l.partial)), Some((7, true)));
    assert_eq!(line(6).map(|l| l.hits), Some(0));
    assert_eq!(line(8).map(|l| l.hits), Some(5));
    assert_eq!(line(12).map(|l| (l.hits, l.partial)), Some((0, false)));
    assert!(line(9).is_none());
}

#[test]
fn coverage_ending_at_column_one_leaves_the_following_line_unmarked() {
    let dir = shapes();
    let modules = crate::go_test::modules_of(dir.path());
    let (_, blocks) = cover::parse_profile(
        "mode: atomic
example.com/shapes/geo/area.go:5.2,5.20 1 5
example.com/shapes/geo/area.go:6.3,7.1 1 0
example.com/shapes/geo/area.go:8.2,8.14 1 5
example.com/shapes/geo/area.go:9.1,9.1 1 0
",
    );
    let files = cover::file_hits(&blocks, &modules);
    let lines: Vec<_> = files[0]
        .lines
        .iter()
        .map(|line| (line.line + 1, line.hits, line.partial))
        .collect();
    assert_eq!(lines, [(5, 5, false), (6, 0, false), (8, 5, false)]);
}

#[test]
fn a_coverage_run_takes_a_rows_packages_and_measures_the_module() {
    let row = serde_json::json!({
        "type": "go-test", "name": "t", "buildParams": "./geo",
        "testRunPattern": "^TestArea$", "testRunParams": "-count=1"
    });
    assert_eq!(
        (cover::COVERER.args)(&row),
        Some(vec![
            "./geo".to_string(),
            "-run".into(),
            "^TestArea$".into(),
            "-count=1".into()
        ])
    );
    assert_eq!(
        (cover::COVERER.args)(&serde_json::json!({"type": "cargo", "name": "c"})),
        None
    );
    let args: Vec<String> = vec!["./...".into()];
    assert_eq!(
        cover::cover_args(&args, Path::new("/s/c.out")),
        [
            "test",
            "-coverprofile=/s/c.out",
            "-covermode=atomic",
            "-coverpkg=./...",
            "./..."
        ]
    );
    let own: Vec<String> = vec!["-covermode=set".into(), "-coverpkg".into(), "./geo".into()];
    assert_eq!(
        cover::failed_words("=== RUN   TestA\n--- FAIL: TestA (0.00s)\n    a_test.go:3: no\nFAIL\nFAIL\texample.com/a\t0.01s\n"),
        "--- FAIL: TestA (0.00s)\nFAIL\texample.com/a\t0.01s"
    );
    let line = cover::cover_args(&own, Path::new("/s/c.out"));
    assert_eq!(line.iter().filter(|a| a.starts_with("-cover")).count(), 3);
}

// ---- the real go ----------------------------------------------------------------------

/// `go` and the variables that keep every Go folder in `scratch` and
/// fetch nothing; `None` (said) without `go` on `PATH`.
fn real_go(scratch: &Path) -> Option<Vec<(String, String)>> {
    if weep_toolchain::find_on("go", std::env::var_os("PATH").as_deref()).is_none() {
        eprintln!("skipped: no go on PATH");
        return None;
    }
    let at = |name: &str| scratch.join(name).display().to_string();
    Some(vec![
        ("HOME".into(), at("home")),
        ("GOPATH".into(), at("gopath")),
        ("GOCACHE".into(), at("gocache")),
        ("GOMODCACHE".into(), at("gomodcache")),
        ("XDG_CONFIG_HOME".into(), at("config")),
        ("XDG_CACHE_HOME".into(), at("cache")),
        ("GOENV".into(), "off".into()),
        ("GOFLAGS".into(), String::new()),
        ("GOPROXY".into(), "off".into()),
        ("GOTOOLCHAIN".into(), "local".into()),
        ("GOTELEMETRY".into(), "off".into()),
    ])
}

/// Runs a plan's command as the Tests tool does ([`Run::spawn`]) and reads
/// it into `tree`; its exit success.
fn run(plan: &dyn Plan, env: &[(String, String)], tree: &mut TestTree, rerun: Rerun) -> bool {
    let mut command = plan.command().clone();
    command.env.extend(env.iter().cloned());
    let mut process = Run::spawn(&command, || {}).unwrap();
    let mut reader = plan.reader();
    let mut success = false;
    tree.begin_run(rerun);
    while !process.exited() {
        for event in process.poll() {
            let events = match event {
                Event::Line(line) => reader.feed(Stream::Stdout, &line),
                Event::Stderr(line) => reader.feed(Stream::Stderr, &line),
                Event::Exited(code) => {
                    success = code == Some(0);
                    reader.finish()
                }
            };
            for event in events {
                tree.apply(&event);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    tree.finish_run(true);
    success
}

#[test]
fn the_real_go_test_runs_a_row_and_its_failed_tests_again() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(env) = real_go(scratch.path()) else {
        return;
    };
    let dir = shapes();
    let root = dir.path();
    let row: RunConfig = serde_json::from_value(serde_json::json!({
        "type": "go-test", "name": "all", "testRunParams": "-count=1"
    }))
    .unwrap();
    let own = row.command(root, None).unwrap();
    assert_eq!(own.args, ["test", "./...", "-count=1"]);
    let plan = (GO_TEST.plan)(&own, &Prepared::nothing()).unwrap();
    let mut tree = TestTree::new(plan.dialect());
    assert!(!run(plan.as_ref(), &env, &mut tree, Rerun::All));
    let shown = rows(&tree);
    for row in [
        "    (build failed) Failed",
        "      wrong Failed",
        "      zero/edge Passed",
        "        level_two Passed",
        "    TestPanics Failed",
        "      seed#0 Passed",
        "    TestSkipped Ignored",
    ] {
        assert!(shown.iter().any(|r| r == row), "{row}: {shown:#?}");
    }
    let (file, line, _) = tree.jump(by_name(&tree, "TestArea/wrong")).unwrap();
    assert_eq!((file, line), (root.join("geo/area_test.go"), 21));
    let (file, line, _) = tree.jump(by_name(&tree, "TestPanics")).unwrap();
    assert_eq!((file, line), (root.join("panics/p_test.go"), 7));
    // A literal subtest stands at its own `t.Run` line, a table's row
    // (named at run time) at none of its own.
    let place = |name: &str| {
        let test = tree.node(by_name(&tree, name)).test.clone().unwrap();
        test.location
            .map(|l| (PathBuf::from(l.path), l.line, l.column))
    };
    let file = root.join("geo/area_test.go");
    assert_eq!(place("TestNested"), Some((file.clone(), 27, 6)));
    assert_eq!(place("TestNested/level_one"), Some((file.clone(), 29, 9)));
    assert_eq!(
        place("TestNested/level_one/level_two"),
        Some((file.clone(), 30, 10))
    );
    assert_eq!(place("TestArea/square"), None);

    // The build fixed, the failed ones again: only they run, the others
    // keep their results.
    write(
        &root.join("broken/b.go"),
        "package broken\n\nfunc B() int { return 1 }\n",
    );
    let failed = tree.failed();
    let again = plan.rerun_failed(&failed).unwrap();
    let ran = run(again.as_ref(), &env, &mut tree, Rerun::Failed);
    assert!(!ran);
    let shown = rows(&tree);
    assert!(shown.iter().any(|r| r == "    TestB Passed"), "{shown:#?}");
    assert!(
        !shown.iter().any(|r| r.contains("(build failed)")),
        "{shown:#?}"
    );
    assert!(shown.iter().any(|r| r == "      square Passed"));

    // Only the failed tests, by -run.
    let failed: Vec<TestId> = tree.failed();
    let again = plan.rerun_failed(&failed).unwrap();
    // The packages run side by side: their order is the run's.
    let pattern = again.source().args.last().unwrap().clone();
    let mut parts: Vec<&str> = pattern.split('|').collect();
    parts.sort();
    assert_eq!(parts, ["^TestArea$/^wrong$", "^TestPanics$"]);
    let mut fresh = TestTree::new(DIALECT);
    run(again.as_ref(), &env, &mut fresh, Rerun::All);
    let mut names: Vec<String> = fresh
        .tests()
        .into_iter()
        .map(|id| fresh.node(id).test.clone().unwrap().full_name)
        .collect();
    names.sort();
    assert_eq!(names, ["TestArea", "TestArea/wrong", "TestPanics"]);

    // Run twice without -count=1: the second is the cache's, and says so.
    let cached = GoPlan::new(&command(&["test", "./panics", "-run", "TestPrints"], root));
    let mut tree = TestTree::new(DIALECT);
    run(&cached, &env, &mut tree, Rerun::All);
    run(&cached, &env, &mut tree, Rerun::All);
    assert!(
        rows(&tree).iter().any(|r| r == "  panics (cached) Passed"),
        "{:#?}",
        rows(&tree)
    );
}

#[test]
fn the_real_go_test_measures_coverage() {
    let scratch = tempfile::tempdir().unwrap();
    let Some(env) = real_go(scratch.path()) else {
        return;
    };
    let dir = shapes();
    let root = dir.path();
    // The coverage run takes the process's variables: set them for it.
    let profile = scratch.path().join("c.out");
    let output = std::process::Command::new("go")
        .args(cover::cover_args(&["./geo".to_string()], &profile))
        .current_dir(root)
        .envs(env.iter().cloned())
        .output()
        .unwrap();
    assert!(!output.status.success(), "TestArea/wrong fails");
    let text = std::fs::read_to_string(&profile).unwrap();
    let (mode, blocks) = cover::parse_profile(&text);
    assert_eq!(mode.as_deref(), Some("atomic"));
    let files = cover::file_hits(&blocks, &crate::go_test::modules_of(root));
    let area = files
        .iter()
        .find(|f| f.path == root.join("geo/area.go"))
        .unwrap();
    let line = |n: usize| {
        area.lines
            .iter()
            .find(|l| l.line == n - 1)
            .copied()
            .unwrap()
    };
    // Go 1.26 includes the opening brace in the untaken block. Go 1.27
    // starts that block at the return on the next line.
    let body = blocks
        .iter()
        .find(|b| b.file.ends_with("/area.go") && b.end.0 == 7)
        .unwrap();
    assert!(line(5).hits > 0);
    assert_eq!(line(5).partial, body.start.0 == 5);
    assert_eq!(line(6).hits, 0);
    assert!(line(8).hits > 0);
    assert_eq!(line(13).hits, 0);
}

/// The Coverage tool's own run (`cover::cover`): the profile in the
/// temporary folder (`%TEMP%` on Windows), named on `go test`'s line with
/// the system's path and removed after; the files' paths the system's.
/// `cover` takes this process's variables, so it runs only where the
/// caller gave Go a scratch build cache (`GOCACHE` set), else skips.
#[test]
fn the_real_coverage_run_keeps_its_profile_in_the_temporary_folder() {
    if std::env::var_os("GOCACHE").is_none_or(|v| v.is_empty()) {
        eprintln!("skipped: GOCACHE names no scratch build cache for the coverage run");
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    if real_go(scratch.path()).is_none() {
        return;
    }
    let dir = shapes();
    let root = dir.path().to_path_buf();
    let before = profiles();
    let coverage = cover::cover(
        &root,
        None,
        &["./geo".to_string()],
        &weep_cargo::command::Unwatched,
    )
    .unwrap();
    assert!(coverage.tests_failed.is_some(), "TestArea/wrong fails");
    let area = coverage
        .files
        .iter()
        .find(|f| f.path.file_name().is_some_and(|n| n == "area.go"))
        .unwrap_or_else(|| panic!("{:?}", coverage.files));
    assert_eq!(
        std::fs::canonicalize(&area.path).unwrap(),
        std::fs::canonicalize(root.join("geo").join("area.go")).unwrap()
    );
    if cfg!(windows) {
        assert!(
            !area.path.to_string_lossy().contains('/'),
            "{:?}",
            area.path
        );
    }
    // The profile was written in the temporary folder and is gone.
    assert_eq!(profiles(), before);
    let args = cover::cover_args(&[], &std::env::temp_dir().join("p.out"));
    assert_eq!(
        args[1],
        format!(
            "-coverprofile={}",
            std::env::temp_dir().join("p.out").display()
        )
    );
}

/// The coverage profiles of this process in the temporary folder.
fn profiles() -> Vec<PathBuf> {
    let mine = format!("weep-gocover-{}-", std::process::id());
    std::fs::read_dir(std::env::temp_dir())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(&mine))
        .map(|e| e.path())
        .collect()
}

#[test]
fn the_real_testify_says_its_two_sides() {
    let Some(cache) = std::env::var_os("WEEP_TEST_GOMODCACHE") else {
        eprintln!("skipped: WEEP_TEST_GOMODCACHE names no module cache holding testify v1.10.0");
        return;
    };
    let scratch = tempfile::tempdir().unwrap();
    let Some(mut env) = real_go(scratch.path()) else {
        return;
    };
    env.retain(|(k, _)| k != "GOMODCACHE" && k != "GOFLAGS");
    env.push((
        "GOMODCACHE".into(),
        PathBuf::from(cache).display().to_string(),
    ));
    env.push(("GOFLAGS".into(), "-mod=mod".into()));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        &root.join("go.mod"),
        "module example.com/tfy\n\ngo 1.22\n\nrequire github.com/stretchr/testify v1.10.0\n",
    );
    write(
        &root.join("t_test.go"),
        "package tfy\n\nimport (\n\t\"testing\"\n\n\t\"github.com/stretchr/testify/assert\"\n)\n\nfunc TestEq(t *testing.T) {\n\tassert.Equal(t, 7, 6, \"the area\")\n}\n",
    );
    let plan = GoPlan::new(&command(&["test", "-count=1", "."], root));
    let mut tree = TestTree::new(DIALECT);
    run(&plan, &env, &mut tree, Rerun::All);
    let failure = tree.failure(by_name(&tree, "TestEq")).unwrap();
    let c = failure.comparison.unwrap();
    assert_eq!((c.left.as_str(), c.right.as_str()), ("7", "6"));
    let location = failure.location.unwrap();
    assert_eq!(location.line, 10);
    // testify's `Error Trace` names the file whole (Go writes it with `/`
    // on Windows too: `C:/…/t_test.go`), held in the system's own form.
    let file = std::fs::canonicalize(&location.path).unwrap();
    assert_eq!(file, std::fs::canonicalize(root.join("t_test.go")).unwrap());
    if cfg!(windows) {
        assert!(!location.path.contains('/'), "{}", location.path);
    }
}

/// Debug one test from the Tests tool: a `go-test` row of its package with
/// the anchored pattern the gutter's rows and a rerun use, the run's build
/// flags kept and its test flags left out; a package's build is no test.
#[test]
fn one_test_is_debugged_as_a_go_test_row_of_its_package() {
    let dir = shapes();
    let root = dir.path();
    let mut origin = command(
        &[
            "test", "-json", "-tags", "dev", "-race", "-count=1", "-v", "./...",
        ],
        root,
    );
    origin.env = vec![("GOFLAGS".into(), "-mod=mod".into())];
    let suite = Suite::named("example.com/shapes/geo");
    let id = |name: &str| TestId {
        suite: suite.clone(),
        name: name.into(),
    };
    let row = (GO_TEST.debug_one)(&origin, &id("TestArea/square.big (x)")).unwrap();
    assert_eq!(row.kind, "go-test");
    assert_eq!(row.name, "square.big (x)");
    assert_eq!(row.working_dir.as_deref(), Some(root.to_str().unwrap()));
    assert_eq!(
        row.rest["buildParams"],
        serde_json::json!(["-tags", "dev", "-race", "./geo"])
    );
    assert_eq!(
        row.rest["testRunPattern"],
        r"^TestArea$/^square\.big \(x\)$"
    );
    assert_eq!(row.environment["GOFLAGS"], "-mod=mod");
    // The row runs as its run would: `go test` of the one test.
    let line = crate::go_test::test_line(&row, &|s| s.to_string());
    assert_eq!(
        line.args,
        [
            "test",
            "-tags",
            "dev",
            "-race",
            "./geo",
            "-run",
            r"^TestArea$/^square\.big \(x\)$"
        ]
    );
    let bench = (GO_TEST.debug_one)(&origin, &id("BenchmarkArea")).unwrap();
    assert_eq!(bench.rest["testRunPattern"], "^$");
    assert_eq!(bench.rest["testRunParams"], "-bench=^BenchmarkArea$");
    assert!((GO_TEST.debug_one)(&origin, &id(BUILD_FAILED)).is_none());
    let elsewhere = Suite::named("example.com/other");
    let other = TestId {
        suite: elsewhere,
        name: "TestX".into(),
    };
    assert!((GO_TEST.debug_one)(&origin, &other).is_none());
}

/// Coverage run in a `go.work`'s folder that is no module's: `./...`
/// becomes each used module's, in the patterns and in `-coverpkg`.
#[test]
fn coverage_in_a_workspace_folder_names_each_module() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        &root.join("go.work"),
        "go 1.26\n\nuse (\n\t./app\n\t./geo\n)\n",
    );
    write(&root.join("app/go.mod"), "module example.com/w/app\n");
    write(&root.join("geo/go.mod"), "module example.com/w/geo\n");
    let modules = crate::go_test::modules_of(root);
    let line = cover::cover_args(&["./...".to_string()], Path::new("/s/c.out"));
    let line = cover::in_workspace_root(root, &modules, line);
    assert!(
        line.contains(&"-coverpkg=./app/...,./geo/...".to_string()),
        "{line:?}"
    );
    assert_eq!(line[line.len() - 2..], ["./app/...", "./geo/..."]);
    // A module's own folder keeps its line.
    let own = cover::cover_args(&["./...".to_string()], Path::new("/s/c.out"));
    assert_eq!(
        cover::in_workspace_root(&root.join("geo"), &modules, own.clone()),
        own
    );
}
