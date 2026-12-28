//! What a run.json row is to Delve (the Go pack, `docs/go.md`, rung 4):
//! Fleet's `go` and `go-test` rows as Delve's launch of the package (or its
//! tests) the row builds, and WEEP's own `weep.go-attach` (Fleet's `go`
//! type has no attach form) as an attach to a headless Delve at `host` and
//! `port`, with Delve's `substitutePath`, or to a local process by its
//! `processId` (`weep_dap::go`).
//!
//! A `go` row is `go run <buildParams> <runParams>` (Fleet's fields:
//! "Build flags and a file, a directory, or a list of packages to build",
//! "Application command line parameters"): its flags go to Delve's
//! `buildFlags`, its one package to `program`, its `runParams` to `args`.
//! A `go-test` row (`buildParams`, `testRunPattern`, `testRunParams`) is
//! Delve's `test` mode with `-test.run <testRunPattern>`, its parameters
//! in the test binary's own spelling (`-v` is `-test.v`). Delve builds one
//! package: a row naming several (`./...`) is refused in words. `goExecPath`
//! goes first on the `PATH` Delve builds with. The row's `workingDir`,
//! `environment` and `environmentFile` as for its run.
//!
//! Plain functions, tested below; `pack.rs` reaches them by the adapter's
//! name, `workspace/debug.rs` starts what they return.

use crate::js_debug::Context;
use std::path::{Path, PathBuf};
use weep_dap::go::{self, Launch, Mode, Substitute};
use weep_dap::Start;
use weep_run::RunConfig;

/// WEEP's own run.json type: an attach to a headless Delve or a local Go
/// process.
pub const ATTACH: &str = "weep.go-attach";

/// The debug session a `go`, `go-test` or [`ATTACH`] row starts, or why not.
pub fn start(config: &RunConfig, cx: &Context) -> Result<Start, String> {
    let home = user_home();
    let x = |text: &str| weep_run::config::expand_variables(text, cx.root, home.as_deref());
    if config.kind == ATTACH {
        return attach(config, cx, &x);
    }
    let (cwd, mut env) = config.place(cx.root, cx.env_file, None);
    // The Go SDK chosen for the workspace (its `bin` first on `PATH`, its
    // `GOROOT`): Delve builds with the `go` its `env` names, as a run's
    // `go` is resolved (`weep_toolchain::resolve`). The row's own
    // variables win, `goExecPath` after them.
    env = under_toolchain(&cwd, env);
    let words = |key: &str| -> Vec<String> {
        match config.rest.get(key) {
            Some(serde_json::Value::String(text)) => weep_run::node::split_words(&x(text)),
            Some(serde_json::Value::Array(items)) => {
                items.iter().filter_map(|v| v.as_str()).map(&x).collect()
            }
            _ => Vec::new(),
        }
    };
    // `buildParams` read as the run reads it (`weep_run::go::split_build`);
    // a `-o` and its file are dropped: Delve names the program.
    let build = weep_run::go::split_build(&words("buildParams"));
    let flags = build.flag_words(&["o"]);
    let targets = build.targets;
    let test = config.kind == "go-test";
    let package = match targets.as_slice() {
        [] => cwd.clone(),
        [one] if one.contains("...") => {
            return Err(format!(
                "'{}': Delve debugs one package, and '{one}' names many",
                config.name
            ))
        }
        [one] => {
            let path = Path::new(one);
            if path.is_absolute() {
                path.to_path_buf()
            } else {
                // `./cmd/app` as `<cwd>/cmd/app`.
                path.components()
                    .filter(|c| !matches!(c, std::path::Component::CurDir))
                    .fold(cwd.clone(), |dir, c| dir.join(c))
            }
        }
        many => {
            return Err(format!(
                "'{}': Delve debugs one package, and the row names {}: {}",
                config.name,
                many.len(),
                many.join(" ")
            ))
        }
    };
    if let Some(go) = config
        .rest
        .get("goExecPath")
        .and_then(|v| v.as_str())
        .map(x)
        .filter(|p| !p.is_empty())
    {
        put_first_on_path(&mut env, Path::new(&go), &cwd);
    }
    let mode = if test {
        let run = config
            .rest
            .get("testRunPattern")
            .and_then(|v| v.as_str())
            .map(x)
            .filter(|p| !p.is_empty());
        Mode::Test { package, run }
    } else {
        Mode::Debug(package)
    };
    let mut launch = Launch::new(&config.name, mode, &cwd);
    launch.build_flags = flags;
    launch.args = if test {
        weep_run::go::test_binary_args(&words("testRunParams"))
    } else {
        words("runParams")
    };
    launch.env = env;
    Ok(go::launch(&launch))
}

