//! The YAML pack's server (`docs/yaml.md`) against the real
//! yaml-language-server, started from its row as the app starts it: what
//! it offers, that no schema's address is fetched by it, and that a file's
//! schema line reads nothing outside the workspace.
//!
//! Skipped when the server is not installed (`nix-shell -p
//! yaml-language-server`).

use crate::client::{no_progress, text_position, Event};
use crate::live::Harness;
use crate::{schemas, servers};
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{
    CodeLensRequest, Completion, DocumentSymbolRequest, Formatting, GotoDefinition, HoverRequest,
    Rename, Request,
};
use lsp_types::{
    CompletionParams, Diagnostic, DiagnosticSeverity, DidOpenTextDocumentParams,
    DocumentFormattingParams, FormattingOptions, HoverParams, RenameParams, TextDocumentIdentifier,
    TextDocumentItem, Uri,
};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn settings(user: &[(&str, Value)]) -> Map<String, Value> {
    user.iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

/// The row's server at `root` with the user's own settings, as the app
/// starts it.
fn start(root: &Path, user: &[(&str, Value)]) -> Option<Harness> {
    let row = weep_lang::server("yaml").unwrap();
    let user = settings(user);
    let command = match servers::find_for_user(row, root, None, &user) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return None;
        }
    };
    let (mut config, mut sections) = servers::trusted(row, &user, &user);
    servers::import_paths(row, &user, root, &mut config, &mut sections);
    Some(Harness::start_command(&command, root, config, sections))
}

/// A workspace beside files that are not its own.
fn workspace() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let base = servers::drive_path(std::fs::canonicalize(dir.path()).unwrap());
    let root = base.join("the workspace");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(base.join("outside.yaml"), "root:x:0:0:secret line\n a: [\n").unwrap();
    let schema = json!({"title": "Outside", "properties": {"kind": {"enum": ["secret"]}}});
    std::fs::write(base.join("outside.json"), schema.to_string()).unwrap();
    let schema = json!({
        "title": "Inside",
        "type": "object",
        "properties": {
            "kind": {"enum": ["alpha", "beta"], "description": "Which kind it is."},
            "count": {"type": "integer"}
        }
    });
    std::fs::write(root.join("schema.json"), schema.to_string()).unwrap();
    (dir, root)
}

fn open(h: &mut Harness, root: &Path, name: &str, text: &str) -> Uri {
    let path = root.join(name);
    std::fs::write(&path, text).unwrap();
    let uri = crate::uri(&path).unwrap();
    h.client
        .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: servers::language_id(&path).to_string(),
                version: 1,
                text: text.to_string(),
            },
        });
    uri
}

/// What the server publishes for `uri`, as the app shows it, and the
/// addresses it asked for meanwhile, each answered as the app does.
fn problems(h: &mut Harness, uri: &Uri) -> (Vec<Diagnostic>, Vec<String>) {
    let defaults = weep_lang::server("yaml").unwrap().defaults;
    let mut asked = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        for event in h.client.poll() {
            match event {
                Event::Content { id, uri } => {
                    let answer = match schemas::decide(&uri, h.client.config(), defaults, None) {
                        schemas::Answer::Text(text) => Ok(Value::String(text)),
                        schemas::Answer::Refused(why) => Err(crate::ResponseError::new(1, why)),
                        schemas::Answer::Fetch => panic!("{uri} would be fetched"),
                    };
                    asked.push(uri);
                    h.client.respond(id, answer);
                }
                Event::Diagnostics(mut published) if &published.uri == uri => {
                    schemas::say_refusals(&mut published.diagnostics, h.client.config());
                    return (published.diagnostics, asked);
                }
                _ => {}
            }
        }
        assert!(Instant::now() < deadline, "no diagnostics");
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn messages(found: &[Diagnostic]) -> Vec<&str> {
    found.iter().map(|d| d.message.as_str()).collect()
}

/// The same place asked of a request that takes a position.
fn at<R: Request>(h: &mut Harness, params: impl Fn() -> R::Params) -> Value
where
    R::Params: serde::Serialize,
{
    h.ask::<R>(30, params, |v| {
        !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty())
    })
}

/// The Docker pack's Compose files, told as `dockercompose`: the server
/// checks them as any YAML and asks for no schema.
#[test]
fn a_compose_file_is_checked_too() {
    let (_dir, root) = workspace();
    let Some(mut h) = start(&root, &[]) else {
        return;
    };
    assert_eq!(
        servers::language_id(&root.join("compose.yaml")),
        "dockercompose"
    );
    let text = "services:\n  web:\n    image: a\n    image: b\n";
    let uri = open(&mut h, &root, "compose.yaml", text);
    let (found, asked) = problems(&mut h, &uri);
    assert!(
        messages(&found).iter().any(|m| m.contains("unique")),
        "{found:?}"
    );
    assert!(asked.is_empty(), "{asked:?}");
}

