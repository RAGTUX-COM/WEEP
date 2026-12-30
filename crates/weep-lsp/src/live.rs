//! Requests against clangd and rust-analyzer, on small fixture projects.
//! M9's requests against rust-analyzer:
//! what `related`, `flycheck`, `expand`, `hierarchy`, `impls` and
//! `editing` were written from. Each test skips a missing server.

use crate::client::{no_progress, text_position, Client, Event, RequestId, ResponseError};
use crate::position::Encoding;
use lsp_types::notification::{DidOpenTextDocument, DidSaveTextDocument};
use lsp_types::request::{DocumentHighlightRequest, Request};
use lsp_types::{
    DidOpenTextDocumentParams, DidSaveTextDocumentParams, DocumentHighlightParams,
    DocumentSymbolParams, PartialResultParams, Position, PublishDiagnosticsParams,
    TextDocumentIdentifier, TextDocumentItem, Uri,
};
use serde_json::{json, Value};
use std::path::Path;
use std::time::{Duration, Instant};

/// A temporary folder as the tools name it: links resolved (macOS's
/// temporary folder sits behind one), without the `\\?\` Windows resolves
/// to, which a JVM refuses as `user.home` or `-data` (`Bad pathname`).
pub(crate) fn real(dir: &Path) -> std::path::PathBuf {
    let path = std::fs::canonicalize(dir).unwrap();
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => std::path::PathBuf::from(plain),
        None => path,
    }
}

/// The inotify watches of the process `pid`.
#[cfg(target_os = "linux")]
pub(crate) fn inotify_watches(pid: u32) -> usize {
    std::fs::read_dir(format!("/proc/{pid}/fdinfo"))
        .unwrap()
        .flatten()
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .flat_map(|t| {
            t.lines()
                .map(|l| l.starts_with("inotify"))
                .collect::<Vec<_>>()
        })
        .filter(|is| *is)
        .count()
}

/// Tells `h`'s server what another program did to files (created 1,
/// changed 2, deleted 3), as the app does (`smart/watched.rs`).
pub(crate) fn tell(h: &mut Harness, changes: &[(&Path, u32)]) {
    use lsp_types::notification::{DidChangeWatchedFiles, Notification};
    let changes: Vec<Value> = changes
        .iter()
        .map(|(path, kind)| json!({"uri": crate::uri(path).unwrap(), "type": kind}))
        .collect();
    h.client
        .notify_raw(DidChangeWatchedFiles::METHOD, json!({ "changes": changes }));
}

pub(crate) struct Harness {
    pub(crate) client: Client,
    pub(crate) events: Vec<Event>,
    /// How far `wait` has looked.
    seen: usize,
}

/// The candidates for the gutter's marks of `text`, as the app makes them
/// from the syntax tree's declarations (`workspace/smart/marks.rs`): each
/// with the name of the type holding it, where there is one, and how the
/// grammar's language finds what a member implements.
pub(crate) fn targets_of(
    language: weep_syntax::Language,
    text: &str,
    enc: Encoding,
) -> (
    Vec<(crate::impls::Target, Option<lsp_types::Range>)>,
    Option<weep_syntax::relations::SuperVia>,
) {
    use weep_syntax::relations::Role;
    let tree = weep_syntax::SyntaxTree::parse(language, text).unwrap();
    let index = crate::edits::LineIndex::new(text);
    let range = |bytes: &std::ops::Range<usize>| {
        let chars = |b: usize| text[..b].chars().count();
        lsp_types::Range::new(
            index.position(chars(bytes.start), enc),
            index.position(chars(bytes.end), enc),
        )
    };
    let targets = tree
        .declarations(text)
        .into_iter()
        .map(|d| {
            let target = crate::impls::Target {
                subject: match d.role {
                    Role::Type => crate::impls::Subject::Type,
                    Role::Member => crate::impls::Subject::Member,
                    Role::Inheriting => crate::impls::Subject::Inheriting,
                },
                selection: range(&d.name_range),
                name: d.name,
                concrete: d.concrete,
                parts: d.parts,
            };
            (target, d.container.as_ref().map(range))
        })
        .collect();
    (targets, weep_syntax::relations::super_via(language))
}

impl Harness {
    fn start(root: &Path, config: Value) -> Option<Harness> {
        let command = crate::servers::rust_analyzer()?;
        Some(Harness::start_command(&command, root, config, Vec::new()))
    }

    /// Any server, ready (the web servers' tests, `web.rs`).
    pub(crate) fn start_command(
        command: &crate::ServerCommand,
        root: &Path,
        config: Value,
        sections: Vec<(String, Value)>,
    ) -> Harness {
        let mut client = Client::spawn(command, root, config, || {}).unwrap();
        client.set_sections(sections);
        let mut h = Harness {
            client,
            events: Vec::new(),
            seen: 0,
        };
        if h.wait(60, |e| matches!(e, Event::Ready).then_some(()))
            .is_none()
        {
            // What it said on its error output, the likeliest why.
            let said: Vec<&str> = h
                .events
                .iter()
                .filter_map(|e| match e {
                    Event::Log(line) => Some(line.as_str()),
                    _ => None,
                })
                .collect();
            panic!("the server did not become ready: {said:#?}");
        }
        h
    }

