use super::*;
use weep_cargo::build::{discover, find, load_all};
use weep_run::RunConfig;

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const APP: &str = r#"
[project]
name = "calc"
version = "1.2.0"
dependencies = ["requests"]

[project.scripts]
calc = "calc.cli:main"
calc-old = "calc.cli:main [extra]"
calcmod = "calc"

[project.gui-scripts]
calc-gui = "calc.gui:App.run"

[project.optional-dependencies]
web = ["flask", "jinja2"]
cli = ["rich"]

[dependency-groups]
dev = ["pytest"]
docs = ["sphinx", "furo", "myst-parser"]

[build-system]
requires = ["hatchling"]
build-backend = "hatchling.build"
"#;

fn labels(nodes: &[Node]) -> Vec<(&str, &str)> {
    nodes
        .iter()
        .map(|n| (n.label.as_str(), n.note.as_str()))
        .collect()
}

#[test]
fn a_pyproject_is_a_project_of_the_common_tool() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "pyproject.toml", APP);
    write(
        root,
        "requirements-dev.txt",
        "# dev\n-r requirements.txt\npytest>=8\nruff # lint\n\n",
    );
    write(root, "requirements/docs.txt", "sphinx\n");
    write(root, "requirements/notes.md", "");
    let project = PyProject::read(root).unwrap();
    assert_eq!(project.root(), root);
    assert_eq!(project.manager(), &Manager::Pip);
    let tree = project.tree(&Value::Null);
    assert_eq!(tree.len(), 1);
    let top = &tree[0];
    assert_eq!(
        (top.label.as_str(), top.note.as_str(), top.icon),
        ("calc", "1.2.0", Some(Icon::Unit))
    );
    assert_eq!(top.file.as_deref(), Some(root.join(MANIFEST).as_path()));
    assert_eq!(
        labels(&top.children),
        [
            ("calc", "calc.cli:main"),
            ("calc-old", "calc.cli:main"),
            ("calcmod", "calc"),
            ("calc-gui", "calc.gui:App.run (GUI)"),
            ("Install", "pip install -e ."),
            ("requirements-dev.txt", "2 packages"),
            ("requirements/docs.txt", "1 package"),
            ("Optional dependencies", "0 of 2"),
            ("Dependency groups", "0 of 2"),
        ]
    );
    let script = find(&tree, "script:.\tcalc").unwrap();
    assert_eq!(script.icon, Some(Icon::Program));
    assert_eq!(
        script.primary().map(|a| a.label.as_str()),
        Some("Run 'calc'")
    );
    assert_eq!(
        script.action(ActionKind::Debug).map(|a| a.label.as_str()),
        Some("Debug 'calc'")
    );
    // The install runs only as a click's Run: no debug.
    let install = find(&tree, "install:.").unwrap();
    assert!(install.action(ActionKind::Debug).is_none());
    assert!(install.tip.as_deref().unwrap().contains("network"));
    let extras = find(&tree, "extras:.").unwrap();
    assert_eq!(
        labels(&extras.children),
        [("web", "2 packages"), ("cli", "1 package")]
    );
    assert!(extras.children.iter().all(|n| n.check
        == Some(Check {
            on: false,
            can_toggle: true
        })));
    // No uv: no group is synced by default.
    let groups = find(&tree, "groups:.").unwrap();
    assert!(groups.children.iter().all(|n| !n.check.unwrap().on));
    assert!(project.notes(&Value::Null).is_empty());
    assert!(project.settings(&Value::Null).is_empty());
}

