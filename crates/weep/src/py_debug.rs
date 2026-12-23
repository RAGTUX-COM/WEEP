//! What a run.json row is to debugpy (the Python pack, `docs/python.md`,
//! rung 4): Fleet's `python` and `python-tests` rows as debugpy's launch
//! (`weep_dap::python`). The row is read as its run reads it
//! (`RunConfig::command`, `weep-run`'s `python` module: `file` or
//! `module`, `arguments`; a test row's `testFramework`, `targets` and
//! `targetType` turned into the framework's own ids), so what Debug starts
//! is what Run starts, under the debugger: `python <file> args` becomes a
//! launch of the file, `python -m <module> args` one of the module. The
//! interpreter is the workspace's (`weep_toolchain::python`), found by
//! `weep_dap`; Fleet's `python.extraPaths` goes on `PYTHONPATH` as for a
//! run, and `weep.debugger.skipDependenciesInStepping` is debugpy's
//! `justMyCode`.
//!
//! WEEP's own [`ATTACH`] row attaches to a debuggee that listens.
//!
//! Plain functions, tested below; `pack.rs` reaches them by the adapter's
//! name, `workspace/debug.rs` starts what they return.

use crate::js_debug::Context;
use std::path::Path;
use weep_dap::python::{self, Launch, Target};
use weep_dap::Start;
use weep_run::{Command, RunConfig};

/// WEEP's own run.json type for attaching to a debuggee that listens
/// (`python -m debugpy --listen [host:]port ...`, or `debugpy.listen()` in
/// the program): Fleet 1.48 has no Python attach type (its `python` type
/// has `file`, `module` and `arguments` alone). Its fields are
/// VS Code's for the same request: `host` (default `127.0.0.1`), `port`,
/// and `pathMappings`, a list of `{"localRoot", "remoteRoot"}` (a
/// relative `localRoot` taken from the workspace's root, Fleet's
/// variables expanded; `remoteRoot` as the debuggee has it).
pub const ATTACH: &str = "weep.python-attach";

/// The debug session a `python` or `python-tests` row starts, or a
/// [`ATTACH`] row's attach, or why not.
pub fn start(config: &RunConfig, cx: &Context) -> Result<Start, String> {
    if config.kind == ATTACH {
        return attach(config, cx);
    }
    let mut command = config.command(cx.root, cx.env_file)?;
    weep_run::python::add_python_path(&mut command, cx.python_paths);
    launch_of(&config.name, &command, cx.skip_dependencies)
        .map(|l| python::launch(&l))
        .ok_or_else(|| format!("'{}' runs no Python program to debug", config.name))
}

/// An [`ATTACH`] row's attach by `connect`, with its path mappings.
fn attach(config: &RunConfig, cx: &Context) -> Result<Start, String> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(std::path::PathBuf::from);
    let x = |text: &str| weep_run::config::expand_variables(text, cx.root, home.as_deref());
    let host = match config.rest.get("host") {
        None => "127.0.0.1".to_string(),
        Some(v) => v
            .as_str()
            .map(|h| x(h.trim()))
            .filter(|h| !h.is_empty())
            .ok_or_else(|| format!("'{}': host is no name", config.name))?,
    };
    let port = config
        .rest
        .get("port")
        .and_then(|p| match p {
            serde_json::Value::Number(n) => n.as_u64(),
            serde_json::Value::String(s) => x(s).trim().parse().ok(),
            _ => None,
        })
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0)
        .ok_or_else(|| {
            format!(
                "'{}' names no port: give the port the debuggee listens on (\"port\": 5678)",
                config.name
            )
        })?;
    let mut mappings = Vec::new();
    for m in config
        .rest
        .get("pathMappings")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
    {
        let text = |key: &str| m.get(key).and_then(serde_json::Value::as_str).map(&x);
        let (Some(local), Some(remote)) = (text("localRoot"), text("remoteRoot")) else {
            return Err(format!(
                "'{}': each of pathMappings needs localRoot and remoteRoot",
                config.name
            ));
        };
        let local = Path::new(&local);
        let local = if local.is_absolute() {
            local.to_path_buf()
        } else {
            cx.root.join(local)
        };
        // `.` and `./app` as the folder itself: debugpy compares the
        // mapping's text with the file's path.
        let local: std::path::PathBuf = local
            .components()
            .filter(|c| !matches!(c, std::path::Component::CurDir))
            .collect();
        mappings.push(python::PathMapping {
            local_root: local,
            remote_root: remote,
        });
    }
    let (cwd, _) = config.place(cx.root, cx.env_file, None);
    let start = python::attach_connect(&config.name, &host, port, &cwd, cx.skip_dependencies);
    Ok(python::with_path_mappings(start, &mappings))
}

