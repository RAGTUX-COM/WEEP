//! The web pack's markup servers (`docs/web/markup.md`) against the real
//! ones: the HTML, CSS and JSON servers VS Code ships, each started from
//! its row of the language table as the app starts it. What is held here:
//! the settings each needs to work at all (a section answered as an
//! object, the JSON server's pushed), formatting on offer, the problems of
//! a style sheet, of a `<style>` and a `<script>` inside HTML and of a JSON
//! file, colours and links, and that a schema's address reaches WEEP as a
//! request and never the network.
//!
//! Skipped when the servers are not installed (`nix-shell -p
//! vscode-langservers-extracted` supplies the three).

use crate::client::{no_progress, text_position, Event};
use crate::live::Harness;
use crate::schemas::{self, Answer};
use crate::servers;
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{
    Completion, Formatting, HoverRequest, LinkedEditingRange, Rename, Request,
};
use lsp_types::{
    CompletionParams, Diagnostic, DidOpenTextDocumentParams, DocumentFormattingParams,
    FormattingOptions, HoverParams, LinkedEditingRangeParams, RenameParams, TextDocumentIdentifier,
    TextDocumentItem, Uri,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A row's server as the app starts it, with `user` as the settings file.
fn start(id: &str, root: &Path, user: &[(&str, Value)]) -> Option<Harness> {
    let row = weep_lang::server(id).unwrap();
    let command = match servers::find(row, root, None) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return None;
        }
    };
    let settings: serde_json::Map<String, Value> = user
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect();
    let config = servers::config(row, &settings);
    let sections = servers::sections(row, &settings);
    Some(Harness::start_command(&command, root, config, sections))
}

fn folder() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    // A path as a server's URI gives it back: on Windows without `\\?\`.
    let root = crate::servers::drive_path(std::fs::canonicalize(dir.path()).unwrap());
    (dir, root)
}

/// Writes `text` to `name` under `root` and opens it in the server, by
/// the language id the table gives the file.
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

/// The file's problems: what the server publishes for it after it was
/// opened. The three advertise `textDocument/diagnostic` to every client
/// and answer it only to one that declared the capability, which WEEP
/// does not (`crate::pull`): they publish, and the app's question gets an
/// error it passes over. A `vscode/content` request that arrives
/// meanwhile is answered by `content`, and its address kept in `asked`:
/// the JSON server holds its problems back until then.
fn problems(
    h: &mut Harness,
    uri: &Uri,
    asked: &mut Vec<String>,
    content: &dyn Fn(&str) -> Answer,
) -> Vec<Diagnostic> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        for event in h.client.poll() {
            match event {
                Event::Content { id, uri } => {
                    let answer = match content(&uri) {
                        Answer::Text(text) => Ok(Value::String(text)),
                        Answer::Refused(why) => Err(crate::ResponseError::new(1, why)),
                        Answer::Fetch => panic!("{uri} would be fetched"),
                    };
                    asked.push(uri);
                    h.client.respond(id, answer);
                }
                Event::Diagnostics(published) if &published.uri == uri => {
                    return published.diagnostics;
                }
                _ => {}
            }
        }
        assert!(
            Instant::now() < deadline,
            "no diagnostics for {}",
            uri.as_str()
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn no_content(uri: &str) -> Answer {
    panic!("the server asked for {uri}")
}

fn messages(found: &[Diagnostic]) -> Vec<String> {
    let line = |d: &Diagnostic| {
        format!(
            "{}:{}",
            d.source.as_deref().unwrap_or_default(),
            d.message.lines().next().unwrap_or_default()
        )
    };
    found.iter().map(line).collect()
}

fn format(h: &mut Harness, uri: &Uri) -> Vec<lsp_types::TextEdit> {
    let answer = h.ask::<Formatting>(
        60,
        || DocumentFormattingParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            options: FormattingOptions {
                tab_size: 2,
                insert_spaces: true,
                ..Default::default()
            },
            work_done_progress_params: no_progress(),
        },
        |v| v.is_array(),
    );
    serde_json::from_value(answer).unwrap()
}

fn colours(h: &mut Harness, uri: &Uri) -> Vec<String> {
    let answer = h.ask::<crate::color::DocumentColor>(
        60,
        || crate::color::params(uri.clone()),
        |v| v.is_array(),
    );
    crate::color::swatches(&answer)
        .iter()
        .map(|s| s.hex())
        .collect()
}

