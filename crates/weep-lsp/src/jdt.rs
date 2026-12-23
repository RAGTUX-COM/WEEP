//! The commands of java-debug, the JDT LS plugin the Java and Kotlin pack
//! debugs with (rung 4, `docs/java.md`): each a `workspace/executeCommand`
//! of JDT LS once the plugin's jar was handed to it at its start (the row's
//! `bundles`, [`crate::servers::ServerCommand::set_bundles`]). Their
//! params and the reading of their answers, as plain functions; the app
//! asks them in turn (`workspace/debug_jvm.rs`), and `weep_dap::jvm` makes
//! the session of what they gave.
//!
//! - [`RESOLVE_MAIN_CLASS`]: every class with a `main` in the workspace's
//!   projects, with its project and file (asked with no argument: a
//!   folder's or a file's URI was answered with none, JDT LS 1.58.0 and
//!   java-debug 0.53.2, seen);
//! - [`RESOLVE_CLASSPATH`]: the module path and class path a main class
//!   runs with, as JDT LS built it;
//! - [`START_DEBUG_SESSION`]: the port of the DAP server inside JDT LS (one
//!   for the server's life; every session is a connection there);
//! - [`BUILD_WORKSPACE`]: an incremental build before a launch, whose
//!   answer says whether it compiled.
//!
//! Hot code replace needs no command: java-debug reports each build to the
//! session and the client asks it to replace the classes
//! (`weep_dap::jvm::REDEFINE_CLASSES`); its own `hotCodeReplace` setting
//! (`vscode.java.updateDebugSettings`) replaced nothing by itself (seen,
//! 0.53.2), and is not sent.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};

pub const RESOLVE_MAIN_CLASS: &str = "vscode.java.resolveMainClass";
pub const RESOLVE_CLASSPATH: &str = "vscode.java.resolveClasspath";
pub const START_DEBUG_SESSION: &str = "vscode.java.startDebugSession";
pub const BUILD_WORKSPACE: &str = "vscode.java.buildWorkspace";

/// The request that runs a server's command.
pub const EXECUTE_COMMAND: &str = "workspace/executeCommand";

/// The params of `workspace/executeCommand` running `command`.
pub fn execute_params(command: &str, arguments: Vec<Value>) -> Value {
    json!({ "command": command, "arguments": arguments })
}

/// A class with a `main` method, as [`RESOLVE_MAIN_CLASS`] answers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainClass {
    /// Its qualified name (`demo.App`).
    pub main_class: String,
    /// JDT LS' project holding it (an imported Gradle or Maven project's
    /// name, or the invisible project of a folder with no build file).
    pub project_name: Option<String>,
    /// Its source file.
    pub file: Option<PathBuf>,
}

/// The arguments of [`RESOLVE_MAIN_CLASS`]: none, every project's.
pub fn resolve_main_class_args() -> Vec<Value> {
    Vec::new()
}

/// The main classes of a [`RESOLVE_MAIN_CLASS`] answer.
pub fn main_classes(answer: &Value) -> Vec<MainClass> {
    answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let main_class = item.get("mainClass")?.as_str()?.to_string();
            let text = |key: &str| {
                item.get(key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
            };
            Some(MainClass {
                main_class,
                project_name: text("projectName"),
                file: text("filePath").map(PathBuf::from),
            })
        })
        .collect()
}

/// The main class of `file` among `mains`: the one whose source it is
/// (a file holds one class with `main` that runs; of several, the one named
/// as the file is).
pub fn main_class_of_file<'a>(mains: &'a [MainClass], file: &Path) -> Option<&'a MainClass> {
    let same = |m: &&MainClass| {
        m.file
            .as_deref()
            .is_some_and(|f| f == file || canonical(f) == canonical(file))
    };
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    let in_file: Vec<&MainClass> = mains.iter().filter(same).collect();
    in_file
        .iter()
        .find(|m| m.main_class.rsplit('.').next() == Some(stem))
        .or(in_file.first())
        .copied()
}

fn canonical(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// The main class named `name` among `mains` (a qualified name, or a
/// simple one when only one class has it).
pub fn main_class_named<'a>(mains: &'a [MainClass], name: &str) -> Option<&'a MainClass> {
    mains.iter().find(|m| m.main_class == name).or_else(|| {
        let simple: Vec<&MainClass> = mains
            .iter()
            .filter(|m| m.main_class.rsplit('.').next() == Some(name))
            .collect();
        (simple.len() == 1).then(|| simple[0])
    })
}

