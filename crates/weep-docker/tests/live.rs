//! The crate against a real daemon. Opt in with `WEEP_TEST_DOCKER=1`; each
//! test says so and passes where it is unset, where there is no `docker`,
//! or where this user may not reach the daemon.
//!
//! Safe on a developer's machine: every object is named
//! `weep-test-<pid>-…` and labelled `cc.weep.test=1`, exactly those are
//! removed at the end (a failed test's too), no port is published, no
//! folder is mounted, nothing is pulled. The image is imported from a
//! static BusyBox for Linux (`WEEP_TEST_BUSYBOX`, else one on `PATH` that is
//! static; `nix build nixpkgs#pkgsStatic.busybox`). On Windows and macOS
//! Docker Desktop runs it, and one comes out of the image `busybox:musl`:
//! `docker create --name bb busybox:musl`, `docker cp bb:/bin/busybox .`,
//! `docker rm bb`.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};
use weep_docker::act::{self, Act};
use weep_docker::cli::READ_LIMIT;
use weep_docker::model::State;
use weep_docker::tree::{self, Key};
use weep_docker::watch::{Signal, Watch};
use weep_docker::{Docker, Snapshot};

const LABEL: &str = "cc.weep.test=1";

struct Scratch {
    docker: Docker,
    dir: tempfile::TempDir,
    prefix: String,
    image: String,
}

fn skip(why: &str) -> Option<Scratch> {
    eprintln!("skipped: {why}");
    None
}

fn busybox() -> Option<PathBuf> {
    let named = std::env::var_os("WEEP_TEST_BUSYBOX").map(PathBuf::from);
    named.filter(|p| p.is_file()).or_else(|| {
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path)
            .map(|d| d.join("busybox"))
            .filter(|p| p.is_file())
            // A static program names no loader.
            .find(|p| {
                std::fs::read(p)
                    .is_ok_and(|b| !b.windows(9).any(|w| w == b"ld-linux-" || w == b"/ld-musl-"))
            })
    })
}

