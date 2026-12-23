//! Against the real Prettier and Stylelint, as a project installs them:
//! a fixture whose `package.json` lists them and whose `node_modules`
//! holds the packages of the `prettier` and `stylelint` on `PATH`
//! (`nix-shell -p prettier stylelint` supplies both, with `node`).
//! Skipped with a message when one is absent. Nothing here writes outside
//! the fixture: neither tool keeps a cache unless asked (`--cache`).

use crate::edit::{apply, moved};
use crate::find::{find, node_runtime, Lookup};
use crate::plan::{plan, Notices, Step};
use crate::run::{run, start, Cancel, FailureKind, Outcome, Request};
use crate::{minimal_edits, Found};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use weep_lang::formatters::{formatter, Formatter, Mode};

/// The package folder behind the program `name` on `PATH`: the
/// `node_modules/<name>` above the script npm links, or nixpkgs'
/// `lib/node_modules/<name>` beside its wrapper's `bin`.
fn package_of(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    let program = std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())?;
    let real = std::fs::canonicalize(&program).ok()?;
    let above = real
        .ancestors()
        .find(|a| a.parent().is_some_and(|p| p.ends_with("node_modules")) && a.ends_with(name))
        .map(Path::to_path_buf);
    let bin = real.parent()?;
    let beside = bin.parent()?.join("lib/node_modules").join(name);
    // Windows: npm's `.bin` holds shims, no links (`node_modules/.bin/x`
    // beside `node_modules/x`), and its global prefix is the folder of
    // the shims itself (`%APPDATA%\npm\x.cmd`, `%APPDATA%\npm\node_modules\x`).
    let shims = [
        (bin.file_name() == Some(std::ffi::OsStr::new(".bin")))
            .then(|| bin.parent().map(|m| m.join(name))),
        Some(Some(bin.join("node_modules").join(name))),
    ];
    above
        .or_else(|| beside.join("package.json").is_file().then_some(beside))
        .or_else(|| {
            shims
                .into_iter()
                .flatten()
                .flatten()
                .find(|p| p.join("package.json").is_file())
        })
}

