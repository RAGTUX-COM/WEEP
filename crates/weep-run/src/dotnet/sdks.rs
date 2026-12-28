//! MSBuild's NuGet SDK resolver kept from the network (`docs/csharp.md`,
//! "The network" and "Rung 5: build"; the list's D.12).
//!
//! A project names the SDKs it is built with: `<Project Sdk="A;B/1.2">`,
//! `<Sdk Name="A" Version="1.2" />`, `<Import Project="Sdk.props"
//! Sdk="A" />`, a version left out being `global.json`'s `msbuild-sdks`.
//! One that the install does not carry is fetched by MSBuild's NuGet SDK
//! resolver **while the project is evaluated**: by `dotnet msbuild
//! -getProperty`, and by `dotnet build`, `run`, `test` and `watch` whatever
//! their `--no-restore` says (seen, SDK 10.0.404, under `strace`: a
//! connection to the feed's address on port 443 for a made-up SDK's name).
//!
//! What was seen to stop it:
//!
//! - `MSBUILDDISABLENUGETSDKRESOLVER=1` (the value must be `1`: `true`
//!   is not read): no connection, and the build's error says so by the
//!   variable's name. But it switches the resolver off whole: an SDK a
//!   restore already put into the global packages folder is not found
//!   either.
//! - Left on, the resolver takes an SDK that is in the global packages
//!   folder with no connection at all.
//! - SDK 11 (11.0.101 on Windows 11, seen) evaluates in the MSBuild
//!   server, a process the user's builds share, and there the switch is
//!   not read: the feed was asked as without it. With
//!   `DOTNET_CLI_USE_MSBUILD_SERVER=0` beside it ([`NO_SERVER`]) nothing
//!   was asked; `--disable-build-servers` did the same.
//!
//! So the rule, [`guard`]: a command WEEP composes with `--no-restore` gets
//! the switch only while a NuGet SDK its project names is **not** in the
//! global packages folder, when the resolver could only fetch it; the
//! build then fails with the resolver's line, which WEEP says with the
//! Restore offer ([`super::restore_words`]). Once restored, nothing is
//! set and the resolver reads the folder. A restore itself (the user's
//! click) never gets it.
//!
//! Read from files alone: the project, each `Directory.Build.props` and
//! `Directory.Build.targets` above it, the `global.json` above it, the
//! install's `sdk/<version>/Sdks` folders, the packages folder
//! (`NUGET_PACKAGES`, else `~/.nuget/packages`). An SDK named only in a
//! file a project imports by its own path is not seen (left).

use crate::testing::cc::xml::{tokens, Token};
use std::path::{Path, PathBuf};

/// The variable that switches MSBuild's NuGet SDK resolver off, and the
/// one value it reads.
pub const SWITCH: (&str, &str) = ("MSBUILDDISABLENUGETSDKRESOLVER", "1");

/// The variable that keeps a `dotnet` line off the MSBuild server, set
/// beside [`SWITCH`]: SDK 11 evaluates in a long-lived server process
/// (`MSBuild.exe /nodemode:8` on Windows) shared by the user's builds,
/// whose resolver does not read the switch from the line's environment
/// (seen, SDK 11.0.101 on Windows 11: twelve requests to the feed with
/// the switch set, none with this beside it).
pub const NO_SERVER: (&str, &str) = ("DOTNET_CLI_USE_MSBUILD_SERVER", "0");

/// An SDK a file names, with its version where the file gives one.
pub type Named = (String, Option<String>);

/// `A;B/1.2` as an `Sdk` attribute writes it.
fn listed(value: &str) -> impl Iterator<Item = Named> + '_ {
    value
        .split(';')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| match s.split_once('/') {
            Some((name, version)) => (name.trim().to_string(), Some(version.trim().to_string())),
            None => (s.to_string(), None),
        })
}

