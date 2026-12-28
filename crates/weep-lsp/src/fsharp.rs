//! The C# and F# pack's rung 1 for F# against the real FsAutoComplete
//! (`docs/csharp.md`, "Rung 1: F#'s server"): its row started as the app
//! starts it, its state folder in a scratch cache, on a project of two
//! files and a script, restored offline beforehand.
//!
//! Skipped with a message without `fsautocomplete` or `dotnet` on `PATH`
//! (`nix-shell -p fsautocomplete fantomas dotnet-sdk_10` supplies them),
//! or when the fixture's restore fails. Nothing reaches the network: the
//! fixture's `nuget.config` clears every package source, and FSharp.Core
//! comes from the SDK's own `library-packs` folder. Each run wants a
//! scratch `HOME`, `DOTNET_CLI_HOME` and `NUGET_PACKAGES`,
//! `DOTNET_CLI_TELEMETRY_OPTOUT=1`, `DOTNET_NOLOGO=1`, and a short
//! `TMPDIR` (.NET's pipes are sockets there, 108 bytes at most).

use crate::client::{no_progress, text_position, Event};
use crate::live::Harness;
use crate::servers;
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{
    CodeActionRequest, Completion, Formatting, GotoDefinition, HoverRequest, InlayHintRequest,
    Rename, SemanticTokensFullRequest,
};
use lsp_types::{
    CodeActionContext, CodeActionParams, CompletionParams, Diagnostic, DidOpenTextDocumentParams,
    DocumentFormattingParams, FormattingOptions, GotoDefinitionParams, HoverParams,
    InlayHintParams, Position, Range, RenameParams, SemanticTokensParams, TextDocumentIdentifier,
    TextDocumentItem, Uri,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The F# file of rung 0, whose colours were measured against Fleet
/// (`crates/weep-syntax/tests/dotnet.rs`, `docs/fleet-probe.md`, "C# and
/// F#: the colours of a file").
const SHAPES_FS: &str = r#"/// Shapes and their areas.
module App.Shapes

open System
open System.Collections.Generic

// A comment
(* A block comment *)
[<Literal>]
let Limit = 10

let mutable count = 0

type Color =
    | Red
    | Green of int
    | Blue

type Point = { X: int; Y: float }

type Shape(width: int, name: string) =
    inherit Object()
    member this.Width = width
    member val Name = name with get, set
    abstract member Area: unit -> float
    default this.Area() = float width * 2.5 + 0x1F
    static member Make(w) = Shape(w, "s")
    interface IDisposable with
        member _.Dispose() = ()

type IDrawable =
    abstract Draw: unit -> unit

exception ShapeError of string

let area (shape: Shape) : float = shape.Area()

let rec fact n = if n <= 1 then 1 else n * fact (n - 1)

let describe color =
    match color with
    | Red -> "red"
    | Green n when n > 0 -> sprintf "green %d" n
    | _ -> $"other {color}\n"

let fetch url =
    async {
        let! data = Async.Sleep 10
        use stream = new IO.MemoryStream()
        for i in 1 .. 10 do
            printfn "item %d: %A" i data
        while count < Limit do
            count <- count + 1
        try
            return Some 'c'
        with
        | :? ArgumentException as e -> return None
    }

let numbers = [ 1; 2; 3 ] |> List.map (fun x -> x * 2) |> List.filter (fun x -> x > 2)
let flags = (true, false, null, @"raw\d", """raw""", 2.5f, 1000L)

module Inner =
    let helper () = ignore ()

// TODO: more
[<EntryPoint>]
let main argv =
    printfn "%A" (area (Shape(1, "s")), Red)
    0
"#;

const PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net10.0</TargetFramework>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="Lib.fs" />
    <Compile Include="Shapes.fs" />
    <Compile Include="Program.fs" />
  </ItemGroup>
</Project>
"#;

/// No package source: the restore finds FSharp.Core in the SDK's own
/// folder or fails, never asking nuget.org.
const NUGET_CONFIG: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <packageSources>
    <clear />
  </packageSources>
</configuration>
"#;

const LIB: &str = "module Lib

/// Adds two numbers.
let add (a: int) (b: int) = a + b
";

/// Line 6 names a value that is not there (FS0039), one letter off.
const PROGRAM: &str = "module Program

[<EntryPoint>]
let main _ =
    let total = Lib.add 1 2
    let wrong = totl + 1
    printfn \"%d\" total
    0
";

/// A script with no project.
const SCRIPT: &str = "let twice x = x * 2

let four = twice 2
";

/// What Fantomas changes: the spaces.
const MESSY: &str = "module Messy\n\nlet   x=1\nlet f   a  = a+1\n";

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
    cache: PathBuf,
    lib: Uri,
    program: Uri,
    script: Uri,
}

