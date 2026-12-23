//! EF Core's commands: the lines by hand, and against the real `dotnet-ef`
//! on a SQLite fixture. The real ones skip with a message without
//! `dotnet` and `dotnet-ef` on `PATH`, a scratch `DOTNET_CLI_HOME`, or
//! `WEEP_TEST_EF_PACKAGES` (a NuGet packages folder primed once from
//! nuget.org with Microsoft.EntityFrameworkCore.Sqlite and .Design, the
//! fixture's restore then offline):
//! `nix-shell -p dotnet-ef --run 'HOME=<s> DOTNET_CLI_HOME=<s>
//! WEEP_TEST_EF_PACKAGES=<primed> TMPDIR=/tmp/<short> <test binary> ef::'`.

use super::*;
use std::process::Stdio;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

const LIBRARY: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup>
  <ItemGroup>
    <PackageReference Include="Microsoft.EntityFrameworkCore.Sqlite" Version="10.0.2" />
  </ItemGroup>
</Project>"#;

const WEB: &str = r#"<Project Sdk="Microsoft.NET.Sdk.Web">
  <PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0</TargetFramework></PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="..\Data\Data.csproj" />
    <PackageReference Include="Microsoft.EntityFrameworkCore.Design" Version="10.0.2" />
  </ItemGroup>
</Project>"#;

#[test]
fn every_command_has_its_id_words_and_title() {
    for c in Command::ALL {
        assert_eq!(Command::from_id(c.id()), Some(c));
        assert!(c.title().starts_with("EF Core: "));
    }
    assert_eq!(Command::MigrationsAdd.words(), ["migrations", "add"]);
    assert!(Command::MigrationsAdd.ask().unwrap().required);
    assert!(!Command::DatabaseUpdate.ask().unwrap().required);
    assert!(Command::DbContextInfo.ask().is_none());
    assert!(Command::DatabaseDrop.confirms() && !Command::MigrationsRemove.confirms());
}

#[test]
fn the_ef_projects_and_who_starts_them() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    write(&r.join("src/Data/Data.csproj"), LIBRARY);
    write(&r.join("src/Web/Web.csproj"), WEB);
    write(
        &r.join("src/Tool/Tool.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType></PropertyGroup></Project>",
    );
    write(&r.join("src/Data/obj/Data.csproj"), LIBRARY);
    let index = [
        "src/Data/Data.csproj",
        "src/Web/Web.csproj",
        "src/Tool/Tool.csproj",
        "src/Data/obj/Data.csproj",
    ];
    let found = ef_projects(r, &index);
    assert_eq!(
        found,
        vec![r.join("src/Data/Data.csproj"), r.join("src/Web/Web.csproj")]
    );
    // A library is started by the one executable that references it.
    assert_eq!(
        startup_for(&r.join("src/Data/Data.csproj"), r, &index),
        r.join("src/Web/Web.csproj")
    );
    // An executable starts itself.
    assert_eq!(
        startup_for(&r.join("src/Web/Web.csproj"), r, &index),
        r.join("src/Web/Web.csproj")
    );
    // No referrer (or several): itself.
    assert_eq!(
        startup_for(&r.join("src/Data/Data.csproj"), r, &index[..1]),
        r.join("src/Data/Data.csproj")
    );
    assert!(!is_ef_project(
        "<PackageReference Include=\"EntityFramework\" />"
    ));
}

