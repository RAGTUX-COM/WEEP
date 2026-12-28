//! The reader on the real tools' output (`tests/checkers/`, captured on
//! 2026-12-27 from TypeScript 6.0.3 (7.1.2 printed the same; the coloured
//! form is 7.1.2's), vue-tsc 3.4.5, svelte-check 4.8.2 and @astrojs/check 0.9.12, the
//! scratch folder's path written `/w`), and on the tools themselves where
//! `WEEP_TEST_NODE_MODULES` names a `node_modules` holding them (each
//! skipped without its own, or without `node`).

use super::*;
use weep_run::web_check::Checker;

/// Reads `text`, as `path:line:column code level first line [+n]` rows, `n`
/// the message's further lines.
fn read(text: &str, cwd: &Path) -> Vec<String> {
    let mut reader = Reader::new(cwd);
    let mut found: Vec<Diagnostic> = text.lines().flat_map(|l| reader.feed(l)).collect();
    found.extend(reader.finish());
    found.iter().map(|d| row(d, cwd)).collect()
}

fn row(d: &Diagnostic, cwd: &Path) -> String {
    let s = d.primary_span().unwrap();
    let path = Path::new(&s.file_name);
    let path = path.strip_prefix(cwd).unwrap_or(path);
    let path = path.display().to_string().replace('\\', "/");
    let level = match d.level {
        Level::Error => "error",
        Level::Warning => "warning",
        _ => "other",
    };
    let mut lines = d.message.lines();
    let first = lines.next().unwrap_or_default();
    let more = match lines.count() {
        0 => String::new(),
        n => format!(" +{n}"),
    };
    let code = d.code.as_deref().unwrap_or_default();
    format!(
        "{path}:{}:{} {code} {level} {first}{more}",
        s.line_start, s.column_start
    )
}

const FUNCTION: &str = "Type '(a: { o: { p: number; }; }) => void' is not assignable to type \
                        '(a: { o: { p: string; }; }) => void'. +4";

#[test]
fn typescripts_lines_are_findings() {
    let cwd = Path::new("/w/app");
    let tsc = include_str!("../../tests/checkers/tsc.txt");
    let expected = [
        "src/a (1).ts:1:14 ts::2322 error Type 'number' is not assignable to type 'string'."
            .to_string(),
        format!("src/a.ts:1:7 ts::2322 error {FUNCTION}"),
    ];
    assert_eq!(read(tsc, cwd), expected);
    // The coloured form says the same; what it quotes of the source is no
    // part of a message.
    let pretty = include_str!("../../tests/checkers/tsc-pretty.txt");
    assert_eq!(read(pretty, cwd), expected);
    assert_eq!(read(&tsc.replace('\n', "\r\n"), cwd), expected);
    // No file, no finding.
    let none = include_str!("../../tests/checkers/tsc-none.txt");
    assert!(read(none, cwd).is_empty());
    // Outside the folder it runs in; a program's own output.
    assert_eq!(
        read(
            "../lib/src/b.ts(3,5): error TS2304: Cannot find name 'q'.",
            cwd
        ),
        ["/w/lib/src/b.ts:3:5 ts::2304 error Cannot find name 'q'."]
    );
    for other in [
        "",
        "  indented",
        "f(1,2): error in the program",
        "at x (/w/a.js:3:4) - error TS",
        "(1,2): error TS1: x",
        "Found 2 errors in src/a.ts:1",
        "a.ts(99999999999999999999999,1): error TS1: x",
    ] {
        assert!(read(other, cwd).is_empty(), "{other}");
    }
}

/// The path forms the tools give on Windows: `/` from TypeScript, another
/// drive's file whole, `\` from svelte-check.
#[test]
fn windows_paths_are_read() {
    let mut reader = Reader::new(Path::new(r"C:\w"));
    let mut file = |line: &str| {
        let mut found = reader.feed(line);
        found.extend(reader.finish());
        assert_eq!(found.len(), 1, "{line}");
        found[0].spans[0].file_name.clone()
    };
    let lines = [
        r"D:/lib/a.ts(1,2): error TS1: x",
        r"D:\lib\a.ts:1:2 - error ts(1): x",
        r#"1 {"type":"ERROR","filename":"src\\a.svelte","start":{"line":0,"character":1},"message":"x"}"#,
        r#"1 ERROR "src\\a.svelte" 1:2 "x""#,
        "src/a.ts(1,2): error TS1: x",
    ];
    let files = lines.map(&mut file);
    if cfg!(windows) {
        let own = [r"C:\w\src\a.svelte", r"C:\w\src\a.ts"];
        assert_eq!(
            files,
            [r"D:\lib\a.ts", r"D:\lib\a.ts", own[0], own[0], own[1]]
        );
    } else {
        assert!(files[0].ends_with("D:/lib/a.ts") && files[1].ends_with(r"D:\lib\a.ts"));
        assert!(files[2].ends_with(r"src\a.svelte") && files[3] == files[2]);
    }
}

