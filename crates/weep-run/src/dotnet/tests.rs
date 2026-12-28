//! The .NET rows: their command lines, the project a file is in, the rows
//! offered, the launch profiles; and, against the real SDK
//! (`nix-shell -p dotnet-sdk_10`), a console project, an F# project, an
//! F# script, a file-based program and a launch profile run as the app
//! runs them, in a temporary folder with no package source (an empty
//! `nuget.config`), restored offline first, and a run that wants a
//! restore said. Skipped without a `dotnet` on `PATH` or without a scratch
//! `DOTNET_CLI_HOME` (the SDK writes its first-run files there); give it
//! a scratch `HOME` and `NUGET_PACKAGES` and a short `TMPDIR` too.

use super::*;
use crate::{Event, Run};
use std::time::{Duration, Instant};

fn row(value: Value) -> RunConfig {
    serde_json::from_value(value).unwrap()
}

fn same(text: &str) -> String {
    text.to_string()
}

const EXE: &str = "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Exe</OutputType>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n</Project>\n";
const LIB: &str = "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n</Project>\n";

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn which_lines_restore() {
    let does = |line: &str| {
        let words: Vec<String> = line.split(' ').map(String::from).collect();
        restores(&words[0], &words[1..])
    };
    assert!(does("dotnet restore /w/App.csproj --nologo"));
    assert!(does("/opt/dotnet/dotnet build /w/App.sln"));
    assert!(does("dotnet run -- --no-restore"));
    assert!(!does("dotnet build /w/App.sln --no-restore"));
    assert!(!does("dotnet test --no-build"));
    assert!(!does("dotnet clean") && !does("dotnet") && !does("cargo build"));
}

/// A restore of one project is no restore of another; the one named is
/// restored when its own result came or was written anew.
#[test]
fn a_project_is_restored_when_its_own_result_is_there() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let app = root.join("App/App.csproj");
    let lib = root.join("Lib/Lib.csproj");
    let line = |target: &Path| vec!["restore".to_string(), target.display().to_string()];
    write(&app, EXE);
    write(&lib, LIB);
    assert_eq!(restore_result(&app), None);
    // The other project's restore.
    write(&root.join("Lib/obj/project.assets.json"), "{}");
    assert!(restored_since(&lib, None, &line(&lib), root));
    assert!(!restored_since(&app, None, &line(&lib), root));
    // Its own, by whatever command brought it (a solution's build).
    write(&root.join("App/obj/project.assets.json"), "{}");
    assert!(restored_since(
        &app,
        None,
        &line(&root.join("All.sln")),
        root
    ));
    // Named with an old result there: only a new one counts.
    let before = restore_result(&app);
    assert!(before.is_some());
    assert!(!restored_since(&app, before, &line(&lib), root));
    let file = std::fs::File::options()
        .write(true)
        .open(root.join("App/obj/project.assets.json"))
        .unwrap();
    file.set_modified(before.unwrap() + Duration::from_secs(5))
        .unwrap();
    assert!(restored_since(
        &app,
        before,
        &line(&root.join("All.sln")),
        root
    ));
    // The command that names it is believed, nothing new to write.
    assert!(restored_since(
        &app,
        restore_result(&app),
        &line(&app),
        root
    ));
    // The artifacts layout, and a place nobody here knows: the command that
    // names the project is believed.
    let far = root.join("src/Far/Far.csproj");
    write(&far, LIB);
    assert!(!restored_since(&far, None, &line(&app), root));
    assert!(restored_since(&far, None, &line(&far), root));
    let relative = vec!["build".to_string(), "Far.csproj".to_string()];
    assert!(restored_since(&far, None, &relative, far.parent().unwrap()));
    write(&root.join("artifacts/obj/Far/project.assets.json"), "{}");
    assert!(restored_since(
        &far,
        None,
        &line(&root.join("All.sln")),
        root
    ));
}

