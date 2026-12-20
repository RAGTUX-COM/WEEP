//! The host against the committed test guest (`tests/guest`, rebuilt by
//! `jig pack-guest`): no wasm toolchain is needed here.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use weep_plugin::world::{self, Stream, TestEvent};
use weep_plugin::{Capabilities, Context, Document, Pack, PackHost, Setup};

const GUEST: &[u8] = include_bytes!("guest.wasm");

fn caps(toml_text: &str) -> Capabilities {
    let caps: Capabilities = toml::from_str(toml_text).unwrap();
    caps.check().unwrap();
    caps
}

fn all() -> Capabilities {
    caps(
        r#"
        readDocument = true
        editDocument = true
        readWorkspace = true
        writeWorkspace = true
        data = true
        processes = ["echo", "sleep", "sh"]
        "#,
    )
}

/// A workspace with `src/a.txt`, a `secret` beside its root, a data folder.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("root/src")).unwrap();
        std::fs::write(dir.path().join("root/src/a.txt"), "alpha\n").unwrap();
        std::fs::write(dir.path().join("secret"), "s").unwrap();
        Fixture { dir }
    }

    fn root(&self) -> PathBuf {
        self.dir.path().join("root")
    }

    fn setup(&self, capabilities: Capabilities) -> Setup {
        Setup {
            capabilities,
            roots: vec![self.root()],
            data_dir: Some(self.dir.path().join("data")),
            ..Setup::new("test")
        }
    }

    fn load(&self, capabilities: Capabilities) -> Pack {
        PackHost::new(None)
            .unwrap()
            .load(GUEST, self.setup(capabilities))
            .unwrap()
    }

    fn a(&self) -> String {
        std::fs::read_to_string(self.root().join("src/a.txt")).unwrap()
    }
}

fn document(path: &str, text: &str) -> Context {
    Context {
        document: Some(Document {
            path: PathBuf::from(path),
            text: text.into(),
        }),
        ..Context::default()
    }
}

#[test]
fn capabilities_are_off_unless_true() {
    let none = caps("");
    assert_eq!(none, Capabilities::default());
    let some = caps("readDocument = true\nwriteWorkspace = false\nnetwork = false");
    assert!(some.read_document && !some.write_workspace && !some.network);
    for refused in [
        "readDocuments = true",
        "network = true",
        "readDocument = \"yes\"",
        "processes = true",
    ] {
        assert!(
            toml::from_str::<Capabilities>(refused).is_err(),
            "{refused}"
        );
    }
    let bad = toml::from_str::<Capabilities>("processes = [\" cargo\"]").unwrap();
    assert!(bad.check().is_err());
}

#[test]
fn capabilities_say_what_they_grant() {
    let c = caps("readWorkspace = true\nprocesses = [\"cargo\"]");
    let words: Vec<String> = c.grants().into_iter().map(|g| g.words).collect();
    assert_eq!(
        words,
        ["Read the files of the workspace", "Run programs: cargo"]
    );
    assert!(!c.runs_anything());
    let shell = caps("processes = [\"cargo\", \"/usr/bin/bash\"]");
    assert!(shell.runs_anything());
    assert!(shell.grants()[0].words.contains("may run any program") && shell.grants()[0].warn);
    assert!(shell.widens(&c));
    assert!(!c.widens(&caps(
        "readWorkspace = true\nprocesses = [\"cargo\", \"git\"]"
    )));
    assert!(caps("data = true").widens(&c));
}

#[test]
fn a_pack_lists_its_parts() {
    let f = Fixture::new();
    let pack = f.load(Capabilities::default());
    assert!(pack
        .actions()
        .iter()
        .any(|a| a.id == "test:count" && a.has_check));
    assert_eq!(pack.dialects(), ["lines", "spin-reader"]);
    assert!(pack.has_build_tool() && pack.has_manifest_help());
    assert!(!pack.from_cache());
    let bad = PackHost::new(None).unwrap().load(GUEST, Setup::new("a:b"));
    assert!(bad.is_err());
    let garbage = PackHost::new(None).unwrap().load(b"\0asm", Setup::new("x"));
    assert!(garbage.is_err());
}

#[test]
fn an_action_reads_and_edits_its_document() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    let ctx = document("/w/notes.txt", "two words");
    assert!(pack.check("test:count", &ctx));
    assert!(!pack.check("test:count", &document("/w/a.rs", "x")));
    let out = pack.run("test:count", ctx).unwrap();
    assert_eq!(out.notices, ["2 words"]);
    let out = pack
        .run("test:upper", document("/w/a.rs", "héllo there"))
        .unwrap();
    assert_eq!(out.edits.len(), 1);
    assert_eq!(out.edits[0].range, 0..5);
    assert_eq!(out.edits[0].text, "HÉLLO");
}