#[test]
fn dotnet_ef_is_the_projects_local_tool_then_weeps_then_paths() {
    let root = tempfile::tempdir().unwrap();
    let r = root.path();
    let project = r.join("app");
    std::fs::create_dir_all(&project).unwrap();
    let own = r.join("own");
    std::fs::create_dir_all(&own).unwrap();
    let bin = r.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let exe = |dir: &Path| {
        let p = dir.join(if cfg!(windows) {
            "dotnet-ef.exe"
        } else {
            "dotnet-ef"
        });
        std::fs::write(&p, "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        p
    };
    assert_eq!(find(&project, Some(&own), Some(bin.as_os_str())), None);
    let on_path = exe(&bin);
    assert_eq!(
        find(&project, Some(&own), Some(bin.as_os_str())),
        Some(Program::At(on_path))
    );
    let mine = exe(&own);
    assert_eq!(
        find(&project, Some(&own), Some(bin.as_os_str())),
        Some(Program::At(mine))
    );
    write(
        &r.join(".config/dotnet-tools.json"),
        r#"{"version": 1, "isRoot": true, "tools": {"dotnet-ef": {"version": "10.0.2", "commands": ["dotnet-ef"]}}}"#,
    );
    assert_eq!(
        find(&project, Some(&own), Some(bin.as_os_str())),
        Some(Program::LocalTool {
            dir: r.to_path_buf()
        })
    );
    // A root manifest without it stops the search.
    write(
        &project.join("dotnet-tools.json"),
        r#"{"version": 1, "isRoot": true, "tools": {"csharpier": {"version": "1.2.6"}}}"#,
    );
    assert!(matches!(
        find(&project, Some(&own), Some(bin.as_os_str())),
        Some(Program::At(_))
    ));
}

#[test]
fn the_build_then_the_command() {
    let p = Path::new("/w/src/Data/Data.csproj");
    let s = Path::new("/w/src/Web/Web.csproj");
    let words = prompt_words("Initial --context \"Blog Context\"");
    assert_eq!(words, ["Initial", "--context", "Blog Context"]);
    let program = Program::At(PathBuf::from("/opt/dotnet-ef"));
    let [build, ef] = steps(Command::MigrationsAdd, p, s, &words, &program);
    assert_eq!(build.program, "dotnet");
    assert_eq!(
        build.args,
        ["build", "/w/src/Web/Web.csproj", "--no-restore"]
    );
    assert_eq!(build.dir.as_deref(), Some(Path::new("/w/src/Web")));
    assert_eq!(ef.program, "/opt/dotnet-ef");
    assert_eq!(
        ef.args,
        [
            "migrations",
            "add",
            "Initial",
            "--context",
            "Blog Context",
            "--project",
            "/w/src/Data/Data.csproj",
            "--startup-project",
            "/w/src/Web/Web.csproj",
            "--no-build",
            "--no-color"
        ]
    );
    let [_, drop] = steps(Command::DatabaseDrop, p, s, &[], &program);
    assert_eq!(drop.args.last().map(String::as_str), Some("--force"));
    let local = Program::LocalTool {
        dir: PathBuf::from("/w"),
    };
    let [_, ef] = steps(Command::DbContextInfo, p, s, &[], &local);
    assert_eq!(ef.program, "dotnet");
    assert_eq!(
        ef.args[..6],
        ["tool", "run", "dotnet-ef", "--", "dbcontext", "info"]
    );
    assert_eq!(ef.dir.as_deref(), Some(Path::new("/w")));
    assert_eq!(prompt_words("  "), Vec::<String>::new());
    assert_eq!(prompt_words("''"), [""]);
    assert_eq!(
        install_args(Path::new("/own/dotnet-ef")),
        [
            "tool",
            "install",
            "--tool-path",
            "/own/dotnet-ef",
            "dotnet-ef"
        ]
    );
}

// ---- against the real dotnet-ef ---------------------------------------------------

fn primed() -> Option<(PathBuf, PathBuf)> {
    let path = std::env::var_os("PATH");
    let dotnet = weep_toolchain::find_on("dotnet", path.as_deref());
    let ef = weep_toolchain::find_on(TOOL, path.as_deref());
    if dotnet.is_none() || ef.is_none() {
        eprintln!("skipped: dotnet or dotnet-ef not on PATH (nix-shell -p dotnet-ef)");
        return None;
    }
    if std::env::var_os("DOTNET_CLI_HOME").is_none() {
        eprintln!("skipped: set a scratch DOTNET_CLI_HOME and HOME to run against the SDK");
        return None;
    }
    let Some(folder) = std::env::var_os("WEEP_TEST_EF_PACKAGES").map(PathBuf::from) else {
        eprintln!(
            "skipped: WEEP_TEST_EF_PACKAGES names no NuGet packages folder. To prime one (once, \
             from nuget.org): restore a project referencing Microsoft.EntityFrameworkCore.Sqlite \
             and Microsoft.EntityFrameworkCore.Design 10.0.2 with NUGET_PACKAGES=<folder>"
        );
        return None;
    };
    if !folder
        .join("microsoft.entityframeworkcore.design/10.0.2")
        .is_dir()
    {
        eprintln!("skipped: {} lacks EF Core 10.0.2", folder.display());
        return None;
    }
    Some((folder, ef?))
}

const BLOG: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup><OutputType>Exe</OutputType><TargetFramework>net10.0</TargetFramework><Nullable>enable</Nullable><NuGetAudit>false</NuGetAudit></PropertyGroup>
  <ItemGroup>
    <PackageReference Include="Microsoft.EntityFrameworkCore.Sqlite" Version="10.0.2" />
    <PackageReference Include="Microsoft.EntityFrameworkCore.Design" Version="10.0.2"><PrivateAssets>all</PrivateAssets></PackageReference>
  </ItemGroup>
</Project>"#;

const PROGRAM_CS: &str = r#"using Microsoft.EntityFrameworkCore;
System.Console.WriteLine("blog");
public class Post { public int PostId { get; set; } public string Title { get; set; } = ""; }
public class BlogContext : DbContext
{
    public DbSet<Post> Posts => Set<Post>();
    protected override void OnConfiguring(DbContextOptionsBuilder o) => o.UseSqlite("Data Source=blog.db");
}
"#;

/// Runs a line as the run tool would, under WEEP's .NET environment, the
/// primed folder as the packages folder: its exit and its output.
fn run(line: &Line, folder: &Path) -> (bool, String) {
    let dir = line.dir.clone().unwrap();
    let out = std::process::Command::new(&line.program)
        .args(&line.args)
        .current_dir(&dir)
        .envs(crate::dotnet::environment(&dir))
        .env("NUGET_PACKAGES", folder)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    (out.status.success(), text)
}

fn both(
    command: Command,
    words: &[&str],
    project: &Path,
    program: &Program,
    folder: &Path,
) -> String {
    let words: Vec<String> = words.iter().map(|w| w.to_string()).collect();
    let [build, ef] = steps(command, project, project, &words, program);
    let (ok, text) = run(&build, folder);
    assert!(ok, "the build failed: {text}");
    let (ok, text) = run(&ef, folder);
    assert!(ok, "{command:?} failed: {text}");
    text
}

#[test]
fn the_commands_on_a_sqlite_project() {
    let Some((folder, ef)) = primed() else { return };
    let root = tempfile::tempdir().unwrap();
    // A folder with a space in its name: every line quotes it as one word.
    let dir = root.path().join("My Blog");
    let project = dir.join("Blog.csproj");
    write(&project, BLOG);
    write(&dir.join("Program.cs"), PROGRAM_CS);
    write(
        &dir.join("nuget.config"),
        "<configuration><packageSources><clear /></packageSources></configuration>",
    );
    let restore = Line {
        program: "dotnet".into(),
        args: vec!["restore".into(), project.display().to_string()],
        dir: Some(dir.clone()),
    };
    let (ok, text) = run(&restore, &folder);
    assert!(ok, "the offline restore failed: {text}");
    let program = Program::At(ef);
    assert_eq!(
        find(&dir, None, std::env::var_os("PATH").as_deref()),
        Some(program.clone())
    );

    let out = both(Command::DbContextList, &[], &project, &program, &folder);
    assert!(out.contains("BlogContext"), "{out}");
    let out = both(Command::DbContextInfo, &[], &project, &program, &folder);
    assert!(
        out.contains("Microsoft.EntityFrameworkCore.Sqlite"),
        "{out}"
    );
    let out = both(
        Command::MigrationsAdd,
        &["Initial"],
        &project,
        &program,
        &folder,
    );
    assert!(out.contains("Done."), "{out}");
    assert!(dir.join("Migrations").is_dir());
    // The build first: the new migration is in the assembly.
    let out = both(Command::MigrationsList, &[], &project, &program, &folder);
    assert!(out.contains("_Initial"), "{out}");
    let out = both(Command::MigrationsScript, &[], &project, &program, &folder);
    assert!(out.contains("CREATE TABLE \"Posts\""), "{out}");
    let out = both(Command::DatabaseUpdate, &[], &project, &program, &folder);
    assert!(out.contains("Done."), "{out}");
    assert!(dir.join("blog.db").is_file());
    let out = both(Command::DatabaseDrop, &[], &project, &program, &folder);
    assert!(out.contains("Successfully dropped"), "{out}");
    assert!(!dir.join("blog.db").exists());
    let out = both(Command::MigrationsRemove, &[], &project, &program, &folder);
    assert!(out.contains("Done."), "{out}");
    let left: Vec<_> = std::fs::read_dir(dir.join("Migrations"))
        .map(|d| d.filter_map(Result::ok).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "{left:?}");
    // No restore was asked of the network: the project's own config
    // clears every source, and the build carried `--no-restore`.
}

/// Windows: a tool published per runtime leaves a `.cmd` shim in the
/// `--tool-path` folder, no `.exe` (ilspycmd 11.3 with SDK 11.0.101,
/// seen); WEEP's folder's is found all the same.
#[cfg(windows)]
#[test]
fn a_cmd_shim_in_weeps_folder_is_found() {
    let root = tempfile::tempdir().unwrap();
    let own = root.path().join("own");
    std::fs::create_dir_all(&own).unwrap();
    let shim = own.join("dotnet-ef.cmd");
    std::fs::write(&shim, "@echo off\r\n").unwrap();
    assert_eq!(find(root.path(), Some(&own), None), Some(Program::At(shim)));
}
