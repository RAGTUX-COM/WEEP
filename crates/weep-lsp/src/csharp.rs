//! The C# and F# pack's rung 1 against the real servers (`docs/csharp.md`,
//! "Rung 1: C#'s server"): C#'s row started as the app starts it, on a
//! project that needs no network (no package), never restored: roslyn-ls
//! (found as the row finds it, `roslyn-language-server` or nixpkgs'
//! `Microsoft.CodeAnalysis.LanguageServer`) and csharp-ls (the row's third
//! program, started alone), each on the same requests, and what each
//! lacks said by the assertions.
//!
//! Skipped with a message without a server or `dotnet` (`nix-shell -p
//! roslyn-ls csharp-ls dotnet-sdk_10` supplies them). Each run has a
//! scratch `HOME`, `DOTNET_CLI_HOME` and `NUGET_PACKAGES`, and a short
//! `TMPDIR` (.NET's pipes are sockets there, 108 bytes at most).

use crate::client::{no_progress, text_position, Event};
use crate::live::Harness;
use crate::servers;
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{
    CodeActionRequest, Completion, GotoDefinition, GotoImplementation, HoverRequest,
    InlayHintRequest, Rename, SemanticTokensFullRequest,
};
use lsp_types::{
    CodeActionContext, CodeActionParams, CompletionParams, Diagnostic, DidOpenTextDocumentParams,
    GotoDefinitionParams, HoverParams, InlayHintParams, Position, Range, RenameParams,
    SemanticTokensParams, TextDocumentIdentifier, TextDocumentItem, Uri,
};
use serde_json::Value;
use std::path::PathBuf;

/// The project's one file: a compiler error (`Missing`, CS0103), a value
/// never read (CS0219 and Roslyn's IDE0059), a local whose type could be
/// concrete (CA1859), a call into the runtime's metadata (`WriteLine`),
/// and a regular expression's source generator (`Word`).
const PROGRAM: &str = r#"using System.Text.RegularExpressions;

namespace Probe;

public interface IShape
{
    double Area();
}

public class Circle : IShape
{
    private readonly double radius;

    public Circle(double radius)
    {
        this.radius = radius;
    }

    public double Area() => Math.PI * radius * radius;
}

public static partial class Program
{
    [GeneratedRegex("^[a-z]+$")]
    private static partial Regex Word();

    public static int Main(string[] args)
    {
        int unused = 4;
        IShape shape = new Circle(2.0);
        var text = shape.Area().ToString();
        Console.WriteLine(text);
        Console.WriteLine(Word().IsMatch(text));
        return Missing();
    }
}
"#;

/// No package, so nothing to fetch: the SDK's own reference packs.
const PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net10.0</TargetFramework>
    <Nullable>enable</Nullable>
    <ImplicitUsings>enable</ImplicitUsings>
  </PropertyGroup>
</Project>
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    /// The workspace, `Probe` (the namespace's name, so IDE0130 is quiet).
    root: PathBuf,
    /// The servers' `TMPDIR`.
    temp: PathBuf,
    home: PathBuf,
    program: Uri,
}

/// The fixture under `/tmp` (short paths), or `None` without `dotnet`.
fn fixture() -> Option<Fixture> {
    servers::find_on_path("dotnet")?;
    // Windows has no `/tmp` and no socket limit to keep under: its own
    // temporary folder.
    let short = if cfg!(windows) {
        std::env::temp_dir()
    } else {
        PathBuf::from("/tmp")
    };
    let dir = tempfile::Builder::new()
        .prefix("wcs")
        .tempdir_in(short)
        .unwrap();
    let base = resolved(dir.path());
    let root = base.join("Probe");
    let temp = base.join("t");
    let home = base.join("h");
    for d in [&root, &temp, &home] {
        std::fs::create_dir_all(d).unwrap();
    }
    std::fs::write(root.join("Probe.csproj"), PROJECT).unwrap();
    let file = root.join("Program.cs");
    std::fs::write(&file, PROGRAM).unwrap();
    let program = crate::uri(&file).unwrap();
    Some(Fixture {
        _dir: dir,
        root,
        temp,
        home,
        program,
    })
}

impl Fixture {
    /// `command` with the scratch folders in its environment.
    fn scratch(&self, command: &mut crate::ServerCommand) {
        let home = self.home.display().to_string();
        // .NET's temporary folder is `TMPDIR` on Unix, `TMP` (else
        // `TEMP`) on Windows.
        let temp_vars: &[&str] = if cfg!(windows) {
            &["TMP", "TEMP"]
        } else {
            &["TMPDIR"]
        };
        let mut vars = vec![
            ("HOME", home.clone()),
            ("DOTNET_CLI_HOME", home.clone()),
            ("NUGET_PACKAGES", format!("{home}/nuget")),
        ];
        for var in temp_vars {
            vars.push((*var, self.temp.display().to_string()));
        }
        command
            .env
            .retain(|(k, _)| !vars.iter().any(|(v, _)| v == k));
        for (k, v) in vars {
            command.env.push((k.to_string(), Some(v)));
        }
    }

