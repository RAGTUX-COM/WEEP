//! Fleet's `go-test` rows, the modules a folder's files make, and the
//! rows offered for them.

use super::*;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn row(value: Value) -> RunConfig {
    serde_json::from_value(value).unwrap()
}

#[test]
fn a_rows_fields_make_its_go_test_line() {
    let x = |s: &str| s.replace("$PROJECT_DIR$", "/w");
    let plain = row(json!({"type": "go-test", "name": "all"}));
    assert_eq!(
        test_line(&plain, &x),
        Line {
            program: "go".into(),
            args: vec!["test".into(), "./...".into()]
        }
    );
    let full = row(json!({
        "type": "go-test", "name": "some",
        "goExecPath": "$PROJECT_DIR$/sdk/bin/go",
        "buildParams": "-tags 'integration slow' ./geo ./panics",
        "testRunPattern": "^TestArea$/^wrong$",
        "testRunParams": "-count=1 -v"
    }));
    let line = test_line(&full, &x);
    assert_eq!(line.program, "/w/sdk/bin/go");
    assert_eq!(
        line.args,
        [
            "test",
            "-tags",
            "integration slow",
            "./geo",
            "./panics",
            "-run",
            "^TestArea$/^wrong$",
            "-count=1",
            "-v"
        ]
    );
    // As a command: in its workingDir, with no toolchain fetched, the
    // row's own variables over WEEP's.
    let mut own = row(json!({
        "type": "go-test", "name": "w", "workingDir": "mod",
        "environment": {"GOFLAGS": "-mod=vendor"}
    }));
    let root = Path::new("/w");
    let command = own.command(root, None).unwrap();
    assert_eq!(command.cwd, Path::new("/w/mod"));
    assert_eq!(command.program, "go");
    assert!(command
        .env
        .contains(&("GOTOOLCHAIN".into(), "local".into())));
    assert!(command
        .env
        .contains(&("GOFLAGS".into(), "-mod=vendor".into())));
    assert!(!command.env.iter().any(|(k, _)| k == "GOPROXY"));
    own.environment.insert("GOTOOLCHAIN".into(), "auto".into());
    let command = own.command(root, None).unwrap();
    assert_eq!(
        command
            .env
            .iter()
            .filter(|(k, _)| k == "GOTOOLCHAIN")
            .count(),
        1
    );
    assert!(is_row("go-test") && !is_row("go"));
}

#[test]
fn modules_come_from_go_mod_and_go_work() {
    assert_eq!(
        module_path("// c\nmodule \"example.com/a\" // x\n\ngo 1.22\n").as_deref(),
        Some("example.com/a")
    );
    assert_eq!(module_path("go 1.22\n"), None);
    assert_eq!(
        work_uses("go 1.22\n\nuse ./a\nuse (\n\t./b // b\n\t\"./c\"\n)\n"),
        ["./a", "./b", "./c"]
    );
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("a/go.mod"), "module example.com/a\n");
    write(&root.join("b/go.mod"), "module example.com/b\n");
    write(&root.join("a/x/y.go"), "package x\n");
    let a = module_of(&root.join("a/x")).unwrap();
    assert_eq!(
        (a.path.as_str(), a.dir.as_path()),
        ("example.com/a", root.join("a").as_path())
    );
    assert_eq!(modules_of(&root.join("a/x")).len(), 1);
    write(&root.join("go.work"), "go 1.22\n\nuse (\n\t./a\n\t./b\n)\n");
    let both = modules_of(&root.join("a/x"));
    assert_eq!(both.len(), 2);
    assert_eq!(
        package_dir(&both, "example.com/b/q"),
        Some(root.join("b/q"))
    );
    assert_eq!(package_dir(&both, "example.com/a"), Some(root.join("a")));
    assert_eq!(package_dir(&both, "fmt"), None);
    assert_eq!(package_dir(&both, "example.com/ab"), None);
    assert_eq!(reported_name("level one\ttwo"), "level_one_two");
    assert_eq!(package_arg(&root.join("a/x"), &root.join("a")), "./x");
    assert_eq!(package_arg(&root.join("a"), &root.join("a")), ".");
}

#[test]
fn a_row_is_offered_per_module_and_per_package_of_several() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("go.mod"), "module example.com/shapes\n");
    write(&root.join("tools/go.mod"), "module example.com/tools\n");
    write(&root.join("empty/go.mod"), "module example.com/empty\n");
    let entries = [
        "go.mod",
        "geo/area.go",
        "geo/area_test.go",
        "panics/p_test.go",
        "vendor/x/x_test.go",
        "geo/testdata/t_test.go",
        "tools/go.mod",
        "tools/gen_test.go",
        "empty/go.mod",
        "empty/e.go",
    ];
    let offered = offered_test_rows(root, &entries, &[]);
    let names: Vec<&str> = offered.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "All tests in example.com/shapes",
            "Tests in example.com/shapes/geo",
            "Tests in example.com/shapes/panics",
            "All tests in example.com/tools"
        ]
    );
    assert_eq!(offered[1].rest["buildParams"], "./geo");
    assert!(offered[0].working_dir.is_none());
    assert_eq!(offered[3].working_dir.as_deref(), Some("tools"));
    assert_eq!(offered[3].rest["buildParams"], "./...");
    // A row run.json has already, by name or by what it runs, is not
    // offered again.
    let existing = [
        row(json!({"type": "go-test", "name": "mine", "buildParams": "./geo"})),
        row(json!({"type": "command", "name": "All tests in example.com/tools", "program": "x"})),
    ];
    let offered = offered_test_rows(root, &entries, &existing);
    let names: Vec<&str> = offered.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "All tests in example.com/shapes",
            "Tests in example.com/shapes/panics"
        ]
    );
    // No test file: nothing.
    assert!(offered_test_rows(root, &["go.mod", "a.go"], &[]).is_empty());
}
