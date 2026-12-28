//! The C# and F# pack's runs (rung 2, `docs/csharp.md` "Rung 2: run"):
//! Fleet's two .NET run.json types and three of WEEP's own, as `dotnet`
//! command lines; the project a source file is in; the rows offered for
//! each executable project; a `launchSettings.json`'s profiles as places
//! in its text; a run that failed for want of a restore, said.
//!
//! Fleet 1.48's types and fields (its `documentation.yaml`, the .NET
//! frontend plugin's `runConfigurations`):
//!
//! - `dotnet` (".NET Project ... to run and debug .NET projects of
//!   executable types"): `projectPath` ("Path to the '.csproj' file of the
//!   target project"), `solutionPath` ("Path to the '.sln' file of the
//!   solution if the target project belongs to a solution. Can be left
//!   empty"), `targetFramework` (".NET Framework version that will be used
//!   to run this configuration"), `args` ("Arguments that will be passed
//!   to the executable ... separated with whitespaces"). Run as `dotnet run
//!   --project <projectPath> --no-restore --no-launch-profile [-f
//!   <targetFramework>] [-- <args>]`. `--no-launch-profile` because the
//!   profiles are the next type's: without it `dotnet run` applies the
//!   file's first profile, its arguments and variables, unasked (seen,
//!   SDK 10.0.404). `solutionPath` is kept and not needed: `dotnet run`
//!   builds the project with its references.
//! - `dotnet-launch-settings` (".NET Launch Settings ... launch settings
//!   configured in a 'launchSettings.json' file"): `solutionPath`,
//!   `projectPath`, `targetFramework` as above, `profileName` ("Name of the
//!   profile to launch. A profile with this name must be defined in
//!   'launchSettings.json'."). Run as `dotnet run --project <p>
//!   --no-restore --launch-profile <profileName> [-f <tfm>]`: the SDK
//!   applies the profile's `commandLineArgs` and `environmentVariables`
//!   itself (checked: a profile's arguments and variable reached the
//!   program). Only `commandName: Project` profiles run; `IISExpress`,
//!   `Executable`, `Docker` and the rest are refused in words (left: an
//!   `Executable` profile is a `command` row's).
//!
//! WEEP's own types (Fleet has none; ids under `weep.`):
//!
//! - `weep.dotnet-fsi`: an F# script, `dotnet fsi <file> [<arguments>]`;
//!   fields `file` and `arguments` (Fleet's `python` row's names).
//! - `weep.dotnet-file`: a file-based C# program (SDK 10), `dotnet run
//!   --file <file> --no-restore [-- <arguments>]`; fields `file` and
//!   `arguments`. `--file` is SDK 10's (checked in its help).
//! - `weep.dotnet-watch`: `dotnet watch --project <p> --no-restore
//!   [--no-hot-reload] [-f <tfm>] [--launch-profile <n> |
//!   --no-launch-profile] [-- <args>]`; fields `projectPath`,
//!   `targetFramework`, `profileName`, `args` (the `dotnet` type's names)
//!   and `noHotReload` (WEEP's, default true: no Hot Reload armed unasked;
//!   false adds `--non-interactive`, as a run's standard input is closed).
//!
//! - `weep.dotnet-build` (rung 5, the build tool's rows): `dotnet build`,
//!   `clean`, `restore` or `pack` of a solution, a project or a folder;
//!   fields `path` (against the workspace's root; none: the root),
//!   `action` (`build`, the default, `rebuild`, `clean`, `restore`,
//!   `pack`), `configuration` and `args` ([`build_line`]). `restore` is
//!   the one line here that fetches: it is started by the user's click
//!   alone.
//!
//! Every line carries `--no-restore` where the command takes it (`dotnet
//! fsi` has no restore of its own; a script's `#r "nuget: ..."` is the
//! user's): restore is the user's click (rung 5). A run that fails for
//! want of one says so ([`restore_words`]).
//!
//! The folder a row runs in when it names no `workingDir`: the project's
//! (as `cd <project>; dotnet run` does), the script's or the program's
//! file's (an estimate; Rider's own default was not seen).

pub mod debug;
pub mod ef;
pub mod ilspy;
pub mod json_classes;
pub mod packages;
pub mod sdks;
pub mod solution;

use crate::config::RunConfig;
use serde_json::{json, Value};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Fleet's `dotnet` type.
pub const PROJECT: &str = "dotnet";
/// Fleet's `dotnet-launch-settings` type.
pub const LAUNCH_SETTINGS: &str = "dotnet-launch-settings";
/// WEEP's F# script type.
pub const FSI: &str = "weep.dotnet-fsi";
/// WEEP's file-based program type.
pub const FILE: &str = "weep.dotnet-file";
/// WEEP's `dotnet watch` type.
pub const WATCH: &str = "weep.dotnet-watch";
/// Fleet's `dotnet-test-experimental` type (rung 3, [`test_line`]).
pub const TEST: &str = "dotnet-test-experimental";
/// WEEP's build type (rung 5, [`build_line`]).
pub const BUILD: &str = "weep.dotnet-build";

/// The host every row starts: the bare name the toolchain resolves (the
/// .NET SDK's kind, its chosen install).
pub const PROGRAM: &str = "dotnet";

/// The project files a source file's project is one of.
pub const PROJECT_EXTENSIONS: [&str; 2] = ["csproj", "fsproj"];

/// Whether rows of this run.json type are made into commands here.
pub fn is_row(kind: &str) -> bool {
    matches!(
        kind,
        PROJECT | LAUNCH_SETTINGS | FSI | FILE | WATCH | TEST | BUILD
    )
}

/// What a row runs, and where when it names no `workingDir`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub program: String,
    pub args: Vec<String>,
    pub dir: Option<PathBuf>,
}