#[test]
fn check_boxes_and_presets_make_the_install_line() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "pyproject.toml", APP);
    let project = PyProject::read(root).unwrap();
    let mut choices = Value::Null;
    project.toggle(&mut choices, "extra:.\tcli").unwrap();
    project.toggle(&mut choices, "extra:.\tweb").unwrap();
    project.toggle(&mut choices, "group:.\tdocs").unwrap();
    // In the file's order whatever the clicks' order.
    let chosen = project.chosen(&choices, ".");
    assert_eq!(chosen.extras, ["web", "cli"]);
    assert_eq!(chosen.groups, ["docs"]);
    let tree = project.tree(&choices);
    assert!(find(&tree, "extra:.\tweb").unwrap().check.unwrap().on);
    assert_eq!(find(&tree, "extras:.").unwrap().note, "2 of 2");
    let line = project.install_line(&choices, ".").unwrap();
    assert_eq!(line.display(), "pip install -e .[web,cli] --group docs");
    let launch = project.launch(&choices, "install:.", "run").unwrap();
    assert!(!launch.debug);
    assert_eq!(launch.row["type"], "python");
    assert_eq!(launch.row["module"], "pip");
    let config: RunConfig = serde_json::from_value(launch.row).unwrap();
    let command = config.command(root, None).unwrap();
    assert_eq!(command.program, "python");
    assert_eq!(
        command.args,
        [
            "-m",
            "pip",
            "install",
            "-e",
            ".[web,cli]",
            "--group",
            "docs"
        ]
    );
    assert_eq!(command.cwd, root);
    // A second click takes it away; a node without a box refuses.
    project.toggle(&mut choices, "extra:.\tweb").unwrap();
    assert_eq!(project.chosen(&choices, ".").extras, ["cli"]);
    assert!(project.toggle(&mut choices, "script:.\tcalc").is_err());
    assert!(project.toggle(&mut choices, "extra:.\tnone").is_err());
    // Presets.
    let presets = project.presets();
    let ids: Vec<&str> = presets.iter().map(|p| &*p.id).collect();
    assert_eq!(ids, ["all", "default"]);
    project.preset(&mut choices, "all");
    assert_eq!(
        project.chosen(&choices, "."),
        Chosen {
            extras: vec!["web".into(), "cli".into()],
            groups: vec!["dev".into(), "docs".into()],
        }
    );
    project.preset(&mut choices, "default");
    assert_eq!(project.chosen(&choices, "."), Chosen::default());
    // What the file no longer has goes; another build tool's value is
    // not taken.
    let mut old = json!({"pyproject": {".": {"extras": ["gone", "cli"], "groups": []}, "x": {}}});
    project.retain(&mut old);
    assert_eq!(
        old,
        json!({"pyproject": {".": {"extras": ["cli"], "groups": []}}})
    );
    let cargo = json!({"calc": ["feature"]});
    assert_eq!(project.choices(&|_| None, Some(&cargo)), Value::Null);
    assert_eq!(
        project.choices(&|_| None, Some(&old))["pyproject"]["."]["extras"],
        json!(["cli"])
    );
}

#[test]
fn a_uv_project_syncs_with_uvs_default_groups() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "pyproject.toml", APP);
    write(root, "uv.lock", "version = 1\n");
    let project = PyProject::read(root).unwrap();
    assert_eq!(project.manager(), &Manager::Uv("uv.lock"));
    assert_eq!(
        project.notes(&Value::Null),
        ["Installs run through uv (uv.lock)"]
    );
    // uv syncs `dev` unless told otherwise: its box is on.
    let tree = project.tree(&Value::Null);
    assert!(find(&tree, "group:.\tdev").unwrap().check.unwrap().on);
    assert!(!find(&tree, "group:.\tdocs").unwrap().check.unwrap().on);
    assert_eq!(
        project.install_line(&Value::Null, ".").unwrap().display(),
        "uv sync"
    );
    let mut choices = Value::Null;
    project.toggle(&mut choices, "extra:.\tweb").unwrap();
    assert_eq!(
        project.install_line(&choices, ".").unwrap().display(),
        "uv sync --extra web"
    );
    project.toggle(&mut choices, "group:.\tdev").unwrap();
    project.toggle(&mut choices, "group:.\tdocs").unwrap();
    assert_eq!(
        project.install_line(&choices, ".").unwrap().display(),
        "uv sync --extra web --no-default-groups --group docs"
    );
    let launch = project.launch(&choices, "install:.", "run").unwrap();
    assert_eq!(launch.row["type"], "command");
    assert_eq!(launch.row["program"], "uv");
    assert_eq!(launch.row["args"][0], "sync");

    // `[tool.uv]` alone says uv too, with its own default groups.
    let other = tempfile::tempdir().unwrap();
    write(
        other.path(),
        "pyproject.toml",
        "[project]\nname = \"a\"\n[dependency-groups]\ndev = []\nlint = [\"ruff\"]\n\
         [tool.uv]\ndefault-groups = [\"lint\"]\n",
    );
    let project = PyProject::read(other.path()).unwrap();
    assert_eq!(project.manager(), &Manager::Uv("[tool.uv]"));
    assert_eq!(project.package().default_groups, ["lint"]);
}

