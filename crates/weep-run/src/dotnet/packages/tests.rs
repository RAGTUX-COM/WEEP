//! The packages' checks: the SDK's JSON as seen (SDK 10.0.404, 2026-12-22),
//! the rows, the reference's line; then the real `dotnet list package`
//! offline against a folder source of packages the test packs itself, and,
//! only with `WEEP_NUGET_ONLINE=1`, against nuget.org (it restores and asks
//! the feed). The real ones skip with a message without `dotnet` on `PATH`
//! or a scratch `DOTNET_CLI_HOME`:
//! `HOME=<s> DOTNET_CLI_HOME=<s> TMPDIR=/tmp/<short> <test binary> packages::`.

use super::*;

const VULNERABLE: &str = r#"{
  "version": 1,
  "parameters": "--vulnerable",
  "sources": ["https://api.nuget.org/v3/index.json"],
  "projects": [
    {
      "path": "/w/Online/Online.csproj",
      "frameworks": [
        {
          "framework": "net10.0",
          "topLevelPackages": [
            {
              "id": "Newtonsoft.Json",
              "requestedVersion": "12.0.1",
              "resolvedVersion": "12.0.1",
              "vulnerabilities": [
                {"severity": "High", "advisoryurl": "https://github.com/advisories/GHSA-5crp-9r3c-p9vr"}
              ]
            }
          ],
          "transitivePackages": [
            {
              "id": "SQLitePCLRaw.lib.e_sqlite3",
              "resolvedVersion": "2.1.11",
              "vulnerabilities": [
                {"severity": "Moderate", "advisoryurl": "https://github.com/advisories/GHSA-a"},
                {"severity": "Critical", "advisoryurl": "https://github.com/advisories/GHSA-b"}
              ]
            }
          ]
        }
      ]
    }
  ]
}"#;

const DEPRECATED: &str = r#"{
  "version": 1,
  "parameters": "--deprecated",
  "sources": ["https://api.nuget.org/v3/index.json"],
  "projects": [
    {
      "path": "/w/Online/Online.csproj",
      "frameworks": [
        {
          "framework": "net10.0",
          "topLevelPackages": [
            {
              "id": "WindowsAzure.Storage",
              "requestedVersion": "9.3.3",
              "resolvedVersion": "9.3.3",
              "deprecationReasons": ["Legacy"],
              "alternativePackage": {"id": "Azure.Storage.Common", "versionRange": ">= 0.0.0"}
            }
          ]
        }
      ]
    }
  ]
}"#;

const OUTDATED: &str = r#"{
  "version": 1,
  "parameters": "--outdated",
  "sources": ["https://api.nuget.org/v3/index.json"],
  "projects": [
    {
      "path": "/w/Online/Online.csproj",
      "frameworks": [
        {
          "framework": "net10.0",
          "topLevelPackages": [
            {"id": "Newtonsoft.Json", "requestedVersion": "12.0.1", "resolvedVersion": "12.0.1", "latestVersion": "13.0.4"}
          ]
        }
      ]
    },
    {"path": "/w/Lib/Lib.csproj", "frameworks": [{"framework": "net10.0", "topLevelPackages": [
      {"id": "Weep.Fixture", "requestedVersion": "1.0.0", "resolvedVersion": "1.0.0", "latestVersion": "Not found at the sources"}
    ]}]}
  ]
}"#;

const NOT_RESTORED: &str = r#"{
  "version": 1,
  "parameters": "--outdated",
  "problems": [
    {
      "project": "/w/App/App.csproj",
      "level": "error",
      "text": "No assets file was found for `/w/App/App.csproj`. Run restore before running this command."
    }
  ],
  "sources": ["/feed"],
  "projects": [{"path": "/w/App/App.csproj"}]
}"#;