impl Line {
    /// The run tool's command of this line (rung 6's EF Core steps): in
    /// its folder (else `root`), under WEEP's .NET environment there.
    pub fn command(&self, root: &Path) -> crate::Command {
        let cwd = self.dir.clone().unwrap_or_else(|| root.to_path_buf());
        let display = std::iter::once(self.program.as_str())
            .chain(self.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        crate::Command {
            program: self.program.clone(),
            args: self.args.clone(),
            // Rung 5's D.12: the resolver's switch on a line that never
            // restores (EF Core's build step).
            env: line_environment(&self.args, &cwd),
            cwd,
            display,
        }
    }
}

fn text(row: &RunConfig, key: &str, x: &dyn Fn(&str) -> String) -> Option<String> {
    row.rest
        .get(key)
        .and_then(Value::as_str)
        .map(|s| x(s.trim()))
        .filter(|s| !s.is_empty())
}

fn under(dir: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        dir.join(p)
    }
}

/// A row's project file: its `projectPath` against the workspace's root,
/// which must be there.
fn project(row: &RunConfig, root: &Path, x: &dyn Fn(&str) -> String) -> Result<PathBuf, String> {
    let path = text(row, "projectPath", x)
        .ok_or_else(|| format!("'{}' names no projectPath", row.name))?;
    let path = under(root, &path);
    if !path.exists() {
        return Err(format!(
            "'{}': the project {} is not there",
            row.name,
            path.display()
        ));
    }
    Ok(path)
}