    /// Polls until `found` picks something out of the events not looked at
    /// yet, within `secs`.
    pub(crate) fn wait<T>(
        &mut self,
        secs: u64,
        mut found: impl FnMut(&Event) -> Option<T>,
    ) -> Option<T> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            self.events.extend(self.client.poll());
            while self.seen < self.events.len() {
                let e = &self.events[self.seen];
                self.seen += 1;
                if let Some(t) = found(e) {
                    return Some(t);
                }
            }
            if Instant::now() >= deadline || self.client.has_exited() {
                return None;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Polls for `secs`: the client answers the server's own requests
    /// (`workspace/configuration`) only when polled.
    pub(crate) fn settle(&mut self, secs: u64) {
        let deadline = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < deadline {
            self.events.extend(self.client.poll());
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// The events polled and not looked at yet, taken out (the web
    /// pack's step 7: a relay's requests).
    pub(crate) fn drain(&mut self) -> Vec<Event> {
        self.events.extend(self.client.poll());
        self.events.split_off(self.seen)
    }

    pub(crate) fn response(&mut self, id: RequestId, secs: u64) -> Result<Value, ResponseError> {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            self.events.extend(self.client.poll());
            if let Some(ix) = self
                .events
                .iter()
                .position(|e| matches!(e, Event::Response { id: got, .. } if *got == id))
            {
                let Event::Response { result, .. } = self.events.remove(ix) else {
                    unreachable!()
                };
                self.seen = self.seen.min(self.events.len());
                return result;
            }
            assert!(Instant::now() < deadline, "no answer to {id:?} in {secs} s");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Asks until `good` accepts the answer: while the workspace loads the
    /// server answers `null`, `[]` or "content modified".
    pub(crate) fn ask<R: Request>(
        &mut self,
        secs: u64,
        params: impl Fn() -> R::Params,
        good: impl Fn(&Value) -> bool,
    ) -> Value
    where
        R::Params: serde::Serialize,
    {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let id = self.client.request::<R>(params());
            match self.response(id, 60) {
                Ok(v) if good(&v) => return v,
                Ok(v) => assert!(
                    Instant::now() < deadline,
                    "{} never answered well: {v}",
                    R::METHOD
                ),
                Err(e) if e.code == -32801 => {}
                // FsAutoComplete, before its first check of the file ended.
                Err(e) if e.message.starts_with("No check results found") => {}
                Err(e) => panic!("{} answered an error: {e:?}", R::METHOD),
            }
            assert!(Instant::now() < deadline, "{} timed out", R::METHOD);
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn open(&mut self, uri: &Uri, text: &str) {
        self.client
            .notify::<DidOpenTextDocument>(DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: crate::language_id(&crate::path(uri).unwrap()).into(),
                    version: 1,
                    text: text.into(),
                },
            });
    }

    /// The flycheck progress events from now on until a check ends;
    /// the titles seen.
    fn check_ends(&mut self, secs: u64) -> Option<Vec<String>> {
        let mut titles = Vec::new();
        self.wait(secs, |e| match e {
            Event::Progress {
                token, title, done, ..
            } if crate::flycheck::is_flycheck(token) => {
                if !title.is_empty() && !titles.contains(title) {
                    titles.push(title.clone());
                }
                done.then_some(())
            }
            _ => None,
        })?;
        Some(titles)
    }

    fn check_begins(&mut self, secs: u64) -> Option<String> {
        self.wait(secs, |e| match e {
            Event::Progress {
                token, title, done, ..
            } if crate::flycheck::is_flycheck(token) && !done => Some(title.clone()),
            _ => None,
        })
    }

    /// The next diagnostics published for `uri` that `good` accepts.
    fn diagnostics(
        &mut self,
        uri: &Uri,
        secs: u64,
        good: impl Fn(&PublishDiagnosticsParams) -> bool,
    ) -> Option<PublishDiagnosticsParams> {
        self.wait(secs, |e| match e {
            Event::Diagnostics(p) if same_document(&p.uri, uri) && good(p) => Some(p.clone()),
            _ => None,
        })
    }
}

#[test]
fn clangd_serves_c_and_cpp_in_one_project() {
    use lsp_types::request::{Completion, GotoDefinition};
    use lsp_types::{CompletionParams, GotoDefinitionParams};

    let dir = tempfile::tempdir().unwrap();
    // The folder as clangd names it: macOS's temporary folder is a link
    // (`/var` into `/private/var`), and clangd answers with real paths.
    // Windows keeps the folder as given, where the real path would be a
    // verbatim one (`\\?\C:\...`); the definition below is compared by
    // real paths on every platform.
    let root = if cfg!(windows) {
        dir.path().to_path_buf()
    } else {
        std::fs::canonicalize(dir.path()).unwrap()
    };
    let root = root.as_path();
    let row = weep_lang::server("clangd").unwrap();
    let settings = serde_json::Map::from_iter([("lsp.clangd.arguments".into(), json!(["-j=1"]))]);
    let command = match crate::servers::find_for_user(row, root, None, &settings) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return;
        }
    };
    let mut h = Harness::start_command(
        &command,
        root,
        crate::servers::config(row, &settings),
        crate::servers::sections(row, &settings),
    );
    let header = root.join("point.h");
    std::fs::write(&header, "struct Point { int length; };\n").unwrap();
    for (name, param) in [("a.c", "struct Point p"), ("b.cpp", "const Point& p")] {
        let file = root.join(name);
        let text = format!("#include \"point.h\"\nint size({param}) {{\n  return p.len;\n}}\n");
        std::fs::write(&file, &text).unwrap();
        let uri = crate::uri(&file).unwrap();
        h.open(&uri, &text);
        h.diagnostics(&uri, 20, |p| {
            p.diagnostics
                .iter()
                .any(|d| d.range.start.line == 2 && d.message.contains("len"))
        })
        .expect("missing diagnostic for the unknown field");

        h.ask::<Completion>(
            10,
            || CompletionParams {
                text_document_position: text_position(uri.clone(), 2, 14),
                work_done_progress_params: no_progress(),
                partial_result_params: Default::default(),
                context: None,
            },
            |v| {
                v.get("items").unwrap_or(v).as_array().is_some_and(|items| {
                    items.iter().any(|item| {
                        item["filterText"] == "length"
                            || item["label"].as_str().is_some_and(|s| s.trim() == "length")
                    })
                })
            },
        );
        let column = text.lines().nth(1).unwrap().find("Point").unwrap() as u32;
        h.ask::<GotoDefinition>(
            10,
            || GotoDefinitionParams {
                text_document_position_params: text_position(uri.clone(), 1, column),
                work_done_progress_params: no_progress(),
                partial_result_params: Default::default(),
            },
            // The same file, however each side spells it: clangd answers
            // with the real path, and on Windows the temporary folder may
            // be given by a short name (`RUNNER~1`) or another drive case.
            |v| {
                let answered = v[0]["uri"].as_str().and_then(|uri| uri.parse::<Uri>().ok());
                let answered = answered.and_then(|uri| crate::path(&uri));
                answered.and_then(|path| std::fs::canonicalize(path).ok())
                    == std::fs::canonicalize(&header).ok()
            },
        );
    }

    // C and C++'s cheap extras: clangd's switch between a source and its
    // header, both ways, `null` where there is none; and the lines a
    // preprocessor condition leaves out, sent as `comment` tokens to a
    // client that declares no `inactiveRegionsCapabilities` (WEEP), so
    // they are drawn in the comment's colour.
    let (source, own_header) = (root.join("shape.cpp"), root.join("shape.h"));
    std::fs::write(&own_header, "int area();\n").unwrap();
    let text =
        "#include \"shape.h\"\nint area() {\n#if 0\n  return dead;\n#endif\n  return 1;\n}\n";
    std::fs::write(&source, text).unwrap();
    let uri = crate::uri(&source).unwrap();
    h.open(&uri, text);
    let same = |v: &Value, want: &Path| {
        crate::clangd::counterpart(v).and_then(|p| std::fs::canonicalize(p).ok())
            == std::fs::canonicalize(want).ok()
    };
    let doc = |uri: &lsp_types::Uri| lsp_types::TextDocumentIdentifier { uri: uri.clone() };
    h.ask::<crate::clangd::SwitchSourceHeader>(10, || doc(&uri), |v| same(v, &own_header));
    let header_uri = crate::uri(&own_header).unwrap();
    h.ask::<crate::clangd::SwitchSourceHeader>(10, || doc(&header_uri), |v| same(v, &source));
    let lonely = crate::uri(&root.join("b.cpp")).unwrap();
    h.ask::<crate::clangd::SwitchSourceHeader>(10, || doc(&lonely), Value::is_null);
    let legend = h
        .client
        .semantic_tokens_legend()
        .cloned()
        .expect("clangd's semantic tokens");
    h.ask::<lsp_types::request::SemanticTokensFullRequest>(
        10,
        || lsp_types::SemanticTokensParams {
            text_document: doc(&uri),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| {
            let data: Vec<lsp_types::SemanticToken> = v
                .get("data")
                .and_then(|d| {
                    serde_json::from_value::<lsp_types::SemanticTokens>(json!({"data": d})).ok()
                })
                .map(|t| t.data)
                .unwrap_or_default();
            crate::semantic::decode(&data, &legend).iter().any(|t| {
                t.line == 3
                    && t.kind == "comment"
                    && crate::semantic::fleet_attribute(&t.kind, &t.modifiers) == Some("comment")
            })
        },
    );
}

#[test]
fn jig_reports_its_load_errors_on_unsaved_text() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let row = weep_lang::server("jig").unwrap();
    let settings = serde_json::Map::new();
    let command = match crate::servers::find_for_user(row, &root, None, &settings) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return;
        }
    };
    // A jig from before `--lsp` would refuse the option.
    let help = std::process::Command::new(&command.program)
        .arg("--help")
        .output();
    if !help.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("--lsp")) {
        eprintln!("skipped: the jig on PATH has no --lsp");
        return;
    }
    let mut h = Harness::start_command(
        &command,
        &root,
        crate::servers::config(row, &settings),
        crate::servers::sections(row, &settings),
    );
    let jigfile = root.join("jigfile");
    std::fs::write(&jigfile, "build:\n    echo ok\n").unwrap();
    let uri = crate::uri(&jigfile).unwrap();
    // The editor's text, not the disk's: a dependency that is no recipe.
    h.open(&uri, "build: tset\n    echo ok\n\ntest:\n    echo test\n");
    let published = h
        .diagnostics(&uri, 20, |p| !p.diagnostics.is_empty())
        .expect("jig's diagnostic for the unknown dependency");
    let problem = &published.diagnostics[0];
    assert_eq!(problem.range.start, Position::new(0, 7));
    assert!(problem.message.contains("`tset`"), "{}", problem.message);
}

