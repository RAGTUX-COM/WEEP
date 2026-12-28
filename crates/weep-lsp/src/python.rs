//! The Python pack's rung 1 against the real servers (`docs/python.md`,
//! "The server"): the type checker's row (basedpyright, else Pyright) and
//! Ruff's on one file, each started from its row as the app starts them,
//! under the workspace's interpreter. The interpreter is a virtual
//! environment made for the test and chosen for its root as the app
//! chooses one (`weep_toolchain::activate`): its folder first on `PATH`,
//! `VIRTUAL_ENV` set, so the checker's own `python` is the environment's
//! and a package only the environment has is found.
//!
//! Skipped with a message when a server or `python3` is missing
//! (`nix-shell -p basedpyright ruff python3` supplies them). Each run
//! wants a scratch `HOME` (the servers write caches there).

use crate::client::{no_progress, text_position, Event};
use crate::live::Harness;
use crate::servers;
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{CodeActionRequest, Formatting, GotoDefinition, HoverRequest};
use lsp_types::{
    CodeActionContext, CodeActionParams, Diagnostic, DidOpenTextDocumentParams,
    DocumentFormattingParams, FormattingOptions, GotoDefinitionParams, HoverParams, Position,
    Range, TextDocumentIdentifier, TextDocumentItem, Uri,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Checked by the type checker: line 4 gives a `str` an `int` from a
/// package only the environment holds. Linted by Ruff: line 1's `os` is
/// never used (F401).
const APP: &str = "import os
from weep_probe_pkg import answer

label: str = answer()
print(label)
";

/// The package the environment holds, and nothing else does.
const PACKAGE: &str = "def answer() -> int:
    \"\"\"The answer.\"\"\"
    return 42
";

/// What Ruff's formatter changes: the spaces in a call and the quotes.
const UNFORMATTED: &str = "x = {  'a':1 }\nprint( x )\n";

/// A workspace holding `app.py`, and beside it (not in it, where a checker
/// would find it by itself) a virtual environment holding
/// `weep_probe_pkg`. `None` without `python3`.
struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    venv: PathBuf,
    app: Uri,
}

/// The first `python3` or `python` on `PATH` that is an interpreter (no
/// version manager's shim, not the Windows Store's stub).
fn python_on_path() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .flat_map(|dir| {
            ["python3", "python"]
                .map(|n| weep_toolchain::find_on(n, Some(dir.as_os_str())))
                .into_iter()
                .flatten()
        })
        .find(|p| !weep_toolchain::python::is_shim(p))
}

fn fixture() -> Option<Fixture> {
    let python = python_on_path()?;
    let dir = tempfile::tempdir().unwrap();
    let real = std::fs::canonicalize(dir.path()).unwrap();
    // A workspace is opened by its plain path, without the `\\?\` of
    // Windows' canonical form.
    let real = match real.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => PathBuf::from(plain),
        None => real,
    };
    let root = real.join("ws");
    std::fs::create_dir_all(&root).unwrap();
    let venv = root.with_file_name("env");
    let made = std::process::Command::new(&python)
        .args(["-m", "venv", "--without-pip"])
        .arg(&venv)
        .status()
        .ok()?;
    assert!(made.success(), "python3 -m venv failed");
    let bin = venv.join(if cfg!(windows) { "Scripts" } else { "bin" });
    let purelib = std::process::Command::new(bin.join("python"))
        .args([
            "-c",
            "import sysconfig; print(sysconfig.get_path('purelib'))",
        ])
        .output()
        .ok()?;
    let purelib = PathBuf::from(String::from_utf8_lossy(&purelib.stdout).trim());
    let package = purelib.join("weep_probe_pkg");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::write(package.join("__init__.py"), PACKAGE).unwrap();
    std::fs::write(root.join("pyproject.toml"), "[project]\nname = \"probe\"\n").unwrap();
    let file = root.join("app.py");
    std::fs::write(&file, APP).unwrap();
    let app = crate::uri(&file).unwrap();
    Some(Fixture {
        _dir: dir,
        root,
        venv,
        app,
    })
}