/// debugpy's launch of a resolved `python` command line: `-m <module>` or a
/// file, the rest its arguments; the interpreter left to the workspace's.
/// `None` for a command that names neither.
pub fn launch_of(name: &str, command: &Command, just_my_code: bool) -> Option<Launch> {
    let args = command.args.as_slice();
    let (target, rest) = match args {
        [m, module, rest @ ..] if m == "-m" => (Target::Module(module.clone()), rest),
        [file, rest @ ..] if !file.starts_with('-') => {
            let path = Path::new(file);
            let file = if path.is_absolute() {
                path.to_path_buf()
            } else {
                command.cwd.join(path)
            };
            (Target::File(file), rest)
        }
        _ => return None,
    };
    let mut launch = Launch::new(name, target, &command.cwd);
    launch.args = rest.to_vec();
    launch.env = command.env.clone();
    launch.just_my_code = just_my_code;
    Some(launch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn row(json: &str) -> RunConfig {
        serde_json::from_str(json).unwrap()
    }

    fn context<'a>(root: &'a Path, paths: &'a [PathBuf]) -> Context<'a> {
        Context {
            root,
            env_file: None,
            config_dir: None,
            skip_dependencies: true,
            python_paths: paths,
            cache_dir: None,
        }
    }

    /// A launch's arguments as debugpy is sent them.
    fn arguments(start: Start) -> serde_json::Value {
        match start {
            Start::Configured(c) => c.arguments,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_python_row_is_its_file_or_module_under_debugpy() {
        let root = Path::new("/w");
        let paths = [PathBuf::from("/w/src")];
        let cx = context(root, &paths);
        let file = row(r#"{"type": "python", "name": "app", "file": "app/main.py",
                "arguments": ["-v", "x"], "environment": {"A": "1"}}"#);
        let a = arguments(start(&file, &cx).unwrap());
        assert_eq!(a["request"], "launch");
        // Joined as the platform joins (`/w\app/main.py` on Windows).
        let program = root.join("app/main.py");
        assert_eq!(a["program"], program.to_str().unwrap());
        assert_eq!(a["args"], serde_json::json!(["-v", "x"]));
        assert_eq!(a["cwd"], "/w");
        // `weep.debugger.skipDependenciesInStepping` given as on.
        assert_eq!(a["justMyCode"], true);
        assert_eq!(a["env"]["A"], "1");
        assert!(a["env"]["PYTHONPATH"]
            .as_str()
            .unwrap()
            .starts_with("/w/src"));
        let module =
            row(r#"{"type": "python", "name": "m", "module": "pkg.cli", "workingDir": "sub"}"#);
        let a = arguments(start(&module, &cx).unwrap());
        assert_eq!(a["module"], "pkg.cli");
        assert_eq!(a["cwd"], root.join("sub").to_str().unwrap());
        assert!(a.get("program").is_none());
        let neither = row(r#"{"type": "python", "name": "n"}"#);
        assert!(start(&neither, &cx).is_err());
    }

    #[test]
    fn an_attach_row_connects_with_its_path_mappings() {
        let root = Path::new("/w");
        let cx = context(root, &[]);
        let attach = row(
            r#"{"type": "weep.python-attach", "name": "remote", "port": 5678,
                "pathMappings": [{"localRoot": "app", "remoteRoot": "/srv/app"},
                                 {"localRoot": "$PROJECT_DIR$/lib", "remoteRoot": "/srv/lib"}]}"#,
        );
        let attached = start(&attach, &cx).unwrap();
        assert!(attached.is_attach());
        let a = arguments(attached);
        assert_eq!(a["request"], "attach");
        assert_eq!(
            a["connect"],
            serde_json::json!({"host": "127.0.0.1", "port": 5678})
        );
        assert_eq!(a["justMyCode"], true);
        let maps = a["pathMappings"].as_array().unwrap();
        assert_eq!(maps.len(), 2);
        let local = |i: usize| PathBuf::from(maps[i]["localRoot"].as_str().unwrap());
        assert_eq!(local(0), root.join("app"));
        assert_eq!(maps[0]["remoteRoot"], "/srv/app");
        assert_eq!(local(1), root.join("lib"));
        // A host, a port as text; no mappings: none sent.
        let dot = row(r#"{"type": "weep.python-attach", "name": "d", "port": 1,
                "pathMappings": [{"localRoot": ".", "remoteRoot": "/srv"}]}"#);
        let a = arguments(start(&dot, &cx).unwrap());
        assert_eq!(
            PathBuf::from(a["pathMappings"][0]["localRoot"].as_str().unwrap()),
            root
        );
        let plain =
            row(r#"{"type": "weep.python-attach", "name": "p", "host": "box", "port": "6000"}"#);
        let a = arguments(start(&plain, &cx).unwrap());
        assert_eq!(
            a["connect"],
            serde_json::json!({"host": "box", "port": 6000})
        );
        assert!(a.get("pathMappings").is_none());
        // No port, or a mapping without its other half: said.
        let none = row(r#"{"type": "weep.python-attach", "name": "n"}"#);
        assert!(start(&none, &cx).unwrap_err().contains("port"));
        let half = row(r#"{"type": "weep.python-attach", "name": "h", "port": 1,
                "pathMappings": [{"localRoot": "app"}]}"#);
        assert!(start(&half, &cx).unwrap_err().contains("remoteRoot"));
        // It needs no debugpy here: the debuggee's adapter is spoken to.
        let link = weep_dap::link_only_adapter(weep_dap::DEBUGPY, &start(&attach, &cx).unwrap());
        assert!(link.is_some_and(|a| a.program.as_os_str().is_empty()));
    }

    #[test]
    fn a_test_row_is_its_frameworks_module_with_its_targets() {
        let root = Path::new("/w");
        let cx = context(root, &[]);
        let pytest = row(
            r#"{"type": "python-tests", "name": "t", "testFramework": "pytest",
                "targetType": "path", "targets": ["tests/test_a.py::test_b"]}"#,
        );
        let a = arguments(start(&pytest, &cx).unwrap());
        assert_eq!(a["module"], "pytest");
        assert!(a["args"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("tests/test_a.py::test_b")));
        let unittest = row(
            r#"{"type": "python-tests", "name": "u", "testFramework": "unittest",
                "targetType": "module", "targets": ["tests.test_a.Case.test_b"]}"#,
        );
        let a = arguments(start(&unittest, &cx).unwrap());
        assert_eq!(a["module"], "unittest");
        assert!(a["args"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("tests.test_a.Case.test_b")));
    }
}