/// The folder of a project named by its file or its folder.
fn project_dir(project: &Path) -> PathBuf {
    if project.is_dir() {
        project.to_path_buf()
    } else {
        project.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// The command of a row of one of these types in workspace `root`; `x`
/// lays Fleet's variables into a string. The error says what is missing.
pub fn row_line(row: &RunConfig, root: &Path, x: &dyn Fn(&str) -> String) -> Result<Line, String> {
    let mut args: Vec<String> = Vec::new();
    let framework = |args: &mut Vec<String>| {
        if let Some(tfm) = text(row, "targetFramework", x) {
            args.extend(["--framework".into(), tfm]);
        }
    };
    let rest = |args: &mut Vec<String>, words: Vec<String>| {
        if !words.is_empty() {
            args.push("--".into());
            args.extend(words);
        }
    };
    let row_args: Vec<String> = row.args.iter().map(|a| x(a)).collect();
    let dir = match row.kind.as_str() {
        PROJECT => {
            let project = project(row, root, x)?;
            args.extend(["run".into(), "--project".into()]);
            args.push(project.display().to_string());
            args.extend(["--no-restore".into(), "--no-launch-profile".into()]);
            framework(&mut args);
            rest(&mut args, row_args);
            project_dir(&project)
        }
        LAUNCH_SETTINGS => {
            let project = project(row, root, x)?;
            let name = text(row, "profileName", x)
                .ok_or_else(|| format!("'{}' names no profileName", row.name))?;
            check_profile(&row.name, &project_dir(&project), &name)?;
            args.extend(["run".into(), "--project".into()]);
            args.push(project.display().to_string());
            args.extend(["--no-restore".into(), "--launch-profile".into(), name]);
            framework(&mut args);
            project_dir(&project)
        }
        WATCH => {
            let project = project(row, root, x)?;
            args.extend(["watch".into(), "--project".into()]);
            args.push(project.display().to_string());
            args.push("--no-restore".into());
            let no_hot_reload = row
                .rest
                .get("noHotReload")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            args.push(if no_hot_reload {
                "--no-hot-reload".into()
            } else {
                "--non-interactive".into()
            });
            framework(&mut args);
            match text(row, "profileName", x) {
                Some(name) => args.extend(["--launch-profile".into(), name]),
                None => args.push("--no-launch-profile".into()),
            }
            rest(&mut args, row_args);
            project_dir(&project)
        }
        TEST => {
            let line = test_line(row, root, x)?;
            args = line.args;
            line.dir.unwrap_or_else(|| root.to_path_buf())
        }
        BUILD => {
            let line = build_line(row, root, x)?;
            args = line.args;
            line.dir.unwrap_or_else(|| root.to_path_buf())
        }
        FSI | FILE => {
            let file = text(row, "file", x)
                .ok_or_else(|| format!("'{}' names no file to run", row.name))?;
            let path = under(root, &file);
            if !path.is_file() {
                return Err(format!("'{}': {} is not there", row.name, path.display()));
            }
            let words = crate::node::words(row, "arguments", x);
            if row.kind == FSI {
                args.push("fsi".into());
                args.push(path.display().to_string());
                args.extend(words);
            } else {
                args.extend(["run".into(), "--file".into()]);
                args.push(path.display().to_string());
                args.push("--no-restore".into());
                rest(&mut args, words);
            }
            path.parent().map(Path::to_path_buf).unwrap_or_default()
        }
        other => {
            return Err(format!(
                "WEEP cannot run '{other}' configurations ('{}')",
                row.name
            ))
        }
    };
    Ok(Line {
        program: PROGRAM.into(),
        args,
        dir: Some(dir),
    })
}

// ---- build (rung 5) --------------------------------------------------------------

/// What a `weep.dotnet-build` row does.
pub const BUILD_ACTIONS: [&str; 5] = ["build", "rebuild", "clean", "restore", "pack"];

/// The arguments every build line ends with: no banner, and MSBuild's
/// plain console logger, not its terminal one (whose lines are redrawn).
/// Its summary says each error a second time (`-clp:NoSummary` is not
/// taken: `dotnet build` asks for the summary itself, SDK 10.0.404), so
/// whoever reads the lines counts each once.
const BUILD_OUTPUT: [&str; 2] = ["--nologo", "-tl:off"];

/// The command of a `weep.dotnet-build` row: `dotnet <verb> [<path>]
/// [--no-restore] [-c <configuration>] --nologo -tl:off [<args>]`, in the target's folder. `build` and `pack` say
/// `--no-restore`, `rebuild` is `build --no-restore --no-incremental`,
/// `clean` restores nothing by itself, and `restore` is the restore: the
/// one line that may fetch, which only a click starts. The user's own
/// `dotnet.build.restoreBeforeBuild` takes the `--no-restore` off again
/// ([`apply_build_settings`]).
pub fn build_line(
    row: &RunConfig,
    root: &Path,
    x: &dyn Fn(&str) -> String,
) -> Result<Line, String> {
    let action = text(row, "action", x).unwrap_or_else(|| "build".into());
    if !BUILD_ACTIONS.contains(&action.as_str()) {
        return Err(format!(
            "'{}': the action '{action}' is none of {}",
            row.name,
            BUILD_ACTIONS.join(", ")
        ));
    }
    let path = match text(row, "path", x) {
        Some(p) => {
            let path = under(root, &p);
            if !path.exists() {
                return Err(format!("'{}': {} is not there", row.name, path.display()));
            }
            Some(path)
        }
        None => None,
    };
    let dir = path
        .as_deref()
        .map(project_dir)
        .unwrap_or_else(|| root.to_path_buf());
    let verb = if action == "rebuild" {
        "build"
    } else {
        action.as_str()
    };
    let mut args: Vec<String> = vec![verb.into()];
    args.extend(path.map(|p| p.display().to_string()));
    match action.as_str() {
        "build" | "pack" => args.push("--no-restore".into()),
        "rebuild" => args.extend(["--no-restore".into(), "--no-incremental".into()]),
        _ => {}
    }
    if action != "restore" {
        if let Some(configuration) = text(row, "configuration", x) {
            args.extend(["--configuration".into(), configuration]);
        }
    }
    args.extend(BUILD_OUTPUT.iter().map(|a| a.to_string()));
    args.extend(row.args.iter().map(|a| x(a)));
    Ok(Line {
        program: PROGRAM.into(),
        args,
        dir: Some(dir),
    })
}

/// A `weep.dotnet-build` row doing `action` to the solution, project or
/// folder at `target`.
pub fn build_row(name: &str, target: &Path, root: &Path, action: &str) -> Value {
    json!({
        "type": BUILD,
        "name": name,
        "path": relative(target, root),
        "action": action,
    })
}

/// Fleet's two build keys laid on a `weep.dotnet-build` row's command
/// (`args` and `env`, as [`row_line`] and the environment made them):
/// with `restore` (`dotnet.build.restoreBeforeBuild`, the user's own) a
/// build's `--no-restore` is taken off and with it the resolver's switch
/// ([`sdks::guard`]), a restore being wanted; `parallel`
/// (`dotnet.build.parallelProcessCount`) is MSBuild's `-m:<n>`, for
/// every action.
pub fn apply_build_settings(
    args: &mut Vec<String>,
    env: &mut Vec<(String, String)>,
    restore: bool,
    parallel: Option<u32>,
) {
    if restore && args.iter().any(|a| a == "--no-restore") {
        args.retain(|a| a != "--no-restore");
        env.retain(|(name, _)| name != sdks::SWITCH.0 && name != sdks::NO_SERVER.0);
    }
    if let Some(n) = parallel.filter(|n| *n > 0) {
        if !args
            .iter()
            .any(|a| a.starts_with("-m:") || a.starts_with("-maxcpucount"))
        {
            let at = args
                .iter()
                .position(|a| a == BUILD_OUTPUT[0])
                .unwrap_or(args.len());
            args.insert(at, format!("-m:{n}"));
        }
    }
}

/// The variables a `dotnet` command line started in `cwd` gets: WEEP's
/// .NET environment ([`environment`]) and, where a project it builds
/// names an SDK this machine has nowhere, the switch that keeps MSBuild's
/// NuGet SDK resolver from fetching it ([`sdks::guard`]), with the line
/// kept off the MSBuild server, which reads no switch ([`sdks::NO_SERVER`]).
pub fn line_environment(args: &[String], cwd: &Path) -> Vec<(String, String)> {
    let mut all = environment(cwd);
    if let Some(switch) = sdks::guard(args, cwd) {
        all.push(switch);
        all.push((sdks::NO_SERVER.0.to_string(), sdks::NO_SERVER.1.to_string()));
    }
    all
}

/// The variables a .NET row's process gets before the row's own: WEEP's
/// .NET environment for a process started in `dir`, the install chosen
/// for the workspace as `DOTNET_ROOT` (`weep_toolchain::environment_of_at`).
/// A variable WEEP takes away (Hot Reload's, inherited) is set empty here,
/// which the runtime reads as unset: a run's command only sets.
pub fn environment(dir: &Path) -> Vec<(String, String)> {
    weep_toolchain::environment_of_at("dotnet", dir)
        .into_iter()
        .map(|(name, value)| (name, value.unwrap_or_default()))
        .collect()
}

// ---- `dotnet tool` installs of WEEP's own ----------------------------------------

/// The folder of WEEP's config folder that holds the .NET tools WEEP
/// installs on the user's click and that are no language server (those
/// are in `servers/`): `tools/<tool>`, one folder a tool (ILSpy's
/// `ilspycmd`, EF Core's `dotnet-ef`).
pub const TOOLS_FOLDER: &str = "tools";

/// The folder of the .NET tool `tool` under WEEP's config folder `config`.
pub fn tool_folder(config: &Path, tool: &str) -> PathBuf {
    config.join(TOOLS_FOLDER).join(tool)
}

/// `dotnet tool install`'s arguments that put `tool` into `folder` (run
/// there, on the user's click; never updated by WEEP).
pub fn tool_install_args(folder: &Path, tool: &str) -> Vec<String> {
    vec![
        "tool".into(),
        "install".into(),
        "--tool-path".into(),
        folder.display().to_string(),
        tool.into(),
    ]
}

// ---- projects --------------------------------------------------------------------

/// A project file's `OutputType`, read as text (no MSBuild evaluation):
/// the first `<OutputType>` element's value, whatever its condition.
pub fn output_type(text: &str) -> Option<String> {
    element(text, "OutputType")
}

/// The first `<name>` element's text in an MSBuild file, trimmed.
fn element(text: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let close = format!("</{name}>");
    let start = text.find(&open)? + open.len();
    let end = text[start..].find(&close)? + start;
    Some(text[start..end].trim().to_string()).filter(|v| !v.is_empty())
}

/// Whether a project file's text makes an executable: `OutputType` `Exe`
/// or `WinExe` (case aside). A project that names none is a library, as
/// the SDK's default is.
pub fn is_executable(text: &str) -> bool {
    output_type(text)
        .is_some_and(|t| t.eq_ignore_ascii_case("exe") || t.eq_ignore_ascii_case("winexe"))
}

/// The target framework `dotnet run` must be told of: the first of a
/// project's `TargetFrameworks` where it names several (`dotnet run` then
/// refuses to choose), else none.
pub fn framework_to_name(text: &str) -> Option<String> {
    let several = element(text, "TargetFrameworks")?;
    let list: Vec<&str> = several
        .split(';')
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .collect();
    (list.len() > 1).then(|| list[0].to_string())
}

/// The project files in `dir`, by name.
fn projects_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| PROJECT_EXTENSIONS.contains(&e))
        })
        .collect();
    found.sort();
    found
}

