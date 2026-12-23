//! A folder's solutions and project files as a build tool's project
//! (`weep_cargo::build::Project`), read from the files alone: nothing is
//! run and nothing evaluated when the tree is read, so a workspace's
//! opening starts no `dotnet` (rule 4).
//!
//! A project is a folder: every solution in it (`.sln`, `.slnx`, `.slnf`,
//! `weep_run::dotnet::solution`) with the project files it lists, and the
//! folder's own project files that no solution of it lists. A project
//! file below that a solution lists is covered by it and read once.
//!
//! The tree: a solution, its solution folders as groups, each project
//! with its kind (a program, a library, a test project, as its text says:
//! `OutputType`, the test packages), its target frameworks as written,
//! and under it its packages and the projects it references. What a row
//! starts on a click, each a run.json row WEEP makes and nothing writes:
//!
//! - Build, Rebuild, Clean, Pack and Restore: `weep.dotnet-build` rows
//!   (`weep_run::dotnet::build_line`). Restore is the one that fetches.
//! - Run and Debug of an executable project: Fleet's `dotnet` row.
//! - Test of a test project or a solution: Fleet's
//!   `dotnet-test-experimental` row (the Tests tool takes it).
//! - Remove on a package: `dotnet remove <project> package <id>`, a
//!   `command` row; it edits the project file and fetches nothing.
//!
//! Which solution is the active one (`weep.dotnet.solution`, a
//! workspace's setting: what Fleet's `dotnet/set-solution` chooses) is
//! the project's one choice: its row is noted "active".

use crate::msbuild::File;
use serde_json::{json, Value};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use weep_cargo::build::{Action, ActionKind, Choices, Icon, Launch, Loaded, Node, Project, Words};
use weep_run::dotnet::solution::{self, Listed};

pub const WORDS: Words = Words {
    name: Cow::Borrowed(".NET"),
    icon: Cow::Borrowed("weep/dotnet"),
    glyph: Cow::Borrowed("N"),
    units: Cow::Borrowed("Solutions"),
    options: Cow::Borrowed("More"),
    empty: Cow::Borrowed("Open a folder with a solution or a project file to see its projects"),
    failed: Cow::Borrowed("The solution was not read"),
    loading: Cow::Borrowed("Reading the solution…"),
    refused: Cow::Borrowed("Not changed"),
};

/// The workspace setting that names the active solution.
pub const SOLUTION_KEY: &str = "weep.dotnet.solution";

/// The extensions of the project files the tree reads (C#'s and F#'s;
/// a `.vbproj` or `.vcxproj` a solution lists is shown and not read).
pub const PROJECT_EXTENSIONS: [&str; 2] = weep_run::dotnet::PROJECT_EXTENSIONS;

/// Whether `path` names a project file the tree reads.
pub fn is_project_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| PROJECT_EXTENSIONS.iter().any(|x| e.eq_ignore_ascii_case(x)))
}

/// What a project builds, as its text says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Program,
    Library,
    Test,
}

/// A project file read.
#[derive(Clone, Debug)]
pub struct Unit {
    pub name: String,
    pub path: PathBuf,
    /// The solution folders it is shown in.
    pub folders: Vec<String>,
    /// `None`: the file is not there, or is not one the tree reads.
    pub read: Option<Read>,
}

#[derive(Clone, Debug)]
pub struct Read {
    pub kind: Kind,
    pub file: File,
    /// The project file's own text, for the rows made from it.
    pub text: String,
    /// The target frameworks, the project's own or the nearest
    /// `Directory.Build.props`'.
    pub frameworks: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct Solution {
    pub path: PathBuf,
    /// Why its projects could not be read.
    pub error: Option<String>,
    pub units: Vec<Unit>,
}

#[derive(Debug)]
pub struct DotnetProject {
    root: PathBuf,
    solutions: Vec<Solution>,
    /// The folder's project files that no solution of it lists.
    alone: Vec<Unit>,
}

/// Why no solution is the one an action on "the solution" means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSolution {
    /// The workspace has none.
    None,
    /// It has several and none is chosen.
    Several,
}