#[test]
fn rows_are_dotnet_command_lines_with_no_restore() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("App/App.csproj"), EXE);
    write(&root.join("s.fsx"), "printfn \"hi\"\n");
    write(&root.join("app.cs"), "System.Console.WriteLine(1);\n");
    let project = root.join("App/App.csproj").display().to_string();

    let line = row_line(
        &row(
            json!({"type": "dotnet", "name": "App", "projectPath": "App/App.csproj",
            "targetFramework": "net10.0", "args": "a 'b c'"}),
        ),
        root,
        &same,
    )
    .unwrap();
    assert_eq!(line.program, "dotnet");
    assert_eq!(
        line.args,
        [
            "run",
            "--project",
            &project,
            "--no-restore",
            "--no-launch-profile",
            "--framework",
            "net10.0",
            "--",
            "a",
            "b c"
        ]
    );
    assert_eq!(line.dir.as_deref(), Some(root.join("App").as_path()));

    let line = row_line(
        &row(json!({"type": "dotnet-launch-settings", "name": "p",
            "projectPath": "App/App.csproj", "profileName": "Hello"})),
        root,
        &same,
    )
    .unwrap();
    assert_eq!(
        line.args,
        [
            "run",
            "--project",
            &project,
            "--no-restore",
            "--launch-profile",
            "Hello"
        ]
    );

    let watch = |extra: Value| {
        let mut v =
            json!({"type": "weep.dotnet-watch", "name": "w", "projectPath": "App/App.csproj"});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        row_line(&row(v), root, &same).unwrap().args
    };
    // No Hot Reload armed unasked.
    assert_eq!(
        watch(json!({})),
        [
            "watch",
            "--project",
            &project,
            "--no-restore",
            "--no-hot-reload",
            "--no-launch-profile"
        ]
    );
    assert_eq!(
        watch(json!({"noHotReload": false, "profileName": "Hello", "args": ["x"]})),
        [
            "watch",
            "--project",
            &project,
            "--no-restore",
            "--non-interactive",
            "--launch-profile",
            "Hello",
            "--",
            "x"
        ]
    );

    let fsx = root.join("s.fsx").display().to_string();
    let line = row_line(
        &row(json!({"type": "weep.dotnet-fsi", "name": "s", "file": "s.fsx", "arguments": ["1", "2"]})),
        root,
        &same,
    )
    .unwrap();
    assert_eq!(line.args, ["fsi", &fsx, "1", "2"]);
    assert_eq!(line.dir.as_deref(), Some(root));
    let cs = root.join("app.cs").display().to_string();
    let line = row_line(
        &row(
            json!({"type": "weep.dotnet-file", "name": "app", "file": "app.cs", "arguments": "z"}),
        ),
        root,
        &same,
    )
    .unwrap();
    assert_eq!(line.args, ["run", "--file", &cs, "--no-restore", "--", "z"]);

    // What is missing is said.
    let err = |v: Value| row_line(&row(v), root, &same).unwrap_err();
    assert!(err(json!({"type": "dotnet", "name": "n"})).contains("names no projectPath"));
    assert!(
        err(json!({"type": "dotnet", "name": "n", "projectPath": "No/No.csproj"}))
            .contains("is not there")
    );
    assert!(err(json!({"type": "weep.dotnet-fsi", "name": "n"})).contains("names no file"));

    // The whole row, as the app asks for it: .NET's environment, the row's
    // own variables winning, in the project's folder.
    let command = row(
        json!({"type": "dotnet", "name": "App", "projectPath": "App/App.csproj",
        "environment": {"DOTNET_NOLOGO": "0", "MINE": "1"}}),
    )
    .command(root, None)
    .unwrap();
    assert_eq!(command.cwd, root.join("App"));
    let get = |k: &str| {
        command
            .env
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.as_str())
    };
    assert_eq!(get("DOTNET_CLI_TELEMETRY_OPTOUT"), Some("1"));
    assert_eq!(get("DOTNET_NOLOGO"), Some("0"));
    assert_eq!(get("MINE"), Some("1"));
    assert_eq!(
        command
            .env
            .iter()
            .filter(|(n, _)| n == "DOTNET_NOLOGO")
            .count(),
        1
    );
}