/// The project the source file at `file` is in: the nearest folder from
/// the file's up to the workspace's `root` that holds a project file
/// (`.csproj`, `.fsproj`; the SDK takes a project's sources from its folder
/// down). Where that folder holds several, the rule: the one whose text
/// names the file (an F# project's `<Compile Include>`, an explicit C#
/// item), else the one of the file's language (a `.cs` file's `.csproj`),
/// else the one named as its folder, else the first by name.
pub fn project_of(file: &Path, root: &Path) -> Option<PathBuf> {
    let name = file.file_name()?.to_str()?;
    let wanted = match file.extension().and_then(|e| e.to_str()) {
        Some("fs" | "fsi") => "fsproj",
        _ => "csproj",
    };
    let mut dir = file.parent();
    while let Some(d) = dir {
        let found = projects_in(d);
        if let Some(one) = choose_project(&found, d, name, wanted) {
            return Some(one);
        }
        if d == root || !d.starts_with(root) {
            break;
        }
        dir = d.parent();
    }
    None
}

fn choose_project(found: &[PathBuf], dir: &Path, file: &str, wanted: &str) -> Option<PathBuf> {
    match found {
        [] => None,
        [one] => Some(one.clone()),
        several => {
            let names_it = several.iter().find(|p| {
                std::fs::read_to_string(p).is_ok_and(|t| {
                    t.contains(&format!("\"{file}\"")) || t.contains(&format!("\\{file}\""))
                })
            });
            let of_language = || {
                let mine: Vec<&PathBuf> = several
                    .iter()
                    .filter(|p| p.extension().is_some_and(|e| e == wanted))
                    .collect();
                (mine.len() == 1).then(|| mine[0].clone())
            };
            let folder = dir.file_name().and_then(|n| n.to_str());
            let as_folder = || {
                several
                    .iter()
                    .find(|p| p.file_stem().and_then(|s| s.to_str()) == folder)
                    .cloned()
            };
            names_it
                .cloned()
                .or_else(of_language)
                .or_else(as_folder)
                .or_else(|| several.first().cloned())
        }
    }
}

/// `path` relative to `root` where it is below it, else whole; `/` between
/// its parts, as a run.json row is written on every system.
pub fn relative(path: &Path, root: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(rest) => rest
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => path.display().to_string(),
    }
}

/// Whether the file at `path` runs whole, its run icon on its first line
/// (an F# script, as Rider marks one): no entry point in it to stand on.
pub fn runs_whole(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e == "fsx" || e == "fsscript")
}

/// A `dotnet` row for the project file at `project`.
pub fn project_row(name: &str, project: &Path, root: &Path, text: &str) -> Value {
    let mut row = json!({
        "type": PROJECT,
        "name": name,
        "projectPath": relative(project, root),
    });
    if let Some(tfm) = framework_to_name(text) {
        row["targetFramework"] = tfm.into();
    }
    row
}

/// What a run icon on an entry point of the source file at `file` starts:
/// an F# script runs under `dotnet fsi`; a source file in an executable
/// project runs that project (`dotnet`); a C# file in no project, a
/// file-based program (`weep.dotnet-file`). `None`: the file's project is
/// no executable (a library's `Main` is no program), or it is another
/// kind of file. Reads the project's file; starts nothing.
pub fn launch_of(file: &Path, root: &Path) -> Option<Value> {
    let ext = file.extension()?.to_str()?;
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    if ext == "fsx" || ext == "fsscript" {
        return Some(json!({"type": FSI, "name": stem, "file": relative(file, root)}));
    }
    if !matches!(ext, "cs" | "fs") {
        return None;
    }
    match project_of(file, root) {
        Some(project) => {
            let text = std::fs::read_to_string(&project).ok()?;
            if !is_executable(&text) {
                return None;
            }
            let name = project.file_stem()?.to_string_lossy().into_owned();
            Some(project_row(&name, &project, root, &text))
        }
        None if ext == "cs" => {
            Some(json!({"type": FILE, "name": stem, "file": relative(file, root)}))
        }
        None => None,
    }
}

