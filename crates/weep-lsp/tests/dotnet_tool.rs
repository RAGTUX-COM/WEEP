//! The C# and F# pack's rung 1 (decision 9): `dotnet` as the third install
//! manager, against the real SDK, with no network. A tiny .NET tool is
//! packed into a folder that is the only package source (a `NuGet.Config`
//! that clears the others, above the folder the install runs in), then
//! installed as WEEP's click installs a server, found where the server
//! finding looks, and run under .NET's environment; a package the source
//! lacks fails cleanly. Skipped without a `dotnet` on `PATH`
//! (`nix-shell -p dotnet-sdk_10` supplies one). The SDK's own folders are a
//! scratch home's.

use std::path::Path;
use std::process::Command;
use weep_lsp::servers;

const TOOL: &str = "weep-probe-tool";

fn run(command: &mut Command, what: &str) -> std::process::Output {
    command.output().unwrap_or_else(|e| panic!("{what}: {e}"))
}

/// .NET's environment and a scratch home, on a command.
fn scratch<'a>(command: &'a mut Command, home: &Path) -> &'a mut Command {
    weep_toolchain::dotnet::apply(command);
    command
        .env("HOME", home)
        .env("DOTNET_CLI_HOME", home)
        .env("NUGET_PACKAGES", home.join("nuget"))
        .stdin(std::process::Stdio::null())
}

#[test]
fn a_dotnet_tool_is_installed_into_weeps_folder_and_found_there() {
    let Some(dotnet) = servers::find_on_path("dotnet") else {
        eprintln!("skipped: no dotnet on PATH");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let home = root.join("home");
    let feed = root.join("feed");
    std::fs::create_dir_all(&home).unwrap();
    // The only source, for the pack's restore and the install alike.
    std::fs::write(
        root.join("NuGet.Config"),
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration><packageSources><clear />\
             <add key=\"local\" value=\"{}\" /></packageSources></configuration>\n",
            feed.display()
        ),
    )
    .unwrap();
    let project = root.join("tool");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(
        project.join("tool.csproj"),
        format!(
            "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType>\
             <TargetFramework>net10.0</TargetFramework><PackAsTool>true</PackAsTool>\
             <ToolCommandName>{TOOL}</ToolCommandName><PackageId>Weep.Probe.Tool</PackageId>\
             <Version>1.0.0</Version></PropertyGroup></Project>"
        ),
    )
    .unwrap();
    std::fs::write(
        project.join("Program.cs"),
        "System.Console.WriteLine(\"probe \" + string.Join(\",\", args) + \" nologo=\" + \
         System.Environment.GetEnvironmentVariable(\"DOTNET_NOLOGO\"));\n",
    )
    .unwrap();
    let mut pack = Command::new(&dotnet);
    // No compiler server or MSBuild node outlives the test.
    pack.args(["pack", "--disable-build-servers", "-o"])
        .arg(&feed)
        .current_dir(&project);
    let packed = run(scratch(&mut pack, &home), "dotnet pack");
    if !packed.status.success() {
        // An SDK without net10.0's packs, say: not this test's matter.
        eprintln!(
            "skipped: dotnet pack failed:\n{}",
            String::from_utf8_lossy(&packed.stdout)
        );
        return;
    }

    let row: &'static weep_lang::Server = Box::leak(Box::new(weep_lang::Server {
        id: "weep-probe",
        name: "The probe tool",
        programs: Box::leak(Box::new([weep_lang::Program {
            name: TOOL,
            args: &["--stdio"],
            plugins_at: None,
            open_projects: None,
            subcommand: None,
        }])),
        environment: Some("dotnet"),
        install: Some(weep_lang::Install {
            line: "dotnet tool install --global Weep.Probe.Tool",
            into_folder: Some(weep_lang::Package {
                manager: "dotnet",
                // Ids are matched without regard to case, a pin passed on.
                packages: &["weep.probe.tool@1.0.0"],
            }),
        }),
        ..weep_lang::Server::BLANK
    }));
    let own = root.join("config").join("servers");
    let workspace = root.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    assert!(servers::find(row, &workspace, Some(&own)).is_err());

    // The click, as `workspace/smart/install.rs` runs it.
    let install = servers::install_command(row, &own).expect("dotnet is on PATH");
    assert_eq!(install.cwd, servers::own_folder(&own, row));
    std::fs::create_dir_all(&install.cwd).unwrap();
    let mut command = Command::new(&install.program);
    command.args(&install.args).current_dir(&install.cwd);
    for (name, value) in &install.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    command
        .env("HOME", &home)
        .env("DOTNET_CLI_HOME", &home)
        .env("NUGET_PACKAGES", home.join("nuget"))
        .stdin(std::process::Stdio::null());
    let out = run(&mut command, "dotnet tool install");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    // The shim beside, the package in the folder's `.store`.
    assert!(install.cwd.join(".store").join("weep.probe.tool").is_dir());

    let found = servers::find(row, &workspace, Some(&own)).unwrap();
    assert_eq!(found.program.parent(), Some(install.cwd.as_path()));
    assert_eq!(found.args, ["--stdio"]);
    let mut started = Command::new(&found.program);
    started.args(&found.args);
    for (name, value) in &found.env {
        match value {
            Some(value) => started.env(name, value),
            None => started.env_remove(name),
        };
    }
    let out = run(&mut started, "the shim");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "probe --stdio nologo=1",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );

    // A package the source lacks: a failure, said, and nothing left behind
    // but the folder.
    let missing: &'static weep_lang::Server = Box::leak(Box::new(weep_lang::Server {
        id: "weep-probe-missing",
        install: Some(weep_lang::Install {
            line: "",
            into_folder: Some(weep_lang::Package {
                manager: "dotnet",
                packages: &["weep.no.such.tool"],
            }),
        }),
        ..row.clone()
    }));
    let install = servers::install_command(missing, &own).unwrap();
    std::fs::create_dir_all(&install.cwd).unwrap();
    let mut command = Command::new(&install.program);
    command.args(&install.args).current_dir(&install.cwd);
    let out = run(scratch(&mut command, &home), "dotnet tool install");
    assert!(!out.status.success());
    let said = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(said.contains("weep.no.such.tool"), "{said}");
    assert!(servers::find(missing, &workspace, Some(&own)).is_err());
}