/// The SDKs an MSBuild file's text names, each once, in order.
pub fn named(text: &str) -> Vec<Named> {
    let mut out: Vec<Named> = Vec::new();
    let mut push = |sdk: Named| {
        if !sdk.0.is_empty()
            && !out
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(&sdk.0))
        {
            out.push(sdk);
        }
    };
    for token in tokens(text.trim_start_matches('\u{feff}')) {
        let Token::Start { name, .. } = &token else {
            continue;
        };
        match name.as_str() {
            "Project" => token
                .attr("Sdk")
                .into_iter()
                .flat_map(listed)
                .for_each(&mut push),
            "Sdk" => {
                if let Some(sdk) = token.attr("Name") {
                    push((
                        sdk.trim().to_string(),
                        token.attr("Version").map(|v| v.trim().to_string()),
                    ));
                }
            }
            "Import" => {
                if let Some(sdk) = token.attr("Sdk") {
                    push((
                        sdk.trim().to_string(),
                        token.attr("Version").map(|v| v.trim().to_string()),
                    ));
                }
            }
            _ => {}
        }
    }
    out
}

/// The files that speak for a project beside its own: each
/// `Directory.Build.props` and `Directory.Build.targets` in its folder or
/// above (MSBuild imports the nearest of each).
fn beside(project: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for name in ["Directory.Build.props", "Directory.Build.targets"] {
        let found = project
            .ancestors()
            .skip(1)
            .map(|dir| dir.join(name))
            .find(|f| f.is_file());
        out.extend(found);
    }
    out
}

/// `global.json`'s `msbuild-sdks` for a project: the nearest file's above
/// it (name, version).
fn pinned(project: &Path) -> Vec<(String, String)> {
    let Some(file) = project
        .ancestors()
        .skip(1)
        .map(|dir| dir.join("global.json"))
        .find(|f| f.is_file())
    else {
        return Vec::new();
    };
    let json: serde_json::Value = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str(t.trim_start_matches('\u{feff}')).ok())
        .unwrap_or_default();
    json.get("msbuild-sdks")
        .and_then(|s| s.as_object())
        .into_iter()
        .flatten()
        .filter_map(|(name, version)| Some((name.clone(), version.as_str()?.to_string())))
        .collect()
}

/// Whether the install at `root` carries the SDK `name` (a folder of any
/// of its SDKs' `Sdks`); with no install known, whether the name is one of
/// the .NET SDK's own family.
fn in_install(root: Option<&Path>, name: &str) -> bool {
    let Some(root) = root else {
        return name.starts_with("Microsoft.NET.Sdk");
    };
    let Ok(sdks) = std::fs::read_dir(root.join("sdk")) else {
        return name.starts_with("Microsoft.NET.Sdk");
    };
    sdks.flatten()
        .any(|sdk| sdk.path().join("Sdks").join(name).is_dir())
        // A workload's SDK comes from the install's packs.
        || root.join("packs").join(name).is_dir()
}

/// Whether the global packages folder `packages` holds the SDK `name`: at
/// `version` where one is named, else at any.
fn in_packages(packages: Option<&Path>, name: &str, version: Option<&str>) -> bool {
    let Some(packages) = packages else {
        return false;
    };
    let folder = packages.join(name.to_ascii_lowercase());
    match version {
        Some(version) => folder.join(version.to_ascii_lowercase()).is_dir(),
        None => std::fs::read_dir(folder).is_ok_and(|mut d| d.next().is_some()),
    }
}

/// The global packages folder: `NUGET_PACKAGES`, else `.nuget/packages`
/// in `DOTNET_CLI_HOME`, else in the home folder (on Windows `%USERPROFILE%`, as NuGet takes it,
/// whatever a `HOME` that Git's shell sets says). A
/// `globalPackagesFolder` of a `NuGet.Config` is not read.
pub fn packages_folder() -> Option<PathBuf> {
    packages_folder_from(|name| std::env::var_os(name))
}

fn packages_folder_from(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    let var = |name: &str| var(name).filter(|v| !v.is_empty());
    let home = if cfg!(windows) {
        var("USERPROFILE")
    } else {
        // `dotnet nuget locals global-packages -l` of SDK 10.0.404.
        var("DOTNET_CLI_HOME")
            .or_else(|| var("HOME"))
            .or_else(|| var("USERPROFILE"))
    };
    var("NUGET_PACKAGES")
        .map(PathBuf::from)
        .or_else(|| home.map(|home| PathBuf::from(home).join(".nuget").join("packages")))
}

