use super::*;
use weep_cargo::build::{discover, find, load_all};

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A workspace of two modules: `app` (a program at its root and at
/// `cmd/tool`, requirements direct and indirect, one replaced by a
/// folder, a tool, an exclusion, a retraction) and `lib` (a library);
/// `extra` a module below that `go.work` does not use.
fn workspace(root: &Path) {
    write(
        root,
        "go.work",
        "go 1.26\n\nuse (\n\t./app\n\t./lib\n\t./gone\n)\n\nreplace example.com/x v1.0.0 => example.com/y v1.0.1\n",
    );
    write(
        root,
        "app/go.mod",
        "module example.com/weep/app\n\ngo 1.26\n\ntoolchain go1.26.10\n\nrequire (\n\texample.com/weep/lib v0.0.0\n\tgolang.org/x/text v0.21.0\n\tgithub.com/BurntSushi/toml v1.4.0 // indirect\n)\n\nreplace example.com/weep/lib => ../lib\n\nexclude golang.org/x/text v0.20.0\n\nretract v0.9.0 // Broken.\n\ntool golang.org/x/tools/cmd/stringer\n",
    );
    write(root, "app/main.go", "package main\n\nfunc main() {}\n");
    write(
        root,
        "app/cmd/tool/tool.go",
        "package main\n\nfunc main() {}\n",
    );
    write(root, "app/internal/x.go", "package internal\n");
    write(root, "app/vendor/v/main.go", "package main\n");
    write(
        root,
        "lib/go.mod",
        "module example.com/weep/lib\n\ngo 1.26\n",
    );
    write(root, "lib/lib.go", "package lib\n");
    write(
        root,
        "lib/nested/go.mod",
        "module example.com/weep/nested\n\ngo 1.26\n",
    );
    write(
        root,
        "lib/nested/main.go",
        "package main\n\nfunc main() {}\n",
    );
    write(
        root,
        "extra/go.mod",
        "module example.com/weep/extra\n\ngo 1.26\n",
    );
}

fn labels(nodes: &[Node]) -> Vec<(String, String)> {
    nodes
        .iter()
        .map(|n| (n.label.clone(), n.note.clone()))
        .collect()
}

#[test]
fn a_workspace_of_two_modules_is_one_tree() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let files = [
        "go.work",
        "app/go.mod",
        "lib/go.mod",
        "lib/nested/go.mod",
        "extra/go.mod",
    ];
    let manifests: Vec<PathBuf> = discover(files, &["go.mod", "go.work"])
        .iter()
        .map(|m| root.join(m))
        .collect();
    let (read, left) = load_all(&manifests, 8, &load);
    assert_eq!(left, 0);
    // The workspace covers its two modules; `extra` and `nested`, which it
    // does not use, are read on their own.
    let roots: Vec<String> = read
        .iter()
        .map(|(_, l)| {
            let p = l.as_ref().unwrap();
            crate::project::tests::rel(p.root(), root)
        })
        .collect();
    assert_eq!(roots, [".", "extra", "lib/nested"]);
    let work = read[0].1.as_ref().unwrap();
    assert_eq!(
        work.notes(&Value::Null),
        ["go.work uses ./gone, which holds no go.mod"]
    );
    let tree = work.tree(&Value::Null);
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].note, "go 1.26");
    assert_eq!(
        labels(&tree[0].children),
        [
            (
                "example.com/weep/app".into(),
                "go 1.26 · toolchain go1.26.10".into()
            ),
            ("example.com/weep/lib".into(), "go 1.26".into()),
            ("Replaced".into(), "1".into()),
        ]
    );
    let app = &tree[0].children[0];
    assert_eq!(
        labels(&app.children)
            .into_iter()
            .map(|(l, _)| l)
            .collect::<Vec<_>>(),
        [
            "Programs",
            "Dependencies",
            "Tools",
            "Replaced",
            "Excluded",
            "Retracted"
        ]
    );
    // The programs: the module's own folder and `cmd/tool`, not `vendor`.
    assert_eq!(
        labels(&app.children[0].children),
        [
            ("app".into(), ".".into()),
            ("tool".into(), "./cmd/tool".into())
        ]
    );
    assert_eq!(
        app.children[0].children[1].file.as_deref(),
        Some(root.join("app/cmd/tool/tool.go").as_path())
    );
    // Direct requirements, then the indirect under their group; a folder
    // replacement says where and opens its module, and is not updated.
    let deps = &app.children[1].children;
    assert_eq!(
        labels(deps),
        [
            ("example.com/weep/lib".into(), "v0.0.0 ⇒ ../lib".into()),
            ("golang.org/x/text".into(), "v0.21.0".into()),
            ("Indirect".into(), "1".into()),
        ]
    );
    assert_eq!(
        deps[0].file.as_deref(),
        Some(root.join("app/../lib/go.mod").as_path())
    );
    assert!(deps[0].actions.is_empty());
    assert_eq!(deps[1].actions[0].label, "go get golang.org/x/text@latest");
    assert_eq!(deps[2].children[0].label, "github.com/BurntSushi/toml");
    assert_eq!(
        labels(&app.children[2].children),
        [("stringer".into(), "golang.org/x/tools/cmd/stringer".into())]
    );
    assert_eq!(
        labels(&app.children[5].children),
        [("v0.9.0".into(), "Broken.".into())]
    );
    // The module's clicks, the build first.
    let clicks: Vec<&str> = app.actions.iter().map(|a| a.label.as_str()).collect();
    assert_eq!(
        clicks,
        [
            "go build ./...",
            "go vet ./...",
            "go generate ./...",
            "go mod tidy",
            "go mod download",
            "go mod vendor"
        ]
    );
    assert!(work.covers(&root.join("lib/go.mod")) && work.covers(&root.join("go.work")));
    assert!(!work.covers(&root.join("extra/go.mod")));
}

