//! A pack's parts behind the native seams, end to end: the sample pack's
//! TAP runner and the test guest's build tool and manifest help, found by
//! `<pack-id>:<name>` as the app finds a native one.

use std::path::Path;
use std::sync::{Arc, Mutex};
use weep_plugin::seams::{self, BuildToolRow, Shared};
use weep_plugin::{PackHost, Setup};
use weep_run::testing::{self, NodeKind, Outcome, Rerun, Stream, TestEvent, TestTree};
use weep_run::Command;

const GUEST: &[u8] = include_bytes!("guest.wasm");

fn sample() -> Shared {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pack/pack.wasm");
    let bytes = std::fs::read(path).unwrap();
    let pack = PackHost::new(None)
        .unwrap()
        .load(&bytes, Setup::new("sample"))
        .unwrap();
    Arc::new(Mutex::new(pack))
}

fn guest(id: &str) -> Shared {
    let pack = PackHost::new(None)
        .unwrap()
        .load(GUEST, Setup::new(id))
        .unwrap();
    Arc::new(Mutex::new(pack))
}

fn command() -> Command {
    Command {
        program: "prove".into(),
        args: vec!["t/".into()],
        cwd: std::env::temp_dir(),
        env: Vec::new(),
        display: "prove t/".into(),
    }
}

#[test]
fn tap_lines_in_the_tests_tools_events_out() {
    let pack = sample();
    let done = seams::register(&pack, &[]).unwrap();
    assert_eq!(done.runners, ["sample:tap"]);
    assert!(done.build_tools.is_empty() && done.helps.is_empty());

    // Found by the row's name, as `pack.rs` finds libtest.
    let runner = testing::runner("sample:tap").unwrap();
    assert!(runner.own_rows_only && !runner.reruns_failed);
    let command = (runner.prepare)(&command(), None);
    let prepared = (runner.setup)(None, None, &command);
    let plan = (runner.plan)(&command, &prepared).unwrap();
    assert_eq!(plan.command(), &command);

    let mut tree = TestTree::new(plan.dialect());
    tree.begin_run(Rerun::All);
    let mut reader = plan.reader();
    let mut events = Vec::new();
    for line in [
        "TAP version 13",
        "ok 1 - adds",
        "not ok 2 - divides",
        "ok 3 - rounds # SKIP no floats",
        "1..3",
    ] {
        events.extend(reader.feed(Stream::Stdout, line));
    }
    events.extend(reader.finish());
    for event in &events {
        tree.apply(event);
    }
    tree.finish_run(true);

    // The neutral events: text for the console, the suite, three results,
    // the suite's counts.
    assert!(
        matches!(&events[0], TestEvent::Text { stream: Stream::Stdout, line }
        if line == "TAP version 13")
    );
    assert!(matches!(&events[1], TestEvent::Suite { suite: 0, info }
        if info.name == "tap" && info.kind.is_empty()));
    let results: Vec<(&str, Outcome, Option<&str>)> = events
        .iter()
        .filter_map(|e| match e {
            TestEvent::Finished {
                name,
                outcome,
                message,
                ..
            } => Some((name.as_str(), *outcome, message.as_deref())),
            _ => None,
        })
        .collect();
    assert_eq!(
        results,
        [
            ("adds", Outcome::Passed, None),
            ("divides", Outcome::Failed, None),
            ("rounds", Outcome::Ignored, Some("no floats")),
        ]
    );
    assert!(
        matches!(events.last(), Some(TestEvent::SuiteFinished { suite: 0, summary, listed: false })
        if (summary.passed, summary.failed, summary.ignored) == (1, 1, 1))
    );

    // The tree the Tests tool draws.
    let counts = tree.counts();
    assert_eq!((counts.passed, counts.failed, counts.ignored), (1, 1, 1));
    let failed = tree.failed();
    assert_eq!(failed.len(), 1);
    assert_eq!(failed[0].name, "divides");
    assert!(tree
        .children(tree.root())
        .iter()
        .any(|id| tree.node(*id).kind == NodeKind::Suite));

    done.unregister();
    assert!(testing::runner("sample:tap").is_none());
}