fn write_crate(root: &Path, name: &str, main: &str, build: Option<&str>) {
    std::fs::write(
        root.join("Cargo.toml"),
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\n"),
    )
    .unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.rs"), main).unwrap();
    if let Some(build) = build {
        std::fs::write(root.join("build.rs"), build).unwrap();
    }
}

/// The position of the `nth` (0-based) `needle` in `text`, `delta` chars on.
fn at(text: &str, needle: &str, nth: usize, delta: usize, enc: Encoding) -> Position {
    let byte = text
        .match_indices(needle)
        .nth(nth)
        .unwrap_or_else(|| panic!("{needle:?} #{nth}"))
        .0;
    crate::position_of(text, text[..byte].chars().count() + delta, enc)
}

const SHAPES: &str = r#"trait Shape {
    fn area(&self) -> f64;
    fn name(&self) -> String {
        String::from("shape")
    }
}

struct Square(f64);

impl Shape for Square {
    fn area(&self) -> f64 {
        self.0 * self.0
    }
}

impl Square {
    fn side(&self) -> f64 {
        self.0
    }
}

fn fact(n: u64) -> u64 {
    if n == 0 {
        return 1;
    }
    n * fact(n - 1)
}

fn helper() -> u64 {
    let x = {
        fact(3)
    };
    x
}

fn main() {
    // a comment here
    let v = vec![1, 2, 3];
    let sq = Square(2.0);
    println!("{} {} {} {:?}", sq.area(), sq.side(), helper(), v);
    let s = String::new();
    drop(s);
}
"#;