#[test]
fn the_three_reports_read() {
    let v = parse(VULNERABLE, Check::Vulnerable).unwrap();
    assert_eq!(v.sources, ["https://api.nuget.org/v3/index.json"]);
    assert_eq!(v.findings.len(), 3);
    assert_eq!(v.findings[0].id, "Newtonsoft.Json");
    assert!(!v.findings[0].transitive && v.findings[2].transitive);
    assert_eq!(
        v.findings[0].kind,
        Kind::Vulnerable {
            severity: "High".into(),
            advisory: "https://github.com/advisories/GHSA-5crp-9r3c-p9vr".into()
        }
    );
    let d = parse(DEPRECATED, Check::Deprecated).unwrap();
    assert_eq!(
        d.findings[0].kind,
        Kind::Deprecated {
            reasons: vec!["Legacy".into()],
            alternative: Some("Azure.Storage.Common".into())
        }
    );
    let o = parse(OUTDATED, Check::Outdated).unwrap();
    assert_eq!(o.findings.len(), 2);
    let n = parse(NOT_RESTORED, Check::Outdated).unwrap();
    assert!(n.findings.is_empty());
    assert_eq!(n.problems.len(), 1);
    assert!(n.problems[0].error);
    assert_eq!(
        n.problems[0].project.as_deref(),
        Some(Path::new("/w/App/App.csproj"))
    );
    assert!(parse("Could not find a project", Check::Outdated).is_err());
    assert_eq!(
        args(Path::new("/w/All.sln"), Check::Vulnerable),
        [
            "list",
            "/w/All.sln",
            "package",
            "--vulnerable",
            "--include-transitive",
            "--format",
            "json",
            "--no-restore"
        ]
    );
}

#[test]
fn rows_join_the_checks_worst_first() {
    let mut all = Vec::new();
    for (json, check) in [
        (OUTDATED, Check::Outdated),
        (DEPRECATED, Check::Deprecated),
        (VULNERABLE, Check::Vulnerable),
    ] {
        all.extend(parse(json, check).unwrap().findings);
    }
    let rows = rows(&all);
    let order: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        order,
        [
            "SQLitePCLRaw.lib.e_sqlite3",
            "Newtonsoft.Json",
            "WindowsAzure.Storage",
            "Weep.Fixture"
        ]
    );
    let newtonsoft = &rows[1];
    assert_eq!(newtonsoft.latest.as_deref(), Some("13.0.4"));
    assert_eq!(newtonsoft.version.as_deref(), Some("12.0.1"));
    assert_eq!(newtonsoft.frameworks, ["net10.0"]);
    assert_eq!(
        newtonsoft.problem_text().unwrap(),
        "Package 'Newtonsoft.Json' 12.0.1 has a known high severity vulnerability, \
         https://github.com/advisories/GHSA-5crp-9r3c-p9vr"
    );
    assert_eq!(
        rows[0].problem_text().unwrap(),
        "Package 'SQLitePCLRaw.lib.e_sqlite3' 2.1.11 has a known critical severity \
         vulnerability (2 advisories), brought by another package, \
         https://github.com/advisories/GHSA-b"
    );
    assert_eq!(
        rows[2].problem_text().unwrap(),
        "Package 'WindowsAzure.Storage' 9.3.3 is deprecated (Legacy); use Azure.Storage.Common instead"
    );
    assert!(!rows[3].is_problem() && rows[3].problem_text().is_none());
}

#[test]
fn a_reference_is_found_on_its_line() {
    let text = "<Project>\n  <ItemGroup>\n    <PackageReference Include=\"Serilog\" Version=\"3.0\" />\n    <PackageReference\n      Include='newtonsoft.json'\n      Version=\"12.0.1\" />\n    <PackageReference Update=\"Polly\" Version=\"8\" />\n  </ItemGroup>\n</Project>\n";
    assert_eq!(reference_line(text, "Serilog"), Some(2));
    // A tag over several lines: its first line; the id's case ignored.
    assert_eq!(reference_line(text, "Newtonsoft.Json"), Some(3));
    assert_eq!(reference_line(text, "Polly"), Some(6));
    assert_eq!(reference_line(text, "Serilog.Sinks"), None);
    assert_eq!(
        reference_line(
            "<ItemGroup>\n<PackageVersion Include=\"Polly\" Version=\"8\" />",
            "polly"
        ),
        Some(1)
    );
}