/// The rows offered for a workspace's executable projects (Rider makes
/// one per executable project, none for a library or a test project; live
/// probe): one `dotnet` row each, by the project's name (its path where two
/// share one), for the project files among `projects` (paths relative to
/// `root`, as the file index has them; `bin` and `obj` left out) that
/// `existing` (run.json's rows) does not already run. Nothing is written:
/// a row is written into run.json when the user edits it.
pub fn offered_rows(root: &Path, projects: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let found = projects_among(root, projects, &|_, text| {
        is_executable(text) && !is_test_project(text)
    });
    let runs = |path: &Path| {
        existing.iter().any(|row| {
            row.kind == PROJECT
                && text(row, "projectPath", &|s| s.to_string())
                    .is_some_and(|p| same_file(&under(root, &p), path))
        })
    };
    let names: Vec<String> = found.iter().map(|(n, _, _)| n.clone()).collect();
    found
        .iter()
        .filter(|(_, path, _)| !runs(path))
        .filter_map(|(name, path, text)| {
            let shared = names.iter().filter(|n| *n == name).count() > 1;
            let name = if shared {
                relative(path, root)
            } else {
                name.clone()
            };
            if existing.iter().any(|row| row.name == name) {
                return None;
            }
            serde_json::from_value(project_row(&name, path, root, text)).ok()
        })
        .collect()
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

// ---- launchSettings.json ---------------------------------------------------------

/// The launch settings file's name, in its project's `Properties` folder.
pub const LAUNCH_SETTINGS_FILE: &str = "launchSettings.json";

/// Whether the file at `path` is a project's launch settings
/// (`<project>/Properties/launchSettings.json`).
pub fn is_launch_settings(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == LAUNCH_SETTINGS_FILE)
        && path
            .parent()
            .and_then(|p| p.file_name())
            .is_some_and(|n| n == "Properties")
}

/// A profile of a launch settings file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// The chars of its name in the text (inside the quotes).
    pub name_range: Range<usize>,
    pub command_name: Option<String>,
}

/// The profiles of a `launchSettings.json`'s text, with where each name
/// is: the keys of its top-level `profiles` object. A text serde cannot
/// read gives none.
pub fn profiles(text: &str) -> Vec<Profile> {
    let Ok(value) = serde_json::from_str::<Value>(text) else {
        return Vec::new();
    };
    let Some(map) = value.get("profiles").and_then(Value::as_object) else {
        return Vec::new();
    };
    profile_keys(text)
        .into_iter()
        .filter_map(|(name, range)| {
            let profile = map.get(&name)?;
            Some(Profile {
                command_name: profile
                    .get("commandName")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                name,
                name_range: range,
            })
        })
        .collect()
}

/// The keys of the top-level `profiles` object, each with its chars:
/// a scan of the text tracking strings and nesting.
fn profile_keys(text: &str) -> Vec<(String, Range<usize>)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut profiles_depth: Option<usize> = None;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '"' => {
                let start = i + 1;
                let mut j = start;
                while j < chars.len() && chars[j] != '"' {
                    if chars[j] == '\\' {
                        j += 1;
                    }
                    j += 1;
                }
                let key: String = chars[start..j.min(chars.len())].iter().collect();
                let mut k = j + 1;
                while k < chars.len() && chars[k].is_whitespace() {
                    k += 1;
                }
                let is_key = chars.get(k) == Some(&':');
                if is_key {
                    if depth == 1 && key == "profiles" {
                        profiles_depth = Some(2);
                    } else if Some(depth) == profiles_depth {
                        let name =
                            serde_json::from_str::<String>(&format!("\"{key}\"")).unwrap_or(key);
                        out.push((name, start..j));
                    }
                }
                i = j + 1;
                continue;
            }
            '{' | '[' => depth += 1,
            '}' | ']' => {
                if Some(depth) == profiles_depth {
                    profiles_depth = None;
                }
                depth = depth.saturating_sub(1);
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The run icons of a project's launch settings: each `commandName:
/// Project` profile's name with the `dotnet-launch-settings` row that runs
/// it (Rider marks the profiles; its form as behaviour only). The project
/// is the one in the folder above `Properties`; none there, no icon.
pub fn launch_places(path: &Path, root: &Path, text: &str) -> Vec<(Range<usize>, Value)> {
    let Some(dir) = path.parent().and_then(Path::parent) else {
        return Vec::new();
    };
    let Some(project) = projects_in(dir).into_iter().next() else {
        return Vec::new();
    };
    let framework = std::fs::read_to_string(&project)
        .ok()
        .and_then(|t| framework_to_name(&t));
    profiles(text)
        .into_iter()
        .filter(|p| p.command_name.as_deref() == Some("Project"))
        .map(|p| {
            let mut row = json!({
                "type": LAUNCH_SETTINGS,
                "name": p.name,
                "projectPath": relative(&project, root),
                "profileName": p.name,
            });
            if let Some(tfm) = &framework {
                row["targetFramework"] = tfm.clone().into();
            }
            (p.name_range, row)
        })
        .collect()
}

/// A launch profile a row names, checked before the run: it must be in the
/// project's launch settings and be a `Project` profile. A file that is not
/// there or not read is left to `dotnet run` to say.
fn check_profile(row: &str, project_dir: &Path, name: &str) -> Result<(), String> {
    let path = project_dir.join("Properties").join(LAUNCH_SETTINGS_FILE);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(());
    };
    let Some(value) = serde_json::from_str::<Value>(&text).ok() else {
        return Ok(());
    };
    let Some(profile) = value.get("profiles").and_then(|p| p.get(name)) else {
        return Err(format!(
            "'{row}': {} has no profile '{name}'",
            path.display()
        ));
    };
    match profile.get("commandName").and_then(Value::as_str) {
        Some("Project") | None => Ok(()),
        Some(other) => Err(format!(
            "'{row}': the profile '{name}' is of commandName '{other}'; WEEP runs 'Project' profiles only"
        )),
    }
}

// ---- restore ---------------------------------------------------------------------