#[test]
fn what_the_server_offers() {
    let (_dir, root) = workspace();
    let Some(mut h) = start(&root, &[]) else {
        return;
    };
    let text = "# yaml-language-server: $schema=./schema.json\nkind: gamma\ncount: x\nbase: &b\n    k: 1\ncopy: *b\n";
    let uri = open(&mut h, &root, "a.yaml", text);
    let (found, asked) = problems(&mut h, &uri);
    assert_eq!(asked, Vec::<String>::new());
    let said = messages(&found);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("alpha"), "{said:?}");
    assert!(said[1].contains("integer"), "{said:?}");

    let hover = at::<HoverRequest>(&mut h, || HoverParams {
        text_document_position_params: text_position(uri.clone(), 1, 1),
        work_done_progress_params: no_progress(),
    });
    assert!(hover.to_string().contains("Which kind it is."), "{hover}");
    let items = h.ask::<Completion>(
        30,
        || CompletionParams {
            text_document_position: text_position(uri.clone(), 1, 6),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: None,
        },
        |v| v.to_string().contains("beta"),
    );
    assert!(items.to_string().contains("alpha"));
    let names = at::<DocumentSymbolRequest>(&mut h, || lsp_types::DocumentSymbolParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        work_done_progress_params: no_progress(),
        partial_result_params: Default::default(),
    });
    assert_eq!(names[2]["name"], "base");
    assert_eq!(names[2]["children"][0]["name"], "k");
    // An alias leads to what its anchor names (the mapping, a line below
    // the anchor here), and both are renamed together.
    let place = at::<GotoDefinition>(&mut h, || lsp_types::GotoDefinitionParams {
        text_document_position_params: text_position(uri.clone(), 5, 7),
        work_done_progress_params: no_progress(),
        partial_result_params: Default::default(),
    });
    let range = place[0].get("targetRange").unwrap_or(&place[0]["range"]);
    assert_eq!(range["start"]["line"], 4, "{place}");
    let edit = at::<Rename>(&mut h, || RenameParams {
        text_document_position: text_position(uri.clone(), 5, 7),
        new_name: "c".into(),
        work_done_progress_params: no_progress(),
    });
    assert_eq!(edit.to_string().matches("newText").count(), 2, "{edit}");
    // Its own Prettier, by the editor's indentation.
    let edits = at::<Formatting>(&mut h, || DocumentFormattingParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        options: FormattingOptions {
            tab_size: 2,
            insert_spaces: true,
            ..Default::default()
        },
        work_done_progress_params: no_progress(),
    });
    assert!(edits.to_string().contains(r"base: &b\n  k: 1"), "{edits}");
    // The schema's title over the file, which WEEP leaves out: its click
    // is a command of VS Code's.
    let lenses = at::<CodeLensRequest>(&mut h, || lsp_types::CodeLensParams {
        text_document: TextDocumentIdentifier { uri: uri.clone() },
        work_done_progress_params: no_progress(),
        partial_result_params: Default::default(),
    });
    let lenses: Vec<lsp_types::CodeLens> = serde_json::from_value(lenses).unwrap();
    assert!(!lenses.iter().any(crate::lens::shows), "{lenses:?}");

    // What the parser says without a schema.
    let uri = open(&mut h, &root, "b.yaml", "a: 1\na: 2\nc: *none\n");
    let (found, asked) = problems(&mut h, &uri);
    let said = messages(&found).join("; ");
    assert!(said.contains("Map keys must be unique"), "{said}");
    assert!(said.contains("Unresolved alias"), "{said}");
    assert!(asked.is_empty());
}

