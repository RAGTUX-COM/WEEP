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
//!   `-Dmaven.surefire.debug=<options>` on a free port WEEP chose (the
//!   row's own switch and port where it has one; `-Dmaven.failsafe.debug`
//!   for integration tests alone, [`maven_debug`]). The run goes on beside
//!   the session, its lines in the session's run tab, and ends with the
//!   session when the user stops it;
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
            let build: BuildLine = {
                let (config, root) = (config.clone(), cx.root.to_path_buf());
                let env_file = cx.env_file.map(Path::to_path_buf);
                Arc::new(move || {
                    let cx = PlanContext {
                        root: &root,
                        env_file: env_file.as_deref(),
                        config_dir: None,
                        skip_dependencies: false,
                        python_paths: &[],
                        cache_dir: None,
                    };
                    let x = |text: &str| {
                        weep_run::config::expand_variables(text, &root, home.as_deref())
                    };
                    debug_build_line(&config, &cx, &x, &weep_dap::jvm::free_port)
                })
            };
            // A row that cannot be debugged says so before anything starts.
            build()?;
            let name = config.name.clone();
            Arc::new(move |answers| match answers {
                [] => Ok(ask_port()),
                [port_answer, ..] => {
                    let address = debug_address(port_answer)?;
                    let prelude = build_prelude(name.clone(), build.clone(), address)?;
                    Ok(ServerStep::Done(DebugPlan::Prelude(prelude)))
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

/// Makes a `gradle` or `maven` row's line and the port its JVM waits on
/// ([`debug_build_line`]).
type BuildLine = Arc<dyn Fn() -> Result<(weep_run::Command, Option<u16>), String> + Send + Sync>;

/// The build tool's run and the attach to the JVM it starts. Its line is
/// made for this start: a restart makes it again, with another free port
/// (the last run's may be held still, or be another program's by then).
fn build_prelude(
    name: String,
    build: BuildLine,
    address: (String, u16),
) -> Result<Prelude, String> {
    let (command, port) = build()?;
    let attach = {
        let (name, cwd, address) = (name.clone(), command.cwd.clone(), address.clone());
        move |port: u16| {
            weep_dap::jvm::attach(
                &name,
                "localhost",
                port,
                None,
                ATTACH_TIMEOUT_MS,
                &cwd,
                address.clone(),
            )
        }
    };
    // Gradle passes the JVM's "Listening" line on; Maven's Surefire does
    // not, so its port (the row's own, else the one WEEP chose) is watched.
    let then = match port {
        Some(port) => Then::Port(PortWait {
            after: Arc::new(|l| weep_dap::jvm::surefire_banner(l).then_some(())),
            taken: Arc::new(move || weep_dap::jvm::port_taken(port)),
            start: Arc::new(move || attach(port)),
        }),
        None => Then::Line(Arc::new(move |l| {
            weep_dap::jvm::listening_port(l).map(&attach)
        })),
    };
    Ok(Prelude {
        command,
        then,
        words: None,
        again: Some(Arc::new(move || {
            build_prelude(name.clone(), build.clone(), address.clone())
        })),
    })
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
/// `test` on, or Surefire's own goal, short or with its coordinates).
fn maven_runs_tests(goal: &str) -> bool {
    matches!(
        goal,
        "test" | "package" | "integration-test" | "verify" | "install" | "deploy"
    ) || (goal.contains("surefire") && goal.ends_with(":test"))
}

/// Whether a Maven goal runs Failsafe's integration tests where the
/// project has them (the phases from `integration-test` on, or Failsafe's
/// own goal).
fn maven_runs_integration_tests(goal: &str) -> bool {
    matches!(goal, "integration-test" | "verify" | "install" | "deploy")
        || (goal.contains("failsafe") && goal.ends_with(":integration-test"))
}

/// How a Maven row's forked test JVM is made to wait for the debugger:
/// the port it waits on, and the switch WEEP adds to the line (none where
/// the row has its own).
#[derive(Clone, Debug, PartialEq, Eq)]
struct MavenDebug {
    port: u16,
    switch: Option<String>,
}

/// The value a Maven line gives the user property `key` (`-Dkey`,
/// `-Dkey=value`, `-D key=value`): `Some(None)` for the bare switch.
fn maven_property<'a>(words: &'a [String], key: &str) -> Option<Option<&'a str>> {
    let mut found = None;
    let mut iter = words.iter();
    while let Some(word) = iter.next() {
        let defined = match word.strip_prefix("-D") {
            Some("") => iter.next().map(String::as_str),
            other => other,
        };
        let Some(defined) = defined else { continue };
        if defined == key {
            found = Some(None);
        } else if let Some(value) = defined.strip_prefix(key).and_then(|v| v.strip_prefix('=')) {
            found = Some(Some(value));
        }
    }
    found
}

/// [`MavenDebug`] of a Maven row's `words` (its tasks and arguments).
///
/// - The row's own `-Dmaven.surefire.debug` or `-Dmaven.failsafe.debug`
///   stands: nothing is added, and the port is its `address=` (5005 for
///   the bare switch, the plugins' default). One that names no port is
///   refused in words: nobody could know where the JVM waits.
/// - Else WEEP adds the switch with a port `free` chose (so two sessions
///   run side by side, and a 5005 in use is no dead end); the bare switch
///   and 5005 only where no port could be had.
/// - Which plugin: Failsafe's where the row runs integration tests alone
///   (Failsafe's own goal with no phase that runs Surefire first) or
///   picks them (`-Dit.test=` with no `-Dtest=`, on a phase that reaches
///   them); else Surefire's, whose fork is the first to run. One session
///   debugs one fork.
fn maven_debug(
    name: &str,
    words: &[String],
    free: &dyn Fn() -> Option<u16>,
) -> Result<MavenDebug, String> {
    use weep_dap::jvm::{forked_debug_options, forked_debug_port, FAILSAFE_DEBUG, SUREFIRE_DEBUG};
    let goals: Vec<&str> = words
        .iter()
        .map(String::as_str)
        .filter(|w| !w.starts_with('-'))
        .collect();
    let unit = goals.iter().any(|g| maven_runs_tests(g));
    let integration = goals.iter().any(|g| maven_runs_integration_tests(g));
    if !unit && !integration {
        // estimate: the words.
        return Err(format!(
            "'{name}': Maven debugs Surefire's tests (-Dmaven.surefire.debug) and Failsafe's \
             (-Dmaven.failsafe.debug); debug a main class with a maven-run row"
        ));
    }
    for key in [SUREFIRE_DEBUG, FAILSAFE_DEBUG] {
        if let Some(value) = maven_property(words, key) {
            // estimate: the words.
            let port = forked_debug_port(value).ok_or_else(|| {
                format!(
                    "'{name}': its own -D{key} names no port (address=<port>) for the debugger \
                     to attach to"
                )
            })?;
            return Ok(MavenDebug { port, switch: None });
        }
    }
    let picks_integration =
        maven_property(words, "it.test").is_some() && maven_property(words, "test").is_none();
    let key = if integration && (!unit || picks_integration) {
        FAILSAFE_DEBUG
    } else {
        SUREFIRE_DEBUG
    };
    Ok(match free() {
        Some(port) => MavenDebug {
            port,
            switch: Some(format!("-D{key}={}", forked_debug_options(port))),
        },
        None => MavenDebug {
            port: weep_dap::jvm::SUREFIRE_DEBUG_PORT,
            switch: Some(format!("-D{key}")),
        },
    })
}

/// The build tool's line a `gradle` or `maven` row debugs with: the row's
/// own line as its run would start it (`weep_run::jvm`: the one program
/// rule, the row's `tasks` and `args`, Fleet's Maven keys), with the
/// switch that makes the JVM it starts wait for a debugger: `--debug-jvm`
/// after the first task that runs one; at a Maven line's end
/// `-Dmaven.surefire.debug=<options>` (or Failsafe's) with a port `free`
/// chose, unless the row has its own ([`maven_debug`]). With a Maven line
/// comes the port its fork waits on (Gradle says its own in a line).
fn debug_build_line(
    config: &RunConfig,
    cx: &PlanContext,
    x: &dyn Fn(&str) -> String,
    free: &dyn Fn() -> Option<u16>,
) -> Result<(weep_run::Command, Option<u16>), String> {
    let tasks = words(config, "tasks", x).unwrap_or_default();
    let mut row = config.clone();
    let mut port = None;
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
        let mut args = words(config, "args", x).unwrap_or_else(|| config.args.clone());
        let all: Vec<String> = tasks.iter().chain(&args).cloned().collect();
        let debug = maven_debug(&config.name, &all, free)?;
        port = Some(debug.port);
        args.extend(debug.switch);
        row.rest.remove("args");
        row.args = args;
    }
    Ok((row.command(cx.root, cx.env_file)?, port))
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
        // The switch with a port WEEP chose, at the line's end.
        let (switch, before) = prelude.command.args.split_last().unwrap();
        assert_eq!(before, ["test", "-Dtest=AppTest"]);
        let options = switch.strip_prefix("-Dmaven.surefire.debug=").unwrap();
        let port = weep_dap::jvm::forked_debug_port(Some(options)).unwrap();
        assert_ne!(port, 0);
        assert_eq!(options, weep_dap::jvm::forked_debug_options(port));
        // Surefire says nothing of its waiting JVM: the port is watched
        // from its banner on.
        let Then::Port(wait) = &prelude.then else {
            panic!()
        };
        assert!((wait.after)("[INFO] Compiling 1 source file").is_none());
        assert!((wait.after)("[INFO]  T E S T S").is_some());
        assert!(!(wait.taken)());
        let held = std::net::TcpListener::bind(("127.0.0.1", port));
        assert!(held.is_err() || (wait.taken)());
        let weep_dap::Start::Configured(c) = (wait.start)() else {
            panic!()
        };
        assert_eq!(c.arguments["request"], "attach");
        assert_eq!(c.arguments["port"], port);
        // Started again, the first port still held: another one, in the line
        // and in the attach.
        let _held = held;
        let again = (prelude.again.as_ref().unwrap())().unwrap();
        let options = again.command.args.last().unwrap();
        let options = options.strip_prefix("-Dmaven.surefire.debug=").unwrap();
        let next = weep_dap::jvm::forked_debug_port(Some(options)).unwrap();
        assert_ne!(next, port);
        let Then::Port(wait) = &again.then else {
            panic!()
        };
        let weep_dap::Start::Configured(c) = (wait.start)() else {
            panic!()
        };
        assert_eq!(c.arguments["port"], next);
        assert_eq!(c.address, Some(("127.0.0.1".into(), 7)));
        assert!(again.again.is_some(), "and the time after that");
        let compile = row(json!({"name": "C", "type": "maven", "tasks": ["compile"]}));
        assert!(start_err(&compile).contains("maven-run"));
    }

    #[test]
    fn a_maven_rows_port_is_its_own_or_a_free_one() {
        let w = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let free = || Some(41000);
        let of = |words: &[&str]| maven_debug("T", &w(words), &free);
        let ours = |key: &str| {
            Ok(MavenDebug {
                port: 41000,
                switch: Some(format!(
                    "-D{key}=-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=localhost:41000"
                )),
            })
        };
        // No switch of the row's: WEEP's, with the free port.
        assert_eq!(of(&["test", "-Dtest=A"]), ours("maven.surefire.debug"));
        assert_eq!(of(&["verify"]), ours("maven.surefire.debug"));
        // Two sessions: two ports.
        let next = std::cell::Cell::new(41000u16);
        let counting = || {
            next.set(next.get() + 1);
            Some(next.get())
        };
        let first = maven_debug("T", &w(&["test"]), &counting).unwrap();
        let second = maven_debug("T", &w(&["test"]), &counting).unwrap();
        assert_ne!(first.port, second.port);
        // No port to be had: the bare switch, the plugin's 5005.
        assert_eq!(
            maven_debug("T", &w(&["test"]), &|| None),
            Ok(MavenDebug {
                port: 5005,
                switch: Some("-Dmaven.surefire.debug".into())
            })
        );
        // The row's own switch stands: bare, with options, as two words.
        let own = |port| Ok(MavenDebug { port, switch: None });
        assert_eq!(of(&["test", "-Dmaven.surefire.debug"]), own(5005));
        assert_eq!(of(&["test", "-Dmaven.surefire.debug=true"]), own(5005));
        assert_eq!(
            of(&[
                "test",
                "-Dmaven.surefire.debug=-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=localhost:8000"
            ]),
            own(8000)
        );
        assert_eq!(
            of(&[
                "-D",
                "maven.surefire.debug=-Xrunjdwp:transport=dt_socket,address=8001",
                "test"
            ]),
            own(8001)
        );
        assert_eq!(
            of(&[
                "verify",
                "-Dmaven.failsafe.debug=-agentlib:jdwp=address=*:8002,server=y"
            ]),
            own(8002)
        );
        // One that names no port is refused in words.
        let none = of(&[
            "test",
            "-Dmaven.surefire.debug=-agentlib:jdwp=transport=dt_socket,server=y",
        ]);
        assert!(none.unwrap_err().contains("names no port"));
        // Failsafe's switch for integration tests alone: its own goal, or
        // `-Dit.test` on a phase that reaches them; Surefire's fork is the
        // first of a `verify` otherwise, and of one that picks a unit test.
        assert_eq!(
            of(&["failsafe:integration-test"]),
            ours("maven.failsafe.debug")
        );
        assert_eq!(
            of(&[
                "compile",
                "org.apache.maven.plugins:maven-failsafe-plugin:3.2.5:integration-test"
            ]),
            ours("maven.failsafe.debug")
        );
        assert_eq!(
            of(&["verify", "-Dit.test=AppIT"]),
            ours("maven.failsafe.debug")
        );
        assert_eq!(
            of(&["verify", "-Dit.test=AppIT", "-Dtest=AppTest"]),
            ours("maven.surefire.debug")
        );
        assert_eq!(
            of(&["test", "-Dit.test=AppIT"]),
            ours("maven.surefire.debug")
        );
        assert_eq!(
            of(&["test", "failsafe:integration-test"]),
            ours("maven.surefire.debug")
        );
        // Nothing that runs a test JVM.
        assert!(of(&["compile"]).unwrap_err().contains("maven-run"));
        assert!(of(&[]).is_err());
        // The row's line: its own switch is not said twice.
        let config = row(json!({
            "name": "T", "type": "maven", "tasks": ["test"],
            "args": ["-Dmaven.surefire.debug=-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=localhost:8000"]
        }));
        let cx = context(Path::new("/nowhere"));
        let (line, port) = debug_build_line(&config, &cx, &|t: &str| t.to_string(), &free).unwrap();
        assert_eq!(port, Some(8000));
        assert_eq!(line.args.len(), 2);
        // Gradle's line names no port: its JVM says it.
        let gradle = row(json!({"name": "G", "type": "gradle", "tasks": ["test"]}));
        let (line, port) = debug_build_line(&gradle, &cx, &|t: &str| t.to_string(), &free).unwrap();
        assert_eq!(port, None);
        assert!(line
            .args
            .ends_with(&["test".to_string(), "--debug-jvm".to_string()]));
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