#[test]
fn central_management_opens_the_props_file() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    let project = r.join("src/App/App.csproj");
    std::fs::create_dir_all(project.parent().unwrap()).unwrap();
    std::fs::write(
        &project,
        "<Project>\n<ItemGroup>\n<PackageReference Include=\"Serilog\" />\n</ItemGroup>\n</Project>\n",
    )
    .unwrap();
    std::fs::write(
        r.join("Directory.Packages.props"),
        "<Project>\n<ItemGroup>\n<PackageVersion Include=\"Serilog\" Version=\"3.0\" />\n<PackageVersion Include=\"Polly\" Version=\"8\" />\n</ItemGroup>\n</Project>\n",
    )
    .unwrap();
    assert_eq!(place(&project, "Serilog"), (project.clone(), 2));
    assert_eq!(
        place(&project, "Polly"),
        (r.join("Directory.Packages.props"), 3)
    );
    assert_eq!(place(&project, "Humanizer"), (project.clone(), 0));
}

// ---- against the real SDK ---------------------------------------------------------

fn dotnet() -> Option<PathBuf> {
    let found = weep_toolchain::find_on("dotnet", std::env::var_os("PATH").as_deref());
    if found.is_none() {
        eprintln!("skipped: no dotnet on PATH");
        return None;
    }
    if std::env::var_os("DOTNET_CLI_HOME").is_none() {
        eprintln!("skipped: set a scratch DOTNET_CLI_HOME and HOME to run against the SDK");
        return None;
    }
    found
}