/// The solution an action on "the solution" means, among `solutions` (the
/// workspace's, relative to its root): the one `setting`
/// ([`SOLUTION_KEY`]) names, else the only one.
pub fn active_solution<'a>(
    setting: Option<&str>,
    solutions: &'a [String],
) -> Result<&'a str, NoSolution> {
    let written = setting.map(|s| s.replace('\\', "/"));
    let written = written.as_deref().map(|s| s.trim_start_matches("./"));
    if let Some(chosen) = written.and_then(|w| solutions.iter().find(|s| s.as_str() == w)) {
        return Ok(chosen);
    }
    match solutions {
        [] => Err(NoSolution::None),
        [one] => Ok(one),
        _ => Err(NoSolution::Several),
    }
}

/// The solutions among a workspace's files (relative paths), `bin` and
/// `obj` left out, by path. A filter (`.slnf`) is a solution to choose
/// too.
pub fn solutions_among<'a>(files: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found: Vec<String> = files
        .into_iter()
        .filter(|f| solution::is_solution(Path::new(f)))
        .filter(|f| {
            !Path::new(f)
                .components()
                .any(|c| matches!(c.as_os_str().to_str(), Some("bin" | "obj")))
        })
        .map(str::to_string)
        .collect();
    found.sort();
    found.dedup();
    found
}

fn stem(path: &Path) -> String {
    path.file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn read_unit(listed: Listed) -> Unit {
    let read = is_project_file(&listed.path)
        .then(|| std::fs::read_to_string(&listed.path).ok())
        .flatten()
        .map(|text| {
            let file = File::parse(&text);
            let kind = if weep_run::dotnet::is_test_project(&text) {
                Kind::Test
            } else if weep_run::dotnet::is_executable(&text) {
                Kind::Program
            } else {
                Kind::Library
            };
            let mut frameworks = file.frameworks();
            if frameworks.is_empty() {
                frameworks = listed
                    .path
                    .ancestors()
                    .skip(1)
                    .map(|dir| dir.join("Directory.Build.props"))
                    .find(|f| f.is_file())
                    .and_then(|f| std::fs::read_to_string(f).ok())
                    .map(|t| File::parse(&t).frameworks())
                    .unwrap_or_default();
            }
            Read {
                kind,
                file,
                text,
                frameworks,
            }
        });
    Unit {
        name: listed.name,
        path: listed.path,
        folders: listed.folders,
        read,
    }
}

/// Reads the folder `dir`: its solutions and project files. The error is
/// what the tool shows: nothing of .NET's in the folder.
pub fn load(dir: &Path) -> Loaded {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    let solutions: Vec<Solution> = files
        .iter()
        .filter(|p| solution::is_solution(p))
        .map(|path| match solution::projects(path) {
            Ok(listed) => Solution {
                path: path.clone(),
                error: None,
                units: listed.into_iter().map(read_unit).collect(),
            },
            Err(e) => Solution {
                path: path.clone(),
                error: Some(e),
                units: Vec::new(),
            },
        })
        .collect();
    let alone: Vec<Unit> = files
        .iter()
        .filter(|p| is_project_file(p))
        .filter(|p| {
            !solutions
                .iter()
                .any(|s| s.units.iter().any(|u| same(&u.path, p)))
        })
        .map(|path| {
            read_unit(Listed {
                name: stem(path),
                path: path.clone(),
                folders: Vec::new(),
            })
        })
        .collect();
    if solutions.is_empty() && alone.is_empty() {
        return Err("no solution and no project file here".into());
    }
    Ok(Arc::new(DotnetProject {
        root: dir.to_path_buf(),
        solutions,
        alone,
    }))
}

fn same(a: &Path, b: &Path) -> bool {
    a == b
        || matches!(
            (std::fs::canonicalize(a), std::fs::canonicalize(b)),
            (Ok(a), Ok(b)) if a == b
        )
}

fn action(id: &'static str, kind: ActionKind, label: &str) -> Action {
    Action {
        id: Cow::Borrowed(id),
        kind,
        label: label.to_string(),
    }
}

/// The build actions of a solution's or a project's row, in the menu's
/// order: the id is `weep.dotnet-build`'s `action`.
const BUILD_ACTIONS: [(&str, &str); 5] = [
    ("build", "Build"),
    ("rebuild", "Rebuild"),
    ("clean", "Clean"),
    ("restore", "Restore"),
    ("pack", "Pack"),
];

/// The id of a row's "Check Packages" (the join of rungs 5 and 6), and
/// the `type` of what it launches: no run.json type and nothing that
/// runs as a row, but a mark the app reads ([`packages_check`]) to check
/// the node's packages in the NuGet Packages tool
/// (`weep_run::dotnet::packages`), behind `weep.nuget.registryLookups`.
pub const CHECK_PACKAGES: &str = "packages";
pub const CHECK_PACKAGES_TYPE: &str = "weep.dotnet-packages-check";

fn check_packages() -> Action {
    action(CHECK_PACKAGES, ActionKind::Run, "Check Packages")
}

/// The solution or project a launched row asks the packages' check for:
/// `Some` only for the row a "Check Packages" click makes.
pub fn packages_check(row: &Value) -> Option<PathBuf> {
    (row.get("type").and_then(Value::as_str) == Some(CHECK_PACKAGES_TYPE))
        .then(|| row.get("path").and_then(Value::as_str).map(PathBuf::from))
        .flatten()
}

/// Whether `dotnet list <path> package` takes the solution (a filter,
/// `.slnf`, is not offered: not tried).
fn lists_packages(solution: &Path) -> bool {
    solution
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("sln") || e.eq_ignore_ascii_case("slnx"))
}

