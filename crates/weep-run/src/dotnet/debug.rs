//! What a debug session of a .NET row starts with (the C# and F# pack's
//! rung 4, `docs/csharp.md`, "Rung 4: debug"), read off the command line
//! the row runs (`RunConfig::command`, [`super::row_line`]), so Debug
//! starts what Run starts, under netcoredbg:
//!
//! - `dotnet run --project <p> ...` (Fleet's `dotnet` and
//!   `dotnet-launch-settings` rows, an entry point's icon, a profile's
//!   icon) and `dotnet run --file <f> ...` (WEEP's file-based program):
//!   [`Debug::Build`], the project built as `dotnet run` builds it
//!   (`dotnet build --no-restore`, the same framework), its output in the
//!   session's run tab, then the assembly the build names launched with
//!   the run's arguments, folder and variables. `dotnet build` is asked for
//!   the target's path in a file of WEEP's (`-getProperty:TargetPath
//!   -getResultOutputFile:<file>`, MSBuild 17.10's, checked with SDK
//!   10.0.404; with `-t:Build` the build runs and logs as ever). A launch
//!   profile is applied as `dotnet run` applies it (seen): its
//!   `commandLineArgs` (the row's after `--` replace them), its
//!   `environmentVariables`, `applicationUrl` as `ASPNETCORE_URLS` and
//!   the profile's name as `DOTNET_LAUNCH_PROFILE`; a relative
//!   `workingDirectory` was not applied by `dotnet run` (seen), and is not
//!   here.
//! - `dotnet test ...` (Fleet's `dotnet-test-experimental` rows, a test's
//!   icon, the Tests tool's Debug): [`Debug::Tests`], the same line with
//!   `VSTEST_HOST_DEBUG=1`, whose test host prints its process id and waits
//!   for the debugger (decision 4; `weep_dap::dotnet::host_pid`).
//! - `dotnet watch` and `dotnet fsi` are refused in words: Hot Reload is
//!   `dotnet watch`'s and not the debugger's (D.3), and an F# script runs
//!   inside F# Interactive, which netcoredbg does not debug.

use super::{LAUNCH_SETTINGS_FILE, PROGRAM};
use crate::config::Command;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The build a debugged program starts with, and how it is launched.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugBuild {
    /// `dotnet build <project or file> --no-restore -t:Build
    /// -getProperty:TargetPath -getResultOutputFile:<result>` with the
    /// run's framework, in the run's folder and environment.
    pub command: Command,
    /// Where the build writes the target's path ([`built_assembly`]).
    pub result: PathBuf,
    /// The program's arguments.
    pub args: Vec<String>,
    /// Where it runs: the run's folder.
    pub cwd: PathBuf,
    /// Its environment: the run's, with a launch profile's over it.
    pub env: Vec<(String, String)>,
}

/// What a .NET row's debug session starts with.
#[derive(Clone, Debug, PartialEq)]
pub enum Debug {
    /// Build, then launch the assembly.
    Build(DebugBuild),
    /// `dotnet test` with its host waiting for the debugger, attached to
    /// once it names its process.
    Tests(Command),
}

/// The value after a flag among `args`.
fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let i = args.iter().position(|a| a == flag)?;
    args.get(i + 1).map(String::as_str)
}

/// The words after `--`.
fn rest(args: &[String]) -> Vec<String> {
    match args.iter().position(|a| a == "--") {
        Some(i) => args[i + 1..].to_vec(),
        None => Vec::new(),
    }
}

/// The debug session of a resolved .NET command line (`command`, a row's
/// `dotnet ...`); `result` is the file a build is to write the target's
/// path into (a file of WEEP's cache). The error says why it is not
/// debugged.
pub fn debug_of(command: &Command, result: &Path) -> Result<Debug, String> {
    let program = Path::new(&command.program)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if program != PROGRAM {
        return Err(format!("'{}' is not a dotnet command", command.display));
    }
    let args = &command.args;
    match args.first().map(String::as_str) {
        Some("run") => build_of(command, result),
        Some("test") => tests_of(command),
        // estimate: the words.
        Some("watch") => Err(
            "dotnet watch rows are not debugged: Hot Reload is dotnet watch's, not the \
             debugger's. Debug the project's dotnet row instead"
                .to_string(),
        ),
        Some("fsi") => Err(
            "F# scripts run inside F# Interactive, which netcoredbg does not debug: run the \
             script, or debug a project"
                .to_string(),
        ),
        _ => Err(format!("'{}' cannot be debugged", command.display)),
    }
}

