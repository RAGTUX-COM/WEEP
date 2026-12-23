//! Entity Framework Core's commands (the C# and F# pack's rung 6,
//! `docs/csharp.md`, "Rung 6: F# Interactive, EF, packages, the fix's
//! preview"): `dotnet-ef` (MIT, a .NET tool) on a project that references
//! EF Core, in place of Rider's EF Core dialogs (rule 5: no dialog tree; a
//! command is an action, its one free argument typed in a prompt, its
//! output in the run tool).
//!
//! Each command is two steps: `dotnet build <startup project>
//! --no-restore`, then `dotnet-ef <command> --project <p>
//! --startup-project <s> --no-build --no-color`. `dotnet-ef` builds the
//! startup project itself unless `--no-build`, and that build restores
//! (the network, rule 4); the build WEEP runs first carries
//! `--no-restore`, as every line of the pack. A command that reads what
//! the one before wrote (`migrations list` after `migrations add`) needs
//! the build (seen: without it the new migration is not in the assembly).
//! `database drop` asks on its standard input, which a run closes (seen:
//! "Are you sure ...?" then a `NullReferenceException`), so WEEP asks
//! first and passes `--force`.
//!
//! - [`Command`]: the eight commands, their action ids and words.
//! - [`is_ef_project`], [`ef_projects`], [`startup_for`]: which projects
//!   have commands, and which project starts them.
//! - [`Program`], [`find`]: `dotnet-ef` as a project's local tool, in
//!   WEEP's own folder, or on `PATH`.
//! - [`steps`]: the build and the command, as lines the run tool runs.
//! - [`install_args`]: `dotnet tool install` into WEEP's folder, on the
//!   user's click (decision 9's third manager).

use super::{projects_among, Line, PROGRAM};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The .NET tool's package id and its command.
pub const TOOL: &str = "dotnet-ef";

/// An EF Core command.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Command {
    MigrationsAdd,
    MigrationsList,
    MigrationsRemove,
    MigrationsScript,
    DatabaseUpdate,
    DatabaseDrop,
    DbContextList,
    DbContextInfo,
}

/// What a command's prompt asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The prompt's hint (estimates, WEEP's own words).
    pub placeholder: &'static str,
    /// The command cannot run without it.
    pub required: bool,
}

impl Command {
    pub const ALL: [Command; 8] = [
        Command::MigrationsAdd,
        Command::MigrationsList,
        Command::MigrationsRemove,
        Command::MigrationsScript,
        Command::DatabaseUpdate,
        Command::DatabaseDrop,
        Command::DbContextList,
        Command::DbContextInfo,
    ];

    /// The last part of its action id, `weep/dotnet/ef/<id>`.
    pub fn id(self) -> &'static str {
        match self {
            Command::MigrationsAdd => "migrations-add",
            Command::MigrationsList => "migrations-list",
            Command::MigrationsRemove => "migrations-remove",
            Command::MigrationsScript => "migrations-script",
            Command::DatabaseUpdate => "database-update",
            Command::DatabaseDrop => "database-drop",
            Command::DbContextList => "dbcontext-list",
            Command::DbContextInfo => "dbcontext-info",
        }
    }

    /// `dotnet-ef`'s words for it.
    pub fn words(self) -> [&'static str; 2] {
        match self {
            Command::MigrationsAdd => ["migrations", "add"],
            Command::MigrationsList => ["migrations", "list"],
            Command::MigrationsRemove => ["migrations", "remove"],
            Command::MigrationsScript => ["migrations", "script"],
            Command::DatabaseUpdate => ["database", "update"],
            Command::DatabaseDrop => ["database", "drop"],
            Command::DbContextList => ["dbcontext", "list"],
            Command::DbContextInfo => ["dbcontext", "info"],
        }
    }

    /// Its name in Actions and as its run tab's (estimates).
    pub fn title(self) -> &'static str {
        match self {
            Command::MigrationsAdd => "EF Core: Add Migration...",
            Command::MigrationsList => "EF Core: List Migrations",
            Command::MigrationsRemove => "EF Core: Remove Last Migration",
            Command::MigrationsScript => "EF Core: Generate SQL Script...",
            Command::DatabaseUpdate => "EF Core: Update Database...",
            Command::DatabaseDrop => "EF Core: Drop Database",
            Command::DbContextList => "EF Core: List DbContexts",
            Command::DbContextInfo => "EF Core: DbContext Information",
        }
    }

    /// What its prompt asks: the migration's name, the migration to
    /// update to, the script's range. What follows the first word goes to
    /// `dotnet-ef` as typed (`--context Blog`, `--output-dir Data`), so
    /// every option of the tool is there without a form of its own. The
    /// other commands run at once (and take no prompt).
    pub fn ask(self) -> Option<Ask> {
        match self {
            Command::MigrationsAdd => Some(Ask {
                placeholder: "Migration name, then any dotnet-ef options",
                required: true,
            }),
            Command::DatabaseUpdate => Some(Ask {
                placeholder: "Target migration (none: the last), then any options",
                required: false,
            }),
            Command::MigrationsScript => Some(Ask {
                placeholder: "From and to migrations (none: all), then any options",
                required: false,
            }),
            _ => None,
        }
    }

    /// Whether WEEP asks before it runs (and passes `--force`).
    pub fn confirms(self) -> bool {
        self == Command::DatabaseDrop
    }

    pub fn from_id(id: &str) -> Option<Command> {
        Command::ALL.into_iter().find(|c| c.id() == id)
    }
}