fn sh(dotnet: &Path, dir: &Path, args: &[&str], env: &[(String, String)]) -> String {
    let out = std::process::Command::new(dotnet)
        .args(args)
        .current_dir(dir)
        .envs(env.iter().map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(out.status.success(), "dotnet {args:?} failed: {text}");
    text
}

/// A folder source of three versions of a package the test packs, a
/// project on its oldest: `--outdated` names the newest, offline; the
/// other two checks find nothing there (a folder source has no
/// vulnerability or deprecation data); a project not restored is said.
#[test]
fn outdated_against_a_folder_source_offline() {
    let Some(dotnet) = dotnet() else { return };
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    let packages = r.join("packages");
    let mut env = crate::dotnet::environment(r);
    env.push(("NUGET_PACKAGES".into(), packages.display().to_string()));
    let none = "<configuration><packageSources><clear /></packageSources></configuration>";
    let src = r.join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("Fixture.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework><PackageId>Weep.Fixture</PackageId><Authors>weep</Authors><Description>fixture</Description></PropertyGroup></Project>",
    )
    .unwrap();
    std::fs::write(
        src.join("F.cs"),
        "namespace Weep.Fixture { public static class F {} }",
    )
    .unwrap();
    std::fs::write(src.join("nuget.config"), none).unwrap();
    let feed = r.join("feed");
    for v in ["1.0.0", "1.2.0", "2.0.0"] {
        sh(
            &dotnet,
            &src,
            &[
                "pack",
                "-c",
                "Release",
                &format!("-p:Version={v}"),
                "-o",
                feed.to_str().unwrap(),
            ],
            &env,
        );
    }
    let app = r.join("app");
    std::fs::create_dir_all(&app).unwrap();
    let project = app.join("App.csproj");
    std::fs::write(
        &project,
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>\n  <ItemGroup>\n    <PackageReference Include=\"Weep.Fixture\" Version=\"1.0.0\" />\n  </ItemGroup>\n</Project>\n",
    )
    .unwrap();
    std::fs::write(
        app.join("nuget.config"),
        format!(
            "<configuration><packageSources><clear /><add key=\"fixture\" value=\"{}\" /></packageSources></configuration>",
            feed.display()
        ),
    )
    .unwrap();
    // Not restored: the command's own words, as a problem.
    let report = run(&dotnet, &project, Check::Outdated, &env).unwrap();
    assert!(report.findings.is_empty());
    assert!(report.problems[0].error);
    assert!(
        report.problems[0].text.contains("Run restore"),
        "{:?}",
        report.problems
    );
    assert!(
        !app.join("obj").join("project.assets.json").exists(),
        "nothing restored"
    );

    sh(&dotnet, &app, &["restore"], &env);
    let report = run(&dotnet, &project, Check::Outdated, &env).unwrap();
    // Compared as paths: on Windows the command writes a folder source
    // with forward slashes (`C:/…/feed`, SDK 11.0.101, seen).
    let sources: Vec<&Path> = report.sources.iter().map(Path::new).collect();
    assert_eq!(sources, [feed.as_path()], "{:?}", report.sources);
    assert_eq!(report.findings.len(), 1, "{report:?}");
    let f = &report.findings[0];
    assert_eq!(f.id, "Weep.Fixture");
    assert_eq!(
        f.kind,
        Kind::Outdated {
            latest: "2.0.0".into()
        }
    );
    for check in [Check::Vulnerable, Check::Deprecated] {
        let report = run(&dotnet, &project, check, &env).unwrap();
        assert!(report.findings.is_empty(), "{check:?}: {report:?}");
    }
    let rows = rows(
        &run(&dotnet, &project, Check::Outdated, &env)
            .unwrap()
            .findings,
    );
    assert_eq!(place(&rows[0].project, &rows[0].id), (project.clone(), 3));
}

/// Against nuget.org (`WEEP_NUGET_ONLINE=1` only): Newtonsoft.Json 12.0.1
/// is vulnerable and outdated, WindowsAzure.Storage 9.3.3 deprecated.
/// Restores from nuget.org into a temporary folder.
#[test]
fn the_three_checks_against_nuget_org() {
    if std::env::var("WEEP_NUGET_ONLINE").as_deref() != Ok("1") {
        eprintln!("skipped: WEEP_NUGET_ONLINE=1 lets this test ask nuget.org");
        return;
    }
    let Some(dotnet) = dotnet() else { return };
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    let mut env = crate::dotnet::environment(r);
    env.push((
        "NUGET_PACKAGES".into(),
        r.join("packages").display().to_string(),
    ));
    let project = r.join("Online.csproj");
    std::fs::write(
        &project,
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework><NuGetAudit>false</NuGetAudit></PropertyGroup><ItemGroup><PackageReference Include=\"Newtonsoft.Json\" Version=\"12.0.1\" /><PackageReference Include=\"WindowsAzure.Storage\" Version=\"9.3.3\" /></ItemGroup></Project>",
    )
    .unwrap();
    std::fs::write(
        r.join("nuget.config"),
        "<configuration><packageSources><clear /><add key=\"nuget.org\" value=\"https://api.nuget.org/v3/index.json\" /></packageSources></configuration>",
    )
    .unwrap();
    sh(&dotnet, r, &["restore"], &env);
    let mut all = Vec::new();
    for check in Check::ALL {
        let report = run(&dotnet, &project, check, &env).unwrap();
        assert!(
            report.problems.is_empty(),
            "{check:?}: {:?}",
            report.problems
        );
        all.extend(report.findings);
    }
    let rows = rows(&all);
    let json = rows.iter().find(|r| r.id == "Newtonsoft.Json").unwrap();
    assert!(!json.vulnerabilities.is_empty(), "{json:?}");
    assert!(json.latest.is_some());
    let storage = rows
        .iter()
        .find(|r| r.id == "WindowsAzure.Storage")
        .unwrap();
    assert!(storage.deprecated.is_some(), "{storage:?}");
    assert_eq!(rows[0].id, "Newtonsoft.Json", "the vulnerable one first");
}