/// What WEEP says when a line of a .NET run's output is the SDK's "not
/// restored" error (`NETSDK1004`, the assets file missing), for a run of
/// the command line `args` (`dotnet`'s): what to restore and its line
/// (the project the error names, else the run's `--project` or `--file`),
/// and that WEEP does not restore by itself. `None` for any other line.
pub fn restore_words(line: &str, args: &[String]) -> Option<String> {
    // An SDK of the project's that only a restore brings: the resolver's
    // own line under WEEP's switch (`sdks`), `<project> : error :   The
    // NuGetSdkResolver did not resolve this SDK because it was disabled
    // by the MSBUILDDISABLENUGETSDKRESOLVER environment variable.`
    if line.contains(sdks::SWITCH.0) {
        let target = line
            .split_once(" : ")
            .map(|(project, _)| project.trim().to_string())
            .filter(|p| !p.is_empty())?;
        return Some(format!(
            "{target} names an SDK that is not on this machine, so it cannot be built: dotnet restore {target}. WEEP does not restore by itself"
        ));
    }
    if !line.contains("NETSDK1004") {
        return None;
    }
    let after = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    // A project's line ends with `[<project>]`; a file-based program's
    // names its own folder under the SDK's `runfile` cache.
    let target = line
        .trim_end()
        .strip_suffix(']')
        .and_then(|l| l.rsplit_once('['))
        .map(|(_, p)| p.to_string())
        .or_else(|| after("--file"))
        .or_else(|| after("--project"))?;
    Some(format!(
        "{target} is not restored, so it cannot be built: dotnet restore {target}. WEEP does not restore by itself"
    ))
}

/// What a not-restored notice offers to restore (rung 5's Restore link):
/// the solution or project file it names first, [`restore_words`]' or a
/// server's ("`<project>` is not restored: ..."), where that file is
/// there. `None` for any other text, and for a file-based program's
/// notice (its restore is its own run's).
pub fn restore_target(notice: &str) -> Option<PathBuf> {
    let named = [
        " is not restored",
        " names an SDK that is not on this machine",
    ]
    .iter()
    .find_map(|mark| notice.split_once(mark))
    .map(|(before, _)| PathBuf::from(before.trim()))?;
    let known = solution::is_solution(&named)
        || named
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| PROJECT_EXTENSIONS.contains(&e));
    (known && named.is_file()).then_some(named)
}

/// Where a restore of `project` (a project's file) writes its
/// `project.assets.json`: the `obj` beside the project, or with the SDK's
/// artifacts layout (`UseArtifactsOutput`) `artifacts/obj/<project>` beside
/// a folder above. A project that moves it elsewhere
/// (`BaseIntermediateOutputPath`) has none here: [`restored_since`].
pub fn restore_files(project: &Path) -> Vec<PathBuf> {
    const ASSETS: &str = "project.assets.json";
    let (Some(dir), Some(stem)) = (project.parent(), project.file_stem()) else {
        return Vec::new();
    };
    let artifacts = dir
        .ancestors()
        .map(|d| d.join("artifacts").join("obj").join(stem).join(ASSETS));
    std::iter::once(dir.join("obj").join(ASSETS))
        .chain(artifacts)
        .collect()
}

/// What a restore of `project` leaves, as it is now: the time the newest
/// of its [`restore_files`] was written, `None` where there is none.
pub fn restore_result(project: &Path) -> Option<std::time::SystemTime> {
    restore_files(project)
        .into_iter()
        .filter_map(|file| std::fs::metadata(file).ok()?.modified().ok())
        .max()
}

/// Whether `project`, which had `before` as its [`restore_result`] when it
/// was said not to be restored, is restored now that the command `args`
/// (run in `cwd`) ended well. A command that restored another project says
/// nothing of this one; one that names this project itself is believed,
/// also where it had nothing to write or its result lies in no place known
/// here.
pub fn restored_since(
    project: &Path,
    before: Option<std::time::SystemTime>,
    args: &[String],
    cwd: &Path,
) -> bool {
    let named = args
        .iter()
        .take_while(|a| *a != "--")
        .any(|a| cwd.join(a) == project);
    named || restore_result(project).is_some_and(|now| before != Some(now))
}

/// Whether a command that ended well restored what it was given: `dotnet
/// restore`, or a verb that restores first and was not told to leave it
/// (`--no-restore`, or `--no-build`, which implies it).
pub fn restores(program: &str, args: &[String]) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    if name.strip_suffix(".exe").unwrap_or(name) != PROGRAM {
        return false;
    }
    // What follows a `--` is the program's own.
    let own = args.split(|a| a == "--").next().unwrap_or_default();
    match own.first().map(String::as_str) {
        Some("restore") => true,
        Some("build" | "run" | "test" | "watch" | "pack" | "publish") => {
            !own.iter().any(|a| a == "--no-restore" || a == "--no-build")
        }
        _ => false,
    }
}

// ---- tests (rung 3) --------------------------------------------------------------

/// The packages whose reference makes a project a test project, read as
/// text (lower case): the test SDK, and xUnit's, NUnit's and MSTest's
/// frameworks.
const TEST_PACKAGES: [&str; 8] = [
    "microsoft.net.test.sdk",
    "xunit",
    "xunit.v3",
    "nunit",
    "mstest",
    "mstest.testframework",
    "mstest.testadapter",
    "mstest.sdk",
];

/// The `Include` of each `<PackageReference>` in a project file's text,
/// lower case.
pub fn package_references(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find("<PackageReference") {
        rest = &rest[at + "<PackageReference".len()..];
        let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
        let Some(include) = tag.find("Include=") else {
            continue;
        };
        let value = &tag[include + "Include=".len()..];
        let Some(quote) = value.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            continue;
        };
        let value = &value[1..];
        if let Some(end) = value.find(quote) {
            out.push(value[..end].trim().to_ascii_lowercase());
        }
    }
    out
}