#[test]
fn fleets_args_may_be_one_string_of_words() {
    let file = crate::RunFile::parse(
        r#"{"configurations": [{"type": "dotnet", "name": "a", "args": "x  \"y z\""},
            {"type": "command", "name": "b", "program": "p", "args": ["1"]}]}"#,
    )
    .unwrap();
    assert_eq!(file.configurations[0].args, ["x", "y z"]);
    assert_eq!(file.configurations[1].args, ["1"]);
}

#[test]
fn launch_profiles_are_checked_before_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("App/App.csproj"), EXE);
    write(
        &root.join("App/Properties/launchSettings.json"),
        r#"{"profiles": {"Web": {"commandName": "Project"}, "IIS Express": {"commandName": "IISExpress"}}}"#,
    );
    let run = |name: &str| {
        row_line(
            &row(json!({"type": "dotnet-launch-settings", "name": name,
                "projectPath": "App/App.csproj", "profileName": name})),
            root,
            &same,
        )
    };
    assert!(run("Web").is_ok());
    assert!(run("IIS Express")
        .unwrap_err()
        .contains("'Project' profiles only"));
    assert!(run("None").unwrap_err().contains("has no profile 'None'"));
}

#[test]
fn a_projects_output_type_is_read_as_text() {
    assert!(is_executable(EXE));
    assert!(is_executable("<OutputType> WinExe </OutputType>"));
    assert!(!is_executable(LIB));
    assert!(!is_executable("<OutputType>Library</OutputType>"));
    assert_eq!(framework_to_name(EXE), None);
    assert_eq!(
        framework_to_name("<TargetFrameworks>net8.0;net10.0</TargetFrameworks>").as_deref(),
        Some("net8.0")
    );
    assert_eq!(
        framework_to_name("<TargetFrameworks>net8.0</TargetFrameworks>"),
        None
    );
}

#[test]
fn a_file_runs_its_nearest_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("App/App.csproj"), EXE);
    write(&root.join("App/Sub/Deep.cs"), "");
    write(&root.join("Lib/Lib.csproj"), LIB);
    write(&root.join("Lib/Main.cs"), "");
    write(&root.join("loose.cs"), "");
    write(&root.join("s.fsx"), "");
    // Two projects in one folder: the one that names the file wins, else
    // the file's language's, else the folder's name, else the first.
    write(
        &root.join("Two/A.fsproj"),
        "<Compile Include=\"Program.fs\" />",
    );
    write(&root.join("Two/Two.fsproj"), EXE);
    write(&root.join("Two/Program.fs"), "");
    write(&root.join("Two/Other.fs"), "");
    write(&root.join("Mixed/Mixed.csproj"), EXE);
    write(&root.join("Mixed/M.fsproj"), EXE);
    write(&root.join("Mixed/M.fs"), "");

    assert_eq!(
        project_of(&root.join("App/Sub/Deep.cs"), root),
        Some(root.join("App/App.csproj"))
    );
    assert_eq!(project_of(&root.join("loose.cs"), root), None);
    assert_eq!(
        project_of(&root.join("Two/Program.fs"), root),
        Some(root.join("Two/A.fsproj"))
    );
    assert_eq!(
        project_of(&root.join("Two/Other.fs"), root),
        Some(root.join("Two/Two.fsproj"))
    );
    assert_eq!(
        project_of(&root.join("Mixed/M.fs"), root),
        Some(root.join("Mixed/M.fsproj"))
    );

    let launch = |p: &str| launch_of(&root.join(p), root);
    assert_eq!(
        launch("App/Sub/Deep.cs"),
        Some(json!({"type": "dotnet", "name": "App", "projectPath": "App/App.csproj"}))
    );
    // A library's `Main` is no program.
    assert_eq!(launch("Lib/Main.cs"), None);
    assert_eq!(
        launch("loose.cs"),
        Some(json!({"type": "weep.dotnet-file", "name": "loose", "file": "loose.cs"}))
    );
    assert_eq!(
        launch("s.fsx"),
        Some(json!({"type": "weep.dotnet-fsi", "name": "s", "file": "s.fsx"}))
    );
}