#[test]
fn without_its_capability_an_import_is_refused() {
    let f = Fixture::new();
    let mut pack = f.load(Capabilities::default());
    let err = pack
        .run("test:count", document("/w/a.txt", "x"))
        .unwrap_err();
    assert!(err.contains("readDocument"), "{err}");
    let err = pack.run("test:read-file", Context::default()).unwrap_err();
    assert!(err.contains("readWorkspace"), "{err}");
    let err = pack.run("test:data", Context::default()).unwrap_err();
    assert!(err.contains("data"), "{err}");
    let err = pack.run("test:echo", Context::default()).unwrap_err();
    assert!(err.contains("processes"), "{err}");
    // Reading granted, writing not.
    let mut pack = f.load(caps("readWorkspace = true\nreadDocument = true"));
    let err = pack.run("test:write-file", Context::default()).unwrap_err();
    assert!(err.contains("writeWorkspace"), "{err}");
    let err = pack.run("test:upper", document("/w/a", "x")).unwrap_err();
    assert!(err.contains("editDocument"), "{err}");
    assert_eq!(f.a(), "alpha\n");
}

#[test]
fn the_workspace_is_read_under_its_roots_only() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    let out = pack.run("test:read-file", Context::default()).unwrap();
    assert_eq!(out.notices, ["alpha\n"]);
    let out = pack.run("test:read-outside", Context::default()).unwrap();
    assert!(out.notices[0].contains("outside the workspace"), "{out:?}");
    let out = pack.run("test:list-root", Context::default()).unwrap();
    assert_eq!(out.notices, ["src/"]);
    // An open editor's text is what the pack reads.
    let open = Context {
        document: None,
        open: vec![Document {
            path: f.root().join("src/a.txt"),
            text: "unsaved\n".into(),
        }],
        ..Context::default()
    };
    let out = pack.run("test:read-file", open).unwrap();
    assert_eq!(out.notices, ["unsaved\n"]);
}

#[cfg(unix)]
#[test]
fn a_link_out_of_the_roots_is_not_followed() {
    let f = Fixture::new();
    std::fs::remove_file(f.root().join("src/a.txt")).unwrap();
    std::os::unix::fs::symlink(f.dir.path().join("secret"), f.root().join("src/a.txt")).unwrap();
    let mut pack = f.load(all());
    let err = pack.run("test:read-file", Context::default()).unwrap_err();
    assert!(err.contains("outside the workspace"), "{err}");
}

#[test]
fn a_write_is_made_only_when_the_action_succeeds() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    let err = pack
        .run("test:write-then-fail", Context::default())
        .unwrap_err();
    assert!(err.contains("failed after the write"));
    assert_eq!(f.a(), "alpha\n");
    let out = pack.run("test:write-file", Context::default()).unwrap();
    assert_eq!(out.notices, ["alpha\nmore\n"]);
    assert_eq!(f.a(), "alpha\nmore\n");
    assert_eq!(out.written.len(), 1);
    // A file open in an editor is changed through the editor.
    let open = Context {
        document: None,
        open: vec![Document {
            path: f.root().join("src/a.txt"),
            text: "open\n".into(),
        }],
        ..Context::default()
    };
    let out = pack.run("test:write-file", open).unwrap();
    assert_eq!(
        out.open_writes,
        [(f.root().join("src/a.txt"), "open\nmore\n".into())]
    );
    assert_eq!(f.a(), "alpha\nmore\n");
}

#[test]
fn the_data_folder_keeps_what_an_action_wrote() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    assert_eq!(
        pack.run("test:data", Context::default()).unwrap().notices,
        ["runs: 1"]
    );
    assert_eq!(
        pack.run("test:data", Context::default()).unwrap().notices,
        ["runs: 2"]
    );
    let kept = std::fs::read_to_string(f.dir.path().join("data/runs.txt")).unwrap();
    assert_eq!(kept, "2\n");
}

