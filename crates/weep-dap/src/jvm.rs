//! java-debug (the Java and Kotlin pack's rung 4, `docs/java.md`):
//! Microsoft's Java Debug Server, a plugin of Eclipse JDT LS. It has no
//! program of its own: JDT LS loads its jar at its start (the server row's
//! `bundles`, `weep_lsp::servers::ServerCommand::set_bundles`), and the
//! plugin's command `vscode.java.startDebugSession` (`weep_lsp::jdt`)
//! opens a DAP server inside JDT LS and answers its port. A session is a
//! connection there ([`crate::Configuration::address`]); the launch names
//! a main class with the class path JDT LS resolved for it, an attach a
//! JVM's JDWP address.
//!
//! What is here: where the jar is ([`find_jar`]: VS Code's Java debugger
//! extension the user has, else the release installed into WEEP's own
//! folder on the user's click, `install::JAVA_DEBUG_RELEASE`), the words for
//! a missing one, java-debug's `launch` and `attach` arguments, the line a
//! JVM started with `-agentlib:jdwp` prints when it waits for a debugger
//! (Gradle's `--debug-jvm`, Surefire's `-Dmaven.surefire.debug`), and the
//! custom request that reloads changed classes (hot code replace).

use crate::{AdapterCommand, Configuration, Start};
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};

/// java-debug's own request that replaces the classes JDT LS compiled
/// since the session started or the last replace ("hot code replace");
/// its answer's `changedClasses` names them.
pub const REDEFINE_CLASSES: &str = "redefineClasses";

/// What the console says once a session when java-debug reports a
/// build and its classes are not replaced by themselves.
pub const RELOAD_OFFERED: &str = "Classes were compiled: Reload Changed Classes (debug/reload-changed-classes) puts them into the running program.\n";

/// Whether an adapter's own event is java-debug's word that JDT LS built
/// the workspace (`hotcodereplace` with `changeType` `BUILD_COMPLETE`):
/// the moment its client replaces the changed classes (java-debug does not
/// do it itself, whatever its `hotCodeReplace` setting: seen, 0.53.2).
pub fn is_build_complete(event: &str, body: &Value) -> bool {
    event == "hotcodereplace"
        && body.get("changeType").and_then(Value::as_str) == Some("BUILD_COMPLETE")
}

/// The console's line for a replace's answer. The words are estimates.
pub fn reloaded_words(answer: &Value) -> String {
    let classes = changed_classes(answer);
    match classes.len() {
        0 => "No class changed: nothing was reloaded.\n".to_string(),
        1 => format!("Reloaded {}.\n", classes[0]),
        n => format!("Reloaded {n} classes: {}.\n", classes.join(", ")),
    }
}

/// The console's line for a replace that failed (the JVM refuses a change
/// of a class's shape: a method or field added or removed).
pub fn reload_failed_words(error: &str) -> String {
    format!("The classes were not reloaded: {error}")
}

/// Where a JVM that waits for a debugger listens when the build tool
/// chooses (Gradle's `--debug-jvm` and Surefire's `-Dmaven.surefire.debug`
/// both take 5005).
pub const BUILD_TOOL_PORT: u16 = 5005;

/// The adapter's "program": its jar, which the language server loads.
pub fn adapter(own: Option<&Path>) -> Option<AdapterCommand> {
    let jar = find_jar(own)?;
    Some(AdapterCommand {
        name: crate::JAVA_DEBUG.into(),
        program: jar,
        args: Vec::new(),
        server: false,
    })
}