fn links(h: &mut Harness, uri: &Uri) -> Vec<crate::links::Link> {
    let answer = h.ask::<crate::links::DocumentLinkRequest>(
        60,
        || crate::links::params(uri.clone()),
        |v| v.is_array(),
    );
    crate::links::links(&answer)
}

const SHEET: &str = "@import \"other.css\";
:root { --main: #3366cc; }
.card { colr: red; color: var(--main); background: rgb(10 20 30 / 50%) }
";

#[test]
fn the_css_server_reads_css_scss_and_less() {
    let (_dir, root) = folder();
    let Some(mut css) = start("css", &root, &[]) else {
        return;
    };
    // What the app routes by.
    for method in [
        Formatting::METHOD,
        Rename::METHOD,
        HoverRequest::METHOD,
        Completion::METHOD,
        crate::color::DocumentColor::METHOD,
        crate::links::DocumentLinkRequest::METHOD,
    ] {
        assert!(css.client.provides(method), "{method}");
    }
    // Advertised, and answered with "unhandled" (see `problems`).
    assert!(css.client.capabilities().is_some_and(crate::pull::provided));
    let mut asked = Vec::new();
    let uri = open(&mut css, &root, "style.css", SHEET);
    // Its section is answered as an object: the server fails on `null`,
    // and then reports nothing at all.
    let found = messages(&problems(&mut css, &uri, &mut asked, &no_content));
    assert_eq!(found, ["css:Unknown property: 'colr'"]);
    assert_eq!(colours(&mut css, &uri), ["#3366cc", "#ff0000", "#0a141e80"]);
    let import = links(&mut css, &uri);
    assert_eq!(import.len(), 1);
    assert_eq!(
        import[0].target,
        crate::links::Target::File(root.join("other.css"), None)
    );
    let edits = format(&mut css, &uri);
    assert!(
        edits
            .iter()
            .any(|e| e.new_text.contains(".card {\n  colr: red;")),
        "{edits:?}"
    );
    // A custom property is renamed where it is declared and where it is used.
    let rename = css.ask::<Rename>(
        60,
        || RenameParams {
            text_document_position: text_position(uri.clone(), 1, 10),
            new_name: "--brand".into(),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert_eq!(rename["changes"][uri.as_str()].as_array().unwrap().len(), 2);
    // The dialects, each by its own section.
    let scss = open(
        &mut css,
        &root,
        "a.scss",
        "$c: #ff0000;\n.a { .b { color: $c; colr: 1 } }\n",
    );
    let found = messages(&problems(&mut css, &scss, &mut asked, &no_content));
    assert_eq!(found, ["scss:Unknown property: 'colr'"]);
    let less = open(
        &mut css,
        &root,
        "a.less",
        "@c: #ff0000;\n.a { .b { color: @c; colr: 1 } }\n",
    );
    let found = messages(&problems(&mut css, &less, &mut asked, &no_content));
    assert_eq!(found, ["less:Unknown property: 'colr'"]);
    // A setting of the user's reaches it: the lint rule turned off.
    css.client.shutdown();
    let quiet = [("weep.css.lint.unknownProperties", json!("ignore"))];
    let mut css = start("css", &root, &quiet).unwrap();
    let uri = open(&mut css, &root, "style.css", SHEET);
    let found = problems(&mut css, &uri, &mut asked, &no_content);
    assert!(found.is_empty(), "{found:?}");
    css.client.shutdown();
}

const PAGE: &str = "<!doctype html>
<html>
<head>
<link rel=\"stylesheet\" href=\"style.css\">
<style>
.card { colr: red; color: #3366cc; }
</style>
<script>
const n = 1;
n.toFixed(;
</script>
</head>
<body><div class=\"card\"><p>hi</p></div>
</body>
</html>
";

/// Whether the HTML server found is npm's `vscode-langservers-extracted`
/// (4.10.0, its last) with a fault of its own: `javascriptLibs.js` reads
/// TypeScript's `lib.*.d.ts` from `node_modules/node_modules/typescript/lib`
/// beside the package (a path of VS Code's source tree), which no npm install
/// has on any system. The distributions' builds have the library.
fn npm_package_without_the_library(root: &Path) -> bool {
    let row = weep_lang::server("html").unwrap();
    let Ok(program) = servers::find(row, root, None).map(|c| c.program) else {
        return false;
    };
    // `.bin/<name>`: a link into the package, on Windows a `.cmd` beside it.
    let real = std::fs::canonicalize(&program).unwrap_or(program);
    let Some(modules) = real.ancestors().find(|p| p.ends_with("node_modules")) else {
        return false;
    };
    let package = modules.join("vscode-langservers-extracted");
    package
        .join("lib/html-language-server/modes/javascriptLibs.js")
        .is_file()
        && !modules.join("node_modules/typescript/lib").is_dir()
}

#[test]
fn the_html_server_reads_a_style_and_a_script_inside_a_page() {
    let (_dir, root) = folder();
    let Some(mut html) = start("html", &root, &[]) else {
        return;
    };
    for method in [
        Formatting::METHOD,
        Rename::METHOD,
        HoverRequest::METHOD,
        Completion::METHOD,
        crate::color::DocumentColor::METHOD,
        crate::links::DocumentLinkRequest::METHOD,
    ] {
        assert!(html.client.provides(method), "{method}");
    }
    let mut asked = Vec::new();
    let uri = open(&mut html, &root, "index.html", PAGE);
    // The style's CSS and the script's JavaScript are its own business.
    let found = messages(&problems(&mut html, &uri, &mut asked, &no_content));
    assert_eq!(
        found,
        ["css:Unknown property: 'colr'", "javascript:')' expected."]
    );
    assert_eq!(colours(&mut html, &uri), ["#ff0000", "#3366cc"]);
    let href = links(&mut html, &uri);
    assert_eq!(href.len(), 1);
    assert_eq!(
        href[0].target,
        crate::links::Target::File(root.join("style.css"), None)
    );
    // Completion inside the style is CSS's, inside the script JavaScript's.
    let labels = |h: &mut Harness, line: u32, character: u32| -> Vec<String> {
        let answer = h.ask::<Completion>(
            60,
            || CompletionParams {
                text_document_position: text_position(uri.clone(), line, character),
                work_done_progress_params: no_progress(),
                partial_result_params: Default::default(),
                context: None,
            },
            |v| !v.is_null(),
        );
        let items = answer.get("items").unwrap_or(&answer).as_array().cloned();
        let label = |i: &Value| i["label"].as_str().map(str::to_string);
        items.unwrap_or_default().iter().filter_map(label).collect()
    };
    let in_style = labels(&mut html, 5, 9);
    assert!(
        in_style.contains(&"color".to_string()),
        "{:?}",
        &in_style[..in_style.len().min(8)]
    );
    let in_script = labels(&mut html, 9, 2);
    if npm_package_without_the_library(&root) {
        eprintln!(
            "note: npm's vscode-langservers-extracted looks for TypeScript's library where npm \
             never puts it: a page's script completes its own names only"
        );
        assert!(in_script.contains(&"n".to_string()), "{in_script:?}");
    } else {
        assert!(in_script.contains(&"toFixed".to_string()), "{in_script:?}");
    }
    let hover = html.ask::<HoverRequest>(
        60,
        || HoverParams {
            text_document_position_params: text_position(uri.clone(), 12, 8),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert!(crate::markup::hover_markdown(&serde_json::from_value(hover).unwrap()).contains("div"));
    // A tag's two names are one edit (left for the app: linked editing).
    let linked = html.ask::<LinkedEditingRange>(
        60,
        || LinkedEditingRangeParams {
            text_document_position_params: text_position(uri.clone(), 12, 8),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert_eq!(linked["ranges"].as_array().unwrap().len(), 2);
    // The whole page formatted, the embedded languages with it.
    let edits = format(&mut html, &uri);
    let text = edits
        .iter()
        .map(|e| e.new_text.as_str())
        .collect::<String>();
    assert!(text.contains("    .card {\n      colr: red;"), "{text}");
    assert!(text.contains("    const n = 1;"), "{text}");
    html.client.shutdown();
}

#[test]
fn the_json_server_formats_validates_and_asks_weep_for_a_schema() {
    let (dir, root) = folder();
    let Some(mut json) = start("json", &root, &[]) else {
        return;
    };
    let row = weep_lang::server("json").unwrap();
    // Without `provideFormatter` it would offer none.
    assert!(json.client.provides(Formatting::METHOD));
    assert!(json.client.provides(HoverRequest::METHOD));
    assert!(!json.client.provides(Rename::METHOD));
    let config = json.client.config().clone();
    let cache = dir.path().join("cache");
    let decide = |uri: &str| schemas::decide(uri, &config, row.defaults, Some(&cache));
    let mut asked = Vec::new();
    // A `package.json`: WEEP's own association names a schema on the web.
    // The server asks WEEP for it and is given the empty one: the syntax
    // error is reported, and nothing about a schema.
    let package = open(
        &mut json,
        &root,
        "package.json",
        "{\"name\": 1,\n \"x\": }\n",
    );
    let found = messages(&problems(&mut json, &package, &mut asked, &decide));
    assert_eq!(found, ["json:Value expected"]);
    assert_eq!(asked, ["https://json.schemastore.org/package.json"]);
    // A file that names its own: refused, and the file says why.
    let own = "{\"$schema\": \"https://example.org/own.schema.json\", \"a\": 1}\n";
    let named = open(&mut json, &root, "named.json", own);
    let found = messages(&problems(&mut json, &named, &mut asked, &decide));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("Unable to load schema"), "{found:?}");
    assert!(
        found[0].contains("weep.json.schemaDownload.enable"),
        "{found:?}"
    );
    assert_eq!(asked.last().unwrap(), "https://example.org/own.schema.json");
    // A schema kept from an earlier fetch answers without the network.
    let kept = "https://example.org/kept.schema.json";
    std::fs::create_dir_all(&cache).unwrap();
    std::fs::write(
        schemas::cache_file(&cache, kept),
        "{\"properties\": {\"port\": {\"type\": \"number\"}}}",
    )
    .unwrap();
    let text = format!("{{\"$schema\": \"{kept}\", \"port\": \"eighty\"}}\n");
    let cached = open(&mut json, &root, "cached.json", &text);
    let found = messages(&problems(&mut json, &cached, &mut asked, &decide));
    assert_eq!(found, [":Incorrect type. Expected \"number\"."]);
    // A schema in a file beside it is read by the server itself, and the
    // JSON Schema drafts are built in: neither is asked for.
    let before = asked.len();
    std::fs::write(
        root.join("local.schema.json"),
        "{\"$schema\": \"http://json-schema.org/draft-07/schema#\", \"required\": [\"name\"]}",
    )
    .unwrap();
    let local = open(
        &mut json,
        &root,
        "local.json",
        "{\"$schema\": \"./local.schema.json\"}\n",
    );
    let found = messages(&problems(&mut json, &local, &mut asked, &decide));
    assert_eq!(found, [":Missing property \"name\"."]);
    let draft = "{\"$schema\": \"http://json-schema.org/draft-07/schema#\", \"type\": 5}\n";
    let meta = open(&mut json, &root, "meta.json", draft);
    let found = problems(&mut json, &meta, &mut asked, &decide);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(asked.len(), before, "{asked:?}");
    // Comments are JSON's errors and no error in the files that take them.
    let commented = "{\n  // note\n  \"a\": 1\n}\n";
    let plain = open(&mut json, &root, "plain.json", commented);
    assert!(!problems(&mut json, &plain, &mut asked, &decide).is_empty());
    let config_file = open(&mut json, &root, "tsconfig.json", commented);
    let found = problems(&mut json, &config_file, &mut asked, &decide);
    assert!(found.is_empty(), "{found:?}");
    // Formatting.
    let edits = format(&mut json, &named);
    assert!(edits.iter().any(|e| e.new_text.contains('\n')), "{edits:?}");
    json.client.shutdown();
}

/// A Markdown file's HTML as the app tells it (`workspace/smart/embedded.rs`
/// in the app): a document no file is behind, everything but the HTML
/// blanked, each line where it was. The server documents a tag there.
#[test]
fn the_html_server_documents_a_tag_of_a_document_no_file_is_behind() {
    let (_dir, root) = folder();
    let Some(mut html) = start("html", &root, &[]) else {
        return;
    };
    let text = "       \n\n<h1 align=\"center\">\n  <img src=\"logo.png\" width=\"16\">\n  WEEP\n</h1>\n\n          \n";
    let path = root.join("README.md.weep-embedded.html");
    assert_eq!(servers::language_id(&path), "html");
    let uri = crate::uri(&path).unwrap();
    html.client
        .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: servers::language_id(&path).to_string(),
                version: 1,
                text: text.to_string(),
            },
        });
    let mut hover = |line: u32, column: u32| {
        let answer = html.ask::<HoverRequest>(
            60,
            || HoverParams {
                text_document_position_params: text_position(uri.clone(), line, column),
                work_done_progress_params: no_progress(),
            },
            |v| !v.is_null(),
        );
        crate::markup::hover_markdown(&serde_json::from_value(answer).unwrap())
    };
    let h1 = hover(2, 2);
    assert!(h1.contains("h1") && h1.contains("heading"), "{h1}");
    let img = hover(3, 4);
    assert!(img.contains("img"), "{img}");
    assert!(!path.exists());
}

/// Item 8 of `docs/platform-checks.md` below the GUI: the HTML server
/// installed into WEEP's folder by the install line the app runs on the
/// click (`servers::install_command`, run as the app runs it: in the
/// folder, standard input closed, `CREATE_NO_WINDOW` on Windows, where
/// the program is npm's `npm.cmd`), then found there and answering a
/// completion after `<`. npm is told to work offline (`npm_config_offline`),
/// so it installs from the npm cache the test is given
/// (`npm_config_cache`) and reaches no registry; skipped without npm, without
/// that cache, or when the cache lacks the package.
#[test]
fn the_html_server_installed_into_weeps_folder_answers() {
    let Some(cache) = std::env::var_os("npm_config_cache").filter(|c| !c.is_empty()) else {
        eprintln!("skipped: no npm_config_cache to install from offline");
        return;
    };
    let row = weep_lang::server("html").unwrap();
    let own = tempfile::tempdir().unwrap();
    let own = crate::servers::drive_path(std::fs::canonicalize(own.path()).unwrap());
    let Some(install) = servers::install_command(row, &own) else {
        eprintln!("skipped: no npm on PATH");
        return;
    };
    if cfg!(windows) {
        let ext = install.program.extension().and_then(|e| e.to_str());
        assert_eq!(ext.map(str::to_ascii_lowercase).as_deref(), Some("cmd"));
    }
    std::fs::create_dir_all(&install.cwd).unwrap();
    let mut command = std::process::Command::new(&install.program);
    command
        .args(&install.args)
        .current_dir(&install.cwd)
        .env("npm_config_cache", &cache)
        .env("npm_config_offline", "true")
        .env("npm_config_update_notifier", "false")
        .stdin(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let out = command.output().unwrap();
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        eprintln!(
            "skipped: the offline install failed (not in the cache?): {}",
            said.lines().last().unwrap_or_default()
        );
        return;
    }
    let (_dir, root) = folder();
    let found = servers::find(row, &root, Some(&own)).unwrap();
    assert!(
        found.program.starts_with(&own),
        "{}",
        found.program.display()
    );
    if cfg!(windows) {
        assert!(found.program.to_string_lossy().ends_with(".cmd"));
    }
    let settings = serde_json::Map::new();
    let mut html = Harness::start_command(
        &found,
        &root,
        servers::config(row, &settings),
        servers::sections(row, &settings),
    );
    let text = "<!doctype html>\n<html><body>\n<\n</body></html>\n";
    let uri = open(&mut html, &root, "index.html", text);
    let answer = html.ask::<Completion>(
        60,
        || CompletionParams {
            text_document_position: text_position(uri.clone(), 2, 1),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: None,
        },
        |v| !v.is_null(),
    );
    let items = answer.get("items").unwrap_or(&answer).as_array().cloned();
    let labels: Vec<String> = items
        .unwrap_or_default()
        .iter()
        .filter_map(|i| i["label"].as_str().map(str::to_string))
        .collect();
    assert!(labels.iter().any(|l| l == "div"), "{labels:?}");
    html.client.shutdown();
    drop(html);
    // The server's `node.exe` is gone with its client: on Windows the
    // job's kill reaches the one behind the `.cmd` shim's cmd.exe. Only
    // this test's processes name its own scratch folder.
    #[cfg(windows)]
    {
        let script = format!(
            "Get-CimInstance Win32_Process -Filter \"Name='node.exe'\" | \
             Where-Object {{ $_.CommandLine -like '*{}*' }} | \
             ForEach-Object {{ $_.ProcessId }}",
            own.display()
        );
        let left = || {
            let out = std::process::Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let ids = left();
            if ids.is_empty() {
                break;
            }
            assert!(Instant::now() < deadline, "node.exe left: {ids}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