#[test]
fn a_run_past_its_budget_is_stopped_and_the_pack_starts_again() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    assert_eq!(
        pack.run("test:memo", Context::default()).unwrap().notices,
        ["memo 1"]
    );
    assert_eq!(
        pack.run("test:memo", Context::default()).unwrap().notices,
        ["memo 2"]
    );
    let started = Instant::now();
    let err = pack.run("test:spin", Context::default()).unwrap_err();
    assert!(err.contains("time limit"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(pack.restarts(), 1);
    // A new instance: its memory is new, and it answers.
    assert_eq!(
        pack.run("test:memo", Context::default()).unwrap().notices,
        ["memo 1"]
    );
    // A check that never answers says no, within its shorter budget.
    let started = Instant::now();
    assert!(!pack.check("test:slow-check", &Context::default()));
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(pack.restarts(), 2);
}

#[test]
fn a_trap_is_reported_and_the_pack_starts_again() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    pack.run("test:memo", Context::default()).unwrap();
    let err = pack.run("test:crash", Context::default()).unwrap_err();
    assert!(err.contains("the pack stopped"), "{err}");
    assert_eq!(pack.restarts(), 1);
    assert_eq!(
        pack.run("test:memo", Context::default()).unwrap().notices,
        ["memo 1"]
    );
}

#[test]
fn the_compiled_form_is_cached() {
    let f = Fixture::new();
    let cache = f.dir.path().join("cache");
    let host = PackHost::new(Some(cache.clone())).unwrap();
    let first = host.load(GUEST, f.setup(all())).unwrap();
    assert!(!first.from_cache());
    let files: Vec<_> = std::fs::read_dir(&cache).unwrap().collect();
    assert_eq!(files.len(), 1);
    let second = PackHost::new(Some(cache.clone()))
        .unwrap()
        .load(GUEST, f.setup(all()))
        .unwrap();
    assert!(second.from_cache());
    // A damaged entry is compiled again, not run.
    let entry = files[0].as_ref().unwrap().path();
    let mut bytes = std::fs::read(&entry).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 0xff;
    std::fs::write(&entry, bytes).unwrap();
    let mut third = host.load(GUEST, f.setup(all())).unwrap();
    assert!(!third.from_cache());
    assert_eq!(
        third.run("test:memo", Context::default()).unwrap().notices,
        ["memo 1"]
    );
}

/// Pumps the pack until `done` says so, or a few seconds pass.
fn pump_until(pack: &mut Pack, mut done: impl FnMut(&[String]) -> bool) -> Vec<String> {
    let mut notices = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        for (_, result) in pack.pump(&Context::default()) {
            notices.extend(result.unwrap().notices);
        }
        if done(&notices) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    notices
}

#[test]
fn a_process_runs_outside_the_call_and_its_output_comes_back() {
    let f = Fixture::new();
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woken.clone();
    let mut setup = f.setup(all());
    setup.wake = Some(Arc::new(move || {
        w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }));
    let mut pack = PackHost::new(None).unwrap().load(GUEST, setup).unwrap();
    let out = pack.run("test:echo", Context::default()).unwrap();
    assert_eq!(out.notices, ["started 1"]);
    let notices = pump_until(&mut pack, |n| n.iter().any(|n| n.starts_with("echo said")));
    assert!(
        notices.contains(&"echo said: hello world; code 0".to_string()),
        "{notices:?}"
    );
    assert!(woken.load(std::sync::atomic::Ordering::SeqCst) > 0);
    assert_eq!(pack.processes(), 0);
}

#[test]
fn an_undeclared_program_is_refused() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    let out = pack.run("test:undeclared", Context::default()).unwrap();
    assert!(
        out.notices[0].contains("not among the manifest's programs"),
        "{out:?}"
    );
    // A check starts nothing.
    assert!(pack.check("test:start-in-check", &Context::default()));
}

#[test]
fn a_process_past_its_time_limit_is_killed() {
    let f = Fixture::new();
    let mut setup = f.setup(all());
    setup.process_timeout = Duration::from_millis(200);
    let mut pack = PackHost::new(None).unwrap().load(GUEST, setup).unwrap();
    pack.run("test:sleep", Context::default()).unwrap();
    let started = Instant::now();
    let notices = pump_until(&mut pack, |n| n.iter().any(|n| n.starts_with("sleep said")));
    assert!(
        notices.contains(&"sleep said: ; timed out".to_string()),
        "{notices:?}"
    );
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[cfg(unix)]
fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

#[cfg(unix)]
fn gone_soon(pid: i32) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if !alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

/// Starts `sh -c 'sleep 30 & echo $!; wait'` and waits for the child's pid.
#[cfg(unix)]
fn shell_with_child(pack: &mut Pack) -> (i32, i32) {
    let out = pack.run("test:group", Context::default()).unwrap();
    let process: u32 = out.notices[0]
        .strip_prefix("started ")
        .unwrap()
        .parse()
        .unwrap();
    let shell = pack.process_pid(process).unwrap() as i32;
    let notices = pump_until(pack, |n| n.iter().any(|n| n.starts_with("child ")));
    let child: i32 = notices
        .iter()
        .find_map(|n| n.strip_prefix("child "))
        .unwrap()
        .parse()
        .unwrap();
    assert!(alive(shell) && alive(child));
    (shell, child)
}

#[cfg(unix)]
#[test]
fn a_stopped_process_takes_its_group_with_it() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    let (shell, child) = shell_with_child(&mut pack);
    pack.stop_processes();
    assert!(gone_soon(shell), "the shell lives on");
    assert!(gone_soon(child), "the shell's child lives on");
    assert_eq!(pack.processes(), 0);
}