#[test]
fn vues_lines_are_typescripts() {
    let text = include_str!("../../tests/checkers/vue-tsc.txt");
    assert_eq!(
        read(text, Path::new("/w/vue")),
        [
            "src/App.vue:4:1 ts::2322 error Type 'string' is not assignable to type 'number'.",
            &format!("src/App.vue:5:7 ts::2322 error {FUNCTION}"),
            "src/App.vue:9:11 ts::2339 error Property 'nope' does not exist on type 'number'.",
            "src/a.ts:1:14 ts::2322 error Type 'number' is not assignable to type 'string'.",
        ]
    );
}

#[test]
fn sveltes_two_forms_say_the_same() {
    let cwd = Path::new("/w/svelte");
    let verbose = read(
        include_str!("../../tests/checkers/svelte-machine-verbose.txt"),
        cwd,
    );
    assert_eq!(verbose.len(), 8, "{verbose:#?}");
    assert_eq!(
        verbose[0],
        "src/App.svelte:7:1 svelte::a11y_missing_attribute warning `<img>` element should have \
         an alt attribute +1"
    );
    assert_eq!(
        verbose[4..],
        [
            "src/App.svelte:3:7 ts::2322 error Type 'string' is not assignable to type 'number'.",
            &format!("src/App.svelte:4:9 ts::2322 error {FUNCTION}"),
            "src/App.svelte:8:15 ts::2304 error Cannot find name 'nope'.",
            "src/a (1).ts:1:14 ts::2322 error Type 'number' is not assignable to type 'string'.",
        ]
    );
    // The older form has no codes.
    let machine = read(include_str!("../../tests/checkers/svelte-machine.txt"), cwd);
    let bare = |rows: &[String]| -> Vec<String> {
        rows.iter()
            .map(|r| {
                let (place, rest) = r.split_once(" svelte::").or(r.split_once(" ts::")).unwrap();
                let level = [" error ", " warning "].iter().find_map(|l| rest.find(l));
                format!("{place}{}", &rest[level.unwrap()..])
            })
            .collect()
    };
    assert_eq!(bare(&machine), bare(&verbose));
    for other in [
        "1798359705304 START \"/w/svelte\"",
        "1 COMPLETED 81 FILES 4 ERRORS 4 WARNINGS 2 FILES_WITH_PROBLEMS",
        "1 FAILURE \"Connection closed\"",
        "1 ERROR \"cut",
        "1 ERROR \"a.svelte\" 3",
        "1 {\"type\":\"ERROR\"}",
        "ERROR \"a\" 1:1 \"b\"",
    ] {
        assert!(read(other, cwd).is_empty(), "{other}");
    }
}

#[test]
fn astros_coloured_lines_are_findings() {
    let text = include_str!("../../tests/checkers/astro-check.txt");
    assert_eq!(
        read(text, Path::new("/w/astro")),
        [
            "src/a.ts:1:14 ts::2322 error Type 'number' is not assignable to type 'string'.",
            &format!("src/components/Card.astro:5:7 ts::2322 error {FUNCTION}"),
            "src/components/Card.astro:4:7 ts::2322 error Type 'string' is not assignable to \
             type 'number'.",
            "src/pages/index.astro:4:7 ts::2322 error Type '{ nope: number; }' is not assignable \
             to type 'IntrinsicAttributes & Props'. +1",
        ]
    );
}

#[test]
fn a_checker_named_by_a_command_row_is_read() {
    for program in [
        "tsc",
        "node_modules/.bin/vue-tsc",
        r"C:\w\node_modules\.bin\tsc.cmd",
    ] {
        assert!(reads(program), "{program}");
    }
    assert!(!reads("node") && !reads("tsserver"));
}

// ---- the real tools ----------------------------------------------------------------