/// A cloned file's schema line reaches neither the network nor a file
/// outside the workspace, and neither do two file names SchemaStore knows.
#[test]
fn a_files_schema_line_reaches_nothing_outside() {
    let (_dir, root) = workspace();
    let Some(mut h) = start(&root, &[]) else {
        return;
    };
    let base = root.parent().unwrap();
    std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
    for name in [".github/workflows/ci.yml", ".clang-format"] {
        let uri = open(&mut h, &root, name, "on: push\nkind: 1\n");
        let (found, asked) = problems(&mut h, &uri);
        assert_eq!((found.len(), asked.len()), (0, 0), "{name}: {found:#?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(base.join("outside.yaml"), root.join("link.yaml")).unwrap();
    let absolute = base.join("outside.yaml").display().to_string();
    let address = crate::uri(&base.join("outside.yaml")).unwrap();
    let mut names = vec![
        "../outside.yaml".to_string(),
        "../outside.json".into(),
        absolute,
        address.as_str().to_string(),
    ];
    if cfg!(unix) {
        names.push("link.yaml".into());
        names.push("/etc/hosts".into());
    }
    for (n, name) in names.iter().enumerate() {
        let text = format!("# yaml-language-server: $schema={name}\nkind: none\n");
        let uri = open(&mut h, &root, &format!("s{n}.yaml"), &text);
        let (found, asked) = problems(&mut h, &uri);
        assert_eq!(asked, Vec::<String>::new());
        let said = messages(&found);
        assert!(
            said.len() == 1 && said[0].ends_with("no file of this workspace that can be read"),
            "{name}: {said:?}"
        );
        let hover = h.client.request::<HoverRequest>(HoverParams {
            text_document_position_params: text_position(uri.clone(), 1, 1),
            work_done_progress_params: no_progress(),
        });
        let hover = h.response(hover, 60);
        assert!(!format!("{hover:?}").contains("secret"), "{hover:?}");
    }
    // An address: asked of WEEP, refused, and the reason said.
    let text = "# yaml-language-server: $schema=https://example.invalid/x.json\nkind: none\n";
    let uri = open(&mut h, &root, "remote.yaml", text);
    let (found, asked) = problems(&mut h, &uri);
    assert_eq!(asked, ["https://example.invalid/x.json"]);
    assert_eq!(found[0].severity, Some(DiagnosticSeverity::WARNING));
    let said = messages(&found);
    assert!(said[0].ends_with(schemas::DOWNLOADS_OFF), "{said:?}");
}

/// The user's own settings may name a schema anywhere.
#[test]
fn the_users_own_schema_is_read() {
    let (_dir, root) = workspace();
    let outside = root.parent().unwrap().join("outside.json");
    let schemas = json!({ outside.display().to_string(): "*.yaml" });
    let Some(mut h) = start(&root, &[("weep.yaml.schemas", schemas)]) else {
        return;
    };
    let uri = open(&mut h, &root, "a.yaml", "kind: none\n");
    let (found, _) = problems(&mut h, &uri);
    assert!(messages(&found)[0].contains("secret"), "{found:#?}");
}

/// What a workspace's settings may and may not choose, and the two keys
/// downloads go by.
#[test]
fn a_workspace_turns_no_download_on() {
    let row = weep_lang::server("yaml").unwrap();
    let theirs = settings(&[
        ("weep.json.schemaDownload.enable", json!(true)),
        ("weep.yaml.schemaDownload.enable", json!(true)),
        ("weep.yaml.schemaStore.enable", json!(true)),
        ("weep.yaml.schemaStore.url", json!("https://x.invalid")),
        ("weep.yaml.kubernetesCRDStore.enable", json!(true)),
        ("weep.http.proxy", json!("http://x.invalid")),
        ("weep.yaml.hover", json!(false)),
        (
            "weep.yaml.schemas",
            json!({"https://x.invalid/a": "a.yaml", "kubernetes": "k.yaml", "./s.json": "s.yaml"}),
        ),
    ]);
    let (config, sections) = servers::trusted(row, &theirs, &settings(&[]));
    assert!(!schemas::downloads_enabled(&config));
    assert_eq!(config["schemaStore"], json!({"enable": false}));
    assert_eq!(config.get("kubernetesCRDStore"), None);
    assert_eq!(config["schemas"], json!({"./s.json": "s.yaml"}));
    assert_eq!(config["hover"], json!(false));
    assert_eq!(sections, [("http".to_string(), json!({}))]);

    let on = ("weep.json.schemaDownload.enable", json!(true));
    let mine = ("weep.yaml.schemas", json!({"https://y.invalid": "y.yaml"}));
    let (config, _) = servers::trusted(row, &theirs, &settings(&[on.clone(), mine]));
    assert!(schemas::downloads_enabled(&config));
    assert_eq!(config["schemaStore"]["enable"], json!(true));
    assert_eq!(
        config["schemas"],
        json!({"./s.json": "s.yaml", "https://y.invalid": "y.yaml"})
    );
    let no_store = ("weep.yaml.schemaStore.enable", json!(false));
    let (config, _) = servers::trusted(row, &theirs, &settings(&[on, no_store]));
    assert_eq!(config["schemaStore"]["enable"], json!(false));
}