#[cfg(unix)]
#[test]
fn dropping_the_pack_kills_its_process_groups() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    let (shell, child) = shell_with_child(&mut pack);
    drop(pack);
    assert!(gone_soon(shell), "the shell lives on");
    assert!(gone_soon(child), "the shell's child lives on");
}

#[cfg(unix)]
#[test]
fn a_timed_out_group_dies_whole() {
    let f = Fixture::new();
    let mut setup = f.setup(all());
    setup.process_timeout = Duration::from_millis(500);
    let mut pack = PackHost::new(None).unwrap().load(GUEST, setup).unwrap();
    let (_, child) = shell_with_child(&mut pack);
    let notices = pump_until(&mut pack, |n| n.iter().any(|n| n.starts_with("group said")));
    assert!(
        notices.iter().any(|n| n.ends_with("timed out")),
        "{notices:?}"
    );
    assert!(gone_soon(child), "the shell's child lives on");
}

fn lines(pack: &mut Pack, dialect: &str, input: &[&str]) -> Vec<TestEvent> {
    let reader = pack.reader(dialect).unwrap();
    let mut events = Vec::new();
    for line in input {
        events.extend(pack.feed(&reader, Stream::Stdout, line).unwrap());
    }
    events.extend(pack.finish(reader).unwrap());
    events
}

#[test]
fn a_dialect_reads_a_runners_lines_into_test_events() {
    let f = Fixture::new();
    let mut pack = f.load(Capabilities::default());
    let events = lines(
        &mut pack,
        "lines",
        &[
            "suite\tchecks/math.txt\t3",
            "start\tadd/small",
            "ok\tadd/small\t4",
            "out\tadd/big\texpected: 4",
            "out\tadd/big\tactual: 5",
            "out\tadd/big\tat checks/math.txt:7",
            "fail\tadd/big\t2",
            "skip\tslow\tnot today",
            "end\t12",
            "something else",
        ],
    );
    use world::{Outcome, TestEvent as E};
    assert!(matches!(&events[0], E::Suite(s) if s.suite == 0 && s.info.name == "checks/math.txt"));
    assert!(matches!(&events[1], E::SuiteStarted(s) if s.test_count == 3));
    assert!(matches!(&events[2], E::Started(t) if t.name == "add/small"));
    assert!(
        matches!(&events[3], E::Finished(t) if t.outcome == Outcome::Passed && t.duration_ms == Some(4))
    );
    let failure = events
        .iter()
        .find_map(|e| match e {
            E::Failure(f) => Some(f.failure.clone()),
            _ => None,
        })
        .unwrap();
    let comparison = failure.comparison.unwrap();
    assert_eq!(
        (comparison.left.as_str(), comparison.right.as_str()),
        ("4", "5")
    );
    assert_eq!(failure.location.unwrap().line, 7);
    assert!(events.iter().any(
        |e| matches!(e, E::Finished(t) if t.outcome == Outcome::Ignored && t.message.as_deref() == Some("not today"))
    ));
    let summary = events
        .iter()
        .find_map(|e| match e {
            E::SuiteFinished(s) => Some(s.summary),
            _ => None,
        })
        .unwrap();
    assert_eq!((summary.passed, summary.failed, summary.ignored), (1, 1, 1));
    assert_eq!(summary.duration_ms, Some(12));
    assert!(
        matches!(events.last().unwrap(), E::Text(t) if t.line == "something else" && t.stream == Stream::Stdout)
    );
    // A file that never ended is said at the finish.
    let events = lines(&mut pack, "lines", &["suite\tx\t1", "garbled"]);
    assert!(events.contains(&E::Unreadable));
    assert!(events.contains(&E::BuildFinished(false)));
    assert!(pack.reader("nextest").is_err());
}