fn build_of(command: &Command, result: &Path) -> Result<Debug, String> {
    let args = &command.args;
    let (target, file) = match (after(args, "--project"), after(args, "--file")) {
        (Some(project), _) => (PathBuf::from(project), false),
        (None, Some(file)) => (PathBuf::from(file), true),
        _ => return Err(format!("'{}' names no project to debug", command.display)),
    };
    let mut build: Vec<String> = vec![
        "build".into(),
        target.display().to_string(),
        "--no-restore".into(),
        "-t:Build".into(),
        "-getProperty:TargetPath".into(),
        format!("-getResultOutputFile:{}", result.display()),
    ];
    if let Some(tfm) = after(args, "--framework") {
        build.extend(["--framework".into(), tfm.to_string()]);
    }
    let mut env = command.env.clone();
    let mut program_args = rest(args);
    if let (false, Some(name)) = (file, after(args, "--launch-profile")) {
        let dir = if target.is_dir() {
            target.clone()
        } else {
            target.parent().map(Path::to_path_buf).unwrap_or_default()
        };
        let path = dir.join("Properties").join(LAUNCH_SETTINGS_FILE);
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let applied = apply_profile(&text, name, &mut env)
            .ok_or_else(|| format!("{} has no profile '{name}'", path.display()))?;
        // Arguments after `--` replace the profile's, as `dotnet run`'s do.
        if program_args.is_empty() {
            program_args = applied;
        }
    }
    let display = std::iter::once(PROGRAM.to_string())
        .chain(build.iter().cloned())
        .collect::<Vec<_>>()
        .join(" ");
    Ok(Debug::Build(DebugBuild {
        command: Command {
            program: command.program.clone(),
            args: build,
            cwd: command.cwd.clone(),
            env: command.env.clone(),
            display,
        },
        result: result.to_path_buf(),
        args: program_args,
        cwd: command.cwd.clone(),
        env,
    }))
}

/// A launch profile's variables laid over `env` as `dotnet run` lays them
/// (seen, SDK 10.0.404): `environmentVariables`, `applicationUrl` as
/// `ASPNETCORE_URLS` unless the profile sets that itself, the name as
/// `DOTNET_LAUNCH_PROFILE`; its `commandLineArgs` as words. `None`: no
/// such profile.
pub fn apply_profile(
    text: &str,
    name: &str,
    env: &mut Vec<(String, String)>,
) -> Option<Vec<String>> {
    let value: Value = serde_json::from_str(text).ok()?;
    let profile = value.get("profiles")?.get(name)?;
    let mut set = |k: &str, v: &str| {
        env.retain(|(ok, _)| ok != k);
        env.push((k.to_string(), v.to_string()));
    };
    set("DOTNET_LAUNCH_PROFILE", name);
    let vars = profile
        .get("environmentVariables")
        .and_then(Value::as_object);
    if let Some(url) = profile.get("applicationUrl").and_then(Value::as_str) {
        if !vars.is_some_and(|v| v.contains_key("ASPNETCORE_URLS")) {
            set("ASPNETCORE_URLS", url);
        }
    }
    for (k, v) in vars.into_iter().flatten() {
        if let Some(v) = v.as_str() {
            set(k, v);
        }
    }
    Some(
        profile
            .get("commandLineArgs")
            .and_then(Value::as_str)
            .map(crate::node::split_words)
            .unwrap_or_default(),
    )
}

fn tests_of(command: &Command) -> Result<Debug, String> {
    // The SDK's other `dotnet test` (Microsoft.Testing.Platform, opted
    // into by global.json) takes its path after `--project` or
    // `--solution`, and has no VSTest host to wait (rung 3).
    if command
        .args
        .iter()
        .any(|a| a == "--project" || a == "--solution")
    {
        return Err(
            "this folder's tests run on Microsoft.Testing.Platform, whose tests WEEP does not \
             debug yet"
                .to_string(),
        );
    }
    let mut tests = command.clone();
    tests.env.retain(|(k, _)| k != HOST_DEBUG);
    tests.env.push((HOST_DEBUG.to_string(), "1".to_string()));
    Ok(Debug::Tests(tests))
}