fn build_actions() -> impl Iterator<Item = Action> {
    BUILD_ACTIONS
        .iter()
        .map(|(id, label)| action(id, ActionKind::Run, label))
}

fn unit_node(unit: &Unit) -> Node {
    let id = format!("proj:{}", unit.path.display());
    let Some(read) = &unit.read else {
        let note = if unit.path.is_file() {
            "not read"
        } else {
            "missing"
        };
        return Node {
            id,
            label: unit.name.clone(),
            note: note.into(),
            icon: Some(Icon::Library),
            tip: Some(unit.path.display().to_string()),
            file: unit.path.is_file().then(|| unit.path.clone()),
            // MSBuild builds what WEEP does not read.
            actions: if unit.path.is_file() {
                build_actions().collect()
            } else {
                Vec::new()
            },
            ..Node::default()
        };
    };
    let (icon, word) = match read.kind {
        Kind::Program => (Icon::Program, "Program"),
        Kind::Library => (Icon::Library, "Library"),
        Kind::Test => (Icon::Test, "Tests"),
    };
    let mut note = vec![word.to_string()];
    note.extend(read.frameworks.iter().cloned());
    let mut actions = Vec::new();
    match read.kind {
        Kind::Program => {
            actions.push(action("run", ActionKind::Run, "Run"));
            actions.push(action("debug", ActionKind::Debug, "Debug"));
        }
        Kind::Test => actions.push(action("test", ActionKind::Run, "Test")),
        Kind::Library => {}
    }
    actions.extend(build_actions());
    actions.push(check_packages());
    let packages: Vec<Node> = read
        .file
        .packages
        .iter()
        .map(|p| Node {
            id: format!("pkg:{}|{}", unit.path.display(), p.name.text),
            label: p.name.text.clone(),
            note: p
                .version
                .as_ref()
                .map(|v| v.text.clone())
                .unwrap_or_default(),
            icon: Some(Icon::Library),
            actions: vec![action("remove", ActionKind::Run, "Remove")],
            ..Node::default()
        })
        .collect();
    let dir = unit.path.parent().unwrap_or(Path::new(""));
    let references: Vec<Node> = read
        .file
        .project_references
        .iter()
        .map(|r| {
            let path = solution::under(dir, &r.text);
            Node {
                id: format!("ref:{}|{}", unit.path.display(), r.text),
                label: stem(&path),
                icon: Some(Icon::Unit),
                tip: Some(path.display().to_string()),
                file: path.is_file().then_some(path),
                ..Node::default()
            }
        })
        .collect();
    let group = |name: &str, children: Vec<Node>| {
        (!children.is_empty()).then(|| Node {
            id: format!("group:{}|{name}", unit.path.display()),
            label: name.to_string(),
            icon: Some(Icon::Group),
            children,
            ..Node::default()
        })
    };
    Node {
        id,
        label: unit.name.clone(),
        note: note.join(" · "),
        icon: Some(icon),
        tip: Some(unit.path.display().to_string()),
        file: Some(unit.path.clone()),
        actions,
        children: group("Packages", packages)
            .into_iter()
            .chain(group("Projects", references))
            .collect(),
        ..Node::default()
    }
}

