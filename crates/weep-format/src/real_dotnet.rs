//! Against the real CSharpier (the C# and F# pack's rung 1, decision 5),
//! both ways a project has it: a `.csharpierrc.json` beside the
//! `csharpier` on `PATH`, and a local tool its manifest lists, restored
//! from the package nixpkgs' CSharpier carries (a folder source, no
//! network) into a scratch NuGet folder and run as `dotnet tool run`.
//! `nix-shell -p csharpier dotnet-sdk_10` supplies both; skipped with a
//! message without them. The SDK's folders are a scratch home's.

use crate::find::{dotnet_local_tool, find, Lookup};
use crate::run::{run, Cancel, FailureKind, Outcome, Request};
use crate::{minimal_edits, Found};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;
use weep_lang::formatters::{formatter, Cli, Mode};

const UGLY: &str = "class A{void f(){int x=1; int yyyyyy=2;}}\n";

fn csharpier() -> &'static Cli {
    formatter("csharpier").unwrap().cli().unwrap()
}

fn on_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// Runs the found CSharpier on `text` as the file `file`, with `more`
/// variables after the row's.
fn format(found: &Found, file: &Path, text: &str, more: Vec<(OsString, OsString)>) -> Outcome {
    let request = Request::new(
        csharpier(),
        found,
        None,
        file,
        text.into(),
        None,
        Duration::from_secs(30),
    )
    .unwrap()
    .with_env(more);
    run(&request, &Cancel::default())
}

#[test]
fn csharpier_beside_its_configuration_formats_unsaved_text() {
    if on_path("csharpier").is_none() {
        eprintln!("skipped: no csharpier on PATH (nix-shell -p csharpier)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let file = root.join("src").join("A.cs");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // Not the project's yet: nothing runs under Auto.
    assert_eq!(find(csharpier(), &file, None, Mode::Auto), Lookup::NotHere);
    std::fs::write(root.join(".csharpierrc.json"), r#"{"printWidth": 20}"#).unwrap();
    std::fs::write(root.join(".csharpierignore"), "src/Generated.cs\n").unwrap();
    let Lookup::Found(found) = find(csharpier(), &file, None, Mode::Auto) else {
        panic!("CSharpier not found beside its configuration");
    };
    assert_eq!(found.project.as_deref(), Some(root.as_path()));
    let Outcome::Text(new) = format(&found, &file, UGLY, Vec::new()) else {
        panic!("no text");
    };
    // Its configuration, found from the path given, was read.
    assert_eq!(
        new,
        "class A\n{\n    void f()\n    {\n        int x = 1;\n        int yyyyyy =\n            2;\n    }\n}\n"
    );
    let edits = minimal_edits(UGLY, &new);
    assert!(!edits.is_empty());
    // Formatted text is left as it is.
    let Outcome::Text(again) = format(&found, &file, &new, Vec::new()) else {
        panic!("no text");
    };
    assert!(minimal_edits(&new, &again).is_empty());
    // A file its ignore file names: nothing printed, the text unchanged.
    let ignored = root.join("src").join("Generated.cs");
    assert_eq!(
        format(&found, &ignored, UGLY, Vec::new()),
        Outcome::Unchanged
    );
    // A syntax error: a failure with the compiler's words.
    match format(&found, &file, "class A{void f({}}\n", Vec::new()) {
        Outcome::Failed(f) => {
            assert_eq!(f.kind, FailureKind::Error);
            assert!(f.message.contains("CS1026"), "{}", f.message);
        }
        other => panic!("{other:?}"),
    }
}

/// The `.nupkg` nixpkgs' CSharpier was built from, in the folder of the
/// tool it installed: a package source of one package.
fn nixpkgs_package_folder() -> Option<PathBuf> {
    let program = std::fs::canonicalize(on_path("csharpier")?).ok()?;
    let store = program
        .parent()?
        .parent()?
        .join("lib/csharpier/.store/csharpier");
    for version in std::fs::read_dir(&store).ok()?.flatten() {
        let inner = version.path().join("csharpier");
        for folder in std::fs::read_dir(&inner).ok()?.flatten() {
            let has = std::fs::read_dir(folder.path())
                .ok()?
                .flatten()
                .any(|e| e.file_name().to_string_lossy().ends_with(".nupkg"));
            if has {
                return Some(folder.path());
            }
        }
    }
    None
}

#[test]
fn csharpier_as_the_projects_local_tool_runs_through_dotnet_tool_run() {
    let Some(dotnet) = on_path("dotnet") else {
        eprintln!("skipped: no dotnet on PATH (nix-shell -p dotnet-sdk_10)");
        return;
    };
    let Some(source) = nixpkgs_package_folder() else {
        eprintln!("skipped: no CSharpier package to restore from (nix-shell -p csharpier)");
        return;
    };
    let version = source.file_name().unwrap().to_string_lossy().to_string();
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let home = root.join("home");
    let packages = home.join("nuget");
    let project = root.join("repo");
    std::fs::create_dir_all(project.join(".config")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        project.join(".config").join("dotnet-tools.json"),
        format!(
            r#"{{"version": 1, "isRoot": true, "tools": {{"csharpier": {{"version": "{version}", "commands": ["csharpier"], "rollForward": false}}}}}}"#
        ),
    )
    .unwrap();
    std::fs::write(
        root.join("NuGet.Config"),
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration><packageSources><clear />\
             <add key=\"local\" value=\"{}\" /></packageSources></configuration>\n",
            source.display()
        ),
    )
    .unwrap();
    let scratch: Vec<(OsString, OsString)> = vec![
        ("HOME".into(), home.clone().into()),
        ("DOTNET_CLI_HOME".into(), home.clone().into()),
        ("NUGET_PACKAGES".into(), packages.clone().into()),
    ];
    let file = project.join("src").join("A.cs");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    // Listed and not restored: not run (WEEP never restores).
    assert_eq!(
        dotnet_local_tool(
            csharpier(),
            file.parent().unwrap(),
            std::slice::from_ref(&packages)
        ),
        None
    );

    // The project's own restore, as its user would run it.
    let mut restore = std::process::Command::new(&dotnet);
    weep_toolchain::dotnet::apply(&mut restore);
    let out = restore
        .args(["tool", "restore"])
        .current_dir(&project)
        .envs(scratch.iter().map(|(k, v)| (k, v)))
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stdout)
    );

    let mut found = dotnet_local_tool(
        csharpier(),
        file.parent().unwrap(),
        std::slice::from_ref(&packages),
    )
    .expect("the restored tool");
    assert_eq!(found.cwd, project);
    found.env = weep_toolchain::environment_of("dotnet");
    let Outcome::Text(new) = format(&found, &file, UGLY, scratch.clone()) else {
        panic!("no text");
    };
    assert!(new.starts_with("class A\n{\n    void f()\n"), "{new}");
}