impl Fixture {
    /// The environment chosen for the workspace, as the Python kind
    /// gives it (`weep_toolchain::python`): its programs, its folder first
    /// on `PATH`, `VIRTUAL_ENV`.
    fn choose(&self) {
        let bin = self
            .venv
            .join(if cfg!(windows) { "Scripts" } else { "bin" });
        let environment = weep_toolchain::Toolchain {
            kind: "python",
            key: self.venv.display().to_string(),
            name: "env".into(),
            short: "env".into(),
            source: "test".into(),
            home: Some(self.venv.clone()),
            tools: weep_toolchain::tools_in(&bin),
            path: vec![bin],
            env: vec![("VIRTUAL_ENV".into(), self.venv.display().to_string())],
            ..Default::default()
        };
        weep_toolchain::activate(&self.root, "python", Some(environment));
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        weep_toolchain::deactivate(&self.root);
    }
}

/// A row's server as the app starts it, or why not.
fn start(id: &str, root: &Path) -> Result<Harness, String> {
    let row = weep_lang::server(id).unwrap();
    let command = servers::find(row, root, None).map_err(|m| m.summary())?;
    let settings = serde_json::Map::new();
    let config = servers::config(row, &settings);
    let sections = servers::sections(row, &settings);
    Ok(Harness::start_command(&command, root, config, sections))
}

fn open(h: &mut Harness, uri: &Uri, text: &str) {
    let path = crate::path(uri).unwrap();
    h.client
        .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: servers::language_id(&path).to_string(),
                version: 1,
                text: text.to_string(),
            },
        });
}

