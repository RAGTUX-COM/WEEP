//! The Go pack's rung 1 against the real gopls (`docs/go.md`, "Rung 1"):
//! the row started as the app starts it (`servers::find`, its settings
//! from `weep.gopls.*`, the `go` environment: `GOTOOLCHAIN=local`,
//! `GOPROXY=off`), on a module made for the test, asked each request WEEP
//! sends a Go file and a `go.mod`.
//!
//! Skipped with a message when gopls or `go` is missing. Every Go folder
//! the run would write (`GOPATH`, `GOCACHE`, `GOMODCACHE`, gopls' own cache
//! and Go's telemetry under the home and XDG folders, Windows'
//! `%LocalAppData%` and `%AppData%`) is the test's
//! temporary folder, so nothing reaches the user's home; nothing is
//! downloaded (`GOPROXY=off`, and the module needs nothing outside it).

use crate::client::{no_progress, text_position, Event};
use crate::live::{targets_of, tell, Harness};
use crate::servers;
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{
    CallHierarchyIncomingCalls, CallHierarchyPrepare, CodeActionRequest, CodeLensRequest,
    Completion, Formatting, GotoDefinition, GotoImplementation, HoverRequest, InlayHintRequest,
    References, Rename, SemanticTokensFullRequest, TypeHierarchyPrepare, TypeHierarchySupertypes,
};
use lsp_types::{
    CallHierarchyIncomingCallsParams, CallHierarchyItem, CallHierarchyPrepareParams,
    CodeActionContext, CodeActionParams, CodeLensParams, CompletionParams, Diagnostic,
    DidOpenTextDocumentParams, DocumentFormattingParams, FormattingOptions, GotoDefinitionParams,
    HoverParams, InlayHintParams, Position, Range, ReferenceContext, ReferenceParams, RenameParams,
    SemanticTokensParams, TextDocumentIdentifier, TextDocumentItem, TextDocumentPositionParams,
    TypeHierarchyItem, TypeHierarchyPrepareParams, TypeHierarchySupertypesParams, Uri,
};
use serde_json::{json, Value};
use std::path::PathBuf;

/// The module's program: a type error on line 25 (`var n int = "x"`), an
/// interface and a type meeting it, calls to follow.
const MAIN: &str = "package main

import \"fmt\"

// Shape is anything with an area.
type Shape interface {
\tArea() float64
}

// Square is a shape.
type Square struct{ Side float64 }

// Area is the square's.
func (s Square) Area() float64 { return s.Side * s.Side }

func total(shapes []Shape) float64 {
\tsum := 0.0
\tfor _, s := range shapes {
\t\tsum += s.Area()
\t}
\treturn sum
}

func main() {
\tvar n int = \"x\"
\tarea := total([]Shape{Square{2}})
\tfmt.Println(area, n)
}
";

/// A second file: a package it does not import (line 2), and text gofmt
/// changes.
const MESSY: &str = "package main

func up(s string) string { return strings.ToUpper(s) }

func  twice( x int )int{
return x*2 }
";

const GO_MOD: &str = "module example.com/probe\n\ngo 1.22\n";

/// A module and the Go folders of the run, all in a temporary folder.
struct Fixture {
    dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn uri(&self, name: &str) -> Uri {
        crate::uri(&self.root.join(name)).unwrap()
    }

    /// The variables that keep every Go folder of the run in the scratch
    /// folder.
    fn scratch_env(&self) -> Vec<(String, Option<String>)> {
        let base = self.dir.path().join("go-home");
        let at = |name: &str| {
            let path = base.join(name);
            std::fs::create_dir_all(&path).unwrap();
            Some(path.display().to_string())
        };
        // On Windows Go's user folders are `%LocalAppData%` (gopls' cache,
        // the build cache's default) and `%AppData%` (telemetry, `go env
        // -w`), not the home's or XDG's.
        vec![
            ("HOME".into(), at("home")),
            ("USERPROFILE".into(), at("home")),
            ("LOCALAPPDATA".into(), at("cache")),
            ("APPDATA".into(), at("config")),
            ("XDG_CACHE_HOME".into(), at("cache")),
            ("XDG_CONFIG_HOME".into(), at("config")),
            ("GOPATH".into(), at("gopath")),
            ("GOCACHE".into(), at("gocache")),
            ("GOMODCACHE".into(), at("modcache")),
            ("GOENV".into(), Some("off".into())),
            ("GOTELEMETRY".into(), Some("off".into())),
        ]
    }
}