#[test]
fn a_reader_the_pack_lost_leaves_the_lines_to_the_console() {
    let pack = guest("lost");
    let runner = seams::PackRunner::runner(&pack, "spin-reader");
    assert_eq!(runner.id, "lost:spin-reader");
    // Its constructor runs past its budget: the run's lines are the
    // console's, with why.
    let plan = (runner.plan)(&command(), &testing::Prepared::nothing()).unwrap();
    let mut reader = plan.reader();
    let events = reader.feed(Stream::Stdout, "ok\tx\t1");
    assert!(matches!(
        &events[0],
        TestEvent::Text {
            stream: Stream::Stderr,
            ..
        }
    ));
    assert!(matches!(&events[1], TestEvent::Text { line, .. } if line == "ok\tx\t1"));

    // A live reader whose pack is started again under it says so once.
    let runner = seams::PackRunner::runner(&pack, "lines");
    let plan = (runner.plan)(&command(), &testing::Prepared::nothing()).unwrap();
    let mut reader = plan.reader();
    let first = reader.feed(Stream::Stdout, "suite\ta.t\t1");
    assert!(matches!(&first[0], TestEvent::Suite { .. }));
    assert!(reader.feed(Stream::Stdout, "spin").iter().any(|e| matches!(
        e,
        TestEvent::Text {
            stream: Stream::Stderr,
            ..
        }
    )));
    let after = reader.feed(Stream::Stdout, "ok\tx\t1");
    assert!(matches!(
        &after[..],
        [TestEvent::Text {
            stream: Stream::Stdout,
            ..
        }]
    ));
    assert!(reader.finish().is_empty());
}

#[test]
fn the_guests_build_tool_and_manifest_help_are_found_by_the_rows_name() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("tasks.txt"), "build/debug\ntest\n").unwrap();
    let pack = guest("tasks");
    let rows = [BuildToolRow {
        name: "tasks:tasks".into(),
        title: "Tasks".into(),
        manifests: vec!["tasks.txt".into()],
    }];
    let done = seams::register(&pack, &rows).unwrap();
    assert_eq!(done.runners, ["tasks:lines", "tasks:spin-reader"]);
    assert_eq!(done.build_tools, ["tasks:tasks"]);
    assert_eq!(done.helps, ["tasks:tasks"]);

    // The build tool: its words, its tree, what an action launches.
    let tool = weep_cargo::build_tool("tasks:tasks").unwrap();
    assert_eq!(tool.words.name, "Tasks");
    assert!(tool.coverage.is_none());
    let project = tool.load(dir.path()).unwrap();
    assert!(project.covers(&dir.path().join("tasks.txt")));
    let tree = project.tree(&serde_json::Value::Null);
    let labels: Vec<&str> = tree.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(labels, ["build", "test"]);
    assert_eq!(tree[0].children[0].id, "build/debug");
    assert_eq!(tree[1].primary().unwrap().id, "run");
    assert_eq!(tree[1].icon, Some(weep_cargo::build::Icon::Script));
    let launch = project
        .launch(&serde_json::Value::Null, "test", "run")
        .unwrap();
    assert_eq!(launch.row["program"], "echo");
    assert!(!launch.debug);
    assert!(project
        .launch(&serde_json::Value::Null, "test", "debug")
        .is_none());
    let empty = tempfile::tempdir().unwrap();
    assert!(tool.load(empty.path()).is_err());

    // Manifest help: hints, a finding with its fix, completion, in chars.
    let help = weep_crates::help("tasks:tasks").unwrap();
    assert!(help.lookups_key.is_empty());
    let helper = help.open(Path::new("/unused"));
    let manifest = dir.path().join("pack.toml");
    let survey = helper.survey_at(
        &manifest,
        dir.path(),
        "a = 1\nbé\n",
        None,
        weep_crates::Network::Off,
    );
    assert_eq!(survey.hints[0].offset, 5);
    assert_eq!(survey.findings[0].range, 6..8);
    let (title, edit) = survey.findings[0].fix.clone().unwrap();
    assert_eq!(
        (title.as_str(), edit.range, edit.text.as_str()),
        ("Add a value", 8..8, " = \"\"")
    );
    let completion = helper.complete_at(
        &manifest,
        dir.path(),
        "x\nbe",
        4,
        weep_crates::Network::Off,
        false,
    );
    assert_eq!(completion.typed, "be");
    assert_eq!(completion.items[0].label, "beta");
    assert_eq!(completion.items[0].replace, 2..4);

    done.unregister();
    assert!(weep_cargo::build_tool("tasks:tasks").is_none());
    assert!(weep_crates::help("tasks:tasks").is_none());
}

