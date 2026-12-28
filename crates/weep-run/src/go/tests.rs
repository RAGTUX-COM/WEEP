use super::*;
use std::path::Path;

fn row(value: Value) -> RunConfig {
    serde_json::from_value(value).unwrap()
}

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_go_row_is_go_run_with_its_build_and_run_params() {
    let root = Path::new("/w");
    let line = |value: Value| {
        let command = row(value).command_with_home(root, None, None).unwrap();
        (command.program, command.args)
    };
    // Empty: the folder's package.
    assert_eq!(
        line(json!({"type": "go", "name": "a"})),
        ("go".into(), vec!["run".to_string(), ".".into()])
    );
    // Flags only: the folder's package after them.
    assert_eq!(
        line(json!({"type": "go", "name": "a", "buildParams": "-race -tags=dev"})).1,
        ["run", "-race", "-tags=dev", "."]
    );
    // Flags, a target, the program's own words (quotes kept together).
    assert_eq!(
        line(json!({
            "type": "go", "name": "a",
            "buildParams": "-ldflags '-s -w' ./cmd/app",
            "runParams": "--port 8080 \"two words\"",
            "goExecPath": "$USER_HOME$/sdk/go1.25.0/bin/go",
        })),
        (
            "$USER_HOME$/sdk/go1.25.0/bin/go".into(),
            vec![
                "run".to_string(),
                "-ldflags".into(),
                "-s -w".into(),
                "./cmd/app".into(),
                "--port".into(),
                "8080".into(),
                "two words".into()
            ]
        )
    );
    // A file.
    assert_eq!(
        line(json!({"type": "go", "name": "a", "buildParams": "main.go"})).1,
        ["run", "main.go"]
    );
    // A flag's separate value is its value, not a target: `.` after it.
    assert_eq!(
        line(json!({"type": "go", "name": "a", "buildParams": "-tags dev"})).1,
        ["run", "-tags", "dev", "."]
    );
    assert_eq!(
        line(json!({"type": "go", "name": "a", "buildParams": "-tags dev ./cmd/app"})).1,
        ["run", "-tags", "dev", "./cmd/app"]
    );
}

#[test]
fn build_params_are_read_once_for_the_run_the_debugger_and_the_tests() {
    let words = |text: &str| crate::node::split_words(text);
    // Every build flag `go help build` says takes a value.
    for flag in BUILD_VALUE_FLAGS {
        let build = split_build(&words(&format!("-{flag} v ./p")));
        assert_eq!(build.targets, ["./p"], "-{flag}");
        assert_eq!(
            build.flags,
            [vec![format!("-{flag}"), "v".into()]],
            "-{flag}"
        );
    }
    // Written with `=`, a double dash, a boolean flag: no value taken.
    let build = split_build(&words("--tags=x -race -trimpath -buildvcs ./p extra"));
    assert_eq!(build.flags.len(), 4);
    assert_eq!(build.targets, ["./p", "extra"]);
    // `-exec` is `go run`'s own; after `--` everything is a target.
    let build = split_build(&words("-exec wrap -o out -- -odd.go"));
    assert_eq!(build.flag_words(&["o"]), ["-exec", "wrap"]);
    assert_eq!(build.targets, ["-odd.go"]);
    // The test binary's flags, which `go test` alone takes a value for.
    assert!(takes_value("-count", true) && !takes_value("-count", false));
    assert!(takes_value("-test.run", true) && !takes_value("-run=X", true));
    assert!(!takes_value("-v", true) && takes_value("-tags", false));
    assert_eq!(
        test_binary_args(&words("-v -count=1 -run X --short -custom")),
        [
            "-test.v",
            "-test.count=1",
            "-test.run",
            "X",
            "-test.short",
            "-custom"
        ]
    );
}