fn fixture(files: &[(&str, &str)]) -> Option<Fixture> {
    servers::find_on_path("go")?;
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap().join("ws");
    for (name, text) in files {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    Some(Fixture { dir, root })
}

/// gopls as the app starts it, with `settings` as the user's, or why not.
fn start(fx: &Fixture, settings: Value) -> Result<Harness, String> {
    let row = weep_lang::server("gopls").unwrap();
    let mut command = servers::find(row, &fx.root, None).map_err(|m| m.summary())?;
    // The row's environment came with it: no toolchain or module fetched.
    assert!(command
        .env
        .contains(&("GOPROXY".into(), Some("off".into()))));
    assert!(command
        .env
        .contains(&("GOTOOLCHAIN".into(), Some("local".into()))));
    command.env.extend(fx.scratch_env());
    let settings = settings.as_object().cloned().unwrap_or_default();
    let config = servers::config(row, &settings);
    let sections = servers::sections(row, &settings);
    Ok(Harness::start_command(&command, &fx.root, config, sections))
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

/// The first diagnostics for `uri` that `good` accepts.
fn diagnostics(
    h: &mut Harness,
    uri: &Uri,
    secs: u64,
    good: impl Fn(&[Diagnostic]) -> bool,
) -> Vec<Diagnostic> {
    h.wait(secs, |e| match e {
        Event::Diagnostics(p) if same(&p.uri, uri) && good(&p.diagnostics) => {
            Some(p.diagnostics.clone())
        }
        _ => None,
    })
    .unwrap_or_default()
}

/// Whether two URIs name one file: by its path, as the app reads a
/// server's URIs (`weep_lsp::path`). gopls on Windows writes a drive's
/// letter in upper case (`file:///C:/…`) where WEEP sends it in lower case
/// (`file:///c:/…`, VS Code's form).
fn same(a: &Uri, b: &Uri) -> bool {
    crate::path(a).is_some() && crate::path(a) == crate::path(b)
}

fn position(uri: &Uri, line: u32, character: u32) -> TextDocumentPositionParams {
    text_position(uri.clone(), line, character)
}

macro_rules! started {
    ($fx:expr, $settings:expr) => {
        match start(&$fx, $settings) {
            Ok(h) => h,
            Err(why) => {
                eprintln!("skipped: {why}");
                return;
            }
        }
    };
}

macro_rules! fixture_or_skip {
    ($files:expr) => {
        match fixture($files) {
            Some(fx) => fx,
            None => {
                eprintln!("skipped: no go on PATH");
                return;
            }
        }
    };
}

/// Diagnostics, completion, hover, navigation, references and rename on
/// a Go file.
#[test]
fn gopls_checks_completes_and_navigates_a_go_file() {
    let fx = fixture_or_skip!(&[("go.mod", GO_MOD), ("main.go", MAIN)]);
    let mut h = started!(fx, json!({}));
    let main = fx.uri("main.go");
    open(&mut h, &main, MAIN);
    let found = diagnostics(&mut h, &main, 90, |d| !d.is_empty());
    assert!(
        found.iter().any(|d| d.range.start.line == 24
            && d.message.contains("cannot use \"x\"")
            && d.severity == Some(lsp_types::DiagnosticSeverity::ERROR)),
        "{found:#?}"
    );
    // Completion after `fmt.` and of a method.
    let items = h.ask::<Completion>(
        30,
        || CompletionParams {
            text_document_position: position(&main, 26, 5),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: None,
        },
        |v| !v.is_null(),
    );
    let labels = labels(&items);
    assert!(labels.iter().any(|l| l == "Println"), "{labels:?}");
    // Hover over `total`: its signature.
    let hover = h.ask::<HoverRequest>(
        30,
        || HoverParams {
            text_document_position_params: position(&main, 25, 10),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert!(
        hover
            .to_string()
            .contains("func total(shapes []Shape) float64"),
        "{hover}"
    );
    // Declaration of `total` from its call.
    let definition = h.ask::<GotoDefinition>(
        30,
        || GotoDefinitionParams {
            text_document_position_params: position(&main, 25, 10),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| !v.is_null(),
    );
    let first = definition.get(0).unwrap_or(&definition);
    assert_eq!(first["range"]["start"]["line"], json!(15), "{definition}");
    // Implementations of the interface: the square.
    let implementations = h.ask::<GotoImplementation>(
        30,
        || GotoDefinitionParams {
            text_document_position_params: position(&main, 5, 6),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    assert!(
        implementations
            .as_array()
            .unwrap()
            .iter()
            .any(|l| l["range"]["start"]["line"] == json!(10)),
        "{implementations}"
    );
    // References of `total`: its declaration and its call.
    let references = h.ask::<References>(
        30,
        || ReferenceParams {
            text_document_position: position(&main, 15, 6),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        },
        |v| v.as_array().is_some_and(|a| a.len() >= 2),
    );
    assert_eq!(references.as_array().unwrap().len(), 2, "{references}");
    // Rename `total` to `sumOf`: both places, one file.
    let rename = h.ask::<Rename>(
        30,
        || RenameParams {
            text_document_position: position(&main, 15, 6),
            new_name: "sumOf".into(),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    let text = rename.to_string();
    assert_eq!(text.matches("\"sumOf\"").count(), 2, "{rename}");
}

/// Quick fixes, formatting, inlay hints, semantic tokens, code lenses and
/// both hierarchies, each as WEEP asks for them; settings from
/// `weep.gopls.*`.
#[test]
fn gopls_fixes_formats_hints_and_draws_hierarchies() {
    let fx = fixture_or_skip!(&[("go.mod", GO_MOD), ("main.go", MAIN), ("messy.go", MESSY)]);
    // The settings a user writes as flat keys.
    let settings = json!({
        "weep.gopls.semanticTokens": true,
        "weep.gopls.hints": {"parameterNames": true, "assignVariableTypes": true},
    });
    let mut h = started!(fx, settings);
    let caps = h.client.capabilities().cloned().unwrap();
    assert!(caps.semantic_tokens_provider.is_some());
    assert!(caps.inlay_hint_provider.is_some());
    assert!(caps.call_hierarchy_provider.is_some());
    let main = fx.uri("main.go");
    let messy = fx.uri("messy.go");
    open(&mut h, &main, MAIN);
    open(&mut h, &messy, MESSY);
    let found = diagnostics(&mut h, &messy, 90, |d| {
        d.iter().any(|d| d.message.contains("strings"))
    });
    let undefined: Vec<Diagnostic> = found
        .into_iter()
        .filter(|d| d.message.contains("undefined: strings"))
        .collect();
    assert_eq!(undefined.len(), 1);
    // Its quick fix adds the import.
    let actions = h.ask::<CodeActionRequest>(
        30,
        || CodeActionParams {
            text_document: TextDocumentIdentifier { uri: messy.clone() },
            range: undefined[0].range,
            context: CodeActionContext {
                diagnostics: undefined.clone(),
                only: None,
                trigger_kind: Some(lsp_types::CodeActionTriggerKind::INVOKED),
            },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let titles: Vec<String> = actions
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["title"].as_str().map(str::to_string))
        .collect();
    assert!(
        titles.iter().any(|t| t.contains("\"strings\"")),
        "{titles:?}"
    );
    // Reformat Code: gofmt's form, tabs whatever the options say.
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
    let formatted = apply(MESSY, &edits);
    assert!(
        formatted.contains("func twice(x int) int {\n\treturn x * 2\n}"),
        "{formatted}"
    );
    // Inlay hints: a parameter's name and a variable's type.
    let hints = h.ask::<InlayHintRequest>(
        30,
        || InlayHintParams {
            text_document: TextDocumentIdentifier { uri: main.clone() },
            range: Range::new(Position::new(0, 0), Position::new(28, 0)),
            work_done_progress_params: no_progress(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let labels: Vec<String> = hints
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            h["label"].as_str().map(str::to_string).unwrap_or_else(|| {
                h["label"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p["value"].as_str())
                    .collect()
            })
        })
        .collect();
    assert!(labels.iter().any(|l| l.contains("shapes")), "{labels:?}");
    assert!(labels.iter().any(|l| l.contains("float64")), "{labels:?}");
    // Semantic tokens, mapped onto Fleet's keys by the common mapping.
    let tokens = h.ask::<SemanticTokensFullRequest>(
        30,
        || SemanticTokensParams {
            text_document: TextDocumentIdentifier { uri: main.clone() },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v["data"].as_array().is_some_and(|a| !a.is_empty()),
    );
    assert!(tokens["data"].as_array().unwrap().len() > 20, "{tokens}");
    // Code lenses on `go.mod`: tidy, the dependencies' upgrades, vendor.
    let go_mod = fx.uri("go.mod");
    open(&mut h, &go_mod, GO_MOD);
    let lenses = h.ask::<CodeLensRequest>(
        30,
        || CodeLensParams {
            text_document: TextDocumentIdentifier {
                uri: go_mod.clone(),
            },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let commands: Vec<String> = lenses
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l["command"]["command"].as_str().map(str::to_string))
        .collect();
    assert!(commands.iter().any(|c| c.contains("tidy")), "{commands:?}");
    // The vulnerability lenses, which fetch a database on their click, are
    // off by the row's defaults.
    assert!(
        !commands.iter().any(|c| c.contains("vulncheck")),
        "{commands:?}"
    );
    // The call hierarchy: `total`'s caller.
    let items = h.ask::<CallHierarchyPrepare>(
        30,
        || CallHierarchyPrepareParams {
            text_document_position_params: position(&main, 15, 6),
            work_done_progress_params: no_progress(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let item: CallHierarchyItem = serde_json::from_value(items[0].clone()).unwrap();
    let incoming = h.ask::<CallHierarchyIncomingCalls>(
        30,
        || CallHierarchyIncomingCallsParams {
            item: item.clone(),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    assert_eq!(incoming[0]["from"]["name"], json!("main"), "{incoming}");
    // The type hierarchy (gopls answers it since v0.18): the square's
    // supertypes hold the interface, which the gutter's marks ask.
    let items = h.ask::<TypeHierarchyPrepare>(
        30,
        || TypeHierarchyPrepareParams {
            text_document_position_params: position(&main, 10, 6),
            work_done_progress_params: no_progress(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let item: TypeHierarchyItem = serde_json::from_value(items[0].clone()).unwrap();
    let supertypes = h.ask::<TypeHierarchySupertypes>(
        30,
        || TypeHierarchySupertypesParams {
            item: item.clone(),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    assert!(supertypes.to_string().contains("\"Shape\""), "{supertypes}");
    // The tree's candidates for the gutter's marks are the server's
    // positions: the interface's name and the method's receiver type.
    let (targets, via) = targets_of(
        weep_syntax::Language::Go,
        MAIN,
        crate::position::Encoding::Utf16,
    );
    assert_eq!(via, Some(weep_syntax::relations::SuperVia::Supertypes));
    let names: Vec<&str> = targets.iter().map(|(t, _)| t.name.as_str()).collect();
    assert_eq!(names, ["Shape", "Area", "Area"]);
    // The tree from its two ends (2026-12-24): a level with nothing in it
    // is `null`, the items carry no `data`, and on a method's name gopls
    // refuses ("not a type name").
    use crate::live::types::{self, File};
    let file = File {
        uri: main.clone(),
        text: MAIN,
        language: weep_syntax::Language::Go,
    };
    let square = types::prepare(&mut h, &main, Position::new(10, 6), 30);
    assert_eq!(square[0].kind, lsp_types::SymbolKind::CLASS);
    assert_eq!(square[0].data, None);
    assert!(types::subtypes(&mut h, &square[0]).is_empty());
    let above = types::supertypes(&mut h, &square[0]);
    assert_eq!(types::names(&above), ["Shape"]);
    assert_eq!(above[0].kind, lsp_types::SymbolKind::INTERFACE);
    assert!(types::supertypes(&mut h, &above[0]).is_empty());
    let below = types::subtypes(&mut h, &above[0]);
    assert_eq!(types::names(&below), ["Square"]);
    assert_eq!(below[0].selection.start, Position::new(10, 5));
    let id = h
        .client
        .request::<TypeHierarchyPrepare>(crate::hierarchy::type_prepare_params(
            main.clone(),
            types::spot(MAIN, "Area()", 0),
        ));
    assert!(h.response(id, 30).is_err());
    assert_eq!(
        types::below(&mut h, &file),
        [
            "Shape:5 Implemented main.go:10",
            "Area:6 Implemented main.go:13"
        ]
    );
    assert_eq!(
        types::above(&mut h, &file, std::slice::from_ref(&file)),
        ["Area:13 Implements main.go:6"]
    );
}

/// A `go.mod` gopls reads: a module required and not in the cache is said
/// missing, never fetched (`GOPROXY=off`); a module asking for a newer Go
/// than the one installed is said so, and no toolchain is fetched
/// (`GOTOOLCHAIN=local`). (Run under `strace -e connect`, the test's
/// processes connected nowhere, 2026-12-22.)
#[test]
fn gopls_reads_go_mod_and_fetches_nothing() {
    let broken = "module example.com/probe\n\ngo 1.22\n\nrequire example.com/nowhere v1.2.3\n";
    let uses = "package main\n\nimport _ \"example.com/nowhere/pkg\"\n";
    let fx = fixture_or_skip!(&[("go.mod", broken), ("main.go", MAIN), ("uses.go", uses)]);
    let mut h = started!(fx, json!({}));
    let go_mod = fx.uri("go.mod");
    let file = fx.uri("uses.go");
    open(&mut h, &file, uses);
    open(&mut h, &go_mod, broken);
    let mut said: Vec<String> = Vec::new();
    h.wait(90, |e| {
        if let Event::Diagnostics(p) = e {
            if same(&p.uri, &go_mod) || same(&p.uri, &file) {
                said.extend(p.diagnostics.iter().map(|d| d.message.clone()));
            }
        }
        said.iter().any(|m| m.contains("nowhere")).then_some(())
    });
    eprintln!("said: {said:?}");
    // gopls 0.22: "could not import example.com/nowhere/pkg (no required
    // module provides package …)", where an online `go` would have fetched it.
    assert!(
        said.iter()
            .any(|m| m.contains("could not import example.com/nowhere")),
        "{said:?}"
    );
    let cache = fx
        .dir
        .path()
        .join("go-home/modcache/cache/download/example.com");
    let left: Vec<String> = walk(&cache.join("nowhere"));
    eprintln!("left: {left:?}");
    assert!(
        left.iter()
            .all(|f| !f.ends_with(".zip") && !f.ends_with(".mod")),
        "{left:?}"
    );

    let newer = "module example.com/probe\n\ngo 1.99\n";
    let fx = fixture_or_skip!(&[("go.mod", newer), ("main.go", MAIN)]);
    let mut h = started!(fx, json!({}));
    let main = fx.uri("main.go");
    let go_mod = fx.uri("go.mod");
    open(&mut h, &main, MAIN);
    open(&mut h, &go_mod, newer);
    let mut said: Vec<String> = Vec::new();
    h.wait(90, |e| {
        if let Event::Diagnostics(p) = e {
            said.extend(p.diagnostics.iter().map(|d| d.message.clone()));
        }
        said.iter().any(|m| m.contains("1.99")).then_some(())
    });
    eprintln!("said: {said:?}");
    assert!(said.iter().any(|m| m.contains("1.99")), "{said:?}");
    let toolchains = fx
        .dir
        .path()
        .join("go-home/modcache/cache/download/golang.org/toolchain");
    assert!(!toolchains.exists());
}

/// One gopls a workspace serves two modules below it (no `go.work`): a
/// file of each is checked.
#[test]
fn one_gopls_serves_every_module_below_the_workspace() {
    let other = "package b\n\nfunc F() int { return \"no\" }\n";
    let fx = fixture_or_skip!(&[
        ("a/go.mod", "module example.com/a\n\ngo 1.22\n"),
        ("a/main.go", MAIN),
        ("b/go.mod", "module example.com/b\n\ngo 1.22\n"),
        ("b/b.go", other),
    ]);
    let mut h = started!(fx, json!({}));
    let a = fx.uri("a/main.go");
    let b = fx.uri("b/b.go");
    open(&mut h, &a, MAIN);
    open(&mut h, &b, other);
    let mut seen_a = false;
    let mut seen_b = false;
    h.wait(90, |e| {
        if let Event::Diagnostics(p) = e {
            if same(&p.uri, &a)
                && p.diagnostics
                    .iter()
                    .any(|d| d.message.contains("cannot use"))
            {
                seen_a = true;
            }
            if same(&p.uri, &b)
                && p.diagnostics
                    .iter()
                    .any(|d| d.message.contains("cannot use"))
            {
                seen_b = true;
            }
        }
        (seen_a && seen_b).then_some(())
    });
    assert!(seen_a && seen_b, "a: {seen_a}, b: {seen_b}");
}

/// A file whose imports want organising: one never used, one missing, and
/// the module's own package among the standard library's.
const IMPORTS: &str = "package main

import (
\t\"example.com/probe/lib\"
\t\"example.com/probe/other\"
\t\"fmt\"
\t\"os\"
)

func shout(s string) { fmt.Println(strings.ToUpper(s), lib.Name, other.Name) }
";

const OTHER: &str = "package other\n\n// Name is a name.\nconst Name = \"other\"\n";

const LIB: &str = "package lib\n\n// Name is a name.\nconst Name = \"lib\"\n";

/// Fleet's `go.imports` (`docs/go.md`, "Imports"): the "On reformat" row
/// `goimports` names gopls' code action, asked for as the app asks a
/// server's tool (`format_fix_all`: the whole text, `only` its kind, the
/// automatic trigger); its answer carries the edit. With goimports'
/// `-local` under `go.imports.params` (the row's `params`, gopls' `local`)
/// the imports under that prefix come last in a group of their own.
#[test]
fn gopls_organizes_imports_as_the_on_reformat_row_asks() {
    let files = [
        ("go.mod", GO_MOD),
        ("main.go", MAIN),
        ("imports.go", IMPORTS),
        ("lib/lib.go", LIB),
        ("other/other.go", OTHER),
    ];
    let row = weep_lang::formatters::formatter("goimports").unwrap();
    let weep_lang::formatters::Runs::Server { server, kind } = row.runs else {
        panic!("the row runs a server's code action");
    };
    assert_eq!(server, "gopls");
    let organized = |params: &[&str]| -> Option<String> {
        let fx = fixture(&files)?;
        let server_row = weep_lang::server(server).unwrap();
        let mut command = servers::find(server_row, &fx.root, None).ok()?;
        command.env.extend(fx.scratch_env());
        let mut config = servers::config(server_row, &serde_json::Map::new());
        for (setting, value) in row.server_params(params) {
            config[setting] = value.into();
        }
        let mut h = Harness::start_command(&command, &fx.root, config, Vec::new());
        let uri = fx.uri("imports.go");
        open(&mut h, &uri, IMPORTS);
        diagnostics(&mut h, &uri, 90, |d| {
            d.iter().any(|d| d.message.contains("strings"))
        });
        let actions = h.ask::<CodeActionRequest>(
            30,
            || CodeActionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                range: Range::new(Position::new(0, 0), Position::new(9, 0)),
                context: CodeActionContext {
                    diagnostics: Vec::new(),
                    only: Some(vec![lsp_types::CodeActionKind::from(kind.to_string())]),
                    trigger_kind: Some(lsp_types::CodeActionTriggerKind::AUTOMATIC),
                },
                work_done_progress_params: no_progress(),
                partial_result_params: Default::default(),
            },
            |v| v.as_array().is_some_and(|a| !a.is_empty()),
        );
        let action = actions
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["kind"] == kind)
            .unwrap_or_else(|| panic!("no {kind} action: {actions}"));
        // The edit comes with the action (no `codeAction/resolve`), as
        // versioned document changes of the one file.
        let changes = action["edit"]["documentChanges"]
            .as_array()
            .unwrap_or_else(|| panic!("no edit: {action}"));
        assert_eq!(changes.len(), 1, "{action}");
        assert!(changes[0]["textDocument"]["uri"]
            .as_str()
            .unwrap()
            .ends_with("/imports.go"));
        Some(apply(IMPORTS, &changes[0]["edits"]))
    };
    let Some(plain) = organized(&[]) else {
        eprintln!("skipped: no go or gopls on PATH");
        return;
    };
    // `os` went, `strings` came; goimports' groups: the standard
    // library's, then the others.
    let std = "import (\n\t\"fmt\"\n\t\"strings\"\n\n";
    let both = "\t\"example.com/probe/lib\"\n\t\"example.com/probe/other\"\n)";
    assert!(plain.contains(&format!("{std}{both}")), "{plain}");
    let local = organized(&["-local", "example.com/probe/lib"]).unwrap();
    let apart = "\t\"example.com/probe/other\"\n\n\t\"example.com/probe/lib\"\n)";
    assert!(local.contains(&format!("{std}{apart}")), "{local}");
}

fn labels(items: &Value) -> Vec<String> {
    let list = items
        .get("items")
        .and_then(Value::as_array)
        .or_else(|| items.as_array());
    list.into_iter()
        .flatten()
        .filter_map(|i| i["label"].as_str().map(str::to_string))
        .collect()
}

/// `text` with a server's text edits made (ASCII text: a column is a byte).
fn apply(text: &str, edits: &Value) -> String {
    let lines: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let at = |p: &Value| {
        lines[p["line"].as_u64().unwrap() as usize] + p["character"].as_u64().unwrap() as usize
    };
    let mut edits: Vec<(usize, usize, String)> = edits
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                at(&e["range"]["start"]),
                at(&e["range"]["end"]),
                e["newText"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    edits.sort_by_key(|e| std::cmp::Reverse(e.0));
    let mut out = text.to_string();
    for (start, end, new) in edits {
        out.replace_range(start..end, &new);
    }
    out
}

/// The files under `dir`, relative to it.
fn walk(dir: &std::path::Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p.strip_prefix(dir).unwrap().display().to_string());
            }
        }
    }
    out
}

/// The files gopls is told of (`docs/go.md`, "The files gopls is told
/// of"): it registers its watchers, watches nothing itself, and takes what
/// another program did to a source file, a `go.mod` and a `go.work` from
/// the notification; no question about vulnerabilities comes with it.
#[test]
fn gopls_follows_the_files_it_is_told_of() {
    const USES: &str = "package main

import \"example.com/lib\"

func main() {
\tprintln(extra(2), lib.One())
}
";
    const EXTRA: &str = "package main\n\nfunc extra(x int) int { return x * 2 }\n";
    let fx = fixture_or_skip!(&[
        ("go.mod", GO_MOD),
        ("main.go", USES),
        ("lib/go.mod", "module example.com/lib\n\ngo 1.22\n"),
        ("lib/lib.go", "package lib\n\nfunc One() int { return 1 }\n"),
    ]);
    let mut h = started!(fx, json!({}));
    let main = fx.uri("main.go");
    open(&mut h, &main, USES);
    let error = |d: &[Diagnostic], text: &str| d.iter().any(|d| d.message.contains(text));
    let (extra, lib) = ("undefined: extra", "could not import example.com/lib");
    assert!(!diagnostics(&mut h, &main, 60, |d| error(d, extra) && error(d, lib)).is_empty());
    h.settle(1);
    let watchers: Vec<String> = h
        .client
        .file_watchers()
        .map(|w| serde_json::to_string(w).unwrap())
        .collect();
    // 0.25.0 names `vet` after them.
    assert!(
        watchers.iter().any(|w| w.contains("**/*.{go,mod,sum,work")),
        "{watchers:?}"
    );
    #[cfg(target_os = "linux")]
    assert_eq!(crate::live::inotify_watches(h.client.pid()), 0);

    let published = |h: &mut Harness, what: &str, has_extra: bool, has_lib: bool| {
        let found = h.wait(30, |e| match e {
            Event::Diagnostics(p) if same(&p.uri, &main) => {
                (error(&p.diagnostics, extra) == has_extra && error(&p.diagnostics, lib) == has_lib)
                    .then_some(())
            }
            _ => None,
        });
        assert!(found.is_some(), "{what}");
        h.settle(1);
    };
    let at = |name: &str| fx.root.join(name);
    let write = |name: &str, text: &str| std::fs::write(at(name), text).unwrap();
    write("extra.go", EXTRA);
    tell(&mut h, &[(&at("extra.go"), 1)]);
    published(&mut h, "created", false, true);
    write("extra.go", &EXTRA.replace("extra", "other"));
    tell(&mut h, &[(&at("extra.go"), 2)]);
    published(&mut h, "changed", true, true);
    write("extra.go", EXTRA);
    tell(&mut h, &[(&at("extra.go"), 2)]);
    published(&mut h, "changed back", false, true);
    let required =
        format!("{GO_MOD}\nrequire example.com/lib v0.0.0\n\nreplace example.com/lib => ./lib\n");
    write("go.mod", &required);
    tell(&mut h, &[(&at("go.mod"), 2)]);
    published(&mut h, "go.mod", false, false);
    write("go.mod", GO_MOD);
    tell(&mut h, &[(&at("go.mod"), 2)]);
    published(&mut h, "go.mod back", false, true);
    write("go.work", "go 1.22\n\nuse .\nuse ./lib\n");
    tell(&mut h, &[(&at("go.work"), 1)]);
    published(&mut h, "go.work", false, false);
    std::fs::remove_file(at("extra.go")).unwrap();
    tell(&mut h, &[(&at("extra.go"), 3)]);
    published(&mut h, "deleted", true, false);
    assert!(
        !format!("{:?}", h.events).contains("govulncheck"),
        "asked about vulnerabilities"
    );
}