#[test]
fn a_row_naming_another_packs_build_tool_is_refused() {
    let pack = guest("mine");
    let rows = [BuildToolRow {
        name: "theirs:tasks".into(),
        title: "Tasks".into(),
        manifests: vec!["tasks.txt".into()],
    }];
    let err = seams::register(&pack, &rows).unwrap_err();
    assert!(err.contains("theirs:tasks"), "{err}");
    // Nothing is left behind.
    assert!(testing::runner("mine:lines").is_none());
}

/// One instance behind the seams serves every workspace that uses it:
/// each call gets the roots of the workspace its place is in, and a
/// place in none gets none.
#[test]
fn each_seam_call_gets_the_roots_of_its_workspace() {
    let a = tempfile::tempdir().unwrap();
    let b = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    for (dir, text) in [(&a, "alpha\n"), (&b, "beta\n"), (&elsewhere, "gamma\n")] {
        std::fs::create_dir_all(dir.path().join("src/nested")).unwrap();
        std::fs::write(dir.path().join("src/a.txt"), text).unwrap();
        std::fs::write(dir.path().join("src/nested/tasks.txt"), "build\n").unwrap();
    }
    let real = |d: &tempfile::TempDir| d.path().canonicalize().unwrap();
    let setup = Setup {
        capabilities: weep_plugin::Capabilities {
            read_workspace: true,
            ..Default::default()
        },
        ..Setup::new("roots")
    };
    let pack: Shared = Arc::new(Mutex::new(
        PackHost::new(None).unwrap().load(GUEST, setup).unwrap(),
    ));
    let roots = seams::Roots::default();
    roots.set(1, vec![real(&a)]);
    roots.set(2, vec![real(&b)]);
    let rows = [BuildToolRow {
        name: "roots:tasks".into(),
        title: "Tasks".into(),
        manifests: vec!["tasks.txt".into()],
    }];
    let done = seams::register_in(&pack, &rows, &roots).unwrap();
    let held = |pack: &Shared| pack.lock().unwrap().roots().to_vec();

    // The build tool: the folder's workspace.
    let tool = weep_cargo::build_tool("roots:tasks").unwrap();
    let project = tool.load(&b.path().join("src/nested")).unwrap();
    assert_eq!(held(&pack), [real(&b)]);
    // What the pack reads then is that workspace's.
    let out = pack
        .lock()
        .unwrap()
        .run("roots:read-file", weep_plugin::Context::default())
        .unwrap();
    assert_eq!(out.notices, ["beta\n"]);
    tool.load(&a.path().join("src/nested")).unwrap();
    assert_eq!(held(&pack), [real(&a)]);
    project.launch(&serde_json::Value::Null, "build", "run");
    assert_eq!(held(&pack), [real(&b)], "the project's own workspace");
    // A folder in no workspace: no roots, so nothing of a workspace.
    tool.load(&elsewhere.path().join("src/nested")).unwrap();
    assert!(held(&pack).is_empty());
    let err = pack
        .lock()
        .unwrap()
        .run("roots:read-file", weep_plugin::Context::default())
        .unwrap_err();
    assert!(err.contains("no roots"), "{err}");

    // Manifest help: the manifest's workspace.
    let helper = weep_crates::help("roots:tasks")
        .unwrap()
        .open(Path::new("/unused"));
    let manifest = a.path().join("src/nested/tasks.txt");
    helper.survey_at(&manifest, a.path(), "x\n", None, weep_crates::Network::Off);
    assert_eq!(held(&pack), [real(&a)]);
    helper.complete_at(
        &b.path().join("tasks.txt"),
        b.path(),
        "x",
        1,
        weep_crates::Network::Off,
        false,
    );
    assert_eq!(held(&pack), [real(&b)]);

    // A test run: its folder's workspace, kept for each line it reads
    // whatever another call set meanwhile.
    let runner = testing::runner("roots:lines").unwrap();
    let command = Command {
        cwd: a.path().join("src"),
        ..command()
    };
    let prepared = (runner.setup)(None, None, &command);
    let plan = (runner.plan)(&command, &prepared).unwrap();
    let mut reader = plan.reader();
    assert_eq!(held(&pack), [real(&a)]);
    tool.load(&b.path().join("src/nested")).unwrap();
    reader.feed(Stream::Stdout, "plain");
    assert_eq!(held(&pack), [real(&a)]);

    // A workspace closed: its places are in none.
    roots.remove(2);
    tool.load(&b.path().join("src/nested")).unwrap();
    assert!(held(&pack).is_empty());
    done.unregister();
}