#[test]
fn a_script_runs_the_environments_console_script() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write(&root, "pyproject.toml", APP);
    write(&root, "src/calc/__init__.py", "");
    let project = PyProject::read(&root).unwrap();
    // Not installed: the entry point called through `python -c`, in the
    // package's folder, a `src` layout found; it runs but is not debugged.
    let launch = project
        .launch(&Value::Null, "script:.\tcalc", "run")
        .unwrap();
    assert!(!launch.debug);
    assert_eq!(launch.row["type"], "command");
    assert_eq!(launch.row["program"], "python");
    assert_eq!(
        launch.row["args"][1],
        "import sys; from calc.cli import main; sys.exit(main())"
    );
    let path = launch.row["environment"]["PYTHONPATH"].as_str().unwrap();
    assert!(
        path.starts_with(&*root.join("src").to_string_lossy()),
        "{path}"
    );
    assert_eq!(
        call_entry("calc.gui:App.run"),
        "import sys; from calc.gui import App; sys.exit(App.run())"
    );
    // A module alone is `python -m`, debugged.
    let module = project
        .launch(&Value::Null, "script:.\tcalcmod", "debug")
        .unwrap();
    assert!(module.debug);
    assert_eq!(
        (module.row["type"].as_str(), module.row["module"].as_str()),
        (Some("python"), Some("calc"))
    );

    // Installed into the chosen environment: its console script, run and
    // debugged as a `python` row by the environment's interpreter.
    let script = root.join(".venv/bin/calc");
    write(&root, ".venv/bin/calc", "#!/usr/bin/env python\n");
    let toolchain = weep_toolchain::Toolchain {
        kind: weep_toolchain::python::KIND.id,
        key: ".venv".into(),
        tools: vec![
            ("calc".into(), script.clone()),
            ("pip".into(), root.join(".venv/bin/pip")),
        ],
        ..Default::default()
    };
    weep_toolchain::activate(&root, weep_toolchain::python::KIND.id, Some(toolchain));
    for action in ["run", "debug"] {
        let launch = project
            .launch(&Value::Null, "script:.\tcalc", action)
            .unwrap();
        assert!(launch.debug);
        assert_eq!(launch.row["type"], "python");
        assert_eq!(launch.row["name"], "calc");
        assert_eq!(launch.row["file"], script.to_string_lossy().as_ref());
        assert_eq!(launch.row["workingDir"], root.to_string_lossy().as_ref());
    }
    // A requirements file with the environment's pip: pip's.
    assert!(matches!(
        requirements_line(&root, REQUIREMENTS),
        InstallLine::Pip { .. }
    ));
    weep_toolchain::deactivate(&root);
    assert!(project
        .launch(&Value::Null, "script:.\tcalc", "build")
        .is_none());
    assert!(project
        .launch(&Value::Null, "script:.\tnone", "run")
        .is_none());
    assert!(project.launch(&Value::Null, "package:.", "run").is_none());
}

#[test]
fn a_folder_of_requirements_alone_is_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("scripts");
    write(&root, "requirements.txt", "requests==2.32\n# c\nnumpy\n");
    write(&root, "requirements_test.txt", "pytest\n");
    let project = PyProject::read(&root).unwrap();
    let tree = project.tree(&Value::Null);
    assert_eq!(
        (tree[0].label.as_str(), tree[0].file.as_deref()),
        ("scripts", Some(root.join(REQUIREMENTS).as_path()))
    );
    // Nothing to install as a project: its files' installs only.
    assert_eq!(
        labels(&tree[0].children),
        [
            ("requirements.txt", "2 packages"),
            ("requirements_test.txt", "1 package")
        ]
    );
    assert!(project.presets().is_empty());
    let launch = project
        .launch(&Value::Null, "requirements:.\trequirements_test.txt", "run")
        .unwrap();
    assert!(!launch.debug);
    let config: RunConfig = serde_json::from_value(launch.row).unwrap();
    let command = config.command(&root, None).unwrap();
    // pip, or uv's where the environment has none and uv is there.
    assert!(
        command.args.ends_with(&[
            "install".into(),
            "-r".into(),
            "requirements_test.txt".into()
        ]),
        "{:?}",
        command.args
    );
    assert_eq!(command.cwd, root);
    assert!(project
        .launch(&Value::Null, "requirements:.\tother.txt", "run")
        .is_none());
    // No manifest at all, and a file TOML refuses, are errors with the path.
    let empty = tempfile::tempdir().unwrap();
    assert!(load(empty.path())
        .unwrap_err()
        .contains("no pyproject.toml"));
    write(empty.path(), "pyproject.toml", "[project\nname = 1\n");
    let error = load(empty.path()).unwrap_err();
    assert!(
        error.contains("pyproject.toml") && error.contains("line 1"),
        "{error}"
    );
}

#[test]
fn a_pyproject_of_tool_settings_alone_installs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "pyproject.toml",
        "[tool.ruff]\nline-length = 100\n",
    );
    let project = PyProject::read(dir.path()).unwrap();
    let tree = project.tree(&Value::Null);
    assert!(tree[0].children.is_empty());
    assert!(project.launch(&Value::Null, "install:.", "run").is_none());
    // Its name is its folder's.
    assert_eq!(tree[0].label, Package::folder_name(dir.path()));
}