#[test]
fn m9_requests_against_rust_analyzer() {
    let dir = tempfile::tempdir().unwrap();
    write_crate(dir.path(), "shapes", SHAPES, None);
    let config = json!({"checkOnSave": false, "cachePriming": {"enable": false}});
    let Some(mut h) = Harness::start(dir.path(), config) else {
        eprintln!("rust-analyzer is not installed; skipping");
        return;
    };
    let enc = h.client.encoding();
    let caps = h.client.capabilities().unwrap().clone();
    assert!(crate::hierarchy::provided(&caps));
    for name in [
        "joinLines",
        "moveItem",
        "matchingBrace",
        "onEnter",
        "externalDocs",
    ] {
        assert!(crate::editing::offers(&caps, name), "{name}");
    }
    let path = dir.path().join("src/main.rs");
    let uri = crate::uri(&path).unwrap();
    let text = SHAPES;
    h.open(&uri, text);
    let doc = || TextDocumentIdentifier { uri: uri.clone() };
    let tp = |p: Position| text_position(uri.clone(), p.line, p.character);

    // Macro expansion, recursive: `println!` down to `format_args_nl!`.
    use crate::expand::ExpandMacro;
    let answer = h.ask::<ExpandMacro>(
        180,
        || tp(at(text, "println!", 0, 3, enc)),
        |v| !v.is_null(),
    );
    let expanded = crate::expand::parse(&answer).unwrap();
    assert_eq!(expanded.name, "println!");
    assert!(
        expanded.expansion.contains("_print"),
        "{}",
        expanded.expansion
    );
    let vec = crate::expand::parse(&h.ask::<ExpandMacro>(
        30,
        || tp(at(text, "vec!", 0, 1, enc)),
        |v| !v.is_null(),
    ))
    .unwrap();
    assert_eq!(vec.name, "vec!");
    let id = h
        .client
        .request::<ExpandMacro>(tp(at(text, "fact(3)", 0, 1, enc)));
    assert_eq!(h.response(id, 30).unwrap(), Value::Null);

    // Call hierarchy on `fact`: called by itself and `helper`.
    use crate::hierarchy::{self, CallHierarchyIncomingCalls, CallHierarchyOutgoingCalls};
    let prepared = h.ask::<hierarchy::CallHierarchyPrepare>(
        60,
        || hierarchy::prepare_params(uri.clone(), at(text, "fact(n", 0, 1, enc)),
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let items = hierarchy::items(&prepared);
    assert_eq!(items.len(), 1);
    let fact = &items[0];
    assert_eq!(fact.name, "fact");
    assert_eq!(fact.detail.as_deref(), Some("fn fact(n: u64) -> u64"));
    let id = h
        .client
        .request::<CallHierarchyIncomingCalls>(hierarchy::incoming_params(fact));
    let callers = hierarchy::incoming(&h.response(id, 30).unwrap());
    let mut names: Vec<&str> = callers.iter().map(|c| c.item.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["fact", "helper"]);
    let from_helper = callers.iter().find(|c| c.item.name == "helper").unwrap();
    let index = crate::edits::LineIndex::new(text);
    let site = hierarchy::spans(&from_helper.sites, &index, enc);
    let call = text[..text.find("fact(3)").unwrap()].chars().count();
    assert_eq!(site, vec![call..call + 4]);
    let id = h
        .client
        .request::<CallHierarchyOutgoingCalls>(hierarchy::outgoing_params(fact));
    let callees = hierarchy::outgoing(&h.response(id, 30).unwrap());
    let recursion = hierarchy::recursive_sites(fact, &callees);
    assert_eq!(recursion.len(), 1);
    assert_eq!(recursion[0].start, at(text, "fact(n - 1)", 0, 0, enc));
    // Nothing on a macro call.
    let id = h
        .client
        .request::<hierarchy::CallHierarchyPrepare>(hierarchy::prepare_params(
            uri.clone(),
            at(text, "println!", 0, 1, enc),
        ));
    assert!(hierarchy::items(&h.response(id, 30).unwrap()).is_empty());

    // rust-analyzer has no type hierarchy: it is never asked for one.
    assert!(!h.client.provides(hierarchy::TypeHierarchyPrepare::METHOD));
    assert!(h.client.provides(impls::GotoImplementation::METHOD));
    assert!(h.client.provides(impls::GotoDeclaration::METHOD));

    // The implementation marks, at the declarations the syntax tree
    // names; the outline is only the recursion mark's.
    use crate::impls::{self, MarkKind, Subject};
    let outline = h.ask::<impls::DocumentSymbolRequest>(
        30,
        || DocumentSymbolParams {
            text_document: doc(),
            work_done_progress_params: no_progress(),
            partial_result_params: PartialResultParams::default(),
        },
        |v| v.as_array().is_some_and(|a| !a.is_empty()),
    );
    let symbols = impls::symbols(&outline);
    assert!(!symbols.is_empty(), "a nested outline: {outline}");
    let (targets, via) = targets_of(weep_syntax::Language::Rust, text, enc);
    assert_eq!(via, Some(weep_syntax::relations::SuperVia::Declaration));
    let seen: Vec<(Subject, &str)> = targets
        .iter()
        .map(|(t, _)| (t.subject, t.name.as_str()))
        .collect();
    assert_eq!(
        seen,
        [
            (Subject::Type, "Shape"),
            (Subject::Member, "area"),
            (Subject::Member, "name"),
            (Subject::Type, "Square"),
            (Subject::Inheriting, "area"),
        ]
    );
    let mut marks = Vec::new();
    for (t, _) in &targets {
        let answer = match t.subject {
            Subject::Inheriting => {
                let id = h.client.request::<impls::GotoDeclaration>(t.params(&uri));
                h.response(id, 30).unwrap()
            }
            _ => {
                let id = h
                    .client
                    .request::<impls::GotoImplementation>(t.params(&uri));
                h.response(id, 30).unwrap()
            }
        };
        marks.push(impls::mark(t, &uri, &answer));
    }
    let impl_line = at(text, "impl Shape", 0, 0, enc).line;
    let trait_mark = marks[0].as_ref().expect("Shape is implemented");
    assert_eq!(trait_mark.kind, MarkKind::Implemented);
    assert_eq!(trait_mark.targets[0].range.start.line, impl_line);
    let area = marks[1].as_ref().expect("Shape::area is implemented");
    assert_eq!(
        area.targets[0].range.start,
        at(text, "area(&self) -> f64 {", 0, 0, enc)
    );
    assert_eq!(marks[2], None, "a default method nobody overrides");
    let square = marks[3].as_ref().expect("Square has impls");
    let mut lines: Vec<u32> = square.targets.iter().map(|l| l.range.start.line).collect();
    lines.sort();
    assert_eq!(lines, [impl_line, at(text, "impl Square", 0, 0, enc).line]);
    let implements = marks[4].as_ref().expect("the impl's area implements");
    assert_eq!(implements.kind, MarkKind::Implements);
    assert_eq!(
        implements.targets[0].range.start,
        at(text, "area(&self) -> f64;", 0, 0, enc)
    );
    // An inherent impl's item: its declaration is itself.
    let id = h
        .client
        .request::<impls::GotoDeclaration>(lsp_types::GotoDefinitionParams {
            text_document_position_params: tp(at(text, "side(&self)", 0, 0, enc)),
            work_done_progress_params: no_progress(),
            partial_result_params: PartialResultParams::default(),
        });
    let answer = h.response(id, 30).unwrap();
    let side = lsp_types::Range::new(
        at(text, "side(&self)", 0, 0, enc),
        at(text, "side(&self)", 0, 4, enc),
    );
    assert_eq!(impls::locations(&answer)[0].range, side);
    // Recursion from an outline item, without a prepare.
    let fact_symbol = symbols.iter().find(|s| s.name == "fact").unwrap();
    let item = hierarchy::item_for_symbol(&uri, fact_symbol).unwrap();
    let id = h
        .client
        .request::<CallHierarchyOutgoingCalls>(hierarchy::outgoing_params(&item));
    let callees = hierarchy::outgoing(&h.response(id, 30).unwrap());
    assert_eq!(hierarchy::recursive_sites(&item, &callees).len(), 1);
    let helper_symbol = symbols.iter().find(|s| s.name == "helper").unwrap();
    let item = hierarchy::item_for_symbol(&uri, helper_symbol).unwrap();
    let id = h
        .client
        .request::<CallHierarchyOutgoingCalls>(hierarchy::outgoing_params(&item));
    let callees = hierarchy::outgoing(&h.response(id, 30).unwrap());
    assert!(hierarchy::recursive_sites(&item, &callees).is_empty());

    // Exit points: `fn` gives itself, the `return` and the tail.
    let id = h
        .client
        .request::<DocumentHighlightRequest>(DocumentHighlightParams {
            text_document_position_params: tp(at(text, "fn fact", 0, 1, enc)),
            work_done_progress_params: no_progress(),
            partial_result_params: PartialResultParams::default(),
        });
    let answer: Vec<lsp_types::DocumentHighlight> =
        serde_json::from_value(h.response(id, 30).unwrap()).unwrap();
    let mut starts: Vec<Position> = answer.iter().map(|d| d.range.start).collect();
    starts.sort_by_key(|p| (p.line, p.character));
    assert_eq!(
        starts,
        [
            at(text, "fn fact", 0, 0, enc),
            at(text, "return 1", 0, 0, enc),
            at(text, "n * fact", 0, 0, enc),
        ]
    );

    // Editing extensions.
    use crate::editing::{self, Direction};
    let open_brace = at(text, "let x = {", 0, 9, enc);
    let id = h
        .client
        .request::<editing::JoinLines>(editing::JoinLinesParams {
            text_document: doc(),
            ranges: vec![lsp_types::Range::new(open_brace, open_brace)],
        });
    let edits: Vec<lsp_types::TextEdit> =
        serde_json::from_value(h.response(id, 30).unwrap()).unwrap();
    let joined = crate::apply(text, &crate::changes(text, &edits, enc));
    assert!(joined.contains("let x = fact(3);\n"), "{joined}");

    let id = h
        .client
        .request::<editing::MoveItem>(editing::MoveItemParams {
            text_document: doc(),
            range: lsp_types::Range::new(
                at(text, "helper() -> u64", 0, 0, enc),
                at(text, "helper() -> u64", 0, 0, enc),
            ),
            direction: Direction::Up,
        });
    let edits: Vec<editing::SnippetTextEdit> =
        serde_json::from_value(h.response(id, 30).unwrap()).unwrap();
    let (changes, caret) = editing::snippet_changes(text, &edits, enc);
    let moved = crate::apply(text, &changes);
    assert!(
        moved.find("fn helper").unwrap() < moved.find("fn fact").unwrap(),
        "{moved}"
    );
    let caret = caret.expect("a caret");
    let chars: String = moved.chars().skip(caret).take(6).collect();
    assert_eq!(chars, "helper");

    let close = at(text, "if n == 0 {", 0, 10, enc);
    let id = h
        .client
        .request::<editing::MatchingBrace>(editing::MatchingBraceParams {
            text_document: doc(),
            positions: vec![close],
        });
    let matched: Vec<Position> = serde_json::from_value(h.response(id, 30).unwrap()).unwrap();
    assert_eq!(matched, [at(text, "    }\n    n * fact", 0, 4, enc)]);

    // Inside a line comment it continues; at its end it leaves Enter to
    // the editor.
    let in_comment = at(text, "a comment here", 0, 5, enc);
    let id = h.client.request::<editing::OnEnter>(tp(in_comment));
    let edits: Option<Vec<editing::SnippetTextEdit>> =
        serde_json::from_value(h.response(id, 30).unwrap()).unwrap();
    let (changes, caret) = editing::snippet_changes(text, &edits.unwrap(), enc);
    let entered = crate::apply(text, &changes);
    assert!(
        entered.contains("// a com\n    // ment here\n"),
        "{entered}"
    );
    let caret = caret.expect("a caret");
    let after: String = entered.chars().skip(caret).take(4).collect();
    assert_eq!(after, "ment");
    let id = h
        .client
        .request::<editing::OnEnter>(tp(at(text, "a comment here", 0, 14, enc)));
    assert_eq!(h.response(id, 30).unwrap(), Value::Null);
    let id = h
        .client
        .request::<editing::OnEnter>(tp(at(text, "let v", 0, 3, enc)));
    assert_eq!(h.response(id, 30).unwrap(), Value::Null);

    let answer = h.ask::<editing::ExternalDocs>(
        30,
        || tp(at(text, "String::new", 0, 2, enc)),
        |v| editing::docs(v).is_some(),
    );
    let docs = editing::docs(&answer).unwrap();
    assert!(
        docs.web
            .as_deref()
            .is_some_and(|w| w.contains("String.html")),
        "{answer}"
    );

    h.client.shutdown();
    h.wait(20, |e| matches!(e, Event::Exited(_)).then_some(()));
}

const MOVED: &str = r#"fn main() {
    let s = String::from("x");
    let t = s;
    println!("{s} {t}");
    let flag = t.is_empty();
    if flag == true {
        println!("empty");
    }
}
"#;