pub(crate) fn rel(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(r) if r.as_os_str().is_empty() => ".".into(),
        Ok(r) => r.to_string_lossy().into_owned(),
        Err(_) => path.display().to_string(),
    }
}

#[test]
fn what_each_node_starts() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let work = load(root).unwrap();
    let launch = |node: &str, action: &str| work.launch(&Value::Null, node, action).map(|l| l.row);
    let tidy = launch("mod:app", "tidy").unwrap();
    assert_eq!(tidy["type"], "command");
    assert_eq!(tidy["program"], "go");
    assert_eq!(tidy["args"], json!(["mod", "tidy"]));
    assert_eq!(tidy["name"], "go mod tidy (app)");
    assert_eq!(
        tidy["workingDir"],
        json!(root.join("app").display().to_string())
    );
    assert_eq!(tidy["environment"], json!({"GOTOOLCHAIN": "local"}));
    // Nothing of the user's proxy or flags is taken away.
    assert!(tidy["environment"].get("GOPROXY").is_none());
    let vendor = launch("mod:lib", "vendor").unwrap();
    assert_eq!(vendor["environment"]["GOWORK"], "off");
    assert_eq!(
        launch("work", "sync").unwrap()["args"],
        json!(["work", "sync"])
    );
    let get = launch("req:app:golang.org/x/text", "get").unwrap();
    assert_eq!(get["args"], json!(["get", "golang.org/x/text@latest"]));
    let tool = launch("tool:app:golang.org/x/tools/cmd/stringer", "run").unwrap();
    assert_eq!(
        tool["args"],
        json!(["tool", "golang.org/x/tools/cmd/stringer"])
    );
    // A program: Fleet's `go` row, from its module's folder.
    assert_eq!(
        launch("main:app:cmd/tool", "run").unwrap(),
        json!({"type": "go", "name": "tool", "buildParams": "./cmd/tool", "workingDir": "app"})
    );
    assert!(launch("main:app:cmd/none", "run").is_none());
    assert!(launch("mod:app", "debug").is_none());
    assert!(launch("mod:nowhere", "build").is_none());
    let tree = work.tree(&Value::Null);
    let node = find(&tree, "main:app:.").unwrap();
    assert_eq!(node.primary().map(|a| a.label.as_str()), Some("Run 'app'"));
    // A module alone, without a `go.work`.
    let lib = load(&root.join("lib")).unwrap();
    let tree = lib.tree(&Value::Null);
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].id, "mod:.");
    assert!(load(&root.join("app/internal")).is_err());
}

