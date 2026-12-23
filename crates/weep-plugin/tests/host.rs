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

/// Whether `program` is on `PATH`: the guest starts Unix's `echo` and
/// `sleep`, which a Windows machine has only with Git's or MSYS2's tools
/// there (`echo` is cmd's own word).
fn on_path(program: &str) -> bool {
    let names = [program.to_string(), format!("{program}.exe")];
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| names.iter().any(|n| dir.join(n).is_file()))
    })
}

#[test]
fn a_process_runs_outside_the_call_and_its_output_comes_back() {
    if !on_path("echo") {
        eprintln!("skipped: no echo program on PATH");
        return;
    }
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
    if !on_path("sleep") {
        eprintln!("skipped: no sleep program on PATH");
        return;
    }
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

/// Whether a process is still there. A zombie is not: in a container whose
/// first process reaps nothing, a killed orphan stays one.
#[cfg(target_os = "linux")]
fn alive(pid: i32) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        Ok(stat) => !stat
            .rsplit_once(')')
            .is_some_and(|(_, rest)| rest.trim_start().starts_with('Z')),
        Err(_) => false,
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn alive(pid: i32) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    unsafe { libc::kill(pid, 0) == 0 }
}

#[cfg(windows)]
fn alive(pid: i32) -> bool {
    weep_toolchain::job::alive(pid as u32)
}