/// A scratch package at `<dir>/w` whose `node_modules` is the one
/// `WEEP_TEST_NODE_MODULES` names, or `None` with why.
fn scratch(checker: Checker) -> Option<(tempfile::TempDir, PathBuf)> {
    let skip = |why: &str| {
        eprintln!("skipped: {} against the real tool: {why}", checker.name());
        None
    };
    let node = std::process::Command::new("node").arg("--version").output();
    if !node.is_ok_and(|o| o.status.success()) {
        return skip("no node on PATH");
    }
    let Some(modules) = std::env::var_os("WEEP_TEST_NODE_MODULES").map(PathBuf::from) else {
        return skip("WEEP_TEST_NODE_MODULES names no node_modules");
    };
    if !modules.join(checker.package()).is_dir() || !modules.join("typescript").is_dir() {
        return skip("its package is not in WEEP_TEST_NODE_MODULES");
    }
    let dir = tempfile::tempdir().unwrap();
    let root = weep_toolchain::drive_path(dir.path().canonicalize().unwrap()).join("w");
    std::fs::create_dir_all(&root).unwrap();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&modules, root.join("node_modules"));
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_dir(&modules, root.join("node_modules"));
    if linked.is_err() {
        return skip("node_modules was not linked");
    }
    let listed = serde_json::json!({
        "name": "w", "private": true,
        "devDependencies": {checker.package(): "*", "typescript": "*"},
    });
    write(&root, "package.json", &listed.to_string());
    Some((dir, root))
}

fn write(root: &Path, file: &str, text: &str) {
    let path = root.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn files(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                stack.push(path);
            } else {
                out.push(path);
            }
        }
    }
    out.sort();
    out
}

/// Runs the check the tool offers for `root`, through the project and its
/// row: the findings, the output and the exit code. Leaves no file behind.
fn check(root: &Path) -> (Vec<String>, String, Option<i32>) {
    let before = files(root);
    let project = crate::project::NpmProject::read(root).unwrap();
    let launch = weep_cargo::build::Project::launch(&project, &Value::Null, "package:.", "check")
        .expect("a check is offered");
    let row: weep_run::RunConfig = serde_json::from_value(launch.row).unwrap();
    let command = row.command(root, None).unwrap();
    // The program runs with the environment the test was given; the state
    // file goes to the scratch cache of whoever runs these.
    let output = std::process::Command::new(&command.program)
        .args(&command.args)
        .current_dir(&command.cwd)
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(files(root), before, "{}\n{text}", command.display);
    let mut found = read(&text, &command.cwd);
    found.sort();
    (found, text, output.status.code())
}

const OPTIONS: &str = r#""strict": true, "module": "esnext", "moduleResolution": "bundler", "target": "es2022", "types": [], "skipLibCheck": true"#;
const BAD: &str = "export const bad: string = 3;\n";
const BAD_ROW: &str = "ts::2322 error Type 'number' is not assignable to type 'string'.";

#[test]
fn tsc_checks_every_referenced_project() {
    let Some((_dir, root)) = scratch(Checker::Tsc) else {
        return;
    };
    // Vite's form: a file that only references, projects of their own
    // state files.
    let refs = r#"{"files": [], "references": [{"path": "./tsconfig.app.json"}, {"path": "./tsconfig.node.json"}]}"#;
    write(&root, "tsconfig.json", refs);
    for (name, include) in [("app", "src"), ("node", "vite.config.ts")] {
        let text = format!(
            r#"{{"compilerOptions": {{{OPTIONS}, "noEmit": true, "incremental": true, "tsBuildInfoFile": "./{name}.tsbuildinfo"}}, "include": ["{include}"]}}"#
        );
        write(&root, &format!("tsconfig.{name}.json"), &text);
    }
    write(&root, "src/a.ts", BAD);
    write(&root, "vite.config.ts", BAD);
    let (found, text, code) = check(&root);
    assert_eq!(
        found,
        [
            format!("src/a.ts:1:14 {BAD_ROW}"),
            format!("vite.config.ts:1:14 {BAD_ROW}")
        ],
        "{text}"
    );
    assert!(code.is_some_and(|c| c != 0));
    assert!(
        text.starts_with("> tsc --noEmit -p tsconfig.app.json"),
        "{text}"
    );
    // The state kept outside does not keep an old finding.
    write(&root, "src/a.ts", "export const bad: string = \"\";\n");
    let (found, text, code) = check(&root);
    assert_eq!(found, [format!("vite.config.ts:1:14 {BAD_ROW}")], "{text}");
    // The first project passes now; the run still failed.
    assert!(code.is_some_and(|c| c != 0));
    write(&root, "vite.config.ts", "export {};\n");
    let (found, text, code) = check(&root);
    assert!(found.is_empty() && code == Some(0), "{text}");
}