#[test]
fn a_go_run_fetches_no_toolchain_but_keeps_the_users_proxy() {
    let root = Path::new("/w");
    let command = row(json!({"type": "go", "name": "a", "workingDir": "svc"}))
        .command_with_home(root, None, None)
        .unwrap();
    assert_eq!(command.cwd, root.join("svc"));
    assert!(command
        .env
        .contains(&("GOTOOLCHAIN".to_string(), "local".to_string())));
    assert!(!command
        .env
        .iter()
        .any(|(k, _)| k == "GOPROXY" || k == "GOFLAGS"));
    // The row's own variables win.
    let own = row(json!({"type": "go", "name": "a", "environment": {"GOTOOLCHAIN": "go1.26.0"}}))
        .command_with_home(root, None, None)
        .unwrap();
    let set: Vec<&(String, String)> = own.env.iter().filter(|(k, _)| k == "GOTOOLCHAIN").collect();
    assert_eq!(set, [&("GOTOOLCHAIN".to_string(), "go1.26.0".to_string())]);
}

#[test]
fn a_files_head_says_its_package() {
    let h = |text: &str| head(text).map(|h| (h.package, h.ignored));
    assert_eq!(h("package main\n"), Some(("main".into(), false)));
    assert_eq!(
        h("// Copyright\n\n/* block\n package x */\n// Package app runs.\npackage app // here\n"),
        Some(("app".into(), false))
    );
    assert_eq!(
        h("//go:build ignore\n\npackage main\n"),
        Some(("main".into(), true))
    );
    assert_eq!(
        h("// +build ignore\n\npackage main\n"),
        Some(("main".into(), true))
    );
    assert_eq!(
        h("//go:build !ignore && linux\n\npackage main\n"),
        Some(("main".into(), false))
    );
    assert!(!h("//go:build linux\npackage main\n").unwrap().1);
    assert_eq!(h("import \"fmt\"\npackage main\n"), None);
    assert_eq!(h("packagemain\n"), None);
    assert_eq!(
        module_path("// c\nmodule example.com/weep/app // its path\n\ngo 1.26\n").as_deref(),
        Some("example.com/weep/app")
    );
    assert_eq!(module_path("modules x\n"), None);
}

/// A workspace of two modules: `app` (the module's own folder a main
/// package, `cmd/tool` another, `lib` a library with a generator kept out
/// by `//go:build ignore`, `testdata` skipped) and `svc` (its `cmd/app`
/// named as `app`'s, so both are named by their folders).
fn workspace(root: &Path) {
    write(root, "go.work", "go 1.26\n\nuse (\n\t./app\n\t./svc\n)\n");
    write(
        root,
        "app/go.mod",
        "module example.com/weep/app\n\ngo 1.26\n",
    );
    write(root, "app/main.go", "package main\n\nfunc main() {}\n");
    write(root, "app/main_test.go", "package main\n");
    write(
        root,
        "app/cmd/tool/tool.go",
        "// Tool.\npackage main\n\nfunc main() {}\n",
    );
    write(root, "app/lib/lib.go", "package lib\n");
    write(
        root,
        "app/lib/gen.go",
        "//go:build ignore\n\npackage main\n\nfunc main() {}\n",
    );
    write(root, "app/testdata/x/main.go", "package main\n");
    write(
        root,
        "svc/go.mod",
        "module example.com/weep/svc\n\ngo 1.26\n",
    );
    write(
        root,
        "svc/cmd/app/main.go",
        "package main\n\nfunc main() {}\n",
    );
    write(root, "svc/cmd/app/extra_test.go", "package main_test\n");
    write(root, "svc/internal/app/app.go", "package app\n");
}

const FILES: &[&str] = &[
    "go.work",
    "app/go.mod",
    "app/main.go",
    "app/main_test.go",
    "app/cmd/tool/tool.go",
    "app/lib/lib.go",
    "app/lib/gen.go",
    "app/testdata/x/main.go",
    "svc/go.mod",
    "svc/cmd/app/main.go",
    "svc/cmd/app/extra_test.go",
    "svc/internal/app/app.go",
];