/// Whether two `file:` URIs name one file, as the app compares them (by
/// path: Pyright writes a Windows drive `file:///c%3A/...`).
fn same_file(a: &Uri, b: &Uri) -> bool {
    match (crate::path(a), crate::path(b)) {
        (Some(a), Some(b)) if cfg!(windows) => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// The first diagnostics for `uri` that `good` accepts.
fn diagnostics(
    h: &mut Harness,
    uri: &Uri,
    secs: u64,
    good: impl Fn(&[Diagnostic]) -> bool,
) -> Vec<Diagnostic> {
    h.wait(secs, |e| match e {
        Event::Diagnostics(p) if same_file(&p.uri, uri) && good(&p.diagnostics) => {
            Some(p.diagnostics.clone())
        }
        _ => None,
    })
    .unwrap_or_default()
}

fn on_line(line: u32) -> Range {
    Range::new(Position::new(line, 0), Position::new(line, 200))
}

/// Whether the checker resolves the environment's package in `app.py`:
/// the first diagnostics it publishes, and whether one says the import
/// is not resolved.
fn resolves(h: &mut Harness, fx: &Fixture) -> (bool, Vec<Diagnostic>) {
    open(h, &fx.app, APP);
    let found = diagnostics(h, &fx.app, 60, |d| {
        d.iter().any(|d| d.range.start.line >= 1)
    });
    let unresolved = found
        .iter()
        .any(|d| d.range.start.line == 1 && d.message.contains("could not be resolved"));
    (!unresolved, found)
}

#[test]
fn the_checker_reads_the_chosen_environment() {
    let Some(fx) = fixture() else {
        eprintln!("skipped: no python3 on PATH");
        return;
    };
    // With no interpreter chosen the package is nowhere the checker looks.
    match start("pyright", &fx.root) {
        Ok(mut h) => {
            let (resolved, found) = resolves(&mut h, &fx);
            assert!(!resolved, "found without the environment: {found:#?}");
        }
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    }
    fx.choose();
    let mut h = match start("pyright", &fx.root) {
        Ok(h) => h,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    let caps = h.client.capabilities().cloned().unwrap();
    let based = caps.semantic_tokens_provider.is_some();
    // basedpyright answers what Pyright leaves to Pylance; a Pyright
    // that is the only one found has neither.
    assert_eq!(caps.inlay_hint_provider.is_some(), based);
    // The checker found the package in the environment: no unresolved
    // import on line 2, and the mismatch on line 4.
    let (resolved, found) = resolves(&mut h, &fx);
    assert!(
        resolved,
        "the environment's package was not found: {found:#?}"
    );
    assert!(
        found.iter().any(|d| d.range.start.line == 3
            && d.message.contains("int")
            && d.message.contains("str")),
        "{found:#?}"
    );
    // Hover and declaration lead into the environment's package.
    let hover = h.ask::<HoverRequest>(
        30,
        || HoverParams {
            text_document_position_params: text_position(fx.app.clone(), 3, 15),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert!(hover.to_string().contains("-> int"), "{hover}");
    let definition = h.ask::<GotoDefinition>(
        30,
        || GotoDefinitionParams {
            text_document_position_params: text_position(fx.app.clone(), 3, 15),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()),
    );
    let target = definition
        .get(0)
        .unwrap_or(&definition)
        .get("uri")
        .or_else(|| definition.get(0).and_then(|d| d.get("targetUri")))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    assert!(target.contains("/env/"), "{definition}");
    assert!(target.ends_with("weep_probe_pkg/__init__.py"), "{target}");
}

/// The checker alone of the two renames and hints, and neither has links:
/// a Python file's are one server's (`docs/web/frameworks.md`, "Several
/// servers on one file").
#[test]
fn of_the_two_only_the_checker_renames_and_hints() {
    let Some(fx) = fixture() else {
        eprintln!("skipped: no python3 on PATH");
        return;
    };
    for (id, has) in [("pyright", true), ("ruff", false)] {
        let mut h = match start(id, &fx.root) {
            Ok(h) => h,
            Err(why) => {
                eprintln!("skipped: {why}");
                return;
            }
        };
        open(&mut h, &fx.app, APP);
        h.settle(1);
        // Pyright itself, the checker's fallback, has no inlay hints.
        let hints = has && h.client.name().to_lowercase().contains("based");
        let provides = |method| h.client.provides(method);
        assert_eq!(provides("textDocument/rename"), has, "{id}");
        assert_eq!(provides("textDocument/prepareRename"), has, "{id}");
        assert!(!hints || provides("textDocument/inlayHint"), "{id}");
        assert!(has || !provides("textDocument/inlayHint"), "{id}");
        assert!(!provides("textDocument/documentLink"), "{id}");
    }
}

#[test]
fn ruff_lints_fixes_and_formats_beside_the_checker() {
    let Some(fx) = fixture() else {
        eprintln!("skipped: no python3 on PATH");
        return;
    };
    let mut h = match start("ruff", &fx.root) {
        Ok(h) => h,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    open(&mut h, &fx.app, APP);
    let found = diagnostics(&mut h, &fx.app, 30, |d| !d.is_empty());
    let unused: Vec<Diagnostic> = found
        .iter()
        .filter(|d| {
            d.range.start.line == 0
                && d.code == Some(lsp_types::NumberOrString::String("F401".into()))
        })
        .cloned()
        .collect();
    assert_eq!(unused.len(), 1, "{found:#?}");
    assert_eq!(
        unused[0].source.as_deref(),
        Some("Ruff"),
        "{:?}",
        unused[0].source
    );
    // Its quick fix, asked as the app asks (Alt+Enter).
    let actions = h.ask::<CodeActionRequest>(
        30,
        || CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: fx.app.clone(),
            },
            range: on_line(0),
            context: CodeActionContext {
                diagnostics: unused.clone(),
                only: None,
                trigger_kind: Some(lsp_types::CodeActionTriggerKind::INVOKED),
            },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let titles: Vec<&str> = actions
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["title"].as_str())
        .collect();
    assert!(
        titles.iter().any(|t| t.contains("Remove unused import")),
        "{titles:?}"
    );
    // Reformat Code goes to Ruff (the checker has no formatter).
    let file = fx.root.join("messy.py");
    std::fs::write(&file, UNFORMATTED).unwrap();
    let messy = crate::uri(&file).unwrap();
    open(&mut h, &messy, UNFORMATTED);
    let edits = h.ask::<Formatting>(
        30,
        || DocumentFormattingParams {
            text_document: TextDocumentIdentifier { uri: messy.clone() },
            options: FormattingOptions {
                tab_size: 4,
                insert_spaces: true,
                ..Default::default()
            },
            work_done_progress_params: no_progress(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let new_text: String = edits
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["newText"].as_str())
        .collect();
    assert!(new_text.contains("x = {\"a\": 1}"), "{edits}");
}

/// The checker's settings reach it under WEEP's prefixes, the dotted
/// sections it asks for answered from them: with `typeCheckingMode` off
/// the mismatch is no longer reported.
#[test]
fn the_checkers_settings_reach_it() {
    let Some(fx) = fixture() else {
        eprintln!("skipped: no python3 on PATH");
        return;
    };
    fx.choose();
    let row = weep_lang::server("pyright").unwrap();
    let command = match servers::find(row, &fx.root, None) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return;
        }
    };
    let based = command
        .program
        .file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with("basedpyright"));
    let key = if based {
        "weep.basedpyright.analysis.typeCheckingMode"
    } else {
        "weep.python.analysis.typeCheckingMode"
    };
    let settings = serde_json::Map::from_iter([(key.to_string(), json!("off"))]);
    let mut h = Harness::start_command(
        &command,
        &fx.root,
        servers::config(row, &settings),
        servers::sections(row, &settings),
    );
    open(&mut h, &fx.app, APP);
    // Something is published (the file was checked), and no mismatch.
    let published = h.wait(60, |e| match e {
        Event::Diagnostics(p) if same_file(&p.uri, &fx.app) => Some(p.diagnostics.clone()),
        _ => None,
    });
    let published = published.expect("nothing published for app.py");
    h.settle(3);
    let later: Vec<Diagnostic> = h
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Diagnostics(p) if same_file(&p.uri, &fx.app) => Some(p.diagnostics.clone()),
            _ => None,
        })
        .next_back()
        .unwrap_or(published);
    assert!(
        !later
            .iter()
            .any(|d| d.range.start.line == 3
                && d.severity == Some(lsp_types::DiagnosticSeverity::ERROR)),
        "{later:#?}"
    );
}

/// A file that imports a module only `vendor/` holds, which no checker
/// looks into by itself.
const VENDORED: &str = "from vendored_mod import value\n\nprint(value)\n";

/// A row's server started as the app starts it with `settings` (the
/// workspace's keys): its own section and the further ones, Fleet's
/// import paths put in (`servers::import_paths`), and the settings at the
/// start for a row that takes them there.
fn start_with(
    id: &str,
    root: &Path,
    settings: &serde_json::Map<String, Value>,
) -> Result<(Harness, &'static weep_lang::Server), String> {
    let row = weep_lang::server(id).unwrap();
    let mut command = servers::find(row, root, None).map_err(|m| m.summary())?;
    let (mut config, mut sections) = servers::trusted(row, settings, settings);
    servers::import_paths(row, settings, root, &mut config, &mut sections);
    command.set_init_settings(&config, &sections);
    Ok((
        Harness::start_command(&command, root, config, sections),
        row,
    ))
}

/// Whether the last diagnostics published for `uri` within `secs` say an
/// import on line 0 is not resolved (`None`: nothing published).
fn unresolved_import(h: &mut Harness, uri: &Uri, secs: u64) -> Option<bool> {
    let first = h.wait(secs, |e| match e {
        Event::Diagnostics(p) if same_file(&p.uri, uri) => Some(p.diagnostics.clone()),
        _ => None,
    })?;
    h.settle(3);
    let last = h
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Diagnostics(p) if same_file(&p.uri, uri) => Some(p.diagnostics.clone()),
            _ => None,
        })
        .next_back()
        .unwrap_or(first);
    Some(
        last.iter()
            .any(|d| d.range.start.line == 0 && d.message.contains("could not be resolved")),
    )
}