#[test]
fn a_uv_workspace_nests_its_members_and_several_projects_are_read() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(
        root,
        "pyproject.toml",
        "[project]\nname = \"mono\"\nversion = \"0.1.0\"\n\
         [tool.uv.workspace]\nmembers = [\"packages/*\"]\nexclude = [\"packages/old\"]\n",
    );
    write(
        root,
        "packages/core/pyproject.toml",
        "[project]\nname = \"core\"\n[project.scripts]\ncore = \"core:main\"\n\
         [project.optional-dependencies]\nfast = [\"orjson\"]\n",
    );
    write(
        root,
        "packages/old/pyproject.toml",
        "[project]\nname = \"old\"\n",
    );
    write(root, "packages/notes/README.md", "");
    write(root, "tools/gen/requirements.txt", "jinja2\n");
    write(
        root,
        ".venv/lib/python3.13/site-packages/x/pyproject.toml",
        "",
    );
    let project = PyProject::read(root).unwrap();
    assert_eq!(project.members().len(), 1);
    let tree = project.tree(&Value::Null);
    let core = find(&tree, "package:packages/core").unwrap();
    assert_eq!(core.tip.as_deref(), Some("packages/core"));
    assert_eq!(
        project
            .install_line(&Value::Null, "packages/core")
            .unwrap()
            .display(),
        "uv sync --package core"
    );
    let mut choices = Value::Null;
    project
        .toggle(&mut choices, "extra:packages/core\tfast")
        .unwrap();
    assert_eq!(
        project
            .install_line(&choices, "packages/core")
            .unwrap()
            .display(),
        "uv sync --package core --extra fast"
    );
    let launch = project
        .launch(&Value::Null, "script:packages/core\tcore", "run")
        .unwrap();
    assert_eq!(launch.row["name"], "core: core");
    assert!(project.covers(&root.join("packages/core/pyproject.toml")));
    assert!(!project.covers(&root.join("packages/old/pyproject.toml")));
    assert!(!project.covers(&root.join("tools/gen/requirements.txt")));
    assert!(project.covers(&root.join(".venv/lib/python3.13/site-packages/x/pyproject.toml")));

    let files = [
        "packages/core/pyproject.toml",
        "requirements.txt",
        "pyproject.toml",
        "tools/gen/requirements.txt",
        "packages/old/pyproject.toml",
        ".venv/lib/python3.13/site-packages/x/pyproject.toml",
    ];
    let manifests: Vec<PathBuf> = discover(files, &[MANIFEST, REQUIREMENTS])
        .iter()
        .map(|m| root.join(m))
        .collect();
    let (read, left) = load_all(&manifests, 8, &load);
    assert_eq!(left, 0);
    let roots: Vec<String> = read
        .iter()
        .map(|(_, l)| {
            let p = l.as_ref().unwrap();
            p.root().strip_prefix(root).unwrap().display().to_string()
        })
        .collect();
    assert_eq!(roots, ["", "packages/old", "tools/gen"]);
}

#[test]
fn member_patterns_and_counts() {
    assert_eq!(
        count_requirements("a\n  # x\n-e .\n--index-url x\nb # c\n"),
        2
    );
    assert!(segment_matches("pa?k*", "packages"));
    assert!(path_matches(&["**", "old"], &["a", "b", "old"]));
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for d in ["libs/a", "libs/b", "deep/x/y", ".hidden/z"] {
        write(root, &format!("{d}/pyproject.toml"), "");
    }
    let rel = |members: &[&str], exclude: &[&str]| -> Vec<String> {
        let v = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        member_dirs(root, &v(members), &v(exclude))
            .iter()
            .map(|d| rel_of(root, d))
            .collect()
    };
    assert_eq!(rel(&["libs/*"], &[]), ["libs/a", "libs/b"]);
    assert_eq!(rel(&["**"], &["libs/b"]), ["deep/x/y", "libs/a"]);
    assert!(rel(&["nothing/*"], &[]).is_empty());
}

/// The fallback's `python -c` really calls the entry point of a `src`
/// layout's package and exits with what it returns (a real Python, else
/// skipped).
#[test]
fn the_entry_point_is_called_by_a_real_python() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write(
        &root,
        "pyproject.toml",
        "[project]\nname = \"hi\"\n[project.scripts]\nhi = \"hi.cli:main\"\n",
    );
    write(&root, "src/hi/__init__.py", "");
    write(
        &root,
        "src/hi/cli.py",
        "import sys\n\ndef main():\n    print('hello', sys.argv[0])\n    return 3\n",
    );
    let project = PyProject::read(&root).unwrap();
    let launch = project.launch(&Value::Null, "script:.\thi", "run").unwrap();
    let config: RunConfig = serde_json::from_value(launch.row).unwrap();
    let command = config.command(&root, None).unwrap();
    let mut process = weep_toolchain::command(&command.program, &command.args, &command.cwd);
    process
        .current_dir(&command.cwd)
        .envs(command.env.iter().map(|(k, v)| (k, v)));
    let Ok(output) = process.output() else {
        eprintln!("skipped: no python on PATH");
        return;
    };
    assert_eq!(output.status.code(), Some(3), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).starts_with("hello"));
}