/// `units` as nodes under their solution folders, the folders as groups
/// in the order they first come.
fn nested(owner: &Path, units: &[Unit]) -> Vec<Node> {
    fn place(into: &mut Vec<Node>, owner: &Path, at: &[String], depth: usize, node: Node) {
        let Some(folder) = at.get(depth) else {
            into.push(node);
            return;
        };
        let id = format!("folder:{}|{}", owner.display(), at[..=depth].join("/"));
        let ix = match into.iter().position(|n| n.id == id) {
            Some(ix) => ix,
            None => {
                into.push(Node {
                    id,
                    label: folder.clone(),
                    icon: Some(Icon::Group),
                    ..Node::default()
                });
                into.len() - 1
            }
        };
        place(&mut into[ix].children, owner, at, depth + 1, node);
    }
    let mut out = Vec::new();
    for unit in units {
        place(&mut out, owner, &unit.folders, 0, unit_node(unit));
    }
    out
}

impl DotnetProject {
    pub fn solutions(&self) -> &[Solution] {
        &self.solutions
    }

    fn units(&self) -> impl Iterator<Item = &Unit> {
        self.solutions
            .iter()
            .flat_map(|s| s.units.iter())
            .chain(self.alone.iter())
    }

    fn unit(&self, path: &str) -> Option<&Unit> {
        self.units().find(|u| u.path == Path::new(path))
    }

    /// The solution of this folder the choice names.
    fn active<'a>(&'a self, choices: &Choices) -> Option<&'a Solution> {
        let chosen = choices.get("solution")?.as_str()?;
        self.solutions.iter().find(|s| s.path == Path::new(chosen))
    }
}

/// A row with `key` naming `path` in full: a row made here is run from the
/// tree, whatever folder of the workspace the project is in.
fn absolute(mut row: Value, key: &str, path: &Path) -> Value {
    row[key] = path.display().to_string().into();
    row
}

impl Project for DotnetProject {
    fn root(&self) -> &Path {
        &self.root
    }

    fn covers(&self, manifest: &Path) -> bool {
        self.solutions.iter().any(|s| s.path == manifest)
            || self.units().any(|u| u.path == manifest)
    }

    fn tree(&self, choices: &Choices) -> Vec<Node> {
        let active = self.active(choices).map(|s| s.path.clone());
        let mut out: Vec<Node> = self
            .solutions
            .iter()
            .map(|s| {
                let mut note = Vec::new();
                if active.as_deref() == Some(s.path.as_path()) {
                    note.push("active".to_string());
                }
                match &s.error {
                    Some(e) => note.push(e.clone()),
                    None => note.push(match s.units.len() {
                        1 => "1 project".to_string(),
                        n => format!("{n} projects"),
                    }),
                }
                let mut actions: Vec<Action> = build_actions().collect();
                actions.insert(3, action("test", ActionKind::Run, "Test"));
                if lists_packages(&s.path) {
                    actions.push(check_packages());
                }
                Node {
                    id: format!("sln:{}", s.path.display()),
                    label: s
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    note: note.join(" · "),
                    icon: Some(Icon::Unit),
                    tip: Some(s.path.display().to_string()),
                    file: Some(s.path.clone()),
                    actions,
                    children: nested(&s.path, &s.units),
                    ..Node::default()
                }
            })
            .collect();
        out.extend(self.alone.iter().map(unit_node));
        out
    }

    fn choices_follow_settings(&self) -> bool {
        true
    }

    fn choices(&self, setting: &dyn Fn(&str) -> Option<Value>, _saved: Option<&Value>) -> Choices {
        // The setting names a file against the workspace's root, which
        // this project does not know: the solution of this folder whose
        // path ends with it.
        let Some(Value::String(written)) = setting(SOLUTION_KEY) else {
            return Value::Null;
        };
        let written = written.replace('\\', "/");
        let wanted = Path::new(written.trim_start_matches("./"));
        match self.solutions.iter().find(|s| s.path.ends_with(wanted)) {
            Some(s) => json!({ "solution": s.path.display().to_string() }),
            None => Value::Null,
        }
    }