/// Fleet's `python.extraPaths` reaches the checker as its
/// `analysis.extraPaths`: without it a module only `vendor/` holds is an
/// unresolved import, with it at the start it is not, and a change of the
/// setting reaches the running server (`workspace/didChangeConfiguration`,
/// then its sections asked again), as the app sends it.
#[test]
fn fleets_extra_paths_reach_the_checker() {
    let Some(fx) = fixture() else {
        eprintln!("skipped: no python3 on PATH");
        return;
    };
    let vendor = fx.root.join("vendor");
    std::fs::create_dir_all(&vendor).unwrap();
    std::fs::write(vendor.join("vendored_mod.py"), "value: int = 1\n").unwrap();
    let file = fx.root.join("uses_vendor.py");
    std::fs::write(&file, VENDORED).unwrap();
    let uri = crate::uri(&file).unwrap();
    let none = serde_json::Map::new();
    let (mut h, row) = match start_with("pyright", &fx.root, &none) {
        Ok(started) => started,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    open(&mut h, &uri, VENDORED);
    assert_eq!(unresolved_import(&mut h, &uri, 60), Some(true));
    // The setting changes while the server runs.
    let with = serde_json::Map::from_iter([("python.extraPaths".to_string(), json!(["vendor"]))]);
    let (mut config, mut sections) = servers::trusted(row, &with, &with);
    servers::import_paths(row, &with, &fx.root, &mut config, &mut sections);
    assert_eq!(
        config["analysis"]["extraPaths"],
        json!([vendor.display().to_string()])
    );
    h.client.set_sections(sections);
    h.client.set_config(config);
    assert_eq!(unresolved_import(&mut h, &uri, 60), Some(false));
    drop(h);
    // Set at the start.
    let (mut h, _) = start_with("pyright", &fx.root, &with).unwrap();
    open(&mut h, &uri, VENDORED);
    assert_eq!(unresolved_import(&mut h, &uri, 60), Some(false));
}

/// Ruff takes its settings at the start (`initializationOptions.settings`,
/// from `weep.ruff.*`), and Fleet's `python.extraPaths` as its `src`: with
/// the import rules selected, organising the imports sorts a module of an
/// extra path as the project's own (first-party, a block of its own after
/// the third-party one), where without it the module is a third party's.
#[test]
fn ruff_takes_its_settings_at_the_start_and_extra_paths_as_src() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join("extra/mypkg")).unwrap();
    std::fs::write(root.join("extra/mypkg/__init__.py"), "").unwrap();
    let text = "import os\nimport mypkg\nimport requests\n\nprint(os, mypkg, requests)\n";
    let file = root.join("app.py");
    std::fs::write(&file, text).unwrap();
    let uri = crate::uri(&file).unwrap();
    let organised = |extra: bool| -> Option<String> {
        let mut settings =
            serde_json::Map::from_iter([("weep.ruff.lint.select".to_string(), json!(["I"]))]);
        if extra {
            settings.insert("python.extraPaths".into(), json!(["extra"]));
        }
        let (mut h, _) = match start_with("ruff", &root, &settings) {
            Ok(started) => started,
            Err(why) => {
                eprintln!("skipped: {why}");
                return None;
            }
        };
        open(&mut h, &uri, text);
        // The import rule is on: the block is unsorted (I001).
        let found = diagnostics(&mut h, &uri, 30, |d| !d.is_empty());
        assert!(
            found
                .iter()
                .any(|d| d.code == Some(lsp_types::NumberOrString::String("I001".into()))),
            "{found:#?}"
        );
        let actions = h.ask::<CodeActionRequest>(
            30,
            || CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range: on_line(0),
                context: CodeActionContext {
                    diagnostics: Vec::new(),
                    only: Some(vec![lsp_types::CodeActionKind::SOURCE_ORGANIZE_IMPORTS]),
                    trigger_kind: Some(lsp_types::CodeActionTriggerKind::INVOKED),
                },
                work_done_progress_params: no_progress(),
                partial_result_params: Default::default(),
            },
            |v| v.as_array().is_some_and(|a| !a.is_empty()),
        );
        // Ruff hands the action out to be resolved, as the app resolves it.
        let action: lsp_types::CodeAction =
            serde_json::from_value(actions[0].clone()).expect("a code action");
        let resolved = h.ask::<lsp_types::request::CodeActionResolveRequest>(
            30,
            || action.clone(),
            |v| v.get("edit").is_some(),
        );
        Some(resolved["edit"].to_string())
    };
    let Some(without) = organised(false) else {
        return;
    };
    assert!(
        !without.contains("import requests\\n\\nimport mypkg"),
        "{without}"
    );
    let with = organised(true).unwrap();
    assert!(with.contains("import requests\\n\\nimport mypkg"), "{with}");
}