/// The SDKs the project file at `project` names (itself, or through the
/// `Directory.Build` files above it) that are neither the install's (at
/// `install`) nor in the packages folder `packages`: what the NuGet SDK
/// resolver could only fetch.
pub fn missing(project: &Path, install: Option<&Path>, packages: Option<&Path>) -> Vec<String> {
    let pins = pinned(project);
    let mut out: Vec<String> = Vec::new();
    for file in std::iter::once(project.to_path_buf()).chain(beside(project)) {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        for (name, version) in named(&text) {
            if in_install(install, &name) {
                continue;
            }
            let version = version.or_else(|| {
                pins.iter()
                    .find(|(pinned, _)| pinned.eq_ignore_ascii_case(&name))
                    .map(|(_, v)| v.clone())
            });
            if !in_packages(packages, &name, version.as_deref()) && !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

/// The project files a `dotnet` command line's target stands for: the
/// project itself, a solution's projects, a folder's project files.
fn projects_of(target: &Path) -> Vec<PathBuf> {
    if target.is_dir() {
        let mut found: Vec<PathBuf> = std::fs::read_dir(target)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| super::PROJECT_EXTENSIONS.contains(&e))
                    || super::solution::is_solution(p)
            })
            .collect();
        found.sort();
        return found.iter().flat_map(|p| projects_of(p)).collect();
    }
    if super::solution::is_solution(target) {
        return super::solution::projects(target)
            .unwrap_or_default()
            .into_iter()
            .map(|p| p.path)
            .collect();
    }
    vec![target.to_path_buf()]
}

/// `dotnet`'s options that take the next argument as their value, among
/// those WEEP's lines carry before a target.
const VALUES: [&str; 12] = [
    "--framework",
    "-f",
    "--configuration",
    "-c",
    "--filter",
    "--logger",
    "-l",
    "--results-directory",
    "--launch-profile",
    "--collect",
    "--output",
    "-o",
];

/// What a `dotnet` command line builds (or, for `dotnet list <target>
/// package`, evaluates: the join of rungs 5 and 6): the value of its `--project`, else
/// its first argument after the verb that is no option nor an option's
/// value, against `cwd`; `cwd` itself without one. `None` for a line that
/// evaluates no project of the workspace (`--file`'s program has its own,
/// in the SDK's folder; `fsi` has none).
pub fn target(args: &[String], cwd: &Path) -> Option<PathBuf> {
    let verb = args.first()?.as_str();
    if !matches!(
        verb,
        "build" | "run" | "test" | "watch" | "clean" | "pack" | "publish" | "msbuild" | "list"
    ) || args.iter().any(|a| a == "--file")
    {
        return None;
    }
    let against = |p: &str| {
        let p = Path::new(p);
        if p.is_absolute() {
            p.to_path_buf()
        } else {
            cwd.join(p)
        }
    };
    let own = args.iter().take_while(|a| *a != "--");
    let mut value = false;
    let mut first = None;
    for (ix, arg) in own.enumerate().skip(1) {
        if value {
            value = false;
            if matches!(args[ix - 1].as_str(), "--project" | "--solution") {
                return Some(against(arg));
            }
            continue;
        }
        if matches!(arg.as_str(), "--project" | "--solution") || VALUES.contains(&arg.as_str()) {
            value = true;
        } else if verb == "list" && matches!(arg.as_str(), "package" | "reference") {
            // `dotnet list [<target>] package`: the word after the target.
            break;
        } else if !arg.starts_with('-') && first.is_none() {
            first = Some(against(arg));
        }
    }
    // `dotnet run` and `dotnet watch` take no path of their own: a bare
    // word there is the program's.
    match verb {
        "run" | "watch" => Some(cwd.to_path_buf()),
        _ => Some(first.unwrap_or_else(|| cwd.to_path_buf())),
    }
}