/// Projects whose own options write or clash with a check's.
#[test]
fn tsc_writes_nothing_whatever_the_project_says() {
    let Some((_dir, root)) = scratch(Checker::Tsc) else {
        return;
    };
    write(&root, "src/a.ts", BAD);
    for more in [
        r#""composite": true"#,
        r#""incremental": true"#,
        r#""composite": true, "emitDeclarationOnly": true, "declarationMap": true"#,
        r#""declaration": true, "emitDeclarationOnly": true"#,
        r#""incremental": false, "pretty": true"#,
    ] {
        let text = format!(
            r#"{{"compilerOptions": {{{OPTIONS}, "rootDir": "src", "outDir": "dist", {more}}}, "include": ["src"]}}"#
        );
        write(&root, "tsconfig.json", &text);
        let (found, text, _) = check(&root);
        assert_eq!(
            found,
            [format!("src/a.ts:1:14 {BAD_ROW}")],
            "{more}\n{text}"
        );
    }
}

#[test]
fn vue_tsc_checks_components() {
    let Some((_dir, root)) = scratch(Checker::VueTsc) else {
        return;
    };
    write(
        &root,
        "package.json",
        r#"{"dependencies": {"vue": "3"}, "devDependencies": {"vue-tsc": "3", "typescript": "6"}}"#,
    );
    let text = format!(r#"{{"compilerOptions": {{{OPTIONS}}}, "include": ["src"]}}"#);
    write(&root, "tsconfig.json", &text);
    write(&root, "src/a.ts", BAD);
    write(
        &root,
        "src/App.vue",
        "<script setup lang=\"ts\">\nconst n: number = 1;\n</script>\n\n<template>\n  <p>{{ n.nope }}</p>\n</template>\n",
    );
    let (found, text, code) = check(&root);
    assert_eq!(
        found,
        [
            "src/App.vue:6:11 ts::2339 error Property 'nope' does not exist on type 'number'."
                .to_string(),
            format!("src/a.ts:1:14 {BAD_ROW}"),
        ],
        "{text}"
    );
    assert!(code.is_some_and(|c| c != 0));
}

#[test]
fn svelte_check_checks_components() {
    let Some((_dir, root)) = scratch(Checker::SvelteCheck) else {
        return;
    };
    write(
        &root,
        "package.json",
        r#"{"devDependencies": {"svelte": "5", "svelte-check": "4"}}"#,
    );
    let text = format!(r#"{{"compilerOptions": {{{OPTIONS}}}, "include": ["src"]}}"#);
    write(&root, "tsconfig.json", &text);
    write(&root, "src/a.ts", BAD);
    write(
        &root,
        "src/App.svelte",
        "<script lang=\"ts\">\n  let n: number = \"x\";\n</script>\n\n<p>{n}</p>\n<img src=\"a.png\">\n",
    );
    let (found, text, _) = check(&root);
    assert_eq!(found.len(), 3, "{text}");
    assert!(found[0].starts_with("src/App.svelte:2:7 ts::2322 error"));
    assert!(found[1].starts_with("src/App.svelte:6:1 svelte::a11y_missing_attribute warning"));
    assert_eq!(found[2], format!("src/a.ts:1:14 {BAD_ROW}"));
}

#[test]
fn astro_check_checks_components() {
    let Some((_dir, root)) = scratch(Checker::AstroCheck) else {
        return;
    };
    write(
        &root,
        "package.json",
        r#"{"dependencies": {"astro": "7", "@astrojs/check": "0.9"}}"#,
    );
    write(
        &root,
        "tsconfig.json",
        r#"{"extends": "astro/tsconfigs/strict"}"#,
    );
    write(&root, "src/a.ts", BAD);
    write(
        &root,
        "src/pages/index.astro",
        "---\nconst n: number = \"x\";\nconst unused = 1;\n---\n<p>{n}</p>\n",
    );
    let (found, text, code) = check(&root);
    assert_eq!(
        found,
        [
            format!("src/a.ts:1:14 {BAD_ROW}"),
            "src/pages/index.astro:2:7 ts::2322 error Type 'string' is not assignable to type \
             'number'."
                .to_string(),
        ],
        "{text}"
    );
    assert_eq!(code, Some(1));
}