/// Whether a project file's text references EF Core (a package whose id
/// starts with `Microsoft.EntityFrameworkCore`; read as text, as rung 2
/// reads `OutputType`).
pub fn is_ef_project(text: &str) -> bool {
    super::package_references(text)
        .iter()
        .any(|p| p.starts_with("microsoft.entityframeworkcore"))
}

/// The projects among `projects` (paths relative to `root`, as the file
/// index has them; `bin` and `obj` left out) that reference EF Core.
pub fn ef_projects(root: &Path, projects: &[&str]) -> Vec<PathBuf> {
    projects_among(root, projects, &|_, text| is_ef_project(text))
        .into_iter()
        .map(|(_, path, _)| path)
        .collect()
}

/// The project that starts `project`'s commands (`--startup-project`):
/// itself when it is an executable; else the one executable among
/// `projects` (relative to `root`) that names it in a
/// `<ProjectReference>`; else itself (a library with EF's design package,
/// or the user's `--startup-project` typed in the prompt).
pub fn startup_for(project: &Path, root: &Path, projects: &[&str]) -> PathBuf {
    let text = std::fs::read_to_string(project).unwrap_or_default();
    if super::is_executable(&text) {
        return project.to_path_buf();
    }
    let Some(name) = project.file_name().and_then(|n| n.to_str()) else {
        return project.to_path_buf();
    };
    let referrers: Vec<PathBuf> = projects_among(root, projects, &|path, text| {
        super::is_executable(text) && path != project && references(text, name)
    })
    .into_iter()
    .map(|(_, path, _)| path)
    .collect();
    match referrers.as_slice() {
        [one] => one.clone(),
        _ => project.to_path_buf(),
    }
}

/// Whether a project's text has a `<ProjectReference>` to a project file
/// named `name` (its path's last part, either slash).
fn references(text: &str, name: &str) -> bool {
    let mut rest = text;
    while let Some(at) = rest.find("<ProjectReference") {
        rest = &rest[at + "<ProjectReference".len()..];
        let tag = &rest[..rest.find('>').unwrap_or(rest.len())];
        if let Some(include) = tag.find("Include=") {
            let value = tag[include + "Include=".len()..].trim_start_matches(['"', '\'']);
            let value = &value[..value.find(['"', '\'']).unwrap_or(value.len())];
            let last = value.rsplit(['/', '\\']).next().unwrap_or(value);
            if last.eq_ignore_ascii_case(name) {
                return true;
            }
        }
    }
    false
}

/// Where `dotnet-ef` comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Program {
    /// A project's local tool: `dotnet tool run dotnet-ef --` in the
    /// manifest's folder (the project's chosen version; one not restored
    /// says so itself, and WEEP does not restore).
    LocalTool { dir: PathBuf },
    /// WEEP's own install or the one on `PATH`.
    At(PathBuf),
}