/// What `servers::import_paths` puts where: the key's folders made
/// absolute, the common ones where they are, the row's own defaults first
/// for Ruff, a list of the user's kept first, nothing without a folder.
#[test]
fn the_import_paths_go_where_each_row_says() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("tests")).unwrap();
    let pyright = weep_lang::server("pyright").unwrap();
    let ruff = weep_lang::server("ruff").unwrap();
    let paths = |s: &serde_json::Map<String, Value>, row: &weep_lang::Server| {
        let (mut config, mut sections) = servers::trusted(row, s, s);
        servers::import_paths(row, s, root, &mut config, &mut sections);
        (config, sections)
    };
    let at = |p: &str| json!(root.join(p).display().to_string());
    // A folder that is already absolute (`/abs/x` is not, on Windows).
    let abs = if cfg!(windows) { r"C:\abs\x" } else { "/abs/x" };
    // No key: the common `tests` (no `src` here) for the checker, nothing
    // for Ruff.
    let none = serde_json::Map::new();
    let (config, sections) = paths(&none, pyright);
    assert_eq!(config["analysis"]["extraPaths"], json!([at("tests")]));
    let python = sections.iter().find(|(n, _)| n == "python").unwrap();
    assert_eq!(python.1["analysis"]["extraPaths"], json!([at("tests")]));
    assert_eq!(paths(&none, ruff).0, json!({}));
    // Common folders off.
    let off =
        serde_json::Map::from_iter([("python.useCommonExtraPaths".to_string(), json!(false))]);
    assert!(paths(&off, pyright).0.get("analysis").is_none());
    // The key's folders, the user's own list first.
    let set = serde_json::Map::from_iter([
        ("python.extraPaths".to_string(), json!(["lib", abs])),
        (
            "weep.basedpyright.analysis.extraPaths".to_string(),
            json!(["mine"]),
        ),
    ]);
    let (config, _) = paths(&set, pyright);
    assert_eq!(
        config["analysis"]["extraPaths"],
        json!(["mine", at("lib"), abs, at("tests")])
    );
    // Ruff: its defaults first; a `configuration` naming a file is left.
    let (config, _) = paths(&set, ruff);
    assert_eq!(
        config["configuration"]["src"],
        json!([root.display().to_string(), at("src"), at("lib"), abs])
    );
    let mut file = set.clone();
    file.insert("weep.ruff.configuration".into(), json!("ruff.toml"));
    assert_eq!(paths(&file, ruff).0["configuration"], json!("ruff.toml"));
}

