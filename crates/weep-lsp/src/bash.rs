//! The shell pack's server (`docs/shell.md`) against the real
//! bash-language-server, started from its row as the app starts it: what it
//! offers, and that a workspace's settings name none of the programs it
//! runs.
//!
//! Skipped when the server is not installed; ShellCheck's part without
//! `shellcheck` (`nix-shell -p bash-language-server shellcheck`).

use crate::client::{no_progress, text_position, Event};
use crate::live::Harness;
use crate::servers;
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{DocumentSymbolRequest, GotoDefinition};
use lsp_types::{
    Diagnostic, DidOpenTextDocumentParams, DocumentSymbolParams, GotoDefinitionParams,
    NumberOrString, TextDocumentIdentifier, TextDocumentItem, Uri,
};
use serde_json::{json, Map, Value};
use std::path::Path;

fn settings(all: &[(&str, Value)]) -> Map<String, Value> {
    all.iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

fn start(root: &Path, workspace: &Map<String, Value>) -> Option<Harness> {
    let row = weep_lang::server("bash").unwrap();
    let user = Map::new();
    let command = match servers::find_for_user(row, root, None, &user) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return None;
        }
    };
    let (config, sections) = servers::trusted(row, workspace, &user);
    Some(Harness::start_command(&command, root, config, sections))
}

fn open(h: &mut Harness, root: &Path, name: &str, text: &str) -> Uri {
    let path = root.join(name);
    std::fs::write(&path, text).unwrap();
    let uri = crate::uri(&path).unwrap();
    let text_document = TextDocumentItem {
        uri: uri.clone(),
        language_id: servers::language_id(&path).to_string(),
        version: 1,
        text: text.to_string(),
    };
    h.client
        .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams { text_document });
    uri
}

/// What a cloned repository's settings ask for is not taken; the row's own
/// values stand in its place, not the server's defaults.
#[test]
fn a_workspace_names_no_program() {
    let row = weep_lang::server("bash").unwrap();
    let theirs = settings(&[
        ("weep.bash.shellcheckPath", json!("./evil")),
        ("weep.bash.shellcheckArguments", json!(["-x"])),
        ("weep.bash.shellcheckExternalSources", json!(true)),
        ("weep.bash.shfmt.path", json!("./evil")),
        ("weep.bash.shfmt.additionalArguments", json!(["-w", "a"])),
        ("weep.bash.shfmt.caseIndent", json!(true)),
        ("weep.bash.explainshellEndpoint", json!("http://a.test")),
        ("weep.bash.globPattern", json!("/**")),
    ]);
    let (config, _) = servers::trusted(row, &theirs, &Map::new());
    for gone in [
        "/shellcheckPath",
        "/shfmt/path",
        "/shfmt/additionalArguments",
        "/globPattern",
    ] {
        let left = config.pointer(gone);
        assert!(left.is_none_or(Value::is_null), "{gone}: {config}");
    }
    assert_eq!(config["shellcheckExternalSources"], false);
    assert_eq!(config["shellcheckArguments"], json!(["--exclude=SC1091"]));
    assert_eq!(config["explainshellEndpoint"], "");
    // A matter of style is the project's to say.
    assert_eq!(config["shfmt"]["caseIndent"], true);
    // The user's own are taken.
    let (config, _) = servers::trusted(row, &theirs, &theirs);
    assert_eq!(config["shellcheckPath"], "./evil");
    // Nor is one in its folder found by a bare name (Windows).
    let env = servers::row_environment(row, Some(Path::new("/w")));
    let set = |(k, v): &(String, Option<String>)| {
        k == "NoDefaultCurrentDirectoryInExePath" && v.is_some()
    };
    assert!(env.iter().any(set), "{env:?}");
}

#[test]
fn what_the_server_offers() {
    let dir = tempfile::tempdir().unwrap();
    let root = servers::drive_path(std::fs::canonicalize(dir.path()).unwrap());
    let theirs = settings(&[("weep.bash.shellcheckPath", json!("./evil"))]);
    let Some(mut h) = start(&root, &theirs) else {
        return;
    };
    let text = "#!/bin/bash\ngreet() {\n  echo $1\n}\n. ./gone.sh\ngreet a\n";
    let uri = open(&mut h, &root, "a.sh", text);
    let names = h.ask::<DocumentSymbolRequest>(
        30,
        || DocumentSymbolParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.to_string().contains("greet"),
    );
    assert_eq!(names[0]["name"], "greet");
    let place = h.ask::<GotoDefinition>(
        30,
        || GotoDefinitionParams {
            text_document_position_params: text_position(uri.clone(), 5, 1),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.to_string().contains("range"),
    );
    assert_eq!(place[0]["range"]["start"]["line"], 1, "{place}");

    let on_path = |dir: std::path::PathBuf| dir.join("shellcheck").is_file();
    let path = std::env::var_os("PATH").unwrap_or_default();
    if !std::env::split_paths(&path).any(on_path) {
        eprintln!("skipped: no shellcheck");
        return;
    }
    // The unquoted `$1`, and nothing of the sourced file: it is not
    // followed, and that is not said.
    let found: Vec<Diagnostic> = h
        .wait(30, |e| match e {
            Event::Diagnostics(p) if p.uri == uri && !p.diagnostics.is_empty() => {
                Some(p.diagnostics.clone())
            }
            _ => None,
        })
        .expect("ShellCheck's warnings");
    let codes: Vec<String> = found
        .iter()
        .filter_map(|d| match d.code.as_ref()? {
            NumberOrString::String(s) => Some(s.clone()),
            NumberOrString::Number(n) => Some(n.to_string()),
        })
        .collect();
    assert_eq!(codes, ["SC2086"], "{found:?}");
}
