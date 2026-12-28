//! The .NET build tool against the real SDK (`nix-shell -p
//! dotnet-sdk_10`; 10.0.404 checked): a solution's tree, its rows run as
//! the app runs them (a build before a restore said, the restore, a
//! build, a build's errors as findings, a clean), a package removed,
//! coverage through coverlet, and a project naming an SDK that is nowhere
//! built with the resolver's switch and no connection.
//!
//! Skipped without a `dotnet` on `PATH` or a scratch `DOTNET_CLI_HOME`
//! (give it a scratch `HOME` and a short `TMPDIR` too), and without
//! `WEEP_TEST_NUGET_PACKAGES`: a global packages folder holding
//! `Microsoft.NET.Test.Sdk`, `xunit`, `xunit.runner.visualstudio` and
//! `coverlet.collector`, primed once from nuget.org (restore a project
//! made by `dotnet new xunit` with `NUGET_PACKAGES=<folder>`). The
//! fixture's `nuget.config` has no source: nothing here asks the network.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use weep_cargo::command::Unwatched;
use weep_run::{Event, Run, RunConfig};

const NUGET_CONFIG: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n  <packageSources>\n    <clear />\n  </packageSources>\n</configuration>\n";
const PACKAGES: [&str; 4] = [
    "microsoft.net.test.sdk",
    "xunit",
    "xunit.runner.visualstudio",
    "coverlet.collector",
];

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn set_up() -> Option<PathBuf> {
    if weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref()).is_none() {
        eprintln!("skipped: no dotnet on PATH (nix-shell -p dotnet-sdk_10)");
        return None;
    }
    if std::env::var_os("DOTNET_CLI_HOME").is_none() {
        eprintln!("skipped: set a scratch DOTNET_CLI_HOME, HOME and TMPDIR to run against the SDK");
        return None;
    }
    let Some(folder) = std::env::var_os("WEEP_TEST_NUGET_PACKAGES").map(PathBuf::from) else {
        eprintln!("skipped: WEEP_TEST_NUGET_PACKAGES names no primed packages folder");
        return None;
    };
    let missing: Vec<&str> = PACKAGES
        .iter()
        .copied()
        .filter(|p| !folder.join(p).is_dir())
        .collect();
    if !missing.is_empty() {
        eprintln!("skipped: {} lacks {}", folder.display(), missing.join(", "));
        return None;
    }
    Some(folder)
}

/// The highest version of a package in the folder.
fn version(folder: &Path, package: &str) -> String {
    let all: Vec<String> = weep_dotnet::nuget::cached_versions(folder, package);
    weep_dotnet::nuget::sorted(all.iter().map(String::as_str))
        .last()
        .unwrap()
        .to_string()
}

