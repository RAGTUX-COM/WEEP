//! What a run.json row is to java-debug (the Java and Kotlin pack's rung 4,
//! `docs/java.md`, "Rung 4: debug"). java-debug is a plugin of JDT LS, so
//! every session is a [`DebugPlan::Server`]: JDT LS' commands (`weep_lsp::jdt`)
//! asked in turn, through the server's row that loads the plugin (its
//! `bundles`), then the session on the port `vscode.java.startDebugSession`
//! gave (`weep_dap::jvm`):
//!
//! - Fleet's `java-source-run` (`sourceFile`, `args`, `options`) and
//!   `maven-run` (`mainClass`, `args`): JDT LS builds the workspace, names
//!   the main class (the source file's, or the one named) and its class
//!   path, and java-debug launches it with the row's arguments, JVM options,
//!   folder and variables on the workspace's JDK;
//! - Fleet's `gradle` with a `run` or `test` task: the build tool runs the
//!   row with `--debug-jvm`, and once the JVM it starts says it waits for a
//!   debugger, java-debug attaches to it (a test, rung 3's one test, is such
//!   a row); `maven` with a phase that runs Surefire: the same with
//!   `-Dmaven.surefire.debug`. The run goes on beside the session, its lines
//!   in the session's run tab;
//! - WEEP's own `weep.jvm-attach` (Fleet has no attach form for the JVM):
//!   an attach to a JVM's debug port, `host` (default `localhost`) and
//!   `port`, with `projectName` for its sources when given.
//!
//! `weep-run`'s `jvm.rs` owns the four Fleet types' command lines: a build
//! tool's line here is the row's own (`RunConfig::command`: the one program
//! rule, Fleet's `maven.home` and `maven.user.settings`) with the switch
//! that makes its JVM wait put in ([`debug_build_line`]).
//!
//! Hot code replace: java-debug reports each JDT LS build to the session,
//! whose client replaces the changed classes when Fleet's
//! `java.debugger.reloadClassesAfterCompilation` is on
//! ([`RELOAD_AFTER_COMPILATION`]), else says once that they can be; Fleet's
//! `debug/reload-changed-classes` replaces them on the user's word.
//!
//! The plans are plain functions, tested below; `pack.rs` reaches
//! [`start`] by the adapter's name.

use super::*;
use crate::debugger::{DebugPlan, PortWait, Prelude, ServerPlan, ServerStep, Then};
use crate::js_debug::Context as PlanContext;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_lsp::jdt;
use weep_run::RunConfig;

/// WEEP's own run.json type: an attach to a JVM's debug port.
pub const ATTACH: &str = "weep.jvm-attach";

/// Fleet's key: "Specifies whether changed classes after compilation can be
/// reloaded". Off unless the user's settings turn it on (IDEA asks in a
/// dialog by default; WEEP has none).
pub const RELOAD_AFTER_COMPILATION: &str = "java.debugger.reloadClassesAfterCompilation";

/// How long java-debug waits for a JVM's debug port (estimate).
const ATTACH_TIMEOUT_MS: u64 = 30_000;

/// The server row that loads java-debug (its `bundles`).
fn host() -> Result<&'static str, String> {
    weep_lang::SERVERS
        .iter()
        .find(|s| {
            s.bundles
                .as_ref()
                .is_some_and(|b| b.names.contains(&weep_dap::JAVA_DEBUG))
        })
        .map(|s| s.id)
        .ok_or_else(|| "no language server loads java-debug".to_string())
}

