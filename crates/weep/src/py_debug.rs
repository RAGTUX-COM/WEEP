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
//! Plain functions, tested below; `pack.rs` reaches them by the adapter's
//! name, `workspace/debug.rs` starts what they return.

use crate::js_debug::Context;
use std::path::Path;
use weep_dap::python::{self, Launch, Target};
use weep_dap::Start;
use weep_run::{Command, RunConfig};

/// The debug session a `python` or `python-tests` row starts, or why not.
pub fn start(config: &RunConfig, cx: &Context) -> Result<Start, String> {
    let mut command = config.command(cx.root, cx.env_file)?;
    weep_run::python::add_python_path(&mut command, cx.python_paths);
    launch_of(&config.name, &command, cx.skip_dependencies)
        .map(|l| python::launch(&l))
        .ok_or_else(|| format!("'{}' runs no Python program to debug", config.name))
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