/// The arguments of [`RESOLVE_CLASSPATH`] for a main class of a project.
pub fn resolve_classpath_args(main_class: &str, project_name: Option<&str>) -> Vec<Value> {
    vec![json!(main_class), json!(project_name)]
}

/// The two lists of a [`RESOLVE_CLASSPATH`] answer: the module path and
/// the class path.
pub fn classpath(answer: &Value) -> Result<(Vec<String>, Vec<String>), String> {
    let list = |v: &Value| -> Vec<String> {
        v.as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| p.as_str().map(str::to_string))
            .collect()
    };
    match answer.as_array().map(Vec::as_slice) {
        Some([modules, classes, ..]) => Ok((list(modules), list(classes))),
        _ => Err(format!("JDT LS gave no class path ({answer})")),
    }
}

/// The arguments of [`START_DEBUG_SESSION`]: none.
pub fn start_debug_session_args() -> Vec<Value> {
    Vec::new()
}

/// The port of a [`START_DEBUG_SESSION`] answer.
pub fn port(answer: &Value) -> Option<u16> {
    answer.as_u64().and_then(|p| u16::try_from(p).ok())
}

/// The arguments of [`BUILD_WORKSPACE`]: an incremental build (or a full
/// one) of every project, as one JSON text.
pub fn build_workspace_args(full: bool) -> Vec<Value> {
    let params = json!({ "mainClass": "", "projectName": "", "isFullBuild": full });
    vec![json!(params.to_string())]
}