/// `env` laid over the variables the Go SDK chosen for `cwd` sets.
fn under_toolchain(cwd: &Path, env: Vec<(String, String)>) -> Vec<(String, String)> {
    let resolved = weep_toolchain::resolve(Path::new(weep_run::go::PROGRAM), &[] as &[&str], cwd);
    let mut out: Vec<(String, String)> = resolved
        .env
        .iter()
        .filter_map(|(k, v)| Some((k.to_str()?.to_string(), v.to_str()?.to_string())))
        .collect();
    for (k, v) in env {
        out.retain(|(own, _)| *own != k);
        out.push((k, v));
    }
    out
}

/// `goExecPath`'s folder first on the `PATH` of `env` (the row's, else
/// WEEP's own), so the `go` Delve runs is that one.
fn put_first_on_path(env: &mut Vec<(String, String)>, go: &Path, cwd: &Path) {
    let go = if go.is_absolute() {
        go.to_path_buf()
    } else {
        cwd.join(go)
    };
    let Some(folder) = go.parent() else { return };
    let path = env
        .iter()
        .find(|(k, _)| k == "PATH")
        .map(|(_, v)| std::ffi::OsString::from(v))
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    let joined = std::env::join_paths(
        std::iter::once(folder.to_path_buf()).chain(std::env::split_paths(&path)),
    )
    .ok()
    .and_then(|p| p.into_string().ok());
    if let Some(joined) = joined {
        env.retain(|(k, _)| k != "PATH");
        env.push(("PATH".into(), joined));
    }
}

/// An [`ATTACH`] row: `host` (default 127.0.0.1) and `port` of a headless
/// Delve, with `substitutePath`, a list of `{"from", "to"}` (`from` the path
/// here, a relative one from the workspace's root; `to` where the program
/// was built); or a local process by `processId`.
fn attach(config: &RunConfig, cx: &Context, x: &dyn Fn(&str) -> String) -> Result<Start, String> {
    let number = |key: &str| -> Result<Option<u64>, String> {
        match config.rest.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_u64()
                .or_else(|| v.as_str().and_then(|s| x(s).trim().parse().ok()))
                .map(Some)
                .ok_or_else(|| format!("'{}': {key} is no number", config.name)),
        }
    };
    let port = number("port")?;
    let pid = number("processId")?;
    let Some(port) = port else {
        return match pid {
            Some(pid) => {
                let pid = u32::try_from(pid)
                    .map_err(|_| format!("'{}': no such process", config.name))?;
                Ok(go::attach_local(&config.name, pid, cx.root))
            }
            None => Err(format!(
                "'{}' names no port of a headless Delve and no processId",
                config.name
            )),
        };
    };
    let port =
        u16::try_from(port).map_err(|_| format!("'{}': port {port} is no port", config.name))?;
    let host = match config.rest.get("host") {
        None => "127.0.0.1".to_string(),
        Some(v) => v
            .as_str()
            .map(|h| x(h.trim()))
            .filter(|h| !h.is_empty())
            .ok_or_else(|| format!("'{}': host is no name", config.name))?,
    };
    let mut maps = Vec::new();
    if let Some(list) = config.rest.get("substitutePath") {
        let items = list
            .as_array()
            .ok_or_else(|| format!("'{}': substitutePath is no list", config.name))?;
        for item in items {
            let field = |key: &str| {
                item.get(key)
                    .and_then(|v| v.as_str())
                    .map(x)
                    .ok_or_else(|| {
                        format!("'{}': a substitutePath entry has no {key}", config.name)
                    })
            };
            let from = field("from")?;
            let from = if Path::new(&from).is_absolute() {
                from
            } else {
                cx.root.join(&from).display().to_string()
            };
            maps.push(Substitute {
                from: from.trim_end_matches(['/', '\\']).to_string(),
                to: field("to")?,
            });
        }
    }
    Ok(go::attach_remote(&config.name, &host, port, &maps, cx.root))
}