/// The debug session a row starts, or why not.
pub fn start(config: &RunConfig, cx: &PlanContext) -> Result<DebugPlan, String> {
    let server = host()?;
    let home = user_home();
    let x = |text: &str| weep_run::config::expand_variables(text, cx.root, home.as_deref());
    let (cwd, env) = config.place(cx.root, cx.env_file, None);
    let next: crate::debugger::ServerNext = match config.kind.as_str() {
        ATTACH => {
            let (host, port) = attach_address(config, &x)?;
            let project = text(config, "projectName", &x);
            let name = config.name.clone();
            Arc::new(move |answers| match answers {
                [] => Ok(ask_port()),
                [port_answer, ..] => {
                    let address = debug_address(port_answer)?;
                    Ok(ServerStep::Done(DebugPlan::Start(weep_dap::jvm::attach(
                        &name,
                        &host,
                        port,
                        project.as_deref(),
                        ATTACH_TIMEOUT_MS,
                        &cwd,
                        address,
                    ))))
                }
            })
        }
        "java-source-run" | "maven-run" => {
            let wanted = if config.kind == "maven-run" {
                let class = text(config, "mainClass", &x)
                    .ok_or_else(|| format!("'{}' names no mainClass to debug", config.name))?;
                Wanted::Named(class)
            } else {
                let file = text(config, "sourceFile", &x)
                    .ok_or_else(|| format!("'{}' names no sourceFile to debug", config.name))?;
                let path = Path::new(&file);
                let path = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    cwd.join(path)
                };
                Wanted::File(path)
            };
            let launch = weep_dap::jvm::Launch {
                name: config.name.clone(),
                cwd: cwd.clone(),
                args: words(config, "args", &x).unwrap_or_else(|| config.args.clone()),
                vm_args: words(config, "options", &x).unwrap_or_default(),
                java_exec: weep_toolchain::active_of(weep_toolchain::jdk::KIND.id, &cwd)
                    .and_then(|t| t.tool("java").map(Path::to_path_buf)),
                env: users_own_tool_options(
                    env,
                    std::env::var("JAVA_TOOL_OPTIONS").ok().as_deref(),
                ),
                ..Default::default()
            };
            Arc::new(move |answers| launch_step(&wanted, &launch, answers))
        }
        "gradle" | "maven" => {
            let line = debug_build_line(config, cx, &x)?;
            let name = config.name.clone();
            let maven = config.kind == "maven";
            Arc::new(move |answers| match answers {
                [] => Ok(ask_port()),
                [port_answer, ..] => {
                    let address = debug_address(port_answer)?;
                    let (name, cwd) = (name.clone(), line.cwd.clone());
                    let attach = move |port: u16| {
                        weep_dap::jvm::attach(
                            &name,
                            "localhost",
                            port,
                            None,
                            ATTACH_TIMEOUT_MS,
                            &cwd,
                            address.clone(),
                        )
                    };
                    // Gradle passes the JVM's "Listening" line on; Maven's
                    // Surefire does not, so its port is watched.
                    let then = if maven {
                        const PORT: u16 = weep_dap::jvm::SUREFIRE_DEBUG_PORT;
                        Then::Port(PortWait {
                            after: Arc::new(|l| weep_dap::jvm::surefire_banner(l).then_some(())),
                            taken: Arc::new(|| weep_dap::jvm::port_taken(PORT)),
                            start: Arc::new(move || attach(PORT)),
                        })
                    } else {
                        Then::Line(Arc::new(move |l| {
                            weep_dap::jvm::listening_port(l).map(&attach)
                        }))
                    };
                    Ok(ServerStep::Done(DebugPlan::Prelude(Prelude {
                        command: line.clone(),
                        then,
                        words: None,
                    })))
                }
            })
        }
        other => {
            return Err(format!(
                "java-debug does not debug '{other}' configurations ('{}')",
                config.name
            ))
        }
    };
    Ok(DebugPlan::Server(ServerPlan { server, next }))
}

fn user_home() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// A launched program's variables with `JAVA_TOOL_OPTIONS` the user's
/// own (`own`, WEEP's environment's; empty when unset) unless the row
/// sets it: java-debug starts the program from JDT LS' process, whose
/// variable carries the servers' network guard (`weep_toolchain::jvm`),
/// and the program is the user's, not WEEP's (seen: inherited without
/// this).
fn users_own_tool_options(
    mut env: Vec<(String, String)>,
    own: Option<&str>,
) -> Vec<(String, String)> {
    const KEY: &str = "JAVA_TOOL_OPTIONS";
    if !env.iter().any(|(k, _)| k == KEY) {
        env.push((KEY.to_string(), own.unwrap_or("").to_string()));
    }
    env
}

/// The class a launch runs: a source file's, or one named.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Wanted {
    File(PathBuf),
    Named(String),
}