    /// The row's server as the app starts it: the first of its programs
    /// found, or the one named.
    fn start(&self, only: Option<&str>) -> Result<(Harness, String), String> {
        let row = weep_lang::server("roslyn").unwrap();
        let mut command = match only {
            None => servers::find(row, &self.root, None).map_err(|m| m.summary())?,
            Some(name) => {
                let program = row.programs.iter().find(|p| p.name == name).unwrap();
                crate::ServerCommand {
                    name: row.name.into(),
                    program: servers::find_on_path(name).ok_or(format!("no {name} on PATH"))?,
                    args: program.args.iter().map(|a| a.to_string()).collect(),
                    row: Some(row),
                    init_patch: None,
                    env: servers::row_environment(row, None),
                }
            }
        };
        self.scratch(&mut command);
        command.settle_subcommand();
        // Without Windows' `.exe` or `.cmd`: the tests go by it.
        let name = command
            .program
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let settings = serde_json::Map::new();
        let mut h = Harness::start_command(
            &command,
            &self.root,
            servers::config(row, &settings),
            servers::sections(row, &settings),
        );
        // What the app does once the server is ready: the projects told.
        if let Some(open) = command.program_row().and_then(|p| p.open_projects.as_ref()) {
            let files = [self.root.join("Probe.csproj"), self.root.join("Program.cs")];
            let (method, params) = crate::projects::opening(open, &self.root, files).unwrap();
            h.client.notify_raw(method, params);
        }
        h.client
            .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: self.program.clone(),
                    language_id: "csharp".into(),
                    version: 1,
                    text: PROGRAM.into(),
                },
            });
        Ok((h, name))
    }
}

/// The position of the `nth` `needle` in the program, plus `ahead` chars.
fn at(needle: &str, nth: usize, ahead: u32) -> Position {
    let offset = PROGRAM
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("no {needle}"))
        .0;
    let before = &PROGRAM[..offset];
    let line = before.matches('\n').count() as u32;
    let column = before.rsplit('\n').next().unwrap().chars().count() as u32;
    Position::new(line, column + ahead)
}

fn code(d: &Diagnostic) -> String {
    match &d.code {
        Some(lsp_types::NumberOrString::String(s)) => s.clone(),
        Some(lsp_types::NumberOrString::Number(n)) => n.to_string(),
        None => String::new(),
    }
}

/// The file's diagnostics once `good` accepts them, as the app lays them
/// together: what the server answers when asked and what it last
/// published by itself (the project loads after the file opened: the
/// first answers are of a loose file).
fn pulled(
    h: &mut Harness,
    fx: &Fixture,
    secs: u64,
    good: impl Fn(&[String]) -> bool,
) -> Vec<Diagnostic> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    let mut last = Vec::new();
    while std::time::Instant::now() < deadline {
        if crate::pull::pulls(&h.client) {
            let id =
                h.client
                    .request::<crate::pull::DocumentDiagnosticRequest>(crate::pull::params(
                        fx.program.clone(),
                    ));
            if let Ok(answer) = h.response(id, 60) {
                last = crate::pull::items(&answer).unwrap_or_default();
                let published = h.events.iter().rev().find_map(|e| match e {
                    Event::Diagnostics(p) if crate::live::same_document(&p.uri, &fx.program) => {
                        Some(p.diagnostics.clone())
                    }
                    _ => None,
                });
                last.extend(published.unwrap_or_default());
                let codes: Vec<String> = last.iter().map(code).collect();
                if good(&codes) {
                    return last;
                }
            }
        }
        h.settle(1);
    }
    panic!("the diagnostics never were what was wanted: {last:#?}");
}

fn position_params(fx: &Fixture, at: Position) -> lsp_types::TextDocumentPositionParams {
    text_position(fx.program.clone(), at.line, at.character)
}

fn definition(h: &mut Harness, fx: &Fixture, at: Position, implementation: bool) -> Vec<String> {
    let params = || GotoDefinitionParams {
        text_document_position_params: position_params(fx, at),
        work_done_progress_params: no_progress(),
        partial_result_params: Default::default(),
    };
    let any = |v: &Value| v.as_array().is_some_and(|a| !a.is_empty());
    let answer = if implementation {
        h.ask::<GotoImplementation>(60, params, any)
    } else {
        h.ask::<GotoDefinition>(60, params, any)
    };
    answer
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|l| l.get("uri").or(l.get("targetUri"))?.as_str())
        .map(str::to_string)
        .collect()
}

/// A request of the row's document requests, its text.
fn document_text(h: &mut Harness, uri: &str) -> String {
    let row = weep_lang::server("roslyn").unwrap();
    let documents = crate::documents::of(row.documents, uri).expect("a scheme of the row's");
    let id = h
        .client
        .request_raw(documents.request, crate::documents::params(documents, uri));
    let answer = h.response(id, 60).expect("the document's text");
    crate::documents::text(documents, &answer).expect("text in the answer")
}

