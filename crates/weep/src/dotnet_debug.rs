//! What a run.json row is to netcoredbg (the C# and F# pack's rung 4,
//! `docs/csharp.md`, "Rung 4: debug"): the row read as its run reads it
//! (`RunConfig::command`: Fleet's `dotnet`, `dotnet-launch-settings` and
//! `dotnet-test-experimental` rows, WEEP's `weep.dotnet-file`), then
//! `weep_run::dotnet::debug` says what its session starts with:
//!
//! - a program: its project built first (`dotnet build --no-restore`, the
//!   run tab showing the build as a run's), then the assembly the build
//!   named launched under netcoredbg with the run's arguments, folder and
//!   variables and a launch profile's ([`crate::debugger::Then::Exited`]);
//! - tests: `dotnet test` with `VSTEST_HOST_DEBUG=1`, its lines in the run
//!   tab, and netcoredbg attached to the test host once it prints its
//!   process id ([`crate::debugger::Then::Line`]); the run goes on to its
//!   results beside the session.
//!
//! `weep.debugger.skipDependenciesInStepping` is netcoredbg's `justMyCode`,
//! as it is debugpy's. Plain functions, tested below; `pack.rs` reaches
//! them by the adapter's name, `workspace/debug.rs` starts what they give.

use crate::debugger::{DebugPlan, Prelude, Then};
use crate::js_debug::Context;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_dap::dotnet::{self as netcoredbg, Launch};
use weep_run::dotnet::debug::{self, Debug};
use weep_run::RunConfig;

/// The file a debug build writes the target's path into: one per build, in
/// WEEP's cache (`dotnet-debug/`), else the system's temporary folder.
fn result_file(cache: Option<&Path>) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = cache
        .map(Path::to_path_buf)
        .unwrap_or_else(|| std::env::temp_dir().join("weep"))
        .join("dotnet-debug");
    dir.join(format!("build-{}-{n}.json", std::process::id()))
}