#[test]
fn the_main_packages_of_a_workspace_of_two_modules() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    let found = main_packages(root, FILES);
    let seen: Vec<(String, String, String)> = found
        .iter()
        .map(|p| {
            (
                relative(&p.dir, root),
                relative(p.module.as_deref().unwrap(), root),
                p.name.clone(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("app".into(), "app".into(), "app".into()),
            ("app/cmd/tool".into(), "app".into(), "tool".into()),
            ("svc/cmd/app".into(), "svc".into(), "app".into()),
        ]
    );
    // Offered: each by its name, the two `app`s by their folders.
    let offered = offered_rows(root, FILES, &[]);
    let rows: Vec<Value> = offered
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .collect();
    assert_eq!(
        rows,
        [
            json!({"type": "go", "name": "app", "buildParams": ".", "workingDir": "app"}),
            json!({"type": "go", "name": "tool", "buildParams": "./cmd/tool", "workingDir": "app"}),
            json!({"type": "go", "name": "svc/cmd/app", "buildParams": "./cmd/app", "workingDir": "svc"}),
        ]
    );
    // A run.json row that builds one, however written, takes its place;
    // one that takes a name keeps it.
    let existing = [
        row(
            json!({"type": "go", "name": "mine", "workingDir": "app", "buildParams": "-race ./cmd/tool/"}),
        ),
        row(json!({"type": "command", "name": "app", "program": "make"})),
    ];
    let names: Vec<String> = offered_rows(root, FILES, &existing)
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(names, ["svc/cmd/app"]);
}

#[test]
fn a_run_icon_runs_its_package_from_its_module() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    workspace(root);
    assert_eq!(
        launch_of(&root.join("svc/cmd/app/main.go"), root),
        Some(json!({"type": "go", "name": "app", "buildParams": "./cmd/app", "workingDir": "svc"}))
    );
    assert_eq!(
        launch_of(&root.join("app/main.go"), root),
        Some(json!({"type": "go", "name": "app", "buildParams": ".", "workingDir": "app"}))
    );
    // A file in no module runs alone.
    write(
        root,
        "../loose/hello.go",
        "package main\n\nfunc main() {}\n",
    );
    let loose = root.parent().unwrap().join("loose");
    assert_eq!(
        launch_of(&loose.join("hello.go"), &loose),
        Some(json!({"type": "go", "name": "hello", "buildParams": "hello.go"}))
    );
    let _ = std::fs::remove_dir_all(&loose);
    assert_eq!(launch_of(&root.join("app/go.mod"), root), None);
}