/// Whether an MSBuild property is `true` in a project file's text.
fn property_true(text: &str, name: &str) -> bool {
    element(text, name).is_some_and(|v| v.eq_ignore_ascii_case("true"))
}

/// Whether a project file's text makes a test project: `IsTestProject`
/// true, the MSTest SDK, or a reference to the test SDK or a framework
/// ([`TEST_PACKAGES`]). Read as text, as rung 2 reads `OutputType`.
pub fn is_test_project(text: &str) -> bool {
    property_true(text, "IsTestProject")
        || text.contains("Sdk=\"MSTest.Sdk")
        || package_references(text)
            .iter()
            .any(|p| TEST_PACKAGES.contains(&p.as_str()))
}

/// Whether the `global.json` the SDK would read in `dir` (the nearest
/// from `dir` up) asks `dotnet test` for Microsoft.Testing.Platform (`"test":
/// {"runner": "Microsoft.Testing.Platform"}`, SDK 10).
pub fn global_json_testing_platform(dir: &Path) -> bool {
    let Some(file) = dir
        .ancestors()
        .map(|d| d.join("global.json"))
        .find(|f| f.is_file())
    else {
        return false;
    };
    let Some(value) = std::fs::read_to_string(&file)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return false;
    };
    value
        .pointer("/test/runner")
        .and_then(Value::as_str)
        .is_some_and(|r| r.eq_ignore_ascii_case("Microsoft.Testing.Platform"))
}

/// Why a test project runs on Microsoft.Testing.Platform, which WEEP's
/// Tests tool does not read yet: its `global.json`, xUnit v3 (whose
/// projects the .NET 10 SDK's `dotnet test` runs only on the platform,
/// seen with xunit.v3 4.0.4), the MSTest SDK, or a property that opts in
/// (`TestingPlatformDotnetTestSupport`, `UseMicrosoftTestingPlatformRunner`,
/// `EnableMSTestRunner`, `EnableNUnitRunner`). `None`: VSTest runs it.
pub fn testing_platform(project: &Path) -> Option<String> {
    let dir = project_dir(project);
    if global_json_testing_platform(&dir) {
        return Some("its global.json asks for Microsoft.Testing.Platform".into());
    }
    let text = std::fs::read_to_string(project).ok()?;
    if package_references(&text)
        .iter()
        .any(|p| p == "xunit.v3" || p.starts_with("xunit.v3."))
    {
        return Some("it references xunit.v3".into());
    }
    if text.contains("Sdk=\"MSTest.Sdk") {
        return Some("it is an MSTest.Sdk project".into());
    }
    [
        "TestingPlatformDotnetTestSupport",
        "UseMicrosoftTestingPlatformRunner",
        "EnableMSTestRunner",
        "EnableNUnitRunner",
    ]
    .iter()
    .find(|p| property_true(&text, p))
    .map(|p| format!("it sets {p}"))
}

/// What WEEP says of a test run of Microsoft.Testing.Platform: the
/// platform's own refusal of a VSTest run on SDK 10 ("Testing with VSTest
/// target is no longer supported by Microsoft.Testing.Platform", the
/// project in brackets), in WEEP's words. `None` for any other line.
pub fn testing_platform_words(line: &str) -> Option<String> {
    if !line.contains("no longer supported by Microsoft.Testing.Platform") {
        return None;
    }
    let project = line
        .trim_end()
        .strip_suffix(']')
        .and_then(|l| l.rsplit_once('['))
        .map(|(_, p)| p.to_string())
        .unwrap_or_else(|| "The project".into());
    Some(format!(
        "{project} runs its tests on Microsoft.Testing.Platform, which the .NET SDK's dotnet test \
         runs only when global.json asks for it ({{\"test\": {{\"runner\": \"Microsoft.Testing.Platform\"}}}}); \
         WEEP's Tests tool does not read those runs yet"
    ))
}