/// `dotnet-ef` for a project in `dir`: the nearest tool manifest
/// (`.config/dotnet-tools.json`, then `dotnet-tools.json`, from `dir` up,
/// no further than one marked `"isRoot": true`) that lists it; else the
/// shim in WEEP's folder `own` (its install on a click); else `PATH`'s.
/// `None`: missing, which the app says with the install offer.
pub fn find(dir: &Path, own: Option<&Path>, path: Option<&OsStr>) -> Option<Program> {
    if let Some(manifest_dir) = local_tool(dir) {
        return Some(Program::LocalTool { dir: manifest_dir });
    }
    // On Windows `dotnet-ef.exe`, or `dotnet-ef.cmd` where the tool is
    // published per runtime (as ilspycmd 11 is: `dotnet tool install
    // --tool-path` leaves a `.cmd` shim then, seen with SDK 11.0.101).
    if let Some(shim) = own.and_then(|o| weep_toolchain::find_on(TOOL, Some(o.as_os_str()))) {
        return Some(Program::At(shim));
    }
    weep_toolchain::find_on(TOOL, path).map(Program::At)
}

fn local_tool(dir: &Path) -> Option<PathBuf> {
    for at in dir.ancestors() {
        for manifest in [
            at.join(".config").join("dotnet-tools.json"),
            at.join("dotnet-tools.json"),
        ] {
            let Ok(text) = std::fs::read_to_string(&manifest) else {
                continue;
            };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            let lists = json
                .get("tools")
                .and_then(|t| t.as_object())
                .is_some_and(|tools| tools.keys().any(|id| id.eq_ignore_ascii_case(TOOL)));
            if lists {
                return Some(at.to_path_buf());
            }
            if json.get("isRoot").and_then(|r| r.as_bool()) == Some(true) {
                return None;
            }
        }
    }
    None
}

/// What the prompt's text gives: shell words, the first one the command's
/// argument (a migration's name) and the rest `dotnet-ef`'s options as
/// typed. Quotes group words; nothing is expanded.
pub fn prompt_words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in text.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started || !word.is_empty() {
                    out.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (None, c) => word.push(c),
        }
    }
    if started || !word.is_empty() {
        out.push(word);
    }
    out
}

/// The two steps of `command` on `project`, started by `startup`:
/// the build of `startup` without a restore, then `dotnet-ef` with
/// `words` (the prompt's) and `--force` where WEEP asked first. Each runs
/// in the startup project's folder.
pub fn steps(
    command: Command,
    project: &Path,
    startup: &Path,
    words: &[String],
    program: &Program,
) -> [Line; 2] {
    let dir = startup.parent().map(Path::to_path_buf).unwrap_or_default();
    let build = Line {
        program: PROGRAM.into(),
        args: vec![
            "build".into(),
            startup.display().to_string(),
            "--no-restore".into(),
        ],
        dir: Some(dir.clone()),
    };
    let mut args: Vec<String> = command.words().iter().map(|w| w.to_string()).collect();
    args.extend(words.iter().cloned());
    args.extend([
        "--project".into(),
        project.display().to_string(),
        "--startup-project".into(),
        startup.display().to_string(),
        "--no-build".into(),
        "--no-color".into(),
    ]);
    if command.confirms() {
        args.push("--force".into());
    }
    let ef = match program {
        Program::At(path) => Line {
            program: path.display().to_string(),
            args,
            dir: Some(dir),
        },
        Program::LocalTool { dir: manifest } => {
            let mut all: Vec<String> = ["tool", "run", TOOL, "--"].map(String::from).to_vec();
            all.extend(args);
            Line {
                program: PROGRAM.into(),
                args: all,
                dir: Some(manifest.clone()),
            }
        }
    };
    [build, ef]
}

/// `dotnet tool install`'s arguments that put `dotnet-ef` into `folder`
/// (WEEP's own; run there, on the user's click, never updated).
pub fn install_args(folder: &Path) -> Vec<String> {
    super::tool_install_args(folder, TOOL)
}

/// The words of a missing `dotnet-ef`, with the line a user types.
pub fn missing_words() -> String {
    "dotnet-ef, Entity Framework Core's command-line tool, is not installed. To install it: \
     dotnet tool install --global dotnet-ef (or as the project's local tool: dotnet tool \
     install dotnet-ef)"
        .to_string()
}

#[cfg(test)]
mod tests;