/// Sleeps while a file named `slow` exists, so a check can be cancelled
/// in flight.
const SLOW_BUILD: &str = r#"fn main() {
    println!("cargo:rerun-if-changed=slow");
    if std::path::Path::new("slow").exists() {
        std::thread::sleep(std::time::Duration::from_secs(90));
    }
}
"#;

#[test]
fn flycheck_against_rust_analyzer() {
    let dir = tempfile::tempdir().unwrap();
    write_crate(dir.path(), "moved", MOVED, Some(SLOW_BUILD));
    let config = json!({"cachePriming": {"enable": false}});
    let Some(mut h) = Harness::start(dir.path(), config) else {
        eprintln!("rust-analyzer is not installed; skipping");
        return;
    };
    let enc = h.client.encoding();
    let path = dir.path().join("src/main.rs");
    let uri = crate::uri(&path).unwrap();
    h.open(&uri, MOVED);
    let has = |code: &'static str| {
        move |p: &PublishDiagnosticsParams| {
            p.diagnostics
                .iter()
                .any(|d| d.code == Some(lsp_types::NumberOrString::String(code.into())))
        }
    };

    // The check runs once the workspace is loaded, as `cargo check`.
    let title = h.check_begins(300).expect("a check after loading");
    assert_eq!(title, "cargo check");
    // The client is ahead of the events read here: on a warm cache the
    // check's end may have been polled with its begin.
    let ended = h.events[h.seen..].iter().any(|e| {
        matches!(e, Event::Progress { token, done: true, .. } if crate::flycheck::is_flycheck(token))
    });
    assert!(ended || h.client.flycheck().is_running());
    let published = h
        .diagnostics(&uri, 300, has("E0382"))
        .expect("the borrow error");
    assert!(h.check_ends(300).is_some());
    assert!(!h.client.flycheck().is_running());
    assert!(h.client.flycheck().finished >= 1);

    let index = crate::edits::LineIndex::new(MOVED);
    let details: Vec<crate::related::Detail> = published
        .diagnostics
        .iter()
        .map(|d| crate::related::detail(d, &uri, &index, enc))
        .collect();
    use crate::related::{Origin, Role};
    let primary = details
        .iter()
        .find(|d| d.role == Role::Primary && d.code.as_deref() == Some("E0382"))
        .expect("the primary");
    assert_eq!(primary.headline, "borrow of moved value: `s`");
    assert_eq!(
        primary.more.as_deref(),
        Some("value borrowed here after move")
    );
    assert_eq!(primary.origin, Origin::Rustc);
    assert!(primary
        .link
        .as_deref()
        .is_some_and(|l| l.ends_with("#E0382")));
    assert!(primary
        .rendered
        .as_deref()
        .is_some_and(|r| r.starts_with("error[E0382]: borrow of moved value")));
    let moved_at = MOVED[..MOVED.find("s;").unwrap()].chars().count();
    let labels: Vec<_> = primary.labels().collect();
    assert!(
        labels
            .iter()
            .any(|(r, m)| **r == (moved_at..moved_at + 1) && *m == "value moved here"),
        "{labels:?}"
    );
    assert!(primary
        .notes
        .iter()
        .any(|n| n.kind == crate::related::NoteKind::Macro));
    assert!(details.iter().any(|d| matches!(d.role, Role::Echo { .. })));
    assert!(details
        .iter()
        .any(|d| matches!(d.role, Role::MacroCall { .. })));

    // Clear: the check's diagnostics go.
    h.client.notify::<crate::flycheck::ClearFlycheck>(());
    h.diagnostics(&uri, 30, |p| p.diagnostics.is_empty())
        .expect("cleared");

    // Clippy, switched on the running server, then run by hand. Its lints
    // come only from a crate without errors: the move is fixed on disk
    // (the check reads the disk).
    let fixed = MOVED.replace("{s} {t}", "{t}");
    std::fs::write(&path, &fixed).unwrap();
    let index = crate::edits::LineIndex::new(&fixed);
    let config = crate::flycheck::with_command(h.client.config(), "clippy");
    h.client.set_config(config);
    assert_eq!(crate::flycheck::command(h.client.config()), "clippy");
    // The server asks for the new settings, answered while polled.
    h.settle(2);
    h.client
        .notify::<crate::flycheck::RunFlycheck>(crate::flycheck::RunFlycheckParams {
            text_document: Some(TextDocumentIdentifier { uri: uri.clone() }),
        });
    let title = h.check_begins(60).expect("a clippy check");
    assert_eq!(title, "cargo clippy");
    let published = h
        .diagnostics(&uri, 300, has("bool_comparison"))
        .expect("clippy's lint");
    let lint = published
        .diagnostics
        .iter()
        .find(|d| d.code == Some(lsp_types::NumberOrString::String("bool_comparison".into())))
        .unwrap();
    let lint = crate::related::detail(lint, &uri, &index, enc);
    assert_eq!(lint.origin, Origin::Clippy);
    assert!(lint.link.as_deref().is_some_and(|l| l.contains("clippy")));
    assert!(h.check_ends(300).is_some());

    // Cancel a check in flight: its end comes long before the build
    // script would let it finish.
    std::fs::write(dir.path().join("slow"), "").unwrap();
    h.client
        .notify::<crate::flycheck::RunFlycheck>(crate::flycheck::RunFlycheckParams::default());
    h.check_begins(60).expect("a check to cancel");
    h.settle(3);
    assert!(h.client.flycheck().is_running());
    let cancelled = Instant::now();
    h.client.notify::<crate::flycheck::CancelFlycheck>(());
    assert!(h.check_ends(45).is_some(), "the cancelled check's end");
    assert!(cancelled.elapsed() < Duration::from_secs(45));
    assert!(!h.client.flycheck().is_running());
    std::fs::remove_file(dir.path().join("slow")).unwrap();

    // On-save off: a save checks nothing, a run still checks.
    let config = crate::flycheck::with_on_save(h.client.config(), false);
    h.client.set_config(config);
    h.settle(2);
    h.client
        .notify::<DidSaveTextDocument>(DidSaveTextDocumentParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            text: None,
        });
    assert_eq!(h.check_begins(10), None, "no check on save");
    h.client
        .notify::<crate::flycheck::RunFlycheck>(crate::flycheck::RunFlycheckParams::default());
    assert!(h.check_begins(60).is_some());
    assert!(h.check_ends(300).is_some());

    h.client.shutdown();
    h.wait(20, |e| matches!(e, Event::Exited(_)).then_some(()));
}