/// The launch's steps: JDT LS builds, names the main classes, the class
/// path of the one wanted, the debug server's port; then the launch.
fn launch_step(
    wanted: &Wanted,
    launch: &weep_dap::jvm::Launch,
    answers: &[Value],
) -> Result<ServerStep, String> {
    let ask = |command, arguments| Ok(ServerStep::Ask { command, arguments });
    let main = || -> Result<jdt::MainClass, String> {
        let mains = jdt::main_classes(&answers[1]);
        let found = match wanted {
            Wanted::File(file) => jdt::main_class_of_file(&mains, file),
            Wanted::Named(name) => jdt::main_class_named(&mains, name),
        };
        // estimate: the words.
        found.cloned().ok_or_else(|| {
            let what = match wanted {
                Wanted::File(file) => format!("in {}", file.display()),
                Wanted::Named(name) => format!("named {name}"),
            };
            format!(
                "JDT LS knows no class with main {what} (yet: it may still be importing the \
                 project; debug again when its progress ends)"
            )
        })
    };
    match answers.len() {
        0 => ask(jdt::BUILD_WORKSPACE, jdt::build_workspace_args(false)),
        1 => {
            jdt::build_result(&answers[0])?;
            ask(jdt::RESOLVE_MAIN_CLASS, jdt::resolve_main_class_args())
        }
        2 => {
            let main = main()?;
            ask(
                jdt::RESOLVE_CLASSPATH,
                jdt::resolve_classpath_args(&main.main_class, main.project_name.as_deref()),
            )
        }
        3 => ask(jdt::START_DEBUG_SESSION, jdt::start_debug_session_args()),
        _ => {
            let main = main()?;
            let (modules, classes) = jdt::classpath(&answers[2])?;
            let address = debug_address(&answers[3])?;
            let launch = weep_dap::jvm::Launch {
                main_class: main.main_class,
                project_name: main.project_name,
                module_paths: modules,
                class_paths: classes,
                ..launch.clone()
            };
            Ok(ServerStep::Done(DebugPlan::Start(weep_dap::jvm::launch(
                &launch, address,
            ))))
        }
    }
}

fn ask_port() -> ServerStep {
    ServerStep::Ask {
        command: jdt::START_DEBUG_SESSION,
        arguments: jdt::start_debug_session_args(),
    }
}

/// Where java-debug's DAP server inside JDT LS listens, from its answer.
fn debug_address(answer: &Value) -> Result<(String, u16), String> {
    jdt::port(answer)
        .map(|port| ("127.0.0.1".to_string(), port))
        .ok_or_else(|| format!("java-debug gave no port ({answer})"))
}

/// A row's text field, its variables expanded; `None` when absent or empty.
fn text(config: &RunConfig, key: &str, x: &dyn Fn(&str) -> String) -> Option<String> {
    config
        .rest
        .get(key)
        .and_then(Value::as_str)
        .map(x)
        .filter(|t| !t.trim().is_empty())
}

/// A row's list of words (an array, or one string split as a shell would).
fn words(config: &RunConfig, key: &str, x: &dyn Fn(&str) -> String) -> Option<Vec<String>> {
    match config.rest.get(key)? {
        Value::String(text) => Some(weep_run::node::split_words(&x(text))),
        Value::Array(items) => Some(items.iter().filter_map(Value::as_str).map(x).collect()),
        _ => None,
    }
}

/// A [`ATTACH`] row's `host` and `port`.
fn attach_address(config: &RunConfig, x: &dyn Fn(&str) -> String) -> Result<(String, u16), String> {
    let port = match config.rest.get("port") {
        None => {
            return Err(format!(
                "'{}' names no port of a JVM to attach to",
                config.name
            ))
        }
        Some(v) => v
            .as_u64()
            .or_else(|| v.as_str().and_then(|s| x(s).trim().parse().ok()))
            .and_then(|p| u16::try_from(p).ok())
            .ok_or_else(|| format!("'{}': port is no port", config.name))?,
    };
    let host = text(config, "host", x).unwrap_or_else(|| "localhost".to_string());
    Ok((host.trim().to_string(), port))
}

/// Whether a Gradle task runs a JVM that `--debug-jvm` makes wait for a
/// debugger: the `application` plugin's `run`, the `Test` tasks (`test`
/// and its kin, `:app:test`) and the `JavaExec` task WEEP's init script
/// makes for a main class (`<Class>.main`, `weep_run::jvm::main_task`).
fn gradle_debuggable(task: &str) -> bool {
    let name = task.rsplit(':').next().unwrap_or(task);
    if name.starts_with('-') {
        return false;
    }
    name == "run" || name == "test" || name.ends_with("Test") || name.ends_with(".main")
}

/// Whether a Maven goal runs Surefire's tests (a lifecycle phase from
/// `test` on, or Surefire's own goal).
fn maven_runs_tests(goal: &str) -> bool {
    matches!(
        goal,
        "test" | "package" | "integration-test" | "verify" | "install" | "deploy" | "surefire:test"
    )
}