#[test]
fn rows_are_offered_for_executable_projects_not_yet_run() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("src/App/App.csproj"), EXE);
    write(&root.join("src/Lib/Lib.csproj"), LIB);
    write(&root.join("tools/App/App.fsproj"), EXE);
    write(
        &root.join("Multi/Multi.csproj"),
        "<OutputType>Exe</OutputType><TargetFrameworks>net8.0;net10.0</TargetFrameworks>",
    );
    write(&root.join("src/App/obj/X.csproj"), EXE);
    let files = [
        "src/App/App.csproj",
        "src/Lib/Lib.csproj",
        "tools/App/App.fsproj",
        "Multi/Multi.csproj",
        "src/App/obj/X.csproj",
        "src/App/Program.cs",
    ];
    let offered = offered_rows(root, &files, &[]);
    let shown: Vec<(&str, &str)> = offered
        .iter()
        .map(|r| (r.name.as_str(), r.rest["projectPath"].as_str().unwrap()))
        .collect();
    assert_eq!(
        shown,
        [
            ("Multi", "Multi/Multi.csproj"),
            ("src/App/App.csproj", "src/App/App.csproj"),
            ("tools/App/App.fsproj", "tools/App/App.fsproj"),
        ]
    );
    assert_eq!(offered[0].rest["targetFramework"], "net8.0");
    assert!(offered
        .iter()
        .all(|r| r.kind == "dotnet" && r.line.is_none()));
    // A project run.json already runs, or a name it already has, is not offered again.
    let existing = [
        row(json!({"type": "dotnet", "name": "mine", "projectPath": "./src/App/App.csproj"})),
        row(json!({"type": "command", "name": "Multi", "program": "x"})),
    ];
    let offered = offered_rows(root, &files, &existing);
    let names: Vec<&str> = offered.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["tools/App/App.fsproj"]);
}

const XUNIT: &str = "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup><ItemGroup><PackageReference Include=\"Microsoft.NET.Test.Sdk\" Version=\"18.13.0\" /><PackageReference Include='xunit' Version='2.9.3' /></ItemGroup></Project>";

#[test]
fn test_projects_are_read_as_text() {
    assert!(is_test_project(XUNIT));
    assert_eq!(
        package_references(XUNIT),
        ["microsoft.net.test.sdk", "xunit"]
    );
    assert!(is_test_project("<IsTestProject>true</IsTestProject>"));
    assert!(is_test_project("<Project Sdk=\"MSTest.Sdk/4.0.0\" />"));
    assert!(is_test_project(
        "<PackageReference Include=\"NUnit\" Version=\"5.0.0\" />"
    ));
    assert!(!is_test_project(EXE));
    assert!(!is_test_project(
        "<PackageReference Include=\"xunit.assert\" Version=\"2.9.3\" />"
    ));
    // Microsoft.Testing.Platform's, and why.
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("X/X.csproj"), XUNIT);
    write(
        &root.join("V3/V3.csproj"),
        "<PackageReference Include=\"xunit.v3\" Version=\"4.0.4\" />",
    );
    write(
        &root.join("M/M.csproj"),
        "<PropertyGroup><EnableMSTestRunner>true</EnableMSTestRunner></PropertyGroup>",
    );
    assert_eq!(testing_platform(&root.join("X/X.csproj")), None);
    assert_eq!(
        testing_platform(&root.join("V3/V3.csproj")).as_deref(),
        Some("it references xunit.v3")
    );
    assert_eq!(
        testing_platform(&root.join("M/M.csproj")).as_deref(),
        Some("it sets EnableMSTestRunner")
    );
    write(
        &root.join("global.json"),
        r#"{"sdk": {"version": "10.0.100"}, "test": {"runner": "Microsoft.Testing.Platform"}}"#,
    );
    assert!(global_json_testing_platform(&root.join("X")));
    assert_eq!(
        testing_platform(&root.join("X/X.csproj")).as_deref(),
        Some("its global.json asks for Microsoft.Testing.Platform")
    );
}