/// A link to the folder `target` at `link`. Windows makes a symbolic link
/// only with Developer Mode on (or as an administrator), so a directory
/// junction, which needs neither, stands in.
#[cfg(windows)]
fn link_folder(target: &Path, link: &Path) -> std::io::Result<()> {
    if std::os::windows::fs::symlink_dir(target, link).is_ok() {
        return Ok(());
    }
    let made = std::process::Command::new("cmd")
        .args(["/d", "/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()?;
    match made.success() {
        true => Ok(()),
        false => Err(std::io::Error::other("mklink /J failed")),
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    node: PathBuf,
}

/// A project listing and holding both tools, or why not.
fn fixture() -> Option<Fixture> {
    let Some(node) = node_runtime(Path::new("/")).map(|r| r.node) else {
        eprintln!("skipped: no node on PATH");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    // Real (macOS' temporary folder is a link), and on Windows without
    // `canonicalize`'s `\\?\`, as a workspace's files are named.
    let root = weep_toolchain::drive_path(std::fs::canonicalize(dir.path()).unwrap());
    let modules = root.join("node_modules");
    std::fs::create_dir_all(&modules).unwrap();
    for name in ["prettier", "stylelint"] {
        let Some(package) = package_of(name) else {
            eprintln!("skipped: no {name} on PATH (nix-shell -p prettier stylelint)");
            return None;
        };
        #[cfg(unix)]
        std::os::unix::fs::symlink(&package, modules.join(name)).unwrap();
        #[cfg(windows)]
        if let Err(e) = link_folder(&package, &modules.join(name)) {
            eprintln!("skipped: the fixture cannot link {name}: {e}");
            return None;
        }
    }
    let json = r#"{"devDependencies": {"prettier": "^3", "stylelint": "^17"}}"#;
    std::fs::write(root.join("package.json"), json).unwrap();
    std::fs::write(
        root.join(".prettierrc"),
        r#"{"semi": false, "singleQuote": true}"#,
    )
    .unwrap();
    std::fs::write(root.join(".prettierignore"), "src/generated/\n").unwrap();
    let rules = r#"{"rules": {
        "color-hex-length": "short",
        "color-no-invalid-hex": true,
        "font-family-name-quotes": "always-unless-keyword"
    }}"#;
    std::fs::write(root.join(".stylelintrc.json"), rules).unwrap();
    Some(Fixture {
        _dir: dir,
        root,
        node,
    })
}

fn found(f: &Fixture, row: &Formatter, file: &Path) -> Found {
    match find(row.cli().unwrap(), file, None, Mode::Auto) {
        Lookup::Found(found) => {
            assert_eq!(found.project.as_deref(), Some(f.root.as_path()));
            found
        }
        other => panic!("{} not found: {other:?}", row.id),
    }
}

/// Runs `row` on `text` as the file at `rel`.
fn format(f: &Fixture, row: &Formatter, rel: &str, text: &str) -> Outcome {
    format_range(f, row, rel, text, None)
}

fn format_range(
    f: &Fixture,
    row: &Formatter,
    rel: &str,
    text: &str,
    range: Option<std::ops::Range<usize>>,
) -> Outcome {
    let file = f.root.join(rel);
    let found = found(f, row, &file);
    let timeout = Duration::from_secs(60);
    let request = Request::new(
        row.cli().unwrap(),
        &found,
        Some(f.node.clone()),
        &file,
        text.to_string(),
        range,
        timeout,
    )
    .unwrap();
    run(&request, &Cancel::default())
}

fn text(outcome: Outcome) -> String {
    match outcome {
        Outcome::Text(t) => t,
        other => panic!("{other:?}"),
    }
}

#[test]
fn prettier_formats_unsaved_text_by_the_projects_configuration() {
    let Some(f) = fixture() else { return };
    let prettier = formatter("prettier").unwrap();
    let old = "function f() {\n   const   s =largest( [ \"a\",\"b\" ] );\n  return s\n}\n";
    let new = text(format(&f, prettier, "src/util.ts", old));
    // `.prettierrc`: no semicolons, single quotes.
    assert_eq!(
        new,
        "function f() {\n  const s = largest(['a', 'b'])\n  return s\n}\n"
    );
    // As an edit of the open text, a caret inside `largest` keeps its place.
    let edits = minimal_edits(old, &new);
    assert_eq!(apply(old, &edits), new);
    let caret = old.find("rgest").unwrap();
    let after = moved(caret, &edits);
    assert_eq!(&new[after..after + 5], "rgest");
    // The first and last lines are not touched.
    assert!(edits
        .iter()
        .all(|(r, _)| r.start >= "function f() {\n".len()));

    // `.prettierignore`'s file comes back as it went in: no edit.
    let ignored = text(format(&f, prettier, "src/generated/x.ts", old));
    assert!(minimal_edits(old, &ignored).is_empty());

    // A selection: only its lines.
    let two = "const   a=1\nconst   b=2\n";
    let first = text(format_range(&f, prettier, "src/two.ts", two, Some(0..11)));
    assert_eq!(first, "const a = 1\nconst   b=2\n");
}

#[test]
fn a_syntax_error_is_one_failure_said_once() {
    let Some(f) = fixture() else { return };
    let prettier = formatter("prettier").unwrap();
    let broken = "const x = {a: 1\n";
    let mut notices = Notices::default();
    let file = f.root.join("src/broken.ts");
    for save in 0..3 {
        let Outcome::Failed(failure) = format(&f, prettier, "src/broken.ts", broken) else {
            panic!("formatted a broken file");
        };
        assert_eq!(failure.kind, FailureKind::Error);
        assert!(
            failure.message.contains("SyntaxError"),
            "{}",
            failure.message
        );
        assert!(failure.message.lines().count() <= 6);
        assert_eq!(notices.failed(prettier.id, &file), save == 0);
    }
    // Fixed: said again next time it fails.
    let fixed = text(format(&f, prettier, "src/broken.ts", "const x = {a: 1}\n"));
    assert_eq!(fixed, "const x = { a: 1 }\n");
    notices.succeeded(prettier.id, &file);
    assert!(notices.failed(prettier.id, &file));
}

#[test]
fn stylelint_fixes_through_standard_input() {
    let Some(f) = fixture() else { return };
    let stylelint = formatter("stylelint").unwrap();
    let old = "a { color: #FFFFFF; }\n";
    assert_eq!(
        text(format(&f, stylelint, "a.css", old)),
        "a { color: #FFF; }\n"
    );
    // Problems left after the fixes (exit 2) still give the fixed text.
    let left = "a { color: #FFFFFF; background: #zz; }\n";
    assert_eq!(
        text(format(&f, stylelint, "a.css", left)),
        "a { color: #FFF; background: #zz; }\n"
    );
    // A syntax error: a failure, the file left alone.
    let Outcome::Failed(failure) = format(&f, stylelint, "a.css", "a { color: red;\n") else {
        panic!("fixed a broken file");
    };
    assert_eq!(failure.kind, FailureKind::Error);
    assert!(
        failure.message.contains("Unclosed block"),
        "{}",
        failure.message
    );
    // An ignored file: left alone.
    std::fs::write(f.root.join(".stylelintignore"), "vendor/\n").unwrap();
    assert_eq!(
        format(&f, stylelint, "vendor/b.css", old),
        Outcome::Unchanged
    );
    // No configuration for the file: the unconfigured failure, which
    // `Auto` keeps quiet.
    std::fs::remove_file(f.root.join(".stylelintrc.json")).unwrap();
    let Outcome::Failed(failure) = format(&f, stylelint, "a.css", old) else {
        panic!("fixed without a configuration");
    };
    assert_eq!(failure.kind, FailureKind::Unconfigured);
}

#[test]
fn the_pipelines_order_shows_on_a_stylesheet() {
    let Some(f) = fixture() else { return };
    // Prettier's glob set to take stylesheets too, as a user would. The C#
    // and F# pack's CSharpier formats no stylesheet.
    let steps = plan(
        |row| row.cli().is_some() && row.id != "csharpier",
        false,
        false,
    );
    let names: Vec<&str> = steps
        .iter()
        .map(|s| match s {
            Step::Tool(row) => row.id,
            Step::Server => "server",
        })
        .collect();
    assert_eq!(names, ["stylelint", "prettier"]);
    let old = "a{font-family:Times New Roman,serif;color:#FFFFFF}\n";
    let mut now = old.to_string();
    for step in &steps {
        let Step::Tool(row) = step else { continue };
        let new = text(format(&f, row, "a.css", &now));
        now = apply(&now, &minimal_edits(&now, &new));
    }
    assert_eq!(
        now,
        "a {\n  font-family: 'Times New Roman', serif;\n  color: #fff;\n}\n"
    );
    // The other way round Prettier sees no quotes, breaks the family's
    // list over lines, and Stylelint's quotes come after it.
    let prettier = formatter("prettier").unwrap();
    let stylelint = formatter("stylelint").unwrap();
    let first = text(format(&f, prettier, "a.css", old));
    let reversed = text(format(&f, stylelint, "a.css", &first));
    assert_ne!(reversed, now);
}

#[test]
fn a_run_is_cancelled_on_its_worker() {
    let Some(f) = fixture() else { return };
    let prettier = formatter("prettier").unwrap();
    let file = f.root.join("a.ts");
    let found = found(&f, prettier, &file);
    let big = "const   a =  1\n".repeat(20_000);
    let request = Request::new(
        prettier.cli().unwrap(),
        &found,
        Some(f.node.clone()),
        &file,
        big,
        None,
        Duration::from_secs(60),
    )
    .unwrap();
    let woken = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let w = woken.clone();
    let mut running = start(request, move || {
        w.store(true, std::sync::atomic::Ordering::SeqCst)
    });
    assert_eq!(running.poll(), None);
    running.cancel();
    let deadline = Instant::now() + Duration::from_secs(20);
    let outcome = loop {
        if let Some(o) = running.poll() {
            break o;
        }
        assert!(Instant::now() < deadline, "not cancelled");
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(
        matches!(&outcome, Outcome::Failed(f) if f.kind == FailureKind::Cancelled),
        "{outcome:?}"
    );
    assert!(woken.load(std::sync::atomic::Ordering::SeqCst));
}

/// A project that tells Prettier to write CRLF (`endOfLine`): the answer
/// has CRLF endings, read as the buffer holds text (LF) with the ending
/// chosen said apart.
#[test]
fn a_crlf_answer_is_read_as_the_buffer_holds_it() {
    let Some(f) = fixture() else { return };
    std::fs::write(
        f.root.join(".prettierrc"),
        r#"{"semi": false, "endOfLine": "crlf"}"#,
    )
    .unwrap();
    let prettier = formatter("prettier").unwrap();
    let answer = text(format(&f, prettier, "a.ts", "const   a =  1;\nconst b=2\n"));
    assert_eq!(answer, "const a = 1\r\nconst b = 2\r\n");
    let (new, crlf) = crate::edit::tool_text(&answer);
    assert_eq!((new.as_ref(), crlf), ("const a = 1\nconst b = 2\n", true));
}

/// Windows: the `node.exe` processes whose command line names `root`
/// (a tool started for a file of the fixture names it), as WMI lists
/// them. Only this test's own processes can name the fixture's folder.
#[cfg(windows)]
fn nodes_naming(root: &Path) -> Vec<String> {
    let script = format!(
        "Get-CimInstance Win32_Process -Filter \"Name='node.exe'\" | \
         Where-Object {{ $_.CommandLine -like '*{}*' }} | \
         ForEach-Object {{ $_.ProcessId }}",
        root.display()
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect()
}

/// Windows: Prettier through npm's `prettier.cmd` (as one on `PATH` is
/// run: cmd.exe, then `node.exe`). A format leaves no `node.exe`; a
/// timeout's kill reaches the `node.exe` behind cmd.exe (the Job Object),
/// so none is left either. Skipped without a `prettier.cmd` on `PATH`.
#[cfg(windows)]
#[test]
fn a_cmd_shims_node_is_gone_after_a_format_and_a_timeout() {
    let Some(f) = fixture() else { return };
    let Some(shim) = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|d| d.join("prettier.cmd"))
            .find(|p| p.is_file())
    }) else {
        eprintln!("skipped: no prettier.cmd on PATH");
        return;
    };
    let prettier = formatter("prettier").unwrap();
    let file = f.root.join("a.ts");
    let found = Found {
        program: shim,
        script: false,
        cwd: f.root.clone(),
        project: Some(f.root.clone()),
        ..Found::default()
    };
    let request = |text: String, timeout| {
        Request::new(
            prettier.cli().unwrap(),
            &found,
            None,
            &file,
            text,
            None,
            timeout,
        )
        .unwrap()
    };
    let gone = |what: &str| {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !nodes_naming(&f.root).is_empty() {
            assert!(Instant::now() < deadline, "node.exe left after {what}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let small = request("const   a =  1\n".into(), Duration::from_secs(60));
    assert_eq!(
        run(&small, &Cancel::default()),
        Outcome::Text("const a = 1\n".into())
    );
    gone("a format");
    // Long enough for node to have started, too short for the text.
    let big = request(
        "const   a =  1\n".repeat(40_000),
        Duration::from_millis(1500),
    );
    let mut running = start(big, || {});
    let deadline = Instant::now() + Duration::from_secs(1);
    let mut seen = false;
    while Instant::now() < deadline && !seen {
        seen = !nodes_naming(&f.root).is_empty();
    }
    let outcome = loop {
        if let Some(o) = running.poll() {
            break o;
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    assert!(
        matches!(&outcome, Outcome::Failed(f) if f.kind == FailureKind::TimedOut),
        "{outcome:?}"
    );
    assert!(seen, "node.exe was never seen running");
    gone("a timeout");
}

/// The CLI's start on this machine, printed for `docs/web/format.md`
/// (`cargo test -p weep-format the_cli_start -- --nocapture`).
#[test]
fn the_cli_start_is_measured() {
    let Some(f) = fixture() else { return };
    for row in [
        formatter("prettier").unwrap(),
        formatter("stylelint").unwrap(),
    ] {
        let (rel, text) = match row.id {
            "prettier" => ("a.ts", "const a = 1\n"),
            _ => ("a.css", "a { color: #FFF; }\n"),
        };
        let mut times = Vec::new();
        for _ in 0..5 {
            let started = Instant::now();
            assert!(matches!(format(&f, row, rel, text), Outcome::Text(_)));
            times.push(started.elapsed().as_millis());
        }
        times.sort();
        eprintln!("{}: {:?} ms (median {} ms)", row.id, times, times[2]);
    }
}