/// The joined tree (2026-12-22): what changes the module files or the
/// module cache reads the tree again when it ends (py-int's
/// `reads_again_after`); a build, a vet, a program's run do not.
#[test]
fn what_changes_the_modules_reads_them_again() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let work = load(root).unwrap();
    for (node, action) in [
        ("mod:app", "tidy"),
        ("mod:app", "download"),
        ("mod:lib", "vendor"),
        ("work", "sync"),
        ("work", "vendor"),
        ("req:app:golang.org/x/text", "get"),
    ] {
        assert!(work.reads_again_after(node, action), "{node} {action}");
    }
    for (node, action) in [
        ("mod:app", "build"),
        ("mod:app", "vet"),
        ("mod:app", "generate"),
        ("main:app:.", "run"),
        ("tool:app:golang.org/x/tools/cmd/stringer", "run"),
    ] {
        assert!(!work.reads_again_after(node, action), "{node} {action}");
    }
}

/// A workspace's part for a file is the module it is in (where a run of
/// everything for the active file starts, the Coverage tool's); a module
/// read on its own is one part.
#[test]
fn a_files_part_of_a_workspace_is_its_module() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let work = load(root).unwrap();
    assert_eq!(
        work.part_of(&root.join("app/cmd/x/main.go")),
        Some(root.join("app"))
    );
    assert_eq!(
        work.part_of(&root.join("lib/lib.go")),
        Some(root.join("lib"))
    );
    assert_eq!(work.part_of(&root.join("go.work")), None);
    assert_eq!(work.part_of(&root.join("elsewhere/a.go")), None);
    let alone = load(&root.join("app")).unwrap();
    assert_eq!(alone.part_of(&root.join("app/main.go")), None);
}

/// The clicks run by the real `go` (skipped without one on `PATH`), with
/// nothing fetched: `GOPROXY=off` and modules that require nothing outside
/// the workspace; every folder of Go's in a temporary one. The build, the
/// vet and the workspace's sync pass; the program runs from its row.
#[test]
fn the_real_go_runs_the_clicks() {
    if weep_toolchain::find_on("go", std::env::var_os("PATH").as_deref()).is_none() {
        eprintln!("skipped: no go on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    write(&root, "go.work", "go 1.21\n\nuse (\n\t./app\n\t./lib\n)\n");
    write(
        &root,
        "app/go.mod",
        "module example.com/weep/app\n\ngo 1.21\n\nrequire example.com/weep/lib v0.0.0\n\nreplace example.com/weep/lib => ../lib\n",
    );
    write(
        &root,
        "app/cmd/hello/main.go",
        "package main\n\nimport (\n\t\"fmt\"\n\n\t\"example.com/weep/lib\"\n)\n\nfunc main() { fmt.Println(lib.Hello()) }\n",
    );
    write(
        &root,
        "lib/go.mod",
        "module example.com/weep/lib\n\ngo 1.21\n",
    );
    write(
        &root,
        "lib/lib.go",
        "package lib\n\nfunc Hello() string { return \"hello from lib\" }\n",
    );
    let project = load(&root).unwrap();
    let scratch = dir.path().join("go");
    let run = |node: &str, action: &str| -> (bool, String) {
        let row = project.launch(&Value::Null, node, action).unwrap().row;
        let config: weep_run::RunConfig = serde_json::from_value(row).unwrap();
        let command = config.command_with_home(&root, None, None).unwrap();
        let out = std::process::Command::new(&command.program)
            .args(&command.args)
            .current_dir(&command.cwd)
            .envs(command.env.iter().map(|(k, v)| (k, v)))
            .env("HOME", &scratch)
            .env("GOPATH", scratch.join("path"))
            .env("GOCACHE", scratch.join("cache"))
            .env("GOMODCACHE", scratch.join("path/pkg/mod"))
            .env("GOENV", "off")
            .env("GOPROXY", "off")
            .env("GOFLAGS", "-modcacherw")
            .output()
            .unwrap();
        let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        (out.status.success(), text)
    };
    for (node, action) in [
        ("mod:app", "build"),
        ("mod:app", "vet"),
        ("mod:lib", "build"),
        ("work", "sync"),
    ] {
        let (ok, text) = run(node, action);
        assert!(ok, "{node} {action}: {text}");
    }
    let (ok, text) = run("main:app:cmd/hello", "run");
    assert!(ok, "{text}");
    assert_eq!(text.trim(), "hello from lib");
}