/// What both servers answer alike: hover, completion, rename, code
/// actions, inlay hints, and the semantic tokens on Fleet's keys as rung 0
/// paints them.
fn common_requests(h: &mut Harness, fx: &Fixture, diagnostics: &[Diagnostic]) {
    // Hover on `WriteLine`.
    let hover = h.ask::<HoverRequest>(
        60,
        || HoverParams {
            text_document_position_params: position_params(fx, at("WriteLine", 0, 2)),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert!(
        crate::markup::hover_markdown(&serde_json::from_value(hover.clone()).unwrap())
            .contains("Console.WriteLine"),
        "{hover}"
    );
    // Completion after `shape.`: the interface's member.
    let completion = h.ask::<Completion>(
        60,
        || CompletionParams {
            text_document_position: position_params(fx, at("shape.", 0, 6)),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: None,
        },
        |v| !v.is_null(),
    );
    assert!(completion.to_string().contains("\"Area\""), "{completion}");
    // Rename `Circle`: its declaration, its constructor and `new`.
    let edit = h.ask::<Rename>(
        60,
        || RenameParams {
            text_document_position: position_params(fx, at("Circle", 0, 1)),
            new_name: "Disc".into(),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    let renamed = edit.to_string().matches("\"Disc\"").count();
    assert!(renamed >= 3, "{edit}");
    // Code actions at the value never read.
    let unused: Vec<Diagnostic> = diagnostics
        .iter()
        .filter(|d| d.range.start.line == at("unused", 0, 0).line)
        .cloned()
        .collect();
    let actions = h.ask::<CodeActionRequest>(
        60,
        || CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: fx.program.clone(),
            },
            range: unused[0].range,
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
        titles.iter().any(
            |t| t.to_lowercase().contains("unused") || t.to_lowercase().contains("unnecessary")
        ),
        "{titles:?}"
    );
    // Inlay hints, on by the row's defaults: `radius:` before `2.0`.
    let hints = h.ask::<InlayHintRequest>(
        60,
        || InlayHintParams {
            text_document: TextDocumentIdentifier {
                uri: fx.program.clone(),
            },
            range: Range::new(
                Position::new(0, 0),
                Position::new(PROGRAM.lines().count() as u32, 0),
            ),
            work_done_progress_params: no_progress(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    assert!(hints.to_string().contains("radius:"), "{hints}");
    // Semantic tokens through the row's keys.
    let legend = h
        .client
        .semantic_tokens_legend()
        .cloned()
        .expect("a legend");
    assert!(
        h.client.provides("textDocument/semanticTokens/full"),
        "tokens not offered"
    );
    let tokens = h.ask::<SemanticTokensFullRequest>(
        60,
        || SemanticTokensParams {
            text_document: TextDocumentIdentifier {
                uri: fx.program.clone(),
            },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| {
            v.get("data")
                .and_then(Value::as_array)
                .is_some_and(|a| !a.is_empty())
        },
    );
    let data = serde_json::from_value::<lsp_types::SemanticTokens>(tokens)
        .unwrap()
        .data;
    let decoded = crate::semantic::decode(&data, &legend);
    let row = weep_lang::server("roslyn").unwrap();
    let key_at = |p: Position| {
        decoded
            .iter()
            .find(|t| t.line == p.line && t.start == p.character)
            .map(|t| {
                (
                    t.kind.clone(),
                    crate::semantic::server_attribute(Some(row), &t.kind, &t.modifiers),
                )
            })
    };
    // As rung 0 paints them (`docs/fleet-probe.md`, "C# and F#: the
    // colours of a file").
    for (needle, nth, key) in [
        ("Probe", 0, Some("identifier.type")),
        ("Circle", 2, Some("identifier.type")),
        ("IShape", 2, Some("identifier.type")),
        ("Area", 2, Some("identifier.function.call")),
        ("WriteLine", 0, Some("identifier.function.call")),
        ("radius", 2, Some("identifier.field")),
        ("Math", 0, Some("identifier.type")),
    ] {
        let found = key_at(at(needle, nth, 0));
        assert_eq!(
            found.as_ref().map(|f| f.1),
            Some(key),
            "{needle}: {found:?}"
        );
    }
}

#[test]
fn roslyn_ls_gives_csharp_smart_mode() {
    let Some(fx) = fixture() else {
        eprintln!("skipped: no dotnet on PATH");
        return;
    };
    let row = weep_lang::server("roslyn").unwrap();
    let (mut h, name) = match fx.start(None) {
        Ok(started) => started,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    if name == "csharp-ls" {
        eprintln!("skipped: roslyn-ls is not on PATH (csharp-ls is: its own test)");
        return;
    }
    // The compiler's error and warning beside the SDK's analyzers.
    let diagnostics = pulled(&mut h, &fx, 180, |codes| {
        ["CS0103", "CS0219", "IDE0059", "CA1859"]
            .iter()
            .all(|c| codes.iter().any(|x| x == c))
    });
    // The project loaded unrestored and was not restored (rule 4): the
    // server says so in its log alone, and WEEP says it.
    h.settle(2);
    let said: Vec<String> = h
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Log(line) => servers::logged(row, line, &fx.root).map(|(_, s)| s),
            _ => None,
        })
        .collect();
    let about: Vec<&String> = h
        .events
        .iter()
        .filter_map(|e| match e {
            Event::Log(line) if line.contains("Probe.csproj") => Some(line),
            _ => None,
        })
        .collect();
    assert!(
        said.iter()
            .any(|s| s.contains("Probe.csproj is not restored")),
        "{said:?} {about:?}"
    );
    assert!(
        !fx.root.join("obj/project.assets.json").exists(),
        "restored"
    );
    // It told the project's load as done.
    assert!(h.events.iter().any(|e| matches!(
        e,
        Event::Notification { method, .. } if method == "workspace/projectInitializationComplete"
    )));
    common_requests(&mut h, &fx, &diagnostics);
    // Declaration into the runtime: a decompiled file it wrote into its
    // temporary folder, handed out to be read.
    let targets = definition(&mut h, &fx, at("WriteLine", 0, 2), false);
    let path = crate::path(&targets[0].parse().unwrap()).unwrap();
    assert!(
        crate::documents::handed_out(&path, &fx.root, &fx.temp),
        "{targets:?}"
    );
    assert!(std::fs::read_to_string(&path)
        .unwrap()
        .contains("class Console"));
    // The generated part of `Word`: a document that is no file, its text
    // asked by LSP 3.18's request.
    let targets = definition(&mut h, &fx, at("Word()", 1, 1), true);
    let generated = targets
        .iter()
        .find(|u| u.starts_with("roslyn-source-generated:"))
        .unwrap_or_else(|| panic!("{targets:?}"));
    let text = document_text(&mut h, generated);
    assert!(text.contains("<auto-generated/>") && text.contains("partial class Program"));
}

#[test]
fn csharp_ls_gives_csharp_smart_mode_without_the_analyzers() {
    let Some(fx) = fixture() else {
        eprintln!("skipped: no dotnet on PATH");
        return;
    };
    let (mut h, _) = match fx.start(Some("csharp-ls")) {
        Ok(started) => started,
        Err(why) => {
            eprintln!("skipped: {why}");
            return;
        }
    };
    // The compiler's own diagnostics only.
    let diagnostics = pulled(&mut h, &fx, 180, |codes| {
        codes.iter().any(|c| c == "CS0103") && codes.iter().any(|c| c == "CS0219")
    });
    let codes: Vec<String> = diagnostics.iter().map(code).collect();
    assert!(
        !codes
            .iter()
            .any(|c| c.starts_with("IDE") || c.starts_with("CA")),
        "{codes:?}"
    );
    // Whether it restored the project is not asked: 0.30 does by itself
    // (`docs/csharp.md`, "The exception: csharp-ls").
    common_requests(&mut h, &fx, &diagnostics);
    // Declaration into the runtime: a `csharp:` document (with
    // `metadata-uris`), its text through `csharp/metadata`.
    let targets = definition(&mut h, &fx, at("WriteLine", 0, 2), false);
    assert!(targets[0].starts_with("csharp:"), "{targets:?}");
    let text = document_text(&mut h, &targets[0]);
    assert!(
        text.contains("class Console"),
        "{}",
        &text[..200.min(text.len())]
    );
}

/// The C# and F# pack's rung 6: a quick fix whose edit is in another file
/// (Roslyn's "Generate method" for a call into another file's class),
/// resolved lazily (`codeAction/resolve`) and previewed whole
/// (`preview::preview_workspace_edit`): the other file under its name, the
/// generated method's lines marked as added.
#[test]
fn roslyn_ls_previews_a_fix_in_another_file() {
    use lsp_types::request::CodeActionResolveRequest;
    let Some(fx) = fixture() else {
        eprintln!("skipped: no dotnet on PATH");
        return;
    };
    // The project gets a second file and the program a call into it.
    let shapes = "namespace Probe;\n\npublic static class Shapes\n{\n}\n";
    std::fs::write(fx.root.join("Shapes.cs"), shapes).unwrap();
    let program = "namespace Probe;\n\npublic static class Program\n{\n    public static int Main()\n    {\n        return Shapes.Scale(2);\n    }\n}\n";
    std::fs::write(fx.root.join("Program.cs"), program).unwrap();
    let row = weep_lang::server("roslyn").unwrap();
    let mut command = match servers::find(row, &fx.root, None) {
        Ok(c) => c,
        Err(m) => {
            eprintln!("skipped: {}", m.summary());
            return;
        }
    };
    if command
        .program
        .file_name()
        .is_some_and(|n| n == "csharp-ls")
    {
        eprintln!("skipped: roslyn-ls is not on PATH");
        return;
    }
    fx.scratch(&mut command);
    let settings = serde_json::Map::new();
    let mut h = Harness::start_command(
        &command,
        &fx.root,
        servers::config(row, &settings),
        servers::sections(row, &settings),
    );
    if let Some(open) = command.program_row().and_then(|p| p.open_projects.as_ref()) {
        let files = [fx.root.join("Probe.csproj"), fx.root.join("Program.cs")];
        let (method, params) = crate::projects::opening(open, &fx.root, files).unwrap();
        h.client.notify_raw(method, params);
    }
    h.client
        .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: fx.program.clone(),
                language_id: "csharp".into(),
                version: 1,
                text: program.into(),
            },
        });
    let diagnostics = pulled(&mut h, &fx, 180, |codes| {
        codes.iter().any(|c| c == "CS0117")
    });
    let missing: Vec<Diagnostic> = diagnostics
        .into_iter()
        .filter(|d| code(d) == "CS0117")
        .collect();
    let actions = h.ask::<CodeActionRequest>(
        60,
        || CodeActionParams {
            text_document: TextDocumentIdentifier {
                uri: fx.program.clone(),
            },
            range: missing[0].range,
            context: CodeActionContext {
                diagnostics: missing.clone(),
                only: None,
                trigger_kind: Some(lsp_types::CodeActionTriggerKind::INVOKED),
            },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| {
            v.as_array().is_some_and(|a| {
                a.iter()
                    .any(|x| x["title"].as_str().is_some_and(|t| t.contains("Scale")))
            })
        },
    );
    let generate = actions
        .as_array()
        .unwrap()
        .iter()
        .find(|a| {
            a["title"]
                .as_str()
                .is_some_and(|t| t.starts_with("Generate method"))
        })
        .unwrap_or_else(|| panic!("{actions:#}"))
        .clone();
    // Sent without its edit: resolved only when the preview asks.
    assert!(generate.get("edit").is_none(), "{generate:#}");
    let action: lsp_types::CodeAction = serde_json::from_value(generate).unwrap();
    let resolved =
        h.ask::<CodeActionResolveRequest>(60, || action.clone(), |v| v.get("edit").is_some());
    let resolved: lsp_types::CodeAction = serde_json::from_value(resolved).unwrap();
    let edit = resolved.edit.unwrap();
    let read = |p: &std::path::Path| std::fs::read_to_string(p).ok();
    let root = fx.root.clone();
    let name = |p: &std::path::Path| p.strip_prefix(&root).unwrap_or(p).display().to_string();
    let lines = crate::preview::preview_workspace_edit(
        &edit,
        h.client.encoding(),
        crate::preview::Options::default(),
        crate::path(&fx.program).as_deref(),
        &read,
        &name,
    );
    let shown: Vec<String> = lines
        .iter()
        .map(|l| {
            if l.heading {
                format!("# {}", l.text)
            } else {
                l.text.clone()
            }
        })
        .collect();
    assert_eq!(
        shown.first().map(String::as_str),
        Some("# Shapes.cs"),
        "{shown:#?}"
    );
    assert!(shown.iter().any(|l| l.contains("Scale(int")), "{shown:#?}");
    assert!(!shown.iter().any(|l| l == "# Program.cs"), "{shown:#?}");
    let added = lines.iter().find(|l| l.text.contains("Scale(int")).unwrap();
    assert!(
        added
            .spans
            .iter()
            .all(|(_, m)| *m == crate::preview::Mark::Added),
        "{added:?}"
    );
}

/// The type hierarchy of C#'s servers on the fixture's interface and the
/// class that implements it (2026-12-24), each printed with what it
/// says: whether it declares or registers `typeHierarchyProvider`, and
/// where it does what prepare, supertypes and subtypes answer.
#[test]
fn csharp_servers_and_the_type_hierarchy() {
    use crate::hierarchy as hy;
    use crate::live::types;
    use lsp_types::request::Request;
    let Some(fx) = fixture() else {
        eprintln!("skipped: no dotnet on PATH");
        return;
    };
    let mut seen = Vec::new();
    for only in [None, Some("csharp-ls")] {
        let (mut h, name) = match fx.start(only) {
            Ok(started) => started,
            Err(why) => {
                eprintln!("skipped: {why}");
                continue;
            }
        };
        if seen.contains(&name) {
            continue;
        }
        seen.push(name.clone());
        // The project loaded: the class's implementation of the
        // interface's method is known.
        let targets = definition(&mut h, &fx, at("Area()", 0, 1), true);
        assert!(!targets.is_empty());
        if !h.client.provides(hy::TypeHierarchyPrepare::METHOD) {
            // Asked all the same, once, to see what the refusal is.
            let id = h
                .client
                .request::<hy::TypeHierarchyPrepare>(hy::type_prepare_params(
                    fx.program.clone(),
                    at("Circle", 0, 1),
                ));
            let answer = h.response(id, 60);
            eprintln!(
                "{name}: no type hierarchy declared or registered; a prepare answers {answer:?}"
            );
            continue;
        }
        let prepared = types::prepare(&mut h, &fx.program, at("Circle", 0, 1), 120);
        assert_eq!(prepared[0].name, "Circle", "{prepared:?}");
        let above = types::supertypes(&mut h, &prepared[0]);
        assert!(
            above.iter().any(|i| i.name == "IShape"),
            "{name}: {above:?}"
        );
        let shape = above.iter().find(|i| i.name == "IShape").unwrap();
        let below = types::subtypes(&mut h, shape);
        assert_eq!(types::names(&below), ["Circle"], "{name}");
        eprintln!(
            "{name}: Circle is {:?} with data {:?}; above it {:?}",
            prepared[0].kind,
            prepared[0].data,
            above
                .iter()
                .map(|i| (i.name.as_str(), i.kind, i.path.is_some()))
                .collect::<Vec<_>>()
        );
    }
}

/// An interface, a class that implements it and one that implements it in
/// two files, for the marks.
const SHAPES_CS: &str = r#"namespace Probe.Shapes;

public interface IShape
{
    double Area();
    string Label { get; }
    string Describe() => "shape";
    event Action? Changed;
    int this[int i] { get; }
    static abstract int Count();
}

public abstract class Base : IShape
{
    public abstract double Area();
    public virtual string Label => "base";
    public abstract event Action? Changed;
    public abstract int this[int i] { get; }
    public static int Count() => 0;
    public virtual void Draw() { }
    public virtual void Draw(int times) { }
}

public partial class Part : IShape
{
    public double Area() => 1;
    public event Action? Changed;
    public int this[int i] => 1;
}

public interface IWide { double Width { get; } }
"#;

/// What inherits from [`SHAPES_CS`]'s, in a file of its own.
const SOLIDS_CS: &str = r#"namespace Probe.Shapes
{
    public sealed class Square : Base
    {
        public override double Area() => 4;
        public sealed override string Label => "square";
        public override event Action? Changed;
        public override int this[int i] => 2;
        public override void Draw() { }
        public override void Draw(int times) { }
    }

    public struct Dot : IShape
    {
        double IShape.Area() => 0;
        string IShape.Label => "dot";
        public string Describe() => "dot";
        event Action? IShape.Changed { add { } remove { } }
        int IShape.this[int i] => 0;
        static int IShape.Count() => 1;
    }

    public partial class Part
    {
        public string Label => "part";
        public static int Count() => 2;
    }

    public abstract class Holder<T>
    {
        public abstract T Get();
    }

    public class Texts : Holder<string>, IDisposable
    {
        public override string Get() => "";
        public void Dispose() { }
    }

    public record Wide(double Width) : IWide;
    public record Wider(double Width, int More) : Wide(Width);
}
"#;

/// The gutter's marks of C# against its real servers (2026-12-24,
/// roslyn-ls 5.7.0, csharp-ls 0.24.0). roslyn-ls answers an implementation
/// request on every kind of member (methods, properties, indexers, events,
/// static abstract ones), an interface's and a class's, through every
/// level, each target an empty range at the name; a name nothing
/// implements answers itself (a partial type, all its parts). csharp-ls
/// answers an interface and its members, and nothing for a class or its overridden members. Both walk
/// the supertypes from a type's name; a partial type is one item of
/// roslyn-ls, the part with the base list, and one a part of csharp-ls.
/// What the runtime declares (`IDisposable`) is no supertype to roslyn-ls
/// and a `csharp:` document to csharp-ls: no mark from either.
#[test]
fn csharp_servers_answer_the_marks() {
    use crate::live::types::{self, File};
    let Some(fx) = fixture() else {
        eprintln!("skipped: no dotnet on PATH");
        return;
    };
    let files = [("Shapes.cs", SHAPES_CS), ("Solids.cs", SOLIDS_CS)].map(|(name, text)| {
        let path = fx.root.join(name);
        std::fs::write(&path, text).unwrap();
        File {
            uri: crate::uri(&path).unwrap(),
            text,
            language: weep_syntax::Language::CSharp,
        }
    });
    let [shapes, solids] = &files;
    let mut seen = Vec::new();
    for only in [None, Some("csharp-ls")] {
        let (mut h, name) = match fx.start(only) {
            Ok(started) => started,
            Err(why) => {
                eprintln!("skipped: {why}");
                continue;
            }
        };
        if seen.contains(&name) {
            continue;
        }
        seen.push(name.clone());
        for file in &files {
            h.client
                .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
                    text_document: TextDocumentItem {
                        uri: file.uri.clone(),
                        language_id: "csharp".into(),
                        version: 1,
                        text: file.text.into(),
                    },
                });
        }
        // Until the project is loaded each file is a loose one, whose base
        // class in the other file is unknown.
        let at = types::spot(SOLIDS_CS, "Square", 0);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        loop {
            let square = types::prepare(&mut h, &solids.uri, at, 180);
            if !types::supertypes(&mut h, &square[0]).is_empty() {
                break;
            }
            assert!(std::time::Instant::now() < deadline, "{name}: no project");
            h.settle(1);
        }
        let roslyn = name != "csharp-ls";
        let interfaces = |area: &str, label: &str, changed: &str, indexer: &str| {
            [
                "IShape:2 Implemented Shapes.cs:12 Shapes.cs:23 Solids.cs:12 Solids.cs:2 Solids.cs:22"
                    .to_string(),
                format!("Area:4 Implemented {area}"),
                format!("Label:5 Implemented {label}"),
                "Describe:6 Overridden Solids.cs:16".into(),
                format!("Changed:7 Implemented {changed}"),
                format!("this:8 Implemented {indexer}"),
                "Count:9 Implemented Shapes.cs:18 Solids.cs:19 Solids.cs:25".into(),
            ]
        };
        const WIDE: [&str; 2] = [
            "IWide:30 Implemented Solids.cs:39 Solids.cs:40",
            "Width:30 Implemented Solids.cs:39",
        ];
        const CLASSES: [&str; 8] = [
            "Base:12 Implemented Solids.cs:2",
            "Area:14 Implemented Solids.cs:4",
            "Label:15 Overridden Solids.cs:5",
            "Changed:16 Implemented Solids.cs:6",
            "this:17 Implemented Solids.cs:7",
            // Each overload its own.
            "Draw:19 Overridden Solids.cs:8",
            "Draw:20 Overridden Solids.cs:9",
            // Its other part is no subtype of it.
            "Part:23 -",
        ];
        const SOLIDS_BELOW: [&str; 9] = [
            "Square:2 -",
            "Dot:12 -",
            "Part:22 -",
            "Holder:28 Implemented Solids.cs:33",
            "Get:30 Implemented Solids.cs:35",
            "Texts:33 -",
            "Get:35 -",
            "Wide:39 Overridden Solids.cs:40",
            "Wider:40 -",
        ];
        let below = types::below(&mut h, shapes);
        let solids_below = types::below(&mut h, solids);
        if roslyn {
            // An abstract member that implements the interface's is left out
            // for the ones below it.
            let expected = interfaces(
                "Shapes.cs:25 Solids.cs:14 Solids.cs:4",
                "Shapes.cs:15 Solids.cs:15 Solids.cs:24 Solids.cs:5",
                "Shapes.cs:26 Solids.cs:17 Solids.cs:6",
                "Shapes.cs:27 Solids.cs:18 Solids.cs:7",
            );
            assert_eq!(below[..7], expected);
            assert_eq!(below[7..15], CLASSES);
            assert_eq!(solids_below, SOLIDS_BELOW);
        } else {
            let expected = interfaces(
                "Shapes.cs:14 Shapes.cs:25 Solids.cs:14",
                "Shapes.cs:15 Solids.cs:15 Solids.cs:24",
                "Shapes.cs:16 Shapes.cs:26 Solids.cs:17",
                "Shapes.cs:17 Shapes.cs:27 Solids.cs:18",
            );
            assert_eq!(below[..7], expected);
            // 0.24 has nothing for a class and its members, 0.30 what
            // roslyn-ls has.
            if below[7].ends_with(" -") {
                assert!(below[7..15].iter().all(|m| m.ends_with(" -")), "{below:?}");
                assert!(
                    solids_below.iter().all(|m| m.ends_with(" -")),
                    "{solids_below:?}"
                );
            } else {
                assert_eq!(below[7..15], CLASSES);
                assert_eq!(solids_below, SOLIDS_BELOW);
            }
        }
        assert_eq!(below[15..], WIDE);
        // Upwards both give the same.
        assert_eq!(
            types::above(&mut h, shapes, &files),
            [
                "Area:14 Implements Shapes.cs:4",
                "Label:15 Implements Shapes.cs:5",
                "Changed:16 Implements Shapes.cs:7",
                "this:17 Implements Shapes.cs:8",
                "Count:18 Implements Shapes.cs:9",
                "Draw:19 -",
                "Draw:20 -",
                "Area:25 Implements Shapes.cs:4",
                "Changed:26 Implements Shapes.cs:7",
                "this:27 Implements Shapes.cs:8",
            ],
            "{name}"
        );
        assert_eq!(
            types::above(&mut h, solids, &files),
            [
                "Area:4 Implements Shapes.cs:14",
                "Label:5 Overrides Shapes.cs:15",
                "Changed:6 Implements Shapes.cs:16",
                "this:7 Implements Shapes.cs:17",
                "Draw:8 Overrides Shapes.cs:19",
                "Draw:9 Overrides Shapes.cs:20",
                // The explicit ones, and one that replaces a default body.
                "Area:14 Implements Shapes.cs:4",
                "Label:15 Implements Shapes.cs:5",
                "Describe:16 Overrides Shapes.cs:6",
                "Changed:17 Implements Shapes.cs:7",
                "this:18 Implements Shapes.cs:8",
                "Count:19 Implements Shapes.cs:9",
                // In the part without the base list.
                "Label:24 Implements Shapes.cs:5",
                "Count:25 Implements Shapes.cs:9",
                "Get:35 Implements Solids.cs:30",
                "Dispose:36 -",
                "Width:39 Implements Shapes.cs:30",
                // The base record's property is the interface's already.
                "Width:40 -",
                "More:40 -",
            ],
            "{name}"
        );
    }
}

/// The files the servers watch through WEEP (`docs/csharp.md`, "The files
/// roslyn-ls watches"): each registers its watchers and takes what another
/// program did to a file from the notification alone. roslyn-ls names its
/// project's `project.assets.json` by itself (a restore it then loads the
/// project after; 5.13 every `.json` of the project in its place, and it
/// takes a new source up only with its project told as changed) and watches
/// nothing on its own; csharp-ls names sources and projects, not what a
/// restore writes.
#[test]
fn csharp_servers_follow_the_files_they_are_told_of() {
    use lsp_types::notification::{DidChangeWatchedFiles, Notification};
    let Some(fx) = fixture() else {
        eprintln!("skipped: no dotnet on PATH");
        return;
    };
    let other = fx.root.join("Other.cs");
    let assets = fx.root.join("obj").join("project.assets.json");
    let mut seen = Vec::new();
    for only in [None, Some("csharp-ls")] {
        let _ = std::fs::remove_file(&other);
        let (mut h, name) = match fx.start(only) {
            Ok(started) => started,
            Err(why) => {
                eprintln!("skipped: {why}");
                continue;
            }
        };
        if seen.contains(&name) {
            continue;
        }
        seen.push(name.clone());
        let tell = |h: &mut Harness, path: &std::path::Path, kind: u32| {
            let uri = crate::uri(path).unwrap();
            h.client.notify_raw(
                DidChangeWatchedFiles::METHOD,
                serde_json::json!({"changes": [{"uri": uri, "type": kind}]}),
            );
        };
        let missing = |codes: &[String]| codes.iter().any(|c| c == "CS0103");
        // What it answers, not what it last published: csharp-ls publishes
        // again only when a file is deleted (the app drops that then).
        let answered = |h: &mut Harness, wanted: bool| {
            h.settle(1);
            h.events
                .retain(|e| !matches!(e, Event::Diagnostics(p) if p.uri == fx.program));
            pulled(h, &fx, 60, |codes| missing(codes) == wanted);
        };
        // The project loaded: the regular expression's generator ran.
        pulled(&mut h, &fx, 180, |codes| {
            missing(codes) && !codes.iter().any(|c| c == "CS8795")
        });
        let watchers: Vec<String> = h
            .client
            .file_watchers()
            .map(|w| serde_json::to_string(w).unwrap())
            .collect();
        assert!(
            watchers
                .iter()
                .any(|w| w.contains("cs,") || w.contains(".cs")),
            "{watchers:?}"
        );
        let roslyn = name != "csharp-ls";
        let named = watchers
            .iter()
            .any(|w| w.contains(r#""pattern":"project.assets.json""#));
        let loose = watchers.iter().any(|w| w.contains("**/*.json"));
        assert_eq!(named || loose, roslyn, "{name}: {watchers:?}");
        #[cfg(target_os = "linux")]
        assert_eq!(crate::live::inotify_watches(h.client.pid()), 0, "{name}");

        // Created, changed and deleted by another program.
        let text = "namespace Probe;\npublic static partial class Program { static int Missing() => 0; }\n";
        std::fs::write(&other, text).unwrap();
        tell(&mut h, &other, 1);
        if loose {
            // As the app does for it (`projects::projects_of_created`).
            tell(&mut h, &fx.root.join("Probe.csproj"), 2);
        }
        answered(&mut h, false);
        std::fs::write(&other, text.replace("Missing", "Found")).unwrap();
        tell(&mut h, &other, 2);
        answered(&mut h, true);
        std::fs::write(&other, text).unwrap();
        tell(&mut h, &other, 2);
        answered(&mut h, false);
        std::fs::remove_file(&other).unwrap();
        tell(&mut h, &other, 3);
        answered(&mut h, true);

        if roslyn {
            // A restore (no package: nothing to fetch), then what it wrote
            // told: the project is loaded again.
            let mut restore = std::process::Command::new("dotnet");
            restore.arg("restore").current_dir(&fx.root);
            restore
                .env("HOME", &fx.home)
                .env("DOTNET_CLI_HOME", &fx.home)
                .env("NUGET_PACKAGES", fx.home.join("nuget"))
                .env("TMPDIR", &fx.temp)
                .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1");
            let out = restore.output().unwrap();
            assert!(out.status.success(), "{out:?}");
            assert!(assets.exists());
            h.settle(2);
            let before = h.events.len();
            tell(&mut h, &assets, 1);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
            while !h.events[before..].iter().any(
                |e| matches!(e, Event::Log(l) if l.contains("completed load of") && l.contains("Probe.csproj")),
            ) {
                assert!(std::time::Instant::now() < deadline, "not loaded again");
                h.settle(1);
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
