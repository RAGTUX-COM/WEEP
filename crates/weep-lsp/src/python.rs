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
    Range, TextDocumentIdentifier, TextDocumentItem, Url,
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
    app: Url,
}

fn fixture() -> Option<Fixture> {
    let python = servers::find_on_path("python3")?;
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("ws");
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

fn open(h: &mut Harness, uri: &Url, text: &str) {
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

/// The first diagnostics for `uri` that `good` accepts.
fn diagnostics(
    h: &mut Harness,
    uri: &Url,
    secs: u64,
    good: impl Fn(&[Diagnostic]) -> bool,
) -> Vec<Diagnostic> {
    h.wait(secs, |e| match e {
        Event::Diagnostics(p) if &p.uri == uri && good(&p.diagnostics) => {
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
        Event::Diagnostics(p) if p.uri == fx.app => Some(p.diagnostics.clone()),
        _ => None,
    });
    let published = published.expect("nothing published for app.py");
    h.settle(3);
    let later: Vec<Diagnostic> = h
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Diagnostics(p) if p.uri == fx.app => Some(p.diagnostics.clone()),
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