/// The debug session a .NET row starts, or why not.
pub fn start(config: &RunConfig, cx: &Context) -> Result<DebugPlan, String> {
    let command = config.command(cx.root, cx.env_file)?;
    let result = result_file(cx.cache_dir);
    let just_my_code = cx.skip_dependencies;
    let name = config.name.clone();
    match debug::debug_of(&command, &result)? {
        Debug::Build(build) => {
            if let Some(dir) = build.result.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            }
            let args = build.command.args.clone();
            let command = build.command.clone();
            let then = Then::Exited(Arc::new(move || {
                let json = std::fs::read_to_string(&build.result)
                    .map_err(|e| format!("the build's answer {}: {e}", build.result.display()))?;
                let _ = std::fs::remove_file(&build.result);
                let assembly = debug::built_assembly(&json)?;
                let mut launch = Launch::new(&name, &assembly, &build.cwd);
                launch.args = build.args.clone();
                launch.env = build.env.clone();
                launch.just_my_code = just_my_code;
                Ok(netcoredbg::launch(&launch))
            }));
            Ok(DebugPlan::Prelude(Prelude {
                command,
                then,
                words: Some(Arc::new(move |line| {
                    weep_run::dotnet::restore_words(line, &args)
                })),
                again: None,
            }))
        }
        Debug::Tests(tests) => {
            let cwd = tests.cwd.clone();
            let args = tests.args.clone();
            Ok(DebugPlan::Prelude(Prelude {
                command: tests,
                then: Then::Line(Arc::new(move |line| {
                    netcoredbg::host_pid(line)
                        .map(|pid| netcoredbg::attach_pid(&name, pid, &cwd, just_my_code))
                })),
                words: Some(Arc::new(move |line| {
                    weep_run::dotnet::restore_words(line, &args)
                        .or_else(|| weep_run::dotnet::testing_platform_words(line))
                })),
                again: None,
            }))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_dap::Start;

    fn row(json: &str) -> RunConfig {
        serde_json::from_str(json).unwrap()
    }

    fn context<'a>(root: &'a Path, cache: &'a Path) -> Context<'a> {
        Context {
            root,
            env_file: None,
            config_dir: None,
            skip_dependencies: true,
            python_paths: &[],
            cache_dir: Some(cache),
        }
    }

    fn prelude(plan: DebugPlan) -> Prelude {
        match plan {
            DebugPlan::Prelude(p) => p,
            DebugPlan::Start(s) => panic!("{s:?}"),
            DebugPlan::Server(_) => panic!("a server's plan"),
        }
    }

    #[test]
    fn a_project_row_is_built_then_its_assembly_launched() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("App")).unwrap();
        std::fs::write(root.join("App/App.csproj"), "<Project />").unwrap();
        let cache = root.join("cache");
        let config = row(
            r#"{"type": "dotnet", "name": "App", "projectPath": "App/App.csproj",
                "args": ["one"], "environment": {"WHO": "row"}}"#,
        );
        let p = prelude(start(&config, &context(root, &cache)).unwrap());
        assert_eq!(p.command.args[0], "build");
        assert!(p.command.args.contains(&"--no-restore".to_string()));
        let out = p
            .command
            .args
            .iter()
            .find_map(|a| a.strip_prefix("-getResultOutputFile:"))
            .map(PathBuf::from)
            .unwrap();
        assert!(out.starts_with(cache.join("dotnet-debug")));
        let Then::Exited(make) = &p.then else {
            panic!()
        };
        // No answer yet: said.
        assert!(make().is_err());
        // The build's answer names the assembly, which is launched.
        let dll = root.join("App/bin/App.dll");
        std::fs::create_dir_all(dll.parent().unwrap()).unwrap();
        std::fs::write(&dll, "").unwrap();
        std::fs::write(
            &out,
            serde_json::json!({"Properties": {"TargetPath": dll}}).to_string(),
        )
        .unwrap();
        let Start::Configured(c) = make().unwrap() else {
            panic!()
        };
        assert!(!c.attach);
        let a = c.arguments;
        assert_eq!(a["args"][0], dll.to_str().unwrap());
        assert_eq!(a["args"][1], "one");
        assert_eq!(a["env"]["WHO"], "row");
        assert_eq!(a["justMyCode"], true);
        assert_eq!(c.cwd, root.join("App"));
        // The answer is read once.
        assert!(!out.exists());
        // A line of the build's says what a failure means.
        let words = p.words.as_ref().unwrap();
        let line = format!(
            "/sdk/Microsoft.PackageDependencyResolution.targets(266,5): error NETSDK1004: Assets file '{}/App/obj/project.assets.json' not found. Run a NuGet package restore to generate this file. [{}/App/App.csproj]",
            root.display(),
            root.display()
        );
        assert!(words(&line).unwrap().contains("dotnet restore"));
    }

    #[test]
    fn a_test_row_attaches_to_the_host_its_run_names() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("T.csproj"), "<Project />").unwrap();
        let config = row(
            r#"{"type": "dotnet-test-experimental", "name": "Adds", "path": "T.csproj",
                "testId": "Demo.X.MathTests.Adds"}"#,
        );
        let p = prelude(start(&config, &context(root, root)).unwrap());
        assert_eq!(p.command.args[0], "test");
        assert!(p
            .command
            .env
            .contains(&("VSTEST_HOST_DEBUG".into(), "1".into())));
        let Then::Line(of) = &p.then else { panic!() };
        assert!(of("Host debugging is enabled.").is_none());
        let Some(Start::Configured(c)) = of("Process Id: 4242, Name: dotnet") else {
            panic!()
        };
        assert!(c.attach);
        assert_eq!(c.arguments["processId"], 4242);
    }

    #[test]
    fn a_script_and_a_watch_are_refused_in_words() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("a.fsx"), "printfn \"hi\"").unwrap();
        std::fs::write(root.join("A.csproj"), "<Project />").unwrap();
        let fsi = row(r#"{"type": "weep.dotnet-fsi", "name": "s", "file": "a.fsx"}"#);
        let Err(e) = start(&fsi, &context(root, root)) else {
            panic!()
        };
        assert!(e.contains("F# Interactive"), "{e}");
        let watch = row(r#"{"type": "weep.dotnet-watch", "name": "w", "projectPath": "A.csproj"}"#);
        let Err(e) = start(&watch, &context(root, root)) else {
            panic!()
        };
        assert!(e.contains("Hot Reload"), "{e}");
    }
}