/// The workspace, restored offline. `None` (with why) without `dotnet`
/// or when the restore fails.
fn fixture() -> Result<Fixture, String> {
    let dotnet = servers::find_on_path("dotnet").ok_or("no dotnet on PATH")?;
    let dir = tempfile::tempdir().unwrap();
    let base = resolved(dir.path());
    let root = base.join("ws");
    let app = root.join("App");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(root.join("nuget.config"), NUGET_CONFIG).unwrap();
    std::fs::write(app.join("App.fsproj"), PROJECT).unwrap();
    std::fs::write(app.join("Lib.fs"), LIB).unwrap();
    std::fs::write(app.join("Shapes.fs"), SHAPES_FS).unwrap();
    std::fs::write(app.join("Program.fs"), PROGRAM).unwrap();
    std::fs::write(root.join("script.fsx"), SCRIPT).unwrap();
    std::fs::write(app.join("Messy.fs"), MESSY).unwrap();
    let restore = std::process::Command::new(dotnet)
        .args(["restore", "App/App.fsproj"])
        .current_dir(&root)
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .output()
        .map_err(|e| format!("dotnet restore: {e}"))?;
    if !restore.status.success() {
        return Err(format!(
            "the offline restore failed: {}",
            String::from_utf8_lossy(&restore.stdout)
        ));
    }
    let uri = |p: PathBuf| crate::uri(&p).unwrap();
    Ok(Fixture {
        cache: base.join("cache"),
        lib: uri(app.join("Lib.fs")),
        program: uri(app.join("Program.fs")),
        script: uri(root.join("script.fsx")),
        root,
        _dir: dir,
    })
}

/// FsAutoComplete as the app starts it, ready, or why not.
fn start(fx: &Fixture) -> Result<Harness, String> {
    start_with(fx, &serde_json::Map::new())
}