/// A tar (ustar) of `bin/busybox` and the names it goes by, written here:
/// Windows has neither the links nor the mode an archiver would read.
fn image_tar(busybox: &[u8]) -> Vec<u8> {
    let mut tar = Vec::new();
    let mut entry = |name: &str, kind: u8, link: &str, body: &[u8]| {
        let mut head = [0u8; 512];
        let mut put = |at: usize, text: &str| {
            head[at..at + text.len()].copy_from_slice(text.as_bytes());
        };
        put(0, name);
        put(100, "0000755");
        put(108, "0000000");
        put(116, "0000000");
        put(124, &format!("{:011o}", body.len()));
        put(136, "00000000000");
        // The sum is taken with its own field blank.
        put(148, "        ");
        put(157, link);
        put(257, "ustar");
        put(263, "00");
        head[156] = kind;
        let sum: u32 = head.iter().map(|b| u32::from(*b)).sum();
        head[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
        tar.extend_from_slice(&head);
        tar.extend_from_slice(body);
        tar.resize(tar.len().next_multiple_of(512), 0);
    };
    entry("bin/", b'5', "", b"");
    entry("bin/busybox", b'0', "", busybox);
    for name in ["sh", "sleep", "echo", "true"] {
        entry(&format!("bin/{name}"), b'2', "busybox", b"");
    }
    tar.resize(tar.len() + 1024, 0);
    tar
}

impl Scratch {
    fn new(test: &str) -> Option<Scratch> {
        if std::env::var("WEEP_TEST_DOCKER").as_deref() != Ok("1") {
            return skip("set WEEP_TEST_DOCKER=1 to test against this machine's Docker");
        }
        let docker = Docker::default();
        if let Err(error) = docker.run(&["version"], READ_LIMIT) {
            return skip(&error.text());
        }
        let Some(busybox) = busybox() else {
            return skip("no static BusyBox: name one with WEEP_TEST_BUSYBOX");
        };
        let dir = tempfile::tempdir().unwrap();
        let tar = dir.path().join("root.tar");
        std::fs::write(&tar, image_tar(&std::fs::read(busybox).unwrap())).unwrap();
        let prefix = format!("weep-test-{}-{test}", std::process::id());
        let image = format!("{prefix}-img:latest");
        let scratch = Scratch {
            docker,
            dir,
            prefix,
            image,
        };
        let label = format!("LABEL {LABEL}");
        let tar = tar.to_string_lossy().into_owned();
        scratch.ask(&["import", "-c", &label, &tar, &scratch.image]);
        Some(scratch)
    }

    fn ask(&self, args: &[&str]) -> String {
        self.docker
            .run_in(args, Some(self.dir.path()), READ_LIMIT)
            .unwrap_or_else(|e| panic!("docker {args:?}: {}", e.text()))
            .trim()
            .to_string()
    }

    fn name(&self, what: &str) -> String {
        format!("{}-{what}", self.prefix)
    }

    /// A container that sleeps, its id.
    fn sleeper(&self, what: &str) -> String {
        let name = self.name(what);
        self.ask(&[
            "run",
            "-d",
            "--name",
            &name,
            "--label",
            LABEL,
            "--stop-timeout",
            "1",
            &self.image,
            "sleep",
            "120",
        ])
    }

    fn state(&self, id: &str) -> Option<State> {
        let snapshot = Snapshot::read(&self.docker).unwrap();
        snapshot.container(id).map(|c| c.state)
    }

    fn until(&self, what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < deadline, "{what} did not come");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

impl Drop for Scratch {
    /// Removes what bears both the label and this test's name.
    fn drop(&mut self) {
        let label = format!("label={LABEL}");
        for (list, remove) in [
            (vec!["ps", "-a", "--format", "{{.Names}}"], vec!["rm", "-f"]),
            (
                vec!["network", "ls", "--format", "{{.Name}}"],
                vec!["network", "rm"],
            ),
            (
                vec!["volume", "ls", "--format", "{{.Name}}"],
                vec!["volume", "rm"],
            ),
            (
                vec!["images", "--format", "{{.Repository}}:{{.Tag}}"],
                vec!["rmi"],
            ),
        ] {
            let mut list = list;
            list.extend(["--filter", &label]);
            let names = self.docker.run(&list, READ_LIMIT).unwrap_or_default();
            for name in names.lines().filter(|n| n.starts_with(&self.prefix)) {
                let mut args = remove.clone();
                args.push(name);
                if let Err(e) = self.docker.run(&args, READ_LIMIT) {
                    eprintln!("left behind: {name}: {}", e.text());
                }
            }
        }
    }
}

#[test]
fn containers_are_listed_acted_on_and_removed() {
    let Some(s) = Scratch::new("acts") else {
        return;
    };
    let volume = s.name("vol");
    s.ask(&["volume", "create", "--label", LABEL, &volume]);
    let network = s.name("net");
    let network_id = s.ask(&["network", "create", "--label", LABEL, &network]);
    let id = s.sleeper("a");

    let snapshot = Snapshot::read(&s.docker).unwrap();
    let container = snapshot.container(&id).expect("the container by its id");
    assert_eq!(container.name, s.name("a"));
    assert_eq!(container.image, s.image);
    assert_eq!(container.state, State::Running);
    assert!(snapshot.volumes.iter().any(|v| v.name == volume));
    assert!(snapshot
        .networks
        .iter()
        .any(|n| n.id == network_id && !n.predefined()));
    let image = snapshot
        .images
        .iter()
        .find(|i| i.reference().as_deref() == Some(&s.image))
        .expect("the image");
    let rows = tree::rows(&snapshot, &HashSet::new(), &s.prefix);
    assert_eq!(rows.iter().filter(|r| r.depth == 1).count(), 4, "{rows:#?}");

    let key = Key::Container(id.clone());
    let act = |key: &Key, act: Act| {
        let now = Snapshot::read(&s.docker).unwrap();
        assert!(act::offered(key, &now).contains(&act), "{key:?} {act:?}");
        act::run(&s.docker, &act::calls(key, act, &now))
    };
    let known = act::inspect(&s.docker, &key).unwrap();
    assert!(known.contains(&id) && known.trim_start().starts_with('['));
    act(&key, Act::Restart).unwrap();
    assert_eq!(s.state(&id), Some(State::Running));
    act(&key, Act::Stop).unwrap();
    assert!(matches!(s.state(&id), Some(State::Exited(Some(_)))));
    act(&key, Act::Start).unwrap();
    // An image in use is refused in Docker's words.
    let image = Key::Image {
        id: image.id.clone(),
        name: image.reference(),
    };
    let said = act(&image, Act::Delete).unwrap_err().text();
    assert!(said.contains("conflict"), "{said}");
    // Running: stopped, then removed.
    act(&key, Act::Delete).unwrap();
    assert_eq!(s.state(&id), None);
    act(&Key::Volume(volume.clone()), Act::Delete).unwrap();
    act(&Key::Network(network_id.clone()), Act::Delete).unwrap();
    act(&image, Act::Delete).unwrap();
    let after = Snapshot::read(&s.docker).unwrap();
    assert!(!after.volumes.iter().any(|v| v.name == volume));
    assert!(!after.networks.iter().any(|n| n.id == network_id));
    assert!(!after
        .images
        .iter()
        .any(|i| i.reference().as_deref() == Some(&s.image)));
}

#[test]
fn events_say_a_change_and_the_logs_and_a_shell_answer() {
    let Some(s) = Scratch::new("events") else {
        return;
    };
    let (tx, rx) = channel();
    let watch = Watch::start(&s.docker, move |signal| {
        let _ = tx.send(signal);
    })
    .unwrap();
    // The client says nothing once it listens.
    std::thread::sleep(Duration::from_millis(1500));
    let id = s.sleeper("e");
    assert_eq!(
        rx.recv_timeout(Duration::from_secs(20)),
        Ok(Signal::Changed)
    );
    drop(watch);
    // The shell's own line, without the terminal a test has not got.
    let shell = act::shell(&id);
    let mut args: Vec<&str> = shell.iter().map(String::as_str).collect();
    args.retain(|a| *a != "-it");
    s.ask(&args);
    let name = s.name("log");
    s.ask(&[
        "run", "--name", &name, "--label", LABEL, &s.image, "echo", "hello",
    ]);
    let id = s.ask(&["inspect", "--format", "{{.Id}}", &name]);
    let logs = act::logs(&Key::Container(id)).unwrap();
    let args: Vec<&str> = logs.iter().map(String::as_str).collect();
    assert_eq!(s.ask(&args), "hello");
}

#[test]
fn a_compose_project_is_found_and_acted_on_by_its_name() {
    let Some(s) = Scratch::new("comp") else {
        return;
    };
    if let Err(error) = s.docker.run(&["compose", "version"], READ_LIMIT) {
        eprintln!("skipped: no Compose: {}", error.text());
        return;
    }
    let project = s.name("p");
    let text = format!(
        "name: {project}\nservices:\n  one:\n    image: {image}\n    command: sleep 120\n    stop_grace_period: 1s\n    labels: [{LABEL}]\n  two:\n    image: {image}\n    command: sleep 120\n    stop_grace_period: 1s\n    labels: [{LABEL}]\nnetworks:\n  default:\n    labels: [{LABEL}]\n",
        image = s.image
    );
    let file = s.dir.path().join("compose.yaml");
    std::fs::write(&file, &text).unwrap();
    let names: Vec<String> = weep_docker::files::services(&text)
        .names
        .into_iter()
        .map(|(_, n)| n)
        .collect();
    assert_eq!(names, ["one", "two"]);
    s.ask(&["compose", "-f", "compose.yaml", "up", "-d"]);

    let key = Key::Project(project.clone());
    let up = || {
        let snapshot = Snapshot::read(&s.docker).unwrap();
        let projects = snapshot.projects();
        projects
            .iter()
            .find(|p| p.name == project)
            .map(|p| p.containers.iter().filter(|c| c.state.is_up()).count())
    };
    assert_eq!(up(), Some(2));
    let act = |act: Act| {
        let now = Snapshot::read(&s.docker).unwrap();
        act::run(&s.docker, &act::calls(&key, act, &now))
            .unwrap_or_else(|e| panic!("{}", e.text()));
    };
    act(Act::Stop);
    assert_eq!(up(), Some(0));
    act(Act::Start);
    assert_eq!(up(), Some(2));
    act(Act::Restart);
    assert_eq!(up(), Some(2));
    act(Act::Delete);
    assert_eq!(up(), None);
}

/// Stop ends a container whose process does not hear the signal its
/// client passes on.
#[test]
fn stopping_a_run_stops_its_container() {
    let Some(s) = Scratch::new("stop") else {
        return;
    };
    let name = s.name("r");
    let line = [
        "run",
        "--rm",
        "--name",
        &name,
        "--label",
        LABEL,
        "--stop-timeout",
        "1",
        &s.image,
        "sleep",
        "120",
    ];
    let mut args: Vec<String> = line.map(str::to_string).to_vec();
    let folder = s.dir.path().join("cid");
    let stop = weep_docker::stop::guard("docker", &mut args, Path::new("/"), &folder).unwrap();
    let mut client = Command::new("docker").args(&args).spawn().unwrap();
    let there = || {
        let snapshot = Snapshot::read(&s.docker).unwrap();
        snapshot
            .containers
            .iter()
            .any(|c| c.name == name && c.state == State::Running)
    };
    s.until("the container", there);
    assert!(stop(), "its id is known");
    assert!(stop(), "a second stop is the first");
    s.until("the end of the client", || !there());
    let _ = client.wait();
    drop(stop);
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);
}