#[test]
fn fleets_test_rows_are_dotnet_test_with_their_filter() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("T/T.csproj"), XUNIT);
    write(&root.join("All.sln"), "");
    let line = |value: Value| test_line(&row(value), root, &same);
    let p = root.join("T/T.csproj").display().to_string();
    let l = line(json!({"type": TEST, "name": "T", "path": "T/T.csproj", "targetFramework": "net10.0", "args": ["-v", "q"]})).unwrap();
    assert_eq!(
        l.args,
        [
            "test",
            &p,
            "--no-restore",
            "--framework",
            "net10.0",
            "-v",
            "q"
        ]
    );
    assert_eq!(l.dir, Some(root.join("T")));
    // No path: the root.
    let l = line(json!({"type": TEST, "name": "all"})).unwrap();
    assert_eq!(
        (l.args, l.dir),
        (
            vec!["test".to_string(), "--no-restore".into()],
            Some(root.to_path_buf())
        )
    );
    let filter = |value: Value| {
        let args = line(value).unwrap().args;
        let at = args.iter().position(|a| a == "--filter").unwrap();
        args[at + 1].clone()
    };
    assert_eq!(
        filter(
            json!({"type": TEST, "name": "one", "path": "T/T.csproj", "testId": "Demo.T.Even(1,2)"})
        ),
        r"FullyQualifiedName=Demo.T.Even\(1,2\)"
    );
    assert_eq!(
        filter(json!({"type": TEST, "name": "ns", "path": "T/T.csproj", "namespace": "Demo.T"})),
        "FullyQualifiedName~Demo.T.|FullyQualifiedName~Demo.T+"
    );
    assert_eq!(
        filter(json!({"type": TEST, "name": "c", "category": "Slow", "namespace": "Demo"})),
        "(FullyQualifiedName~Demo.|FullyQualifiedName~Demo+)&(TestCategory=Slow|Category=Slow)"
    );
    assert_eq!(
        filter(
            json!({"type": TEST, "name": "i", "path": "T/T.csproj", "items": [{"namespace": "A"}, {"path": "T/T.csproj", "category": "B"}]})
        ),
        "FullyQualifiedName~A.|FullyQualifiedName~A+|TestCategory=B|Category=B"
    );
    let err = line(json!({"type": TEST, "name": "i", "path": "T/T.csproj", "items": [{"path": "U/U.csproj", "namespace": "A"}]})).unwrap_err();
    assert!(err.contains("one path a row"), "{err}");
    let err = line(json!({"type": TEST, "name": "gone", "path": "U/U.csproj"})).unwrap_err();
    assert!(err.contains("is not there"), "{err}");
    // A run.json row resolves to it, with .NET's environment.
    let command = row(json!({"type": TEST, "name": "T", "path": "T/T.csproj"}))
        .command(root, None)
        .unwrap();
    assert_eq!(command.program, "dotnet");
    assert_eq!(command.cwd, root.join("T"));
    assert!(command
        .env
        .iter()
        .any(|(k, _)| k == "DOTNET_CLI_TELEMETRY_OPTOUT"));
    // On Microsoft.Testing.Platform (global.json): `--project` or
    // `--solution`, and no VSTest filter.
    write(
        &root.join("global.json"),
        r#"{"test": {"runner": "Microsoft.Testing.Platform"}}"#,
    );
    let l = line(json!({"type": TEST, "name": "T", "path": "T/T.csproj"})).unwrap();
    assert_eq!(l.args, ["test", "--project", &p, "--no-restore"]);
    let l = line(json!({"type": TEST, "name": "All", "path": "All.sln"})).unwrap();
    assert_eq!(l.args[1], "--solution");
    let err = line(json!({"type": TEST, "name": "one", "path": "T/T.csproj", "testId": "A.B"}))
        .unwrap_err();
    assert!(err.contains("Microsoft.Testing.Platform"), "{err}");
}