/// java-debug's jar on this machine: the user's own (the newest VS Code
/// Java debugger extension in VS Code's extension folders), else the
/// release installed into WEEP's adapters folder `own`.
pub fn find_jar(own: Option<&Path>) -> Option<PathBuf> {
    find_jar_in(own, home().as_deref())
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// VS Code's extension folders under the home folder (VS Code, its
/// Insiders build, VSCodium and other builds of Code - OSS, a remote
/// server's), where the extension `vscjava.vscode-java-debug-<version>`
/// keeps the jar in `server/`.
const EXTENSION_FOLDERS: [&str; 4] = [
    ".vscode/extensions",
    ".vscode-insiders/extensions",
    ".vscode-oss/extensions",
    ".vscode-server/extensions",
];

const EXTENSION: &str = "vscjava.vscode-java-debug-";
const JAR_PREFIX: &str = "com.microsoft.java.debug.plugin-";

/// [`find_jar`] with the home folder given.
pub fn find_jar_in(own: Option<&Path>, home: Option<&Path>) -> Option<PathBuf> {
    let users = home.into_iter().flat_map(|home| {
        EXTENSION_FOLDERS
            .iter()
            .filter_map(move |folder| newest_extension_jar(&home.join(folder)))
    });
    let mut found: Vec<PathBuf> = users.collect();
    // The newest of them by the jar's own version.
    found.sort_by_key(|jar| version_of(jar));
    found
        .pop()
        .or_else(|| crate::install::JAVA_DEBUG_RELEASE.installed(own?))
}

/// The jar of the newest `vscjava.vscode-java-debug-*` in `folder`.
fn newest_extension_jar(folder: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(folder).ok()?;
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(EXTENSION))
        .filter_map(|e| plugin_jar(&e.path().join("server")))
        .max_by_key(|jar| version_of(jar))
}

/// The plugin's jar in `folder`, the newest when there are several.
pub fn plugin_jar(folder: &Path) -> Option<PathBuf> {
    std::fs::read_dir(folder)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned());
            name.is_some_and(|n| n.starts_with(JAR_PREFIX) && n.ends_with(".jar"))
        })
        .max_by_key(|jar| version_of(jar))
}

/// A jar's version from its name (`com.microsoft.java.debug.plugin-0.53.2.jar`),
/// as numbers to compare.
fn version_of(jar: &Path) -> Vec<u64> {
    let name = jar.file_name().unwrap_or_default().to_string_lossy();
    let version = name
        .strip_prefix(JAR_PREFIX)
        .and_then(|v| v.strip_suffix(".jar"))
        .unwrap_or("");
    version
        .split(['.', '-'])
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// What to say where [`find_jar`] found nothing (the notification offers
/// the pinned release's install beside it). The words are estimates.
pub fn missing() -> String {
    let r = &crate::install::JAVA_DEBUG_RELEASE;
    format!(
        "Debugging Java needs java-debug, a plugin of JDT LS: VS Code's Java debugger \
         extension (vscjava.vscode-java-debug) has its jar, or WEEP can put java-debug {} from \
         Maven Central into its adapters folder ({}). JDT LS loads it when it starts.",
        r.version, r.url
    )
}

/// java-debug's `launch` of a main class.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launch {
    /// The session's name (the run.json row's).
    pub name: String,
    /// The class with `main`, as JDT LS resolved it (`demo.App`), or a
    /// source file's path for a single-file program.
    pub main_class: String,
    /// JDT LS' project of the class (`resolveMainClass`' `projectName`),
    /// through which the adapter finds sources and evaluates.
    pub project_name: Option<String>,
    /// `resolveClasspath`' two lists.
    pub module_paths: Vec<String>,
    pub class_paths: Vec<String>,
    pub cwd: PathBuf,
    pub args: Vec<String>,
    /// The JVM's own options (Fleet's `options`).
    pub vm_args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// The `java` to run: the workspace's JDK's. `None`: the adapter's own
    /// choice (the project's JDK in JDT LS).
    pub java_exec: Option<PathBuf>,
    pub stop_on_entry: bool,
}

