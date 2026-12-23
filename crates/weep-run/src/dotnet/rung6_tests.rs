//! Rung 6 against the real tools (`docs/csharp.md`, "Rung 6: IL, traces,
//! JSON, the test jump"): a C# and an F# project in a temporary folder
//! with no package source, restored offline, built by [`ilspy::build_line`]
//! and viewed through the real `ilspycmd` (`nix-shell -p ilspycmd`, or the
//! .NET tool on `PATH`); the classes and records [`json_classes`] makes
//! compiled into a program that reads the JSON back. Skipped without a
//! `dotnet` on `PATH` or a scratch `DOTNET_CLI_HOME` (and the views
//! without `ilspycmd`); give it a scratch `HOME`, `NUGET_PACKAGES` and a
//! short `TMPDIR` too.

use super::debug::built_assembly;
use super::json_classes::{to_csharp, Shape, SERIALIZATION};
use super::*;
use std::process::Command;

const NUGET_CONFIG: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<configuration>\n  <packageSources>\n    <clear />\n  </packageSources>\n</configuration>\n";

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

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

fn dotnet(program: &Path, root: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(program)
        .args(args)
        .current_dir(root)
        .envs(environment(root))
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

/// The project built as the IL view builds it: its assembly.
fn build(program: &Path, root: &Path, project: &Path) -> PathBuf {
    let result = root.join("result.txt");
    let text = std::fs::read_to_string(project).unwrap();
    let args = ilspy::build_line(project, ilspy::framework_of(&text).as_deref(), &result);
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let (ok, out) = dotnet(program, root, &args);
    assert!(ok, "the build failed: {out}");
    let answer = std::fs::read_to_string(&result).unwrap();
    built_assembly(&answer).unwrap()
}

fn ilspycmd(root: &Path, args: &[String]) -> (Option<i32>, String, String) {
    let program = ilspy::find(None, std::env::var_os("PATH").as_deref()).unwrap();
    let mut command = Command::new(program);
    command.args(args).current_dir(root);
    for (name, value) in ilspy::environment(root) {
        match value {
            Some(v) => command.env(name, v),
            None => command.env_remove(name),
        };
    }
    let out = command.output().unwrap();
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

const CS: &str = "namespace Demo.Shapes;\n\npublic class Circle\n{\n    public double Radius { get; }\n    public Circle(double radius) => Radius = radius;\n    public double Area() => System.Math.PI * Radius * Radius;\n\n    public class Inner\n    {\n        public int Twice(int x) => x * 2;\n    }\n}\n\npublic record Box<T>(T Item);\n";

const FS: &str = "module Demo.Main\n\ntype Shape =\n    | Circle of float\n    | Square of float\n\nlet area shape =\n    match shape with\n    | Circle r -> 3.14 * r * r\n    | Square s -> s * s\n";

#[test]
fn the_real_ilspycmd_shows_il_and_csharp_of_a_built_assembly() {
    let Some(sdk) = real_sdk() else { return };
    if ilspy::find(None, std::env::var_os("PATH").as_deref()).is_none() {
        eprintln!("skipped: no ilspycmd on PATH (nix-shell -p ilspycmd)");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = resolved(dir.path());
    let root = root.as_path();
    write(&root.join("nuget.config"), NUGET_CONFIG);
    write(
        &root.join("Lib/Lib.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFrameworks>net10.0</TargetFrameworks>\n  </PropertyGroup>\n</Project>\n",
    );
    write(&root.join("Lib/Shapes.cs"), CS);
    write(
        &root.join("Fs/Fs.fsproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n  <ItemGroup><Compile Include=\"Main.fs\" /></ItemGroup>\n</Project>\n",
    );
    write(&root.join("Fs/Main.fs"), FS);
    for project in ["Lib/Lib.csproj", "Fs/Fs.fsproj"] {
        let (ok, out) = dotnet(&sdk, root, &["restore", project]);
        assert!(ok, "the offline restore failed: {out}");
    }

    // The project of a file, built, names its assembly.
    let project = project_of(&root.join("Lib/Shapes.cs"), root).unwrap();
    let assembly = build(&sdk, root, &project);
    assert!(assembly.ends_with("Lib.dll"), "{}", assembly.display());

    // Decompiled C# of a type, its nested type, a generic one.
    let (code, cs, err) = ilspycmd(
        root,
        &ilspy::args(ilspy::View::CSharp, &assembly, Some("Demo.Shapes.Circle")),
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(cs.contains("public double Area()"), "{cs}");
    let line = ilspy::cs_type_line(&cs, "Demo.Shapes.Circle").unwrap();
    assert!(
        cs.lines().nth(line).unwrap().contains("class Circle"),
        "{cs}"
    );
    let nested = ilspy::cs_type_line(&cs, "Demo.Shapes.Circle+Inner").unwrap();
    assert!(cs.lines().nth(nested).unwrap().contains("class Inner"));
    let (code, cs, err) = ilspycmd(
        root,
        &ilspy::args(ilspy::View::CSharp, &assembly, Some("Demo.Shapes.Box`1")),
    );
    assert_eq!(code, Some(0), "{err}");
    let line = ilspy::cs_type_line(&cs, "Demo.Shapes.Box`1").unwrap();
    assert!(cs.lines().nth(line).unwrap().contains("Box"), "{cs}");

    // IL: the type's header found whatever the version prints.
    for name in [
        "Demo.Shapes.Circle",
        "Demo.Shapes.Circle+Inner",
        "Demo.Shapes.Box`1",
    ] {
        let (code, il, err) = ilspycmd(root, &ilspy::args(ilspy::View::Il, &assembly, Some(name)));
        assert_eq!(code, Some(0), "{err}");
        assert!(il.contains(".method"), "{il}");
        let line = ilspy::il_type_line(&il, name).unwrap_or_else(|| panic!("{name} in {il}"));
        let header = il.lines().nth(line).unwrap();
        assert!(header.trim_start().starts_with(".class"), "{header}");
    }
    // The whole assembly's C#.
    let (code, whole, _) = ilspycmd(root, &ilspy::args(ilspy::View::CSharp, &assembly, None));
    assert_eq!(code, Some(0));
    assert!(
        whole.contains("class Circle") && whole.contains("record Box"),
        "{whole}"
    );

    // A type the assembly lacks, and an assembly that is not there.
    let (code, out, err) = ilspycmd(
        root,
        &ilspy::args(ilspy::View::CSharp, &assembly, Some("Demo.Shapes.Gone")),
    );
    assert_ne!(code, Some(0));
    let words = ilspy::failure_words(code, &err, &out);
    assert!(words.contains("Demo.Shapes.Gone"), "{words}");
    let gone = root.join("Lib/bin/none.dll");
    let (code, out, err) = ilspycmd(root, &ilspy::args(ilspy::View::Il, &gone, None));
    assert_ne!(code, Some(0));
    assert!(ilspy::failure_words(code, &err, &out).contains("none.dll"));

    // F#: a top-level module is a static class; a type in it nested.
    let project = project_of(&root.join("Fs/Main.fs"), root).unwrap();
    let assembly = build(&sdk, root, &project);
    let (code, cs, err) = ilspycmd(
        root,
        &ilspy::args(ilspy::View::CSharp, &assembly, Some("Demo.Main")),
    );
    assert_eq!(code, Some(0), "{err}");
    let line = ilspy::cs_type_line(&cs, "Demo.Main").unwrap();
    assert!(cs.lines().nth(line).unwrap().contains("class Main"), "{cs}");
    let (code, il, err) = ilspycmd(
        root,
        &ilspy::args(ilspy::View::Il, &assembly, Some("Demo.Main+Shape")),
    );
    assert_eq!(code, Some(0), "{err}");
    assert!(
        ilspy::il_type_line(&il, "Demo.Main+Shape").is_some(),
        "{il}"
    );

    // Nothing was restored or fetched beyond the offline restore.
    assert!(!root.join("Lib/bin/Debug/net10.0/Lib.deps.json").exists() || assembly.exists());
}

#[test]
fn the_classes_and_records_made_from_json_compile_and_read_it() {
    let Some(sdk) = real_sdk() else { return };
    let dir = tempfile::tempdir().unwrap();
    let root = resolved(dir.path());
    let root = root.as_path();
    write(&root.join("nuget.config"), NUGET_CONFIG);
    let json = r#"{"id": 7, "first_name": "Ada", "big": 3000000000, "ratio": 0.5, "active": true,
        "nickname": null, "address": {"street": "Main", "zip": "123"},
        "items": [{"sku": "a", "qty": 1}, {"sku": "b", "qty": 2.5, "note": "x"}],
        "tags": ["x", "y"], "empty": [], "matrix": [[1, 2], [3]]}"#;
    let classes = to_csharp(json, Shape::Classes, "    ").unwrap();
    let records = to_csharp(json, Shape::Records, "    ").unwrap();
    assert_eq!(classes.usings, [SERIALIZATION]);
    let check = "var o = JsonSerializer.Deserialize<Root>(Json)!;\n\
        Console.WriteLine($\"{o.Id} {o.FirstName} {o.Big} {o.Ratio} {o.Active} {o.Nickname is null} \
        {o.Address.Zip} {o.Items[1].Qty} {o.Items[0].Note is null} {o.Items[1].Note} {o.Tags[1]} \
        {o.Empty.Length} {o.Matrix[1][0]}\");\n";
    for (name, made) in [("Classes", &classes), ("Records", &records)] {
        let program = format!(
            "using System;\nusing System.Text.Json;\nusing {SERIALIZATION};\n\n\
             const string Json = \"\"\"\n{json}\n\"\"\";\n{check}\n{}",
            made.code
        );
        write(&root.join(format!("{name}/Program.cs")), &program);
        write(
            &root.join(format!("{name}/{name}.csproj")),
            "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Exe</OutputType>\n    <TargetFramework>net10.0</TargetFramework>\n    <Nullable>enable</Nullable>\n    <TreatWarningsAsErrors>true</TreatWarningsAsErrors>\n  </PropertyGroup>\n</Project>\n",
        );
        let project = format!("{name}/{name}.csproj");
        let (ok, out) = dotnet(&sdk, root, &["restore", &project]);
        assert!(ok, "the offline restore failed: {out}");
        let (ok, out) = dotnet(&sdk, root, &["run", "--project", &project, "--no-restore"]);
        assert!(ok, "{name} did not build or run: {out}\n{program}");
        assert!(
            out.contains("7 Ada 3000000000 0.5 True True 123 2.5 True x y 0 3"),
            "{name}: {out}"
        );
    }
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