/// The offered rows run by the real `go` (skipped without one on `PATH`):
/// each package's program says which it is, with nothing fetched
/// (`GOPROXY=off` here; the modules require nothing) and every folder of
/// Go's in a temporary one.
#[test]
fn the_real_go_runs_the_offered_rows() {
    if weep_toolchain::find_on("go", std::env::var_os("PATH").as_deref()).is_none() {
        eprintln!("skipped: no go on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    write(&root, "go.work", "go 1.21\n\nuse (\n\t./app\n\t./svc\n)\n");
    write(
        &root,
        "app/go.mod",
        "module example.com/weep/app\n\ngo 1.21\n",
    );
    write(
        &root,
        "app/main.go",
        "package main\n\nimport (\n\t\"fmt\"\n\t\"os\"\n)\n\nfunc main() { fmt.Println(\"app\", os.Args[1:]) }\n",
    );
    write(
        &root,
        "svc/go.mod",
        "module example.com/weep/svc\n\ngo 1.21\n",
    );
    write(
        &root,
        "svc/cmd/app/main.go",
        "package main\n\nimport \"fmt\"\n\nfunc main() { fmt.Println(\"svc\") }\n",
    );
    let files = [
        "go.work",
        "app/go.mod",
        "app/main.go",
        "svc/go.mod",
        "svc/cmd/app/main.go",
    ];
    let offered = offered_rows(&root, &files, &[]);
    assert_eq!(offered.len(), 2);
    let scratch = dir.path().join("go");
    let mut said = Vec::new();
    for (ix, mut config) in offered.into_iter().enumerate() {
        if ix == 0 {
            config
                .rest
                .insert("runParams".into(), json!("--one 'two three'"));
        }
        let command = config.command_with_home(&root, None, None).unwrap();
        let mut process = std::process::Command::new(&command.program);
        process
            .args(&command.args)
            .current_dir(&command.cwd)
            .envs(command.env.iter().map(|(k, v)| (k, v)))
            .env("HOME", &scratch)
            .env("GOPATH", scratch.join("path"))
            .env("GOCACHE", scratch.join("cache"))
            .env("GOMODCACHE", scratch.join("path/pkg/mod"))
            .env("GOENV", "off")
            .env("GOPROXY", "off")
            .env("GOFLAGS", "-modcacherw");
        let out = process.output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        said.push(String::from_utf8_lossy(&out.stdout).trim().to_string());
    }
    assert_eq!(said, ["app [--one two three]", "svc"]);
}

#[test]
fn the_generate_lines_of_a_file_are_go_generates_own() {
    let text = "package p\n\n//go:generate stringer -type=Pill  \r\n// go:generate no\n\t//go:generate indented\n//go:generatex no\n//go:generate\n//go:generate\ttouch \u{e9}.txt\nvar s = `\n//go:generate in a raw string\n`\n";
    let found = generate_lines(text);
    let commands: Vec<&str> = found.iter().map(|g| g.command.as_str()).collect();
    assert_eq!(
        commands,
        ["stringer -type=Pill", "touch \u{e9}.txt", "in a raw string"]
    );
    assert_eq!(found[0].line, "//go:generate stringer -type=Pill");
    let chars: Vec<char> = text.chars().collect();
    for g in &found {
        let word: String = chars[g.word.clone()].iter().collect();
        assert_eq!(word, "//go:generate");
    }
    let root = Path::new("/w");
    let row = generate_row(Path::new("/w/pills/pill.go"), root, &found[0]).unwrap();
    assert_eq!(row["type"], "command");
    assert_eq!(row["name"], "go generate: stringer -type=Pill");
    assert_eq!(row["program"], "go");
    assert_eq!(
        row["args"],
        json!([
            "generate",
            "-run",
            "^//go:generate stringer -type=Pill$",
            "pill.go"
        ])
    );
    assert_eq!(row["workingDir"], "pills");
    assert_eq!(row["environment"]["GOTOOLCHAIN"], "local");
    assert!(row["environment"].get("GOPROXY").is_none());
}

/// Against the real `go`: the icon's row runs its own line alone, a line
/// with `regexp`'s own characters too; nothing fetched.
#[cfg(unix)]
#[test]
fn the_real_go_generates_one_line() {
    if weep_toolchain::find_on("go", std::env::var_os("PATH").as_deref()).is_none() {
        eprintln!("skipped: no go on PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("w");
    let text = "package gen\n\n//go:generate touch one.txt\n//go:generate touch a+b(1).txt\n//go:generate touch three.txt\n";
    write(&root, "go.mod", "module example.com/weep/gen\n\ngo 1.21\n");
    write(&root, "gen/gen.go", text);
    let file = root.join("gen/gen.go");
    let lines = generate_lines(text);
    assert_eq!(lines.len(), 3);
    let scratch = dir.path().join("go");
    let made = |ix: usize| -> Vec<String> {
        let config = row(generate_row(&file, &root, &lines[ix]).unwrap());
        let command = config.command_with_home(&root, None, None).unwrap();
        assert_eq!(command.cwd, root.join("gen"));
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
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let mut names: Vec<String> = std::fs::read_dir(root.join("gen"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".txt"))
            .collect();
        names.sort();
        names
    };
    assert_eq!(made(0), ["one.txt"]);
    assert_eq!(made(1), ["a+b(1).txt", "one.txt"]);
}
