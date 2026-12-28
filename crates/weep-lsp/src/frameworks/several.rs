//! What the servers beside each other on one file answer to a rename,
//! inlay hints and links (`docs/web/frameworks.md`, "Several servers on one
//! file"): Tailwind's beside the CSS server's, Svelte's and Astro's. Vue's
//! two are in `vue.rs`, Python's in `python.rs`. The merging is
//! `crate::several`'s, `inlay::together`'s and the app's
//! (`workspace/smart/`).

use super::*;
use crate::links::{self, DocumentLinkRequest, Target};
use lsp_types::request::{InlayHintRequest, PrepareRenameRequest, Rename, Request};
use serde_json::json;

const TSCONFIG: &str = r#"{"compilerOptions": {"target": "ES2022", "module": "ESNext",
"moduleResolution": "Bundler", "strict": true, "noEmit": true}, "include": ["src/**/*"]}"#;

const PACKAGE: &str = r#"{"name": "p", "private": true, "type": "module"}"#;

/// The files the links of `uri` lead to, asked until there is one.
fn linked(h: &mut Harness, uri: &Uri) -> Vec<String> {
    let answer = h.ask::<DocumentLinkRequest>(
        60,
        || links::params(uri.clone()),
        |a| !links::links(a).is_empty(),
    );
    links::links(&answer)
        .into_iter()
        .map(|l| match l.target {
            Target::File(path, _) => path.file_name().unwrap().to_string_lossy().into_owned(),
            Target::Address(address) => address,
        })
        .collect()
}

/// A style sheet's links are two servers': `@import` the CSS server's,
/// `@config` Tailwind's. Neither renames nor hints beside the other.
#[test]
fn a_style_sheets_links_are_the_css_servers_and_tailwinds() {
    let (Some(css), Some(tailwind)) = (
        program("vscode-css-language-server"),
        program("tailwindcss-language-server"),
    ) else {
        eprintln!("skipped: no vscode-css-language-server or no tailwindcss-language-server");
        return;
    };
    let text =
        "@import './a.css';\n@import 'tailwindcss';\n@config './tailwind.config.js';\n.a { --b: 1 }\n";
    let (_dir, root) = project(&[
        ("app.css", text),
        ("a.css", ".x { color: red }\n"),
        ("tailwind.config.js", "export default { content: [] }\n"),
        ("package.json", PACKAGE),
    ]);
    let mut css = start("css", css, &root);
    let uri = open(&mut css, &root.join("app.css"), text);
    // `@import 'tailwindcss'` is a link to a file that is not there, which
    // the app passes over.
    assert_eq!(linked(&mut css, &uri), ["a.css", "tailwindcss"]);
    assert!(css.client.provides(Rename::METHOD));
    assert!(!css.client.provides(PrepareRenameRequest::METHOD));
    let mut tailwind = start("tailwind", tailwind, &root);
    let uri = open(&mut tailwind, &root.join("app.css"), text);
    assert_eq!(linked(&mut tailwind, &uri), ["tailwind.config.js"]);
    assert!(!tailwind.client.provides(Rename::METHOD));
    assert!(!tailwind.client.provides(InlayHintRequest::METHOD));
}

/// The edits of a rename by file name, each `line:character text`.
fn renamed(answer: &Value) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = answer["changes"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(uri, edits)| {
            let mut edits: Vec<String> = edits
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| {
                    let at = &e["range"]["start"];
                    let new = e["newText"].as_str().unwrap_or_default();
                    format!("{}:{} {new}", at["line"], at["character"])
                })
                .collect();
            edits.sort();
            (uri.rsplit('/').next().unwrap().to_string(), edits)
        })
        .collect();
    out.sort();
    out
}

fn rename(h: &mut Harness, uri: &Uri, at: (u32, u32)) -> Vec<(String, Vec<String>)> {
    let params = || lsp_types::RenameParams {
        text_document_position: position(uri, at),
        new_name: "other".into(),
        work_done_progress_params: no_progress(),
    };
    renamed(&h.ask::<Rename>(60, params, |v| !v.is_null()))
}

/// A Svelte component has one server that renames (Tailwind's and ESLint's
/// do not): what the component exports is renamed in the script files that
/// use it; a name it imports only in itself, as an alias, whatever the
/// settings say (the server's own rule).
#[test]
fn a_rename_in_a_svelte_component_reaches_its_script_users() {
    let (Some(server), Some(modules)) = (program("svelteserver"), node_modules()) else {
        eprintln!("skipped: no svelteserver or no WEEP_TEST_NODE_MODULES");
        return;
    };
    let app = "<script module lang=\"ts\">
  export function make(n: number) { return n }
</script>
<script lang=\"ts\">
  import { greet } from './lib';
</script>
<p>{greet('x')}</p>
";
    let main = "import { make } from './App.svelte';\nexport const q = make(1);\n";
    let (_dir, root) = project(&[
        ("src/App.svelte", app),
        ("src/main.ts", main),
        ("src/lib.ts", "export const greet = (n: string) => n;\n"),
        ("tsconfig.json", TSCONFIG),
        ("package.json", PACKAGE),
    ]);
    std::fs::create_dir_all(root.join("node_modules")).unwrap();
    link_folder(&modules.join("svelte"), &root.join("node_modules/svelte"));
    let mut h = start("svelte", server, &root);
    let uri = open(&mut h, &root.join("src/App.svelte"), app);
    let exported = rename(&mut h, &uri, after(app, "function mak"));
    let files: Vec<&str> = exported.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(files, ["App.svelte", "main.ts"], "{exported:?}");
    assert_eq!(exported[1].1, ["0:9 other", "1:17 other"]);
    let imported = rename(&mut h, &uri, after(app, "{ gree"));
    assert_eq!(imported.len(), 1, "{imported:?}");
    assert!(
        imported[0].1.contains(&"4:11 greet as other".to_string()),
        "{imported:?}"
    );
    // Its hints are its own; it has no links.
    assert!(h.client.provides(InlayHintRequest::METHOD));
    assert!(!h.client.provides(DocumentLinkRequest::METHOD));
}

/// An Astro page's one renaming server too. With the user's
/// `useAliasesForRenames` off a name it imports is renamed where it is
/// declared and in the script files.
#[test]
fn a_rename_in_an_astro_page_reaches_its_script_users() {
    let Some(server) = program("astro-ls") else {
        eprintln!("skipped: no astro-ls");
        return;
    };
    let page = "---\nimport { greet } from './lib';\n---\n<p>{greet('x')}</p>\n\
                <style>\n  @import './a.css';\n</style>\n";
    let main = "import { greet } from './lib';\nexport const r = greet('x');\n";
    let (_dir, root) = project(&[
        ("src/App.astro", page),
        ("src/main.ts", main),
        (
            "src/lib.ts",
            "export function greet(n: string) { return n }\n",
        ),
        ("src/a.css", ".x { color: red }\n"),
        ("tsconfig.json", TSCONFIG),
        ("package.json", PACKAGE),
    ]);
    let mut h = start("astro", server, &root);
    let off = json!({"preferences": {"useAliasesForRenames": false}});
    let sections = ["typescript", "javascript"].map(|s| (s.to_string(), off.clone()));
    h.client.set_sections(sections.into());
    let uri = open(&mut h, &root.join("src/App.astro"), page);
    let found = rename(&mut h, &uri, after(page, "{gree"));
    let files: Vec<&str> = found.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(files, ["App.astro", "lib.ts", "main.ts"], "{found:?}");
    assert_eq!(linked(&mut h, &uri), ["a.css"]);
    assert!(h.client.provides(InlayHintRequest::METHOD));
}