const SHAPES_PY: &str = "from abc import ABC, abstractmethod


class Shape(ABC):
    @abstractmethod
    def area(self) -> float: ...


class Base(Shape):
    def describe(self) -> str:
        return \"shape\"
";

const SQUARE_PY: &str = "from shapes import Base


class Square(Base):
    def area(self) -> float:
        return 4.0

    def describe(self) -> str:
        return \"square\"
";

/// The gutter's marks and the type hierarchy of the type checker
/// (basedpyright 1.39.3, 2026-12-24): it declares no
/// `typeHierarchyProvider`, registers none and refuses the prepare
/// request, so nothing says what a method overrides;
/// `textDocument/implementation` answers downwards, for a class and for
/// a method. (Pyright itself has no implementation request: with it the
/// marks are skipped.)
#[test]
fn the_checker_marks_implementations_and_has_no_type_hierarchy() {
    use crate::hierarchy as hy;
    use crate::live::types::{self, File};
    use lsp_types::request::Request;
    let dir = tempfile::tempdir().unwrap();
    let root = crate::live::real(dir.path());
    std::fs::write(root.join("shapes.py"), SHAPES_PY).unwrap();
    std::fs::write(root.join("square.py"), SQUARE_PY).unwrap();
    let mut h = match start("pyright", &root) {
        Ok(h) => h,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    let files = [("shapes.py", SHAPES_PY), ("square.py", SQUARE_PY)].map(|(name, text)| File {
        uri: crate::uri(&root.join(name)).unwrap(),
        text,
        language: weep_syntax::Language::Python,
    });
    for file in &files {
        open(&mut h, &file.uri, file.text);
    }
    if h.client.provides(hy::TypeHierarchyPrepare::METHOD) {
        // A server that has learnt it: then it answers.
        let at = types::spot(SHAPES_PY, "Base", 0);
        assert_eq!(
            types::prepare(&mut h, &files[0].uri, at, 60)[0].name,
            "Base"
        );
    } else {
        let id = h
            .client
            .request::<hy::TypeHierarchyPrepare>(hy::type_prepare_params(
                files[0].uri.clone(),
                types::spot(SHAPES_PY, "Base", 0),
            ));
        assert!(h.response(id, 60).is_err());
    }
    if !h.client.provides(crate::impls::GotoImplementation::METHOD) {
        eprintln!("skipped: no implementation request");
        return;
    }
    // Every method has a body in the syntax tree's eyes, an abstract one
    // too: "overridden".
    assert_eq!(
        types::below(&mut h, &files[0]),
        [
            "Shape:3 Overridden shapes.py:8 square.py:3",
            "area:5 Overridden square.py:4",
            "Base:8 Overridden square.py:3",
            "describe:9 Overridden square.py:7",
        ]
    );
}
