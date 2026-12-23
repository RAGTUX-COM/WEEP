//! The Java and Kotlin pack's rung 1 against the real servers
//! (`docs/java.md`, "Rung 1"): each row started as the app starts it
//! (`servers::find`, its settings from `weep.jdtls.*`, its state in a
//! cache folder, the `jvm` environment that resolves no host name), on a
//! project made for the test.
//!
//! Skipped with a message when the server (or, for the Gradle import,
//! Gradle) is missing. A JVM takes its user's home from the system's
//! account, not from `HOME`, so every JVM of a run is also given
//! `-Duser.home` in the test's temporary folder: nothing reaches the
//! user's `~/.m2`, `~/.gradle` or `~/.eclipse`.

use crate::client::{no_progress, text_position, Event};
use crate::live::Harness;
use crate::servers;
use lsp_types::notification::DidOpenTextDocument;
use lsp_types::request::{Completion, GotoDefinition, HoverRequest, References, Rename};
use lsp_types::{
    CompletionParams, Diagnostic, DidOpenTextDocumentParams, GotoDefinitionParams, HoverParams,
    ReferenceContext, ReferenceParams, RenameParams, TextDocumentItem, TextDocumentPositionParams,
    Uri,
};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// A class with a type error on line 3 (`int count = "x"`) and calls to
/// follow.
const HELLO: &str = "import java.util.List;

public class Hello implements Runnable {
    private int count = \"x\";

    public void run() {
        System.out.println(total(List.of(1, 2)));
    }

    static int total(List<Integer> items) {
        int sum = 0;
        for (int i : items) sum += i;
        return sum;
    }
}
";

const APP: &str = "package demo;

public class App {
    public static int twice(int x) {
        return x * 2;
    }
}
";

const USER: &str = "package demo;

class User {
    int four() {
        return App.twice(2);
    }
}
";

const BUILD_GRADLE: &str = "plugins {\n    id 'java'\n}\n";

const MAIN_KT: &str = "fun twice(x: Int): Int = x * 2

fun main() {
    val n = \"four\"
    println(twice(n.length))
}
";

/// A project, the servers' cache and the JVMs' home, all in a temporary
/// folder.
struct Fixture {
    dir: tempfile::TempDir,
    root: PathBuf,
    cache: PathBuf,
}

impl Fixture {
    fn new(files: &[(&str, &str)]) -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let base = crate::live::real(dir.path());
        let root = base.join("ws");
        for (name, text) in files {
            let path = root.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let cache = base.join("cache");
        Fixture { dir, root, cache }
    }

    fn uri(&self, name: &str) -> Uri {
        crate::uri(&self.root.join(name)).unwrap()
    }

    /// The folder the server's Gradle daemons are listed in.
    fn daemons(&self) -> PathBuf {
        self.cache.join("gradle-daemons")
    }