/// A row run to its end as the app runs it, the packages folder in its
/// environment: its lines and exit code.
fn run(
    mut row: Value,
    root: &Path,
    folder: &Path,
) -> (Vec<String>, Option<i32>, weep_run::Command) {
    row["environment"] = json!({"NUGET_PACKAGES": folder.display().to_string()});
    let config: RunConfig = serde_json::from_value(row).unwrap();
    let command = config.command(root, None).unwrap();
    let mut run = Run::spawn(&command, || {}).expect("dotnet starts");
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut lines = Vec::new();
    loop {
        for event in run.poll() {
            match event {
                Event::Line(l) | Event::Stderr(l) => lines.push(l),
                Event::Exited(code) => return (lines, code, command),
            }
        }
        assert!(Instant::now() < deadline, "no end: {lines:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

const CALC: &str = "namespace Lib;\n\npublic class Calc\n{\n    public int Add(int a, int b) => a + b;\n\n    public int Sign(int n)\n    {\n        if (n > 0)\n        {\n            return 1;\n        }\n        return 0;\n    }\n\n    public int Never(int n)\n    {\n        return n * 2;\n    }\n}\n";

#[test]
fn a_solution_is_built_restored_covered_against_the_real_sdk() {
    let Some(folder) = set_up() else { return };
    // The packages folder for this process too: the resolver's guard and
    // the coverage run read it from the environment.
    std::env::set_var("NUGET_PACKAGES", &folder);
    let dir = tempfile::tempdir().unwrap();
    let root = resolved(dir.path());
    let root = root.as_path();
    write(&root.join("nuget.config"), NUGET_CONFIG);
    write(
        &root.join("Demo.slnx"),
        "<Solution>\n  <Folder Name=\"/src/\">\n    <Project Path=\"src/App/App.csproj\" />\n    <Project Path=\"src/Lib/Lib.csproj\" />\n  </Folder>\n  <Folder Name=\"/tests/\">\n    <Project Path=\"tests/Lib.Tests/Lib.Tests.csproj\" />\n  </Folder>\n</Solution>\n",
    );
    write(
        &root.join("src/App/App.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Exe</OutputType>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n  <ItemGroup>\n    <ProjectReference Include=\"..\\Lib\\Lib.csproj\" />\n  </ItemGroup>\n</Project>\n",
    );
    write(
        &root.join("src/App/Program.cs"),
        "System.Console.WriteLine($\"sum {new Lib.Calc().Add(1, 2)}\");\n",
    );
    write(
        &root.join("src/Lib/Lib.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n</Project>\n",
    );
    write(&root.join("src/Lib/Calc.cs"), CALC);
    let tests_project = root.join("tests/Lib.Tests/Lib.Tests.csproj");
    let references: String = [
        "coverlet.collector",
        "Microsoft.NET.Test.Sdk",
        "xunit",
        "xunit.runner.visualstudio",
    ]
    .iter()
    .map(|p| {
        format!(
            "    <PackageReference Include=\"{p}\" Version=\"{}\" />\n",
            version(&folder, p)
        )
    })
    .collect();
    write(
        &tests_project,
        &format!("<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFramework>net10.0</TargetFramework>\n    <IsPackable>false</IsPackable>\n  </PropertyGroup>\n  <ItemGroup>\n{references}    <ProjectReference Include=\"..\\..\\src\\Lib\\Lib.csproj\" />\n  </ItemGroup>\n</Project>\n"),
    );
    write(
        &root.join("tests/Lib.Tests/CalcTests.cs"),
        "using Xunit;\n\nnamespace Lib.Tests;\n\npublic class CalcTests\n{\n    [Fact]\n    public void Adds() => Assert.Equal(3, new Lib.Calc().Add(1, 2));\n\n    [Fact]\n    public void Positive() => Assert.Equal(1, new Lib.Calc().Sign(5));\n}\n",
    );

    let project = weep_dotnet::project::load(root).unwrap();
    let tree = project.tree(&Value::Null);
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].note, "3 projects");
    let sln = format!("sln:{}", root.join("Demo.slnx").display());
    let launch = |node: &str, action: &str| project.launch(&Value::Null, node, action).unwrap().row;

    // Before a restore: the build fails, WEEP says why, nothing is fetched.
    let (lines, code, command) = run(launch(&sln, "build"), root, &folder);
    assert_ne!(code, Some(0), "{lines:#?}");
    assert!(command.args.contains(&"--no-restore".to_string()));
    let words = lines
        .iter()
        .find_map(|l| weep_run::dotnet::restore_words(l, &command.args))
        .unwrap_or_else(|| panic!("no restore notice in {lines:#?}"));
    assert!(words.contains("dotnet restore"), "{words}");

    // The restore, on the click.
    let (lines, code, command) = run(launch(&sln, "restore"), root, &folder);
    assert_eq!(code, Some(0), "{lines:#?}");
    assert_eq!(command.args[0], "restore");
    assert!(!command.args.contains(&"--no-restore".to_string()));

    // The build.
    let (lines, code, _) = run(launch(&sln, "build"), root, &folder);
    assert_eq!(code, Some(0), "{lines:#?}");
    assert!(
        lines.iter().any(|l| l.contains("Build succeeded")),
        "{lines:#?}"
    );
    assert!(root.join("src/App/bin/Debug/net10.0/App.dll").is_file());
    let found: Vec<_> = lines
        .iter()
        .filter_map(|l| weep_dotnet::messages::read(l, root))
        .collect();
    assert!(found.is_empty(), "{found:#?}");

    // A build's errors and warnings as findings, each once.
    write(
        &root.join("src/Lib/Calc.cs"),
        &format!("{CALC}public class Broken {{ int x = \"s\"; void M() {{ int unused; }} }}\n"),
    );
    let lib = format!("proj:{}", root.join("src/Lib/Lib.csproj").display());
    let (lines, code, command) = run(launch(&lib, "build"), root, &folder);
    assert_ne!(code, Some(0), "{lines:#?}");
    assert!(weep_dotnet::messages::reads(
        &command.program,
        &command.args
    ));
    let mut reader = weep_dotnet::messages::Reader::new(&command.cwd);
    let found: Vec<_> = lines.iter().filter_map(|l| reader.feed(l)).collect();
    // The places compared as paths: MSBuild names them with the system's
    // separator (backslashes on Windows).
    let rows: Vec<(&str, usize, &Path)> = found
        .iter()
        .map(|d| {
            (
                d.code.as_deref().unwrap(),
                d.spans[0].line_start,
                Path::new(d.spans[0].file_name.as_str()),
            )
        })
        .collect();
    let calc = root.join("src/Lib/Calc.cs");
    assert!(
        rows.contains(&("dotnet::CS0029", 21, calc.as_path())),
        "{rows:#?}"
    );
    assert!(
        rows.contains(&("dotnet::CS0168", 21, calc.as_path())),
        "{rows:#?}"
    );
    assert_eq!(
        rows.iter().filter(|r| r.0 == "dotnet::CS0029").count(),
        1,
        "{lines:#?}"
    );
    write(&root.join("src/Lib/Calc.cs"), CALC);

    // Rebuild and clean.
    let (lines, code, command) = run(launch(&sln, "rebuild"), root, &folder);
    assert_eq!(code, Some(0), "{lines:#?}");
    assert!(command.args.contains(&"--no-incremental".to_string()));
    let (lines, code, _) = run(launch(&sln, "clean"), root, &folder);
    assert_eq!(code, Some(0), "{lines:#?}");
    assert!(!root.join("src/App/bin/Debug/net10.0/App.dll").is_file());

    // Coverage: coverlet's report as lines.
    let tool = weep_dotnet::build_tool("dotnet").unwrap();
    let coverer = tool.coverage.unwrap();
    let all: Vec<String> = coverer.all.1.iter().map(|a| a.to_string()).collect();
    let coverage = (coverer.run)(root, None, &all, &Unwatched).unwrap();
    assert_eq!(coverage.tests_failed, None);
    let file = coverage
        .files
        .iter()
        .find(|f| f.path == root.join("src/Lib/Calc.cs"))
        .unwrap_or_else(|| panic!("{:#?}", coverage.files));
    let hits = |line: usize| {
        file.lines
            .iter()
            .find(|l| l.line == line)
            .map(|l| (l.hits > 0, l.partial))
    };
    // `Add` ran; `if (n > 0)` ran one way; `return 0` and `Never` did not.
    assert_eq!(hits(4), Some((true, false)), "{:#?}", file.lines);
    assert_eq!(hits(8), Some((true, true)), "{:#?}", file.lines);
    assert_eq!(hits(12), Some((false, false)), "{:#?}", file.lines);
    assert_eq!(hits(17), Some((false, false)), "{:#?}", file.lines);
    // One test of a row.
    let args = (coverer.args)(&json!({"type": "dotnet-test-experimental", "name": "t",
        "path": "tests/Lib.Tests/Lib.Tests.csproj", "testId": "Lib.Tests.CalcTests.Adds"}))
    .unwrap();
    let one = (coverer.run)(root, None, &args, &Unwatched).unwrap();
    let file = one
        .files
        .iter()
        .find(|f| f.path == root.join("src/Lib/Calc.cs"))
        .unwrap();
    assert!(file.lines.iter().any(|l| l.line == 4 && l.hits > 0));
    assert!(
        file.lines.iter().all(|l| l.line != 8 || l.hits == 0),
        "{:#?}",
        file.lines
    );

    // A package removed through its row; without the collector the
    // coverage run says what adds it.
    let package = format!("pkg:{}|coverlet.collector", tests_project.display());
    assert!(project.reads_again_after(&package, "remove"));
    let (lines, code, _) = run(launch(&package, "remove"), root, &folder);
    assert_eq!(code, Some(0), "{lines:#?}");
    let text = std::fs::read_to_string(&tests_project).unwrap();
    assert!(!text.contains("coverlet.collector"), "{text}");
    let (lines, code, _) = run(launch(&sln, "restore"), root, &folder);
    assert_eq!(code, Some(0), "{lines:#?}");
    let said = (coverer.run)(root, None, &all, &Unwatched).unwrap_err();
    assert!(said.contains("package coverlet.collector"), "{said}");

    // An SDK that is nowhere: the line gets the resolver's switch, MSBuild
    // says so in its own words, and WEEP says what restores it.
    write(
        &root.join("other/Odd/Odd.csproj"),
        "<Project Sdk=\"Example.Never.Published.Sdk/1.0.0\">\n</Project>\n",
    );
    let odd = weep_dotnet::project::load(&root.join("other/Odd")).unwrap();
    let node = format!("proj:{}", root.join("other/Odd/Odd.csproj").display());
    let row = odd.launch(&Value::Null, &node, "build").unwrap().row;
    let (lines, code, command) = run(row, root, &folder);
    assert_ne!(code, Some(0));
    assert!(
        command.env.contains(&(
            "MSBUILDDISABLENUGETSDKRESOLVER".to_string(),
            "1".to_string()
        )),
        "{:?}",
        command.env
    );
    // Off the MSBuild server, whose resolver reads no switch (SDK 11).
    assert!(
        command
            .env
            .contains(&("DOTNET_CLI_USE_MSBUILD_SERVER".to_string(), "0".to_string())),
        "{:?}",
        command.env
    );
    assert!(
        lines
            .iter()
            .any(|l| l.contains("disabled by the MSBUILDDISABLENUGETSDKRESOLVER")),
        "{lines:#?}"
    );
    let words = lines
        .iter()
        .find_map(|l| weep_run::dotnet::restore_words(l, &command.args))
        .unwrap();
    assert!(
        words.contains("names an SDK that is not on this machine"),
        "{words}"
    );
    // The solution's rows keep the resolver: every SDK they name is here.
    let command: RunConfig = serde_json::from_value(launch(&sln, "build")).unwrap();
    let command = command.command(root, None).unwrap();
    assert!(command
        .env
        .iter()
        .all(|(k, _)| k != "MSBUILDDISABLENUGETSDKRESOLVER"));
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