    fn launch(&self, _: &Choices, node: &str, action: &str) -> Option<Launch> {
        let run = |row: Value| Some(Launch { row, debug: false });
        let root = self.root.as_path();
        let build = |target: &Path, label: &str| {
            let name = format!("{label} {}", stem(target));
            absolute(
                weep_run::dotnet::build_row(&name, target, root, action),
                "path",
                target,
            )
        };
        let label = BUILD_ACTIONS
            .iter()
            .find(|(id, _)| *id == action)
            .map(|(_, label)| *label);
        let check = |target: &Path| {
            run(json!({
                "name": format!("Check Packages {}", stem(target)),
                "type": CHECK_PACKAGES_TYPE,
                "path": target.display().to_string(),
            }))
        };
        if let Some(path) = node.strip_prefix("sln:") {
            let s = self.solutions.iter().find(|s| s.path == Path::new(path))?;
            if action == CHECK_PACKAGES {
                return check(&s.path);
            }
            if action == "test" {
                let name = format!("Test {}", stem(&s.path));
                let row = weep_run::dotnet::test_row(&name, &s.path, root);
                return run(absolute(row, "path", &s.path));
            }
            return run(build(&s.path, label?));
        }
        if let Some(path) = node.strip_prefix("proj:") {
            let unit = self.unit(path)?;
            if action == CHECK_PACKAGES {
                return check(&unit.path);
            }
            if let Some(label) = label {
                return run(build(&unit.path, label));
            }
            let read = unit.read.as_ref()?;
            return match (action, read.kind) {
                ("run" | "debug", Kind::Program) => {
                    let row =
                        weep_run::dotnet::project_row(&unit.name, &unit.path, root, &read.text);
                    Some(Launch {
                        row: absolute(row, "projectPath", &unit.path),
                        debug: action == "debug",
                    })
                }
                ("test", Kind::Test) => {
                    let row = weep_run::dotnet::test_row(&unit.name, &unit.path, root);
                    run(absolute(row, "path", &unit.path))
                }
                _ => None,
            };
        }
        if let Some(rest) = node.strip_prefix("pkg:") {
            let (path, package) = rest.rsplit_once('|')?;
            let unit = self.unit(path)?;
            if action != "remove" {
                return None;
            }
            let dir = unit.path.parent().unwrap_or(root);
            return run(json!({
                "name": format!("Remove {package} ({})", unit.name),
                "type": "command",
                "program": weep_run::dotnet::PROGRAM,
                "args": ["remove", unit.path.display().to_string(), "package", package],
                "workingDir": dir.display().to_string(),
                "environment": weep_run::dotnet::environment(dir)
                    .into_iter()
                    .map(|(name, value)| (name, Value::String(value)))
                    .collect::<serde_json::Map<String, Value>>(),
            }));
        }
        None
    }