    fn home(&self) -> PathBuf {
        let home = self.dir.path().join("home");
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    /// `row` as the app starts it, with `settings` as the user's, or why
    /// not.
    fn start(&self, row: &'static weep_lang::Server, settings: Value) -> Result<Harness, String> {
        let settings = settings.as_object().cloned().unwrap_or_default();
        let mut command =
            servers::find_for_user(row, &self.root, None, &settings).map_err(|m| m.summary())?;
        command.set_state_folder(&self.cache, &self.root);
        // The row's environment came with it: no host name resolves.
        let offline = weep_toolchain::jvm::offline_option();
        let options = command
            .env
            .iter_mut()
            .find(|(name, _)| name == "JAVA_TOOL_OPTIONS")
            .expect("the jvm environment");
        assert!(
            options.1.as_deref().unwrap().contains(&offline),
            "{options:?}"
        );
        // The JVMs' own home in the scratch folder.
        let home = self.home();
        // As the app's guard says once it knows WEEP's cache folder: the
        // Gradle daemons an import starts are listed there, not among
        // the user's.
        let registry = weep_toolchain::jvm::registry_option(&self.daemons())
            .map(|option| format!(" {option}"))
            .unwrap_or_default();
        let with_home = format!(
            "{}{registry} -Duser.home={}",
            options.1.as_deref().unwrap(),
            home.display()
        );
        options.1 = Some(with_home);
        let at = |name: &str| Some(home.join(name).display().to_string());
        command.env.extend([
            ("HOME".into(), at("")),
            ("XDG_CACHE_HOME".into(), at(".cache")),
            ("XDG_CONFIG_HOME".into(), at(".config")),
            ("XDG_DATA_HOME".into(), at(".local/share")),
            ("GRADLE_USER_HOME".into(), at(".gradle")),
        ]);
        let (config, sections) = servers::trusted(row, &settings, &settings);
        command.set_init_settings(&config, &sections);
        Ok(Harness::start_command(
            &command, &self.root, config, sections,
        ))
    }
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

/// Whether two `file:` URIs name one file, as the app matches them (by
/// path): on Windows WEEP spells the drive `c:` and JDT LS `C:`.
pub(crate) fn same_file(a: &Uri, b: &Uri) -> bool {
    a == b || crate::path(a).is_some_and(|p| Some(p) == crate::path(b))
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

/// The place `delta` characters into the `nth` `needle` of `text` (ASCII).
fn at(uri: &Uri, text: &str, needle: &str, delta: usize) -> TextDocumentPositionParams {
    let offset = text.find(needle).expect("the needle") + delta;
    let line = text[..offset].matches('\n').count();
    let column = offset - text[..offset].rfind('\n').map_or(0, |i| i + 1);
    text_position(uri.clone(), line as u32, column as u32)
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

/// The entries of `dir`, sorted.
fn entries(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// Every file below `dir` whose name ends with `suffix`, read.
fn read_below(dir: &Path, suffix: &str) -> String {
    let mut out = String::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.to_string_lossy().ends_with(suffix) {
                out.push_str(&std::fs::read_to_string(&p).unwrap_or_default());
            }
        }
    }
    out
}

macro_rules! started {
    ($fx:expr, $row:expr, $settings:expr) => {
        match $fx.start(weep_lang::server($row).unwrap(), $settings) {
            Ok(h) => h,
            Err(why) => {
                eprintln!("skipped: {why}");
                return;
            }
        }
    };
}

/// The rows as the pack gives them.
#[test]
fn the_rows_keep_the_servers_quiet() {
    let jdtls = weep_lang::server("jdtls").unwrap();
    assert_eq!(weep_lang::language("java").unwrap().servers, ["jdtls"]);
    assert_eq!((jdtls.settings, jdtls.section), ("weep.jdtls", "java"));
    assert_eq!(jdtls.environment, Some("jvm"));
    assert_eq!(jdtls.network_key, Some("weep.jvm.network"));
    assert_eq!(jdtls.state_folder_arg, Some("-data"));
    assert_eq!(jdtls.init_settings_at, Some("settings"));
    let none = serde_json::Map::new();
    let (config, _) = servers::trusted(jdtls, &none, &none);
    assert_eq!(
        config["import"]["gradle"]["offline"]["enabled"],
        json!(true)
    );
    assert_eq!(config["import"]["maven"]["offline"]["enabled"], json!(true));
    assert_eq!(config["maven"]["downloadSources"], json!(false));
    // A workspace's own settings do not let the imports download; the
    // user's do.
    let asked = json!({"weep.jdtls.import.gradle.offline.enabled": false, "weep.jdtls.maven.downloadSources": true});
    let asked = asked.as_object().unwrap();
    let (config, _) = servers::trusted(jdtls, asked, &none);
    assert_eq!(
        config["import"]["gradle"]["offline"]["enabled"],
        json!(true)
    );
    assert_eq!(config["maven"]["downloadSources"], json!(false));
    let (config, _) = servers::trusted(jdtls, asked, asked);
    assert_eq!(
        config["import"]["gradle"]["offline"]["enabled"],
        json!(false)
    );
    // Kotlin's server; a script and a build file have none.
    let kotlin = weep_lang::server("kotlin-lsp").unwrap();
    assert_eq!(
        weep_lang::language("kotlin").unwrap().servers,
        ["kotlin-lsp"]
    );
    assert_eq!(kotlin.environment, Some("jvm"));
    assert_eq!(kotlin.state_folder_arg, Some("--system-path"));
    for id in ["kotlinscript", "groovy", "java-properties"] {
        assert!(weep_lang::language(id).unwrap().servers.is_empty(), "{id}");
    }
    // The user's own key opens the network, a row's environment aside.
    let offline = weep_toolchain::jvm::offline_option();
    let guarded = |env: &[(String, Option<String>)]| {
        env.iter().any(|(n, v)| {
            n == "JAVA_TOOL_OPTIONS" && v.as_deref().is_some_and(|v| v.contains(&offline))
        })
    };
    assert!(guarded(&servers::row_environment(jdtls, None)));
    assert!(guarded(&servers::row_environment(kotlin, None)));
    assert!(!guarded(&weep_toolchain::environment_of("jvm.online")));
}

/// Diagnostics, completion, hover, navigation, references and rename on a
/// Java file in a folder with no build file; the server's state in the
/// cache, nothing written beside the file, no host name resolved.
#[test]
fn jdtls_checks_completes_and_navigates_a_java_file() {
    let fx = Fixture::new(&[("src/Hello.java", HELLO)]);
    let mut h = started!(fx, "jdtls", json!({}));
    let hello = fx.uri("src/Hello.java");
    open(&mut h, &hello, HELLO);
    let found = diagnostics(&mut h, &hello, 120, |d| !d.is_empty());
    assert!(
        found.iter().any(|d| d.range.start.line == 3
            && d.message.contains("cannot convert from String to int")
            && d.severity == Some(lsp_types::DiagnosticSeverity::ERROR)),
        "{found:#?}"
    );
    let items = h.ask::<Completion>(
        60,
        || CompletionParams {
            text_document_position: at(&hello, HELLO, "System.out.", 11),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: None,
        },
        |v| !labels(v).is_empty(),
    );
    let labels = labels(&items);
    assert!(labels.iter().any(|l| l == "println"), "{labels:?}");
    let hover = h.ask::<HoverRequest>(
        30,
        || HoverParams {
            text_document_position_params: at(&hello, HELLO, "total(List.of", 1),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert!(
        hover
            .to_string()
            .contains("int Hello.total(List<Integer> items)"),
        "{hover}"
    );
    let definition = h.ask::<GotoDefinition>(
        30,
        || GotoDefinitionParams {
            text_document_position_params: at(&hello, HELLO, "total(List.of", 1),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| !v.is_null(),
    );
    let first = definition.get(0).unwrap_or(&definition);
    assert_eq!(first["range"]["start"]["line"], json!(9), "{definition}");
    let references = h.ask::<References>(
        30,
        || ReferenceParams {
            text_document_position: at(&hello, HELLO, "total(List<", 1),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        },
        |v| v.as_array().is_some_and(|a| a.len() >= 2),
    );
    assert_eq!(references.as_array().unwrap().len(), 2, "{references}");
    let rename = h.ask::<Rename>(
        30,
        || RenameParams {
            text_document_position: at(&hello, HELLO, "sum = 0", 1),
            new_name: "all".into(),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    assert!(rename.to_string().contains("all += i"), "{rename}");
    drop(h);
    // Its workspace is the cache's; the project holds its file alone.
    let row = weep_lang::server("jdtls").unwrap();
    let state = servers::state_folder(&fx.cache, row, &fx.root);
    assert!(state.join(".metadata").is_dir(), "{}", state.display());
    assert_eq!(entries(&fx.root), ["src"]);
    assert_eq!(entries(&fx.root.join("src")), ["Hello.java"]);
    // Its request for Gradle's versions found no host.
    let log = read_below(&state.join(".metadata"), ".log");
    assert!(
        log.contains("UnknownHostException: services.gradle.org"),
        "the server's log does not show the request stopped"
    );
}

/// The home of the `gradle` on `PATH`, as the app finds it for a project
/// with no wrapper (`weep_toolchain::jdk::server::gradle_home_of`:
/// the folder that holds Gradle's launcher, nixpkgs' `libexec/gradle` too).
fn gradle_home() -> Option<PathBuf> {
    weep_toolchain::jdk::server::gradle_home_of(&servers::find_on_path("gradle")?)
}

/// A Gradle project imported offline with a Gradle of the machine: one
/// file's use of another's class resolves, and JDT's Eclipse files stay
/// out of the project.
#[test]
fn jdtls_imports_a_gradle_project_offline() {
    let Some(gradle) = gradle_home() else {
        eprintln!("skipped: no gradle on PATH");
        return;
    };
    let fx = Fixture::new(&[
        ("build.gradle", BUILD_GRADLE),
        ("settings.gradle", "rootProject.name = 'probe'\n"),
        ("src/main/java/demo/App.java", APP),
        ("src/main/java/demo/User.java", USER),
    ]);
    let settings = json!({
        "weep.jdtls.import.gradle.wrapper.enabled": false,
        "weep.jdtls.import.gradle.home": gradle.display().to_string(),
    });
    let mut h = started!(fx, "jdtls", settings);
    let user = fx.uri("src/main/java/demo/User.java");
    open(&mut h, &user, USER);
    // The import runs a Gradle daemon: the answer comes when it is done.
    let definition = h.ask::<GotoDefinition>(
        240,
        || GotoDefinitionParams {
            text_document_position_params: at(&user, USER, "twice(2)", 1),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| v.to_string().contains("App.java"),
    );
    let first = definition.get(0).unwrap_or(&definition);
    assert_eq!(first["range"]["start"]["line"], json!(3), "{definition}");
    let hover = h.ask::<HoverRequest>(
        30,
        || HoverParams {
            text_document_position_params: at(&user, USER, "twice(2)", 1),
            work_done_progress_params: no_progress(),
        },
        |v| !v.is_null(),
    );
    // The project is Gradle's, not the folder's stand-in.
    assert!(hover.to_string().contains("probe"), "{hover}");
    drop(h);
    let written = entries(&fx.root);
    for eclipse in [".project", ".classpath", ".settings"] {
        assert!(!written.iter().any(|n| n == eclipse), "{written:?}");
    }
    // The join: the import's daemon is listed in WEEP's cache and not in
    // Gradle's own registry, where a user's run would find and reuse it
    // with the guard still in it.
    let listed = read_dir_below(&fx.daemons(), "registry.bin");
    assert!(listed, "no registry below {}", fx.daemons().display());
    let users = fx.home().join(".gradle").join("daemon");
    assert!(
        !read_dir_below(&users, "registry.bin"),
        "a daemon is listed in {}",
        users.display()
    );
    // Daemons outlive their client: this one is stopped.
    let home = fx.home();
    let stopped = std::process::Command::new(servers::find_on_path("gradle").unwrap())
        .arg(weep_toolchain::jvm::registry_option(&fx.daemons()).unwrap())
        .arg("--stop")
        .env("GRADLE_USER_HOME", home.join(".gradle"))
        .env(
            "JAVA_TOOL_OPTIONS",
            format!("-Duser.home={}", home.display()),
        )
        .current_dir(&fx.root)
        .output()
        .unwrap();
    assert!(
        stopped.status.success(),
        "{}{}",
        String::from_utf8_lossy(&stopped.stdout),
        String::from_utf8_lossy(&stopped.stderr)
    );
}

/// Whether a file named `name` is anywhere below `dir`.
fn read_dir_below(dir: &Path, name: &str) -> bool {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if p.file_name().is_some_and(|n| n == name) {
                return true;
            }
        }
    }
    false
}

/// Hover, navigation and completion on a Kotlin file; the server's state
/// in the cache, nothing written beside the file.
#[test]
fn kotlin_lsp_navigates_and_completes_a_kotlin_file() {
    let fx = Fixture::new(&[("src/main/kotlin/Main.kt", MAIN_KT)]);
    let mut h = started!(fx, "kotlin-lsp", json!({}));
    let main = fx.uri("src/main/kotlin/Main.kt");
    open(&mut h, &main, MAIN_KT);
    let hover = h.ask::<HoverRequest>(
        120,
        || HoverParams {
            text_document_position_params: at(&main, MAIN_KT, "twice(n", 1),
            work_done_progress_params: no_progress(),
        },
        |v| v.to_string().contains("twice"),
    );
    assert!(
        hover.to_string().contains("fun twice(x: Int): Int"),
        "{hover}"
    );
    let definition = h.ask::<GotoDefinition>(
        30,
        || GotoDefinitionParams {
            text_document_position_params: at(&main, MAIN_KT, "twice(n", 1),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
        },
        |v| !v.is_null(),
    );
    let first = definition.get(0).unwrap_or(&definition);
    assert_eq!(first["range"]["start"]["line"], json!(0), "{definition}");
    let items = h.ask::<Completion>(
        60,
        || CompletionParams {
            text_document_position: at(&main, MAIN_KT, "n.length", 2),
            work_done_progress_params: no_progress(),
            partial_result_params: Default::default(),
            context: None,
        },
        |v| !labels(v).is_empty(),
    );
    let labels = labels(&items);
    assert!(labels.iter().any(|l| l == "length"), "{labels:?}");
    drop(h);
    let row = weep_lang::server("kotlin-lsp").unwrap();
    let state = servers::state_folder(&fx.cache, row, &fx.root);
    assert!(state.join("system").is_dir(), "{}", state.display());
    assert_eq!(entries(&fx.root), ["src"]);
}