#[test]
fn test_rows_are_offered_for_test_projects_vstest_runs() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("tests/Unit/Unit.csproj"), XUNIT);
    write(&root.join("tests/Fs/Fs.fsproj"), XUNIT);
    write(
        &root.join("tests/V3/V3.csproj"),
        "<OutputType>Exe</OutputType><PackageReference Include=\"xunit.v3\" Version=\"4.0.4\" />",
    );
    write(&root.join("src/App/App.csproj"), EXE);
    let files = [
        "tests/Unit/Unit.csproj",
        "tests/Fs/Fs.fsproj",
        "tests/V3/V3.csproj",
        "src/App/App.csproj",
    ];
    let offered = offered_test_rows(root, &files, &[]);
    let shown: Vec<(&str, &str, &str)> = offered
        .iter()
        .map(|r| {
            (
                r.kind.as_str(),
                r.name.as_str(),
                r.rest["path"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            (TEST, "Fs", "tests/Fs/Fs.fsproj"),
            (TEST, "Unit", "tests/Unit/Unit.csproj"),
        ]
    );
    // A test project (xUnit v3's is an executable) is no run row.
    let runs = offered_rows(root, &files, &[]);
    let names: Vec<&str> = runs.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["App"]);
    let existing = [row(
        json!({"type": TEST, "name": "mine", "path": "./tests/Unit/Unit.csproj"}),
    )];
    let names: Vec<String> = offered_test_rows(root, &files, &existing)
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(names, ["Fs"]);
}

#[test]
fn the_testing_platforms_refusal_is_said() {
    let line = "/n/Microsoft.Testing.Platform.MSBuild.targets(395,5): error : Testing with VSTest target is no longer supported by Microsoft.Testing.Platform on .NET 10 SDK and later. If you use dotnet test, you should opt-in to the new dotnet test experience. For more information, see https://aka.ms/dotnet-test-mtp-error [/w/V3/V3.csproj]";
    let words = testing_platform_words(line).unwrap();
    assert!(words.starts_with("/w/V3/V3.csproj runs its tests on Microsoft.Testing.Platform"));
    assert!(words.ends_with("WEEP's Tests tool does not read those runs yet"));
    assert_eq!(testing_platform_words("error CS1002: ; expected"), None);
}

#[test]
fn launch_settings_profiles_are_places_in_their_file() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(&root.join("App/App.csproj"), EXE);
    let text = "{\n  \"$schema\": \"x\",\n  \"profiles\": {\n    \"Hello\": {\n      \"commandName\": \"Project\",\n      \"environmentVariables\": {\"A\": \"1\"}\n    },\n    \"IIS\": { \"commandName\": \"IISExpress\" },\n    \"Two \\\"q\\\"\": { \"commandName\": \"Project\" }\n  },\n  \"iisSettings\": {\"x\": {}}\n}\n";
    let path = root.join("App/Properties/launchSettings.json");
    assert!(is_launch_settings(&path));
    assert!(!is_launch_settings(&root.join("launchSettings.json")));
    let all = profiles(text);
    let names: Vec<&str> = all.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Hello", "IIS", "Two \"q\""]);
    let chars: Vec<char> = text.chars().collect();
    let at = |r: &Range<usize>| chars[r.clone()].iter().collect::<String>();
    assert_eq!(at(&all[0].name_range), "Hello");
    let places = launch_places(&path, root, text);
    assert_eq!(places.len(), 2);
    assert_eq!(at(&places[0].0), "Hello");
    assert_eq!(
        places[0].1,
        json!({"type": "dotnet-launch-settings", "name": "Hello",
            "projectPath": "App/App.csproj", "profileName": "Hello"})
    );
    assert_eq!(places[1].1["profileName"], "Two \"q\"");
    assert!(profiles("{ not json").is_empty());
}

#[test]
fn a_run_wanting_a_restore_is_said() {
    let line = "/sdk/Microsoft.PackageDependencyResolution.targets(266,5): error NETSDK1004: Assets file '/w/App/obj/project.assets.json' not found. Run a NuGet package restore to generate this file. [/w/App/App.csproj]";
    let words = restore_words(line, &[]).unwrap();
    assert!(
        words.starts_with("/w/App/App.csproj is not restored"),
        "{words}"
    );
    assert!(words.contains("dotnet restore /w/App/App.csproj"));
    let file = "error NETSDK1004: Assets file '/h/.local/share/dotnet/runfile/app-1/obj/project.assets.json' not found.";
    let args: Vec<String> = ["run", "--file", "/w/app.cs", "--no-restore"]
        .map(String::from)
        .to_vec();
    assert!(restore_words(file, &args)
        .unwrap()
        .contains("dotnet restore /w/app.cs"));
    assert_eq!(restore_words("Build succeeded.", &args), None);
}