/// The [`Start`] of a [`Launch`], a connection to the adapter at
/// `address` (the port `vscode.java.startDebugSession` gave).
pub fn launch(launch: &Launch, address: (String, u16)) -> Start {
    let mut m = Map::new();
    m.insert("type".into(), json!("java"));
    m.insert("request".into(), json!("launch"));
    m.insert("name".into(), json!(launch.name));
    m.insert("mainClass".into(), json!(launch.main_class));
    if let Some(project) = &launch.project_name {
        m.insert("projectName".into(), json!(project));
    }
    m.insert("modulePaths".into(), json!(launch.module_paths));
    m.insert("classPaths".into(), json!(launch.class_paths));
    m.insert("cwd".into(), json!(launch.cwd));
    // Both lists as one line each, as java-debug reads them (its own
    // splitting honours double quotes).
    m.insert("args".into(), json!(command_line(&launch.args)));
    m.insert("vmArgs".into(), json!(command_line(&launch.vm_args)));
    let env: Map<String, Value> = launch
        .env
        .iter()
        .map(|(k, v)| (k.clone(), json!(v)))
        .collect();
    m.insert("env".into(), Value::Object(env));
    if let Some(java) = &launch.java_exec {
        m.insert("javaExec".into(), json!(java));
    }
    // The program's output comes back as the adapter's `output` events
    // (the session's console); no terminal is asked for.
    m.insert("console".into(), json!("internalConsole"));
    m.insert("stopOnEntry".into(), json!(launch.stop_on_entry));
    m.insert("noDebug".into(), json!(false));
    configured(false, m, &launch.cwd, address)
}

/// java-debug's `attach` to a JVM listening for a debugger (JDWP) at
/// `host` and `port`; `project_name` names JDT LS' project whose sources
/// the stops show, when one is known. `timeout` in milliseconds.
pub fn attach(
    name: &str,
    host: &str,
    port: u16,
    project_name: Option<&str>,
    timeout: u64,
    cwd: &Path,
    address: (String, u16),
) -> Start {
    let mut m = Map::new();
    m.insert("type".into(), json!("java"));
    m.insert("request".into(), json!("attach"));
    m.insert("name".into(), json!(name));
    m.insert("hostName".into(), json!(host));
    m.insert("port".into(), json!(port));
    m.insert("timeout".into(), json!(timeout));
    if let Some(project) = project_name {
        m.insert("projectName".into(), json!(project));
    }
    configured(true, m, cwd, address)
}

fn configured(attach: bool, m: Map<String, Value>, cwd: &Path, address: (String, u16)) -> Start {
    Start::Configured(Configuration {
        attach,
        arguments: Value::Object(m),
        cwd: cwd.to_path_buf(),
        before: Vec::new(),
        address: Some(address),
    })
}