/// The build tool's line a `gradle` or `maven` row debugs with: the row's
/// own line as its run would start it (`weep_run::jvm`: the one program
/// rule, the row's `tasks` and `args`, Fleet's Maven keys), with the
/// switch that makes the JVM it starts wait for a debugger: `--debug-jvm`
/// after the first task that runs one, `-Dmaven.surefire.debug` at a Maven
/// line's end.
fn debug_build_line(
    config: &RunConfig,
    cx: &PlanContext,
    x: &dyn Fn(&str) -> String,
) -> Result<weep_run::Command, String> {
    let tasks = words(config, "tasks", x).unwrap_or_default();
    let mut row = config.clone();
    if config.kind == "gradle" {
        let Some(at) = tasks.iter().position(|t| gradle_debuggable(t)) else {
            // estimate: the words.
            return Err(format!(
                "'{}': Gradle debugs the JVM of a run or test task (--debug-jvm), and the row runs {}",
                config.name,
                if tasks.is_empty() { "no task".to_string() } else { tasks.join(" ") }
            ));
        };
        let mut with = tasks;
        with.insert(at + 1, "--debug-jvm".into());
        row.rest.insert("tasks".into(), serde_json::json!(with));
    } else {
        if !tasks.iter().any(|g| maven_runs_tests(g)) {
            return Err(format!(
                "'{}': Maven debugs Surefire's tests (-Dmaven.surefire.debug); debug a main \
                 class with a maven-run row",
                config.name
            ));
        }
        let mut args = words(config, "args", x).unwrap_or_else(|| config.args.clone());
        args.push("-Dmaven.surefire.debug".into());
        row.rest.remove("args");
        row.args = args;
    }
    row.command(cx.root, cx.env_file)
}

/// The console's words for a `redefineClasses` answer.
fn reload_words(result: Result<&Value, &str>) -> String {
    match result {
        Ok(answer) => weep_dap::jvm::reloaded_words(answer).trim_end().to_string(),
        Err(e) => weep_dap::jvm::reload_failed_words(e),
    }
}