/// The variable a `dotnet` command line started in `cwd` gets beside
/// WEEP's .NET environment: the resolver's switch, for a line that says
/// `--no-restore` (or cleans, or only evaluates) while a project it stands
/// for names an SDK that is on this machine nowhere. `None` otherwise: a
/// restore keeps the resolver, as a line of a project whose SDKs are all
/// here does.
pub fn guard(args: &[String], cwd: &Path) -> Option<(String, String)> {
    let verb = args.first()?.as_str();
    let never_restores =
        args.iter().any(|a| a == "--no-restore") || matches!(verb, "clean" | "msbuild");
    if !never_restores {
        return None;
    }
    let target = target(args, cwd)?;
    let install = weep_toolchain::dotnet::environment_at(cwd)
        .into_iter()
        .find(|(name, _)| name == "DOTNET_ROOT")
        .and_then(|(_, root)| root)
        .map(PathBuf::from);
    let packages = packages_folder();
    projects_of(&target)
        .iter()
        .any(|p| !missing(p, install.as_deref(), packages.as_deref()).is_empty())
        .then(|| (SWITCH.0.to_string(), SWITCH.1.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn args(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn the_sdks_a_file_names() {
        let text = r#"<Project Sdk="Microsoft.NET.Sdk; Aspire.AppHost.Sdk/13.0.0">
  <Sdk Name="Example.Build" Version="2.1.0" />
  <Sdk Name="Example.Pinned" />
  <!-- <Sdk Name="Commented.Out" /> -->
  <Import Project="Sdk.props" Sdk="Example.Imported" Version="1.0.0" />
  <Import Project="other.props" />
  <Sdk Name="example.build" Version="9" />
</Project>"#;
        let found = named(text);
        let rows: Vec<(&str, Option<&str>)> = found
            .iter()
            .map(|(n, v)| (n.as_str(), v.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("Microsoft.NET.Sdk", None),
                ("Aspire.AppHost.Sdk", Some("13.0.0")),
                ("Example.Build", Some("2.1.0")),
                ("Example.Pinned", None),
                ("Example.Imported", Some("1.0.0")),
            ]
        );
        assert!(named("<Project>\n</Project>").is_empty());
        assert!(named("not xml at all").is_empty());
    }

    #[test]
    fn an_sdk_is_missing_until_the_install_or_the_packages_folder_has_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let install = root.join("dotnet");
        std::fs::create_dir_all(install.join("sdk/10.0.404/Sdks/Microsoft.NET.Sdk")).unwrap();
        std::fs::create_dir_all(install.join("sdk/10.0.404/Sdks/Microsoft.NET.Sdk.Web")).unwrap();
        let packages = root.join("packages");
        std::fs::create_dir_all(&packages).unwrap();
        let project = root.join("w/src/App/App.csproj");
        write(
            &project,
            r#"<Project Sdk="Microsoft.NET.Sdk.Web"><Sdk Name="Example.Build" Version="2.1.0" /></Project>"#,
        );
        write(
            &root.join("w/Directory.Build.props"),
            r#"<Project><Sdk Name="Example.Pinned" /></Project>"#,
        );
        write(
            &root.join("w/global.json"),
            r#"{"sdk": {"version": "10.0.100"}, "msbuild-sdks": {"Example.Pinned": "3.0.0"}}"#,
        );
        let missing_now = || missing(&project, Some(&install), Some(&packages));
        assert_eq!(missing_now(), ["Example.Build", "Example.Pinned"]);
        // Another version of one is not the one asked for.
        std::fs::create_dir_all(packages.join("example.build/2.0.0")).unwrap();
        std::fs::create_dir_all(packages.join("example.pinned/3.0.0")).unwrap();
        assert_eq!(missing_now(), ["Example.Build"]);
        std::fs::create_dir_all(packages.join("example.build/2.1.0")).unwrap();
        assert!(missing_now().is_empty());
        // No packages folder known: whatever is not the install's is missing.
        assert_eq!(
            missing(&project, Some(&install), None),
            ["Example.Build", "Example.Pinned"]
        );
        // No install known: the SDK's own family is taken as there.
        assert_eq!(missing(&project, None, Some(&packages)), [] as [&str; 0]);
        // A plain project names nothing to fetch.
        let plain = root.join("w/src/Lib/Lib.csproj");
        write(&plain, r#"<Project Sdk="Microsoft.NET.Sdk"></Project>"#);
        std::fs::remove_file(root.join("w/Directory.Build.props")).unwrap();
        assert!(missing(&plain, Some(&install), Some(&packages)).is_empty());
    }

    #[test]
    fn what_a_command_line_builds() {
        let cwd = Path::new("/w/src/App");
        let of = |words: &[&str]| target(&args(words), cwd);
        assert_eq!(
            of(&[
                "run",
                "--project",
                "/w/src/App/App.csproj",
                "--no-restore",
                "--",
                "x.csproj"
            ]),
            Some(PathBuf::from("/w/src/App/App.csproj"))
        );
        assert_eq!(
            of(&["build", "../../Demo.sln", "--no-restore", "-c", "Release"]),
            Some(PathBuf::from("/w/src/App/../../Demo.sln"))
        );
        assert_eq!(
            of(&["test", "--no-restore", "--filter", "Name=x"]),
            Some(cwd.to_path_buf())
        );
        assert_eq!(
            of(&["test", "--framework", "net10.0", "T.csproj"]),
            Some(cwd.join("T.csproj"))
        );
        assert_eq!(of(&["run", "--no-restore"]), Some(cwd.to_path_buf()));
        assert_eq!(of(&["run", "--file", "a.cs", "--no-restore"]), None);
        assert_eq!(of(&["fsi", "s.fsx"]), None);
        assert_eq!(of(&["restore", "App.csproj"]), None);
        // The packages' check (rung 6) evaluates its target too.
        assert_eq!(
            of(&[
                "list",
                "/w/Demo.sln",
                "package",
                "--outdated",
                "--no-restore"
            ]),
            Some(PathBuf::from("/w/Demo.sln"))
        );
        assert_eq!(
            of(&["list", "package", "--vulnerable"]),
            Some(cwd.to_path_buf())
        );
        assert_eq!(of(&[]), None);
    }

    #[test]
    fn the_switch_is_for_a_line_that_could_only_fetch() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(
            &root.join("A/A.csproj"),
            r#"<Project Sdk="Example.Never.Published.Sdk/1.0.0"></Project>"#,
        );
        write(
            &root.join("B/B.csproj"),
            r#"<Project Sdk="Microsoft.NET.Sdk"></Project>"#,
        );
        write(
            &root.join("All.slnx"),
            r#"<Solution><Project Path="A/A.csproj" /><Project Path="B/B.csproj" /></Solution>"#,
        );
        write(
            &root.join("Good.slnx"),
            r#"<Solution><Project Path="B/B.csproj" /></Solution>"#,
        );
        let a = root.join("A/A.csproj").display().to_string();
        let on = Some((
            "MSBUILDDISABLENUGETSDKRESOLVER".to_string(),
            "1".to_string(),
        ));
        assert_eq!(guard(&args(&["build", &a, "--no-restore"]), root), on);
        assert_eq!(
            guard(&args(&["run", "--project", &a, "--no-restore"]), root),
            on
        );
        assert_eq!(
            guard(&args(&["build", "All.slnx", "--no-restore"]), root),
            on
        );
        assert_eq!(guard(&args(&["clean", "All.slnx"]), root), on);
        assert_eq!(guard(&args(&["test", "--no-restore"]), &root.join("A")), on);
        // The user's restore, and a build that may restore, keep the resolver.
        assert_eq!(guard(&args(&["restore", &a]), root), None);
        assert_eq!(guard(&args(&["build", &a]), root), None);
        // Nothing to fetch: nothing set.
        assert_eq!(
            guard(&args(&["build", "Good.slnx", "--no-restore"]), root),
            None
        );
        assert_eq!(
            guard(&args(&["build", "--no-restore"]), &root.join("B")),
            None
        );
    }

    /// Windows: with no `NUGET_PACKAGES` the packages folder is under
    /// `%USERPROFILE%`, also where a shell set a `HOME` of its own.
    #[cfg(windows)]
    #[test]
    fn the_windows_packages_folder_is_the_profiles() {
        if std::env::var_os("NUGET_PACKAGES").is_some_and(|v| !v.is_empty()) {
            assert_eq!(
                packages_folder(),
                std::env::var_os("NUGET_PACKAGES").map(PathBuf::from)
            );
            return;
        }
        let profile = std::env::var_os("USERPROFILE").unwrap();
        assert_eq!(
            packages_folder(),
            Some(PathBuf::from(profile).join(".nuget").join("packages"))
        );
    }

    #[cfg(not(windows))]
    #[test]
    fn the_packages_folder_follows_dotnets_own_home() {
        let at = |vars: &[(&str, &str)]| {
            packages_folder_from(|name| {
                vars.iter()
                    .find(|(k, _)| *k == name)
                    .map(|(_, v)| std::ffi::OsString::from(v))
            })
        };
        let own = ("NUGET_PACKAGES", "/p");
        let (cli, home) = (("DOTNET_CLI_HOME", "/c"), ("HOME", "/h"));
        assert_eq!(at(&[own, cli, home]), Some("/p".into()));
        assert_eq!(at(&[cli, home]), Some("/c/.nuget/packages".into()));
        assert_eq!(at(&[home]), Some("/h/.nuget/packages".into()));
    }
}