// ---- against the real SDK -------------------------------------------------------

/// Runs `command` to its end: its lines, standard error's too, and its
/// exit code.
fn run_to_end(command: &crate::Command) -> (Vec<String>, Option<i32>) {
    let mut run = Run::spawn(command, || {}).expect("dotnet starts");
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut lines = Vec::new();
    loop {
        for event in run.poll() {
            match event {
                Event::Line(l) | Event::Stderr(l) => lines.push(l),
                Event::Exited(code) => return (lines, code),
            }
        }
        assert!(Instant::now() < deadline, "no end: {lines:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// No package source: a restore finds nothing on the network, and the
/// fixtures need no package (FSharp.Core comes from the SDK's own folder).
const NUGET_CONFIG: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n  <packageSources>\n    <clear />\n  </packageSources>\n</configuration>\n";

/// The SDK on `PATH`, when the run is set up for it.
fn real_sdk() -> Option<PathBuf> {
    let dotnet = weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref());
    if dotnet.is_none() {
        eprintln!("skipped: no dotnet on PATH (nix-shell -p dotnet-sdk_10)");
        return None;
    }
    if std::env::var_os("DOTNET_CLI_HOME").is_none() {
        eprintln!("skipped: set a scratch DOTNET_CLI_HOME, HOME and NUGET_PACKAGES to run against the SDK");
        return None;
    }
    dotnet
}

fn restore(dotnet: &Path, root: &Path, what: &str) {
    let out = std::process::Command::new(dotnet)
        .args(["restore", what])
        .current_dir(root)
        .envs(environment(root))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "the offline restore of {what} failed: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

#[test]
fn the_real_sdk_runs_each_type() {
    let Some(dotnet) = real_sdk() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = resolved(dir.path());
    let root = root.as_path();
    write(&root.join("nuget.config"), NUGET_CONFIG);
    write(&root.join("Cs/Cs.csproj"), EXE);
    write(
        &root.join("Cs/Program.cs"),
        "System.Console.WriteLine($\"cs [{string.Join(\",\", args)}] WHO={System.Environment.GetEnvironmentVariable(\"WHO\")} ROOT={System.Environment.GetEnvironmentVariable(\"DOTNET_ROOT\")}\");\n",
    );
    write(
        &root.join("Cs/Properties/launchSettings.json"),
        r#"{"profiles": {"Hello": {"commandName": "Project", "commandLineArgs": "one two", "environmentVariables": {"WHO": "profile"}}}}"#,
    );
    write(
        &root.join("Fs/Fs.fsproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Exe</OutputType>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n  <ItemGroup><Compile Include=\"Program.fs\" /></ItemGroup>\n</Project>\n",
    );
    write(
        &root.join("Fs/Program.fs"),
        "[<EntryPoint>]\nlet main argv =\n    printfn \"fs %s\" (String.concat \",\" argv)\n    0\n",
    );
    write(
        &root.join("s.fsx"),
        "printfn \"fsx %s\" (String.concat \",\" fsi.CommandLineArgs.[1..])\n",
    );
    // Native AOT off: with it (a file program's default) SDK 11's restore
    // asks for the ILCompiler and the runtime packs, which an offline
    // restore has nowhere (seen, 11.0.101 on Windows 11, NU1100).
    write(
        &root.join("app.cs"),
        "#:property PublishAot=false\nSystem.Console.WriteLine(\"file \" + string.Join(\",\", args));\n",
    );

    let start = |value: Value| {
        let command = row(value).command(root, None).unwrap();
        run_to_end(&command)
    };
    let says = |(lines, code): (Vec<String>, Option<i32>), text: &str| {
        assert_eq!(code, Some(0), "{lines:?}");
        assert!(
            lines.iter().any(|l| l.contains(text)),
            "{text} not in {lines:?}"
        );
    };

    // Before a restore: the run fails, and WEEP says why and what restores it.
    let (lines, code) =
        start(json!({"type": "dotnet", "name": "Cs", "projectPath": "Cs/Cs.csproj"}));
    assert_ne!(code, Some(0));
    let words = lines
        .iter()
        .find_map(|l| restore_words(l, &[]))
        .expect("NETSDK1004 said");
    assert!(
        words.contains("dotnet restore") && words.contains("Cs.csproj"),
        "{words}"
    );
    assert!(
        !root.join("Cs/obj/project.assets.json").exists(),
        "WEEP restored"
    );

    restore(&dotnet, root, "Cs/Cs.csproj");
    restore(&dotnet, root, "Fs/Fs.fsproj");

    says(
        start(
            json!({"type": "dotnet", "name": "Cs", "projectPath": "Cs/Cs.csproj", "args": "a b"}),
        ),
        // No launch profile applied to a project's row.
        "cs [a,b] WHO=",
    );
    says(
        start(json!({"type": "dotnet-launch-settings", "name": "Hello",
            "projectPath": "Cs/Cs.csproj", "profileName": "Hello"})),
        "cs [one,two] WHO=profile",
    );
    says(
        start(
            json!({"type": "dotnet", "name": "Fs", "projectPath": "Fs/Fs.fsproj", "args": ["q"]}),
        ),
        "fs q",
    );
    says(
        start(
            json!({"type": "weep.dotnet-fsi", "name": "s", "file": "s.fsx", "arguments": ["x", "y"]}),
        ),
        "fsx x,y",
    );
    // A file-based program: SDK 10 builds a plain one without MSBuild
    // where it can (seen: it ran unrestored on a home that had run another
    // before, and failed with NETSDK1004 on a fresh one); a failure for
    // want of a restore is said the same way, its line the file's.
    let file =
        json!({"type": "weep.dotnet-file", "name": "app", "file": "app.cs", "arguments": ["z"]});
    let command = row(file.clone()).command(root, None).unwrap();
    let (lines, code) = run_to_end(&command);
    if code != Some(0) {
        let words = lines
            .iter()
            .find_map(|l| restore_words(l, &command.args))
            .unwrap_or_else(|| panic!("no restore said: {lines:?}"));
        assert!(
            words.contains("dotnet restore") && words.contains("app.cs"),
            "{words}"
        );
        restore(&dotnet, root, "app.cs");
    }
    says(start(file), "file z");

    // `dotnet watch` without Hot Reload: its first run's output, then it
    // waits for a change, and is stopped.
    let command = row(json!({"type": "weep.dotnet-watch", "name": "w",
        "projectPath": "Cs/Cs.csproj", "args": ["w1"]}))
    .command(root, None)
    .unwrap();
    let mut run = Run::spawn(&command, || {}).unwrap();
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut lines = Vec::new();
    while !lines.iter().any(|l: &String| l.contains("cs [w1]")) {
        for event in run.poll() {
            match event {
                Event::Line(l) | Event::Stderr(l) => lines.push(l),
                Event::Exited(code) => panic!("watch ended ({code:?}): {lines:?}"),
            }
        }
        assert!(Instant::now() < deadline, "no run under watch: {lines:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        lines
            .iter()
            .all(|l| !l.to_lowercase().contains("hot reload enabled")),
        "{lines:?}"
    );
    run.kill();
}

/// A folder as the .NET tools name it: links resolved (macOS's temporary
/// folder sits behind one), without the `\\?\` Windows resolves to, which
/// MSBuild takes for a relative path (`MSB4019` on `\\%3f\C:\…`).
fn resolved(dir: &std::path::Path) -> std::path::PathBuf {
    let path = std::fs::canonicalize(dir).unwrap();
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(plain) => std::path::PathBuf::from(plain),
        None => path,
    }
}