/// What a [`BUILD_WORKSPACE`] answer says: JDT LS' status (0 failed,
/// 1 built, 2 built with errors, 3 cancelled). A build with errors still
/// launches (the code that compiled runs, as in VS Code); a failed or
/// cancelled one does not.
pub fn build_result(answer: &Value) -> Result<(), String> {
    match answer.as_u64() {
        Some(1 | 2) => Ok(()),
        Some(3) => Err("the build was cancelled".into()),
        Some(0) => Err("the build failed".into()),
        _ => Err(format!("the build answered {answer}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_classes_are_read_with_their_projects() {
        let answer = json!([
            {"mainClass": "Hello", "projectName": "plain_12a29a0f", "filePath": "/w/Hello.java"},
            {"mainClass": "demo.App", "projectName": "", "filePath": "/w/src/demo/App.java"},
            {"projectName": "no class"}
        ]);
        let mains = main_classes(&answer);
        assert_eq!(mains.len(), 2);
        assert_eq!(mains[0].project_name.as_deref(), Some("plain_12a29a0f"));
        assert_eq!(mains[1].project_name, None);
        assert_eq!(
            main_class_of_file(&mains, Path::new("/w/src/demo/App.java"))
                .map(|m| &m.main_class[..]),
            Some("demo.App")
        );
        assert_eq!(main_class_of_file(&mains, Path::new("/w/Other.java")), None);
        assert_eq!(
            main_class_named(&mains, "App").map(|m| &m.main_class[..]),
            Some("demo.App")
        );
        assert_eq!(main_class_named(&mains, "Nope"), None);
        assert!(main_classes(&Value::Null).is_empty());
    }

    #[test]
    fn a_file_with_several_mains_runs_the_one_named_as_it_is() {
        let mains = main_classes(&json!([
            {"mainClass": "demo.Helper", "filePath": "/w/App.java"},
            {"mainClass": "demo.App", "filePath": "/w/App.java"}
        ]));
        let found = main_class_of_file(&mains, Path::new("/w/App.java")).unwrap();
        assert_eq!(found.main_class, "demo.App");
    }

    #[test]
    fn the_class_path_port_and_build_are_read() {
        let (modules, classes) = classpath(&json!([[], ["/w/bin", "/m/a.jar"]])).unwrap();
        assert!(modules.is_empty());
        assert_eq!(classes, ["/w/bin", "/m/a.jar"]);
        assert!(classpath(&Value::Null).is_err());
        assert_eq!(port(&json!(36903)), Some(36903));
        assert_eq!(port(&json!("x")), None);
        assert_eq!(port(&json!(70000)), None);
        assert!(build_result(&json!(1)).is_ok() && build_result(&json!(2)).is_ok());
        assert_eq!(build_result(&json!(0)), Err("the build failed".into()));
    }

    #[test]
    fn the_params_are_java_debugs() {
        let p = execute_params(RESOLVE_CLASSPATH, resolve_classpath_args("demo.App", None));
        assert_eq!(p["command"], RESOLVE_CLASSPATH);
        assert_eq!(p["arguments"], json!(["demo.App", null]));
        let built = build_workspace_args(false);
        let inner: Value = serde_json::from_str(built[0].as_str().unwrap()).unwrap();
        assert_eq!(inner["isFullBuild"], false);
        assert_eq!(
            execute_params(START_DEBUG_SESSION, start_debug_session_args())["arguments"],
            json!([])
        );
    }
}

/// The live test: the real JDT LS with the real java-debug jar and a JDK,
/// as the app runs them. Skipped with a message without them:
/// `WEEP_TEST_JAVA_DEBUG_JAR` names the jar, `jdtls` is on `PATH`, and the
/// debuggee's `java` is `WEEP_TEST_JDK`'s (a JDK's home), else `PATH`'s.
/// Every JVM's home is the test's temporary folder.
#[cfg(test)]
mod live {
    use super::*;
    use crate::live::Harness;
    use crate::servers;
    use std::time::{Duration, Instant};
    use weep_dap::{Event as DapEvent, Response, SourceBreakpoint};

    const HELLO: &str = "public class Hello {
    static int twice(int n) {
        int doubled = n * 2;
        return doubled;
    }

    public static void main(String[] args) throws Exception {
        int x = 4;
        int y = 5;
        int z = twice(x) + y;
        System.out.println(\"z=\" + z);
        if (args.length > 0) {
            Thread.sleep(Long.parseLong(args[0]));
            System.out.println(\"again=\" + twice(x));
        }
    }
}
";

    /// The line (0-based) of `int doubled = n * 2;`.
    const DOUBLED: usize = 2;

    struct Tools {
        jar: PathBuf,
        java: PathBuf,
    }

    fn tools() -> Option<Tools> {
        let Some(jar) = std::env::var_os("WEEP_TEST_JAVA_DEBUG_JAR").map(PathBuf::from) else {
            eprintln!("skipped: WEEP_TEST_JAVA_DEBUG_JAR names no java-debug jar");
            return None;
        };
        if servers::find_on_path("jdtls").is_none() {
            eprintln!("skipped: no jdtls on PATH");
            return None;
        }
        let java = match std::env::var_os("WEEP_TEST_JDK") {
            Some(home) => PathBuf::from(home).join("bin").join(if cfg!(windows) {
                "java.exe"
            } else {
                "java"
            }),
            None => match servers::find_on_path("java") {
                Some(java) => java,
                None => {
                    eprintln!("skipped: no java");
                    return None;
                }
            },
        };
        Some(Tools { jar, java })
    }

    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
        cache: PathBuf,
        home: PathBuf,
    }

    impl Fixture {
        fn new() -> Fixture {
            let dir = tempfile::tempdir().unwrap();
            let base = crate::live::real(dir.path());
            let root = base.join("ws");
            std::fs::create_dir_all(&root).unwrap();
            std::fs::write(root.join("Hello.java"), HELLO).unwrap();
            let home = base.join("home");
            std::fs::create_dir_all(&home).unwrap();
            Fixture {
                cache: base.join("cache"),
                root,
                home,
                _dir: dir,
            }
        }

        /// The variables every JVM of the test is started with: its home
        /// the scratch folder's.
        fn jvm_env(&self) -> Vec<(String, String)> {
            let at = |name: &str| self.home.join(name).display().to_string();
            vec![
                ("HOME".into(), at("")),
                ("XDG_CACHE_HOME".into(), at(".cache")),
                ("XDG_CONFIG_HOME".into(), at(".config")),
                ("GRADLE_USER_HOME".into(), at(".gradle")),
            ]
        }

        /// JDT LS as the app starts it, java-debug handed to it, and the
        /// JDK of the debuggee's `java` chosen for the workspace: it
        /// compiles for that one, whatever newer JDK its launcher runs it
        /// on (nixpkgs' runs 25, Homebrew's its newest `openjdk`).
        fn start(&self, tools: &Tools) -> Harness {
            let jar = &tools.jar;
            if let Some(jdk) = weep_toolchain::jdk::from_folder(&tools.java) {
                weep_toolchain::activate(&self.root, "jdk", Some(jdk));
            }
            let row = weep_lang::server("jdtls").unwrap();
            let none = serde_json::Map::new();
            let mut command = servers::find_for_user(row, &self.root, None, &none)
                .map_err(|m| m.summary())
                .unwrap();
            command.set_state_folder(&self.cache, &self.root);
            command.set_bundles(|name| (name == weep_dap::JAVA_DEBUG).then(|| jar.clone()));
            let home = self.home.display().to_string();
            for (name, value) in command.env.iter_mut() {
                if name == "JAVA_TOOL_OPTIONS" {
                    let options = value.take().unwrap_or_default();
                    *value = Some(format!("{options} -Duser.home={home}"));
                }
            }
            command
                .env
                .extend(self.jvm_env().into_iter().map(|(k, v)| (k, Some(v))));
            let (mut config, mut sections) = servers::trusted(row, &none, &none);
            servers::import_paths(row, &none, &self.root, &mut config, &mut sections);
            command.set_init_settings(&config, &sections);
            Harness::start_command(&command, &self.root, config, sections)
        }
    }

    /// A command's answer, asked again while it is empty (JDT LS answers
    /// before its projects are imported) for up to `secs`.
    fn run(h: &mut Harness, command: &str, args: Vec<Value>, secs: u64) -> Value {
        let deadline = Instant::now() + Duration::from_secs(secs);
        loop {
            let id = h
                .client
                .request_raw(EXECUTE_COMMAND, execute_params(command, args.clone()));
            match h.response(id, 120) {
                Ok(v) if !(v.is_null() || v.as_array().is_some_and(Vec::is_empty)) => return v,
                Ok(v) => assert!(Instant::now() < deadline, "{command} answered {v}"),
                Err(e) => panic!("{command}: {e:?}"),
            }
            std::thread::sleep(Duration::from_millis(500));
        }
    }

    /// `text` saved as `file`'s, JDT LS told and the workspace built.
    fn save(h: &mut Harness, file: &Path, text: &str, version: i32) {
        std::fs::write(file, text).unwrap();
        let uri = crate::uri(file).unwrap();
        h.client
            .notify::<lsp_types::notification::DidChangeTextDocument>(
                lsp_types::DidChangeTextDocumentParams {
                    text_document: lsp_types::VersionedTextDocumentIdentifier {
                        uri: uri.clone(),
                        version,
                    },
                    content_changes: vec![lsp_types::TextDocumentContentChangeEvent {
                        range: None,
                        range_length: None,
                        text: text.to_string(),
                    }],
                },
            );
        h.client
            .notify::<lsp_types::notification::DidSaveTextDocument>(
                lsp_types::DidSaveTextDocumentParams {
                    text_document: lsp_types::TextDocumentIdentifier { uri },
                    text: None,
                },
            );
        let built = run(h, BUILD_WORKSPACE, build_workspace_args(false), 120);
        build_result(&built).unwrap();
    }

    /// A DAP session's events until `found` picks one, within `secs`.
    struct Dap {
        client: weep_dap::Client,
        events: Vec<DapEvent>,
        /// What one poll brought after the event a wait returned on (a
        /// step's answer and its stop arrive together on Windows), for
        /// the next wait.
        queued: std::collections::VecDeque<DapEvent>,
    }

    impl Dap {
        fn new(client: weep_dap::Client) -> Dap {
            Dap {
                client,
                events: Vec::new(),
                queued: Default::default(),
            }
        }

        fn wait<T>(&mut self, secs: u64, mut found: impl FnMut(&DapEvent) -> Option<T>) -> T {
            let deadline = Instant::now() + Duration::from_secs(secs);
            loop {
                let polled = self.client.poll();
                self.queued.extend(polled);
                while let Some(e) = self.queued.pop_front() {
                    if let Some(t) = found(&e) {
                        return t;
                    }
                    self.events.push(e);
                }
                assert!(
                    Instant::now() < deadline,
                    "waited {secs} s; events: {:#?}",
                    self.events
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        }

        fn answer(&mut self, id: weep_dap::RequestId) -> Result<Response, String> {
            self.wait(60, |e| match e {
                DapEvent::Response { id: got, result } if *got == id => Some(result.clone()),
                _ => None,
            })
        }

        fn stopped(&mut self) -> (String, i64) {
            self.wait(60, |e| match e {
                DapEvent::Stopped {
                    reason, thread_id, ..
                } => Some((reason.clone(), thread_id.unwrap_or(1))),
                _ => None,
            })
        }

        fn top_frame(&mut self, thread: i64) -> weep_dap::StackFrame {
            let id = self.client.stack_trace(thread);
            match self.answer(id) {
                Ok(Response::StackTrace { frames, .. }) => frames[0].clone(),
                other => panic!("{other:?}"),
            }
        }

        fn output(&self) -> String {
            self.events
                .iter()
                .filter_map(|e| match e {
                    DapEvent::Output { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect()
        }
    }

    fn adapter(jar: &Path) -> weep_dap::AdapterCommand {
        weep_dap::AdapterCommand {
            name: weep_dap::JAVA_DEBUG.into(),
            program: jar.to_path_buf(),
            args: Vec::new(),
            server: false,
        }
    }

    /// Launch, a line breakpoint, the stack, variables, evaluate, a step,
    /// the program's output and its end; then an attach to a JVM started
    /// waiting for a debugger, detached at the end with the program
    /// running on.
    #[test]
    fn java_debug_inside_jdtls_launches_stops_steps_and_attaches() {
        let Some(tools) = tools() else { return };
        let fx = Fixture::new();
        let mut h = fx.start(&tools);
        let file = fx.root.join("Hello.java");
        let uri = crate::uri(&file).unwrap();
        h.client
            .notify::<lsp_types::notification::DidOpenTextDocument>(
                lsp_types::DidOpenTextDocumentParams {
                    text_document: lsp_types::TextDocumentItem {
                        uri,
                        language_id: "java".into(),
                        version: 1,
                        text: HELLO.into(),
                    },
                },
            );
        // The plugin's commands are JDT LS' once the jar loaded.
        let mains = main_classes(&run(
            &mut h,
            RESOLVE_MAIN_CLASS,
            resolve_main_class_args(),
            180,
        ));
        let main = main_class_of_file(&mains, &file)
            .expect("Hello's main")
            .clone();
        assert_eq!(main.main_class, "Hello");
        let built = run(&mut h, BUILD_WORKSPACE, build_workspace_args(false), 120);
        build_result(&built).unwrap();
        let cp = run(
            &mut h,
            RESOLVE_CLASSPATH,
            resolve_classpath_args(&main.main_class, main.project_name.as_deref()),
            60,
        );
        let (modules, classes) = classpath(&cp).unwrap();
        assert!(!classes.is_empty(), "{cp}");
        let at = port(&run(
            &mut h,
            START_DEBUG_SESSION,
            start_debug_session_args(),
            60,
        ))
        .expect("a port");
        let address = ("127.0.0.1".to_string(), at);

        // --- launch ---------------------------------------------------------------
        let launch = weep_dap::jvm::Launch {
            name: "Hello".into(),
            main_class: main.main_class.clone(),
            project_name: main.project_name.clone(),
            module_paths: modules.clone(),
            class_paths: classes.clone(),
            cwd: fx.root.clone(),
            // A second call of `twice` after a pause: after the hot code
            // replace below.
            args: vec!["1".into()],
            vm_args: vec![format!("-Duser.home={}", fx.home.display())],
            env: fx.jvm_env(),
            java_exec: Some(tools.java.clone()),
            stop_on_entry: false,
        };
        let start = weep_dap::jvm::launch(&launch, address.clone());
        let breakpoints = vec![(
            file.clone(),
            vec![SourceBreakpoint {
                line: DOUBLED,
                ..Default::default()
            }],
        )];
        let client =
            weep_dap::Client::start(&adapter(&tools.jar), start, breakpoints.clone(), || {})
                .unwrap();
        let mut dap = Dap::new(client);
        let verified = dap.wait(60, |e| match e {
            DapEvent::Response {
                result: Ok(Response::SetBreakpoints { breakpoints, .. }),
                ..
            } => Some(breakpoints.clone()),
            _ => None,
        });
        assert!(verified[0].verified, "{verified:?}");
        let (reason, thread) = dap.stopped();
        assert_eq!(reason, "breakpoint");
        let frame = dap.top_frame(thread);
        assert_eq!((frame.line, frame.path.as_deref()), (DOUBLED, Some(&*file)));
        assert!(frame.name.contains("twice"), "{}", frame.name);
        let id = dap.client.scopes(frame.id);
        let Ok(Response::Scopes { scopes, .. }) = dap.answer(id) else {
            panic!("scopes")
        };
        let id = dap.client.variables(scopes[0].variables_reference);
        let Ok(Response::Variables { variables, .. }) = dap.answer(id) else {
            panic!("variables")
        };
        assert!(
            variables.iter().any(|v| v.name == "n" && v.value == "4"),
            "{variables:?}"
        );
        let id = dap
            .client
            .evaluate("n * 10 + 1", Some(frame.id), weep_dap::EvalContext::Watch);
        let Ok(Response::Evaluate { result, .. }) = dap.answer(id) else {
            panic!("evaluate")
        };
        assert_eq!(result, "41");
        let id = dap.client.step_over(thread);
        dap.answer(id).unwrap();
        let (reason, thread) = dap.stopped();
        assert_eq!(reason, "step");
        assert_eq!(dap.top_frame(thread).line, DOUBLED + 1);
        // Hot code replace (Fleet's `java.debugger.reloadClassesAfterCompilation`
        // on): the file changed and saved, JDT LS builds it, java-debug
        // reports the build and the client replaces the class; what runs
        // from then on is the new code.
        dap.client.set_reload_after_build(true);
        save(&mut h, &file, &HELLO.replace("n * 2", "n * 3"), 2);
        dap.wait(60, |e| match e {
            DapEvent::Output { text, .. } if text.contains("Reloaded Hello.") => Some(()),
            _ => None,
        });
        // On to the end: every stop (the breakpoint in the second call,
        // a frame the replace dropped) resumed.
        loop {
            let id = dap.client.resume(thread);
            let _ = dap.answer(id);
            let next = dap.wait(60, |e| match e {
                DapEvent::Stopped { thread_id, .. } => Some(Some(thread_id.unwrap_or(thread))),
                DapEvent::Terminated => Some(None),
                _ => None,
            });
            if next.is_none() {
                break;
            }
        }
        let printed = dap.output();
        // The replace popped the frame of `twice` it stopped in, which ran
        // again with the new code: the first call gives 12 too.
        assert!(
            printed.contains("z=17") && printed.contains("again=12"),
            "{printed}"
        );
        save(&mut h, &file, HELLO, 3);

        // --- attach -----------------------------------------------------------------
        let mut jvm = std::process::Command::new(&tools.java);
        jvm.arg("-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=127.0.0.1:0")
            .arg(format!("-Duser.home={}", fx.home.display()))
            .arg("-cp")
            .arg(classes.join(if cfg!(windows) { ";" } else { ":" }))
            .arg("Hello")
            .arg("3000")
            .envs(fx.jvm_env())
            .env_remove("JAVA_TOOL_OPTIONS")
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let mut child = jvm.spawn().unwrap();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        let jdwp = loop {
            line.clear();
            use std::io::BufRead;
            assert!(
                out.read_line(&mut line).unwrap() > 0,
                "the JVM said nothing"
            );
            if let Some(port) = weep_dap::jvm::listening_port(&line) {
                break port;
            }
        };
        let rest = std::thread::spawn(move || {
            let mut text = String::new();
            use std::io::Read;
            let _ = out.read_to_string(&mut text);
            text
        });
        let start = weep_dap::jvm::attach(
            "Remote",
            "127.0.0.1",
            jdwp,
            main.project_name.as_deref(),
            30_000,
            &fx.root,
            address,
        );
        let client =
            weep_dap::Client::start(&adapter(&tools.jar), start, breakpoints, || {}).unwrap();
        let mut dap = Dap::new(client);
        let (reason, thread) = dap.stopped();
        assert_eq!(reason, "breakpoint");
        assert_eq!(dap.top_frame(thread).line, DOUBLED);
        // `debug/reload-changed-classes` with nothing changed since.
        let id = dap
            .client
            .custom(weep_dap::jvm::REDEFINE_CLASSES, serde_json::json!({}));
        match dap.answer(id) {
            Ok(Response::Custom(body)) => {
                assert!(weep_dap::jvm::changed_classes(&body).is_empty(), "{body}")
            }
            other => panic!("{other:?}"),
        }
        // Detached, as a closed window leaves an attached program: it runs
        // on, its second call no longer stopped.
        dap.client.stop();
        dap.wait(60, |e| matches!(e, DapEvent::Terminated).then_some(()));
        let status = child.wait().unwrap();
        let printed = rest.join().unwrap();
        assert!(status.success(), "{status:?}");
        assert!(printed.contains("again=8"), "{printed}");
        h.client.shutdown();
    }
}