impl Workspace {
    /// Fleet's `debug/reload-changed-classes`: the classes JDT LS compiled
    /// since the session started (or since the last replace) put into the
    /// running program (hot code replace), its answer in the console.
    pub(super) fn debug_reload_changed_classes(
        &mut self,
        _: &DebugReloadChangedClasses,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // estimate: the words.
        let session = self
            .command_session(cx)
            .filter(|s| s.read(cx).adapter == weep_dap::JAVA_DEBUG);
        let Some(session) = session else {
            self.notify_error(
                "Cannot reload classes",
                "No Java debug session is running".into(),
                cx,
            );
            return;
        };
        session.update(cx, |s, cx| {
            s.custom_request(
                weep_dap::jvm::REDEFINE_CLASSES,
                serde_json::json!({}),
                crate::debugger::CustomWords(reload_words),
                cx,
            )
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(json: Value) -> RunConfig {
        serde_json::from_value(json).unwrap()
    }

    fn context(root: &Path) -> PlanContext<'_> {
        PlanContext {
            root,
            env_file: None,
            config_dir: None,
            skip_dependencies: false,
            python_paths: &[],
            cache_dir: None,
        }
    }

    fn plan(config: &RunConfig, root: &Path) -> ServerPlan {
        match start(config, &context(root)) {
            Ok(DebugPlan::Server(plan)) => plan,
            Ok(_) => panic!("not a server plan"),
            Err(e) => panic!("{e}"),
        }
    }

    fn asked(step: Result<ServerStep, String>) -> &'static str {
        match step {
            Ok(ServerStep::Ask { command, .. }) => command,
            Ok(ServerStep::Done(_)) => "done",
            Err(e) => panic!("{e}"),
        }
    }

    #[test]
    fn java_debug_is_loaded_by_jdtls_and_is_javas_adapter() {
        assert_eq!(host(), Ok("jdtls"));
        let java = weep_lang::language("java").unwrap();
        assert_eq!(java.adapter, Some(weep_dap::JAVA_DEBUG));
        assert!(java.run_types.contains(&ATTACH));
        assert_eq!(weep_lang::of_run_type(ATTACH).map(|l| l.id), Some("java"));
        // The Kotlin check (`docs/java.md`, rung 4): no adapter for Kotlin.
        assert_eq!(weep_lang::language("kotlin").unwrap().adapter, None);
    }

    #[test]
    fn a_source_file_is_built_resolved_and_launched() {
        let root = Path::new("/w");
        let config = row(json!({
            "name": "Hello", "type": "java-source-run", "sourceFile": "src/Hello.java",
            "args": ["a", "b c"], "options": ["-ea"], "environment": {"K": "V"}
        }));
        let plan = plan(&config, root);
        assert_eq!(plan.server, "jdtls");
        let next = |a: &[Value]| (plan.next)(a);
        assert_eq!(asked(next(&[])), jdt::BUILD_WORKSPACE);
        assert_eq!(asked(next(&[json!(1)])), jdt::RESOLVE_MAIN_CLASS);
        let failed = next(&[json!(0)]);
        assert!(matches!(failed, Err(e) if e.contains("failed")));
        let mains = json!([
            {"mainClass": "Other", "projectName": "p", "filePath": "/w/src/Other.java"},
            {"mainClass": "Hello", "projectName": "p", "filePath": "/w/src/Hello.java"}
        ]);
        let Ok(ServerStep::Ask { command, arguments }) = next(&[json!(1), mains.clone()]) else {
            panic!()
        };
        assert_eq!(command, jdt::RESOLVE_CLASSPATH);
        assert_eq!(arguments, vec![json!("Hello"), json!("p")]);
        let cp = json!([[], ["/w/bin"]]);
        assert_eq!(
            asked(next(&[json!(1), mains.clone(), cp.clone()])),
            jdt::START_DEBUG_SESSION
        );
        let done = next(&[json!(1), mains, cp, json!(4711)]);
        let Ok(ServerStep::Done(DebugPlan::Start(weep_dap::Start::Configured(c)))) = done else {
            panic!("a launch")
        };
        assert_eq!(c.address, Some(("127.0.0.1".into(), 4711)));
        assert_eq!(c.arguments["mainClass"], "Hello");
        assert_eq!(c.arguments["classPaths"], json!(["/w/bin"]));
        assert_eq!(c.arguments["args"], "a \"b c\"");
        assert_eq!(c.arguments["vmArgs"], "-ea");
        assert_eq!(c.arguments["env"]["K"], "V");
        assert!(c.arguments["env"].get("JAVA_TOOL_OPTIONS").is_some());
        // A file with no main is said.
        let none = next(&[json!(1), json!([])]);
        assert!(
            matches!(none, Err(e) if e.contains("no class with main in ")
            && Path::new(e.rsplit(" in ").next().unwrap().split_whitespace().next().unwrap())
                .ends_with("src/Hello.java"))
        );
    }

    #[test]
    fn a_maven_run_row_launches_its_main_class() {
        let config = row(json!({"name": "M", "type": "maven-run", "mainClass": "demo.App"}));
        let plan = plan(&config, Path::new("/w"));
        let mains = json!([{"mainClass": "demo.App", "projectName": "app"}]);
        let Ok(ServerStep::Ask { arguments, .. }) = (plan.next)(&[json!(2), mains]) else {
            panic!()
        };
        assert_eq!(arguments, vec![json!("demo.App"), json!("app")]);
        let missing = row(json!({"name": "M", "type": "maven-run"}));
        assert!(start(&missing, &context(Path::new("/w"))).is_err());
    }

    #[test]
    fn an_attach_row_asks_the_port_then_attaches() {
        let config = row(json!({"name": "R", "type": ATTACH, "port": 5005}));
        let plan = plan(&config, Path::new("/w"));
        assert_eq!(asked((plan.next)(&[])), jdt::START_DEBUG_SESSION);
        let Ok(ServerStep::Done(DebugPlan::Start(start))) = (plan.next)(&[json!(9)]) else {
            panic!()
        };
        assert!(start.is_attach());
        let weep_dap::Start::Configured(c) = start else {
            panic!()
        };
        assert_eq!(
            (
                c.arguments["hostName"].as_str(),
                c.arguments["port"].as_u64()
            ),
            (Some("localhost"), Some(5005))
        );
        assert_eq!(c.address, Some(("127.0.0.1".into(), 9)));
        let no_port = row(json!({"name": "R", "type": ATTACH}));
        assert!(start_err(&no_port).contains("no port"));
        let bad = row(json!({"name": "R", "type": ATTACH, "port": "x"}));
        assert!(start_err(&bad).contains("no port"));
    }

    fn start_err(config: &RunConfig) -> String {
        match start(config, &context(Path::new("/w"))) {
            Err(e) => e,
            Ok(_) => panic!("planned"),
        }
    }

    #[test]
    fn a_gradle_test_row_runs_with_debug_jvm_and_attaches_at_its_line() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("gradlew"), "#!/bin/sh\n").unwrap();
        let config = row(json!({
            "name": "T", "type": "gradle", "tasks": ["test", "--tests", "demo.AppTest"]
        }));
        let plan = plan(&config, root);
        assert_eq!(asked((plan.next)(&[])), jdt::START_DEBUG_SESSION);
        let Ok(ServerStep::Done(DebugPlan::Prelude(prelude))) = (plan.next)(&[json!(7)]) else {
            panic!()
        };
        // The row's own line (the one program rule: this wrapper is not
        // downloaded, so `gradle` where `PATH` has one, else the wrapper),
        // the switch after the task.
        let words = ["test", "--debug-jvm", "--tests", "demo.AppTest"];
        assert!(prelude.command.args.ends_with(&words.map(String::from)));
        let first = prelude.command.args.len() - words.len();
        let program = match first {
            0 => prelude.command.program.clone(),
            _ => prelude.command.args[0].clone(),
        };
        assert!(
            program == "gradle" || program == root.join("gradlew").display().to_string(),
            "{program}"
        );
        let Then::Line(of) = &prelude.then else {
            panic!()
        };
        assert!(of("> Task :test").is_none());
        let start = of("Listening for transport dt_socket at address: 5005").unwrap();
        let weep_dap::Start::Configured(c) = start else {
            panic!()
        };
        assert_eq!(c.arguments["port"], 5005);
        assert_eq!(c.address, Some(("127.0.0.1".into(), 7)));
        // No JVM to wait for: said.
        let build = row(json!({"name": "B", "type": "gradle", "tasks": ["build"]}));
        assert!(start_err(&build).contains("run or test task"));
    }

    #[test]
    fn a_maven_test_row_runs_surefire_waiting_for_the_debugger() {
        let config = row(
            json!({"name": "T", "type": "maven", "tasks": ["test"], "args": ["-Dtest=AppTest"]}),
        );
        let plan = plan(&config, Path::new("/nowhere"));
        let Ok(ServerStep::Done(DebugPlan::Prelude(prelude))) = (plan.next)(&[json!(7)]) else {
            panic!()
        };
        assert_eq!(prelude.command.program, "mvn");
        assert_eq!(
            prelude.command.args,
            ["test", "-Dtest=AppTest", "-Dmaven.surefire.debug"]
        );
        // Surefire says nothing of its waiting JVM: the port is watched
        // from its banner on.
        let Then::Port(wait) = &prelude.then else {
            panic!()
        };
        assert!((wait.after)("[INFO] Compiling 1 source file").is_none());
        assert!((wait.after)("[INFO]  T E S T S").is_some());
        let weep_dap::Start::Configured(c) = (wait.start)() else {
            panic!()
        };
        assert_eq!(c.arguments["request"], "attach");
        assert_eq!(c.arguments["port"], 5005);
        let compile = row(json!({"name": "C", "type": "maven", "tasks": ["compile"]}));
        assert!(start_err(&compile).contains("maven-run"));
    }

    #[test]
    fn a_gradle_task_debugs_when_it_runs_a_jvm() {
        for task in [
            "run",
            "test",
            ":app:test",
            "integrationTest",
            ":app:run",
            ":app:demo.App.main",
        ] {
            assert!(gradle_debuggable(task), "{task}");
        }
        for task in ["build", "jar", "--tests", "clean"] {
            assert!(!gradle_debuggable(task), "{task}");
        }
    }

    #[test]
    fn a_launched_program_gets_the_users_own_jvm_options() {
        let env = users_own_tool_options(vec![("K".into(), "V".into())], Some("-Xmx1g"));
        assert_eq!(
            env[1],
            ("JAVA_TOOL_OPTIONS".to_string(), "-Xmx1g".to_string())
        );
        let none = users_own_tool_options(Vec::new(), None);
        assert_eq!(none, [("JAVA_TOOL_OPTIONS".to_string(), String::new())]);
        let rows = vec![("JAVA_TOOL_OPTIONS".to_string(), "-ea".to_string())];
        assert_eq!(users_own_tool_options(rows.clone(), Some("-x")), rows);
    }

    #[test]
    fn the_reload_is_said() {
        assert_eq!(
            reload_words(Ok(&json!({"changedClasses": ["A", "B"]}))),
            "Reloaded 2 classes: A, B."
        );
        assert!(reload_words(Err("add method not implemented")).contains("not reloaded"));
    }
}