fn user_home() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(text: &str) -> RunConfig {
        serde_json::from_str(text).unwrap()
    }

    fn context(root: &Path) -> Context<'_> {
        Context {
            cache_dir: None,
            root,
            env_file: None,
            config_dir: None,
            skip_dependencies: true,
            python_paths: &[],
        }
    }

    fn arguments(start: Start) -> serde_json::Value {
        match start {
            Start::Configured(c) => c.arguments,
            other => panic!("{other:?}"),
        }
    }

    fn words(text: &str) -> Vec<String> {
        text.split(' ').map(str::to_string).collect()
    }

    #[test]
    fn a_go_row_is_its_package_under_delve() {
        let root = Path::new("/w");
        let cx = context(root);
        let app = row(r#"{"type": "go", "name": "app",
            "buildParams": "-tags 'a b' -race ./cmd/app",
            "runParams": "--port 8080 'two words'", "environment": {"A": "1"}}"#);
        let a = arguments(start(&app, &cx).unwrap());
        assert_eq!(a["request"], "launch");
        assert_eq!(a["mode"], "debug");
        assert_eq!(a["program"], json!(root.join("cmd").join("app")));
        assert_eq!(a["buildFlags"], json!(["-tags", "a b", "-race"]));
        assert_eq!(a["args"], json!(["--port", "8080", "two words"]));
        assert_eq!(a["cwd"], "/w");
        assert_eq!(a["env"]["A"], "1");
        assert_eq!(a["env"]["GOTOOLCHAIN"], "local");
        // No buildParams: the working folder's package.
        let plain = row(r#"{"type": "go", "name": "p", "workingDir": "sub"}"#);
        let a = arguments(start(&plain, &cx).unwrap());
        assert_eq!(a["program"], json!(root.join("sub")));
        // Several packages, or a pattern: Delve takes one.
        let many = row(r#"{"type": "go", "name": "m", "buildParams": "./a ./b"}"#);
        assert!(start(&many, &cx).unwrap_err().contains("names 2: ./a ./b"));
        let all = row(r#"{"type": "go", "name": "m", "buildParams": "./..."}"#);
        assert!(start(&all, &cx).unwrap_err().contains("names many"));
    }

    #[test]
    fn go_exec_path_is_first_on_delves_path() {
        let root = Path::new("/w");
        let cx = context(root);
        let r = row(
            r#"{"type": "go", "name": "g", "goExecPath": "/opt/go1.25/bin/go",
            "environment": {"PATH": "/usr/bin"}}"#,
        );
        let a = arguments(start(&r, &cx).unwrap());
        let path = a["env"]["PATH"].as_str().unwrap();
        let first = std::env::split_paths(path).next().unwrap();
        assert_eq!(first, Path::new("/opt/go1.25/bin"));
        assert!(std::env::split_paths(path).any(|p| p == Path::new("/usr/bin")));
    }

    #[test]
    fn a_go_test_row_is_delves_test_mode_with_its_pattern() {
        let root = Path::new("/w");
        let cx = context(root);
        let t = row(r#"{"type": "go-test", "name": "t", "buildParams": "./pkg",
            "testRunPattern": "^TestA$", "testRunParams": "-v -count=1 -mine x"}"#);
        let a = arguments(start(&t, &cx).unwrap());
        assert_eq!(a["mode"], "test");
        assert_eq!(a["program"], json!(root.join("pkg")));
        assert_eq!(
            a["args"],
            json!([
                "-test.run",
                "^TestA$",
                "-test.v",
                "-test.count=1",
                "-mine",
                "x"
            ])
        );
        let all = row(r#"{"type": "go-test", "name": "all", "buildParams": "./..."}"#);
        assert!(start(&all, &cx).is_err());
    }

    #[test]
    fn build_params_are_flags_then_one_package() {
        use weep_run::go::{split_build, test_binary_args};
        let build = split_build(&words("-ldflags -s -o out -trimpath=true pkg"));
        assert_eq!(
            build.flag_words(&["o"]),
            words("-ldflags -s -trimpath=true")
        );
        assert_eq!(build.targets, words("pkg"));
        let build = split_build(&words("--tags=x -- -odd.go"));
        assert_eq!(build.flag_words(&["o"]), words("--tags=x"));
        assert_eq!(build.targets, words("-odd.go"));
        // A build flag's separate value is no package (`-tags x`).
        let build = split_build(&words("-tags x -race ./cmd/app"));
        assert_eq!(build.flag_words(&["o"]), words("-tags x -race"));
        assert_eq!(build.targets, words("./cmd/app"));
        assert_eq!(
            test_binary_args(&words("-run=X -bench . other")),
            words("-test.run=X -test.bench . other")
        );
    }

    #[test]
    fn an_attach_row_reaches_a_headless_delve_or_a_process() {
        let root = Path::new("/w");
        let cx = context(root);
        let remote = row(r#"{"type": "weep.go-attach", "name": "r", "port": 2345,
            "substitutePath": [{"from": "$PROJECT_DIR$/", "to": "/build/src"},
                               {"from": "vendor", "to": "/build/vendor"}]}"#);
        let started = start(&remote, &cx).unwrap();
        assert!(started.is_attach());
        let a = arguments(started);
        assert_eq!(a["mode"], "remote");
        assert_eq!(a["host"], "127.0.0.1");
        assert_eq!(a["port"], 2345);
        assert_eq!(
            a["substitutePath"][0],
            json!({"from": "/w", "to": "/build/src"})
        );
        assert_eq!(
            a["substitutePath"][1]["from"],
            json!(root.join("vendor").display().to_string())
        );
        let local = row(r#"{"type": "weep.go-attach", "name": "l", "processId": "4242"}"#);
        let a = arguments(start(&local, &cx).unwrap());
        assert_eq!(
            (a["mode"].as_str(), a["processId"].as_u64()),
            (Some("local"), Some(4242))
        );
        // A headless Delve is spoken to over its own link: no `dlv` is
        // looked for here (`pack::link_only_adapter`, which the debug
        // start, its refusal and the install offer all ask first); an
        // attach to a process starts WEEP's own Delve.
        let link = |config: &RunConfig| {
            crate::pack::link_only_adapter(&config.kind, &start(config, &cx).unwrap())
        };
        assert!(link(&remote).is_some_and(|a| a.program.as_os_str().is_empty()));
        assert!(link(&local).is_none());
        let none = row(r#"{"type": "weep.go-attach", "name": "n"}"#);
        assert!(start(&none, &cx).unwrap_err().contains("no port"));
        let bad = row(r#"{"type": "weep.go-attach", "name": "b", "port": 99999}"#);
        assert!(start(&bad, &cx).is_err());
        let half = row(r#"{"type": "weep.go-attach", "name": "h", "port": 1,
            "substitutePath": [{"from": "a"}]}"#);
        assert!(start(&half, &cx).unwrap_err().contains("no to"));
    }
}