/// Words as one command line java-debug splits again: a word with a space,
/// a tab or a double quote in it is quoted, its quotes escaped.
pub fn command_line(words: &[String]) -> String {
    words
        .iter()
        .map(|w| {
            if w.is_empty() || w.contains([' ', '\t', '"']) {
                format!("\"{}\"", w.replace('"', "\\\""))
            } else {
                w.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The port a JVM started with `-agentlib:jdwp=...,server=y` says it
/// waits on: "Listening for transport dt_socket at address: 5005" (the
/// address may carry a host, `*:5005`, `127.0.0.1:5005`).
pub fn listening_port(line: &str) -> Option<u16> {
    let rest = line
        .trim()
        .strip_prefix("Listening for transport dt_socket at address:")?;
    let address = rest.trim();
    let port = address.rsplit(':').next()?;
    port.parse().ok()
}

/// The port Maven's Surefire has its forked JVM wait on under
/// `-Dmaven.surefire.debug` (its default `address=localhost:5005`), and
/// Failsafe's under `-Dmaven.failsafe.debug`.
pub const SUREFIRE_DEBUG_PORT: u16 = 5005;

/// Maven's user properties that make a forked test JVM wait for a
/// debugger: Surefire's (the `test` phase) and Failsafe's (the
/// `integration-test` phase). Bare or `true`, the fork waits on
/// [`SUREFIRE_DEBUG_PORT`]; any other value is the JVM's own debug options
/// in place of the plugin's.
pub const SUREFIRE_DEBUG: &str = "maven.surefire.debug";
pub const FAILSAFE_DEBUG: &str = "maven.failsafe.debug";

/// The value of [`SUREFIRE_DEBUG`] or [`FAILSAFE_DEBUG`] that makes the
/// fork wait on `port` of this machine: the plugins' own default options
/// with the port changed (no white space in it, so it is one word of any
/// command line).
pub fn forked_debug_options(port: u16) -> String {
    format!("-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=localhost:{port}")
}

/// The port a forked test JVM waits on, from the value a line gives
/// [`SUREFIRE_DEBUG`] or [`FAILSAFE_DEBUG`]: the plugins' default for no
/// value or `true`, else the `address=` of the JDWP options it holds
/// (`localhost:8000`, `*:8000`, `8000`); `None` where it names none (the
/// JVM would then choose a port nobody knows).
pub fn forked_debug_port(value: Option<&str>) -> Option<u16> {
    let value = value.map(str::trim).unwrap_or_default();
    if value.is_empty() || value == "true" {
        return Some(SUREFIRE_DEBUG_PORT);
    }
    let at = value.find("address=")? + "address=".len();
    let address = value[at..]
        .split(|c: char| c == ',' || c.is_whitespace() || c == '"' || c == '\'')
        .next()?;
    address.rsplit(':').next()?.parse().ok().filter(|p| *p != 0)
}

/// A port of this machine's loopback nothing listens on now, for a JVM
/// WEEP has wait there for its debugger: the system's own choice (a bind
/// to port 0, let go at once), asked again where the port is taken after
/// all: on IPv6's loopback, or still held (seen once on a Mac under load).
/// Another program may take it before the JVM does; the JVM then says so
/// and its build fails.
pub fn free_port() -> Option<u16> {
    let choice = || {
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).ok()?;
        listener.local_addr().ok().map(|a| a.port())
    };
    (0..8).filter_map(|_| choice()).find(|p| !port_taken(*p))
}

/// Whether `line` is Surefire's banner, after which it forks the JVM that
/// runs the tests: `[INFO]  T E S T S`. Surefire 3 keeps that JVM's own
/// output off the console, the "Listening" line with it, so a session
/// waits for the port from here ([`port_taken`]).
pub fn surefire_banner(line: &str) -> bool {
    line.trim()
        .strip_prefix("[INFO]")
        .is_some_and(|rest| rest.trim() == "T E S T S")
}

/// Whether something on this machine listens on `port`, found by trying
/// to take it (on IPv4's and IPv6's loopback) and never by a connection:
/// a JVM waiting for its debugger takes the first connection for one, and
/// ends when it is not.
///
/// Windows lets another socket bind the port a JVM's JDWP agent listens
/// on, on every address (seen on Windows 11 with JDK 21: a JVM at `*:`,
/// `localhost:` or a bare port, and `127.0.0.1`, `0.0.0.0`, `::1` and `::`
/// all bound beside it), so there the system's table of TCP listeners is
/// read instead; the bind only where that table cannot be had.
pub fn port_taken(port: u16) -> bool {
    #[cfg(windows)]
    if let Some(listens) = windows_listener(port) {
        return listens;
    }
    use std::io::ErrorKind::AddrInUse;
    use std::net::{Ipv4Addr, Ipv6Addr, TcpListener};
    let in_use = |r: std::io::Result<TcpListener>| matches!(r, Err(e) if e.kind() == AddrInUse);
    in_use(TcpListener::bind((Ipv4Addr::LOCALHOST, port)))
        || in_use(TcpListener::bind((Ipv6Addr::LOCALHOST, port)))
}

/// Whether a TCP socket on this machine listens on `port`, IPv4's or
/// IPv6's, by the system's table (`GetExtendedTcpTable`, the listeners
/// alone); `None` where it cannot be read.
#[cfg(windows)]
fn windows_listener(port: u16) -> Option<bool> {
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER,
    };
    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 23;
    const NO_ERROR: u32 = 0;
    const INSUFFICIENT_BUFFER: u32 = 122;
    // (family, a row's size, its local port's offset): `MIB_TCPROW_OWNER_PID`
    // and `MIB_TCP6ROW_OWNER_PID`, after the table's `dwNumEntries`.
    let mut any = false;
    for (family, row, at) in [(AF_INET, 24usize, 8usize), (AF_INET6, 56, 20)] {
        let mut size = 0u32;
        let mut buffer: Vec<u32> = Vec::new();
        let mut answer = INSUFFICIENT_BUFFER;
        for _ in 0..4 {
            buffer.resize((size as usize).div_ceil(4).max(1), 0);
            size = (buffer.len() * 4) as u32;
            answer = unsafe {
                GetExtendedTcpTable(
                    buffer.as_mut_ptr().cast(),
                    &mut size,
                    0,
                    family,
                    TCP_TABLE_OWNER_PID_LISTENER,
                    0,
                )
            };
            if answer != INSUFFICIENT_BUFFER {
                break;
            }
        }
        if answer != NO_ERROR {
            return None;
        }
        let bytes: Vec<u8> = buffer.iter().flat_map(|w| w.to_ne_bytes()).collect();
        let count = u32::from_ne_bytes(bytes.get(0..4)?.try_into().ok()?) as usize;
        for i in 0..count {
            let start = 4 + i * row + at;
            let word = u32::from_ne_bytes(bytes.get(start..start + 4)?.try_into().ok()?);
            // The port in network order in the low two bytes.
            let local = u16::from_be_bytes([word as u8, (word >> 8) as u8]);
            if local == port {
                any = true;
            }
        }
    }
    Some(any)
}

/// The classes a [`REDEFINE_CLASSES`] answer names as replaced.
pub fn changed_classes(answer: &Value) -> Vec<String> {
    answer
        .get("changedClasses")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|c| c.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_is_a_connection_to_the_address_with_javas_arguments() {
        let l = Launch {
            name: "App".into(),
            main_class: "demo.App".into(),
            project_name: Some("demo".into()),
            module_paths: vec![],
            class_paths: vec!["/w/bin".into(), "/w/lib/a.jar".into()],
            cwd: PathBuf::from("/w"),
            args: vec!["one".into(), "two words".into()],
            vm_args: vec!["-Dx=1".into(), "-ea".into()],
            env: vec![("K".into(), "V".into())],
            java_exec: Some(PathBuf::from("/jdk/bin/java")),
            stop_on_entry: false,
        };
        let Start::Configured(c) = launch(&l, ("127.0.0.1".into(), 4711)) else {
            panic!("configured");
        };
        assert!(!c.attach);
        assert_eq!(c.address, Some(("127.0.0.1".into(), 4711)));
        let a = &c.arguments;
        assert_eq!(a["request"], "launch");
        assert_eq!(a["mainClass"], "demo.App");
        assert_eq!(a["projectName"], "demo");
        assert_eq!(a["classPaths"], json!(["/w/bin", "/w/lib/a.jar"]));
        assert_eq!(a["args"], "one \"two words\"");
        assert_eq!(a["vmArgs"], "-Dx=1 -ea");
        assert_eq!(a["env"], json!({"K": "V"}));
        assert_eq!(a["javaExec"], "/jdk/bin/java");
        assert_eq!(a["console"], "internalConsole");
        // The tree connects to the address: no adapter process.
        let adapter = AdapterCommand {
            name: crate::JAVA_DEBUG.into(),
            program: PathBuf::from("/x.jar"),
            args: vec![],
            server: false,
        };
        let start = Start::Configured(c);
        assert_eq!(
            crate::adapters::first_address(&adapter, &start),
            Some(("127.0.0.1".into(), 4711))
        );
        assert!(!start.is_attach());
    }

    #[test]
    fn an_attach_names_the_jvms_address() {
        let s = attach(
            "Remote",
            "localhost",
            5005,
            None,
            30_000,
            Path::new("/w"),
            ("127.0.0.1".into(), 9),
        );
        assert!(s.is_attach());
        let Start::Configured(c) = s else { panic!() };
        assert_eq!(c.arguments["hostName"], "localhost");
        assert_eq!(c.arguments["port"], 5005);
        assert_eq!(c.arguments["timeout"], 30_000);
        assert!(c.arguments.get("projectName").is_none());
    }

    #[test]
    fn words_are_quoted_as_java_debug_splits_them() {
        let w = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(command_line(&w(&[])), "");
        assert_eq!(command_line(&w(&["a", "b c", ""])), "a \"b c\" \"\"");
        assert_eq!(command_line(&w(&["say \"hi\""])), "\"say \\\"hi\\\"\"");
    }

    #[test]
    fn a_listened_port_is_known_without_a_connection() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        assert!(port_taken(port));
        // Nothing was connected: the listener has no connection waiting.
        listener.set_nonblocking(true).unwrap();
        assert!(listener.accept().is_err());
        drop(listener);
        assert!(!port_taken(port));
        assert!(surefire_banner("[INFO]  T E S T S"));
        assert!(!surefire_banner("[INFO] Running demo.CalcTest"));
    }

    #[test]
    fn a_forked_test_jvms_port_is_read_from_its_switch_or_chosen() {
        // Bare or `true`: the plugins' default.
        assert_eq!(forked_debug_port(None), Some(5005));
        assert_eq!(forked_debug_port(Some("")), Some(5005));
        assert_eq!(forked_debug_port(Some("true")), Some(5005));
        // A row's own options: Surefire's documented form, an address
        // with a host or a star, the older `-Xrunjdwp`, quotes kept by a
        // shell-less line.
        for (value, port) in [
            (
                "-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=localhost:8000",
                8000,
            ),
            (
                "-agentlib:jdwp=transport=dt_socket,address=*:8001,server=y,suspend=y",
                8001,
            ),
            (
                "-Xdebug -Xrunjdwp:transport=dt_socket,server=y,suspend=y,address=8002 -Xnoagent",
                8002,
            ),
            (
                "\"-agentlib:jdwp=transport=dt_socket,server=y,address=127.0.0.1:8003\"",
                8003,
            ),
        ] {
            assert_eq!(forked_debug_port(Some(value)), Some(port), "{value}");
        }
        // No address (the JVM's own choice), or none that is a port.
        assert_eq!(
            forked_debug_port(Some("-agentlib:jdwp=transport=dt_socket,server=y")),
            None
        );
        assert_eq!(
            forked_debug_port(Some("-agentlib:jdwp=address=localhost:0")),
            None
        );
        assert_eq!(forked_debug_port(Some("-agentlib:jdwp=address=x")), None);
        // WEEP's own value is read back as its port, and is one word.
        let ours = forked_debug_options(40123);
        // The words `weep-run`'s test gives the real Surefire.
        assert_eq!(
            ours,
            "-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=localhost:40123"
        );
        assert_eq!(forked_debug_port(Some(&ours)), Some(40123));
        assert!(!ours.contains(char::is_whitespace));
        // A free port is free, and two asked while the first is held differ.
        let port = free_port().unwrap();
        assert!(!port_taken(port));
        let held = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        assert_ne!(free_port(), Some(port));
        drop(held);
    }

    #[test]
    fn the_line_of_a_jvm_waiting_for_a_debugger_gives_its_port() {
        let line = "Listening for transport dt_socket at address: 5005";
        assert_eq!(listening_port(line), Some(5005));
        assert_eq!(
            listening_port("Listening for transport dt_socket at address: *:41234"),
            Some(41234)
        );
        assert_eq!(listening_port("> Task :test"), None);
    }

    /// Windows: a real JVM waiting for its debugger (`suspend=y`) at each
    /// address form the build tools give it (Gradle's `--debug-jvm` `*:`,
    /// Surefire's `localhost:`, a bare port) says the line its port is
    /// read from, and the port is known as taken without a connection,
    /// whichever loopback Windows bound. Skipped without a `java` on `PATH`.
    #[cfg(windows)]
    #[test]
    fn a_real_jvm_waiting_for_its_debugger_is_found() {
        use std::io::BufRead;
        let path = std::env::var_os("PATH");
        let Some(java) = weep_toolchain::find_on("java", path.as_deref()) else {
            eprintln!("skipped: no java on PATH");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        for form in ["*:", "localhost:", ""] {
            let port = {
                let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
                free.local_addr().unwrap().port()
            };
            let mut child = std::process::Command::new(&java)
                .arg(format!(
                    "-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address={form}{port}"
                ))
                .args(["-cp", ".", "WeepNoSuchClass"])
                .current_dir(dir.path())
                .env(
                    "JAVA_TOOL_OPTIONS",
                    format!("-Duser.home={}", dir.path().display()),
                )
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
            let mut line = String::new();
            out.read_line(&mut line).unwrap();
            let said = listening_port(&line);
            let taken = said.is_some_and(port_taken);
            let _ = child.kill();
            let _ = child.wait();
            assert_eq!(said, Some(port), "{form}: {line:?}");
            assert!(taken, "{form}{port} not seen as taken");
        }
    }

    #[test]
    fn the_jar_is_the_users_vs_code_extension_else_weeps_own() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        let own = dir.path().join("own");
        assert_eq!(find_jar_in(Some(&own), Some(&home)), None);
        // WEEP's own, installed on a click.
        let r = &crate::install::JAVA_DEBUG_RELEASE;
        let installed = r.folder(&own).join(r.entry);
        std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
        std::fs::write(&installed, "jar").unwrap();
        assert_eq!(
            find_jar_in(Some(&own), Some(&home)),
            Some(installed.clone())
        );
        // The user's VS Code extensions win, the newest of them.
        let put = |folder: &str, ext: &str, jar: &str| {
            let server = home.join(folder).join(ext).join("server");
            std::fs::create_dir_all(&server).unwrap();
            std::fs::write(server.join(jar), "jar").unwrap();
            server.join(jar)
        };
        put(
            ".vscode/extensions",
            "vscjava.vscode-java-debug-0.58.0",
            "com.microsoft.java.debug.plugin-0.53.1.jar",
        );
        let newest = put(
            ".vscode-oss/extensions",
            "vscjava.vscode-java-debug-0.59.0",
            "com.microsoft.java.debug.plugin-0.53.10.jar",
        );
        put(".vscode/extensions", "redhat.java-1.50.0", "other.jar");
        assert_eq!(find_jar_in(Some(&own), Some(&home)), Some(newest));
    }

    #[test]
    fn a_replace_names_its_classes() {
        let answer = json!({"changedClasses": ["demo.App", "demo.App$1"]});
        assert_eq!(changed_classes(&answer), ["demo.App", "demo.App$1"]);
        assert!(changed_classes(&json!({})).is_empty());
    }

    #[test]
    fn a_build_complete_is_java_debugs_event_and_the_replace_is_said() {
        let body = json!({"changeType": "BUILD_COMPLETE", "message": "Build completed."});
        assert!(is_build_complete("hotcodereplace", &body));
        assert!(!is_build_complete(
            "hotcodereplace",
            &json!({"changeType": "STARTING"})
        ));
        assert!(!is_build_complete("output", &body));
        assert_eq!(
            reloaded_words(&json!({"changedClasses": ["demo.App"]})),
            "Reloaded demo.App.\n"
        );
        assert_eq!(
            reloaded_words(&json!({"changedClasses": []})),
            "No class changed: nothing was reloaded.\n"
        );
    }

    #[test]
    fn the_missing_words_name_both_ways() {
        let words = missing();
        assert!(words.contains("vscjava.vscode-java-debug"));
        assert!(words.contains(crate::install::JAVA_DEBUG_RELEASE.version));
    }
}