    fn reads_again_after(&self, node: &str, action: &str) -> bool {
        // What changes a project file, or what a restore brings.
        (node.starts_with("pkg:") && action == "remove") || action == "restore"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    const EXE: &str = "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <OutputType>Exe</OutputType>\n    <TargetFramework>net10.0</TargetFramework>\n  </PropertyGroup>\n  <ItemGroup>\n    <ProjectReference Include=\"..\\Lib\\Lib.csproj\" />\n  </ItemGroup>\n</Project>\n";
    const LIB: &str = "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <TargetFrameworks>net8.0;net10.0</TargetFrameworks>\n  </PropertyGroup>\n</Project>\n";
    const TESTS: &str = "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <ItemGroup>\n    <PackageReference Include=\"Microsoft.NET.Test.Sdk\" Version=\"17.14.1\" />\n    <PackageReference Include=\"xunit\" Version=\"2.9.3\" />\n  </ItemGroup>\n</Project>\n";

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&root.join("src/App/App.csproj"), EXE);
        write(&root.join("src/Lib/Lib.csproj"), LIB);
        write(&root.join("tests/Lib.Tests/Lib.Tests.csproj"), TESTS);
        write(
            &root.join("Directory.Build.props"),
            "<Project><PropertyGroup><TargetFramework>net9.0</TargetFramework></PropertyGroup></Project>",
        );
        write(
            &root.join("Demo.slnx"),
            r#"<Solution>
  <Folder Name="/src/">
    <Project Path="src/App/App.csproj" />
    <Project Path="src/Lib/Lib.csproj" />
  </Folder>
  <Folder Name="/tests/">
    <Project Path="tests/Lib.Tests/Lib.Tests.csproj" />
    <Project Path="tests/Gone/Gone.csproj" />
  </Folder>
</Solution>"#,
        );
        write(
            &root.join("Small.slnx"),
            r#"<Solution><Project Path="src/Lib/Lib.csproj" /></Solution>"#,
        );
        write(&root.join("Tool.fsproj"), LIB);
        dir
    }

    fn find<'a>(nodes: &'a [Node], label: &str) -> &'a Node {
        fn walk<'a>(nodes: &'a [Node], label: &str) -> Option<&'a Node> {
            nodes.iter().find_map(|n| {
                if n.label == label {
                    Some(n)
                } else {
                    walk(&n.children, label)
                }
            })
        }
        walk(nodes, label).unwrap_or_else(|| panic!("no node {label}"))
    }

    fn ids(node: &Node) -> Vec<&str> {
        node.actions.iter().map(|a| a.id.as_ref()).collect()
    }

    #[test]
    fn a_folders_solutions_and_projects_as_a_tree() {
        let dir = fixture();
        let root = dir.path();
        let project = load(root).unwrap();
        assert_eq!(project.root(), root);
        assert!(project.covers(&root.join("Demo.slnx")));
        assert!(project.covers(&root.join("src/App/App.csproj")));
        assert!(project.covers(&root.join("Tool.fsproj")));
        assert!(!project.covers(&root.join("other/X.csproj")));

        let tree = project.tree(&Value::Null);
        let tops: Vec<(&str, &str)> = tree
            .iter()
            .map(|n| (n.label.as_str(), n.note.as_str()))
            .collect();
        assert_eq!(
            tops,
            [
                ("Demo.slnx", "4 projects"),
                ("Small.slnx", "1 project"),
                ("Tool", "Library · net8.0 · net10.0"),
            ]
        );
        assert_eq!(
            ids(&tree[0]),
            ["build", "rebuild", "clean", "test", "restore", "pack", "packages"]
        );
        let folders: Vec<&str> = tree[0].children.iter().map(|n| n.label.as_str()).collect();
        assert_eq!(folders, ["src", "tests"]);
        let app = find(&tree, "App");
        assert_eq!(app.note, "Program · net10.0");
        assert_eq!(app.icon, Some(Icon::Program));
        assert_eq!(
            ids(app),
            ["run", "debug", "build", "rebuild", "clean", "restore", "pack", "packages"]
        );
        assert_eq!(app.actions[1].kind, ActionKind::Debug);
        assert_eq!(find(&app.children, "Projects").children[0].label, "Lib");
        let tests = find(&tree, "Lib.Tests");
        // No framework of its own: `Directory.Build.props`' above it.
        assert_eq!(tests.note, "Tests · net9.0");
        assert_eq!(ids(tests)[0], "test");
        let packages = find(&tests.children, "Packages");
        let rows: Vec<(&str, &str)> = packages
            .children
            .iter()
            .map(|n| (n.label.as_str(), n.note.as_str()))
            .collect();
        assert_eq!(
            rows,
            [("Microsoft.NET.Test.Sdk", "17.14.1"), ("xunit", "2.9.3")]
        );
        let gone = find(&tree, "Gone");
        assert_eq!(gone.note, "missing");
        assert!(gone.actions.is_empty() && gone.file.is_none());

        // An empty folder is no project.
        let empty = tempfile::tempdir().unwrap();
        assert!(load(empty.path()).is_err());
    }

    #[test]
    fn what_a_row_starts() {
        let dir = fixture();
        let root = dir.path();
        let project = load(root).unwrap();
        let sln = root.join("Demo.slnx").display().to_string();
        // As the tree names them: the solution's paths joined part by
        // part, so with the system's separator.
        let app = solution::under(root, "src/App/App.csproj")
            .display()
            .to_string();
        let tests = solution::under(root, "tests/Lib.Tests/Lib.Tests.csproj")
            .display()
            .to_string();
        let launch = |node: String, action: &str| project.launch(&Value::Null, &node, action);

        let built = launch(format!("sln:{sln}"), "build").unwrap();
        assert_eq!(
            built.row,
            json!({"type": "weep.dotnet-build", "name": "Build Demo", "path": sln, "action": "build"})
        );
        assert!(!built.debug);
        // "Check Packages" launches no run: the mark the app reads.
        for node in [format!("sln:{sln}"), format!("proj:{app}")] {
            let check = launch(node.clone(), CHECK_PACKAGES).unwrap();
            let target = node.split_once(':').unwrap().1;
            assert_eq!(packages_check(&check.row), Some(PathBuf::from(target)));
        }
        assert_eq!(packages_check(&built.row), None);
        let restored = launch(format!("proj:{app}"), "restore").unwrap();
        assert_eq!(restored.row["action"], "restore");
        assert_eq!(restored.row["path"], app.as_str());
        assert!(project.reads_again_after(&format!("proj:{app}"), "restore"));
        assert!(!project.reads_again_after(&format!("proj:{app}"), "build"));

        let run = launch(format!("proj:{app}"), "run").unwrap();
        assert_eq!(
            run.row,
            json!({"type": "dotnet", "name": "App", "projectPath": app})
        );
        assert!(launch(format!("proj:{app}"), "debug").unwrap().debug);
        assert!(launch(format!("proj:{app}"), "test").is_none());
        let test = launch(format!("proj:{tests}"), "test").unwrap();
        assert_eq!(
            test.row,
            json!({"type": "dotnet-test-experimental", "name": "Lib.Tests", "path": tests})
        );
        assert!(launch(format!("proj:{tests}"), "run").is_none());
        assert_eq!(
            launch(format!("sln:{sln}"), "test").unwrap().row["path"],
            sln.as_str()
        );

        let removed = launch(format!("pkg:{tests}|xunit"), "remove").unwrap();
        assert_eq!(removed.row["type"], "command");
        assert_eq!(
            removed.row["args"],
            json!(["remove", tests, "package", "xunit"])
        );
        assert!(project.reads_again_after(&format!("pkg:{tests}|xunit"), "remove"));
        assert!(launch("proj:/nowhere/X.csproj".into(), "build").is_none());
        assert!(launch(format!("sln:{sln}"), "fly").is_none());
    }

    #[test]
    fn the_solution_an_action_means() {
        let files = [
            "b/Two.slnx",
            "One.sln",
            "src/A/A.csproj",
            "obj/Copy.sln",
            "f/Part.slnf",
        ];
        let all = solutions_among(files);
        assert_eq!(all, ["One.sln", "b/Two.slnx", "f/Part.slnf"]);
        assert_eq!(active_solution(None, &all), Err(NoSolution::Several));
        assert_eq!(active_solution(Some("b\\Two.slnx"), &all), Ok("b/Two.slnx"));
        assert_eq!(active_solution(Some("./One.sln"), &all), Ok("One.sln"));
        assert_eq!(
            active_solution(Some("Gone.sln"), &all),
            Err(NoSolution::Several)
        );
        let one = solutions_among(["One.sln"]);
        assert_eq!(active_solution(None, &one), Ok("One.sln"));
        assert_eq!(active_solution(Some("Gone.sln"), &one), Ok("One.sln"));
        assert_eq!(active_solution(None, &[]), Err(NoSolution::None));
    }

    #[test]
    fn the_settings_solution_is_the_active_one() {
        let dir = fixture();
        let root = dir.path();
        let project = load(root).unwrap();
        let named = |value: &str| {
            let value = value.to_string();
            project.choices(
                &move |key| (key == SOLUTION_KEY).then(|| Value::String(value.clone())),
                None,
            )
        };
        let choices = named("Small.slnx");
        let tree = project.tree(&choices);
        assert_eq!(tree[0].note, "4 projects");
        assert_eq!(tree[1].note, "active · 1 project");
        // Another folder's solution, or none: nothing is active here.
        assert_eq!(named("elsewhere/Other.sln"), Value::Null);
        assert_eq!(project.choices(&|_| None, None), Value::Null);
    }
}