/// VSTest's variable for a test host that waits for its debugger: it
/// prints its process id and goes on once one attached (as
/// `weep_dap::dotnet::HOST_DEBUG`; weep-run does not depend on weep-dap).
pub const HOST_DEBUG: &str = "VSTEST_HOST_DEBUG";

/// The target's path a debug build wrote (`-getResultOutputFile`), which
/// must be there. MSBuild writes one asked property's value bare (seen,
/// SDK 10.0.404), several as JSON (`{"Properties": {"TargetPath": ...}}`):
/// both are read.
pub fn built_assembly(answer: &str) -> Result<PathBuf, String> {
    let answer = answer.trim();
    let path = if answer.starts_with('{') {
        let value: Value = serde_json::from_str(answer)
            .map_err(|e| format!("the build's answer is not read: {e}"))?;
        value
            .get("Properties")
            .and_then(|p| p.get("TargetPath"))
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
            .ok_or("the build named no assembly (TargetPath)")?
            .to_string()
    } else if answer.is_empty() {
        return Err("the build named no assembly (TargetPath)".to_string());
    } else {
        answer.to_string()
    };
    let path = PathBuf::from(path);
    if !path.is_file() {
        return Err(format!(
            "the build's assembly {} is not there",
            path.display()
        ));
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(args: &[&str], cwd: &Path) -> Command {
        Command {
            program: "dotnet".into(),
            args: args.iter().map(|a| a.to_string()).collect(),
            cwd: cwd.to_path_buf(),
            env: vec![
                ("DOTNET_NOLOGO".into(), "1".into()),
                ("WHO".into(), "row".into()),
            ],
            display: String::new(),
        }
    }

    #[test]
    fn a_project_run_is_built_then_launched_with_its_arguments() {
        let cwd = Path::new("/w/App");
        let run = command(
            &[
                "run",
                "--project",
                "/w/App/App.csproj",
                "--no-restore",
                "--no-launch-profile",
                "--framework",
                "net10.0",
                "--",
                "one",
                "two",
            ],
            cwd,
        );
        let Debug::Build(b) = debug_of(&run, Path::new("/c/r.json")).unwrap() else {
            panic!()
        };
        assert_eq!(
            b.command.args,
            [
                "build",
                "/w/App/App.csproj",
                "--no-restore",
                "-t:Build",
                "-getProperty:TargetPath",
                "-getResultOutputFile:/c/r.json",
                "--framework",
                "net10.0"
            ]
        );
        assert_eq!(b.command.cwd, cwd);
        assert!(b
            .command
            .display
            .starts_with("dotnet build /w/App/App.csproj"));
        assert_eq!(b.args, ["one", "two"]);
        assert_eq!(b.cwd, cwd);
        assert_eq!(b.env, run.env);
        assert_eq!(b.result, Path::new("/c/r.json"));
    }

    #[test]
    fn a_file_based_program_is_built_by_its_file() {
        let run = command(
            &["run", "--file", "/w/s/hello.cs", "--no-restore", "--", "x"],
            Path::new("/w/s"),
        );
        let Debug::Build(b) = debug_of(&run, Path::new("/r")).unwrap() else {
            panic!()
        };
        assert_eq!(
            b.command.args[..3],
            ["build", "/w/s/hello.cs", "--no-restore"]
        );
        assert_eq!(b.args, ["x"]);
    }

    #[test]
    fn a_launch_profile_is_applied_as_dotnet_run_applies_it() {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("Web.csproj");
        std::fs::write(&project, "<Project />").unwrap();
        std::fs::create_dir_all(dir.path().join("Properties")).unwrap();
        std::fs::write(
            dir.path().join("Properties/launchSettings.json"),
            r#"{"profiles": {"Web": {"commandName": "Project", "commandLineArgs": "a \"b c\"",
                "applicationUrl": "http://localhost:5123",
                "environmentVariables": {"WHO": "profile", "ASPNETCORE_ENVIRONMENT": "Development"}},
                "Own": {"commandName": "Project", "applicationUrl": "http://x",
                "environmentVariables": {"ASPNETCORE_URLS": "http://own"}}}}"#,
        )
        .unwrap();
        let p = project.display().to_string();
        let run = command(
            &[
                "run",
                "--project",
                &p,
                "--no-restore",
                "--launch-profile",
                "Web",
            ],
            dir.path(),
        );
        let Debug::Build(b) = debug_of(&run, Path::new("/r")).unwrap() else {
            panic!()
        };
        assert_eq!(b.args, ["a", "b c"]);
        let var = |env: &[(String, String)], k: &str| {
            env.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        assert_eq!(var(&b.env, "WHO").as_deref(), Some("profile"));
        assert_eq!(
            var(&b.env, "ASPNETCORE_URLS").as_deref(),
            Some("http://localhost:5123")
        );
        assert_eq!(var(&b.env, "DOTNET_LAUNCH_PROFILE").as_deref(), Some("Web"));
        assert_eq!(
            var(&b.env, "ASPNETCORE_ENVIRONMENT").as_deref(),
            Some("Development")
        );
        assert_eq!(var(&b.env, "DOTNET_NOLOGO").as_deref(), Some("1"));
        // The build itself runs with the run's own variables.
        assert_eq!(var(&b.command.env, "WHO").as_deref(), Some("row"));
        // The row's arguments replace the profile's; a profile's own URLs win.
        let run = command(
            &[
                "run",
                "--project",
                &p,
                "--no-restore",
                "--launch-profile",
                "Own",
                "--",
                "z",
            ],
            dir.path(),
        );
        let Debug::Build(b) = debug_of(&run, Path::new("/r")).unwrap() else {
            panic!()
        };
        assert_eq!(b.args, ["z"]);
        assert_eq!(
            var(&b.env, "ASPNETCORE_URLS").as_deref(),
            Some("http://own")
        );
        let missing = command(
            &[
                "run",
                "--project",
                &p,
                "--no-restore",
                "--launch-profile",
                "Gone",
            ],
            dir.path(),
        );
        let e = debug_of(&missing, Path::new("/r")).unwrap_err();
        assert!(e.ends_with("has no profile 'Gone'"), "{e}");
    }

    #[test]
    fn a_test_run_waits_for_the_debugger() {
        let run = command(
            &[
                "test",
                "/w/T/T.csproj",
                "--no-restore",
                "--filter",
                "FullyQualifiedName=A.B",
            ],
            Path::new("/w/T"),
        );
        let Debug::Tests(t) = debug_of(&run, Path::new("/r")).unwrap() else {
            panic!()
        };
        assert_eq!(t.args, run.args);
        assert!(t
            .env
            .contains(&("VSTEST_HOST_DEBUG".to_string(), "1".to_string())));
        let platform = command(&["test", "--project", "/w/T/T.csproj"], Path::new("/w"));
        assert!(debug_of(&platform, Path::new("/r"))
            .unwrap_err()
            .contains("Microsoft.Testing.Platform"));
    }

    #[test]
    fn watch_and_fsi_are_refused_in_words() {
        let w = command(&["watch", "--project", "/w/A.csproj"], Path::new("/w"));
        assert!(debug_of(&w, Path::new("/r"))
            .unwrap_err()
            .contains("Hot Reload"));
        let f = command(&["fsi", "/w/a.fsx"], Path::new("/w"));
        assert!(debug_of(&f, Path::new("/r"))
            .unwrap_err()
            .contains("F# Interactive"));
        let other = Command {
            program: "node".into(),
            ..command(&["run"], Path::new("/w"))
        };
        assert!(debug_of(&other, Path::new("/r")).is_err());
    }

    #[test]
    fn the_builds_answer_names_the_assembly() {
        let dir = tempfile::tempdir().unwrap();
        let dll = dir.path().join("App.dll");
        std::fs::write(&dll, "").unwrap();
        let json = serde_json::json!({"Properties": {"TargetPath": dll}}).to_string();
        assert_eq!(built_assembly(&json).unwrap(), dll);
        let gone = serde_json::json!({"Properties": {"TargetPath": dir.path().join("No.dll")}});
        assert!(built_assembly(&gone.to_string())
            .unwrap_err()
            .contains("is not there"));
        assert!(built_assembly("{}").is_err());
        assert!(built_assembly("{not json").is_err());
        assert!(built_assembly("").is_err());
        // One property asked: its value bare, with a line end.
        assert_eq!(
            built_assembly(&format!("{}\n", dll.display())).unwrap(),
            dll
        );
        assert!(built_assembly("/no/such.dll").is_err());
    }
}