/// The same with the user's `settings`.
fn start_with(fx: &Fixture, settings: &serde_json::Map<String, Value>) -> Result<Harness, String> {
    let row = weep_lang::server("fsautocomplete").unwrap();
    let mut command = servers::find(row, &fx.root, None).map_err(|m| m.summary())?;
    command.set_state_folder(&fx.cache, &fx.root);
    // WEEP's .NET environment comes with the row (`environment = "dotnet"`).
    let opted_out = |(name, value): &(String, Option<String>)| {
        name == "DOTNET_CLI_TELEMETRY_OPTOUT" && value.as_deref() == Some("1")
    };
    assert!(command.env.iter().any(opted_out), "{:?}", command.env);
    let (config, sections) = servers::trusted(row, settings, settings);
    command.set_proxy_env(&sections);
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

fn diagnostics(
    h: &mut Harness,
    uri: &Uri,
    secs: u64,
    good: impl Fn(&[Diagnostic]) -> bool,
) -> Vec<Diagnostic> {
    h.wait(secs, |e| match e {
        Event::Diagnostics(p)
            if crate::live::same_document(&p.uri, uri) && good(&p.diagnostics) =>
        {
            Some(p.diagnostics.clone())
        }
        _ => None,
    })
    .unwrap_or_default()
}

/// The fixture and the server, or the reason the test is skipped.
fn ready() -> Option<(Fixture, Harness)> {
    let fx = match fixture() {
        Ok(fx) => fx,
        Err(why) => {
            eprintln!("skipped: {why}");
            return None;
        }
    };
    match start(&fx) {
        Ok(h) => Some((fx, h)),
        Err(why) => {
            eprintln!("skipped: {why}");
            None
        }
    }
}

/// The text of every answer's `newText`, by file name.
fn edited_files(edit: &Value) -> Vec<String> {
    let mut files: Vec<String> = edit["changes"]
        .as_object()
        .map(|m| m.keys().cloned().collect())
        .unwrap_or_default();
    if let Some(changes) = edit["documentChanges"].as_array() {
        files.extend(
            changes
                .iter()
                .filter_map(|c| c["textDocument"]["uri"].as_str().map(str::to_string)),
        );
    }
    let mut names: Vec<String> = files
        .iter()
        .filter_map(|f| f.rsplit('/').next().map(str::to_string))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// The workspace's own entries, `obj` and `bin` (the restore's and the
/// build's) left out: what a server would have written into the project.
fn entries(root: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![root.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "obj" || name == "bin" {
                continue;
            }
            if path.is_dir() {
                folders.push(path.clone());
            }
            found.push(path.strip_prefix(root).unwrap().display().to_string());
        }
    }
    found.sort();
    found
}

/// FsAutoComplete loads the project by itself (`AutomaticWorkspaceInit`)
/// and serves its files: diagnostics pushed, hover, completion, go to
/// definition across files, rename, code actions, inlay hints; it says
/// its workspace's loading and the tests it detects in its own
/// notifications; its state goes into the folder given, and nothing into
/// the project.
#[test]
fn fsautocomplete_serves_a_project() {
    let Some((fx, mut h)) = ready() else {
        return;
    };
    let before = entries(&fx.root);
    open(&mut h, &fx.program, PROGRAM);
    // FS0039 (sent as the number 39) on line 6: `totl` is not defined.
    let found = diagnostics(&mut h, &fx.program, 120, |d| !d.is_empty());
    let undefined: Vec<Diagnostic> = found
        .iter()
        .filter(|d| {
            d.range.start.line == 5
                && d.code == Some(lsp_types::NumberOrString::Number(39))
                && d.source.as_deref() == Some("F# Compiler")
        })
        .cloned()
        .collect();
    assert_eq!(undefined.len(), 1, "{found:#?}");
    // The workspace's loading and the tests found, in its own words.
    let mine: Vec<&str> = h
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Notification { method, .. } => Some(method.as_str()),
            _ => None,
        })
        .collect();
    assert!(mine.contains(&"fsharp/notifyWorkspace"), "{mine:?}");
    // Its loading as progress, which the status bar shows.
    assert!(
        h.events.iter().any(|e| matches!(
            e,
            Event::Progress { title, .. } if title.starts_with("Loading")
        )),
        "no loading progress"
    );
    assert!(mine.contains(&"fsharp/testDetected"), "{mine:?}");
    // Hover on `Lib.add`: its signature and its doc comment.
    let at_add = || text_position(fx.program.clone(), 4, 21);
    let hover = h.ask::<HoverRequest>(
        30,
        || HoverParams {
            text_document_position_params: at_add(),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    let hover = hover.to_string();
    assert!(hover.contains("add") && hover.contains("int"), "{hover}");
    assert!(hover.contains("Adds two numbers"), "{hover}");
    // Completion after `Lib.`.
    let items = h.ask::<Completion>(
        30,
        || CompletionParams {
            text_document_position: text_position(fx.program.clone(), 4, 20),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: None,
        },
        |v| !v.is_null(),
    );
    let items = items.get("items").unwrap_or(&items).clone();
    let labels: Vec<&str> = items
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|i| i["label"].as_str())
        .collect();
    assert!(labels.contains(&"add"), "{labels:?}");
    // Go to definition: into Lib.fs, the line `add` is declared on.
    let definition = h.ask::<GotoDefinition>(
        30,
        || GotoDefinitionParams {
            text_document_position_params: at_add(),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| !v.is_null(),
    );
    let target = definition.get(0).unwrap_or(&definition);
    // By the file named (`file:///c%3A/…` on Windows to WEEP's `c:`).
    let named: Option<Uri> = target["uri"].as_str().and_then(|u| u.parse().ok());
    assert!(
        named.is_some_and(|u| crate::live::same_document(&u, &fx.lib)),
        "{definition}"
    );
    assert_eq!(target["range"]["start"]["line"], 3, "{definition}");
    // Rename `add` to `plus`: both files change.
    let edit = h.ask::<Rename>(
        30,
        || RenameParams {
            text_document_position: at_add(),
            new_name: "plus".into(),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert_eq!(edited_files(&edit), ["Lib.fs", "Program.fs"], "{edit}");
    assert!(edit.to_string().contains("\"plus\""), "{edit}");
    // Code actions on the undefined name, as the app asks (Alt+Enter).
    let actions = h.ask::<CodeActionRequest>(
        30,
        || CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: fx.program.clone(),
            },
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
    let titles: Vec<&str> = actions
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["title"].as_str())
        .collect();
    assert!(titles.contains(&"Replace with 'total'"), "{titles:?}");
    // Inlay hints: `total`'s type.
    let hints = h.ask::<InlayHintRequest>(
        30,
        || InlayHintParams {
            text_document: TextDocumentIdentifier {
                uri: fx.program.clone(),
            },
            range: Range::new(Position::new(0, 0), Position::new(8, 0)),
            work_done_progress_params: no_progress(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let hints: Vec<lsp_types::InlayHint> = serde_json::from_value(hints).unwrap();
    let index = crate::edits::LineIndex::new(PROGRAM);
    let hints = crate::inlay::hints(hints, &index, h.client.encoding());
    let total = PROGRAM.find("total").unwrap() + "total".len();
    assert!(
        hints
            .iter()
            .any(|hint| hint.offset == total && hint.label.contains("int")),
        "{hints:#?}"
    );
    // Its state in the folder WEEP gave it, nothing in the project.
    let row = weep_lang::server("fsautocomplete").unwrap();
    let state = servers::state_folder(&fx.cache, row, &fx.root);
    assert!(state.is_dir(), "{}", state.display());
    assert_eq!(entries(&fx.root), before);
}

/// A script with no project is read as F# Interactive reads it, on the
/// SDK's own references.
#[test]
fn a_script_needs_no_project() {
    let Some((fx, mut h)) = ready() else {
        return;
    };
    open(&mut h, &fx.script, SCRIPT);
    let hover = h.ask::<HoverRequest>(
        60,
        || HoverParams {
            text_document_position_params: text_position(fx.script.clone(), 2, 12),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert!(hover.to_string().contains("twice"), "{hover}");
    assert!(hover.to_string().contains("int"), "{hover}");
    let found = h.wait(60, |e| match e {
        Event::Diagnostics(p) if crate::live::same_document(&p.uri, &fx.script) => {
            Some(p.diagnostics.clone())
        }
        _ => None,
    });
    let errors: Vec<Diagnostic> = found
        .expect("nothing published for the script")
        .into_iter()
        .filter(|d| d.severity == Some(lsp_types::DiagnosticSeverity::ERROR))
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
}

/// Its semantic tokens paint over none of the colours the grammar gives
/// rung 0's file as Fleet does: of every token sent, only a mutable
/// value's underline paints (the row's `semantic_keys`).
#[test]
fn semantic_tokens_leave_the_grammars_colours() {
    let Some((fx, mut h)) = ready() else {
        return;
    };
    let shapes = crate::uri(&fx.root.join("App/Shapes.fs")).unwrap();
    open(&mut h, &shapes, SHAPES_FS);
    let tokens = h.ask::<SemanticTokensFullRequest>(
        60,
        || SemanticTokensParams {
            text_document: TextDocumentIdentifier {
                uri: shapes.clone(),
            },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v["data"].as_array().is_some_and(|d| d.len() > 100),
    );
    let tokens: lsp_types::SemanticTokens = serde_json::from_value(tokens).unwrap();
    let legend = h.client.semantic_tokens_legend().cloned().unwrap();
    let row = weep_lang::server("fsautocomplete");
    let decoded = crate::semantic::decode(&tokens.data, &legend);
    // Without the row's rules they would: a function's declaration as a
    // call, a namespace as a plain name.
    let common: Vec<_> = decoded
        .iter()
        .filter_map(|t| crate::semantic::fleet_attribute(&t.kind, &t.modifiers))
        .collect();
    assert!(common.contains(&"identifier.function.call"), "{common:?}");
    let painted: Vec<(String, &str)> = decoded
        .iter()
        .filter_map(|t| {
            let key = crate::semantic::server_attribute(row, &t.kind, &t.modifiers)?;
            let line = SHAPES_FS.lines().nth(t.line as usize)?;
            let text = line.chars().skip(t.start as usize).take(t.len as usize);
            Some((text.collect(), key))
        })
        .collect();
    let count = ("count".to_string(), "identifier.variable.mutable");
    assert_eq!(
        painted,
        [count.clone(), count.clone(), count.clone(), count]
    );
}

/// Reformat Code reaches Fantomas through the server's formatting.
/// Skipped without `fantomas` on `PATH`.
#[test]
fn fantomas_formats_through_the_server() {
    if servers::find_on_path("fantomas").is_none() {
        eprintln!("skipped: no fantomas on PATH");
        return;
    }
    let Some((fx, mut h)) = ready() else {
        return;
    };
    let messy = crate::uri(&fx.root.join("App/Messy.fs")).unwrap();
    open(&mut h, &messy, MESSY);
    let edits = h.ask::<Formatting>(
        60,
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
    assert!(new_text.contains("let x = 1"), "{edits}");
    assert!(new_text.contains("let f a = a + 1"), "{edits}");
}

/// Without Fantomas anywhere the server looks (the project's tools, the
/// global ones, `PATH`), its question offering to install it is said as
/// a message in the row's words, and none of its answers is taken:
/// nothing is installed.
#[test]
fn a_missing_fantomas_is_said_and_never_installed() {
    let Some(fx) = fixture().map_err(|why| eprintln!("skipped: {why}")).ok() else {
        return;
    };
    let row = weep_lang::server("fsautocomplete").unwrap();
    let mut command = match servers::find(row, &fx.root, None) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return;
        }
    };
    command.set_state_folder(&fx.cache, &fx.root);
    // `PATH` without the folders that hold a `fantomas` (on Windows
    // `fantomas.exe`, or a `.cmd` shim).
    let path = std::env::var_os("PATH").unwrap_or_default();
    let kept: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|dir| {
            ["fantomas", "fantomas.exe", "fantomas.cmd"]
                .iter()
                .all(|name| !dir.join(name).exists())
        })
        .collect();
    let path = std::env::join_paths(kept).unwrap();
    command
        .env
        .push(("PATH".into(), Some(path.to_string_lossy().into())));
    let settings = serde_json::Map::new();
    let mut h = Harness::start_command(
        &command,
        &fx.root,
        servers::config(row, &settings),
        servers::sections(row, &settings),
    );
    let messy = crate::uri(&fx.root.join("App/Messy.fs")).unwrap();
    open(&mut h, &messy, MESSY);
    let id = h.client.request::<Formatting>(DocumentFormattingParams {
        text_document: TextDocumentIdentifier { uri: messy.clone() },
        options: FormattingOptions {
            tab_size: 4,
            insert_spaces: true,
            ..Default::default()
        },
        work_done_progress_params: no_progress(),
    });
    let answer = h.response(id, 60);
    let said = h.wait(30, |e| match e {
        Event::Message { text, .. } => Some(text.clone()),
        _ => None,
    });
    let said = said.unwrap_or_else(|| panic!("nothing said; formatting answered {answer:?}"));
    assert!(
        row.messages.iter().any(|m| said.starts_with(m.starts)),
        "{said}"
    );
    h.settle(3);
    assert!(
        !fx.root.join(".config").exists(),
        "a tool manifest was made"
    );
    let home_tools = weep_toolchain::home().map(|home| home.join(".dotnet").join("tools"));
    assert!(
        home_tools.is_none_or(|tools| ["fantomas", "fantomas.exe"]
            .iter()
            .all(|n| !tools.join(n).exists())),
        "fantomas was installed globally"
    );
}

/// A script's `#r "nuget: ..."` is restored by the server as soon as the
/// script is read; its process's proxy is the dead one (the row's `http`
/// section), so nuget.org is never reached: the restore fails at the
/// proxy and says so. The script sits outside the fixture, whose
/// `nuget.config` would name no source at all.
#[test]
fn a_scripts_package_reference_meets_the_dead_proxy() {
    let Some((fx, mut h)) = ready() else {
        return;
    };
    let other = fx.root.with_file_name("other");
    std::fs::create_dir_all(&other).unwrap();
    let file = other.join("packages.fsx");
    let text = "#r \"nuget: Newtonsoft.Json\"\nlet x = 1\n";
    std::fs::write(&file, text).unwrap();
    let uri = crate::uri(&file).unwrap();
    open(&mut h, &uri, text);
    let found = h.wait(120, |e| match e {
        Event::Diagnostics(p)
            if crate::live::same_document(&p.uri, &uri) && !p.diagnostics.is_empty() =>
        {
            Some(p.diagnostics.clone())
        }
        _ => None,
    });
    let found = found.expect("nothing said of the package reference");
    assert!(
        found.iter().any(|d| d.message.contains("127.0.0.1:9")),
        "{found:#?}"
    );
}

/// The user's `weep.fsautocomplete.*` keys reach it as its `FSharp`
/// settings: with the type annotations off, `total` has no hint.
#[test]
fn its_settings_reach_it() {
    let fx = match fixture() {
        Ok(fx) => fx,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    let key = "weep.fsautocomplete.inlayHints.typeAnnotations";
    let settings = serde_json::Map::from_iter([(key.to_string(), Value::Bool(false))]);
    let mut h = match start_with(&fx, &settings) {
        Ok(h) => h,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    open(&mut h, &fx.program, PROGRAM);
    let _ = diagnostics(&mut h, &fx.program, 120, |d| !d.is_empty());
    let id = h.client.request::<InlayHintRequest>(InlayHintParams {
        text_document: TextDocumentIdentifier {
            uri: fx.program.clone(),
        },
        range: Range::new(Position::new(0, 0), Position::new(8, 0)),
        work_done_progress_params: no_progress(),
    });
    let hints = h.response(id, 60).unwrap();
    let hints: Vec<lsp_types::InlayHint> = serde_json::from_value(hints).unwrap_or_default();
    let index = crate::edits::LineIndex::new(PROGRAM);
    let hints = crate::inlay::hints(hints, &index, h.client.encoding());
    let total = PROGRAM.find("total").unwrap() + "total".len();
    assert!(!hints.iter().any(|hint| hint.offset == total), "{hints:#?}");
}

/// A project that was never restored: the server loads it without its
/// packages and says nothing of it, so the row's `project_said` reads its
/// `fsharp/notifyWorkspace`. The restored one is not said, from the same
/// notification.
#[test]
fn a_project_loaded_without_its_restore_is_said() {
    let Some(fx) = fixture().map_err(|why| eprintln!("skipped: {why}")).ok() else {
        return;
    };
    let row = weep_lang::server("fsautocomplete").unwrap();
    let project = fx.root.join("App").join("App.fsproj");
    for restored in [true, false] {
        if !restored {
            std::fs::remove_dir_all(fx.root.join("App").join("obj")).unwrap();
        }
        let mut h = match start(&fx) {
            Ok(h) => h,
            Err(why) => {
                eprintln!("skipped: {why}");
                return;
            }
        };
        open(&mut h, &fx.program, PROGRAM);
        // The loaded project's notification, then what the row makes of it.
        let said = h
            .wait(120, |e| match e {
                Event::Notification { method, params } => {
                    let loaded = row.project_said.as_ref().unwrap();
                    let content = params.get(loaded.content)?.as_str()?;
                    let message: Value = serde_json::from_str(content).ok()?;
                    (message.get("Kind")?.as_str()? == "project").then(|| {
                        servers::project_said(row, method, params, &fx.root, &|p| !p.exists())
                    })
                }
                _ => None,
            })
            .expect("the project's own notification");
        match said {
            None => assert!(restored, "an unrestored project was not said"),
            Some((path, says)) => {
                assert!(!restored, "{says}");
                assert_eq!(path, project);
                assert!(says.contains("App.fsproj is not restored: "), "{says}");
            }
        }
    }
}

/// A folder as the .NET tools name it: links resolved (macOS's temporary
/// folder sits behind one), without the `\\?\` Windows resolves to, which
/// MSBuild takes for a relative path (`MSB4019` on `\\%3f\C:\…`).
fn resolved(dir: &std::path::Path) -> std::path::PathBuf {
    let path = std::fs::canonicalize(dir).unwrap();
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => std::path::PathBuf::from(plain),
        None => path,
    }
}