#[test]
fn a_reader_does_not_outlive_a_restart() {
    let f = Fixture::new();
    let mut pack = f.load(Capabilities::default());
    let reader = pack.reader("lines").unwrap();
    let err = pack.feed(&reader, Stream::Stdout, "spin").unwrap_err();
    assert!(err.contains("time limit"), "{err}");
    let err = pack.feed(&reader, Stream::Stdout, "start\tx").unwrap_err();
    assert!(err.contains("started again"), "{err}");
    assert!(pack.reader("spin-reader").is_err());
    assert_eq!(lines(&mut pack, "lines", &["start\tx"]).len(), 1);
}

#[test]
fn a_build_tool_reads_its_project_into_a_tree() {
    let f = Fixture::new();
    let mut pack = f.load(Capabilities::default());
    let manifest = Path::new("/w/tasks.txt");
    let tree = pack
        .project(manifest, "build/debug\nbuild/release\ntest\n")
        .unwrap();
    assert_eq!(tree.len(), 2);
    assert_eq!(tree[0].label, "build");
    let children: Vec<&str> = tree[0].children.iter().map(|n| n.id.as_str()).collect();
    assert_eq!(children, ["build/debug", "build/release"]);
    assert_eq!(tree[1].id, "test");
    assert_eq!(tree[1].actions[0].kind, world::ActionKind::Run);
    assert_eq!(tree[1].file.as_deref(), Some(manifest));
    let err = pack.project(manifest, "").unwrap_err();
    assert!(err.contains("names nothing"));
    let row = pack.launch(manifest, "test", "run").unwrap().unwrap();
    assert!(row.contains(r#""type":"command""#), "{row}");
    assert_eq!(pack.launch(manifest, "test", "debug").unwrap(), None);
}

#[test]
fn manifest_help_surveys_and_completes() {
    let f = Fixture::new();
    let mut pack = f.load(Capabilities::default());
    let manifest = Path::new("/w/pack.toml");
    let survey = pack.survey(manifest, "a = 1\nbé\n").unwrap();
    assert_eq!(survey.hints.len(), 1);
    assert_eq!(survey.hints[0].offset, 5);
    let finding = &survey.findings[0];
    assert_eq!((finding.range.start, finding.range.end), (6, 8));
    assert_eq!(finding.severity, world::Severity::Warning);
    assert_eq!(finding.fix.as_ref().unwrap().edit.range.start, 8);
    let completion = pack.complete(manifest, "x\nbe", 4).unwrap();
    assert_eq!(completion.typed, "be");
    let labels: Vec<&str> = completion.items.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(labels, ["beta"]);
    assert_eq!(
        (
            completion.items[0].replace.start,
            completion.items[0].replace.end
        ),
        (2, 4)
    );
}

/// The sample pack (`examples/pack`) exports actions and a test runner
/// alone: the host loads the parts a pack has.
#[test]
fn the_sample_pack_loads_with_only_its_parts() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pack/pack.wasm");
    let bytes = std::fs::read(path).unwrap();
    let mut pack = PackHost::new(None)
        .unwrap()
        .load(&bytes, Setup::new("sample"))
        .unwrap();
    assert!(!pack.has_build_tool() && !pack.has_manifest_help());
    assert!(pack.project(Path::new("/x"), "").is_err());
    assert_eq!(pack.dialects(), ["tap"]);
    assert_eq!(pack.actions()[0].id, "sample:word-count");
    // Its manifest declares exactly what its component exports.
    let manifest = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/pack/pack.toml"),
    )
    .unwrap();
    let manifest = weep_pack::Manifest::parse(&manifest).unwrap();
    assert!(manifest.problems(weep_plugin::WORLDS).is_empty());
    assert_eq!(
        pack.parts(),
        [
            weep_plugin::CodePart::Actions,
            weep_plugin::CodePart::TestRunner
        ]
    );
    assert!(weep_pack::part_problems(&manifest.parts, &pack.parts()).is_empty());
    let caps = Capabilities {
        read_document: true,
        ..Capabilities::default()
    };
    let mut pack = PackHost::new(None)
        .unwrap()
        .load(
            &bytes,
            Setup {
                capabilities: caps,
                ..Setup::new("sample")
            },
        )
        .unwrap();
    let out = pack
        .run("sample:word-count", document("/w/a.md", "one two three"))
        .unwrap();
    assert_eq!(out.notices, ["3 words"]);
    let events = lines(
        &mut pack,
        "tap",
        &["ok 1 - adds", "not ok 2 - divides", "1..2"],
    );
    assert_eq!(
        events
            .iter()
            .filter(|e| matches!(e, TestEvent::Finished(_)))
            .count(),
        2
    );
}