/// A value in a `dotnet test --filter`: VSTest's operators and grouping
/// escaped with `\` (`(`, `)`, `&`, `|`, `=`, `!`, `~`, `\`).
pub fn filter_value(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        if matches!(c, '\\' | '(' | ')' | '&' | '|' | '=' | '!' | '~') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The filter of a `dotnet-test-experimental` row, from Fleet's fields
/// (its `documentation.yaml` names them and says nothing more; read as
/// their names say): `testId`, one test by its full name
/// (`FullyQualifiedName=`); `namespace`, the tests whose full name starts
/// with it (`FullyQualifiedName~<namespace>.`, or `+` for a type's nested
/// types); `category`, a category or
/// trait (`TestCategory=` for NUnit and MSTest, `Category=` for xUnit's
/// trait); `items`, more namespaces and categories of the same `path`,
/// any of which. Each given part narrows: they are joined with `&`.
pub fn test_filter(row: &RunConfig, x: &dyn Fn(&str) -> String) -> Result<Option<String>, String> {
    let mut parts: Vec<String> = Vec::new();
    if let Some(id) = text(row, "testId", x) {
        parts.push(format!("FullyQualifiedName={}", filter_value(&id)));
    }
    // A type's nested types follow it with `+`; a namespace is never
    // followed so.
    let namespace = |ns: &str| {
        let ns = filter_value(ns.trim_end_matches('.'));
        format!("FullyQualifiedName~{ns}.|FullyQualifiedName~{ns}+")
    };
    let category = |c: &str| {
        let c = filter_value(c);
        format!("TestCategory={c}|Category={c}")
    };
    if let Some(ns) = text(row, "namespace", x) {
        parts.push(namespace(&ns));
    }
    if let Some(c) = text(row, "category", x) {
        parts.push(category(&c));
    }
    if let Some(items) = row.rest.get("items").and_then(Value::as_array) {
        let own = text(row, "path", x);
        let mut any: Vec<String> = Vec::new();
        for item in items {
            let field = |k: &str| {
                item.get(k)
                    .and_then(Value::as_str)
                    .map(|s| x(s.trim()))
                    .filter(|s| !s.is_empty())
            };
            if field("path").is_some_and(|p| Some(&p) != own.as_ref()) {
                return Err(format!(
                    "'{}': an item names another path than the row's; WEEP runs one path a row",
                    row.name
                ));
            }
            match (field("namespace"), field("category")) {
                (Some(ns), Some(c)) => any.push(format!("({})&({})", namespace(&ns), category(&c))),
                (Some(ns), None) => any.push(namespace(&ns)),
                (None, Some(c)) => any.push(category(&c)),
                (None, None) => {}
            }
        }
        if !any.is_empty() {
            parts.push(any.join("|"));
        }
    }
    Ok(match parts.len() {
        0 => None,
        1 => parts.pop(),
        _ => Some(
            parts
                .iter()
                .map(|p| format!("({p})"))
                .collect::<Vec<_>>()
                .join("&"),
        ),
    })
}

/// The command of a `dotnet-test-experimental` row: `dotnet test [<path>]
/// --no-restore [--framework <tfm>] [--filter <filter>] [<args>]`, in the
/// project's folder (the root without a `path`). `path` is a project, a
/// solution or a folder, against the root. Never `--no-build`: WEEP does
/// not know that the build is current, and `dotnet test` builds only what
/// changed. Where the folder's `global.json` asks for
/// Microsoft.Testing.Platform the SDK's other `dotnet test` takes the path
/// as `--project` or `--solution`, and Fleet's filters (VSTest's) are
/// refused in words. Fleet's `pathType`, `provider`, `list` and
/// `groupings` are kept and not needed.
pub fn test_line(row: &RunConfig, root: &Path, x: &dyn Fn(&str) -> String) -> Result<Line, String> {
    let path = match text(row, "path", x) {
        Some(p) => {
            let path = under(root, &p);
            if !path.exists() {
                return Err(format!("'{}': {} is not there", row.name, path.display()));
            }
            Some(path)
        }
        None => None,
    };
    let dir = path
        .as_deref()
        .map(project_dir)
        .unwrap_or_else(|| root.to_path_buf());
    let filter = test_filter(row, x)?;
    let mut args: Vec<String> = vec!["test".into()];
    let platform = global_json_testing_platform(&dir);
    if let Some(path) = &path {
        if platform {
            let solution = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "sln" | "slnx" | "slnf"));
            args.push(if solution { "--solution" } else { "--project" }.into());
        }
        args.push(path.display().to_string());
    }
    args.push("--no-restore".into());
    if let Some(tfm) = text(row, "targetFramework", x) {
        args.extend(["--framework".into(), tfm]);
    }
    if let Some(filter) = filter {
        if platform {
            return Err(format!(
                "'{}': this folder's global.json runs its tests on Microsoft.Testing.Platform, \
                 whose filters WEEP does not write yet: run the whole project",
                row.name
            ));
        }
        args.extend(["--filter".into(), filter]);
    }
    args.extend(row.args.iter().map(|a| x(a)));
    Ok(Line {
        program: PROGRAM.into(),
        args,
        dir: Some(dir),
    })
}

/// A `dotnet-test-experimental` row testing the project file at
/// `project`.
pub fn test_row(name: &str, project: &Path, root: &Path) -> Value {
    json!({
        "type": TEST,
        "name": name,
        "path": relative(project, root),
    })
}

/// The project files among a workspace's files (paths relative to `root`,
/// as the file index has them; `bin` and `obj` left out) whose text
/// `keep` takes, each with its name, path and text, by path.
pub(crate) fn projects_among(
    root: &Path,
    projects: &[&str],
    keep: &dyn Fn(&Path, &str) -> bool,
) -> Vec<(String, PathBuf, String)> {
    let mut found: Vec<(String, PathBuf, String)> = projects
        .iter()
        .filter(|p| {
            let path = Path::new(p);
            path.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| PROJECT_EXTENSIONS.contains(&e))
                && !path
                    .components()
                    .any(|c| matches!(c.as_os_str().to_str(), Some("bin" | "obj")))
        })
        .filter_map(|p| {
            let path = root.join(p);
            let text = std::fs::read_to_string(&path).ok()?;
            keep(&path, &text).then(|| {
                let name = path
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                (name, path, text)
            })
        })
        .collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

/// The rows offered for a workspace's test projects (Rider makes a
/// configuration per test project; its form as behaviour only): a
/// `dotnet-test-experimental` row each, by the project's name (its path
/// where two share one), for those VSTest runs (not
/// [`testing_platform`]'s) that `existing` does not already test and
/// whose name it does not have. Nothing is written until the user edits
/// one.
pub fn offered_test_rows(root: &Path, projects: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let found = projects_among(root, projects, &|path, text| {
        is_test_project(text) && testing_platform(path).is_none()
    });
    let tests = |path: &Path| {
        existing.iter().any(|row| {
            row.kind == TEST
                && text(row, "path", &|s| s.to_string())
                    .is_some_and(|p| same_file(&under(root, &p), path))
        })
    };
    let names: Vec<String> = found.iter().map(|(n, _, _)| n.clone()).collect();
    found
        .iter()
        .filter(|(_, path, _)| !tests(path))
        .filter_map(|(name, path, _)| {
            let shared = names.iter().filter(|n| *n == name).count() > 1;
            let name = if shared {
                relative(path, root)
            } else {
                name.clone()
            };
            if existing.iter().any(|row| row.name == name) {
                return None;
            }
            serde_json::from_value(test_row(&name, path, root)).ok()
        })
        .collect()
}

#[cfg(test)]
mod rung6_tests;
#[cfg(test)]
mod tests;