/// A project in a folder whose name lsp-types' `Uri` takes only encoded:
/// rust-analyzer answers with its `[` and `]` raw (the `url` crate writes
/// them so), which `file_uri::repair_json` mends on the way in, so its
/// diagnostics and a definition in another file arrive, under the URIs
/// WEEP names the files by.
#[test]
fn a_folder_named_with_brackets_against_rust_analyzer() {
    use lsp_types::request::GotoDefinition;
    use lsp_types::{GotoDefinitionParams, GotoDefinitionResponse};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("my [crate] naïve");
    std::fs::create_dir_all(&root).unwrap();
    let main = "mod other;\n\nfn main() {\n    other::helper();\n    let x = ;\n}\n";
    write_crate(&root, "brackets", main, None);
    std::fs::write(root.join("src/other.rs"), "pub fn helper() {}\n").unwrap();
    let config = json!({"checkOnSave": false, "cachePriming": {"enable": false}});
    let Some(mut h) = Harness::start(&root, config) else {
        eprintln!("rust-analyzer is not installed; skipping");
        return;
    };
    let enc = h.client.encoding();
    let uri = crate::uri(&root.join("src/main.rs")).unwrap();
    assert!(
        uri.as_str().contains("%5Bcrate%5D%20na%C3%AFve"),
        "{}",
        uri.as_str()
    );
    h.open(&uri, main);
    // The syntax error, published for the URI WEEP sent.
    assert!(
        h.diagnostics(&uri, 120, |p| !p.diagnostics.is_empty())
            .is_some(),
        "no diagnostics for {}",
        uri.as_str()
    );
    let answer = h.ask::<GotoDefinition>(
        120,
        || GotoDefinitionParams {
            text_document_position_params: text_position(
                uri.clone(),
                at(main, "helper", 0, 1, enc).line,
                at(main, "helper", 0, 1, enc).character,
            ),
            work_done_progress_params: no_progress(),
            partial_result_params: PartialResultParams::default(),
        },
        |v| !v.is_null() && v.as_array().is_none_or(|a| !a.is_empty()),
    );
    let target = match serde_json::from_value::<GotoDefinitionResponse>(answer).unwrap() {
        GotoDefinitionResponse::Scalar(l) => l.uri,
        GotoDefinitionResponse::Array(l) => l[0].uri.clone(),
        GotoDefinitionResponse::Link(l) => l[0].target_uri.clone(),
    };
    let other = root.join("src/other.rs");
    assert_eq!(Some(&target), crate::uri(&other).as_ref());
    assert_eq!(crate::path(&target).as_deref(), Some(other.as_path()));
}