/// Windows: the Windows id of the MSYS process `msys` (`$!` in Git's
/// `sh`), from Git's `ps`, whose `WINPID` column gives it.
#[cfg(windows)]
fn windows_pid(msys: i32) -> Option<i32> {
    let out = std::process::Command::new("ps")
        .args(["-p", &msys.to_string()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let row = text.lines().nth(1)?;
    row.split_whitespace().nth(3)?.parse().ok()
}

/// Whether Git's or MSYS2's `sh` and `sleep` are on PATH (Windows).
#[cfg(windows)]
fn has_shell() -> bool {
    on_path("sh") && on_path("sleep") && on_path("ps")
}

#[cfg(unix)]
fn has_shell() -> bool {
    true
}

#[cfg(any(unix, windows))]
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

/// Starts `sh -c 'sleep 30 & echo $!; wait'` and waits for the child's pid
/// (Windows: `$!` is MSYS's own id, turned into Windows' by Git's `ps`).
#[cfg(any(unix, windows))]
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
    #[cfg(windows)]
    let child = windows_pid(child).expect("the sleep's Windows id");
    assert!(alive(shell) && alive(child));
    (shell, child)
}

#[cfg(any(unix, windows))]
#[test]
fn a_stopped_process_takes_its_group_with_it() {
    if !has_shell() {
        eprintln!("skipped: no sh and sleep programs on PATH");
        return;
    }
    let f = Fixture::new();
    let mut pack = f.load(all());
    let (shell, child) = shell_with_child(&mut pack);
    pack.stop_processes();
    assert!(gone_soon(shell), "the shell lives on");
    assert!(gone_soon(child), "the shell's child lives on");
    assert_eq!(pack.processes(), 0);
}

#[cfg(any(unix, windows))]
#[test]
fn dropping_the_pack_kills_its_process_groups() {
    if !has_shell() {
        eprintln!("skipped: no sh and sleep programs on PATH");
        return;
    }
    let f = Fixture::new();
    let mut pack = f.load(all());
    let (shell, child) = shell_with_child(&mut pack);
    drop(pack);
    assert!(gone_soon(shell), "the shell lives on");
    assert!(gone_soon(child), "the shell's child lives on");
}

#[cfg(any(unix, windows))]
#[test]
fn a_timed_out_group_dies_whole() {
    if !has_shell() {
        eprintln!("skipped: no sh and sleep programs on PATH");
        return;
    }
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

/// The sample pack (`examples/pack`) exports actions, a test runner, a
/// tool, status items, a settings page, code vision and a Goto group alone:
/// the host loads the parts a pack has.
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
            weep_plugin::CodePart::TestRunner,
            weep_plugin::CodePart::Tool,
            weep_plugin::CodePart::Status,
            weep_plugin::CodePart::Settings,
            weep_plugin::CodePart::CodeVision,
            weep_plugin::CodePart::Goto,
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
    // What it shows: the words by count, each opening its first line.
    let call = Context {
        settings: vec![("minLength".into(), serde_json::json!(4))],
        ..document("/w/a.md", "one three\nthree two")
    };
    let model = pack.tool_model("words", &call).unwrap();
    let rows: Vec<(&str, Option<&str>)> = model
        .rows
        .iter()
        .map(|r| (r.text.as_str(), r.secondary.as_deref()))
        .collect();
    assert_eq!(rows, [("three", Some("2 times"))]);
    let items = pack.status(&call).unwrap();
    assert_eq!(items[0].text, "2 words");
    assert_eq!(items[0].action.as_deref(), Some("sample:word-count"));
    assert_eq!(model.buttons[0].action, "sample:word-count");
    let page = pack.settings_page().unwrap();
    let keys: Vec<&str> = page.iter().map(|s| s.key.as_str()).collect();
    assert_eq!(keys, ["minLength", "ignoreCase", "sort", "watched"]);
    // Code vision over the headings, a mark on each watched word's line,
    // its words in Goto.
    let notes = Context {
        settings: vec![("watched".into(), serde_json::json!(["todo"]))],
        ..document("/w/a.md", "# One\nsome words\n## Two\nTODO this\n")
    };
    let entries = pack.code_vision(&notes).unwrap();
    let labels: Vec<(u32, &str)> = entries.iter().map(|e| (e.line, e.label.as_str())).collect();
    assert_eq!(labels, [(1, "2 words"), (3, "2 words")]);
    let marks = pack.code_marks(&notes).unwrap();
    assert_eq!(marks.len(), 1);
    assert_eq!(
        (marks[0].line, marks[0].tooltip.as_str()),
        (4, "Watched word: todo")
    );
    let group = pack.goto_group(&notes).unwrap();
    assert!(group.before_query);
    assert_eq!(group.title, "Words");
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

/// The test guest as `weep:pack@0.1.0` built it (`tests/guest-0.1.0.wasm`,
/// the guest before the world's second version): it loads and runs as it
/// did, and has none of 0.2.0's parts.
#[test]
fn a_0_1_0_pack_loads_unchanged() {
    let old = include_bytes!("guest-0.1.0.wasm");
    let f = Fixture::new();
    let mut pack = PackHost::new(None)
        .unwrap()
        .load(old, f.setup(all()))
        .unwrap();
    assert_eq!(
        pack.parts(),
        [
            weep_plugin::CodePart::Actions,
            weep_plugin::CodePart::TestRunner,
            weep_plugin::CodePart::BuildTool,
            weep_plugin::CodePart::ManifestHelp,
        ]
    );
    let out = pack
        .run("test:count", document("/w/a.txt", "one two"))
        .unwrap();
    assert_eq!(out.notices, ["2 words"]);
    assert!(pack.tools().is_empty());
    assert!(pack.status(&Context::default()).is_err());
    assert!(pack.settings_page().is_err());
    assert!(!lines(
        &mut pack,
        "lines",
        &["suite\ta.rs\t1", "ok\tx\t1", "end\t2"]
    )
    .is_empty());
    assert!(weep_plugin::WORLDS.contains(&"weep:pack@0.1.0"));
}

/// A tool's model: empty with its button until an action fills it, which
/// says so through the wake; rows as a tree, locations under the roots,
/// actions of the pack's own, the row's key handed back as `chosen`.
#[test]
fn a_tool_is_a_model_the_pack_says_changed() {
    let f = Fixture::new();
    let woke = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let w = woke.clone();
    let mut pack = PackHost::new(None)
        .unwrap()
        .load(
            GUEST,
            Setup {
                wake: Some(Arc::new(move || {
                    w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                })),
                ..f.setup(all())
            },
        )
        .unwrap();
    let tools: Vec<&str> = pack.tools().iter().map(|t| t.title.as_str()).collect();
    assert_eq!(tools, ["Items", "Never answers"]);
    let empty = pack.tool_model("items", &Context::default()).unwrap();
    assert!(empty.rows.is_empty());
    // The toolbar: its buttons whether or not there are rows.
    let buttons: Vec<(&str, &str, bool)> = empty
        .buttons
        .iter()
        .map(|b| (b.tooltip.as_str(), b.action.as_str(), b.enabled))
        .collect();
    assert_eq!(
        buttons,
        [
            ("Fill", "test:refresh", true),
            ("Say the chosen row", "test:chosen", false)
        ]
    );
    assert_eq!(empty.empty.title, "No items");
    assert_eq!(
        empty.empty.button,
        Some(("Fill".to_string(), "test:refresh".to_string()))
    );
    // A check cannot say a change; an action can, once per surface.
    assert!(pack.check("test:say-changed", &Context::default()));
    assert!(pack.take_changed().is_empty());
    assert_eq!(woke.load(std::sync::atomic::Ordering::SeqCst), 0);
    pack.run("test:refresh", Context::default()).unwrap();
    assert_eq!(woke.load(std::sync::atomic::Ordering::SeqCst), 1);
    use weep_plugin::shown::Surface;
    assert_eq!(pack.take_changed(), [Surface::Tool, Surface::Status]);
    assert!(pack.take_changed().is_empty());
    let model = pack.tool_model("items", &Context::default()).unwrap();
    assert_eq!(model.rows.len(), 2);
    assert!(model.buttons[1].enabled);
    let a = &model.rows[0];
    assert_eq!(a.secondary.as_deref(), Some("1 fills"));
    assert_eq!(
        a.children[0].location.as_ref().unwrap().path,
        f.root().canonicalize().unwrap().join("src/a.txt")
    );
    assert_eq!(a.children[1].action.as_deref(), Some("test:chosen"));
    let chosen = Context {
        chosen: Some("a/run".into()),
        ..Context::default()
    };
    assert_eq!(
        pack.run("test:chosen", chosen).unwrap().notices,
        ["chosen a/run"]
    );
    assert_eq!(
        pack.run("test:chosen", Context::default()).unwrap().notices,
        ["chosen nothing"]
    );
    assert!(pack.tool_model("nope", &Context::default()).is_err());
    // A model past its budget: said, and the instance starts again.
    let err = pack.tool_model("slow", &Context::default()).unwrap_err();
    assert!(err.contains("time limit"), "{err}");
    assert_eq!(pack.restarts(), 1);
    assert!(pack
        .tool_model("items", &Context::default())
        .unwrap()
        .rows
        .is_empty());
}

#[test]
fn status_items_code_vision_and_a_goto_group() {
    let f = Fixture::new();
    let mut pack = f.load(all());
    let items = pack.status(&document("/w/notes.md", "")).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].text, "notes.md (0)");
    assert_eq!(items[0].tooltip.as_deref(), Some("The document"));
    let entries = pack
        .code_vision(&document("/w/a.md", "# One\ntext\n## Two\n"))
        .unwrap();
    let lines: Vec<(u32, &str)> = entries.iter().map(|e| (e.line, e.label.as_str())).collect();
    assert_eq!(lines, [(1, "5 chars"), (3, "6 chars")]);
    assert_eq!(entries[0].action.as_deref(), Some("test:chosen"));
    // Its gutter marks, the slot's other half.
    let marks = pack
        .code_marks(&document("/w/a.md", "# One\ntext\n## Two\n"))
        .unwrap();
    let kinds: Vec<(u32, weep_plugin::shown::MarkKind, &str)> = marks
        .iter()
        .map(|m| (m.line, m.kind, m.tooltip.as_str()))
        .collect();
    use weep_plugin::shown::MarkKind;
    assert_eq!(
        kinds,
        [
            (1, MarkKind::Implemented, "Heading of level 1"),
            (3, MarkKind::Implementing, "Heading of level 2")
        ]
    );
    assert_eq!(marks[1].action.as_deref(), Some("test:chosen"));
    // Without readDocument the pack cannot read the file: no entries.
    let mut blind = f.load(Capabilities::default());
    assert!(blind
        .code_vision(&document("/w/a.md", "# One\n"))
        .unwrap()
        .is_empty());
    assert!(blind
        .code_marks(&document("/w/a.md", "# One\n"))
        .unwrap()
        .is_empty());
    let group = pack.goto_group(&Context::default()).unwrap();
    assert_eq!(group.title, "Test items");
    assert!(group.before_query);
    assert_eq!(group.items.len(), 2);
    assert!(group.items[0].location.is_some() && group.items[1].action.is_some());
}

/// The settings page as data; `settings.get` reads only the pack's keys
/// the app put in the call, as JSON.
#[test]
fn a_settings_page_and_the_values_its_pack_reads() {
    let f = Fixture::new();
    let mut pack = f.load(Capabilities::default());
    let page = pack.settings_page().unwrap();
    assert_eq!(page[0].key, "greeting");
    assert_eq!(page[0].default, serde_json::json!("hello"));
    let values = weep_plugin::shown::values(
        "test",
        &page,
        &[&|k: &str| match k {
            "test.loud" => Some(serde_json::json!(true)),
            "test.tags" => Some(serde_json::json!(["x", "y"])),
            // Not one of its fields: passed over for the default.
            "test.limits" => Some(serde_json::json!({"words": 1})),
            _ => None,
        }],
    );
    let call = Context {
        settings: values,
        ..Context::default()
    };
    assert_eq!(
        pack.run("test:setting", call).unwrap().notices,
        ["greeting \"hello\" loud true tags [\"x\",\"y\"] limits {\"lines\":3} other none"]
    );
}