/// Whether two URIs name one document: the same file by its path, as the
/// app matches a server's URIs (FsAutoComplete and roslyn-ls answer a
/// Windows file as `file:///c%3A/…` to WEEP's `file:///c:/…`), else the
/// same text.
pub(crate) fn same_document(a: &Uri, b: &Uri) -> bool {
    match (crate::path(a), crate::path(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

const SHAPES_HPP: &str = "#pragma once
#include <string>

struct Shape {
  virtual ~Shape() = default;
  virtual double area() const = 0;
};

struct Base : Shape {
  virtual std::string describe() const { return \"shape\"; }
};
";

const SQUARE_CPP: &str = "#include \"shapes.hpp\"

struct Square : Base {
  double area() const override { return 4; }
  std::string describe() const override { return \"square\"; }
};

struct Circle : Shape {
  double area() const override { return 3; }
};

int main() {
  Square s;
  return s.area() > 0 ? 0 : 1;
}
";

/// The type hierarchy and the gutter's marks against the real clangd
/// (21.1.8, 2026-12-24): `typeHierarchyProvider: true` in its
/// `initialize` answer. Its items carry `data` (the symbol's id and its
/// parents', nested), which a supertypes request reads the answer from;
/// every type's kind is the one it was declared with (a `struct`: 23);
/// on a member's name it prepares the type holding it, and `[]` where no
/// type is. `textDocument/implementation` answers the derived types of a
/// type and the overriding functions of a virtual one.
#[test]
fn clangd_draws_a_type_hierarchy_and_answers_the_marks() {
    use crate::hierarchy as hy;
    use lsp_types::SymbolKind;
    use types::File;
    let dir = tempfile::tempdir().unwrap();
    let root = if cfg!(windows) {
        dir.path().to_path_buf()
    } else {
        std::fs::canonicalize(dir.path()).unwrap()
    };
    let root = root.as_path();
    let row = weep_lang::server("clangd").unwrap();
    let settings = serde_json::Map::from_iter([("lsp.clangd.arguments".into(), json!(["-j=1"]))]);
    let command = match crate::servers::find_for_user(row, root, None, &settings) {
        Ok(command) => command,
        Err(missing) => {
            eprintln!("skipped: {}", missing.summary());
            return;
        }
    };
    std::fs::write(root.join("compile_flags.txt"), "-std=c++17\n").unwrap();
    let mut files = Vec::new();
    for (name, text) in [("shapes.hpp", SHAPES_HPP), ("square.cpp", SQUARE_CPP)] {
        std::fs::write(root.join(name), text).unwrap();
        files.push(File {
            uri: crate::uri(&root.join(name)).unwrap(),
            text,
            language: weep_syntax::Language::Cpp,
        });
    }
    let mut h = Harness::start_command(
        &command,
        root,
        crate::servers::config(row, &settings),
        crate::servers::sections(row, &settings),
    );
    assert!(h.client.provides(hy::TypeHierarchyPrepare::METHOD));
    assert!(h.client.provides(crate::impls::GotoImplementation::METHOD));
    for file in &files {
        h.open(&file.uri, file.text);
    }
    let [shapes, square] = &files[..] else {
        unreachable!()
    };
    // The struct in the middle, once the source that derives from it is
    // read.
    let at = types::spot(SHAPES_HPP, "Base", 0);
    let deadline = Instant::now() + Duration::from_secs(120);
    let (item, below) = loop {
        let prepared = types::prepare(&mut h, &shapes.uri, at, 120);
        assert_eq!(prepared.len(), 1, "{prepared:?}");
        let below = types::subtypes(&mut h, &prepared[0]);
        if !below.is_empty() || Instant::now() > deadline {
            break (prepared[0].clone(), below);
        }
        std::thread::sleep(Duration::from_millis(300));
    };
    assert_eq!(
        (item.name.as_str(), item.kind, item.selection.start),
        ("Base", SymbolKind::STRUCT, at)
    );
    assert!(same_document(&item.uri, &shapes.uri), "{:?}", item.uri);
    assert!(item
        .data
        .as_ref()
        .is_some_and(|d| d["symbolID"].is_string()));
    assert_eq!(types::names(&below), ["Square"]);
    assert!(same_document(&below[0].uri, &square.uri));
    assert_eq!(
        below[0].selection.start,
        types::spot(SQUARE_CPP, "Square", 0)
    );
    // Upwards the answer is read from the item's own `data`: without it
    // clangd answers nothing.
    let above = types::supertypes(&mut h, &item);
    assert_eq!(types::names(&above), ["Shape"]);
    let mut bare = item.clone();
    bare.data = None;
    let id = h
        .client
        .request::<hy::TypeHierarchySupertypes>(hy::supertypes_params(&bare));
    assert!(hy::types(&h.response(id, 60).unwrap_or_default()).is_empty());
    assert_eq!(
        types::names(&types::subtypes(&mut h, &above[0])),
        ["Base", "Circle"]
    );
    let leaf = types::prepare(
        &mut h,
        &square.uri,
        types::spot(SQUARE_CPP, "Square", 0),
        30,
    );
    let ancestors = types::ancestors(&mut h, &leaf[0]);
    let names: Vec<&str> = ancestors.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["Base", "Shape"]);
    // On a member's name: its type. Where no type is: none.
    let member = types::prepare(&mut h, &shapes.uri, types::spot(SHAPES_HPP, "area", 0), 30);
    assert_eq!(member[0].name, "Shape");
    let id = h
        .client
        .request::<hy::TypeHierarchyPrepare>(hy::type_prepare_params(
            square.uri.clone(),
            types::spot(SQUARE_CPP, "return 4", 0),
        ));
    assert!(hy::types(&h.response(id, 60).unwrap_or_default()).is_empty());

    // The marks, at the candidates C++'s syntax tree names.
    let mut below = types::below(&mut h, shapes);
    // clangd 23 names the types further down too (`Square`, through `Base`).
    if below[0] == "Shape:3 Implemented shapes.hpp:8 square.cpp:2 square.cpp:7" {
        below[0] = "Shape:3 Implemented shapes.hpp:8 square.cpp:7".into();
    }
    assert_eq!(
        below,
        [
            "Shape:3 Implemented shapes.hpp:8 square.cpp:7",
            "area:5 Implemented square.cpp:3 square.cpp:8",
            "Base:8 Overridden square.cpp:2",
            "describe:9 Overridden square.cpp:4",
        ]
    );
    assert_eq!(
        types::below(&mut h, square),
        [
            "Square:2 -",
            "area:3 -",
            "describe:4 -",
            "Circle:7 -",
            "area:8 -"
        ]
    );
    assert_eq!(
        types::above(&mut h, square, &files),
        [
            "area:3 Implements shapes.hpp:5",
            "describe:4 Overrides shapes.hpp:9",
            "area:8 Implements shapes.hpp:5",
        ]
    );
    assert_eq!(types::above(&mut h, shapes, &files), ["describe:9 -"]);
}

/// The type hierarchy and the gutter's marks against a real server, asked
/// as the app asks them (2026-12-24): what each server's test shares. The
/// fixtures are ASCII, so every encoding counts alike.
pub(crate) mod types {
    use super::{same_document, Harness};
    use crate::hierarchy::{self as h, Item};
    use crate::impls::{self, Mark, Subject};
    use lsp_types::{Position, Uri};
    use weep_syntax::relations::{Above, SuperVia};

    /// A file of a fixture, open in the server.
    pub(crate) struct File<'a> {
        pub uri: Uri,
        pub text: &'a str,
        pub language: weep_syntax::Language,
    }

    /// The position of the `nth` `needle` in `text`.
    pub(crate) fn spot(text: &str, needle: &str, nth: usize) -> Position {
        let at = text
            .match_indices(needle)
            .nth(nth)
            .unwrap_or_else(|| panic!("no {needle:?} number {nth}"))
            .0;
        let line = text[..at].matches('\n').count();
        let column = at - text[..at].rfind('\n').map_or(0, |n| n + 1);
        Position::new(line as u32, column as u32)
    }

    /// The types prepared at a position, asked until there is one (a
    /// server answers nothing while it loads its project).
    pub(crate) fn prepare(harness: &mut Harness, uri: &Uri, at: Position, secs: u64) -> Vec<Item> {
        h::types(&harness.ask::<h::TypeHierarchyPrepare>(
            secs,
            || h::type_prepare_params(uri.clone(), at),
            |v| v.as_array().is_some_and(|a| !a.is_empty()),
        ))
    }

    /// One level up, with the item as the server gave it.
    pub(crate) fn supertypes(harness: &mut Harness, item: &Item) -> Vec<Item> {
        let id = harness
            .client
            .request::<h::TypeHierarchySupertypes>(h::supertypes_params(item));
        h::types(&harness.response(id, 60).unwrap())
    }

    /// One level down.
    pub(crate) fn subtypes(harness: &mut Harness, item: &Item) -> Vec<Item> {
        let id = harness
            .client
            .request::<h::TypeHierarchySubtypes>(h::subtypes_params(item));
        h::types(&harness.response(id, 60).unwrap())
    }

    /// Every supertype, nearest first, asked level by level.
    pub(crate) fn ancestors(harness: &mut Harness, item: &Item) -> Vec<Item> {
        let mut walk = impls::Ancestors::new(item.clone());
        while let Some(next) = walk.next_type() {
            let above = supertypes(harness, &next);
            walk.answered(above);
        }
        walk.found()
    }

    /// The items' names, sorted.
    pub(crate) fn names(items: &[Item]) -> Vec<&str> {
        let mut names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
        names.sort();
        names
    }

    /// A mark as a test reads it: the candidate's name and line, the
    /// mark's kind and its targets as file names and lines, sorted.
    pub(crate) fn told(name: &str, line: u32, mark: Option<&Mark>) -> String {
        let Some(mark) = mark else {
            return format!("{name}:{line} -");
        };
        let mut targets: Vec<String> = mark
            .targets
            .iter()
            .map(|l| {
                let file = crate::path(&l.uri)
                    .and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
                    .unwrap_or_else(|| l.uri.to_string());
                format!("{file}:{}", l.range.start.line)
            })
            .collect();
        targets.sort();
        format!("{name}:{line} {:?} {}", mark.kind, targets.join(" "))
    }

    /// The marks of a file's types and members that may be implemented or
    /// overridden: `textDocument/implementation` at each candidate the
    /// syntax tree names.
    pub(crate) fn below(harness: &mut Harness, file: &File<'_>) -> Vec<String> {
        let enc = harness.client.encoding();
        let (targets, _) = super::targets_of(file.language, file.text, enc);
        let mut out = Vec::new();
        for (target, _) in &targets {
            if target.subject == Subject::Inheriting {
                continue;
            }
            let id = harness
                .client
                .request::<impls::GotoImplementation>(target.params(&file.uri));
            let answer = harness.response(id, 60).unwrap_or_default();
            let mark = impls::mark(target, &file.uri, &answer);
            out.push(told(
                &target.name,
                target.selection.start.line,
                mark.as_ref(),
            ));
        }
        out
    }

    /// The marks of a file's members that may implement or override
    /// another's: the supertypes of each one's type, walked up, and the
    /// member of its name in the nearest of them, looked up in that
    /// type's text among `files`.
    pub(crate) fn above(harness: &mut Harness, file: &File<'_>, files: &[File<'_>]) -> Vec<String> {
        let enc = harness.client.encoding();
        let (targets, via) = super::targets_of(file.language, file.text, enc);
        assert_eq!(via, Some(SuperVia::Supertypes));
        // The same declarations, for what each reaches for.
        let tree = weep_syntax::SyntaxTree::parse(file.language, file.text).unwrap();
        let declared = tree.declarations(file.text);
        let mut out = Vec::new();
        for ((target, container), d) in targets.iter().zip(&declared) {
            if target.subject != Subject::Inheriting {
                continue;
            }
            let container = container.expect("an inheriting member's type");
            let prepared = prepare(harness, &file.uri, container.start, 60);
            let ancestors = ancestors(harness, &prepared[0]);
            let mut hidden = false;
            let found = impls::nearest(&ancestors, |a| {
                if hidden {
                    return None;
                }
                let home = files.iter().find(|f| same_document(&f.uri, &a.uri))?;
                let tree = weep_syntax::SyntaxTree::parse(home.language, home.text)?;
                let index = crate::edits::LineIndex::new(home.text);
                let at = index.offset(a.selection.start, enc);
                let above = tree.member_above(home.text, at, &target.name, &d.reach);
                hidden = above == Above::Hidden;
                let Above::Member(member) = above else {
                    return None;
                };
                Some(impls::Super {
                    location: lsp_types::Location {
                        uri: a.uri.clone(),
                        range: lsp_types::Range::new(
                            index.position(member.name_range.start, enc),
                            index.position(member.name_range.end, enc),
                        ),
                    },
                    concrete: member.concrete,
                })
            });
            let mark = found.map(|f| impls::inherited_mark(target, &f));
            out.push(told(
                &target.name,
                target.selection.start.line,
                mark.as_ref(),
            ));
        }
        out
    }
}
